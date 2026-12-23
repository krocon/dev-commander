use super::prompt::build_prompt_content_blocks;
use super::updates::map_tool_call;
use crate::host::{AcpHost, HostFuture};
use crate::models::{
    AcpPermissionDecision, AcpPermissionRequestDto, AcpPromptAttachment, AcpPromptAttachmentKind,
};
use agent_client_protocol::v1::schema::{Diff, ToolCall, ToolCallContent, ToolCallLocation};
use dc_core::DcErrorCode;
use dc_shell::PtyManager;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

struct UnitTestHost;
impl AcpHost for UnitTestHost {
    fn is_workspace_trusted(&self, _ws: &Path) -> bool {
        true
    }
    fn read_open_buffer(&self, _p: &Path) -> Option<String> {
        None
    }
    fn pty_manager(&self) -> Arc<PtyManager> {
        Arc::new(PtyManager::new())
    }
    fn request_permission<'a>(
        &'a self,
        _req: AcpPermissionRequestDto,
    ) -> HostFuture<'a, AcpPermissionDecision> {
        Box::pin(async { AcpPermissionDecision::Cancelled })
    }
}

#[test]
fn selection_attachment_rejects_outside_workspace_and_dcaiignore() {
    let ws = TempDir::new().expect("ws");
    let outside = TempDir::new().expect("outside");
    let outside_file = outside.path().join("secret.txt");
    std::fs::write(&outside_file, "SECRET").expect("write");
    std::fs::write(ws.path().join(".dcaiignore"), ".env\n").expect("write ignore");
    std::fs::write(ws.path().join(".env"), "TOKEN=abc").expect("write env");

    let host = UnitTestHost;

    let outside_att = AcpPromptAttachment {
        kind: AcpPromptAttachmentKind::Selection,
        path: Some(outside_file.to_string_lossy().into_owned()),
        uri: None,
        name: None,
        mime_type: None,
        text: Some("SECRET".to_string()),
        data_base64: None,
    };
    assert!(
        build_prompt_content_blocks(&host, ws.path(), "Explain", &[outside_att], true, false)
            .is_err(),
        "selection attachment outside workspace must NOT fall back to file:///selection"
    );

    let ignored_att = AcpPromptAttachment {
        kind: AcpPromptAttachmentKind::Selection,
        path: Some(".env".to_string()),
        uri: None,
        name: None,
        mime_type: None,
        text: Some("TOKEN=abc".to_string()),
        data_base64: None,
    };
    let err = build_prompt_content_blocks(&host, ws.path(), "Explain", &[ignored_att], true, false)
        .expect_err("selection attachment matching .dcaiignore must be rejected");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}

#[test]
fn map_tool_call_drops_outside_workspace_and_dcaiignore_locations_and_diffs() {
    let ws = TempDir::new().expect("ws");
    std::fs::write(ws.path().join(".dcaiignore"), "secrets.env\n").expect("write ignore");
    std::fs::write(ws.path().join("secrets.env"), "KEY=1\n").expect("write secrets");
    std::fs::write(ws.path().join("ok.ts"), "export const a = 1;\n").expect("write ok");

    let host = UnitTestHost;
    let tc = ToolCall::new("tc-sec", "Edit files")
        .locations(vec![
            ToolCallLocation::new("/etc/passwd").line(1),
            ToolCallLocation::new(ws.path().join("secrets.env")).line(1),
            ToolCallLocation::new(ws.path().join("ok.ts")).line(1),
        ])
        .content(vec![
            ToolCallContent::Diff(Diff::new("/etc/passwd", "hacked").old_text("root")),
            ToolCallContent::Diff(
                Diff::new(ws.path().join("secrets.env"), "KEY=2\n").old_text("KEY=1\n"),
            ),
            ToolCallContent::Diff(
                Diff::new(ws.path().join("ok.ts"), "export const a = 2;\n")
                    .old_text("export const a = 1;\n"),
            ),
        ]);

    let dto = map_tool_call(&tc, &host, ws.path());
    assert_eq!(dto.locations.len(), 1);
    assert_eq!(dto.locations[0].rel_path, "ok.ts");
    assert_eq!(dto.diffs.len(), 1);
    assert_eq!(dto.diffs[0].rel_path, "ok.ts");
    assert!(!dto.diffs[0].hunks.is_empty());
}
