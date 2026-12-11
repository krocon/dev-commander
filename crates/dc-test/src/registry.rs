//! Data- and trait-driven Test Runner Registry (`crates/dc-test`).
//!
//! Every built-in runner (JS/TS, Rust, Python, Java, Go, .NET, PHP) and every declarative runner
//! contributed by a Prompt `019` language pack (`LanguagePackManifest.test_runners`) is described
//! through [`TestRunnerDescriptor`] and executed through [`TestRunnerAdapter`].

use crate::declarative_runner::{validate_declarative_descriptor, validate_declarative_program};
use crate::models::{
    AssertionDiff, CoverageFormat, TestCaseResult, TestFailureDetail, TestFramework,
    TestRunRequest, TestStatus, normalize_rel_path,
};
use crate::parsers::ParsedTestRun;
use crate::parsers_ext::{parse_junit_xml, parse_pytest_text_output, parse_unittest_output};
use crate::parsers_go_dotnet::{parse_dotnet_trx_xml, parse_go_test_json_output};
use crate::runner::TestCommandSpec;
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

/// Origin of a registered test runner descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TestRunnerSource {
    BuiltIn,
    LanguagePack,
}

/// Machine-readable or structured text output format parsed for a test runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TestOutputFormat {
    VitestJson,
    JestJson,
    PlaywrightJson,
    NodeTap,
    CargoText,
    NextestText,
    JunitXml,
    PytestText,
    UnittestText,
    GoTestJson,
    DotnetTrx,
    GenericLine,
}

/// Declarative command templates allowing a Prompt `019` language pack to register a test runner
/// purely as data without recompiling Rust.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DeclarativeRunnerCommands {
    pub program: String,
    #[serde(default)]
    pub run_args: Vec<String>,
    #[serde(default)]
    pub discover_args: Vec<String>,
    #[serde(default)]
    pub single_test_args: Vec<String>,
    #[serde(default)]
    pub failed_only_args: Vec<String>,
    #[serde(default)]
    pub watch_args: Vec<String>,
    #[serde(default)]
    pub coverage_args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub test_fn_regex: Option<String>,
}

/// Complete, serializable descriptor for a test runner (built-in or language-pack contributed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TestRunnerDescriptor {
    pub id: String,
    pub display_name: String,
    pub language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub framework: Option<TestFramework>,
    #[serde(default)]
    pub config_markers: Vec<String>,
    #[serde(default)]
    pub file_patterns: Vec<String>,
    pub supports_watch: bool,
    pub supports_coverage: bool,
    pub supports_debug: bool,
    pub supports_single_test: bool,
    pub supports_failed_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub debug_adapter_id: Option<String>,
    pub output_format: TestOutputFormat,
    #[serde(default)]
    pub coverage_formats: Vec<CoverageFormat>,
    pub source: TestRunnerSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub language_pack_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub commands: Option<DeclarativeRunnerCommands>,
}

/// Runtime context passed into [`TestRunnerAdapter::build_command`].
#[derive(Debug, Clone, Default)]
pub struct RunnerExecutionContext {
    pub workspace_trusted: bool,
    pub artifact_dir: Option<PathBuf>,
    pub source_workspace_root: Option<PathBuf>,
    pub explicit_python_path: Option<PathBuf>,
}

/// Incremental streaming event parsed from a single stdout/stderr line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamLineEvent {
    TestStarted {
        test_id: String,
        full_name: String,
        file_path: Option<String>,
        line: Option<u32>,
    },
    TestFinished(Box<TestCaseResult>),
}

/// Captured output from a completed test runner process passed to [`TestRunnerAdapter::parse_output`].
#[derive(Debug, Clone, Copy)]
pub struct RawTestOutput<'a> {
    pub run_id: &'a str,
    pub cwd: &'a Path,
    pub stdout: &'a str,
    pub stderr: &'a str,
    pub exit_ok: bool,
    pub elapsed_ms: u64,
    pub artifact_dir: Option<&'a Path>,
}

/// Unified trait implemented by both built-in runners and data-driven language-pack runners.
pub trait TestRunnerAdapter: Send + Sync {
    fn descriptor(&self) -> &TestRunnerDescriptor;

