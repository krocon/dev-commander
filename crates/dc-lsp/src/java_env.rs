//! Cross-platform JDK, Eclipse `jdtls`, and Java build-tool (Maven/Gradle) discovery
//! with isolated per-workspace `-data` cache directories and Workspace Trust enforcement.

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Minimum Java major version required by modern Eclipse `jdtls` builds.
pub const MIN_JDTLS_JAVA_MAJOR: u32 = 17;

/// Cross-platform installation hint for Eclipse `jdtls`.
pub const JDTLS_INSTALL_HINT: &str =
    "brew install jdtls  # or download Eclipse JDT Language Server (requires JDK 17+)";

/// Detected Java project build system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JavaBuildTool {
    Maven,
    Gradle,
    MavenAndGradle,
    Unmanaged,
}

/// Discovered JDK installation details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JdkInstallation {
    pub java_home: String,
    pub java_binary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_string: Option<String>,
    pub source: String,
    pub supported: bool,
}

/// How Eclipse `jdtls` is invoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JdtlsLaunchMode {
    WrapperScript,
    EquinoxLauncherJar,
}

/// Discovered Eclipse `jdtls` installation details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JdtlsInstallation {
    pub mode: JdtlsLaunchMode,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher_jar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    pub source: String,
}

/// Complete Java toolchain, build system, cache, and Workspace Trust summary for a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaEnvironmentInfo {
    pub workspace_root: String,
    pub workspace_trusted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jdk: Option<JdkInstallation>,
    pub jdk_version_valid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jdtls: Option<JdtlsInstallation>,
    pub build_tool: JavaBuildTool,
    pub maven_import_enabled: bool,
    pub gradle_import_enabled: bool,
    pub data_dir: String,
    pub ready: bool,
    pub install_hint: String,
    pub warnings: Vec<String>,
}

/// Optional deterministic `java -version` output resolver used in unit tests.
pub type JavaVersionProbe<'a> = &'a dyn Fn(&Path) -> Option<String>;

/// Deterministic probe overrides for unit tests (avoids reading or mutating host env/paths).
#[derive(Default)]
pub struct JavaEnvProbeConfig<'a> {
    pub java_home: Option<&'a Path>,
    pub path_env: Option<&'a OsStr>,
    pub home_dir: Option<&'a Path>,
    pub jvm_search_dirs: Vec<PathBuf>,
    pub jdtls_search_dirs: Vec<PathBuf>,
    pub custom_jdtls_path: Option<&'a Path>,
    pub cache_base_dir: Option<&'a Path>,
    /// Optional deterministic version resolver for tests instead of spawning `java -version`.
    pub version_probe: Option<JavaVersionProbe<'a>>,
}

/// Parses the Java major version and raw version string from `java -version` output.
///
/// Supports modern versions (`openjdk version "21.0.4"`, `java version "17.0.10"`,
/// `openjdk 21 2023-09-19`) and legacy `1.x` versions (`java version "1.8.0_392"` -> `8`).
#[must_use]
pub fn parse_java_major_version(output: &str) -> Option<(u32, String)> {
    // 1. Prefer quoted version string: `version "21.0.4"` or `version "1.8.0_392"`.
    for line in output.lines() {
        if let Some(first_quote) = line.find('"') {
            let rest = &line[first_quote + 1..];
            if let Some(end_quote) = rest.find('"') {
                let raw = rest[..end_quote].trim();
                if let Some(major) = extract_major_from_version_token(raw) {
                    return Some((major, raw.to_owned()));
                }
            }
        }
    }

    // 2. Fallback: `openjdk 21 ...` or `java 17.0.1 ...`.
    for line in output.lines() {
        let mut tokens = line.split_whitespace();
        let Some(first) = tokens.next() else {
            continue;
        };
        if matches!(
            first.to_ascii_lowercase().as_str(),
            "openjdk" | "java" | "graalvm"
        ) && let Some(next_tok) = tokens.next()
        {
            let candidate = if next_tok.eq_ignore_ascii_case("version") {
                tokens.next().unwrap_or("")
            } else {
                next_tok
            };
            let cleaned = candidate.trim_matches('"');
            if let Some(major) = extract_major_from_version_token(cleaned) {
                return Some((major, cleaned.to_owned()));
            }
        }
    }
    None
}

