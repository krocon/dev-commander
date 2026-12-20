use super::context::validate_local_fim_url;
use super::{
    CLOUD_FIM_MAX_TOKENS_MULTI, DEFAULT_LOCAL_FIM_BASE_URL, FIM_MAX_TOKENS_SINGLE,
    FimTokenTemplate, INLINE_COMPLETION_CACHE_CAPACITY, InlineCompletionCandidate,
    InlineCompletionMode, LOCAL_DETECT_TIMEOUT, LOCAL_FIM_MAX_TOKENS_MULTI, LocalFimModelInfo,
    MAX_MULTI_LINE_LINES, MAX_SINGLE_LINE_LINES,
};
use crate::models::{ChatMessage, ChatRole, ContextBundle};
use crate::providers::AiChatRequest;
use crate::transport::{
    AiHttpTransport, MAX_LOCAL_JSON_RESPONSE_BYTES, read_bounded_response_bytes,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};
use std::collections::VecDeque;

/// Strips markdown fences, leaked FIM control tokens, trailing suffix overlap, and enforces line limits.
pub fn post_process_completion(
    raw: &str,
    prefix: &str,
    suffix: &str,
    multiline: bool,
) -> Option<String> {
    let normalized = raw.replace("\r\n", "\n");
    let without_tokens = strip_fim_control_tokens(&normalized);
    let without_fences = strip_markdown_fences(&without_tokens);

    // Avoid echoing the incomplete current line if a cloud LLM repeated the prefix tail.
    let without_prefix_echo = strip_prefix_line_echo(&without_fences, prefix);

    // Enforce max line limit: 1 for single-line / 6 for multi-line.
    let max_lines = if multiline {
        MAX_MULTI_LINE_LINES
    } else {
        MAX_SINGLE_LINE_LINES
    };
    let line_limited = enforce_line_limit(&without_prefix_echo, max_lines);

    // Deduplicate overlap with the beginning of the existing suffix text.
    let deduped = deduplicate_suffix_overlap(&line_limited, suffix);

    let final_text = deduped.trim_end_matches('\n');
    if final_text.trim().is_empty() {
        return None;
    }
    Some(final_text.to_string())
}

fn strip_fim_control_tokens(input: &str) -> String {
    const TOKENS: &[&str] = &[
        "<|fim_middle|>",
        "<|fim_prefix|>",
        "<|fim_suffix|>",
        "<|endoftext|>",
        "<|file_sep|>",
        "<|eot_id|>",
        "<fim_middle>",
        "<fim_prefix>",
        "<fim_suffix>",
        "<｜fim▁begin｜>",
        "<｜fim▁hole｜>",
        "<｜fim▁end｜>",
        "<PRE>",
        "<SUF>",
        "<MID>",
        "<EOT>",
    ];
    let mut out = input.to_string();
    for tok in TOKENS {
        if out.contains(tok) {
            out = out.replace(tok, "");
        }
    }
    out
}

fn strip_markdown_fences(input: &str) -> String {
    let trimmed_start = input.trim_start_matches(['\n', '\r']);
    if let Some(after_open) = trimmed_start.strip_prefix("```") {
        let body = match after_open.find('\n') {
            Some(nl) => &after_open[nl + 1..],
            None => return String::new(),
        };
        let without_close = match body.rfind("```") {
            Some(close_idx) => &body[..close_idx],
            None => body,
        };
        return without_close.trim_end_matches('\n').to_string();
    }
    if let Some(fence_idx) = input.find("\n```") {
        return input[..fence_idx].to_string();
    }
    input.to_string()
}

fn strip_prefix_line_echo(candidate: &str, prefix: &str) -> String {
    let current_line = prefix.rsplit('\n').next().unwrap_or("");
    let trimmed_line = current_line.trim();
    if trimmed_line.len() >= 4
        && let Some(rest) = candidate.strip_prefix(current_line)
        && !rest.trim().is_empty()
    {
        return rest.to_string();
    }
    candidate.to_string()
}