    fn build_command(
        &self,
        request: &TestRunRequest,
        ctx: &RunnerExecutionContext,
    ) -> DcResult<TestCommandSpec>;

    fn parse_stream_line(&self, _line: &str) -> Option<StreamLineEvent> {
        None
    }

    fn parse_output(&self, raw: &RawTestOutput<'_>) -> DcResult<ParsedTestRun>;
}

/// Concrete [`TestRunnerAdapter`] driven purely by a [`TestRunnerDescriptor`]'s declarative
/// command templates (so Prompt `019` language packs can contribute custom runners as JSON data).
#[derive(Debug, Clone)]
pub struct DeclarativeTestRunnerAdapter {
    descriptor: TestRunnerDescriptor,
}

impl DeclarativeTestRunnerAdapter {
    pub fn new(descriptor: TestRunnerDescriptor) -> Self {
        Self { descriptor }
    }
}

impl TestRunnerAdapter for DeclarativeTestRunnerAdapter {
    fn descriptor(&self) -> &TestRunnerDescriptor {
        &self.descriptor
    }

    fn build_command(
        &self,
        request: &TestRunRequest,
        ctx: &RunnerExecutionContext,
    ) -> DcResult<TestCommandSpec> {
        if !ctx.workspace_trusted {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                format!(
                    "Refusing to execute declarative test runner '{}' in Restricted Mode: trust this workspace first",
                    self.descriptor.id
                ),
                &request.workspace_root,
            ));
        }
        let Some(ref cmds) = self.descriptor.commands else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "declarative test runner '{}' is missing command templates",
                    self.descriptor.id
                ),
            ));
        };
        validate_declarative_program(&cmds.program)?;
        for f in &request.target_files {
            if f.split(['/', '\\']).any(|seg| seg == "..") {
                return Err(DcError::new(
                    DcErrorCode::InvalidPath,
                    format!("declarative test runner target file '{f}' contains path traversal"),
                ));
            }
        }

        let cwd = PathBuf::from(&request.workspace_root);
        let first_file = request
            .target_files
            .first()
            .map(|f| normalize_rel_path(f))
            .unwrap_or_default();
        let filter = request
            .test_name_pattern
            .as_deref()
            .map(str::trim)
            .unwrap_or("");
        let report_file = ctx
            .artifact_dir
            .as_ref()
            .map(|d| d.join("report.xml").to_string_lossy().into_owned())
            .unwrap_or_default();

        let expand = |raw: &str| -> String {
            raw.replace("{file}", &first_file)
                .replace("{filter}", filter)
                .replace("{reportFile}", &report_file)
        };

        let mut args: Vec<String> = cmds.run_args.iter().map(|a| expand(a)).collect();
        if request.watch && !cmds.watch_args.is_empty() {
            args.extend(cmds.watch_args.iter().map(|a| expand(a)));
        }
        if request.collect_coverage && !cmds.coverage_args.is_empty() {
            args.extend(cmds.coverage_args.iter().map(|a| expand(a)));
        }
        if !filter.is_empty() && !cmds.single_test_args.is_empty() {
            args.extend(cmds.single_test_args.iter().map(|a| expand(a)));
        }
        if request.scope == crate::models::TestRunScope::FailedOnly
            && !cmds.failed_only_args.is_empty()
        {
            args.extend(cmds.failed_only_args.iter().map(|a| expand(a)));
        }
        if !first_file.is_empty() && !cmds.run_args.iter().any(|a| a.contains("{file}")) {
            for f in &request.target_files {
                args.push(normalize_rel_path(f));
            }
        }
        args.extend(request.extra_args.iter().cloned());

        Ok(TestCommandSpec {
            program: cmds.program.clone(),
            args,
            cwd,
            env: vec![
                ("CI".to_string(), "true".to_string()),
                ("NO_COLOR".to_string(), "1".to_string()),
            ],
        })
    }

    fn parse_output(&self, raw: &RawTestOutput<'_>) -> DcResult<ParsedTestRun> {
        let fw = self.descriptor.framework.unwrap_or(TestFramework::Pytest);
        match self.descriptor.output_format {
            TestOutputFormat::JunitXml => {
                if let Some(dir) = raw.artifact_dir {
                    let report = dir.join("report.xml");
                    if report.is_file()
                        && let Ok(xml) = std::fs::read_to_string(&report)
                    {
                        return parse_junit_xml(raw.run_id, fw, &xml, Some(raw.cwd));
                    }
                }
                parse_junit_xml(raw.run_id, fw, raw.stdout, Some(raw.cwd))
            }
            TestOutputFormat::GoTestJson => {
                parse_go_test_json_output(raw.run_id, raw.stdout, Some(raw.cwd))
            }
            TestOutputFormat::DotnetTrx => parse_dotnet_trx_xml(raw.run_id, raw.stdout),
            TestOutputFormat::PytestText => parse_pytest_text_output(raw.run_id, raw.stdout),
            TestOutputFormat::UnittestText => {
                parse_unittest_output(raw.run_id, &format!("{}\n{}", raw.stdout, raw.stderr))
            }
            TestOutputFormat::GenericLine => {
                parse_generic_line_output(raw.run_id, &self.descriptor.id, fw, raw.stdout)
            }
            _ => parse_pytest_text_output(raw.run_id, raw.stdout).or_else(|_| {
                parse_generic_line_output(raw.run_id, &self.descriptor.id, fw, raw.stdout)
            }),
        }
    }
}