fn extract_major_from_version_token(token: &str) -> Option<u32> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = trimmed.split(['.', '-', '_', '+']);
    let first = parts.next()?.parse::<u32>().ok()?;
    if first == 1 {
        // Legacy Java 1.8 -> 8
        parts.next().and_then(|p| p.parse::<u32>().ok()).or(Some(1))
    } else if first >= 2 {
        Some(first)
    } else {
        None
    }
}

/// Returns the default OS cache directory for Dev Commander.
#[must_use]
pub fn default_os_cache_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home).join("Library").join("Caches");
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local);
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg);
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home).join(".cache");
        }
    }
    std::env::temp_dir()
}

/// Computes the deterministic, collision-free Eclipse `jdtls` `-data` directory for
/// `workspace_root`: `<cache_dir>/dev-commander/jdtls/<sha256_prefix_16>`.
#[must_use]
pub fn compute_jdtls_data_dir(
    workspace_root: &Path,
    cache_base_override: Option<&Path>,
) -> PathBuf {
    let normalized = dc_core::canonicalize(workspace_root)
        .unwrap_or_else(|_| workspace_root.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/");

    let digest = Sha256::digest(normalized.as_bytes());
    let mut prefix = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut prefix, "{byte:02x}");
    }

    let base = cache_base_override
        .map(Path::to_path_buf)
        .unwrap_or_else(default_os_cache_dir);
    base.join("dev-commander").join("jdtls").join(prefix)
}

/// Removes the isolated `jdtls` `-data` workspace cache directory if it exists.
///
/// Returns `Ok(true)` if the directory existed and was removed, or `Ok(false)` if it did not exist.
pub fn clean_java_workspace_cache(
    workspace_root: &Path,
    cache_base_override: Option<&Path>,
) -> DcResult<bool> {
    let base = cache_base_override
        .map(Path::to_path_buf)
        .unwrap_or_else(default_os_cache_dir);
    let jdtls_root = base.join("dev-commander").join("jdtls");
    let target = compute_jdtls_data_dir(workspace_root, Some(&base));

    if !target.starts_with(&jdtls_root) || target == jdtls_root {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Refusing to remove Java cache outside dev-commander/jdtls",
            &target,
        ));
    }

    if !target.exists() {
        return Ok(false);
    }

    std::fs::remove_dir_all(&target).map_err(|err| DcError::from_io(err, &target))?;
    Ok(true)
}

/// Detects Maven (`pom.xml`) and/or Gradle (`build.gradle`, `build.gradle.kts`, `settings.gradle`)
/// markers passively by filesystem inspection only — NEVER executes `mvnw` or `gradlew`.
#[must_use]
pub fn detect_java_build_tool(workspace_root: &Path) -> JavaBuildTool {
    let has_maven = workspace_root.join("pom.xml").is_file();
    let has_gradle = workspace_root.join("build.gradle").is_file()
        || workspace_root.join("build.gradle.kts").is_file()
        || workspace_root.join("settings.gradle").is_file()
        || workspace_root.join("settings.gradle.kts").is_file();

    match (has_maven, has_gradle) {
        (true, true) => JavaBuildTool::MavenAndGradle,
        (true, false) => JavaBuildTool::Maven,
        (false, true) => JavaBuildTool::Gradle,
        (false, false) => JavaBuildTool::Unmanaged,
    }
}

