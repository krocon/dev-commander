use super::*;

impl LspServerInstaller {
    pub(super) async fn install_via_package_manager<F>(
        &self,
        entry: &LspRegistryEntry,
        workspace_root: &Path,
        on_progress: &mut F,
    ) -> DcResult<LspInstallResult>
    where
        F: FnMut(LspInstallProgress),
    {
        validate_safe_server_id(&entry.id)?;
        let pkg = entry.package_spec.as_deref().ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("registry entry '{}' missing packageSpec", entry.id),
            )
        })?;
        let primary_bin = entry.binary_names.first().ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("registry entry '{}' missing binaryNames", entry.id),
            )
        })?;

        tokio::fs::create_dir_all(&self.lsp_servers_dir)
            .await
            .map_err(|err| DcError::from_io(err, &self.lsp_servers_dir))?;
        let tmp_dir = self.lsp_servers_dir.join(".tmp");
        tokio::fs::create_dir_all(&tmp_dir)
            .await
            .map_err(|err| DcError::from_io(err, &tmp_dir))?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let staging_dir = tmp_dir.join(format!("{}-{}-{nonce}.staging", entry.id, entry.version));
        tokio::fs::create_dir_all(&staging_dir)
            .await
            .map_err(|err| DcError::from_io(err, &staging_dir))?;

        let final_dir = self.lsp_servers_dir.join(&entry.id).join(&entry.version);

        on_progress(LspInstallProgress {
            server_id: entry.id.clone(),
            stage: LspInstallStage::Installing,
            bytes_downloaded: 0,
            total_bytes: None,
            message: format!(
                "Installing {} v{} into isolated IDE directory via {:?}...",
                entry.display_name, entry.version, entry.install_strategy
            ),
        });

        let exec_result = self
            .run_isolated_package_manager(entry, pkg, primary_bin, &staging_dir, &final_dir)
            .await;

        let rel_entrypoint = match exec_result {
            Ok(rel) => rel,
            Err(err) => {
                let _ = tokio::fs::remove_dir_all(&staging_dir).await;
                on_progress(LspInstallProgress {
                    server_id: entry.id.clone(),
                    stage: LspInstallStage::Failed,
                    bytes_downloaded: 0,
                    total_bytes: None,
                    message: err.message.clone(),
                });
                return Err(err);
            }
        };

        let staged_bin = staging_dir.join(&rel_entrypoint);
        let bin_sha = tokio::fs::read(&staged_bin)
            .await
            .map(|b| hex_encode_sha256(Sha256::digest(&b).as_slice()))
            .unwrap_or_default();

        let commit = self
            .commit_staged_install(
                entry,
                &staging_dir,
                &rel_entrypoint,
                bin_sha,
                workspace_root,
                0,
                on_progress,
            )
            .await;
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
        commit
    }

    fn effective_tool_search_dirs(&self) -> Vec<PathBuf> {
        if let Some(ref dirs) = self.tool_search_dirs_override {
            return dirs.clone();
        }
        let base = std::env::var_os("PATH");
        let home = crate::discovery::user_home_dir();
        crate::discovery::augmented_path_dirs(base.as_deref(), home.as_deref())
    }

    fn resolve_tool_optional(&self, search_dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
        names
            .iter()
            .find_map(|name| crate::discovery::resolve_executable_in_dirs(search_dirs, name))
    }

    fn build_tool_command(
        &self,
        search_dirs: &[PathBuf],
        tool_names: &[&str],
        entry: &LspRegistryEntry,
    ) -> DcResult<Command> {
        let Some(resolved) = self.resolve_tool_optional(search_dirs, tool_names) else {
            let label = tool_names.join("' / '");
            let primary = tool_names.first().copied().unwrap_or("runtime");
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "installer tool '{label}' was not found on PATH or standard install locations for '{}'. Install '{primary}' or add it to PATH. Hint: {}",
                    entry.id, entry.install_hint
                ),
            ));
        };
        Ok(configure_installer_command(
            &resolved,
            search_dirs,
            self.tool_search_dirs_override.is_some(),
        ))
    }

    pub(super) async fn run_isolated_package_manager(
        &self,
        entry: &LspRegistryEntry,
        pkg: &str,
        primary_bin: &str,
        staging_dir: &Path,
        final_dir: &Path,
    ) -> DcResult<PathBuf> {
        let search_dirs = self.effective_tool_search_dirs();
        let mut cmd = match entry.install_strategy {
            LspInstallStrategy::Npm => {
                let mut c = self.build_tool_command(&search_dirs, &["npm"], entry)?;
                c.arg("install")
                    .arg("--prefix")
                    .arg(staging_dir)
                    .arg("--no-save")
                    .arg("--no-audit")
                    .arg("--no-fund")
                    .arg("--ignore-scripts")
                    .arg(format!("{pkg}@{}", entry.version));
                if entry.id == "typescript-language-server" {
                    c.arg("typescript");
                }
                c
            }
            LspInstallStrategy::GoInstall => {
                let bin_dir = staging_dir.join("bin");
                tokio::fs::create_dir_all(&bin_dir)
                    .await
                    .map_err(|err| DcError::from_io(err, &bin_dir))?;
                let mut c = self.build_tool_command(&search_dirs, &["go"], entry)?;
                c.env("GOBIN", &bin_dir)
                    .arg("install")
                    .arg(format!("{pkg}@v{}", entry.version));
                c
            }
            LspInstallStrategy::Cargo => {
                let mut c = self.build_tool_command(&search_dirs, &["cargo"], entry)?;
                c.arg("install")
                    .arg("--root")
                    .arg(staging_dir)
                    .arg("--locked")
                    .arg("--version")
                    .arg(&entry.version)
                    .arg(pkg);
                if entry.id == "taplo" {
                    c.args(["--features", "lsp"]);
                }
                c
            }
            LspInstallStrategy::Pip | LspInstallStrategy::Uv => {
                let venv_dir = staging_dir.join("venv");
                let uv_bin = if entry.install_strategy == LspInstallStrategy::Uv {
                    self.resolve_tool_optional(&search_dirs, &["uv"])
                } else {
                    None
                };
                if let Some(uv_path) = uv_bin {
                    let mut venv_cmd = configure_installer_command(
                        &uv_path,
                        &search_dirs,
                        self.tool_search_dirs_override.is_some(),
                    );
                    let venv_status =
                        venv_cmd
                            .arg("venv")
                            .arg(&venv_dir)
                            .output()
                            .await
                            .map_err(|err| {
                                DcError::new(
                                    DcErrorCode::IoError,
                                    format!("failed to create isolated Python venv via uv: {err}"),
                                )
                            })?;
                    if !venv_status.status.success() {
                        return Err(DcError::new(
                            DcErrorCode::IoError,
                            format!(
                                "uv venv failed: {}",
                                String::from_utf8_lossy(&venv_status.stderr)
                            ),
                        ));
                    }
                    #[cfg(windows)]
                    let venv_python = venv_dir.join("Scripts").join("python.exe");
                    #[cfg(not(windows))]
                    let venv_python = venv_dir.join("bin").join("python");

                    let mut c = configure_installer_command(
                        &uv_path,
                        &search_dirs,
                        self.tool_search_dirs_override.is_some(),
                    );
                    c.args(["pip", "install", "--python"])
                        .arg(&venv_python)
                        .arg(format!("{pkg}=={}", entry.version));
                    c
                } else {
                    let mut venv_cmd =
                        self.build_tool_command(&search_dirs, &["python3", "python"], entry)?;
                    let venv_status = venv_cmd
                        .args(["-m", "venv"])
                        .arg(&venv_dir)
                        .output()
                        .await
                        .map_err(|err| {
                            DcError::new(
                                DcErrorCode::IoError,
                                format!("failed to create isolated Python venv: {err}"),
                            )
                        })?;
                    if !venv_status.status.success() {
                        return Err(DcError::new(
                            DcErrorCode::IoError,
                            format!(
                                "python -m venv failed: {}",
                                String::from_utf8_lossy(&venv_status.stderr)
                            ),
                        ));
                    }
                    #[cfg(windows)]
                    let pip_path = venv_dir.join("Scripts").join("pip.exe");
                    #[cfg(not(windows))]
                    let pip_path = venv_dir.join("bin").join("pip");

                    let mut c = configure_installer_command(
                        &pip_path,
                        &search_dirs,
                        self.tool_search_dirs_override.is_some(),
                    );
                    c.args(["install", "--disable-pip-version-check"])
                        .arg(format!("{pkg}=={}", entry.version));
                    c
                }
            }
            LspInstallStrategy::DotnetTool => {
                let bin_dir = staging_dir.join("bin");
                tokio::fs::create_dir_all(&bin_dir)
                    .await
                    .map_err(|err| DcError::from_io(err, &bin_dir))?;
                let mut c = self.build_tool_command(&search_dirs, &["dotnet"], entry)?;
                c.args(["tool", "install", "--tool-path"])
                    .arg(&bin_dir)
                    .arg("--version")
                    .arg(&entry.version)
                    .arg(pkg);
                c
            }
            LspInstallStrategy::Gem => {
                let gem_dir = staging_dir.join("gem");
                let bin_dir = staging_dir.join("bin");
                tokio::fs::create_dir_all(&bin_dir)
                    .await
                    .map_err(|err| DcError::from_io(err, &bin_dir))?;
                let mut c = self.build_tool_command(&search_dirs, &["gem"], entry)?;
                c.args(["install", "--no-document", "--install-dir"])
                    .arg(&gem_dir)
                    .arg("--bindir")
                    .arg(&bin_dir)
                    .args(["-v", &entry.version, pkg]);
                c
            }
            LspInstallStrategy::GithubRelease | LspInstallStrategy::System => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "unexpected install strategy for package-manager runner",
                ));
            }
        };

        let output = cmd.output().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "failed to invoke installer tool for '{}': {err}. Hint: {}",
                    entry.id, entry.install_hint
                ),
            )
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!(
                    "isolated install of '{}' failed (exit {:?}): {}",
                    entry.id,
                    output.status.code(),
                    stderr.trim()
                ),
            ));
        }

        if matches!(
            entry.install_strategy,
            LspInstallStrategy::Pip | LspInstallStrategy::Uv
        ) {
            #[cfg(windows)]
            let venv_script = staging_dir
                .join("venv")
                .join("Scripts")
                .join(format!("{primary_bin}.exe"));
            #[cfg(not(windows))]
            let venv_script = staging_dir.join("venv").join("bin").join(primary_bin);

            if tokio::fs::metadata(&venv_script).await.is_err() {
                return Err(DcError::with_path(
                    DcErrorCode::NotFound,
                    format!(
                        "expected Python LSP binary '{}' not found after isolated install",
                        venv_script.display()
                    ),
                    &venv_script,
                ));
            }
            let staging_owned = staging_dir.to_path_buf();
            let final_owned = final_dir.to_path_buf();
            let bin_owned = primary_bin.to_owned();
            return tokio::task::spawn_blocking(move || {
                write_isolated_python_wrapper(&staging_owned, &final_owned, &bin_owned)
            })
            .await
            .map_err(|err| {
                DcError::new(DcErrorCode::Internal, format!("wrapper task join: {err}"))
            })?;
        }

        let rel = match entry.install_strategy {
            LspInstallStrategy::Npm => {
                #[cfg(windows)]
                {
                    PathBuf::from("node_modules")
                        .join(".bin")
                        .join(format!("{primary_bin}.cmd"))
                }
                #[cfg(not(windows))]
                {
                    PathBuf::from("node_modules").join(".bin").join(primary_bin)
                }
            }
            _ => {
                #[cfg(windows)]
                {
                    PathBuf::from("bin").join(format!("{primary_bin}.exe"))
                }
                #[cfg(not(windows))]
                {
                    PathBuf::from("bin").join(primary_bin)
                }
            }
        };
        let full = staging_dir.join(&rel);
        if tokio::fs::metadata(&full).await.is_err() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                format!(
                    "expected LSP binary '{}' not found after isolated install",
                    rel.display()
                ),
                &full,
            ));
        }
        Ok(rel)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn commit_staged_install<F>(
        &self,
        entry: &LspRegistryEntry,
        staging_dir: &Path,
        rel_entrypoint: &Path,
        sha256: String,
        workspace_root: &Path,
        bytes_downloaded: u64,
        on_progress: &mut F,
    ) -> DcResult<LspInstallResult>
    where
        F: FnMut(LspInstallProgress),
    {
        let lsp_servers_dir = self.lsp_servers_dir.clone();
        let entry_id = entry.id.clone();
        let entry_display_name = entry.display_name.clone();
        let entry_version = entry.version.clone();
        let staging_dir_owned = staging_dir.to_path_buf();
        let rel_entrypoint_owned = rel_entrypoint.to_path_buf();
        let workspace_root_owned = workspace_root.to_path_buf();

        let install_res = tokio::task::spawn_blocking(move || -> DcResult<LspInstallResult> {
            let server_root = lsp_servers_dir.join(&entry_id);
            fs::create_dir_all(&server_root).map_err(|err| DcError::from_io(err, &server_root))?;
            let final_dir = server_root.join(&entry_version);
            if final_dir.exists() {
                fs::remove_dir_all(&final_dir).map_err(|err| DcError::from_io(err, &final_dir))?;
            }
            fs::rename(&staging_dir_owned, &final_dir)
                .map_err(|err| DcError::from_io(err, &final_dir))?;

            let final_entrypoint = final_dir.join(&rel_entrypoint_owned);
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);

            let mut lock = load_installed_servers_lock(&lsp_servers_dir)?;
            lock.schema_version = 1;
            lock.servers.insert(
                entry_id.clone(),
                InstalledLspServerLock {
                    server_id: entry_id.clone(),
                    version: entry_version.clone(),
                    sha256: sha256.clone(),
                    installed_at_epoch_secs: now_secs,
                    install_dir: final_dir.clone(),
                    entrypoint: final_entrypoint.clone(),
                },
            );
            save_installed_servers_lock(&lsp_servers_dir, &lock)?;

            let statuses =
                list_lsp_registry_statuses(&lsp_servers_dir, &workspace_root_owned, true, None)?;
            let status = statuses
                .into_iter()
                .find(|s| s.id == entry_id)
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("installed LSP server '{entry_id}' missing from status list"),
                    )
                })?;

            Ok(LspInstallResult {
                server_id: entry_id,
                version: entry_version,
                sha256,
                install_dir: final_dir.to_string_lossy().into_owned(),
                entrypoint: final_entrypoint.to_string_lossy().into_owned(),
                status,
            })
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("commit task join: {err}")))??;

        on_progress(LspInstallProgress {
            server_id: entry.id.clone(),
            stage: LspInstallStage::Completed,
            bytes_downloaded,
            total_bytes: Some(bytes_downloaded),
            message: format!("Installed {} v{}.", entry_display_name, entry.version),
        });

        Ok(install_res)
    }
}

fn configure_installer_command(
    resolved_tool: &Path,
    search_dirs: &[PathBuf],
    isolated_search_dirs: bool,
) -> Command {
    let mut cmd = Command::new(resolved_tool);
    let child_path = if isolated_search_dirs {
        crate::discovery::join_child_path_dirs(resolved_tool.parent(), search_dirs)
    } else {
        let base_path = std::env::var_os("PATH");
        let home = crate::discovery::user_home_dir();
        crate::discovery::build_child_path_env(
            base_path.as_deref(),
            resolved_tool.parent(),
            home.as_deref(),
        )
    };
    cmd.env("PATH", child_path);

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    cmd
}
