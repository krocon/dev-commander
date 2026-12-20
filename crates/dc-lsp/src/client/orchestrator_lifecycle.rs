use super::*;

impl LspOrchestrator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Configures the IDE application config directory used for isolated LSP server discovery
    /// (`<config_dir>/lsp-servers/`) and custom server configs (`lsp.json`, `.dc/lsp.json`).
    pub fn set_config_dir(&self, dir: PathBuf) {
        let mut guard = match self.config_dir.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = Some(dir);
    }

    /// Returns the configured IDE application config directory, if set.
    #[must_use]
    pub fn config_dir(&self) -> Option<PathBuf> {
        let guard = match self.config_dir.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.clone()
    }

    /// Returns `<config_dir>/lsp-servers` if configured.
    #[must_use]
    pub fn lsp_servers_dir(&self) -> Option<PathBuf> {
        self.config_dir().map(|d| d.join("lsp-servers"))
    }

    /// Returns the shared [`DocumentRopeStore`] used by all managed clients.
    #[must_use]
    pub fn ropes(&self) -> Arc<DocumentRopeStore> {
        Arc::clone(&self.ropes)
    }

    /// Subscribes to aggregated live LSP events across all managed servers.
    pub fn subscribe(&self) -> broadcast::Receiver<LspEvent> {
        self.events.subscribe()
    }

    /// Configures OSGi bundle JARs (such as `com.microsoft.java.debug.plugin-*.jar`) passed to
    /// `jdtls` when starting Java language servers in trusted workspaces.
    pub fn set_java_bundles(&self, bundles: Vec<String>) {
        let mut guard = match self.java_bundles.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = bundles;
    }

    /// Invokes LSP `workspace/executeCommand` on an active server of `kind`.
    pub async fn execute_command(
        &self,
        kind: LspServerKind,
        command: &str,
        arguments: Vec<Value>,
    ) -> DcResult<Value> {
        let client = self.client(kind).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "No active '{}' language server running",
                    kind.display_name()
                ),
            )
        })?;
        client.execute_command(command, arguments).await
    }

    /// Registers a client keyed by `(kind, workspace_root)`.
    pub fn register_client(&self, kind: LspServerKind, client: Arc<LspClient>) {
        let root_str = client
            .status()
            .workspace_root
            .map(|r| normalize_root_key(Path::new(&r)))
            .unwrap_or_default();
        self.register_client_for_root(LspServerInstanceKey::new(kind, root_str), client);
    }

    /// Registers a client under an explicit `(kind, root_path)` instance key and relays its events.
    pub fn register_client_for_root(&self, key: LspServerInstanceKey, client: Arc<LspClient>) {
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
        let mut guard = match self.clients.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(key, client);
    }

    /// Replaces the active workspace folder list and notifies all running language servers via
    /// `workspace/didChangeWorkspaceFolders`.
    pub fn update_workspace_folders(&self, folders: Vec<PathBuf>) {
        let (added, removed) = {
            let mut guard = match self.workspace_folders.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let prev_set: HashSet<String> = guard.iter().map(|p| normalize_root_key(p)).collect();
            let next_set: HashSet<String> = folders.iter().map(|p| normalize_root_key(p)).collect();
            let added: Vec<PathBuf> = folders
                .iter()
                .filter(|p| !prev_set.contains(&normalize_root_key(p)))
                .cloned()
                .collect();
            let removed: Vec<PathBuf> = guard
                .iter()
                .filter(|p| !next_set.contains(&normalize_root_key(p)))
                .cloned()
                .collect();
            *guard = folders;
            (added, removed)
        };

        if added.is_empty() && removed.is_empty() {
            return;
        }
        let active = self.all_clients();
        for client in active {
            let _ = client.did_change_workspace_folders(&added, &removed);
        }
    }

    /// Returns the currently registered workspace folders.
    #[must_use]
    pub fn workspace_folders(&self) -> Vec<PathBuf> {
        match self.workspace_folders.read() {
            Ok(g) => g.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Configures formatting server priority order for a language ID (e.g. `"python": [PythonRuff, Python]`).
    pub fn set_formatting_priority(
        &self,
        language_id: impl Into<String>,
        order: Vec<LspServerKind>,
    ) {
        let mut guard = match self.formatting_priority.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(language_id.into().trim().to_ascii_lowercase(), order);
    }

    /// Returns configured formatting server priority order for `language_id`, if any.
    #[must_use]
    pub fn formatting_priority_for(&self, language_id: &str) -> Vec<LspServerKind> {
        let guard = match self.formatting_priority.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard
            .get(&language_id.trim().to_ascii_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    /// Returns all currently registered active clients (built-in + custom).
    #[must_use]
    pub fn all_clients(&self) -> Vec<Arc<LspClient>> {
        let mut all: Vec<Arc<LspClient>> = {
            let guard = match self.clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.values().cloned().collect()
        };
        let custom_guard = match self.custom_clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        all.extend(custom_guard.values().map(|(_, c)| Arc::clone(c)));
        all
    }

    /// Returns recent stderr / log lines captured for `kind` (merged across roots).
    pub fn recent_logs(&self, kind: LspServerKind) -> Vec<String> {
        let mut logs: Vec<String> = {
            let guard = match self.clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard
                .iter()
                .filter(|(k, _)| k.kind == kind)
                .flat_map(|(_, c)| c.recent_logs())
                .collect()
        };
        if kind == LspServerKind::Custom {
            let custom_guard = match self.custom_clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            logs.extend(custom_guard.values().flat_map(|(_, c)| c.recent_logs()));
        }
        logs
    }

    /// Returns the first active client matching `kind`, if started.
    pub fn client(&self, kind: LspServerKind) -> Option<Arc<LspClient>> {
        if kind == LspServerKind::Custom {
            let custom_guard = match self.custom_clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some((_, client)) = custom_guard.values().next() {
                return Some(Arc::clone(client));
            }
        }
        let guard = match self.clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard
            .iter()
            .find(|(k, _)| k.kind == kind)
            .map(|(_, c)| Arc::clone(c))
    }

    /// Returns the active custom client matching exact `(server_id, root)`.
    pub fn custom_client_for_root(&self, server_id: &str, root: &Path) -> Option<Arc<LspClient>> {
        let key = (server_id.to_owned(), normalize_root_key(root));
        let guard = match self.custom_clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.get(&key).map(|(_, c)| Arc::clone(c))
    }

    /// Returns the active client matching exact `(kind, root)`.
    pub fn client_for_root(&self, kind: LspServerKind, root: &Path) -> Option<Arc<LspClient>> {
        let key = LspServerInstanceKey::new(kind, normalize_root_key(root));
        let guard = match self.clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.get(&key).cloned()
    }

    /// Resolves all active clients applicable to `uri` (primary first, then supplementary,
    /// followed by matching custom servers), routing each server to its nearest project root!
    #[must_use]
    pub fn clients_for_uri(&self, uri: &str, language_id: Option<&str>) -> Vec<Arc<LspClient>> {
        let file_path = file_uri_to_path(uri);
        let plan = language_id
            .and_then(server_kinds_for_language_id)
            .or_else(|| file_path.as_deref().and_then(server_kinds_for_path));

        let folders = self.workspace_folders();
        let mut matched = Vec::new();
        if let Some(plan) = plan {
            let guard = match self.clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            for kind in plan.all_kinds() {
                if let Some(client) =
                    select_best_client_for_kind(&guard, kind, file_path.as_deref(), &folders)
                {
                    matched.push(client);
                }
            }
        }

        // Route matching active custom servers (selecting the most specific root per custom server ID)
        let custom_guard = match self.custom_clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let norm_file = file_path.as_deref().map(normalize_root_key);
        let mut best_custom: BTreeMap<&str, (usize, Arc<LspClient>)> = BTreeMap::new();
        for ((server_id, root_key), (spec, client)) in custom_guard.iter() {
            if !spec.matches_document(file_path.as_deref(), language_id) {
                continue;
            }
            let score = match norm_file.as_deref() {
                Some(fp) if fp == root_key || fp.starts_with(&format!("{root_key}/")) => {
                    root_key.len() + 1
                }
                Some(_) if !root_key.is_empty() => continue,
                _ => 0,
            };
            match best_custom.get(server_id.as_str()) {
                Some((prev_score, _)) if *prev_score >= score => {}
                _ => {
                    best_custom.insert(server_id.as_str(), (score, Arc::clone(client)));
                }
            }
        }
        for (_, (_, client)) in best_custom {
            matched.push(client);
        }
        matched
    }

    /// Synchronizes a newly opened document directly from Rust (`dc-editor-core` Rope) to all
    /// matching running language servers without traversing IPC.
    pub fn sync_open_document(&self, uri: &str, language_id: &str, rope: Rope) -> i32 {
        let key = normalize_uri_key(uri);
        self.ropes.upsert(uri, rope.clone());

        let version = {
            let mut docs = match self.tracked_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let entry = docs.entry(key).or_insert_with(|| TrackedDocumentState {
                uri: uri.to_owned(),
                language_id: language_id.to_owned(),
                version: 0,
            });
            entry.uri = uri.to_owned();
            entry.language_id = language_id.to_owned();
            entry.version = entry.version.saturating_add(1);
            entry.version
        };

        let text = rope.to_string();
        for client in self.clients_for_uri(uri, Some(language_id)) {
            if client.is_document_open(uri) {
                let _ = client.send_did_change_wire(
                    uri,
                    version,
                    vec![TextDocumentContentChange::full(text.clone())],
                );
            } else {
                let _ = client.did_open(uri, language_id, version, &text);
            }
        }
        version
    }

    /// Synchronizes incremental `dc-editor-core` Rope mutations directly in Rust to all matching
    /// language servers with monotonic versioning.
    pub fn sync_document_mutations(
        &self,
        uri: &str,
        language_id: &str,
        post_edit_rope: Rope,
        mutations: &[LspSyncMutation],
    ) -> i32 {
        let key = normalize_uri_key(uri);
        self.ropes.upsert(uri, post_edit_rope.clone());

        let version = {
            let mut docs = match self.tracked_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let entry = docs.entry(key).or_insert_with(|| TrackedDocumentState {
                uri: uri.to_owned(),
                language_id: language_id.to_owned(),
                version: 0,
            });
            entry.uri = uri.to_owned();
            if !language_id.is_empty() {
                entry.language_id = language_id.to_owned();
            }
            entry.version = entry.version.saturating_add(1);
            entry.version
        };

        let effective_lang = if language_id.is_empty() {
            None
        } else {
            Some(language_id)
        };
        let clients = self.clients_for_uri(uri, effective_lang);
        let mut full_text_cache: Option<String> = None;

        for client in clients {
            if !client.is_document_open(uri) {
                let text = full_text_cache.get_or_insert_with(|| post_edit_rope.to_string());
                let _ = client.did_open(uri, language_id, version, text);
            } else if !mutations.is_empty() {
                let _ = client.send_sync_mutations(uri, version, &post_edit_rope, mutations);
            }
        }
        version
    }

    /// Ensures every applicable running server has received `didOpen` for a tracked document
    /// before executing any LSP query.
    pub fn ensure_document_synced(&self, uri: &str, language_id: Option<&str>) {
        let key = normalize_uri_key(uri);
        let tracked = {
            let docs = match self.tracked_docs.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            docs.get(&key).cloned()
        };
        let Some(state) = tracked else {
            return;
        };
        let Some(rope) = self.ropes.get_open(uri) else {
            return;
        };
        let lang = language_id.unwrap_or(state.language_id.as_str());
        let clients = self.clients_for_uri(uri, Some(lang));
        let mut text_cache: Option<String> = None;
        for client in clients {
            if !client.is_document_open(uri) {
                let text = text_cache.get_or_insert_with(|| rope.to_string());
                let _ = client.did_open(&state.uri, lang, state.version, text);
            }
        }
    }

    /// Notifies all matching servers that a document was saved.
    ///
    /// Only includes document `text` for servers that advertised `textDocumentSync.save.includeText`.
    pub fn sync_save_document(&self, uri: &str, language_id: Option<&str>, text: Option<&str>) {
        for client in self.clients_for_uri(uri, language_id) {
            if client.is_document_open(uri) {
                let payload_text = if client.capabilities_summary().save_include_text {
                    text
                } else {
                    None
                };
                let _ = client.did_save(uri, payload_text);
            }
        }
    }

    /// Closes a document across every language server that had it open and evicts its live Rope.
    pub fn sync_close_document(&self, uri: &str) {
        let key = normalize_uri_key(uri);
        {
            let mut docs = match self.tracked_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            docs.remove(&key);
        }
        self.ropes.remove(uri);
        for client in self.all_clients() {
            if client.is_document_open(uri) {
                let _ = client.did_close(uri);
            }
        }
    }

    /// Broadcasts `workspace/didChangeWatchedFiles` to every running language server.
    pub fn did_change_watched_files_all(&self, changes: &[LspFileEvent]) {
        if changes.is_empty() {
            return;
        }
        for client in self.all_clients() {
            let _ = client.did_change_watched_files(changes);
        }
    }
}