fn parse_generic_line_output(
    run_id: &str,
    runner_id: &str,
    framework: TestFramework,
    stdout: &str,
) -> DcResult<ParsedTestRun> {
    let mut results = Vec::new();
    for raw_line in stdout.lines() {
        let trimmed = raw_line.trim();
        let (status, rest) = if let Some(r) = trimmed
            .strip_prefix("PASS ")
            .or_else(|| trimmed.strip_prefix("OK "))
        {
            (TestStatus::Passed, r.trim())
        } else if let Some(r) = trimmed
            .strip_prefix("FAIL ")
            .or_else(|| trimmed.strip_prefix("ERROR "))
        {
            (TestStatus::Failed, r.trim())
        } else if let Some(r) = trimmed.strip_prefix("SKIP ") {
            (TestStatus::Skipped, r.trim())
        } else {
            continue;
        };
        let (name_part, msg_part) = rest
            .split_once(" - ")
            .map(|(n, m)| (n.trim(), Some(m.trim())))
            .unwrap_or((rest, None));
        if name_part.is_empty() {
            continue;
        }
        let failure = if status == TestStatus::Failed {
            let msg = msg_part.unwrap_or("Test failed").to_string();
            let diff = msg
                .split_once("expected=")
                .and_then(|(_, r)| r.split_once(" actual="))
                .map(|(exp, act)| AssertionDiff {
                    expected: exp.trim().to_string(),
                    actual: act.trim().to_string(),
                    operator: Some("==".to_string()),
                });
            Some(TestFailureDetail {
                message: msg,
                diff,
                stack_frames: Vec::new(),
                line: None,
                raw_trace: None,
            })
        } else {
            None
        };
        results.push(TestCaseResult {
            test_id: format!("pack:{runner_id}:{name_part}"),
            full_name: name_part.to_string(),
            file_path: None,
            line: None,
            status,
            duration_ms: 0,
            failure,
            stdout: None,
            stderr: None,
        });
    }
    if results.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "no generic PASS/FAIL test results found in output",
        ));
    }
    Ok(crate::parsers_ext::build_parsed_run_ext(
        run_id, framework, results, 0,
    ))
}

