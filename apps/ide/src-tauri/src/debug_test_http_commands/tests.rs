use crate::remote_dev_routing::build_run_in_terminal_shell_request;
use dc_debug::TerminalSpawnRequest;
use std::collections::BTreeMap;

#[test]
fn run_in_terminal_respects_shell_interpretation_and_env_unset() {
    let shell_req = build_run_in_terminal_shell_request(TerminalSpawnRequest {
        session_id: "sess-1".to_owned(),
        title: Some("Debug Shell".to_owned()),
        cwd: Some("/tmp".to_owned()),
        args: vec!["node".to_owned(), "index.js".to_owned()],
        env: BTreeMap::from([
            ("NODE_ENV".to_owned(), Some("development".to_owned())),
            ("NODE_OPTIONS".to_owned(), None),
        ]),
        args_can_be_interpreted_by_shell: true,
    })
    .expect("shell interpreted request");

    #[cfg(windows)]
    {
        assert_eq!(shell_req.command.as_deref(), Some("cmd.exe"));
        assert_eq!(shell_req.args, vec!["/C", "node index.js"]);
    }
    #[cfg(not(windows))]
    {
        assert_eq!(shell_req.command.as_deref(), Some("/bin/sh"));
        assert_eq!(shell_req.args, vec!["-c", "node index.js"]);
    }
    assert_eq!(
        shell_req.env.get("NODE_ENV").map(String::as_str),
        Some("development")
    );
    assert_eq!(
        shell_req.env_remove.as_deref(),
        Some(&["NODE_OPTIONS".to_owned()][..])
    );

    let direct_req = build_run_in_terminal_shell_request(TerminalSpawnRequest {
        session_id: "sess-2".to_owned(),
        title: None,
        cwd: None,
        args: vec!["python3".to_owned(), "-m".to_owned(), "pytest".to_owned()],
        env: BTreeMap::new(),
        args_can_be_interpreted_by_shell: false,
    })
    .expect("direct exec request");
    assert_eq!(direct_req.command.as_deref(), Some("python3"));
    assert_eq!(direct_req.args, vec!["-m", "pytest"]);
    assert!(direct_req.env_remove.is_none());
}
