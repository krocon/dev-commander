//! Live WASM Component Extension Host Manager (`crates/dc-ext`).
//!
//! Manages activation events (`onStartup`, `onLanguage:<id>`, `onCommand:<id>`,
//! `onFilePattern:<glob>`, `onChatSlashCommand:<name>`, `*`), enforces Restricted Mode fail-closed,
//! verifies optional pinned WASM SHA-256 checksums, isolates guest crashes/traps per extension,
//! and aggregates live commands, status bar items, notifications, diagnostics, server configs,
//! and AI chat providers across all active extensions.

use crate::manifest_ext::{
    ExtensionChatContextProviderDto, ExtensionChatResponseDto, ExtensionChatSlashCommandDto,
    ExtensionCodeActionDto, ExtensionCommandExecutionResult, ExtensionCompletionDto,
    ExtensionDiagnosticDto, ExtensionDocumentSnapshot, ExtensionHostSnapshot, ExtensionHoverDto,
    ExtensionNotificationDto, ExtensionPositionDto, ExtensionRuntimeCommandDto,
    ExtensionRuntimeStatusDto, ExtensionServerConfigDto, ExtensionStatusBarItemDto,
};
use crate::manifest_io::workspace_disabled_extension_ids;
use crate::marketplace::verify_package_sha256;
use crate::models::{ExtensionManifest, ExtensionPermission, InstalledExtension};
use crate::wit_policy::build_execution_policy;
pub use crate::wit_policy::manifest_matches_activation;
use crate::wit_runtime::{
    ComponentInvocationEffects, SharedComponentEngine, call_component_activate,
    call_component_analyze_document, call_component_chat_context,
    call_component_chat_slash_command, call_component_code_actions, call_component_completions,
    call_component_execute_command, call_component_hover,
};
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_relative_path};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use wasmtime::component::Component;

const MAX_RETAINED_LOGS: usize = 200;
const MAX_RETAINED_NOTIFICATIONS: usize = 50;

#[derive(Clone)]
struct LoadedExtensionEntry {
    manifest: ExtensionManifest,
    extension_data_dir: PathBuf,
    component: Component,
    active: bool,
    fuel_consumed_total: u64,
    last_error: Option<String>,
    commands: Vec<ExtensionRuntimeCommandDto>,
    status_bar_items: Vec<ExtensionStatusBarItemDto>,
    notifications: Vec<ExtensionNotificationDto>,
    diagnostics: Vec<ExtensionDiagnosticDto>,
    server_configs: Vec<ExtensionServerConfigDto>,
    chat_slash_commands: Vec<ExtensionChatSlashCommandDto>,
    chat_context_providers: Vec<ExtensionChatContextProviderDto>,
}

struct HostManagerInner {
    restricted_mode: bool,
    loaded: BTreeMap<String, LoadedExtensionEntry>,
    logs: Vec<String>,
}

impl Default for HostManagerInner {
    fn default() -> Self {
        Self {
            // Fail-closed by default until explicitly synced with a trusted workspace.
            restricted_mode: true,
            loaded: BTreeMap::new(),
            logs: Vec::new(),
        }
    }
}

/// Thread-safe runtime manager for productive WebAssembly Component Model extensions.
pub struct ExtensionHostManager {
    inner: RwLock<HostManagerInner>,
}