/// Builds the Eclipse `jdtls` `java` settings payload while strictly enforcing Workspace Trust.
///
/// In untrusted workspaces (`workspace_trusted == false`), Maven/Gradle imports and autobuild
/// are ALWAYS disabled (`false`) to prevent build-script code execution.
#[must_use]
pub fn java_lsp_settings_json(workspace_trusted: bool) -> Value {
    json!({
        "autobuild": {
            "enabled": workspace_trusted
        },
        "completion": {
            "importOrder": ["java", "javax", "org", "com", ""],
            "guessMethodArguments": true,
            "favoriteStaticMembers": [
                "org.junit.jupiter.api.Assertions.*",
                "java.util.Objects.requireNonNull"
            ]
        },
        "import": {
            "maven": {
                "enabled": workspace_trusted
            },
            "gradle": {
                "enabled": workspace_trusted,
                "wrapper": {
                    "enabled": false
                }
            },
            "exclusions": [
                "**/node_modules/**",
                "**/.metadata/**",
                "**/archetype-resources/**",
                "**/META-INF/maven/**"
            ]
        },
        "signatureHelp": {
            "enabled": true
        },
        "inlayHints": {
            "parameterNames": {
                "enabled": "all"
            }
        },
        "sources": {
            "organizeImports": {
                "starThreshold": 99,
                "staticStarThreshold": 99
            }
        }
    })
}