fn enforce_line_limit(input: &str, max_lines: usize) -> String {
    if max_lines == 0 {
        return String::new();
    }
    if max_lines == 1 {
        let first_line = input.split('\n').next().unwrap_or("");
        return first_line.to_string();
    }
    let mut out = String::with_capacity(input.len());
    for (idx, line) in input.split('\n').take(max_lines).enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

fn deduplicate_suffix_overlap(candidate: &str, suffix: &str) -> String {
    if candidate.is_empty() || suffix.is_empty() {
        return candidate.to_string();
    }
    let suffix_head = suffix.split('\n').next().unwrap_or("");
    let suffix_trimmed = suffix_head.trim_start();
    let probe = if suffix_head.is_empty() {
        suffix_trimmed
    } else {
        suffix_head
    };
    if probe.is_empty() {
        return candidate.to_string();
    }

    let max_check_bytes = candidate.len().min(probe.len()).min(128);
    // Walk down from longest possible overlap on valid UTF-8 char boundaries.
    for overlap in (1..=max_check_bytes).rev() {
        if !probe.is_char_boundary(overlap) {
            continue;
        }
        let cand_start = candidate.len() - overlap;
        if !candidate.is_char_boundary(cand_start) {
            continue;
        }
        if candidate[cand_start..] == probe[..overlap] {
            return candidate[..cand_start].to_string();
        }
    }
    candidate.to_string()
}

pub(super) fn fnv1a_64(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[derive(Debug, Clone)]
struct CacheEntry {
    file_path: String,
    language: String,
    mode: InlineCompletionMode,
    multiline: bool,
    suffix_hash: u64,
    prefix: String,
    candidates: Vec<InlineCompletionCandidate>,
}

/// 128-entry LRU prefix cache supporting 0 ms continuation slicing as the user types through
/// a previously predicted completion.
#[derive(Debug)]
pub struct InlineCompletionLruCache {
    capacity: usize,
    entries: VecDeque<CacheEntry>,
}

impl Default for InlineCompletionLruCache {
    fn default() -> Self {
        Self::new(INLINE_COMPLETION_CACHE_CAPACITY)
    }
}

/// Lookup/insert key for [`InlineCompletionLruCache`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineCompletionCacheKey<'a> {
    pub file_path: &'a str,
    pub language: &'a str,
    pub mode: InlineCompletionMode,
    pub multiline: bool,
    pub prefix: &'a str,
    pub suffix: &'a str,
}

impl InlineCompletionLruCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Looks up an exact prefix hit OR a prefix-continuation match where the user typed the first
    /// characters of a cached candidate, returning remaining sliced text in 0 ms.
    pub fn lookup_or_continue(
        &mut self,
        key: InlineCompletionCacheKey<'_>,
    ) -> Option<Vec<InlineCompletionCandidate>> {
        let suffix_hash = fnv1a_64(key.suffix);

        // Pass 1: Exact prefix match (most recent first).
        if let Some(idx) = self.entries.iter().rposition(|e| {
            e.file_path == key.file_path
                && e.language == key.language
                && e.mode == key.mode
                && e.multiline == key.multiline
                && e.suffix_hash == suffix_hash
                && e.prefix == key.prefix
        }) && let Some(entry) = self.entries.remove(idx)
        {
            let candidates = entry
                .candidates
                .iter()
                .map(|c| InlineCompletionCandidate {
                    from_cache: true,
                    ..c.clone()
                })
                .collect();
            self.entries.push_back(entry);
            return Some(candidates);
        }

        // Pass 2: Prefix continuation slicing (0 ms as user types matching prefix chars).
        let mut best_match: Option<(usize, Vec<InlineCompletionCandidate>)> = None;
        for (idx, entry) in self.entries.iter().enumerate().rev() {
            if entry.file_path != key.file_path
                || entry.language != key.language
                || entry.mode != key.mode
                || entry.multiline != key.multiline
                || entry.suffix_hash != suffix_hash
            {
                continue;
            }
            if key.prefix.len() <= entry.prefix.len() || !key.prefix.starts_with(&entry.prefix) {
                continue;
            }
            let typed_delta = &key.prefix[entry.prefix.len()..];
            if typed_delta.is_empty() {
                continue;
            }
            let sliced: Vec<InlineCompletionCandidate> = entry
                .candidates
                .iter()
                .filter_map(|cand| {
                    let remainder = cand.text.strip_prefix(typed_delta)?;
                    if remainder.trim().is_empty() {
                        return None;
                    }
                    Some(InlineCompletionCandidate {
                        text: remainder.to_string(),
                        display_text: remainder.to_string(),
                        provider_label: cand.provider_label.clone(),
                        model: cand.model.clone(),
                        from_cache: true,
                    })
                })
                .collect();
            if !sliced.is_empty() {
                best_match = Some((idx, sliced));
                break;
            }
        }

        if let Some((idx, sliced)) = best_match {
            if let Some(entry) = self.entries.remove(idx) {
                self.entries.push_back(entry);
            }
            return Some(sliced);
        }

        None
    }

    pub fn insert(
        &mut self,
        key: InlineCompletionCacheKey<'_>,
        candidates: Vec<InlineCompletionCandidate>,
    ) {
        if candidates.is_empty() {
            return;
        }
        let suffix_hash = fnv1a_64(key.suffix);
        if let Some(existing_idx) = self.entries.iter().position(|e| {
            e.file_path == key.file_path
                && e.language == key.language
                && e.mode == key.mode
                && e.multiline == key.multiline
                && e.suffix_hash == suffix_hash
                && e.prefix == key.prefix
        }) {
            self.entries.remove(existing_idx);
        }
        while self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(CacheEntry {
            file_path: key.file_path.to_string(),
            language: key.language.to_string(),
            mode: key.mode,
            multiline: key.multiline,
            suffix_hash,
            prefix: key.prefix.to_string(),
            candidates,
        });
    }
}

