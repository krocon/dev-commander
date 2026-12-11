//! Language pack runners and extension runners are synced separately: each sync replaces only
//! its own runners.

use dc_test::{
    DeclarativeRunnerCommands, TestOutputFormat, TestRunnerDescriptor, TestRunnerRegistry,
    TestRunnerSource,
};

fn runner(id: &str, owner: &str) -> TestRunnerDescriptor {
    TestRunnerDescriptor {
        id: id.to_string(),
        display_name: id.to_string(),
        language: owner.to_string(),
        framework: None,
        config_markers: vec![],
        file_patterns: vec!["**/*.acme".to_string()],
        supports_watch: false,
        supports_coverage: false,
        supports_debug: false,
        supports_single_test: false,
        supports_failed_only: false,
        debug_adapter_id: None,
        output_format: TestOutputFormat::GenericLine,
        coverage_formats: Vec::new(),
        source: TestRunnerSource::LanguagePack,
        language_pack_id: Some(owner.to_string()),
        commands: Some(DeclarativeRunnerCommands {
            program: "cargo".to_string(),
            run_args: vec!["test".into()],
            discover_args: vec![],
            single_test_args: vec![],
            failed_only_args: vec![],
            watch_args: vec![],
            coverage_args: vec![],
            test_fn_regex: None,
        }),
    }
}

fn ids(reg: &TestRunnerRegistry) -> Vec<String> {
    reg.list_descriptors()
        .into_iter()
        .filter(|d| d.source == TestRunnerSource::LanguagePack)
        .map(|d| d.id)
        .collect()
}

#[test]
fn language_pack_sync_keeps_extension_runners() {
    let mut reg = TestRunnerRegistry::new();
    reg.sync_language_pack_runners(vec![runner("pack-runner", "lang-acme")]);
    reg.sync_extension_runners(vec![runner("ext-runner", "acme.ext")]);

    reg.sync_language_pack_runners(vec![runner("pack-runner-2", "lang-acme")]);

    assert_eq!(ids(&reg), ["ext-runner", "pack-runner-2"]);
    assert!(reg.get_custom_adapter("ext-runner").is_some());
    assert!(reg.get_custom_adapter("pack-runner").is_none());
}

#[test]
fn extension_sync_keeps_language_pack_runners() {
    let mut reg = TestRunnerRegistry::new();
    reg.sync_language_pack_runners(vec![runner("pack-runner", "lang-acme")]);
    reg.sync_extension_runners(vec![runner("ext-runner", "acme.ext")]);

    reg.sync_extension_runners(Vec::new());

    assert_eq!(ids(&reg), ["pack-runner"]);
    assert!(reg.get_custom_adapter("ext-runner").is_none());
}

#[test]
fn language_pack_runner_wins_a_shared_id_and_extension_runner_returns_after() {
    let mut reg = TestRunnerRegistry::new();
    reg.sync_extension_runners(vec![runner("shared", "acme.ext")]);
    reg.sync_language_pack_runners(vec![runner("shared", "lang-acme")]);
    let owner = |reg: &TestRunnerRegistry| {
        reg.get_descriptor("shared")
            .and_then(|d| d.language_pack_id)
    };
    assert_eq!(owner(&reg).as_deref(), Some("lang-acme"));

    reg.sync_language_pack_runners(Vec::new());
    assert_eq!(owner(&reg).as_deref(), Some("acme.ext"));
}

#[test]
fn declarative_runner_never_replaces_a_builtin() {
    let mut reg = TestRunnerRegistry::new();
    reg.sync_extension_runners(vec![runner("pytest", "acme.ext")]);
    let pytest = reg.get_descriptor("pytest").expect("built-in pytest");
    assert_eq!(pytest.source, TestRunnerSource::BuiltIn);
}
