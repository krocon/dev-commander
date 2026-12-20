use super::*;

impl LanguagePackRegistry {
    /// Registers or replaces a disk-backed extension WASM language pack.
    pub fn register_extension_pack(
        &mut self,
        mut manifest: LanguagePackManifest,
        install_dir: PathBuf,
        wasm_file: PathBuf,
        queries: LanguagePackQuerySources,
    ) {
        manifest.source = LanguagePackSource::Extension;
        let id = manifest.id.clone();
        self.compiled.remove(&id);
        self.packs.insert(
            id,
            RegisteredPackEntry {
                manifest,
                payload: LanguagePackPayload::DiskWasm {
                    install_dir,
                    wasm_file,
                    queries,
                },
            },
        );
    }

    /// Unregisters an extension language pack. If the uninstalled extension shadowed a built-in
    /// pack ID, the original built-in pack is cleanly restored.
    pub fn unregister_extension_pack(&mut self, pack_id: &str) -> bool {
        if let Some(entry) = self.packs.get(pack_id)
            && entry.manifest.source == LanguagePackSource::Extension
        {
            self.packs.remove(pack_id);
            self.compiled.remove(pack_id);
            if let Some(builtin) = self.builtins.get(pack_id) {
                self.packs.insert(pack_id.to_owned(), builtin.clone());
            }
            return true;
        }
        false
    }