impl Default for ExtensionHostManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionHostManager {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(HostManagerInner::default()),
        }
    }

    /// Synchronizes Workspace Trust state. Entering Restricted Mode (`trusted == false`)
    /// immediately unloads all running WASM extensions and clears their live contributions.
    pub fn sync_workspace_trust(&self, trusted: bool) -> DcResult<()> {
        let mut guard = self.inner.write().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
        })?;
        guard.restricted_mode = !trusted;
        if !trusted {
            guard.loaded.clear();
            push_log(
                &mut guard.logs,
                "[SECURITY] Restricted Mode active: all WASM extensions unloaded.".to_string(),
            );
        }
        Ok(())
    }

    /// Immediately unloads a specific extension and removes all of its runtime contributions.
    pub fn unload_extension(&self, extension_id: &str) -> DcResult<bool> {
        let mut guard = self.inner.write().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
        })?;
        let removed = guard.loaded.remove(extension_id).is_some();
        if removed {
            push_log(
                &mut guard.logs,
                format!("[INFO] Unloaded WASM extension '{extension_id}'."),
            );
        }
        Ok(removed)
    }

    /// Returns a serializable snapshot of all active WASM extensions and their live contributions.
    pub fn snapshot(&self) -> DcResult<ExtensionHostSnapshot> {
        let guard = self.inner.read().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
        })?;
        Ok(build_snapshot(&guard))
    }

    /// Returns a workspace-enriched snapshot including whether any enabled WASM extensions are
    /// installed (for lazy activation) and the canonical list of project-disabled extension IDs.
    pub fn snapshot_for_workspace(
        &self,
        extensions: &[InstalledExtension],
        config_dir: &Path,
        workspace_root: Option<&Path>,
    ) -> DcResult<ExtensionHostSnapshot> {
        let mut snap = self.snapshot()?;
        snap.has_installed_wasm_extensions = extensions
            .iter()
            .any(|e| e.valid && e.enabled && e.manifest.wasm.is_some());
        if let Some(ws) = workspace_root {
            snap.disabled_for_active_workspace =
                workspace_disabled_extension_ids(config_dir, ws).unwrap_or_default();
        }
        Ok(snap)
    }

    /// Returns all active server configurations registered dynamically via WIT `configure-server`.
    pub fn active_server_configs(&self) -> DcResult<Vec<ExtensionServerConfigDto>> {
        let guard = self.inner.read().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
        })?;
        Ok(guard
            .loaded
            .values()
            .filter(|e| e.active)
            .flat_map(|e| e.server_configs.iter().cloned())
            .collect())
    }

    /// Activates all eligible installed WASM extensions matching `activation_event` (e.g.
    /// `onStartup`, `onLanguage:rust`, `onCommand:foo.bar`, `onFilePattern:src/main.rs`,
    /// `onChatSlashCommand:todo-audit`).
    ///
    /// Strictly refuses execution when `workspace_trusted == false` (Restricted Mode).
    pub fn activate_for_event(
        &self,
        extensions: &[InstalledExtension],
        activation_event: &str,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<ExtensionHostSnapshot> {
        if !workspace_trusted {
            let _ = self.sync_workspace_trust(false);
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension activation is blocked in Restricted Mode (untrusted workspace)",
            ));
        }

        let engine = SharedComponentEngine::global()?;
        {
            let mut guard = self.inner.write().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
            })?;
            guard.restricted_mode = false;
        }

        // Remove any previously loaded extensions that are now disabled or uninstalled.
        let active_enabled_ids: BTreeSet<&str> = extensions
            .iter()
            .filter(|e| e.valid && e.enabled && e.manifest.wasm.is_some())
            .map(|e| e.manifest.id.as_str())
            .collect();
        {
            let mut guard = self.inner.write().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
            })?;
            guard
                .loaded
                .retain(|id, _| active_enabled_ids.contains(id.as_str()));
        }

        for ext in extensions {
            if !ext.valid || !ext.enabled {
                continue;
            }
            let Some(ref wasm_spec) = ext.manifest.wasm else {
                continue;
            };
            if !manifest_matches_activation(&ext.manifest, activation_event) {
                continue;
            }

            let already_active = {
                let guard = self.inner.read().map_err(|_| {
                    DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
                })?;
                guard
                    .loaded
                    .get(&ext.manifest.id)
                    .is_some_and(|entry| entry.active)
            };
            if already_active {
                continue;
            }

            let Some(ref install_dir_str) = ext.install_dir else {
                continue;
            };
            let install_dir = Path::new(install_dir_str);
            let data_dir = config_dir
                .join("extensions")
                .join("data")
                .join(&ext.manifest.id);

            let compile_res = load_and_compile_component(&engine, install_dir, wasm_spec);
            let component = match compile_res {
                Ok(c) => c,
                Err(err) => {
                    let mut guard = self.inner.write().map_err(|_| {
                        DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
                    })?;
                    push_log(
                        &mut guard.logs,
                        format!(
                            "[ERROR] Failed compiling WASM extension '{}': {}",
                            ext.manifest.id, err.message
                        ),
                    );
                    continue;
                }
            };

            let policy =
                build_execution_policy(&ext.manifest, workspace_root, &data_dir, workspace_trusted);
            let activate_res =
                call_component_activate(&engine, &component, policy, activation_event);

            let mut guard = self.inner.write().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
            })?;
            match activate_res {
                Ok(effects) => {
                    let mut entry = LoadedExtensionEntry {
                        manifest: ext.manifest.clone(),
                        extension_data_dir: data_dir,
                        component,
                        active: true,
                        fuel_consumed_total: effects.fuel_consumed,
                        last_error: None,
                        commands: Vec::new(),
                        status_bar_items: Vec::new(),
                        notifications: Vec::new(),
                        diagnostics: Vec::new(),
                        server_configs: Vec::new(),
                        chat_slash_commands: Vec::new(),
                        chat_context_providers: Vec::new(),
                    };
                    apply_effects(&mut entry, &mut guard.logs, effects);
                    push_log(
                        &mut guard.logs,
                        format!(
                            "[INFO] Activated WASM extension '{}' via '{activation_event}' ({} cmd, {} statusbar, {} chat).",
                            entry.manifest.id,
                            entry.commands.len(),
                            entry.status_bar_items.len(),
                            entry.chat_slash_commands.len()
                        ),
                    );
                    guard.loaded.insert(ext.manifest.id.clone(), entry);
                }
                Err(err) => {
                    // Crash/trap/limit isolation: record error on this extension, never abort host!
                    let entry = LoadedExtensionEntry {
                        manifest: ext.manifest.clone(),
                        extension_data_dir: data_dir,
                        component,
                        active: false,
                        fuel_consumed_total: 0,
                        last_error: Some(err.message.clone()),
                        commands: Vec::new(),
                        status_bar_items: Vec::new(),
                        notifications: Vec::new(),
                        diagnostics: Vec::new(),
                        server_configs: Vec::new(),
                        chat_slash_commands: Vec::new(),
                        chat_context_providers: Vec::new(),
                    };
                    push_log(
                        &mut guard.logs,
                        format!(
                            "[ERROR] Activation of '{}' failed safely: {}",
                            ext.manifest.id, err.message
                        ),
                    );
                    guard.loaded.insert(ext.manifest.id.clone(), entry);
                }
            }
        }

        self.snapshot()
    }

    /// Executes a registered WASM extension command (lazy-activating via `onCommand:<id>` first).
    #[allow(clippy::too_many_arguments)]
    pub fn execute_command(
        &self,
        extensions: &[InstalledExtension],
        command_id: &str,
        args_json: &str,
        active_doc: Option<&ExtensionDocumentSnapshot>,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<ExtensionCommandExecutionResult> {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Executing extension commands is blocked in Restricted Mode",
            ));
        }
        let activation_event = format!("onCommand:{command_id}");
        let _ = self.activate_for_event(
            extensions,
            &activation_event,
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;

        let target = {
            let guard = self.inner.read().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
            })?;
            guard
                .loaded
                .values()
                .find(|entry| {
                    entry.active
                        && (entry.commands.iter().any(|c| c.id == command_id)
                            || entry
                                .manifest
                                .contributes
                                .commands
                                .iter()
                                .any(|c| c.id == command_id))
                })
                .cloned()
        };

        let Some(entry) = target else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("No active WASM extension registered command '{command_id}'"),
            ));
        };

        let engine = SharedComponentEngine::global()?;
        let policy = build_execution_policy(
            &entry.manifest,
            workspace_root,
            &entry.extension_data_dir,
            workspace_trusted,
        );
        let res = call_component_execute_command(
            &engine,
            &entry.component,
            policy,
            command_id,
            args_json,
            active_doc,
        );

        let mut guard = self.inner.write().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
        })?;
        let inner = &mut *guard;
        match res {
            Ok((cmd_res, effects)) => {
                if let Some(slot) = inner.loaded.get_mut(&entry.manifest.id) {
                    apply_effects(slot, &mut inner.logs, effects);
                }
                Ok(cmd_res)
            }
            Err(err) => {
                if let Some(slot) = inner.loaded.get_mut(&entry.manifest.id) {
                    slot.last_error = Some(err.message.clone());
                }
                push_log(
                    &mut inner.logs,
                    format!(
                        "[ERROR] Command '{}' in '{}' failed safely: {}",
                        command_id, entry.manifest.id, err.message
                    ),
                );
                Err(err)
            }
        }
    }

    fn activate_for_document(
        &self,
        extensions: &[InstalledExtension],
        doc: &ExtensionDocumentSnapshot,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<()> {
        let _ = self.activate_for_event(
            extensions,
            &format!("onLanguage:{}", doc.language_id),
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;
        let _ = self.activate_for_event(
            extensions,
            &format!("onFilePattern:{}", doc.file_path),
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;
        Ok(())
    }

    /// Runs `analyze-document` across all active extensions matching the document's language/path.
    pub fn analyze_document(
        &self,
        extensions: &[InstalledExtension],
        doc: &ExtensionDocumentSnapshot,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<Vec<ExtensionDiagnosticDto>> {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension document analysis is blocked in Restricted Mode",
            ));
        }
        self.activate_for_document(
            extensions,
            doc,
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;

        let active_entries = self.clone_active_entries()?;
        let engine = SharedComponentEngine::global()?;
        let mut all_diags = Vec::new();

        for entry in active_entries {
            if !entry
                .manifest
                .permissions
                .contains(&ExtensionPermission::EditorIntelligence)
            {
                continue;
            }
            let policy = build_execution_policy(
                &entry.manifest,
                workspace_root,
                &entry.extension_data_dir,
                workspace_trusted,
            );
            match call_component_analyze_document(&engine, &entry.component, policy, doc) {
                Ok((diags, effects)) => {
                    let mut guard = self.inner.write().map_err(|_| {
                        DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
                    })?;
                    let inner = &mut *guard;
                    if let Some(slot) = inner.loaded.get_mut(&entry.manifest.id) {
                        slot.diagnostics.retain(|d| d.file_path != doc.file_path);
                        slot.diagnostics.extend(diags.iter().cloned());
                        apply_effects(slot, &mut inner.logs, effects);
                    }
                    all_diags.extend(diags);
                }
                Err(err) => {
                    self.record_entry_error(&entry.manifest.id, &err.message);
                }
            }
        }
        Ok(all_diags)
    }

    /// Runs `provide-completions` across active WASM extensions (triggering lazy doc activation).
    pub fn provide_completions(
        &self,
        extensions: &[InstalledExtension],
        doc: &ExtensionDocumentSnapshot,
        pos: ExtensionPositionDto,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<Vec<ExtensionCompletionDto>> {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension completions are blocked in Restricted Mode",
            ));
        }
        self.activate_for_document(
            extensions,
            doc,
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;
        let active_entries = self.clone_active_entries()?;
        let engine = SharedComponentEngine::global()?;
        let mut out = Vec::new();
        for entry in active_entries {
            if !entry
                .manifest
                .permissions
                .contains(&ExtensionPermission::EditorIntelligence)
            {
                continue;
            }
            let policy = build_execution_policy(
                &entry.manifest,
                workspace_root,
                &entry.extension_data_dir,
                workspace_trusted,
            );
            match call_component_completions(&engine, &entry.component, policy, doc, pos) {
                Ok((items, effects)) => {
                    self.record_entry_effects(&entry.manifest.id, effects);
                    out.extend(items);
                }
                Err(err) => self.record_entry_error(&entry.manifest.id, &err.message),
            }
        }
        Ok(out)
    }

    /// Runs `provide-hover` across active WASM extensions (triggering lazy doc activation).
    pub fn provide_hover(
        &self,
        extensions: &[InstalledExtension],
        doc: &ExtensionDocumentSnapshot,
        pos: ExtensionPositionDto,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<Vec<ExtensionHoverDto>> {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension hover providers are blocked in Restricted Mode",
            ));
        }
        self.activate_for_document(
            extensions,
            doc,
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;
        let active_entries = self.clone_active_entries()?;
        let engine = SharedComponentEngine::global()?;
        let mut out = Vec::new();
        for entry in active_entries {
            if !entry
                .manifest
                .permissions
                .contains(&ExtensionPermission::EditorIntelligence)
            {
                continue;
            }
            let policy = build_execution_policy(
                &entry.manifest,
                workspace_root,
                &entry.extension_data_dir,
                workspace_trusted,
            );
            match call_component_hover(&engine, &entry.component, policy, doc, pos) {
                Ok((maybe_hover, effects)) => {
                    self.record_entry_effects(&entry.manifest.id, effects);
                    if let Some(hover) = maybe_hover {
                        out.push(hover);
                    }
                }
                Err(err) => self.record_entry_error(&entry.manifest.id, &err.message),
            }
        }
        Ok(out)
    }

    /// Runs `provide-code-actions` across active WASM extensions (triggering lazy doc activation).
    pub fn provide_code_actions(
        &self,
        extensions: &[InstalledExtension],
        doc: &ExtensionDocumentSnapshot,
        line: u32,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<Vec<ExtensionCodeActionDto>> {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension code actions are blocked in Restricted Mode",
            ));
        }
        self.activate_for_document(
            extensions,
            doc,
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;
        let active_entries = self.clone_active_entries()?;
        let engine = SharedComponentEngine::global()?;
        let mut out = Vec::new();
        for entry in active_entries {
            if !entry
                .manifest
                .permissions
                .contains(&ExtensionPermission::EditorIntelligence)
            {
                continue;
            }
            let policy = build_execution_policy(
                &entry.manifest,
                workspace_root,
                &entry.extension_data_dir,
                workspace_trusted,
            );
            match call_component_code_actions(&engine, &entry.component, policy, doc, line) {
                Ok((actions, effects)) => {
                    self.record_entry_effects(&entry.manifest.id, effects);
                    out.extend(actions);
                }
                Err(err) => self.record_entry_error(&entry.manifest.id, &err.message),
            }
        }
        Ok(out)
    }

    /// Executes an AI Chat slash command contributed by an active WASM extension.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_chat_slash_command(
        &self,
        extensions: &[InstalledExtension],
        name: &str,
        prompt: &str,
        active_doc: Option<&ExtensionDocumentSnapshot>,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<ExtensionChatResponseDto> {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension chat slash commands are blocked in Restricted Mode",
            ));
        }
        let clean = name.trim().trim_start_matches('/');
        let _ = self.activate_for_event(
            extensions,
            &format!("onChatSlashCommand:{clean}"),
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;

        let target = {
            let guard = self.inner.read().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
            })?;
            guard
                .loaded
                .values()
                .find(|entry| {
                    entry.active
                        && (entry.chat_slash_commands.iter().any(|c| c.name == clean)
                            || entry
                                .manifest
                                .contributes
                                .chat_slash_commands
                                .iter()
                                .any(|c| c.name == clean))
                })
                .cloned()
        };

        let Some(entry) = target else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("No active WASM extension handles chat slash command '/{clean}'"),
            ));
        };

        let engine = SharedComponentEngine::global()?;
        let policy = build_execution_policy(
            &entry.manifest,
            workspace_root,
            &entry.extension_data_dir,
            workspace_trusted,
        );
        let (resp, effects) = call_component_chat_slash_command(
            &engine,
            &entry.component,
            policy,
            clean,
            prompt,
            active_doc,
        )?;
        self.record_entry_effects(&entry.manifest.id, effects);
        Ok(resp)
    }

    /// Resolves an AI Chat context provider contributed by an active WASM extension (with lazy activation).
    #[allow(clippy::too_many_arguments)]
    pub fn resolve_chat_context(
        &self,
        extensions: &[InstalledExtension],
        provider_id: &str,
        query: &str,
        active_doc: Option<&ExtensionDocumentSnapshot>,
        workspace_root: &Path,
        config_dir: &Path,
        workspace_trusted: bool,
    ) -> DcResult<String> {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension chat context providers are blocked in Restricted Mode",
            ));
        }
        let _ = self.activate_for_event(
            extensions,
            &format!("onChatContext:{provider_id}"),
            workspace_root,
            config_dir,
            workspace_trusted,
        )?;
        if let Some(doc) = active_doc {
            self.activate_for_document(
                extensions,
                doc,
                workspace_root,
                config_dir,
                workspace_trusted,
            )?;
        }
        let target = {
            let guard = self.inner.read().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
            })?;
            guard
                .loaded
                .values()
                .find(|entry| {
                    entry.active
                        && (entry
                            .chat_context_providers
                            .iter()
                            .any(|p| p.id == provider_id)
                            || entry
                                .manifest
                                .contributes
                                .chat_context_providers
                                .iter()
                                .any(|p| p.id == provider_id))
                })
                .cloned()
        };

        let Some(entry) = target else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "No active WASM extension registered chat context provider '{provider_id}'"
                ),
            ));
        };

        let engine = SharedComponentEngine::global()?;
        let policy = build_execution_policy(
            &entry.manifest,
            workspace_root,
            &entry.extension_data_dir,
            workspace_trusted,
        );
        let (text, effects) = call_component_chat_context(
            &engine,
            &entry.component,
            policy,
            provider_id,
            query,
            active_doc,
        )?;
        self.record_entry_effects(&entry.manifest.id, effects);
        Ok(text)
    }

    fn clone_active_entries(&self) -> DcResult<Vec<LoadedExtensionEntry>> {
        let guard = self.inner.read().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "ExtensionHostManager lock poisoned")
        })?;
        Ok(guard
            .loaded
            .values()
            .filter(|e| e.active)
            .cloned()
            .collect())
    }

    fn record_entry_effects(&self, ext_id: &str, effects: ComponentInvocationEffects) {
        if let Ok(mut guard) = self.inner.write()
            && let Some(slot) = guard.loaded.get_mut(ext_id)
        {
            let mut logs = Vec::new();
            apply_effects(slot, &mut logs, effects);
            for line in logs {
                push_log(&mut guard.logs, line);
            }
        }
    }

    fn record_entry_error(&self, ext_id: &str, msg: &str) {
        if let Ok(mut guard) = self.inner.write() {
            if let Some(slot) = guard.loaded.get_mut(ext_id) {
                slot.last_error = Some(msg.to_string());
            }
            push_log(
                &mut guard.logs,
                format!("[ERROR] Extension '{ext_id}' failed safely: {msg}"),
            );
        }
    }
}

