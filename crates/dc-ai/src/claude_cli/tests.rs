use super::*;
use crate::models::{ChatMessage, ChatRole, ContextBundle, ContextItem, ContextItemKind};
use crate::providers::AiChatRequest;

#[test]
fn parses_claude_auth_status_json_and_plain_text_fallbacks() {
    let logged_in_json = r#"{
        "loggedIn": true,
        "authMethod": "claude.ai",
        "email": "dev@example.com",
        "subscriptionType": "max"
    }"#;
    let status = parse_claude_auth_status(true, logged_in_json, "", true);
    assert!(status.installed);
    assert!(status.logged_in);
    assert_eq!(status.auth_method.as_deref(), Some("claude.ai"));
    assert_eq!(status.account_label.as_deref(), Some("dev@example.com"));
    assert_eq!(status.subscription.as_deref(), Some("max"));
    assert_eq!(status.display_credential_source(), "claude-login:max");

    let logged_out_json = r#"{"loggedIn": false}"#;
    let out = parse_claude_auth_status(true, logged_out_json, "", false);
    assert!(out.installed);
    assert!(!out.logged_in);
    assert_eq!(out.display_credential_source(), "claude-login-required");

    let plain = parse_claude_auth_status(true, "Not logged in", "", false);
    assert!(!plain.logged_in);

    let missing = parse_claude_auth_status(false, "", "", false);
    assert!(!missing.installed);
    assert_eq!(missing.display_credential_source(), "cli-not-installed");
}

#[test]
fn parses_claude_stream_json_ndjson_events() {
    let delta_line = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello "}}}"#;
    assert_eq!(
        parse_claude_stream_json_line(delta_line),
        Some(ClaudeStreamEvent::Delta {
            text: "Hello ".to_string(),
        })
    );

    let start_line =
        r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_1"}}}"#;
    assert_eq!(
        parse_claude_stream_json_line(start_line),
        Some(ClaudeStreamEvent::MessageStart)
    );

    let chat_args = build_claude_cli_args("sonnet", Some("Be helpful."), true);
    assert!(chat_args.contains(&"Read,Glob,Grep".to_string()));
    assert!(chat_args.contains(&"--allowedTools".to_string()));
    assert!(chat_args.contains(&"--permission-mode".to_string()));
    assert!(chat_args.contains(&"--append-system-prompt".to_string()));

    let inline_args = build_claude_cli_args("sonnet", Some("Output code only."), false);
    assert!(inline_args.contains(&"--system-prompt".to_string()));
    assert!(!inline_args.contains(&"--append-system-prompt".to_string()));
    assert!(
        inline_args
            .windows(2)
            .any(|w| w[0] == "--tools" && w[1].is_empty())
    );

    let assistant_line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello world"}],"usage":{"input_tokens":120,"output_tokens":15}}}"#;
    assert_eq!(
        parse_claude_stream_json_line(assistant_line),
        Some(ClaudeStreamEvent::AssistantMessage {
            text: "Hello world".to_string(),
            input_tokens: Some(120),
            output_tokens: Some(15),
        })
    );

    let result_line = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello world","total_cost_usd":0.0021,"usage":{"input_tokens":120,"output_tokens":15}}"#;
    assert_eq!(
        parse_claude_stream_json_line(result_line),
        Some(ClaudeStreamEvent::Result {
            text: Some("Hello world".to_string()),
            is_error: false,
            input_tokens: Some(120),
            output_tokens: Some(15),
            total_cost_usd: Some(0.0021),
            stop_reason: Some("success".to_string()),
        })
    );
}

#[test]
fn builds_clean_single_and_multi_turn_prompts_with_attached_context() {
    let mut ctx = ContextBundle::default();
    ctx.add_item(ContextItem::new(
        "c1",
        ContextItemKind::Selection,
        "@selection",
        Some("src/app.ts".to_string()),
        "const x = 1;",
        true,
    ));
    let req = AiChatRequest {
        model: "sonnet".to_string(),
        system_prompt: Some("You are Dev Commander AI.".to_string()),
        messages: vec![
            ChatMessage::text("m1", ChatRole::User, "Explain x", ""),
            ChatMessage::text("m2", ChatRole::Assistant, "x is 1.", ""),
            ChatMessage::text("m3", ChatRole::User, "Make it typed.", ""),
        ],
        context: ctx,
        max_tokens: Some(2048),
        temperature: Some(0.2),
        stream: true,
        ..AiChatRequest::default()
    };

    let (sys, prompt) = build_claude_cli_prompts(&req);
    let sys = sys.expect("system prompt with context");
    assert!(sys.contains("const x = 1;"));
    assert!(prompt.contains("User:\nExplain x"));
    assert!(prompt.contains("Assistant:\nx is 1."));
    assert!(prompt.contains("User:\nMake it typed."));
}