/// Returns all 13 built-in runner descriptors (JS/TS, Rust, Python, Java, Go, .NET, PHP).
pub fn builtin_runner_descriptors() -> Vec<TestRunnerDescriptor> {
    vec![
        TestRunnerDescriptor {
            id: "vitest".to_string(),
            display_name: "Vitest".to_string(),
            language: "typescript".to_string(),
            framework: Some(TestFramework::Vitest),
            config_markers: vec![
                "vitest.config.ts".into(),
                "vitest.config.js".into(),
                "vitest.config.mts".into(),
            ],
            file_patterns: vec!["*.spec.ts".into(), "*.test.ts".into()],
            supports_watch: true,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("vscode-js-debug".to_string()),
            output_format: TestOutputFormat::VitestJson,
            coverage_formats: vec![CoverageFormat::Lcov, CoverageFormat::IstanbulJson],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "jest".to_string(),
            display_name: "Jest".to_string(),
            language: "typescript".to_string(),
            framework: Some(TestFramework::Jest),
            config_markers: vec![
                "jest.config.ts".into(),
                "jest.config.js".into(),
                "jest.config.json".into(),
            ],
            file_patterns: vec!["*.test.ts".into(), "*.spec.ts".into()],
            supports_watch: true,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("vscode-js-debug".to_string()),
            output_format: TestOutputFormat::JestJson,
            coverage_formats: vec![CoverageFormat::Lcov, CoverageFormat::IstanbulJson],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "playwright".to_string(),
            display_name: "Playwright".to_string(),
            language: "typescript".to_string(),
            framework: Some(TestFramework::Playwright),
            config_markers: vec!["playwright.config.ts".into(), "playwright.config.js".into()],
            file_patterns: vec!["*.e2e.ts".into(), "e2e/*.spec.ts".into()],
            supports_watch: false,
            supports_coverage: false,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("vscode-js-debug".to_string()),
            output_format: TestOutputFormat::PlaywrightJson,
            coverage_formats: Vec::new(),
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "node".to_string(),
            display_name: "Node Test".to_string(),
            language: "javascript".to_string(),
            framework: Some(TestFramework::Node),
            config_markers: vec!["package.json".into()],
            file_patterns: vec!["*.test.mjs".into(), "*.test.js".into()],
            supports_watch: true,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("vscode-js-debug".to_string()),
            output_format: TestOutputFormat::NodeTap,
            coverage_formats: vec![CoverageFormat::Lcov],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "cargo".to_string(),
            display_name: "Cargo Test".to_string(),
            language: "rust".to_string(),
            framework: Some(TestFramework::Cargo),
            config_markers: vec!["Cargo.toml".into()],
            file_patterns: vec!["*.rs".into()],
            supports_watch: false,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("codelldb".to_string()),
            output_format: TestOutputFormat::CargoText,
            coverage_formats: vec![CoverageFormat::LlvmCovJson, CoverageFormat::Lcov],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "nextest".to_string(),
            display_name: "Cargo Nextest".to_string(),
            language: "rust".to_string(),
            framework: Some(TestFramework::Nextest),
            config_markers: vec![".config/nextest.toml".into(), "nextest.toml".into()],
            file_patterns: vec!["*.rs".into()],
            supports_watch: false,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("codelldb".to_string()),
            output_format: TestOutputFormat::NextestText,
            coverage_formats: vec![CoverageFormat::LlvmCovJson, CoverageFormat::Lcov],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "pytest".to_string(),
            display_name: "pytest (Python)".to_string(),
            language: "python".to_string(),
            framework: Some(TestFramework::Pytest),
            config_markers: vec![
                "pytest.ini".into(),
                "pyproject.toml".into(),
                "conftest.py".into(),
                "setup.cfg".into(),
                "tox.ini".into(),
            ],
            file_patterns: vec!["test_*.py".into(), "*_test.py".into()],
            supports_watch: false,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("debugpy".to_string()),
            output_format: TestOutputFormat::JunitXml,
            coverage_formats: vec![
                CoverageFormat::CoveragePyJson,
                CoverageFormat::CoberturaXml,
                CoverageFormat::Lcov,
            ],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "unittest".to_string(),
            display_name: "unittest (Python)".to_string(),
            language: "python".to_string(),
            framework: Some(TestFramework::Unittest),
            config_markers: vec!["pyproject.toml".into(), "setup.py".into()],
            file_patterns: vec!["test_*.py".into(), "*_test.py".into()],
            supports_watch: false,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("debugpy".to_string()),
            output_format: TestOutputFormat::UnittestText,
            coverage_formats: vec![CoverageFormat::CoveragePyJson, CoverageFormat::CoberturaXml],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "junitMaven".to_string(),
            display_name: "JUnit 5 (Maven Surefire)".to_string(),
            language: "java".to_string(),
            framework: Some(TestFramework::JunitMaven),
            config_markers: vec!["pom.xml".into()],
            file_patterns: vec!["*Test.java".into(), "*Tests.java".into(), "*IT.java".into()],
            supports_watch: false,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("java-debug".to_string()),
            output_format: TestOutputFormat::JunitXml,
            coverage_formats: vec![CoverageFormat::JacocoXml],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "junitGradle".to_string(),
            display_name: "JUnit 5 (Gradle)".to_string(),
            language: "java".to_string(),
            framework: Some(TestFramework::JunitGradle),
            config_markers: vec![
                "build.gradle".into(),
                "build.gradle.kts".into(),
                "settings.gradle".into(),
                "settings.gradle.kts".into(),
            ],
            file_patterns: vec!["*Test.java".into(), "*Tests.java".into(), "*IT.java".into()],
            supports_watch: true,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("java-debug".to_string()),
            output_format: TestOutputFormat::JunitXml,
            coverage_formats: vec![CoverageFormat::JacocoXml],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: None,
            commands: None,
        },
        TestRunnerDescriptor {
            id: "goTest".to_string(),
            display_name: "go test (Go)".to_string(),
            language: "go".to_string(),
            framework: Some(TestFramework::GoTest),
            config_markers: vec!["go.mod".into(), "go.work".into()],
            file_patterns: vec!["*_test.go".into()],
            supports_watch: false,
            supports_coverage: true,
            supports_debug: true,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: Some("delve".to_string()),
            output_format: TestOutputFormat::GoTestJson,
            coverage_formats: vec![CoverageFormat::GoCoverProfile],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: Some("go".to_string()),
            commands: None,
        },
        TestRunnerDescriptor {
            id: "dotnet".to_string(),
            display_name: ".NET Test (dotnet test)".to_string(),
            language: "csharp".to_string(),
            framework: Some(TestFramework::Dotnet),
            config_markers: vec!["*.csproj".into(), "*.fsproj".into(), "*.sln".into()],
            file_patterns: vec!["*Test.cs".into(), "*Tests.cs".into()],
            supports_watch: true,
            supports_coverage: true,
            supports_debug: false,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: None,
            output_format: TestOutputFormat::DotnetTrx,
            coverage_formats: vec![CoverageFormat::CoberturaXml],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: Some("csharp".to_string()),
            commands: None,
        },
        TestRunnerDescriptor {
            id: "phpunit".to_string(),
            display_name: "PHPUnit".to_string(),
            language: "php".to_string(),
            framework: Some(TestFramework::Phpunit),
            config_markers: vec![
                "phpunit.xml".into(),
                "phpunit.xml.dist".into(),
                "composer.json".into(),
            ],
            file_patterns: vec!["*Test.php".into()],
            supports_watch: false,
            supports_coverage: true,
            supports_debug: false,
            supports_single_test: true,
            supports_failed_only: true,
            debug_adapter_id: None,
            output_format: TestOutputFormat::JunitXml,
            coverage_formats: vec![CoverageFormat::CoberturaXml],
            source: TestRunnerSource::BuiltIn,
            language_pack_id: Some("php".to_string()),
            commands: None,
        },
    ]
}

