use dc_index::{
    EmbeddingConfig, EmbeddingProviderKind, HybridSearchOptions, SemanticIndexMode,
    WorkspaceIndexStore, embed_pending_chunks_async, hybrid_search_async,
    hybrid_search_with_vector,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Deterministic bag-of-concepts 8D vector encoder used by our loopback mock Ollama server
/// so semantic similarity reflects genuine topic alignment without needing an external LLM.
fn deterministic_concept_vector(text: &str) -> Vec<f32> {
    let lower = text.to_ascii_lowercase();
    let buckets: [&[&str]; 8] = [
        &[
            "oauth",
            "jwt",
            "token",
            "auth",
            "login",
            "session",
            "credential",
        ],
        &[
            "invoice", "billing", "tax", "payment", "price", "discount", "vat",
        ],
        &[
            "sqlite",
            "database",
            "query",
            "migration",
            "schema",
            "index",
            "sql",
        ],
        &[
            "websocket",
            "socket",
            "stream",
            "channel",
            "broadcast",
            "realtime",
        ],
        &["diff", "patch", "merge", "hunk", "git", "branch", "commit"],
        &[
            "render", "canvas", "theme", "css", "color", "layout", "viewport",
        ],
        &[
            "crypto",
            "encrypt",
            "decrypt",
            "hash",
            "hmac",
            "signature",
            "cipher",
        ],
        &["retry", "backoff", "timeout", "circuit", "throttle", "rate"],
    ];
    let mut vec = vec![0.05f32; 8];
    for (idx, keywords) in buckets.iter().enumerate() {
        for kw in *keywords {
            if lower.contains(kw) {
                vec[idx] += 1.0;
            }
        }
    }
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for v in &mut vec {
            *v /= norm;
        }
    }
    vec
}

