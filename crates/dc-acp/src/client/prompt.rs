//! Construction of ACP v1 prompt `ContentBlock` payloads from user text, attachments, and `@path` mentions.

use crate::host::{AcpHost, validate_acp_file_access};
use crate::models::{AcpPromptAttachment, AcpPromptAttachmentKind};
use agent_client_protocol::v1::schema::{
    ContentBlock, EmbeddedResource, EmbeddedResourceResource, ImageContent, ResourceLink,
    TextContent, TextResourceContents,
};
use dc_core::{DcError, DcResult};
use std::path::Path;

pub(super) fn build_prompt_content_blocks(
    host: &dyn AcpHost,
    workspace_root: &Path,
    prompt: &str,
    attachments: &[AcpPromptAttachment],
    supports_embedded_context: bool,
    supports_image: bool,
) -> DcResult<Vec<ContentBlock>> {
    let mut blocks = Vec::new();
    blocks.push(ContentBlock::Text(TextContent::new(prompt)));

    // 1. Explicit attachments supplied by UI
    for att in attachments {
        match att.kind {
            AcpPromptAttachmentKind::File => {
                if let Some(raw_path) = att.path.as_deref().map(str::trim).filter(|p| !p.is_empty())
                {
                    let (confined, rel) =
                        validate_acp_file_access(host, workspace_root, Path::new(raw_path))?;
                    let uri = path_to_file_uri(&confined);
                    if supports_embedded_context {
                        let text = if let Some(inline) = att.text.as_ref() {
                            inline.clone()
                        } else if let Some(buf) = host.read_open_buffer(&confined) {
                            buf
                        } else {
                            std::fs::read_to_string(&confined)
                                .map_err(|err| DcError::from_io(err, &confined))?
                        };
                        let mut res = TextResourceContents::new(text, uri);
                        if let Some(mime) = att.mime_type.as_deref() {
                            res = res.mime_type(mime.to_string());
                        }
                        blocks.push(ContentBlock::Resource(EmbeddedResource::new(
                            EmbeddedResourceResource::TextResourceContents(res),
                        )));
                    } else {
                        let name = att.name.clone().unwrap_or(rel);
                        let mut link = ResourceLink::new(name, uri);
                        if let Some(mime) = att.mime_type.as_deref() {
                            link = link.mime_type(mime.to_string());
                        }
                        blocks.push(ContentBlock::ResourceLink(link));
                    }
                }
            }
            AcpPromptAttachmentKind::Selection => {
                if let Some(text) = att.text.as_deref().filter(|t| !t.is_empty()) {
                    let uri = if let Some(raw_path) =
                        att.path.as_deref().map(str::trim).filter(|p| !p.is_empty())
                    {
                        let (confined, _) =
                            validate_acp_file_access(host, workspace_root, Path::new(raw_path))?;
                        path_to_file_uri(&confined)
                    } else {
                        "file:///selection".to_string()
                    };
                    if supports_embedded_context {
                        blocks.push(ContentBlock::Resource(EmbeddedResource::new(
                            EmbeddedResourceResource::TextResourceContents(
                                TextResourceContents::new(text, uri),
                            ),
                        )));
                    } else {
                        blocks.push(ContentBlock::Text(TextContent::new(format!(
                            "Selected code ({uri}):\n```\n{text}\n```"
                        ))));
                    }
                }
            }
            AcpPromptAttachmentKind::ResourceLink => {
                if let Some(uri) = att.uri.as_deref().filter(|u| !u.is_empty()) {
                    let name = att.name.clone().unwrap_or_else(|| uri.to_string());
                    let mut link = ResourceLink::new(name, uri);
                    if let Some(mime) = att.mime_type.as_deref() {
                        link = link.mime_type(mime.to_string());
                    }
                    blocks.push(ContentBlock::ResourceLink(link));
                }
            }
            AcpPromptAttachmentKind::Image => {
                if supports_image
                    && let Some(data) = att.data_base64.as_deref().filter(|d| !d.is_empty())
                {
                    let mime = att.mime_type.as_deref().unwrap_or("image/png");
                    blocks.push(ContentBlock::Image(ImageContent::new(data, mime)));
                }
            }
        }
    }

    // 2. Auto-resolve `@path/to/file` mentions in prompt text into ACP Resource/ResourceLink blocks
    for token in extract_at_file_mentions(prompt) {
        if let Ok((confined, rel)) =
            validate_acp_file_access(host, workspace_root, Path::new(&token))
            && confined.is_file()
        {
            let uri = path_to_file_uri(&confined);
            if supports_embedded_context {
                let text = host
                    .read_open_buffer(&confined)
                    .or_else(|| std::fs::read_to_string(&confined).ok());
                if let Some(content) = text {
                    blocks.push(ContentBlock::Resource(EmbeddedResource::new(
                        EmbeddedResourceResource::TextResourceContents(TextResourceContents::new(
                            content, uri,
                        )),
                    )));
                    continue;
                }
            }
            blocks.push(ContentBlock::ResourceLink(ResourceLink::new(rel, uri)));
        }
    }

    Ok(blocks)
}

fn extract_at_file_mentions(prompt: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for raw in prompt.split_whitespace() {
        let Some(rest) = raw.strip_prefix('@') else {
            continue;
        };
        let cleaned = rest.trim_end_matches([',', '.', ';', ':', ')', ']', '"', '\'']);
        if cleaned.is_empty() || (!cleaned.contains('/') && !cleaned.contains('.')) {
            continue;
        }
        if !seen.iter().any(|existing: &String| existing == cleaned) {
            seen.push(cleaned.to_string());
        }
    }
    seen
}

fn path_to_file_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}
