//! MCP Bridge: converts Dev Commander's configured MCP servers (`dc_ai::McpServerConfig`)
//! and the IDE-owned MCP server hook (prepared for Prompt 014) into ACP v1 `McpServer` entries.

use crate::models::AcpDefaultMcpSettings;
use agent_client_protocol::v1::schema::{
    EnvVariable, HttpHeader, McpCapabilities, McpServer, McpServerHttp, McpServerSse,
    McpServerStdio,
};
use dc_ai::{McpServerConfig, McpTransportKind};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Prepared endpoint descriptor for the IDE-owned MCP server (Prompt 014).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdeMcpServerEndpoint {
    /// Streamable HTTP MCP endpoint hosted by Dev Commander.
    Http {
        name: String,
        url: String,
        headers: BTreeMap<String, String>,
    },
    /// SSE MCP endpoint hosted by Dev Commander.
    Sse {
        name: String,
        url: String,
        headers: BTreeMap<String, String>,
    },
    /// Stdio bridge binary/command for the IDE MCP server.
    Stdio {
        name: String,
        command: PathBuf,
        args: Vec<String>,
        env: BTreeMap<String, String>,
    },
}

/// Builds the ACP v1 `mcpServers` list for `session/new` and `session/load`,
/// respecting agent `mcpCapabilities` and user `AcpDefaultMcpSettings`.
pub fn build_acp_mcp_servers(
    configured_servers: &[McpServerConfig],
    ide_mcp_endpoint: Option<&IdeMcpServerEndpoint>,
    policy: &AcpDefaultMcpSettings,
    agent_mcp_caps: &McpCapabilities,
) -> (Vec<McpServer>, Vec<String>) {
    let mut out = Vec::new();
    let mut forwarded_names = Vec::new();

    if policy.use_custom_mcp {
        for cfg in configured_servers {
            if !cfg.enabled {
                continue;
            }
            match cfg.transport {
                McpTransportKind::Stdio => {
                    if cfg.command.trim().is_empty() {
                        continue;
                    }
                    let env: Vec<EnvVariable> = cfg
                        .env
                        .iter()
                        .map(|(k, v)| EnvVariable::new(k.clone(), v.clone()))
                        .collect();
                    let server = McpServerStdio::new(cfg.name.clone(), PathBuf::from(&cfg.command))
                        .args(cfg.args.clone())
                        .env(env);
                    forwarded_names.push(cfg.name.clone());
                    out.push(McpServer::Stdio(server));
                }
                McpTransportKind::Sse | McpTransportKind::StreamableHttp => {
                    let Some(url) = cfg.url.as_deref().map(str::trim).filter(|u| !u.is_empty())
                    else {
                        continue;
                    };
                    let hdrs: Vec<HttpHeader> = cfg
                        .headers
                        .iter()
                        .map(|(k, v)| HttpHeader::new(k.clone(), v.clone()))
                        .collect();
                    if cfg.transport == McpTransportKind::StreamableHttp && agent_mcp_caps.http {
                        forwarded_names.push(cfg.name.clone());
                        out.push(McpServer::Http(
                            McpServerHttp::new(cfg.name.clone(), url).headers(hdrs),
                        ));
                    } else if agent_mcp_caps.sse {
                        forwarded_names.push(cfg.name.clone());
                        out.push(McpServer::Sse(
                            McpServerSse::new(cfg.name.clone(), url).headers(hdrs),
                        ));
                    } else if agent_mcp_caps.http {
                        forwarded_names.push(cfg.name.clone());
                        out.push(McpServer::Http(
                            McpServerHttp::new(cfg.name.clone(), url).headers(hdrs),
                        ));
                    }
                }
            }
        }
    }

    if policy.use_ide_mcp
        && let Some(ide_ep) = ide_mcp_endpoint
    {
        match ide_ep {
            IdeMcpServerEndpoint::Http { name, url, headers } if agent_mcp_caps.http => {
                let hdrs = headers
                    .iter()
                    .map(|(k, v)| HttpHeader::new(k.clone(), v.clone()))
                    .collect();
                forwarded_names.push(name.clone());
                out.push(McpServer::Http(
                    McpServerHttp::new(name.clone(), url.clone()).headers(hdrs),
                ));
            }
            IdeMcpServerEndpoint::Sse { name, url, headers } if agent_mcp_caps.sse => {
                let hdrs = headers
                    .iter()
                    .map(|(k, v)| HttpHeader::new(k.clone(), v.clone()))
                    .collect();
                forwarded_names.push(name.clone());
                out.push(McpServer::Sse(
                    McpServerSse::new(name.clone(), url.clone()).headers(hdrs),
                ));
            }
            IdeMcpServerEndpoint::Stdio {
                name,
                command,
                args,
                env,
            } => {
                let env_vars = env
                    .iter()
                    .map(|(k, v)| EnvVariable::new(k.clone(), v.clone()))
                    .collect();
                forwarded_names.push(name.clone());
                out.push(McpServer::Stdio(
                    McpServerStdio::new(name.clone(), command.clone())
                        .args(args.clone())
                        .env(env_vars),
                ));
            }
            _ => {}
        }
    }

    (out, forwarded_names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_stdio_and_sse_servers_respecting_capabilities() {
        let servers = vec![
            McpServerConfig {
                id: "fs".to_string(),
                name: "Workspace FS".to_string(),
                transport: McpTransportKind::Stdio,
                command: "/usr/local/bin/mcp-fs".to_string(),
                args: vec!["--root".to_string(), "/work".to_string()],
                env: BTreeMap::from([("MODE".to_string(), "ro".to_string())]),
                enabled: true,
                ..McpServerConfig::default()
            },
            McpServerConfig {
                id: "remote".to_string(),
                name: "Remote Docs".to_string(),
                transport: McpTransportKind::Sse,
                url: Some("https://mcp.example.com/sse".to_string()),
                enabled: true,
                ..McpServerConfig::default()
            },
            McpServerConfig {
                id: "disabled".to_string(),
                name: "Disabled".to_string(),
                transport: McpTransportKind::Stdio,
                command: "/bin/true".to_string(),
                enabled: false,
                ..McpServerConfig::default()
            },
        ];

        let caps_stdio_only = McpCapabilities::new();
        let (list1, names1) = build_acp_mcp_servers(
            &servers,
            None,
            &AcpDefaultMcpSettings::default(),
            &caps_stdio_only,
        );
        assert_eq!(list1.len(), 1);
        assert_eq!(names1, vec!["Workspace FS"]);

        let caps_all = McpCapabilities::new().http(true).sse(true);
        let ide_ep = IdeMcpServerEndpoint::Http {
            name: "Dev Commander IDE".to_string(),
            url: "http://127.0.0.1:41999/mcp".to_string(),
            headers: BTreeMap::new(),
        };
        let (list2, names2) = build_acp_mcp_servers(
            &servers,
            Some(&ide_ep),
            &AcpDefaultMcpSettings::default(),
            &caps_all,
        );
        assert_eq!(list2.len(), 3);
        assert_eq!(
            names2,
            vec!["Workspace FS", "Remote Docs", "Dev Commander IDE"]
        );
    }
}
