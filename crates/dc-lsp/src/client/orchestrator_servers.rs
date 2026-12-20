use super::*;

impl LspOrchestrator {
    /// Discovers, spawns, and initializes the requested language server for `workspace_root`
    /// in Restricted Mode (`workspace_trusted = false`) by default.
    pub async fn start_server(
        &self,
        workspace_root: &Path,
        kind: LspServerKind,
    ) -> DcResult<LspServerStatus> {
        self.start_server_with_trust(workspace_root, kind, false)
            .await
    }

    /// Discovers, spawns, and initializes the requested language server for `project_root`
    /// while enforcing Workspace Trust for workspace-local binaries (`node_modules/.bin`, `.venv`).
    pub async fn start_server_with_trust(
        &self,
        project_root: &Path,
        kind: LspServerKind,
        workspace_trusted: bool,
    ) -> DcResult<LspServerStatus> {
        if kind == LspServerKind::Custom {
            let Some(cfg_dir) = self.config_dir() else {
                return Err(DcError::new(
                    DcErrorCode::NotFound,
                    "No config directory configured for custom LSP servers",
                ));
            };
            let specs =
                effective_custom_servers_for_workspace(&cfg_dir, project_root, workspace_trusted)?;
            let mut first_status: Option<LspServerStatus> = None;
            for spec in specs {
                if let Ok(st) = self
                    .start_custom_server_with_trust(&spec, project_root, workspace_trusted)
                    .await
                    && first_status.is_none()
                {
                    first_status = Some(st);
                }
            }
            return first_status.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    "No enabled/approved custom LSP server configured for this workspace",
                )
            });
        }

        let root_key = normalize_root_key(project_root);
        let instance_key = LspServerInstanceKey::new(kind, root_key);

        if let Some(existing) = self.client_for_root(kind, project_root) {
            let st = existing.status();
            if matches!(
                st.state,
                LspServerState::Ready | LspServerState::Indexing | LspServerState::Starting
            ) {
                return Ok(st);
            }
        }

        // Discover + pre-flight verify ONLY the requested server kind off the Tokio async pool.
        let detected = crate::preflight::discover_and_verify_server_for_start(
            project_root.to_path_buf(),
            self.workspace_folders(),
            kind,
            workspace_trusted,
            self.lsp_servers_dir(),
        )
        .await?;

        let restart_count = {
            let guard = match self.restart_counts.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            *guard.get(&instance_key).unwrap_or(&0)
        };

        {
            let mut cfgs = match self.launch_configs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            cfgs.insert(
                instance_key.clone(),
                (project_root.to_path_buf(), workspace_trusted),
            );
        }

        let client = Arc::new(LspClient::spawn_with_ropes_verified(
            &detected,
            project_root,
            restart_count,
            workspace_trusted,
            Arc::clone(&self.ropes),
        )?);
        if kind == LspServerKind::Python {
            let py_env =
                crate::python_env::detect_python_environment(project_root, None, workspace_trusted);
            client.set_python_path(py_env.selected.map(|env| env.python_path));
        }
        if kind == LspServerKind::Java && workspace_trusted {
            let bundles = match self.java_bundles.read() {
                Ok(g) => g.clone(),
                Err(poisoned) => poisoned.into_inner().clone(),
            };
            client.set_java_bundles(bundles);
        }
        let mut init_folders = self.workspace_folders();
        if !init_folders
            .iter()
            .any(|f| normalize_root_key(f) == instance_key.root)
        {
            init_folders.insert(0, project_root.to_path_buf());
        }
        client
            .initialize_with_folders(project_root, &init_folders)
            .await?;
        let status = client.status();
        self.register_client_for_root(instance_key, Arc::clone(&client));
        let _ = self.events.send(LspEvent::StatusChanged {
            status: status.clone(),
        });

        // Sync any already-open tracked documents belonging to this server/root immediately!
        self.sync_tracked_docs_to_client(&client, project_root);

        Ok(status)
    }

    /// Spawns, initializes, and registers a specific custom LSP server (`lsp.json` or approved
    /// `.dc/lsp.json`) keyed by `(spec.id, normalized_project_root)`.
    pub async fn start_custom_server_with_trust(
        &self,
        spec: &CustomLspServerSpec,
        project_root: &Path,
        workspace_trusted: bool,
    ) -> DcResult<LspServerStatus> {
        let root_key = normalize_root_key(project_root);
        let key = (spec.id.clone(), root_key.clone());

        if let Some(existing) = self.custom_client_for_root(&spec.id, project_root) {
            let st = existing.status();
            if matches!(
                st.state,
                LspServerState::Ready | LspServerState::Indexing | LspServerState::Starting
            ) {
                return Ok(st);
            }
        }

        let detected = spec.to_detected_server();
        crate::preflight::verify_server_preflight_async(
            detected.clone(),
            project_root.to_path_buf(),
        )
        .await?;
        let client = Arc::new(LspClient::spawn_with_ropes_verified(
            &detected,
            project_root,
            0,
            workspace_trusted,
            Arc::clone(&self.ropes),
        )?);
        let mut init_folders = self.workspace_folders();
        if !init_folders
            .iter()
            .any(|f| normalize_root_key(f) == root_key)
        {
            init_folders.insert(0, project_root.to_path_buf());
        }
        client
            .initialize_with_folders(project_root, &init_folders)
            .await?;
        let status = client.status();

        // Relay custom client events into orchestrator bus
        let mut rx = client.subscribe();
        let bus = self.events.clone();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let _ = bus.send(ev);
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        {
            let mut guard = match self.custom_clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.insert(key, (spec.clone(), Arc::clone(&client)));
        }

        let _ = self.events.send(LspEvent::StatusChanged {
            status: status.clone(),
        });
        self.sync_tracked_docs_to_custom_client(&client, spec, project_root);
        Ok(status)
    }

    /// Starts all detected primary + supplementary servers AND matching user/approved-project
    /// custom servers for `file_path` at their nearest project roots.
    pub async fn ensure_servers_for_document(
        &self,
        file_path: &Path,
        language_id: &str,
        workspace_trusted: bool,
    ) -> Vec<LspServerStatus> {
        let folders = self.workspace_folders();
        let mut started = Vec::new();
        if let Some(plan) =
            server_kinds_for_language_id(language_id).or_else(|| server_kinds_for_path(file_path))
        {
            for kind in plan.all_kinds() {
                let project_root = detect_project_root_for_file(file_path, kind, &folders);
                if let Some(existing) = self.client_for_root(kind, &project_root) {
                    let st = existing.status();
                    if matches!(
                        st.state,
                        LspServerState::Ready | LspServerState::Indexing | LspServerState::Starting
                    ) {
                        started.push(st);
                        continue;
                    }
                }
                if let Ok(st) = self
                    .start_server_with_trust(&project_root, kind, workspace_trusted)
                    .await
                {
                    started.push(st);
                }
            }
        }

        // Load user (`lsp.json`) + approved project (`.dc/lsp.json`, strictly gated by workspace_trusted)
        if let Some(cfg_dir) = self.config_dir() {
            let ws_root = folders
                .iter()
                .filter(|f| file_path.starts_with(f.as_path()))
                .max_by_key(|f| f.components().count())
                .cloned()
                .or_else(|| folders.first().cloned())
                .or_else(|| file_path.parent().map(Path::to_path_buf));
            if let Some(ws_root) = ws_root
                && let Ok(custom_specs) =
                    effective_custom_servers_for_workspace(&cfg_dir, &ws_root, workspace_trusted)
            {
                for spec in custom_specs {
                    if !spec.matches_document(Some(file_path), Some(language_id)) {
                        continue;
                    }
                    let custom_root = detect_project_root_for_custom_markers(
                        file_path,
                        &spec.root_markers,
                        &folders,
                    );
                    if let Ok(st) = self
                        .start_custom_server_with_trust(&spec, &custom_root, workspace_trusted)
                        .await
                    {
                        started.push(st);
                    }
                }
            }
        }
        started
    }

    pub(super) fn sync_tracked_docs_to_custom_client(
        &self,
        client: &LspClient,
        spec: &CustomLspServerSpec,
        project_root: &Path,
    ) {
        let tracked: Vec<TrackedDocumentState> = {
            let guard = match self.tracked_docs.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.values().cloned().collect()
        };
        let root_norm = normalize_root_key(project_root);
        for doc in tracked {
            let doc_path = file_uri_to_path(&doc.uri);
            if !spec.matches_document(doc_path.as_deref(), Some(&doc.language_id)) {
                continue;
            }
            if let Some(ref path) = doc_path {
                let norm_path = normalize_root_key(path);
                if norm_path != root_norm && !norm_path.starts_with(&format!("{root_norm}/")) {
                    continue;
                }
            }
            if !client.is_document_open(&doc.uri)
                && let Some(rope) = self.ropes.get_open(&doc.uri)
            {
                let _ = client.did_open(&doc.uri, &doc.language_id, doc.version, &rope.to_string());
            }
        }
    }

    pub(super) fn sync_tracked_docs_to_client(&self, client: &LspClient, project_root: &Path) {
        let tracked: Vec<TrackedDocumentState> = {
            let guard = match self.tracked_docs.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.values().cloned().collect()
        };
        let root_norm = normalize_root_key(project_root);
        let folders = self.workspace_folders();
        for doc in tracked {
            let plan = server_kinds_for_language_id(&doc.language_id).or_else(|| {
                file_uri_to_path(&doc.uri)
                    .as_deref()
                    .and_then(server_kinds_for_path)
            });
            let Some(plan) = plan else {
                continue;
            };
            if !plan.all_kinds().contains(&client.kind()) {
                continue;
            }
            if let Some(path) = file_uri_to_path(&doc.uri) {
                let doc_root = detect_project_root_for_file(&path, client.kind(), &folders);
                if normalize_root_key(&doc_root) != root_norm {
                    continue;
                }
            }
            if !client.is_document_open(&doc.uri)
                && let Some(rope) = self.ropes.get_open(&doc.uri)
            {
                let _ = client.did_open(&doc.uri, &doc.language_id, doc.version, &rope.to_string());
            }
        }
    }

    /// Checks whether the client for `kind` crashed unexpectedly and performs an exponential
    /// backoff restart (`1s -> 2s -> 4s`, up to 3 attempts).
    pub async fn ensure_client_alive(&self, kind: LspServerKind) -> DcResult<Arc<LspClient>> {
        let matched = {
            let guard = match self.clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard
                .iter()
                .find(|(k, _)| k.kind == kind)
                .map(|(k, c)| (k.clone(), Arc::clone(c)))
        };

        if let Some((instance_key, existing)) = matched {
            let st = existing.status();
            if !matches!(st.state, LspServerState::Error | LspServerState::Stopped)
                || existing.is_shutting_down()
            {
                return Ok(existing);
            }
            let attempts = {
                let guard = match self.restart_counts.read() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *guard.get(&instance_key).unwrap_or(&0)
            };
            if attempts < MAX_AUTO_CRASH_RESTARTS
                && let Some((root, trusted)) = {
                    let guard = match self.launch_configs.read() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    guard.get(&instance_key).cloned()
                }
            {
                let backoff_secs = 1_u64 << attempts.min(2);
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                let _ = self.restart_server_with_trust(&root, kind, trusted).await?;
                if let Some(revived) = self.client_for_root(kind, &root) {
                    return Ok(revived);
                }
            }
        }
        Err(DcError::new(
            DcErrorCode::NotFound,
            format!("language server '{}' is not running", kind.display_name()),
        ))
    }

    /// Shuts down an existing server for `kind` (if any), increments its restart count,
    /// and starts a fresh server instance.
    pub async fn restart_server(
        &self,
        workspace_root: &Path,
        kind: LspServerKind,
    ) -> DcResult<LspServerStatus> {
        self.restart_server_with_trust(workspace_root, kind, false)
            .await
    }

    /// Restarts the language server for `(kind, workspace_root)` with explicit Workspace Trust.
    pub async fn restart_server_with_trust(
        &self,
        workspace_root: &Path,
        kind: LspServerKind,
        workspace_trusted: bool,
    ) -> DcResult<LspServerStatus> {
        let instance_key = LspServerInstanceKey::new(kind, normalize_root_key(workspace_root));
        let _ = self.stop_server_for_root(kind, workspace_root).await;
        {
            let mut guard = match self.restart_counts.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let entry = guard.entry(instance_key).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        self.start_server_with_trust(workspace_root, kind, workspace_trusted)
            .await
    }

    /// Stops and removes the active language server for `(kind, workspace_root)`.
    pub async fn stop_server_for_root(
        &self,
        kind: LspServerKind,
        workspace_root: &Path,
    ) -> DcResult<()> {
        let key = LspServerInstanceKey::new(kind, normalize_root_key(workspace_root));
        let client = {
            let mut guard = match self.clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key)
        };
        if let Some(client) = client {
            client.shutdown().await?;
        }
        Ok(())
    }

    /// Stops and removes all active language servers of `kind`.
    pub async fn stop_server(&self, kind: LspServerKind) -> DcResult<()> {
        let mut matched: Vec<Arc<LspClient>> = {
            let mut guard = match self.clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let keys: Vec<LspServerInstanceKey> =
                guard.keys().filter(|k| k.kind == kind).cloned().collect();
            keys.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };
        if kind == LspServerKind::Custom {
            let mut custom_guard = match self.custom_clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            matched.extend(
                std::mem::take(&mut *custom_guard)
                    .into_values()
                    .map(|(_, c)| c),
            );
        }
        for client in matched {
            let _ = client.shutdown().await;
        }
        Ok(())
    }

    /// Shuts down all managed language servers cleanly (built-in + custom).
    pub async fn shutdown_all(&self) -> DcResult<()> {
        let mut active: Vec<Arc<LspClient>> = {
            let mut guard = match self.clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            std::mem::take(&mut *guard).into_values().collect()
        };
        {
            let mut custom_guard = match self.custom_clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            active.extend(
                std::mem::take(&mut *custom_guard)
                    .into_values()
                    .map(|(_, c)| c),
            );
        }
        for client in active {
            let _ = client.shutdown().await;
        }
        Ok(())
    }

    /// Returns status snapshots for all active language servers (built-in + custom).
    pub fn statuses(&self) -> Vec<LspServerStatus> {
        self.all_clients().into_iter().map(|c| c.status()).collect()
    }

    /// Returns merged, deduplicated diagnostics for a single document URI across all active servers.
    pub fn diagnostics_for_uri(&self, uri: &str) -> Vec<LspDiagnostic> {
        deduplicate_diagnostics(
            self.all_clients()
                .into_iter()
                .flat_map(|c| c.diagnostics_for_uri(uri))
                .collect(),
        )
    }

    /// Returns all merged, deduplicated diagnostics across every active language server.
    pub fn all_diagnostics(&self) -> Vec<LspDiagnostic> {
        deduplicate_diagnostics(
            self.all_clients()
                .into_iter()
                .flat_map(|c| c.all_diagnostics())
                .collect(),
        )
    }

    /// Delivers a `workspace/applyEdit` confirmation or rejection to the server owning `edit_id`.
    pub async fn respond_apply_edit(
        &self,
        edit_id: &str,
        applied: bool,
        failure_reason: Option<String>,
    ) -> bool {
        for client in self.all_clients() {
            if client
                .respond_apply_edit(edit_id, applied, failure_reason.clone())
                .await
            {
                return true;
            }
        }
        false
    }
}
