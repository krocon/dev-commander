//! Thread-safe manager for active ACP agent sessions (`AcpSessionManager`).

use crate::client::{AcpSession, AcpSessionLaunchConfig};
use crate::host::AcpHost;
use crate::mcp_bridge::IdeMcpServerEndpoint;
use crate::models::{
    AcpConfigOption, AcpEvent, AcpPermissionDecision, AcpPromptAttachment, AcpPromptTurnResult,
    AcpSessionInfo,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex as AsyncMutex, broadcast};

/// Manages multiple concurrent ACP sessions and cleans them up on stop or drop.
#[derive(Default)]
pub struct AcpSessionManager {
    sessions: AsyncMutex<HashMap<String, Arc<AcpSession>>>,
}

impl AcpSessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn start_session(
        &self,
        config: AcpSessionLaunchConfig,
        host: Arc<dyn AcpHost>,
    ) -> DcResult<(AcpSessionInfo, broadcast::Receiver<AcpEvent>)> {
        let session_id = config.session_id.clone();

        // Stop any existing session with the same ID before launching a replacement.
        if let Some(prev) = self.sessions.lock().await.remove(&session_id) {
            prev.stop().await;
        }

        let (session, rx) = AcpSession::start(config, host).await?;
        let info = session.info();
        self.sessions
            .lock()
            .await
            .insert(session_id, Arc::new(session));
        Ok((info, rx))
    }

    pub async fn get(&self, session_id: &str) -> DcResult<Arc<AcpSession>> {
        self.sessions
            .lock()
            .await
            .get(session_id)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("ACP session `{session_id}` not found"),
                )
            })
    }

    pub async fn send_prompt(
        &self,
        session_id: &str,
        prompt: &str,
        attachments: &[AcpPromptAttachment],
    ) -> DcResult<AcpPromptTurnResult> {
        let session = self.get(session_id).await?;
        session.send_prompt(prompt, attachments).await
    }

    pub async fn cancel_prompt(&self, session_id: &str) -> DcResult<bool> {
        let Some(session) = self.sessions.lock().await.get(session_id).cloned() else {
            return Ok(false);
        };
        session.cancel().await?;
        Ok(true)
    }

    pub async fn respond_permission(
        &self,
        session_id: &str,
        request_id: &str,
        decision: AcpPermissionDecision,
    ) -> bool {
        let Some(session) = self.sessions.lock().await.get(session_id).cloned() else {
            return false;
        };
        session.respond_permission(request_id, decision).await
    }

    pub async fn set_mode(&self, session_id: &str, mode_id: String) -> DcResult<AcpSessionInfo> {
        let session = self.get(session_id).await?;
        session.set_mode(mode_id).await
    }

    pub async fn set_config_option(
        &self,
        session_id: &str,
        config_id: String,
        value: String,
        is_boolean: Option<bool>,
    ) -> DcResult<Vec<AcpConfigOption>> {
        let session = self.get(session_id).await?;
        session
            .set_config_option(config_id, value, is_boolean)
            .await
    }

    pub async fn stop_session(&self, session_id: &str) -> bool {
        let Some(session) = self.sessions.lock().await.remove(session_id) else {
            return false;
        };
        session.stop().await;
        true
    }

    pub async fn restart_session(
        &self,
        session_id: &str,
        host: Arc<dyn AcpHost>,
    ) -> DcResult<(AcpSessionInfo, broadcast::Receiver<AcpEvent>)> {
        self.restart_session_with_ide_mcp(session_id, host, None, false)
            .await
    }

    /// Restarts an ACP session while optionally refreshing its live IDE MCP Server endpoint
    /// (so a restarted session picks up a rotated loopback port / Bearer token).
    pub async fn restart_session_with_ide_mcp(
        &self,
        session_id: &str,
        host: Arc<dyn AcpHost>,
        ide_mcp_endpoint: Option<IdeMcpServerEndpoint>,
        replace_ide_mcp_endpoint: bool,
    ) -> DcResult<(AcpSessionInfo, broadcast::Receiver<AcpEvent>)> {
        let prev = self
            .sessions
            .lock()
            .await
            .remove(session_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("ACP session `{session_id}` not found"),
                )
            })?;
        let mut launch_cfg = prev.launch_config().clone();
        launch_cfg.resume_acp_session_id = None;
        if replace_ide_mcp_endpoint {
            launch_cfg.ide_mcp_endpoint = ide_mcp_endpoint;
        }
        prev.stop().await;
        self.start_session(launch_cfg, host).await
    }

    pub async fn list_sessions(&self) -> Vec<AcpSessionInfo> {
        let guard = self.sessions.lock().await;
        guard.values().map(|s| s.info()).collect()
    }

    /// Gracefully stops and removes every active ACP session.
    pub async fn stop_all(&self) {
        let drained: Vec<Arc<AcpSession>> = {
            let mut guard = self.sessions.lock().await;
            guard.drain().map(|(_, s)| s).collect()
        };
        for session in drained {
            session.stop().await;
        }
    }

    /// Best-effort synchronous teardown for app-exit hooks and `Drop`,
    /// terminating every active child process group without requiring an async runtime.
    pub fn stop_all_sync(&self) {
        if let Ok(mut guard) = self.sessions.try_lock() {
            for (_, session) in guard.drain() {
                session.kill_sync();
            }
        }
    }
}

impl Drop for AcpSessionManager {
    fn drop(&mut self) {
        for (_, session) in self.sessions.get_mut().drain() {
            session.kill_sync();
        }
    }
}