async fn start_mock_ollama_embed_server() -> (String, Arc<AtomicUsize>, tokio::task::JoinHandle<()>)
{
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback mock ollama");
    let addr = listener.local_addr().expect("local addr");
    let request_counter = Arc::new(AtomicUsize::new(0));
    let counter_clone = Arc::clone(&request_counter);

    let handle = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let counter = Arc::clone(&counter_clone);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut header_end = None;
                let mut content_length = 0usize;

                loop {
                    let Ok(n) = stream.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none()
                        && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let headers_str = String::from_utf8_lossy(&buf[..pos]);
                        for line in headers_str.lines() {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_length = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && buf.len() >= end + content_length
                    {
                        break;
                    }
                }

                let Some(end) = header_end else {
                    return;
                };
                let body_bytes = &buf[end..(end + content_length).min(buf.len())];
                let body_json: serde_json::Value =
                    serde_json::from_slice(body_bytes).unwrap_or_default();
                let inputs: Vec<String> = body_json
                    .get("input")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| s.as_str().map(ToOwned::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();

                counter.fetch_add(inputs.len(), Ordering::SeqCst);
                let embeddings: Vec<Vec<f32>> = inputs
                    .iter()
                    .map(|t| deterministic_concept_vector(t))
                    .collect();

                let resp_body = serde_json::json!({
                    "model": "mock-embed",
                    "embeddings": embeddings,
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });

    (format!("http://{addr}"), request_counter, handle)
}

#[tokio::test]
async fn incremental_re_embedding_skips_unchanged_chunks_by_content_hash() {
    let ws = TempDir::new().expect("ws tempdir");
    let cache = TempDir::new().expect("cache tempdir");
    std::fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    std::fs::write(
        ws.path().join("src/auth.ts"),
        "export function verifyJwtSession(token: string): boolean {\n  return token.startsWith('jwt_');\n}\n\n\
export function refreshOAuthToken(sessionId: string): string {\n  return 'oauth_' + sessionId;\n}\n",
    )
    .expect("write auth.ts");
    std::fs::write(
        ws.path().join("src/billing.ts"),
        "export function computeInvoiceVat(subtotal: number): number {\n  return subtotal * 0.19;\n}\n",
    )
    .expect("write billing.ts");

    let db_path = WorkspaceIndexStore::default_cache_db_path(cache.path(), ws.path());
    {
        let mut store = WorkspaceIndexStore::open(&db_path).expect("open store");
        store
            .index_workspace(ws.path(), None)
            .expect("index workspace");
    }

    let (endpoint, embedded_inputs_counter, server_handle) = start_mock_ollama_embed_server().await;
    let cfg = EmbeddingConfig {
        provider: EmbeddingProviderKind::Ollama,
        endpoint,
        model: "mock-embed".to_string(),
        cloud_embeddings_consent: false,
        batch_size: 16,
    };

    // Pass 1: all chunks are embedded
    let (first_new, first_batches) = embed_pending_chunks_async(&db_path, &cfg, None, None)
        .await
        .expect("initial embed");
    assert!(
        first_new >= 3,
        "expected >=3 chunks embedded, got {first_new}"
    );
    assert_eq!(first_batches, 1);
    let count_after_pass1 = embedded_inputs_counter.load(Ordering::SeqCst);
    assert_eq!(count_after_pass1, first_new);

    // Pass 2: unchanged workspace -> 0 new chunks embedded (content-hash skip!)
    let (second_new, second_batches) = embed_pending_chunks_async(&db_path, &cfg, None, None)
        .await
        .expect("repeat embed");
    assert_eq!(second_new, 0);
    assert_eq!(second_batches, 0);
    assert_eq!(
        embedded_inputs_counter.load(Ordering::SeqCst),
        count_after_pass1
    );

    // Pass 3: modify ONLY ONE function in src/auth.ts -> only that 1 changed chunk hash is embedded!
    std::fs::write(
        ws.path().join("src/auth.ts"),
        "export function verifyJwtSession(token: string): boolean {\n  return token.startsWith('jwt_v2_');\n}\n\n\
export function refreshOAuthToken(sessionId: string): string {\n  return 'oauth_' + sessionId;\n}\n",
    )
    .expect("modify auth.ts");
    {
        let mut store = WorkspaceIndexStore::open(&db_path).expect("reopen store");
        let changed = store
            .reindex_file(ws.path(), "src/auth.ts")
            .expect("incremental reindex");
        assert!(changed);
    }

    let (third_new, third_batches) = embed_pending_chunks_async(&db_path, &cfg, None, None)
        .await
        .expect("incremental re-embed");
    assert_eq!(
        third_new, 1,
        "only the single modified chunk should be re-embedded; unchanged refreshOAuthToken & billing must be skipped via content_hash"
    );
    assert_eq!(third_batches, 1);

    // Verify status is honestly Hybrid
    {
        let store = WorkspaceIndexStore::open(&db_path).expect("open store");
        let status = store.semantic_status(&cfg, None).expect("status");
        assert_eq!(status.mode, SemanticIndexMode::Hybrid);
        assert_eq!(status.pending_chunks, 0);
        assert_eq!(status.vector_dimensions, 8);
    }

    server_handle.abort();
}

#[tokio::test]
async fn hybrid_retrieval_quality_ranks_expected_target_and_filters_ignored_files() {
    let ws = TempDir::new().expect("ws tempdir");
    let cache = TempDir::new().expect("cache tempdir");
    std::fs::create_dir_all(ws.path().join("src")).expect("mkdir src");

    // Fixture corpus with distinct semantic domains + an import graph link + an ignored secret file.
    std::fs::write(
        ws.path().join("src/token_validator.ts"),
        "export function validateBearerCredential(raw: string): boolean {\n  return raw.length > 12;\n}\n",
    )
    .expect("write token_validator");
    std::fs::write(
        ws.path().join("src/login_controller.ts"),
        "import { validateBearerCredential } from './token_validator';\n\n\
export function authenticateUserSession(header: string): boolean {\n  return validateBearerCredential(header);\n}\n",
    )
    .expect("write login_controller");
    std::fs::write(
        ws.path().join("src/invoice_tax.ts"),
        "export function calculateOrderVat(amount: number): number {\n  return amount * 0.19;\n}\n",
    )
    .expect("write invoice_tax");
    std::fs::write(
        ws.path().join("src/secret_vault.ts"),
        "export function oauthSecretCredentialVault(): string {\n  return 'sk-secret-do-not-expose';\n}\n",
    )
    .expect("write secret_vault");

    let db_path = WorkspaceIndexStore::default_cache_db_path(cache.path(), ws.path());
    {
        let mut store = WorkspaceIndexStore::open(&db_path).expect("open store");
        store
            .index_workspace(ws.path(), None)
            .expect("index workspace");
    }

    let (endpoint, _, server_handle) = start_mock_ollama_embed_server().await;
    let cfg = EmbeddingConfig {
        provider: EmbeddingProviderKind::Ollama,
        endpoint,
        model: "mock-embed".to_string(),
        cloud_embeddings_consent: false,
        batch_size: 16,
    };
    embed_pending_chunks_async(&db_path, &cfg, None, None)
        .await
        .expect("embed fixture");

    // Query with semantic concepts ("oauth login jwt") AND context_files pointing at login_controller.ts
    // while ignoring src/secret_vault.ts (simulating .dcaiignore).
    let res = hybrid_search_async(
        &db_path,
        "oauth login jwt credential",
        &cfg,
        None,
        HybridSearchOptions {
            limit: 5,
            context_files: vec!["src/login_controller.ts".to_string()],
            path_prefix: None,
        },
        |rel| rel == "src/secret_vault.ts",
    )
    .await
    .expect("hybrid search");

    assert_eq!(res.mode, SemanticIndexMode::Hybrid);
    assert!(res.ignored_filtered >= 1);
    assert!(
        !res.hits.iter().any(|h| h.rel_path == "src/secret_vault.ts"),
        "ignored file must never appear in hybrid search hits"
    );
    assert!(!res.hits.is_empty());
    let top_paths: Vec<&str> = res
        .hits
        .iter()
        .take(2)
        .map(|h| h.rel_path.as_str())
        .collect();
    assert!(
        top_paths.contains(&"src/token_validator.ts")
            || top_paths.contains(&"src/login_controller.ts"),
        "expected auth/token files at top of hybrid retrieval, got: {top_paths:?}"
    );
    assert!(
        res.hits[0].vector_score.is_some(),
        "hybrid hits must carry real cosine vector_score"
    );

    // Also verify FTS5-only mode produces honest `vector_score: None` (zero fake vector scores!)
    let store = WorkspaceIndexStore::open(&db_path).expect("open store");
    let fts_only = hybrid_search_with_vector(
        &store,
        "calculateOrderVat",
        "no-such-model",
        None,
        &HybridSearchOptions {
            limit: 5,
            context_files: Vec::new(),
            path_prefix: None,
        },
        |_| false,
    )
    .expect("fts5-only search");
    assert_eq!(fts_only.mode, SemanticIndexMode::Fts5Only);
    assert_eq!(fts_only.hits[0].rel_path, "src/invoice_tax.ts");
    assert!(
        fts_only.hits.iter().all(|h| h.vector_score.is_none()),
        "FTS5-only mode must never fabricate vector_score"
    );

    server_handle.abort();
}