/// Detects the full Java environment (JDK >= 17, `jdtls`, Maven/Gradle, isolated `-data` cache)
/// for `workspace_root` using host OS environment conventions.
#[must_use]
pub fn detect_java_environment(
    workspace_root: &Path,
    workspace_trusted: bool,
) -> JavaEnvironmentInfo {
    let java_home = std::env::var_os("JAVA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let path_env = std::env::var_os("PATH");
    let home_dir = current_home_dir();

    let probe = JavaEnvProbeConfig {
        java_home: java_home.as_deref(),
        path_env: path_env.as_deref(),
        home_dir: home_dir.as_deref(),
        jvm_search_dirs: default_jvm_search_dirs(),
        jdtls_search_dirs: default_jdtls_search_dirs(home_dir.as_deref()),
        custom_jdtls_path: None,
        cache_base_dir: None,
        version_probe: None,
    };
    detect_java_environment_with_probe(workspace_root, workspace_trusted, &probe)
}

/// Deterministic Java environment detection using explicit [`JavaEnvProbeConfig`] inputs.
#[must_use]
pub fn detect_java_environment_with_probe(
    workspace_root: &Path,
    workspace_trusted: bool,
    probe: &JavaEnvProbeConfig<'_>,
) -> JavaEnvironmentInfo {
    let build_tool = detect_java_build_tool(workspace_root);
    let data_dir = compute_jdtls_data_dir(workspace_root, probe.cache_base_dir);
    let jdk = discover_best_jdk(probe);
    let jdk_version_valid = jdk.as_ref().is_some_and(|j| j.supported);
    let jdtls = discover_jdtls(probe, jdk.as_ref());

    let maven_import_enabled = workspace_trusted
        && matches!(
            build_tool,
            JavaBuildTool::Maven | JavaBuildTool::MavenAndGradle
        );
    let gradle_import_enabled = workspace_trusted
        && matches!(
            build_tool,
            JavaBuildTool::Gradle | JavaBuildTool::MavenAndGradle
        );

    let mut warnings = Vec::new();
    if jdk.is_none() {
        warnings.push(
            "No JDK found (checked JAVA_HOME, SDKMAN, OS JVM directories, and PATH). Install JDK 17+."
                .to_owned(),
        );
    } else if !jdk_version_valid {
        let found_ver = jdk
            .as_ref()
            .and_then(|j| j.major_version)
            .map(|v| format!("Java {v}"))
            .unwrap_or_else(|| "unknown version".to_owned());
        warnings.push(format!(
            "Detected {found_ver}, but Eclipse jdtls requires JDK {MIN_JDTLS_JAVA_MAJOR}+."
        ));
    }
    if jdtls.is_none() {
        warnings.push(format!(
            "Eclipse jdtls not found. Install via: {JDTLS_INSTALL_HINT}"
        ));
    }
    if !workspace_trusted
        && matches!(
            build_tool,
            JavaBuildTool::Maven | JavaBuildTool::Gradle | JavaBuildTool::MavenAndGradle
        )
    {
        warnings.push(
            "Workspace is in Restricted Mode: Maven/Gradle automatic import is disabled until you trust this folder."
                .to_owned(),
        );
    }

    let ready = jdk_version_valid && jdtls.is_some();

    JavaEnvironmentInfo {
        workspace_root: workspace_root.to_string_lossy().into_owned(),
        workspace_trusted,
        jdk,
        jdk_version_valid,
        jdtls,
        build_tool,
        maven_import_enabled,
        gradle_import_enabled,
        data_dir: data_dir.to_string_lossy().into_owned(),
        ready,
        install_hint: JDTLS_INSTALL_HINT.to_owned(),
        warnings,
    }
}

/// Builds the stdio launch command and arguments for Eclipse `jdtls` from a detected
/// [`JavaEnvironmentInfo`], always attaching `-data <isolated_dir>`.
#[must_use]
pub fn build_jdtls_launch_command(env: &JavaEnvironmentInfo) -> Option<(PathBuf, Vec<String>)> {
    let jdtls = env.jdtls.as_ref()?;
    match jdtls.mode {
        JdtlsLaunchMode::WrapperScript => Some((
            PathBuf::from(&jdtls.command),
            vec!["-data".to_owned(), env.data_dir.clone()],
        )),
        JdtlsLaunchMode::EquinoxLauncherJar => {
            let jar = jdtls.launcher_jar.as_ref()?;
            let mut args = vec![
                "-Declipse.application=org.eclipse.jdt.ls.core.id1".to_owned(),
                "-Dosgi.bundles.defaultStartLevel=4".to_owned(),
                "-Declipse.product=org.eclipse.jdt.ls.core.product".to_owned(),
                "-Dlog.level=ALL".to_owned(),
                "-Xms256m".to_owned(),
                "-jar".to_owned(),
                jar.clone(),
            ];
            if let Some(cfg) = &jdtls.config_dir {
                args.push("-configuration".to_owned());
                args.push(cfg.clone());
            }
            args.push("-data".to_owned());
            args.push(env.data_dir.clone());
            Some((PathBuf::from(&jdtls.command), args))
        }
    }
}

fn current_home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

fn default_jvm_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/Library/Java/JavaVirtualMachines"));
        if let Some(home) = current_home_dir() {
            dirs.push(home.join("Library/Java/JavaVirtualMachines"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        dirs.push(PathBuf::from("/usr/lib/jvm"));
        dirs.push(PathBuf::from("/usr/java"));
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(pf) = std::env::var_os("ProgramFiles").filter(|v| !v.is_empty()) {
            let base = PathBuf::from(pf);
            dirs.push(base.join("Java"));
            dirs.push(base.join("Eclipse Adoptium"));
            dirs.push(base.join("Microsoft"));
        }
    }
    dirs
}

fn default_jdtls_search_dirs(home_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/opt/homebrew/opt/jdtls/libexec"));
        dirs.push(PathBuf::from("/usr/local/opt/jdtls/libexec"));
    }
    #[cfg(target_os = "linux")]
    {
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/usr/share/java/jdtls"));
        dirs.push(PathBuf::from("/opt/jdtls"));
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(pf) = std::env::var_os("ProgramFiles").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(pf).join("jdtls"));
        }
    }
    if let Some(home) = home_dir {
        dirs.push(home.join(".local/share/jdtls/bin"));
        dirs.push(home.join(".local/share/jdtls"));
    }
    dirs
}

fn java_executable_name() -> &'static str {
    #[cfg(windows)]
    {
        "java.exe"
    }
    #[cfg(not(windows))]
    {
        "java"
    }
}

fn jdtls_config_subdir_name() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "config_mac"
    }
    #[cfg(target_os = "windows")]
    {
        "config_win"
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "config_linux"
    }
}

fn probe_java_version(java_bin: &Path, probe: &JavaEnvProbeConfig<'_>) -> Option<(u32, String)> {
    if let Some(resolver) = probe.version_probe {
        let output = resolver(java_bin)?;
        return parse_java_major_version(&output);
    }
    let output = Command::new(java_bin).arg("-version").output().ok()?;
    // `java -version` historically writes to stderr.
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stderr}\n{stdout}");
    parse_java_major_version(&combined)
}