fn load_and_compile_component(
    engine: &SharedComponentEngine,
    install_dir: &Path,
    spec: &crate::manifest_ext::WasmExtensionSpec,
) -> DcResult<Component> {
    let wasm_path = resolve_confined_relative_path(install_dir, Path::new(&spec.entry))?;
    let bytes = fs::read(&wasm_path).map_err(|err| DcError::from_io(err, &wasm_path))?;
    if let Some(ref expected_sha) = spec.sha256 {
        verify_package_sha256(&bytes, expected_sha)?;
    }
    engine.compile_component(&bytes)
}

fn apply_effects(
    entry: &mut LoadedExtensionEntry,
    logs: &mut Vec<String>,
    effects: ComponentInvocationEffects,
) {
    entry.fuel_consumed_total = entry
        .fuel_consumed_total
        .saturating_add(effects.fuel_consumed);
    for cmd in effects.commands {
        if let Some(existing) = entry.commands.iter_mut().find(|c| c.id == cmd.id) {
            *existing = cmd;
        } else {
            entry.commands.push(cmd);
        }
    }
    for sb in effects.status_bar_items {
        if let Some(existing) = entry.status_bar_items.iter_mut().find(|s| s.id == sb.id) {
            *existing = sb;
        } else {
            entry.status_bar_items.push(sb);
        }
    }
    for note in effects.notifications {
        entry.notifications.push(note);
        if entry.notifications.len() > MAX_RETAINED_NOTIFICATIONS {
            entry.notifications.remove(0);
        }
    }
    for srv in effects.server_configs {
        if let Some(existing) = entry.server_configs.iter_mut().find(|s| s.id == srv.id) {
            *existing = srv;
        } else {
            entry.server_configs.push(srv);
        }
    }
    for sc in effects.chat_slash_commands {
        if let Some(existing) = entry
            .chat_slash_commands
            .iter_mut()
            .find(|c| c.name == sc.name)
        {
            *existing = sc;
        } else {
            entry.chat_slash_commands.push(sc);
        }
    }
    for cp in effects.chat_context_providers {
        if let Some(existing) = entry
            .chat_context_providers
            .iter_mut()
            .find(|p| p.id == cp.id)
        {
            *existing = cp;
        } else {
            entry.chat_context_providers.push(cp);
        }
    }
    for line in effects.logs {
        push_log(logs, line);
    }
}