    /// Enables or disables any registered language pack.
    pub fn set_enabled(&mut self, pack_id: &str, enabled: bool) -> DcResult<LanguagePackStatus> {
        let entry = self.packs.get_mut(pack_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("language pack '{pack_id}' not found"),
            )
        })?;
        entry.manifest.enabled = enabled;
        if !enabled {
            self.compiled.remove(pack_id);
        }
        self.status_for(pack_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::Internal,
                format!("language pack '{pack_id}' vanished"),
            )
        })
    }

    /// Lists all registered language packs and their load state.
    #[must_use]
    pub fn list_statuses(&self) -> Vec<LanguagePackStatus> {
        self.packs
            .keys()
            .filter_map(|id| self.status_for(id))
            .collect()
    }

    #[must_use]
    pub fn status_for(&self, pack_id: &str) -> Option<LanguagePackStatus> {
        let entry = self.packs.get(pack_id)?;
        let (has_highlights, has_folds, has_outline, install_dir) = match &entry.payload {
            LanguagePackPayload::Native(_) => (true, true, true, None),
            LanguagePackPayload::EmbeddedWasm { queries, .. } => (
                queries.highlights.is_some(),
                queries.folds.is_some(),
                queries.outline.is_some(),
                None,
            ),
            LanguagePackPayload::DiskWasm {
                install_dir,
                queries,
                ..
            } => (
                queries.highlights.is_some(),
                queries.folds.is_some(),
                queries.outline.is_some(),
                Some(install_dir.to_string_lossy().into_owned()),
            ),
        };
        Some(LanguagePackStatus {
            manifest: entry.manifest.clone(),
            loaded: matches!(entry.payload, LanguagePackPayload::Native(_))
                || self.compiled.contains_key(pack_id),
            has_highlights_query: has_highlights,
            has_folds_query: has_folds,
            has_outline_query: has_outline,
            install_dir,
        })
    }

    /// Returns manifest for `pack_id` if registered.
    #[must_use]
    pub fn manifest(&self, pack_id: &str) -> Option<&LanguagePackManifest> {
        self.packs.get(pack_id).map(|e| &e.manifest)
    }

    /// Detects the best matching enabled language pack ID for a path and optional shebang line.
    #[must_use]
    pub fn detect_pack_id(&self, path: Option<&Path>, first_line: Option<&str>) -> Option<String> {
        self.match_pack_id(path, first_line, true)
    }

    fn match_pack_id(
        &self,
        path: Option<&Path>,
        first_line: Option<&str>,
        only_enabled: bool,
    ) -> Option<String> {
        if let Some(p) = path {
            let file_name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let file_name_lower = file_name.to_ascii_lowercase();
            let ext_lower = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
                .unwrap_or_default();

            // Prefer extension-installed packs over built-ins when overriding file types.
            for pass in [true, false] {
                for entry in self.packs.values() {
                    if only_enabled && !entry.manifest.enabled {
                        continue;
                    }
                    let is_ext = entry.manifest.source == LanguagePackSource::Extension;
                    if is_ext != pass {
                        continue;
                    }
                    if filename_matches(
                        &entry.manifest.file_associations.filenames,
                        &file_name_lower,
                    ) {
                        return Some(entry.manifest.id.clone());
                    }
                }
            }
            if !ext_lower.is_empty() {
                for pass in [true, false] {
                    for entry in self.packs.values() {
                        if only_enabled && !entry.manifest.enabled {
                            continue;
                        }
                        let is_ext = entry.manifest.source == LanguagePackSource::Extension;
                        if is_ext != pass {
                            continue;
                        }
                        if entry
                            .manifest
                            .file_associations
                            .extensions
                            .iter()
                            .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext_lower))
                        {
                            return Some(entry.manifest.id.clone());
                        }
                    }
                }
            }
        }

        if let Some(line) = first_line
            && let Some(interp) = extract_shebang_interpreter(line)
        {
            for entry in self.packs.values() {
                if only_enabled && !entry.manifest.enabled {
                    continue;
                }
                if entry
                    .manifest
                    .file_associations
                    .shebangs
                    .iter()
                    .any(|s| interp.eq_ignore_ascii_case(s) || interp.starts_with(&format!("{s}.")))
                {
                    return Some(entry.manifest.id.clone());
                }
            }
        }
        None
    }

    /// Returns a suggestion for a file path when no active language pack handles it.
    #[must_use]
    pub fn suggest_for_path(&self, path: &Path) -> LanguagePackSuggestion {
        let file_path = path.to_string_lossy().into_owned();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());

        if let Some(active_id) = self.match_pack_id(Some(path), None, true) {
            let name = self
                .packs
                .get(&active_id)
                .map(|p| p.manifest.name.clone())
                .unwrap_or_else(|| active_id.clone());
            return LanguagePackSuggestion {
                file_path,
                extension: ext,
                active_pack_id: Some(active_id),
                disabled_pack_id: None,
                suggested_pack_name: Some(name),
                can_install_via_extensions: false,
                message: "Active language pack matched.".to_owned(),
            };
        }

        if let Some(disabled_id) = self.match_pack_id(Some(path), None, false) {
            let name = self
                .packs
                .get(&disabled_id)
                .map(|p| p.manifest.name.clone())
                .unwrap_or_else(|| disabled_id.clone());
            return LanguagePackSuggestion {
                file_path,
                extension: ext,
                active_pack_id: None,
                disabled_pack_id: Some(disabled_id),
                suggested_pack_name: Some(name.clone()),
                can_install_via_extensions: true,
                message: format!(
                    "Language pack '{name}' is installed but disabled. Enable it to activate Tree-sitter highlighting and outline."
                ),
            };
        }

        let suggested_name = ext.as_deref().and_then(known_community_pack_name);
        let message = match (&ext, suggested_name) {
            (Some(e), Some(name)) => format!(
                "No language pack is installed for '.{e}' ({name}). Install a declarative Tree-sitter WASM language pack via Settings > Languages & LSP or Extensions."
            ),
            (Some(e), None) => format!(
                "Unknown file type '.{e}'. Install a declarative Tree-sitter WASM language pack via Extensions to enable syntax highlighting and symbol outline."
            ),
            (None, _) => {
                "No language pack matched this file. Install a declarative language pack via Extensions."
                    .to_owned()
            }
        };
        LanguagePackSuggestion {
            file_path,
            extension: ext,
            active_pack_id: None,
            disabled_pack_id: None,
            suggested_pack_name: suggested_name.map(str::to_owned),
            can_install_via_extensions: true,
            message,
        }
    }

    /// Loads (or returns cached) compiled WASM language pack for `pack_id`.
    pub fn get_or_load_wasm(
        &mut self,
        pack_id: &str,
    ) -> DcResult<Option<Arc<CompiledLanguagePack>>> {
        let Some(entry) = self.packs.get(pack_id) else {
            return Ok(None);
        };
        if !entry.manifest.enabled {
            return Ok(None);
        }
        if let Some(cached) = self.compiled.get(pack_id) {
            return Ok(Some(Arc::clone(cached)));
        }

        let compiled = match &entry.payload {
            LanguagePackPayload::Native(_) => return Ok(None),
            LanguagePackPayload::EmbeddedWasm { wasm_gz, queries } => {
                compile_wasm_pack(&entry.manifest, wasm_gz, queries)?
            }
            LanguagePackPayload::DiskWasm {
                wasm_file, queries, ..
            } => {
                let raw =
                    std::fs::read(wasm_file).map_err(|err| DcError::from_io(err, wasm_file))?;
                compile_wasm_pack(&entry.manifest, &raw, queries)?
            }
        };

        let arc = Arc::new(compiled);
        self.compiled.insert(pack_id.to_owned(), Arc::clone(&arc));
        Ok(Some(arc))
    }

    /// Clears all cached compiled WASM packs (useful for cold-load benchmarks and tests).
    pub fn clear_compiled_cache(&mut self) {
        self.compiled.clear();
    }
}