fn build_jdk_record(
    java_home: PathBuf,
    java_binary: PathBuf,
    source: &str,
    probe: &JavaEnvProbeConfig<'_>,
) -> JdkInstallation {
    let parsed = probe_java_version(&java_binary, probe);
    let major_version = parsed.as_ref().map(|(m, _)| *m);
    let version_string = parsed.map(|(_, s)| s);
    let supported = major_version.is_some_and(|m| m >= MIN_JDTLS_JAVA_MAJOR);
    JdkInstallation {
        java_home: java_home.to_string_lossy().into_owned(),
        java_binary: java_binary.to_string_lossy().into_owned(),
        major_version,
        version_string,
        source: source.to_owned(),
        supported,
    }
}

fn discover_best_jdk(probe: &JavaEnvProbeConfig<'_>) -> Option<JdkInstallation> {
    let mut candidates: Vec<(PathBuf, PathBuf, &'static str)> = Vec::new();
    let java_exe = java_executable_name();

    // 1. JAVA_HOME
    if let Some(jh) = probe.java_home {
        let bin = jh.join("bin").join(java_exe);
        if bin.is_file() {
            candidates.push((jh.to_path_buf(), bin, "JAVA_HOME"));
        }
    }

    // 2. SDKMAN (~/.sdkman/candidates/java/current)
    if let Some(home) = probe.home_dir {
        let sdkman_home = home.join(".sdkman/candidates/java/current");
        let bin = sdkman_home.join("bin").join(java_exe);
        if bin.is_file() {
            candidates.push((sdkman_home, bin, "sdkman"));
        }
    }

    // 3. OS-standard JVM directories
    for root in &probe.jvm_search_dirs {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut subdirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|ent| ent.path()))
            .filter(|p| p.is_dir())
            .collect();
        subdirs.sort();
        subdirs.reverse(); // Prefer newer versioned directory names first.
        for dir in subdirs {
            // macOS bundles live under `<jdk>.jdk/Contents/Home`
            let mac_home = dir.join("Contents").join("Home");
            let mac_bin = mac_home.join("bin").join(java_exe);
            if mac_bin.is_file() {
                candidates.push((mac_home, mac_bin, "os-jvm"));
                continue;
            }
            let direct_bin = dir.join("bin").join(java_exe);
            if direct_bin.is_file() {
                candidates.push((dir, direct_bin, "os-jvm"));
            }
        }
    }

    // 4. PATH (`java`)
    if let Some(path_env) = probe.path_env {
        for dir in std::env::split_paths(path_env) {
            if let Some(bin) = resolve_executable_in_dir(&dir, "java") {
                let resolved = dc_core::canonicalize(&bin).unwrap_or_else(|_| bin.clone());
                let home = resolved
                    .parent()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| dir.clone());
                candidates.push((home, bin, "PATH"));
                break;
            }
        }
    }

    let mut fallback: Option<JdkInstallation> = None;
    for (home, bin, source) in candidates {
        let info = build_jdk_record(home, bin, source, probe);
        if info.supported {
            return Some(info);
        }
        if fallback.is_none() {
            fallback = Some(info);
        }
    }
    fallback
}