/// Central registry holding built-in and language-pack-contributed test runner descriptors/adapters.
pub struct TestRunnerRegistry {
    descriptors: BTreeMap<String, TestRunnerDescriptor>,
    custom_adapters: BTreeMap<String, Arc<dyn TestRunnerAdapter>>,
    /// Declarative runners from language packs, as last synced.
    pack_runners: Vec<TestRunnerDescriptor>,
    /// Declarative runners from standalone extensions (`contributes.testRunners`), as last synced.
    extension_runners: Vec<TestRunnerDescriptor>,
}

impl Default for TestRunnerRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl TestRunnerRegistry {
    pub fn new() -> Self {
        let mut descriptors = BTreeMap::new();
        for desc in builtin_runner_descriptors() {
            descriptors.insert(desc.id.clone(), desc);
        }
        Self {
            descriptors,
            custom_adapters: BTreeMap::new(),
            pack_runners: Vec::new(),
            extension_runners: Vec::new(),
        }
    }

    /// Lists all registered descriptors (built-in + language-pack contributed) in deterministic order.
    pub fn list_descriptors(&self) -> Vec<TestRunnerDescriptor> {
        self.descriptors.values().cloned().collect()
    }

    /// Looks up a descriptor by runner ID (e.g. `"pytest"`, `"goTest"`, `"rspec"`).
    pub fn get_descriptor(&self, id: &str) -> Option<TestRunnerDescriptor> {
        self.descriptors.get(id).cloned()
    }

