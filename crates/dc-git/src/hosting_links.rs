//! Web links into GitHub and GitLab (`crates/dc-git`): parses Git remote URLs and builds browser
//! URLs for a repository, a folder or a file (optionally with a line range).
//!
//! Pure string logic: no process, no network, no account. Only `https://` (and `http://` when
//! the remote itself is plain HTTP, e.g. a local self-hosted instance) ever leave this module;
//! credentials embedded in a remote URL are dropped and never end up in a link.

use dc_core::{DcError, DcErrorCode, DcResult};

use crate::pr::PullRequestProvider;

/// A remote URL reduced to what a web link needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRemote {
    /// `https` or `http`.
    pub scheme: &'static str,
    /// Host name, with `:port` for HTTP(S) remotes on a non-default port.
    pub host: String,
    /// Path below the host without `.git`, e.g. `["org", "sub", "repo"]`.
    pub segments: Vec<String>,
}

/// What a web link points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebLinkTarget<'a> {
    /// Branch name or commit hash.
    pub git_ref: &'a str,
    /// Path relative to the repository top level; `None` or empty for the repository root.
    pub path: Option<&'a str>,
    pub is_dir: bool,
    /// 1-based first line (files only).
    pub start_line: Option<usize>,
    /// 1-based last line (files only); defaults to `start_line`.
    pub end_line: Option<usize>,
}

fn invalid(message: impl Into<String>) -> DcError {
    DcError::new(DcErrorCode::InvalidInput, message)
}

fn valid_host(host: &str) -> bool {
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    !name.is_empty()
        && !name.starts_with('-')
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && port
            .is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()))
}

fn split_segments(path: &str, url: &str) -> DcResult<Vec<String>> {
    let trimmed = path.trim_matches('/');
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let trimmed = trimmed.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(invalid(format!("Remote URL has no repository path: {url}")));
    }
    let mut segments = Vec::new();
    for segment in trimmed.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(invalid(format!(
                "Unsupported repository path in remote URL: {url}"
            )));
        }
        segments.push(segment.to_string());
    }
    Ok(segments)
}

/// A host that only exists on this machine or in a private network: `localhost`,
/// `*.localhost`, `*.local`, loopback (`127.0.0.0/8`, `::1`) and the private IPv4 ranges
/// `10/8`, `172.16/12`, `192.168/16`. Links to such hosts may stay `http://`.
pub fn is_local_host(host_port: &str) -> bool {
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or_default()
    }
    .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return true;
    }
    if host == "::1" {
        return true;
    }
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_loopback() || ip.is_private(),
        Err(_) => false,
    }
}

/// Drops `user[:password]@` from an authority.
fn strip_userinfo(authority: &str) -> &str {
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
}

/// Parses an HTTPS, HTTP, SSH (`ssh://`, `git+ssh://`) or SCP-style (`git@host:owner/repo`)
/// remote URL. Every other form (`file:`, `ext::`, `git://`, local paths, ...) is refused.
pub fn parse_remote_url(url: &str) -> DcResult<ParsedRemote> {
    let url = url.trim();
    if url.is_empty() || url.chars().any(|c| c.is_control()) {
        return Err(invalid(
            "Remote URL is empty or contains control characters",
        ));
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        let scheme_lower = scheme.to_ascii_lowercase();
        let (web_scheme, keep_port) = match scheme_lower.as_str() {
            "https" => ("https", true),
            // Plain HTTP only for a local self-hosted instance; any other host gets `https`.
            "http" => {
                let authority = rest.split('/').next().unwrap_or_default();
                if is_local_host(strip_userinfo(authority)) {
                    ("http", true)
                } else {
                    ("https", true)
                }
            }
            "ssh" | "git+ssh" | "ssh+git" => ("https", false),
            _ => {
                return Err(invalid(format!(
                    "Remote URL scheme `{scheme}` cannot be opened in a browser"
                )));
            }
        };
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host_port = strip_userinfo(authority);
        let host = if keep_port {
            host_port.to_ascii_lowercase()
        } else {
            host_port
                .split(':')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
        };
        if !valid_host(&host) {
            return Err(invalid(format!("Unsupported host in remote URL: {url}")));
        }
        let path = path.split(['?', '#']).next().unwrap_or_default();
        return Ok(ParsedRemote {
            scheme: web_scheme,
            host,
            segments: split_segments(path, url)?,
        });
    }
    // SCP form `[user@]host:path`. A drive letter (`C:\...`) or a path before the colon is local.
    let Some((authority, path)) = url.split_once(':') else {
        return Err(invalid(format!("Remote URL is a local path: {url}")));
    };
    let host = strip_userinfo(authority).to_ascii_lowercase();
    if host.len() < 2 || host.contains('/') || host.contains('\\') || !valid_host(&host) {
        return Err(invalid(format!("Remote URL is not a web host: {url}")));
    }
    Ok(ParsedRemote {
        scheme: "https",
        host,
        segments: split_segments(path, url)?,
    })
}