fn discover_jdtls(
    probe: &JavaEnvProbeConfig<'_>,
    jdk: Option<&JdkInstallation>,
) -> Option<JdtlsInstallation> {
    // 1. Explicit custom path
    if let Some(custom) = probe.custom_jdtls_path {
        if custom.is_file() {
            return Some(JdtlsInstallation {
                mode: JdtlsLaunchMode::WrapperScript,
                command: custom.to_string_lossy().into_owned(),
                launcher_jar: None,
                config_dir: None,
                source: "custom".to_owned(),
            });
        }
        if custom.is_dir()
            && let Some(found) = inspect_jdtls_dir(custom, jdk, "custom")
        {
            return Some(found);
        }
    }

    // 2. PATH (`jdtls`)
    if let Some(path_env) = probe.path_env {
        for dir in std::env::split_paths(path_env) {
            if let Some(cmd) = resolve_executable_in_dir(&dir, "jdtls") {
                return Some(JdtlsInstallation {
                    mode: JdtlsLaunchMode::WrapperScript,
                    command: cmd.to_string_lossy().into_owned(),
                    launcher_jar: None,
                    config_dir: None,
                    source: "PATH".to_owned(),
                });
            }
        }
    }

    // 3. Standard jdtls directories (wrapper script or Equinox launcher JAR)
    for dir in &probe.jdtls_search_dirs {
        if let Some(found) = inspect_jdtls_dir(dir, jdk, "standard-dir") {
            return Some(found);
        }
    }

    None
}

fn inspect_jdtls_dir(
    dir: &Path,
    jdk: Option<&JdkInstallation>,
    source: &str,
) -> Option<JdtlsInstallation> {
    if let Some(cmd) = resolve_executable_in_dir(dir, "jdtls") {
        return Some(JdtlsInstallation {
            mode: JdtlsLaunchMode::WrapperScript,
            command: cmd.to_string_lossy().into_owned(),
            launcher_jar: None,
            config_dir: None,
            source: source.to_owned(),
        });
    }
    let bin_sub = dir.join("bin");
    if let Some(cmd) = resolve_executable_in_dir(&bin_sub, "jdtls") {
        return Some(JdtlsInstallation {
            mode: JdtlsLaunchMode::WrapperScript,
            command: cmd.to_string_lossy().into_owned(),
            launcher_jar: None,
            config_dir: None,
            source: source.to_owned(),
        });
    }

    // Equinox launcher JAR: `<dir>/plugins/org.eclipse.equinox.launcher_*.jar`
    let plugins_dir = dir.join("plugins");
    let entries = std::fs::read_dir(&plugins_dir).ok()?;
    let mut jars: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|ent| ent.path()))
        .filter(|p| {
            p.is_file()
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|name| {
                    name.starts_with("org.eclipse.equinox.launcher_") && name.ends_with(".jar")
                })
        })
        .collect();
    jars.sort();
    let launcher_jar = jars.pop()?;
    let java_bin = jdk.map(|j| j.java_binary.clone())?;

    let preferred_cfg = dir.join(jdtls_config_subdir_name());
    let config_dir = if preferred_cfg.is_dir() {
        Some(preferred_cfg.to_string_lossy().into_owned())
    } else {
        ["config_mac", "config_linux", "config_win"]
            .iter()
            .map(|name| dir.join(name))
            .find(|p| p.is_dir())
            .map(|p| p.to_string_lossy().into_owned())
    };

    Some(JdtlsInstallation {
        mode: JdtlsLaunchMode::EquinoxLauncherJar,
        command: java_bin,
        launcher_jar: Some(launcher_jar.to_string_lossy().into_owned()),
        config_dir,
        source: source.to_owned(),
    })
}

#[cfg(unix)]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let candidate = dir.join(binary);
    let metadata = std::fs::metadata(&candidate).ok()?;
    if metadata.is_file() && (metadata.permissions().mode() & 0o111 != 0) {
        Some(candidate)
    } else {
        None
    }
}