pub(super) fn filename_matches(patterns: &[String], lower_name: &str) -> bool {
    for pat in patterns {
        let p = pat.to_ascii_lowercase();
        if let Some(prefix) = p.strip_suffix('*') {
            if lower_name.starts_with(prefix) {
                return true;
            }
        } else if lower_name == p {
            return true;
        }
    }
    false
}

pub(super) fn extract_shebang_interpreter(first_line: &str) -> Option<String> {
    let trimmed = first_line.trim_start_matches('\u{feff}').trim();
    let rest = trimmed.strip_prefix("#!")?.trim();
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let first = *tokens.first()?;
    let bin_name = first.rsplit(['/', '\\']).next().unwrap_or(first);
    let effective = if bin_name == "env" {
        tokens
            .iter()
            .skip(1)
            .find(|tok| !tok.starts_with('-'))
            .copied()?
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
    } else {
        bin_name
    };
    if effective.is_empty() {
        None
    } else {
        Some(effective.to_ascii_lowercase())
    }
}

pub(super) fn known_community_pack_name(ext: &str) -> Option<&'static str> {
    match ext {
        "ex" | "exs" => Some("Elixir"),
        "erl" | "hrl" => Some("Erlang"),
        "dart" => Some("Dart"),
        "scala" | "sc" => Some("Scala"),
        "hs" => Some("Haskell"),
        "ml" | "mli" => Some("OCaml"),
        "nix" => Some("Nix"),
        "gleam" => Some("Gleam"),
        "astro" => Some("Astro"),
        "prisma" => Some("Prisma"),
        "sol" => Some("Solidity"),
        "r" => Some("R"),
        "jl" => Some("Julia"),
        "clj" | "cljs" => Some("Clojure"),
        "cmake" => Some("CMake"),
        _ => None,
    }
}

/// Returns a reference to the process-wide [`LanguagePackRegistry`].
pub fn global_language_pack_registry() -> &'static RwLock<LanguagePackRegistry> {
    GLOBAL_REGISTRY.get_or_init(|| RwLock::new(LanguagePackRegistry::with_builtins()))
}

