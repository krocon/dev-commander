//! Create Gist / GitLab Snippet support (`crates/dc-git`): input validation, secure CLI command
//! specification (`gh gist create` / `glab snippet create` with stdin streaming and zero token
//! exposure), and deterministic mock creation for browser mode and tests.

use std::io::Write;
use std::process::{Command, Stdio};

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};

const MAX_GIST_CONTENT_BYTES: usize = 10 * 1024 * 1024;
const MAX_GIST_DESCRIPTION_LEN: usize = 500;

/// Supported snippet/gist hosting providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum GistProvider {
    #[default]
    GitHubGist,
    GitLabSnippet,
}

/// Visibility for newly created gists/snippets; defaults safely to `Secret`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum GistVisibility {
    #[default]
    Secret,
    Public,
}

/// User request payload for `Create Gist...`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CreateGistRequest {
    #[serde(default)]
    pub provider: GistProvider,
    pub file_name: String,
    pub content: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub visibility: GistVisibility,
    #[serde(default)]
    pub open_in_browser: bool,
    #[serde(default = "default_true")]
    pub copy_url: bool,
}

/// Result metadata returned after creating a gist or snippet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CreateGistResult {
    pub id: String,
    pub url: String,
    pub provider: GistProvider,
    pub visibility: GistVisibility,
    pub file_name: String,
    pub is_mock: bool,
}

/// Pure, testable CLI command specification for `gh gist create` / `glab snippet create`.
///
/// Content is piped via `stdin_content` rather than argv, and authentication relies on the user's
/// local CLI session so tokens are never passed on command lines or written to logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GistCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub stdin_content: String,
    pub provider: GistProvider,
}

/// Validates a `CreateGistRequest` before invoking a CLI or mock provider.
pub fn validate_gist_request(req: &CreateGistRequest) -> DcResult<()> {
    let file_name = req.file_name.trim();
    if file_name.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Gist file name must not be empty",
        ));
    }
    if file_name.contains(['/', '\\']) || file_name.contains("..") {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Gist file name must be a single filename without path separators",
        ));
    }
    if file_name.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Gist file name must not contain control characters",
        ));
    }

    if req.content.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Gist content must not be empty",
        ));
    }
    if req.content.len() > MAX_GIST_CONTENT_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Gist content exceeds the 10 MiB safety limit",
        ));
    }

    if req.description.chars().count() > MAX_GIST_DESCRIPTION_LEN {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Gist description exceeds 500 characters",
        ));
    }
    if req
        .description
        .chars()
        .any(|c| c == '\0' || c == '\r' || c == '\n')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Gist description must be a single line without control characters",
        ));
    }

    Ok(())
}

/// Builds a token-free CLI command specification (`gh gist create` or `glab snippet create`).
pub fn build_gist_cli_command(req: &CreateGistRequest) -> DcResult<GistCommandSpec> {
    validate_gist_request(req)?;
    let file_name = req.file_name.trim().to_string();
    let description = req.description.trim();

    match req.provider {
        GistProvider::GitHubGist => {
            let mut args = vec![
                "gist".to_string(),
                "create".to_string(),
                "--filename".to_string(),
                file_name,
            ];
            if !description.is_empty() {
                args.push("--desc".to_string());
                args.push(description.to_string());
            }
            if req.visibility == GistVisibility::Public {
                args.push("--public".to_string());
            }
            args.push("-".to_string());

            Ok(GistCommandSpec {
                program: "gh".to_string(),
                args,
                stdin_content: req.content.clone(),
                provider: GistProvider::GitHubGist,
            })
        }
        GistProvider::GitLabSnippet => {
            let title = if description.is_empty() {
                file_name.clone()
            } else {
                description.to_string()
            };
            let visibility_flag = match req.visibility {
                GistVisibility::Secret => "private",
                GistVisibility::Public => "public",
            };
            let args = vec![
                "snippet".to_string(),
                "create".to_string(),
                "--filename".to_string(),
                file_name,
                "--title".to_string(),
                title,
                "--visibility".to_string(),
                visibility_flag.to_string(),
                "-".to_string(),
            ];

            Ok(GistCommandSpec {
                program: "glab".to_string(),
                args,
                stdin_content: req.content.clone(),
                provider: GistProvider::GitLabSnippet,
            })
        }
    }
}