#[cfg(windows)]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    const EXTENSIONS: &[&str] = &[".exe", ".cmd", ".bat", ""];
    for ext in EXTENSIONS {
        let candidate = dir.join(format!("{binary}{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(not(any(unix, windows)))]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    let candidate = dir.join(binary);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn create_fake_executable(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(path, "#!/bin/sh\nexit 0\n").expect("write executable");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(path).expect("metadata").permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(path, perms).expect("chmod +x");
        }
    }

    #[test]
    fn parses_modern_and_legacy_java_versions() {
        assert_eq!(
            parse_java_major_version("openjdk version \"21.0.4\" 2024-07-16\nOpenJDK Runtime"),
            Some((21, "21.0.4".to_owned()))
        );
        assert_eq!(
            parse_java_major_version("java version \"17.0.10\" 2024-01-16 LTS"),
            Some((17, "17.0.10".to_owned()))
        );
        assert_eq!(
            parse_java_major_version("java version \"1.8.0_392\""),
            Some((8, "1.8.0_392".to_owned()))
        );
        assert_eq!(
            parse_java_major_version("openjdk 23 2024-09-17"),
            Some((23, "23".to_owned()))
        );
        assert_eq!(parse_java_major_version("not a jvm"), None);
    }

    #[test]
    fn computes_isolated_sha256_data_dirs_and_cleans_cache() {
        let tmp = TempDir::new().expect("tempdir");
        let ws_a = tmp.path().join("workspace-a");
        let ws_b = tmp.path().join("workspace-b");
        let cache = tmp.path().join("cache");
        std::fs::create_dir_all(&ws_a).expect("mkdir ws_a");
        std::fs::create_dir_all(&ws_b).expect("mkdir ws_b");

        let data_a1 = compute_jdtls_data_dir(&ws_a, Some(&cache));
        let data_a2 = compute_jdtls_data_dir(&ws_a, Some(&cache));
        let data_b = compute_jdtls_data_dir(&ws_b, Some(&cache));

        assert_eq!(data_a1, data_a2, "data dir must be deterministic");
        assert_ne!(data_a1, data_b, "distinct workspaces must not share -data");
        assert!(data_a1.starts_with(cache.join("dev-commander").join("jdtls")));
        assert_eq!(
            data_a1.file_name().and_then(|n| n.to_str()).map(str::len),
            Some(16)
        );

        assert!(!clean_java_workspace_cache(&ws_a, Some(&cache)).expect("clean missing"));
        std::fs::create_dir_all(&data_a1).expect("create fake cache");
        std::fs::write(data_a1.join(".lock"), "osgi").expect("write lock");
        assert!(clean_java_workspace_cache(&ws_a, Some(&cache)).expect("clean existing"));
        assert!(!data_a1.exists());
    }

    #[test]
    fn enforces_workspace_trust_gate_for_maven_and_gradle() {
        let tmp = TempDir::new().expect("tempdir");
        let ws = tmp.path().join("java-app");
        let jdk_home = tmp.path().join("jdk-21");
        let jdtls_bin_dir = tmp.path().join("bin");
        let cache = tmp.path().join("cache");
        std::fs::create_dir_all(&ws).expect("mkdir ws");
        std::fs::write(ws.join("pom.xml"), "<project></project>").expect("pom.xml");
        std::fs::write(ws.join("build.gradle.kts"), "plugins { java }").expect("gradle");

        create_fake_executable(&jdk_home.join("bin").join(java_executable_name()));
        create_fake_executable(&jdtls_bin_dir.join("jdtls"));

        let version_fn = |_: &Path| Some("openjdk version \"21.0.5\"".to_owned());
        let probe = JavaEnvProbeConfig {
            java_home: Some(&jdk_home),
            path_env: Some(jdtls_bin_dir.as_os_str()),
            home_dir: Some(tmp.path()),
            jvm_search_dirs: Vec::new(),
            jdtls_search_dirs: Vec::new(),
            custom_jdtls_path: None,
            cache_base_dir: Some(&cache),
            version_probe: Some(&version_fn),
        };

        let untrusted = detect_java_environment_with_probe(&ws, false, &probe);
        assert_eq!(untrusted.build_tool, JavaBuildTool::MavenAndGradle);
        assert!(untrusted.jdk_version_valid);
        assert!(untrusted.ready);
        assert!(!untrusted.maven_import_enabled);
        assert!(!untrusted.gradle_import_enabled);
        assert!(
            untrusted
                .warnings
                .iter()
                .any(|w| w.contains("Restricted Mode"))
        );

        let untrusted_cfg = java_lsp_settings_json(false);
        assert_eq!(untrusted_cfg["import"]["maven"]["enabled"], json!(false));
        assert_eq!(untrusted_cfg["import"]["gradle"]["enabled"], json!(false));
        assert_eq!(untrusted_cfg["autobuild"]["enabled"], json!(false));

        let trusted = detect_java_environment_with_probe(&ws, true, &probe);
        assert!(trusted.maven_import_enabled);
        assert!(trusted.gradle_import_enabled);
        let trusted_cfg = java_lsp_settings_json(true);
        assert_eq!(trusted_cfg["import"]["maven"]["enabled"], json!(true));
        assert_eq!(trusted_cfg["import"]["gradle"]["enabled"], json!(true));
        assert_eq!(trusted_cfg["autobuild"]["enabled"], json!(true));
    }

    #[test]
    fn detects_equinox_launcher_jar_and_rejects_jdk_below_17() {
        let tmp = TempDir::new().expect("tempdir");
        let ws = tmp.path().join("svc");
        let jdk_old = tmp.path().join("jdk-11");
        let jdk_new = tmp.path().join("jvms/temurin-21");
        let jdtls_dir = tmp.path().join("jdtls-home");
        let cache = tmp.path().join("cache");
        std::fs::create_dir_all(&ws).expect("mkdir ws");
        std::fs::create_dir_all(jdtls_dir.join("plugins")).expect("mkdir plugins");
        std::fs::create_dir_all(jdtls_dir.join(jdtls_config_subdir_name())).expect("mkdir cfg");
        std::fs::write(
            jdtls_dir.join("plugins/org.eclipse.equinox.launcher_1.6.900.jar"),
            "jar",
        )
        .expect("write jar");

        let old_java = jdk_old.join("bin").join(java_executable_name());
        let new_java = jdk_new.join("bin").join(java_executable_name());
        create_fake_executable(&old_java);
        create_fake_executable(&new_java);

        // Old JDK only -> jdk_version_valid == false, ready == false
        let old_ver = |_: &Path| Some("openjdk version \"11.0.22\"".to_owned());
        let probe_old = JavaEnvProbeConfig {
            java_home: Some(&jdk_old),
            path_env: None,
            home_dir: Some(tmp.path()),
            jvm_search_dirs: Vec::new(),
            jdtls_search_dirs: vec![jdtls_dir.clone()],
            custom_jdtls_path: None,
            cache_base_dir: Some(&cache),
            version_probe: Some(&old_ver),
        };
        let env_old = detect_java_environment_with_probe(&ws, true, &probe_old);
        assert!(!env_old.jdk_version_valid);
        assert!(!env_old.ready);
        assert!(env_old.warnings.iter().any(|w| w.contains("JDK 17+")));

        // With JDK 21 in jvm_search_dirs -> prefers supported JDK 21 and Equinox launcher JAR!
        let mixed_ver = |p: &Path| {
            if p.to_string_lossy().contains("jdk-11") {
                Some("openjdk version \"11.0.22\"".to_owned())
            } else {
                Some("openjdk version \"21.0.4\"".to_owned())
            }
        };
        let probe_new = JavaEnvProbeConfig {
            java_home: Some(&jdk_old),
            path_env: None,
            home_dir: Some(tmp.path()),
            jvm_search_dirs: vec![tmp.path().join("jvms")],
            jdtls_search_dirs: vec![jdtls_dir.clone()],
            custom_jdtls_path: None,
            cache_base_dir: Some(&cache),
            version_probe: Some(&mixed_ver),
        };
        let env_new = detect_java_environment_with_probe(&ws, true, &probe_new);
        assert!(env_new.jdk_version_valid);
        assert!(env_new.ready);
        let jdtls = env_new.jdtls.as_ref().expect("equinox jdtls");
        assert_eq!(jdtls.mode, JdtlsLaunchMode::EquinoxLauncherJar);
        let (cmd, args) = build_jdtls_launch_command(&env_new).expect("launch cmd");
        assert_eq!(cmd, new_java);
        assert!(args.iter().any(|a| a == "-jar"));
        assert!(args.iter().any(|a| a == "-data"));
        assert!(args.contains(&env_new.data_dir));
    }
}