/// GitHub for `github.com` and hosts that carry `github` as a name part (GitHub Enterprise such
/// as `github.example.com`), GitLab for hosts that carry `gitlab`. Other hosts are not guessed.
pub fn provider_for_host(host: &str) -> Option<PullRequestProvider> {
    let name = host
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let parts: Vec<&str> = name.split(['.', '-']).collect();
    if parts.contains(&"github") {
        Some(PullRequestProvider::GitHub)
    } else if parts.contains(&"gitlab") {
        Some(PullRequestProvider::GitLab)
    } else {
        None
    }
}

/// Percent-encodes one path segment: everything except `A-Z a-z 0-9 - . _ ~` (UTF-8 bytes).
pub fn encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Encodes a `/`-separated path segment by segment (the separators stay).
pub fn encode_path(path: &str) -> String {
    path.split('/')
        .filter(|segment| !segment.is_empty())
        .map(encode_path_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// `https://<host>/<owner>/<repo>` (GitHub: exactly two path segments; GitLab: at least two,
/// nested groups allowed).
pub fn repository_web_url(
    remote: &ParsedRemote,
    provider: PullRequestProvider,
) -> DcResult<String> {
    let count = remote.segments.len();
    let fits = match provider {
        PullRequestProvider::GitHub => count == 2,
        PullRequestProvider::GitLab => count >= 2,
        #[cfg(test)]
        PullRequestProvider::Mock => count >= 1,
    };
    if !fits {
        return Err(invalid(format!(
            "Remote path `{}` is not an owner/repository path",
            remote.segments.join("/")
        )));
    }
    let path = remote
        .segments
        .iter()
        .map(|s| encode_path_segment(s))
        .collect::<Vec<_>>()
        .join("/");
    Ok(format!("{}://{}/{}", remote.scheme, remote.host, path))
}

/// Builds the browser URL for a repository root, a folder or a file at `target.git_ref`.
pub fn build_web_url(
    remote: &ParsedRemote,
    provider: PullRequestProvider,
    target: &WebLinkTarget<'_>,
) -> DcResult<String> {
    let git_ref = target.git_ref.trim();
    if git_ref.is_empty() || git_ref.starts_with('-') || git_ref.chars().any(char::is_control) {
        return Err(invalid("A branch or commit is required for a web link"));
    }
    let base = repository_web_url(remote, provider)?;
    let path = target
        .path
        .map(|p| p.trim_matches('/'))
        .filter(|p| !p.is_empty() && *p != ".");
    let is_file = path.is_some() && !target.is_dir;
    let kind = if is_file { "blob" } else { "tree" };
    let infix = match provider {
        PullRequestProvider::GitLab => "/-/",
        _ => "/",
    };
    let mut url = format!("{base}{infix}{kind}/{}", encode_path(git_ref));
    if let Some(path) = path {
        url.push('/');
        url.push_str(&encode_path(path));
    }
    if is_file && let Some(start) = target.start_line {
        let end = target.end_line.unwrap_or(start);
        if start == 0 || end < start {
            return Err(invalid(format!("Invalid line range {start}-{end}")));
        }
        url.push_str(&format!("#L{start}"));
        if end > start {
            match provider {
                PullRequestProvider::GitLab => url.push_str(&format!("-{end}")),
                _ => url.push_str(&format!("-L{end}")),
            }
        }
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GH: PullRequestProvider = PullRequestProvider::GitHub;
    const GL: PullRequestProvider = PullRequestProvider::GitLab;

    fn file(git_ref: &str, path: &str, lines: Option<(usize, usize)>) -> WebLinkTarget<'static> {
        WebLinkTarget {
            git_ref: Box::leak(git_ref.to_string().into_boxed_str()),
            path: Some(Box::leak(path.to_string().into_boxed_str())),
            is_dir: false,
            start_line: lines.map(|l| l.0),
            end_line: lines.map(|l| l.1),
        }
    }

    #[test]
    fn parses_github_https_ssh_and_scp_remotes_to_the_same_repository() {
        for url in [
            "https://github.com/octo/hello.git",
            "https://github.com/octo/hello",
            "https://github.com/octo/hello/",
            "ssh://git@github.com/octo/hello.git",
            "ssh://git@github.com:22/octo/hello.git",
            "git+ssh://git@github.com/octo/hello.git",
            "git@github.com:octo/hello.git",
            "github.com:octo/hello",
        ] {
            let remote = parse_remote_url(url).unwrap_or_else(|e| panic!("{url}: {e}"));
            assert_eq!(remote.scheme, "https", "{url}");
            assert_eq!(remote.host, "github.com", "{url}");
            assert_eq!(remote.segments, ["octo", "hello"], "{url}");
            assert_eq!(provider_for_host(&remote.host), Some(GH));
            assert_eq!(
                repository_web_url(&remote, GH).expect("repo url"),
                "https://github.com/octo/hello"
            );
        }
    }

    #[test]
    fn credentials_in_a_remote_never_reach_the_link() {
        let remote =
            parse_remote_url("https://user:ghp_secretToken123@github.com/octo/hello.git").unwrap();
        let url = build_web_url(&remote, GH, &file("main", "a.txt", None)).unwrap();
        assert_eq!(url, "https://github.com/octo/hello/blob/main/a.txt");
        assert!(!url.contains("secret") && !url.contains("user"));
    }

    #[test]
    fn github_enterprise_on_a_custom_host_and_port() {
        let remote = parse_remote_url("https://git.corp.example:8443/team/app.git").unwrap();
        assert_eq!(remote.host, "git.corp.example:8443");
        // Not guessed from the host name, but the builder works once the provider is known.
        assert_eq!(provider_for_host(&remote.host), None);
        assert_eq!(
            build_web_url(&remote, GH, &file("main", "src/a.ts", Some((3, 3)))).unwrap(),
            "https://git.corp.example:8443/team/app/blob/main/src/a.ts#L3"
        );
        let ghe = parse_remote_url("git@github.example.com:team/app.git").unwrap();
        assert_eq!(provider_for_host(&ghe.host), Some(GH));
        // An SSH port never becomes part of the web URL.
        let ssh = parse_remote_url("ssh://git@github.example.com:2222/team/app.git").unwrap();
        assert_eq!(ssh.host, "github.example.com");
    }

    #[test]
    fn gitlab_nested_groups_files_folders_and_line_ranges() {
        let remote = parse_remote_url("git@gitlab.com:org/sub/group/repo.git").unwrap();
        assert_eq!(provider_for_host(&remote.host), Some(GL));
        assert_eq!(
            build_web_url(&remote, GL, &file("main", "src/app.ts", Some((10, 25)))).unwrap(),
            "https://gitlab.com/org/sub/group/repo/-/blob/main/src/app.ts#L10-25"
        );
        assert_eq!(
            build_web_url(&remote, GL, &file("main", "src/app.ts", Some((7, 7)))).unwrap(),
            "https://gitlab.com/org/sub/group/repo/-/blob/main/src/app.ts#L7"
        );
        let folder = WebLinkTarget {
            git_ref: "main",
            path: Some("src/lib"),
            is_dir: true,
            start_line: Some(1),
            end_line: Some(2),
        };
        assert_eq!(
            build_web_url(&remote, GL, &folder).unwrap(),
            "https://gitlab.com/org/sub/group/repo/-/tree/main/src/lib"
        );
        // Plain HTTP stays only for local self-hosted instances.
        for (url, scheme) in [
            ("http://gitlab.example.com/team/repo.git", "https"),
            ("http://localhost:8929/team/repo.git", "http"),
            ("http://gitlab.localhost/team/repo.git", "http"),
            ("http://127.0.0.1:8080/team/repo.git", "http"),
            ("http://192.168.1.20/team/repo.git", "http"),
            ("http://10.0.0.5/team/repo.git", "http"),
            ("http://172.20.0.2/team/repo.git", "http"),
            ("http://172.32.0.2/team/repo.git", "https"),
            ("http://8.8.8.8/team/repo.git", "https"),
        ] {
            assert_eq!(parse_remote_url(url).unwrap().scheme, scheme, "{url}");
        }
        let self_hosted = parse_remote_url("http://gitlab.local:8080/team/repo.git").unwrap();
        assert_eq!(self_hosted.scheme, "http");
        assert_eq!(provider_for_host(&self_hosted.host), Some(GL));
        assert_eq!(
            repository_web_url(&self_hosted, GL).unwrap(),
            "http://gitlab.local:8080/team/repo"
        );
    }

    #[test]
    fn github_files_folders_root_and_line_ranges() {
        let remote = parse_remote_url("git@github.com:octo/hello.git").unwrap();
        assert_eq!(
            build_web_url(&remote, GH, &file("main", "src/app.ts", Some((10, 25)))).unwrap(),
            "https://github.com/octo/hello/blob/main/src/app.ts#L10-L25"
        );
        assert_eq!(
            build_web_url(&remote, GH, &file("main", "src/app.ts", Some((4, 4)))).unwrap(),
            "https://github.com/octo/hello/blob/main/src/app.ts#L4"
        );
        let folder = WebLinkTarget {
            git_ref: "main",
            path: Some("site/"),
            is_dir: true,
            start_line: None,
            end_line: None,
        };
        assert_eq!(
            build_web_url(&remote, GH, &folder).unwrap(),
            "https://github.com/octo/hello/tree/main/site"
        );
        let root = WebLinkTarget {
            git_ref: "0123456789abcdef0123456789abcdef01234567",
            path: None,
            is_dir: true,
            start_line: None,
            end_line: None,
        };
        assert_eq!(
            build_web_url(&remote, GH, &root).unwrap(),
            "https://github.com/octo/hello/tree/0123456789abcdef0123456789abcdef01234567"
        );
        assert!(build_web_url(&remote, GH, &file("main", "a.ts", Some((5, 2)))).is_err());
        assert!(build_web_url(&remote, GH, &file("main", "a.ts", Some((0, 2)))).is_err());
        assert!(build_web_url(&remote, GH, &file("--evil", "a.ts", None)).is_err());
    }

    #[test]
    fn encodes_spaces_hashes_queries_and_unicode_per_segment() {
        let remote = parse_remote_url("https://github.com/octo/hello").unwrap();
        assert_eq!(
            build_web_url(
                &remote,
                GH,
                &file("feature/über", "docs/my file#1?.md", Some((1, 2)))
            )
            .unwrap(),
            "https://github.com/octo/hello/blob/feature/%C3%BCber/docs/my%20file%231%3F.md#L1-L2"
        );
        assert_eq!(encode_path_segment("a&b+c=d"), "a%26b%2Bc%3Dd");
        assert_eq!(encode_path("a//b/"), "a/b");
    }

    #[test]
    fn refuses_non_web_protocols_local_paths_and_odd_hosts() {
        for url in [
            "file:///tmp/repo.git",
            "ext::sh -c touch% /tmp/pwned",
            "javascript:alert(1)//github.com/a/b",
            "git://github.com/octo/hello.git",
            "/home/me/repo.git",
            "C:\\repos\\hello.git",
            "../relative/repo",
            "https://github.com/",
            "https://exa mple.com/a/b",
            "https://github.com/octo/../hello",
            "https://-evil.com/a/b",
            "",
        ] {
            assert!(parse_remote_url(url).is_err(), "{url} must be refused");
        }
    }

    #[test]
    fn rejects_paths_that_are_not_owner_and_repository() {
        let one = parse_remote_url("https://github.com/onlyowner").unwrap();
        assert!(repository_web_url(&one, GH).is_err());
        let three = parse_remote_url("https://github.com/a/b/c").unwrap();
        assert!(repository_web_url(&three, GH).is_err());
        assert!(repository_web_url(&three, GL).is_ok());
    }
}