/// Executes the real provider CLI (`gh gist create` or `glab snippet create`), streaming content
/// over stdin without exposing tokens on argv and returning actionable errors when the CLI is
/// missing or unauthenticated. Never silently falls back to mock URLs.
pub fn execute_create_gist(req: &CreateGistRequest) -> DcResult<CreateGistResult> {
    let spec = build_gist_cli_command(req)?;
    let file_name = req.file_name.trim().to_string();

    let mut child = Command::new(&spec.program)
        .args(&spec.args)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                let install_hint = match req.provider {
                    GistProvider::GitHubGist => {
                        "GitHub CLI (`gh`) not found in PATH. Install `gh` and run `gh auth login`."
                    }
                    GistProvider::GitLabSnippet => {
                        "GitLab CLI (`glab`) not found in PATH. Install `glab` and run `glab auth login`."
                    }
                };
                DcError::new(DcErrorCode::NotFound, install_hint)
            } else {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to launch `{}`: {err}", spec.program),
                )
            }
        })?;

    let writer_handle = child.stdin.take().map(|mut stdin| {
        let payload = spec.stdin_content.into_bytes();
        std::thread::spawn(move || stdin.write_all(&payload))
    });

    let output = child.wait_with_output().map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed waiting for `{}`: {err}", spec.program),
        )
    })?;

    if let Some(handle) = writer_handle {
        match handle.join() {
            Ok(Ok(())) => {}
            Ok(Err(_)) if !output.status.success() => {}
            Ok(Err(err)) => {
                return Err(DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed writing gist content to `{}`: {err}", spec.program),
                ));
            }
            Err(_) => {
                return Err(DcError::new(
                    DcErrorCode::Internal,
                    "Gist stdin writer thread panicked",
                ));
            }
        }
    }

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !output.status.success() {
        let combined = if stderr.is_empty() { stdout } else { stderr };
        let lower = combined.to_ascii_lowercase();
        let code = if lower.contains("auth") || lower.contains("login") || lower.contains("401") {
            DcErrorCode::PermissionDenied
        } else {
            DcErrorCode::Internal
        };
        let hint = if code == DcErrorCode::PermissionDenied {
            match req.provider {
                GistProvider::GitHubGist => {
                    format!("GitHub CLI is not authenticated (run `gh auth login`): {combined}")
                }
                GistProvider::GitLabSnippet => {
                    format!("GitLab CLI is not authenticated (run `glab auth login`): {combined}")
                }
            }
        } else {
            combined
        };
        return Err(DcError::new(code, hint));
    }

    let url = extract_first_https_url(&stdout)
        .or_else(|| extract_first_https_url(&stderr))
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::Internal,
                format!(
                    "`{}` succeeded but did not return a gist URL: {stdout}",
                    spec.program
                ),
            )
        })?;
    let id = url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("gist")
        .to_string();

    Ok(CreateGistResult {
        id,
        url,
        provider: req.provider,
        visibility: req.visibility,
        file_name,
        is_mock: false,
    })
}

fn extract_first_https_url(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let clean = token.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | ',' | '.'));
        if clean.starts_with("https://") || clean.starts_with("http://") {
            return Some(clean.to_string());
        }
    }
    None
}