fn push_log(logs: &mut Vec<String>, line: String) {
    logs.push(line);
    if logs.len() > MAX_RETAINED_LOGS {
        let excess = logs.len() - MAX_RETAINED_LOGS;
        logs.drain(0..excess);
    }
}

fn build_snapshot(inner: &HostManagerInner) -> ExtensionHostSnapshot {
    let mut snapshot = ExtensionHostSnapshot {
        restricted_mode: inner.restricted_mode,
        logs: inner.logs.clone(),
        ..ExtensionHostSnapshot::default()
    };
    for entry in inner.loaded.values() {
        snapshot.loaded_extensions.push(ExtensionRuntimeStatusDto {
            extension_id: entry.manifest.id.clone(),
            version: entry.manifest.version.clone(),
            active: entry.active,
            activation_events: entry.manifest.activation_events.clone(),
            fuel_consumed_total: entry.fuel_consumed_total,
            last_error: entry.last_error.clone(),
        });
        snapshot.commands.extend(entry.commands.iter().cloned());
        snapshot
            .status_bar_items
            .extend(entry.status_bar_items.iter().cloned());
        snapshot
            .notifications
            .extend(entry.notifications.iter().cloned());
        snapshot
            .diagnostics
            .extend(entry.diagnostics.iter().cloned());
        snapshot
            .server_configs
            .extend(entry.server_configs.iter().cloned());
        snapshot
            .chat_slash_commands
            .extend(entry.chat_slash_commands.iter().cloned());
        snapshot
            .chat_context_providers
            .extend(entry.chat_context_providers.iter().cloned());
    }
    snapshot
}