/// Lists all registered language packs from the global registry.
pub fn list_language_packs() -> Vec<LanguagePackStatus> {
    global_language_pack_registry()
        .read()
        .map(|reg| reg.list_statuses())
        .unwrap_or_default()
}

/// Detects the active language pack ID for `path` and optional first line.
#[must_use]
pub fn detect_language_pack_id_for_path(
    path: Option<&Path>,
    first_line: Option<&str>,
) -> Option<String> {
    global_language_pack_registry()
        .read()
        .ok()
        .and_then(|reg| reg.detect_pack_id(path, first_line))
}

/// Returns the [`LanguageEditorConfig`] (comments, brackets, tab size, use_tabs) for an active
/// language pack in the global registry.
#[must_use]
pub fn editor_config_for_pack(pack_id: &str) -> Option<LanguageEditorConfig> {
    global_language_pack_registry().read().ok().and_then(|reg| {
        let m = reg.manifest(pack_id)?;
        m.enabled.then(|| m.editor_config.clone())
    })
}

/// Returns a language pack suggestion for `path`.
#[must_use]
pub fn suggest_language_pack_for_path(path: &Path) -> LanguagePackSuggestion {
    global_language_pack_registry()
        .read()
        .map(|reg| reg.suggest_for_path(path))
        .unwrap_or_else(|_| LanguagePackSuggestion {
            file_path: path.to_string_lossy().into_owned(),
            extension: None,
            active_pack_id: None,
            disabled_pack_id: None,
            suggested_pack_name: None,
            can_install_via_extensions: true,
            message: "Language pack registry unavailable.".to_owned(),
        })
}

/// Retrieves (or lazily compiles) a WASM language pack by ID from the global registry.
pub fn get_or_load_wasm_pack(pack_id: &str) -> DcResult<Option<Arc<CompiledLanguagePack>>> {
    if let Ok(read) = global_language_pack_registry().read() {
        if let Some(entry) = read.packs.get(pack_id) {
            if !entry.manifest.enabled || matches!(entry.payload, LanguagePackPayload::Native(_)) {
                return Ok(None);
            }
            if let Some(cached) = read.compiled.get(pack_id) {
                return Ok(Some(Arc::clone(cached)));
            }
        } else {
            return Ok(None);
        }
    }
    let mut write = global_language_pack_registry().write().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "language pack registry lock poisoned",
        )
    })?;
    write.get_or_load_wasm(pack_id)
}

/// Parses `text` using the WASM language pack identified by `pack_id`.
pub fn parse_str_with_wasm_pack(
    pack_id: &str,
    text: &str,
    old_tree: Option<&Tree>,
) -> DcResult<Option<(Arc<CompiledLanguagePack>, Tree)>> {
    let Some(pack) = get_or_load_wasm_pack(pack_id)? else {
        return Ok(None);
    };
    let parsed = with_wasm_parser(&pack.language, |parser| parser.parse(text, old_tree))?;
    Ok(parsed.map(|tree| (pack, tree)))
}

/// Parses a `ropey::Rope` incrementally without allocating a full-document copy.
pub fn parse_rope_with_wasm_pack(
    pack_id: &str,
    rope: &ropey::Rope,
    old_tree: Option<&Tree>,
) -> DcResult<Option<(Arc<CompiledLanguagePack>, Tree)>> {
    let Some(pack) = get_or_load_wasm_pack(pack_id)? else {
        return Ok(None);
    };
    let parsed = with_wasm_parser(&pack.language, |parser| {
        parser.parse_with_options(
            &mut |byte_offset, _pos| {
                if byte_offset >= rope.len_bytes() {
                    return &[][..];
                }
                let (chunk, chunk_byte_idx, _, _) = rope.chunk_at_byte(byte_offset);
                let rel = byte_offset.saturating_sub(chunk_byte_idx);
                &chunk.as_bytes()[rel..]
            },
            old_tree,
            None,
        )
    })?;
    Ok(parsed.map(|tree| (pack, tree)))
}