/// Deterministic mock gist/snippet creator for unit tests only.
#[cfg(test)]
pub fn create_gist_mock(req: &CreateGistRequest) -> DcResult<CreateGistResult> {
    validate_gist_request(req)?;
    let file_name = req.file_name.trim().to_string();
    let hash = fnv1a_64_hash(req.provider, &file_name, &req.content);

    let (id, url) = match req.provider {
        GistProvider::GitHubGist => {
            let hex_id = format!("{hash:016x}");
            let url = format!("https://gist.github.com/dev-commander-mock/{hex_id}");
            (hex_id, url)
        }
        GistProvider::GitLabSnippet => {
            let numeric_id = (hash % 900_000) + 100_000;
            let id = numeric_id.to_string();
            let url = format!("https://gitlab.com/-/snippets/{id}");
            (id, url)
        }
    };

    Ok(CreateGistResult {
        id,
        url,
        provider: req.provider,
        visibility: req.visibility,
        file_name,
        is_mock: true,
    })
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
fn fnv1a_64_hash(provider: GistProvider, file_name: &str, content: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let prime: u64 = 0x0000_0100_0000_01b3;

    let provider_tag: u8 = match provider {
        GistProvider::GitHubGist => 1,
        GistProvider::GitLabSnippet => 2,
    };
    hash ^= u64::from(provider_tag);
    hash = hash.wrapping_mul(prime);

    for byte in file_name
        .as_bytes()
        .iter()
        .chain(b"\0")
        .chain(content.as_bytes())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(prime);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request() -> CreateGistRequest {
        CreateGistRequest {
            provider: GistProvider::GitHubGist,
            file_name: "example.rs".to_string(),
            content: "fn main() { println!(\"hello\"); }\n".to_string(),
            description: "Quick Rust snippet".to_string(),
            visibility: GistVisibility::default(),
            open_in_browser: false,
            copy_url: true,
        }
    }

    #[test]
    fn defaults_visibility_to_secret_and_validates_inputs() {
        assert_eq!(GistVisibility::default(), GistVisibility::Secret);

        let valid = sample_request();
        validate_gist_request(&valid).expect("valid request");

        let mut bad_name = sample_request();
        bad_name.file_name = "../secret.txt".to_string();
        assert_eq!(
            validate_gist_request(&bad_name)
                .expect_err("path traversal")
                .code,
            DcErrorCode::InvalidPath
        );

        let mut empty_content = sample_request();
        empty_content.content = "   \n\t ".to_string();
        assert_eq!(
            validate_gist_request(&empty_content)
                .expect_err("empty content")
                .code,
            DcErrorCode::InvalidInput
        );
    }

    #[test]
    fn builds_github_and_gitlab_cli_commands_without_tokens() {
        let secret_gh = sample_request();
        let gh_spec = build_gist_cli_command(&secret_gh).expect("build gh command");
        assert_eq!(gh_spec.program, "gh");
        assert!(gh_spec.args.contains(&"gist".to_string()));
        assert!(gh_spec.args.contains(&"create".to_string()));
        assert!(!gh_spec.args.contains(&"--public".to_string()));
        assert_eq!(gh_spec.args.last().map(String::as_str), Some("-"));
        assert_eq!(gh_spec.stdin_content, secret_gh.content);

        let mut public_gh = sample_request();
        public_gh.visibility = GistVisibility::Public;
        let pub_spec = build_gist_cli_command(&public_gh).expect("build public gh");
        assert!(pub_spec.args.contains(&"--public".to_string()));

        let mut gitlab_req = sample_request();
        gitlab_req.provider = GistProvider::GitLabSnippet;
        let glab_spec = build_gist_cli_command(&gitlab_req).expect("build glab");
        assert_eq!(glab_spec.program, "glab");
        assert_eq!(
            glab_spec.args,
            vec![
                "snippet",
                "create",
                "--filename",
                "example.rs",
                "--title",
                "Quick Rust snippet",
                "--visibility",
                "private",
                "-",
            ]
        );
    }

    #[test]
    fn creates_deterministic_mock_gists_for_github_and_gitlab() {
        let gh_req = sample_request();
        let first = create_gist_mock(&gh_req).expect("mock gh 1");
        let second = create_gist_mock(&gh_req).expect("mock gh 2");
        assert_eq!(first, second);
        assert!(first.is_mock);
        assert_eq!(first.visibility, GistVisibility::Secret);
        assert!(
            first
                .url
                .starts_with("https://gist.github.com/dev-commander-mock/")
        );

        let mut gl_req = sample_request();
        gl_req.provider = GistProvider::GitLabSnippet;
        let gl_res = create_gist_mock(&gl_req).expect("mock gitlab");
        assert!(gl_res.url.starts_with("https://gitlab.com/-/snippets/"));
        assert_eq!(gl_res.provider, GistProvider::GitLabSnippet);
    }
}