/// Builds an Ollama `/api/generate` JSON payload using native `prompt` + `suffix` FIM fields.
pub fn build_ollama_fim_payload(model: &str, prefix: &str, suffix: &str, multiline: bool) -> Value {
    let max_tokens = if multiline {
        LOCAL_FIM_MAX_TOKENS_MULTI
    } else {
        FIM_MAX_TOKENS_SINGLE
    };
    let stop: Vec<&str> = if multiline {
        vec!["```", "<|endoftext|>", "<|file_sep|>"]
    } else {
        vec!["\n\n", "\n", "```", "<|endoftext|>"]
    };
    json!({
        "model": model,
        "prompt": prefix,
        "suffix": suffix,
        "stream": false,
        "options": {
            "temperature": 0.0,
            "num_predict": max_tokens,
            "stop": stop,
        }
    })
}

/// Builds an OpenAI-compatible `/v1/completions` JSON payload with model-appropriate FIM tokens.
pub fn build_openai_fim_payload(
    model: &str,
    prefix: &str,
    suffix: &str,
    multiline: bool,
    max_candidates: u8,
) -> Value {
    let template = FimTokenTemplate::for_model(model);
    let prompt = template.format_prompt(prefix, suffix);
    let max_tokens = if multiline {
        LOCAL_FIM_MAX_TOKENS_MULTI
    } else {
        FIM_MAX_TOKENS_SINGLE
    };
    let stop: Vec<&str> = if multiline {
        vec!["```", "<|endoftext|>", "<|file_sep|>", "<EOT>"]
    } else {
        vec!["\n\n", "\n", "```", "<|endoftext|>", "<EOT>"]
    };
    json!({
        "model": model,
        "prompt": prompt,
        "max_tokens": max_tokens,
        "temperature": 0.0,
        "n": max_candidates.clamp(1, 3),
        "stop": stop,
    })
}