    /// Looks up a descriptor for a built-in [`TestFramework`].
    pub fn descriptor_for_framework(
        &self,
        framework: TestFramework,
    ) -> Option<TestRunnerDescriptor> {
        self.descriptors.get(framework.as_str()).cloned()
    }

    /// Registers a declarative runner descriptor contributed by a language pack (`019`).
    /// Rejects descriptors whose ID, executable name, or regex fails security validation.
    pub fn try_register_declarative(
        &mut self,
        mut descriptor: TestRunnerDescriptor,
    ) -> DcResult<()> {
        validate_declarative_descriptor(&descriptor)?;
        descriptor.source = TestRunnerSource::LanguagePack;
        let id = descriptor.id.clone();
        let adapter: Arc<dyn TestRunnerAdapter> =
            Arc::new(DeclarativeTestRunnerAdapter::new(descriptor.clone()));
        self.descriptors.insert(id.clone(), descriptor);
        self.custom_adapters.insert(id, adapter);
        Ok(())
    }

    /// Registers a validated declarative runner descriptor contributed by a language pack (`019`).
    pub fn register_declarative(&mut self, descriptor: TestRunnerDescriptor) {
        let _ = self.try_register_declarative(descriptor);
    }

    /// Registers a custom Rust [`TestRunnerAdapter`] implementation.
    pub fn register_adapter(&mut self, adapter: Arc<dyn TestRunnerAdapter>) {
        let desc = adapter.descriptor().clone();
        let id = desc.id.clone();
        self.descriptors.insert(id.clone(), desc);
        self.custom_adapters.insert(id, adapter);
    }

    /// Replaces the language pack runners. Built-in and extension runners stay registered.
    pub fn sync_language_pack_runners(&mut self, runners: Vec<TestRunnerDescriptor>) {
        self.pack_runners = runners;
        self.rebuild_declarative_runners();
    }

    /// Replaces the runners of standalone extensions. Built-in and language pack runners stay
    /// registered. Pass an empty list when the extensions are disabled or the workspace is
    /// restricted.
    pub fn sync_extension_runners(&mut self, runners: Vec<TestRunnerDescriptor>) {
        self.extension_runners = runners;
        self.rebuild_declarative_runners();
    }

    /// Re-registers the declarative runners of both syncs. A built-in ID always wins, and a
    /// language pack runner wins over an extension runner with the same ID.
    fn rebuild_declarative_runners(&mut self) {
        let declarative_ids: Vec<String> = self
            .descriptors
            .iter()
            .filter(|(_, d)| d.source == TestRunnerSource::LanguagePack)
            .map(|(k, _)| k.clone())
            .collect();
        for id in declarative_ids {
            self.descriptors.remove(&id);
            self.custom_adapters.remove(&id);
        }
        let runners: Vec<TestRunnerDescriptor> = self
            .pack_runners
            .iter()
            .chain(&self.extension_runners)
            .cloned()
            .collect();
        for runner in runners {
            if !self.descriptors.contains_key(&runner.id) {
                let _ = self.try_register_declarative(runner);
            }
        }
    }

    /// Looks up a registered custom/declarative adapter by ID.
    pub fn get_custom_adapter(&self, id: &str) -> Option<Arc<dyn TestRunnerAdapter>> {
        self.custom_adapters.get(id).cloned()
    }
}

/// Returns the process-wide [`TestRunnerRegistry`] shared across discovery, execution, and IPC.
pub fn global_test_runner_registry() -> &'static RwLock<TestRunnerRegistry> {
    static REGISTRY: OnceLock<RwLock<TestRunnerRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(TestRunnerRegistry::new()))
}

/// Convenience helper returning a snapshot of all registered runner descriptors.
pub fn list_registered_test_runners() -> Vec<TestRunnerDescriptor> {
    global_test_runner_registry()
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .list_descriptors()
}

/// Resolves a registered custom/declarative [`TestRunnerAdapter`] from the global registry.
pub fn resolve_custom_test_runner(runner_id: &str) -> Option<Arc<dyn TestRunnerAdapter>> {
    global_test_runner_registry()
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .get_custom_adapter(runner_id)
}