/// Builds a compact Cloud FIM [`AiChatRequest`] (`max_tokens: 128` multi-line / `64` single-line,
/// `temperature: 0.0`) reusing `dc-ai`'s existing Anthropic/OpenAI/Gemini providers.
pub fn build_cloud_fim_chat_request(
    model: &str,
    file_path: &str,
    language: &str,
    prefix: &str,
    suffix: &str,
    multiline: bool,
) -> AiChatRequest {
    let line_rule = if multiline {
        "Return at most 6 lines of code."
    } else {
        "Return at most 1 single line of code (no newlines)."
    };
    let system_prompt = format!(
        "You are an ultra-concise Fill-in-the-Middle (FIM) code completion engine. \
         Output ONLY the exact raw code to insert between <PREFIX> and <SUFFIX>. \
         Do NOT include explanations, prose, or markdown code fences (```). \
         Do NOT repeat text already present in <PREFIX> or <SUFFIX>. {line_rule}"
    );
    let user_prompt = format!(
        "<FILE>{file_path}</FILE>\n<LANGUAGE>{language}</LANGUAGE>\n<PREFIX>\n{prefix}\n</PREFIX>\n<SUFFIX>\n{suffix}\n</SUFFIX>"
    );
    AiChatRequest {
        model: model.to_string(),
        system_prompt: Some(system_prompt),
        messages: vec![ChatMessage::text(
            "fim-user",
            ChatRole::User,
            user_prompt,
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(if multiline {
            CLOUD_FIM_MAX_TOKENS_MULTI
        } else {
            FIM_MAX_TOKENS_SINGLE
        }),
        temperature: Some(0.0),
        enable_prompt_caching: false,
        stream: false,
        ..AiChatRequest::default()
    }
}

pub(super) fn is_openai_completions_url(base_url: &str) -> bool {
    let trimmed = base_url.trim_end_matches('/');
    trimmed.ends_with("/v1") || trimmed.ends_with("/v1/completions")
}

pub(super) fn is_fim_coder_model(name: &str, family: &str) -> (bool, bool) {
    let combined = format!(
        "{} {}",
        name.to_ascii_lowercase(),
        family.to_ascii_lowercase()
    );
    let recommended = combined.contains("qwen2.5-coder")
        || combined.contains("qwen-coder")
        || combined.contains("starcoder2")
        || combined.contains("deepseek-coder")
        || combined.contains("codestral");
    let supports_fim = recommended
        || combined.contains("starcoder")
        || combined.contains("codellama")
        || combined.contains("codegemma")
        || combined.contains("yi-coder")
        || combined.contains("granite-code")
        || combined.contains("coder");
    (supports_fim, recommended)
}

/// Probes a local loopback Ollama server (`GET /api/tags`) and lists installed models annotated
/// with FIM support. Returns an empty `Vec` cleanly when Ollama is offline or unreachable.
pub async fn detect_local_fim_models(
    base_url: Option<&str>,
    transport: &AiHttpTransport,
) -> DcResult<Vec<LocalFimModelInfo>> {
    let raw_base = base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_LOCAL_FIM_BASE_URL);
    let validated = validate_local_fim_url(raw_base)?;
    let root = validated
        .trim_end_matches("/v1/completions")
        .trim_end_matches("/v1")
        .trim_end_matches('/');
    let tags_url = format!("{root}/api/tags");

    let response = match transport
        .client()
        .get(&tags_url)
        .timeout(LOCAL_DETECT_TIMEOUT)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_redirection() => {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Refusing HTTP redirect on local FIM model discovery endpoint",
            ));
        }
        Ok(resp) if resp.status().is_success() => resp,
        _ => return Ok(Vec::new()),
    };

    let Some(bytes) = read_bounded_response_bytes(
        response,
        MAX_LOCAL_JSON_RESPONSE_BYTES,
        None,
        "Local FIM model discovery",
    )
    .await?
    else {
        return Ok(Vec::new());
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(Vec::new());
    };
    let Some(models_arr) = payload.get("models").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };

    let mut out = Vec::with_capacity(models_arr.len());
    for entry in models_arr {
        let Some(name) = entry.get("name").and_then(Value::as_str) else {
            continue;
        };
        let lower_name = name.to_ascii_lowercase();
        let family = entry
            .get("details")
            .and_then(|d| d.get("family"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let lower_family = family.to_ascii_lowercase();
        // Skip pure embedding models (e.g. bge-m3, nomic-embed-text, bert) which cannot perform FIM.
        if lower_name.contains("embed")
            || lower_name.starts_with("bge-")
            || lower_family.contains("bert")
        {
            continue;
        }
        let size_bytes = entry.get("size").and_then(Value::as_u64).unwrap_or(0);
        let (supports_native_fim, recommended) = is_fim_coder_model(name, &family);
        out.push(LocalFimModelInfo {
            name: name.to_string(),
            family,
            size_bytes,
            supports_native_fim,
            recommended,
        });
    }

    out.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then_with(|| b.supports_native_fim.cmp(&a.supports_native_fim))
            .then_with(|| a.size_bytes.cmp(&b.size_bytes))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(out)
}
