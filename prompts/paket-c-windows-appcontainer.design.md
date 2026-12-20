# Design Note: Paket C Track 2 - Windows Hardening (AppContainer Sandbox & Authenticode Signing)

> **Scope:** Folge-033 (Windows-Haertung: AppContainer-Sandbox & Authenticode-Doku)
> **Status:** Design written prior to code changes (Paket C, Track 2)
> **Primary crates / files:**
> - `crates/dc-ai/Cargo.toml`
> - `crates/dc-ai/src/sandbox/{mod.rs,unix.rs,windows.rs,windows_appcontainer.rs,windows_appcontainer_guards.rs,tests.rs}`
> - `packages/ide-workbench/src/ai-agent/ai-agent.models.ts`
> - `apps/ide/src/app/honest-desktop-ui-security.spec.ts`
> - `docs/windows-signing.md`
> - `.github/workflows/release.yml`
> - `scripts/release-scripts.test.mjs`

---

## 1. Current State & Gaps

1. **Windows command sandbox (`crates/dc-ai/src/sandbox.rs`, 1,885 lines):**
   - macOS uses Seatbelt (`/usr/bin/sandbox-exec`) with strict workspace write confinement and default-deny network.
   - Linux uses `bwrap` (bubblewrap) with `--ro-bind / / --bind <ws> <ws> --unshare-net`, falling back to Landlock LSM (ABI v4+ required for full isolation).
   - Windows currently only implements Win32 Job Object + Restricted Token (`SandboxBackendKind::WindowsRestrictedJob`), which cannot block writes to arbitrary user-owned paths or outbound sockets. Therefore `detect_sandbox_status()` honestly reports `available: false`, forcing `auto` and `allowlist` agent approval policies to downgrade to `ask` on every Windows workstation.
   - In addition, `crates/dc-ai/src/sandbox.rs` is 1,885 lines (allowlisted in `scripts/file-size-allowlist.json` at cap 1,902). Splitting it into focused platform modules under `crates/dc-ai/src/sandbox/` keeps every source file well under 1,000 lines without changing any public exports in `crates/dc-ai/src/lib.rs` (since `pub mod sandbox;` resolves cleanly to `sandbox/mod.rs`).
2. **Windows Authenticode signing (`.github/workflows/release.yml`):**
   - `release.yml` currently signs `*.msi` and `*-setup.exe` when `WINDOWS_CERTIFICATE` and `WINDOWS_CERTIFICATE_PASSWORD` are set, but does not sign inner binaries (`dev-commander-ide.exe`, `dc.exe`) before packaging/archiving, does not perform post-sign `Get-AuthenticodeSignature` verification (`Status -eq 'Valid'`, `TimeStamperCertificate`, SHA-256), lacks a dedicated `if: always()` PFX cleanup step, and does not have an explicit unsigned summary or production signing runbook (`docs/windows-signing.md`) covering both `windows-latest` (`x86_64`) and `windows-11-arm` (`aarch64`).

---

## 2. Module Layout (`crates/dc-ai/src/sandbox/`)

Replacing `crates/dc-ai/src/sandbox.rs` with a clean directory module preserves all `dc_ai::sandbox::*` and `dc_ai::*` re-exports without editing `crates/dc-ai/src/lib.rs`:

| File | Responsibility | Target Size |
|---|---|---|
| `crates/dc-ai/src/sandbox/mod.rs` | Shared public types (`SandboxBackendKind`, `SandboxStatus`, `SandboxPolicy`, `SandboxExecutionOutput`, `BackgroundJobSnapshot`, `BackgroundJobManager`), cross-platform helpers (`escape_sbpl_string`, `build_macos_seatbelt_profile`, AppContainer planning/formatting/env-block helpers), and platform dispatch | < 500 lines |
| `crates/dc-ai/src/sandbox/unix.rs` | `#[cfg(target_os = "macos")]` Seatbelt and `#[cfg(target_os = "linux")]` Bubblewrap + Landlock implementations + shared Unix process-group/Tokio background runner | < 700 lines |
| `crates/dc-ai/src/sandbox/windows.rs` | `#[cfg(target_os = "windows")]` shared Win32 helpers (`OwnedHandle`, wide-string / quoting / Job Object / pipe helpers), `WindowsRestrictedJob` fallback runner, and dispatch between `WindowsAppContainer` and fail-closed `WindowsRestrictedJob` | < 450 lines |
| `crates/dc-ai/src/sandbox/windows_appcontainer.rs` | `#[cfg(target_os = "windows")]` Windows AppContainer availability probe, `CreateProcessW` launch, live-streaming background runner, and timeout/cancellation handling | < 600 lines |
| `crates/dc-ai/src/sandbox/windows_appcontainer_guards.rs` | `#[cfg(target_os = "windows")]` RAII Win32 guards (`OwnedSid`, `OwnedLocalMem`, `OwnedCoTaskMem`, `AppContainerProfile`, `WorkspaceAclGuard`, `IsolatedTempDir`, `WellKnownSidBuf`, `CapabilitySet`, `ProcThreadAttrList`) | < 600 lines |
| `crates/dc-ai/src/sandbox/tests.rs` | Cross-platform unit tests (SBPL, AppContainer profile name formatting/limits/sanitization, capability planning, ACL target validation, Windows Unicode env block sorting, fail-closed status/downgrade semantics) + real OS integration tests for macOS, Linux, and Windows (`#[cfg(target_os = "windows")]`) | < 450 lines |

Note for Stage 2 integration: `scripts/file-size-allowlist.json` is left untouched in this track to avoid merge conflicts; Stage 2 should remove the stale `crates/dc-ai/src/sandbox.rs` entry once merged.

---

## 3. Windows AppContainer Architecture

### 3.1 Verified `windows-sys 0.61.2` Dependencies & Symbols

Inspected directly against `windows-sys-0.61.2` in the local Cargo registry:

- Existing `crates/dc-ai/Cargo.toml` features:
  - `Win32_Foundation` (`CloseHandle`, `ERROR_ALREADY_EXISTS`, `ERROR_INSUFFICIENT_BUFFER`, `ERROR_SUCCESS`, `GetLastError`, `HANDLE`, `HANDLE_FLAG_INHERIT`, `HLOCAL`, `INVALID_HANDLE_VALUE`, `LocalFree`, `SetHandleInformation`, `WAIT_OBJECT_0`)
  - `Win32_Security` (`ACL`, `CreateRestrictedToken`, `CreateWellKnownSid`, `DACL_SECURITY_INFORMATION`, `DISABLE_MAX_PRIVILEGE`, `FreeSid`, `GetTokenInformation`, `IsValidSid`, `PSECURITY_DESCRIPTOR`, `PSID`, `SECURITY_ATTRIBUTES`, `SECURITY_CAPABILITIES`, `SECURITY_MAX_SID_SIZE`, `SID_AND_ATTRIBUTES`, `SUB_CONTAINERS_AND_OBJECTS_INHERIT`, `TOKEN_ASSIGN_PRIMARY`, `TOKEN_DUPLICATE`, `TOKEN_QUERY`, `TokenIsAppContainer`, `WELL_KNOWN_SID_TYPE`, `WinCapabilityInternetClientSid`, `WinCapabilityPrivateNetworkClientServerSid`)
  - `Win32_System_JobObjects`, `Win32_System_Pipes`, `Win32_System_SystemServices` (`JOB_OBJECT_UILIMIT_ALL`, `SE_GROUP_ENABLED: i32`), `Win32_System_Threading` (`CREATE_NO_WINDOW`, `CREATE_SUSPENDED`, `CREATE_UNICODE_ENVIRONMENT`, `CreateProcessAsUserW`, `CreateProcessW`, `DeleteProcThreadAttributeList`, `EXTENDED_STARTUPINFO_PRESENT`, `GetCurrentProcess`, `GetExitCodeProcess`, `InitializeProcThreadAttributeList`, `LPPROC_THREAD_ATTRIBUTE_LIST`, `OpenProcessToken`, `PROC_THREAD_ATTRIBUTE_HANDLE_LIST: u32`, `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES: u32`, `PROCESS_INFORMATION`, `ResumeThread`, `STARTF_USESTDHANDLES`, `STARTUPINFOEXW`, `STARTUPINFOW`, `UpdateProcThreadAttribute`, `WaitForSingleObject`)
- Additional `windows-sys 0.61.2` features added to `crates/dc-ai/Cargo.toml`:
  - `Win32_Security_Authorization` (`BuildTrusteeWithSidW`, `ConvertSidToStringSidW`, `EXPLICIT_ACCESS_W`, `GRANT_ACCESS`, `GetNamedSecurityInfoW`, `REVOKE_ACCESS`, `SE_FILE_OBJECT`, `SetEntriesInAclW`, `SetNamedSecurityInfoW`, `TRUSTEE_W`)
  - `Win32_Security_Isolation` (`CreateAppContainerProfile`, `DeleteAppContainerProfile`, `DeriveAppContainerSidFromAppContainerName`, `GetAppContainerFolderPath`)
  - `Win32_Storage_FileSystem` (`FILE_ALL_ACCESS`)
  - `Win32_System_Com` (`CoTaskMemFree`)

### 3.2 Profile Naming & Ephemeral SID Lifecycle

1. **Profile name format (`format_appcontainer_profile_name`):**
   - Format: `DevCommander.Sb.<pid>.<seq_hex>.<ws_hash8>` (probe uses `DevCommander.Probe.<pid>.<seq_hex>`).
   - `ws_hash8` is the first 8 lowercase hex characters of `SHA-256(canonical_root_lossy_lower)` (lowercased so case-insensitive Windows paths hash consistently).
   - Character set is strictly `[A-Za-z0-9.]`, starts with an ASCII letter, contains no path separators or whitespace, and is bounded to `<= 64` characters (Win32 `CreateAppContainerProfile` limit; maximum produced length is `16 + 10 + 1 + 16 + 1 + 8 = 52 <= 64`).
2. **Why ephemeral per-execution profiles:**
   - Concurrent agent commands and parallel Rust tests targeting the same or different workspaces receive distinct AppContainer SIDs and never revoke each other's ACEs.
   - Teardown is deterministic: `Drop` revokes only this execution's SID ACE and removes this execution's AppContainer profile (`DeleteAppContainerProfile`).
3. **Creation & fallback derivation:**
   - Call `CreateAppContainerProfile(name_w, display_w, desc_w, null(), 0, &mut sid)`.
   - If `hr == HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)` (`0x800700B7_u32 as i32`), derive the SID via `DeriveAppContainerSidFromAppContainerName(name_w, &mut sid)`.
   - Validate with `IsValidSid(sid) != 0`.
   - Store inside RAII `AppContainerProfile` which owns `OwnedSid(PSID)` (`FreeSid` on `Drop`) and invokes `DeleteAppContainerProfile(name_w)` on `Drop`.

### 3.3 Targeted Workspace ACL Strategy & Temp Directory Isolation

1. **Why AppContainer isolates the filesystem by default:**
   - On Windows NTFS, `AccessCheck` for an AppContainer token requires BOTH the user/group check AND an explicit match for either `ALL APPLICATION PACKAGES` (`S-1-15-2-1`) or the specific AppContainer package SID.
   - System directories (`C:\Windows`, `C:\Windows\System32`, `C:\Program Files`) grant `ALL APPLICATION PACKAGES` Read & Execute (`RX`) only.
   - User profile folders (`%USERPROFILE%`, `%USERPROFILE%\AppData\Local\Temp`, sibling directories) do NOT grant `ALL APPLICATION PACKAGES` access, so reads/writes outside the workspace fail with `ERROR_ACCESS_DENIED` in the Windows kernel.
   - AppContainer tokens retain `SeChangeNotifyPrivilege` (Bypass Traverse Checking), allowing traversal through parent directories to reach `writable_root` without granting Read/List on parents.
2. **Non-destructive targeted workspace ACE (`WorkspaceAclGuard`):**
   - Canonicalize and validate `writable_root` (`dc_core::canonicalize`, rejecting root drives/UNC roots or non-directory paths).
   - Acquire a process-local `ACL_MUTEX` around the brief read-modify-write sequence so concurrent jobs targeting the same workspace never lose each other's ACEs.
   - Read the existing DACL via `GetNamedSecurityInfoW(..., SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, ..., &mut old_dacl, ..., &mut sd)` (`sd` freed via `OwnedLocalMem` / `LocalFree`).
   - Build `EXPLICIT_ACCESS_W` with `BuildTrusteeWithSidW(&mut trustee, sid)`, `grfAccessPermissions = FILE_ALL_ACCESS`, `grfAccessMode = GRANT_ACCESS`, `grfInheritance = SUB_CONTAINERS_AND_OBJECTS_INHERIT`.
   - Merge via `SetEntriesInAclW(1, &ea, old_dacl, &mut new_dacl)` (`new_dacl` freed via `OwnedLocalMem` / `LocalFree`).
   - Apply via `SetNamedSecurityInfoW(..., SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null, null, new_dacl, null)` - intentionally omitting `PROTECTED_DACL_SECURITY_INFORMATION` so all inherited parent ACEs stay intact and the new ACE propagates to existing children.
   - On `Drop` (STRICTLY after child Job termination and handle close): acquire `ACL_MUTEX`, re-read current DACL, build `EXPLICIT_ACCESS_W` with `grfAccessMode = REVOKE_ACCESS` for this execution's SID only, merge with `SetEntriesInAclW`, and apply via `SetNamedSecurityInfoW`. Missing paths (e.g., already-deleted `TempDir`) are ignored gracefully.
3. **Isolated `TEMP` / `TMP` without polluting git workspaces:**
   - Primary path: convert the AppContainer SID to string (`ConvertSidToStringSidW`, freed via `LocalFree`) and call `GetAppContainerFolderPath` (freed via `CoTaskMemFree`) to obtain `%LOCALAPPDATA%\Packages\<ProfileName>\AC`. Create `<AC>\Temp`. This folder is owned and writable strictly by this ephemeral AppContainer SID, does NOT grant write access to `%USERPROFILE%\AppData\Local\Temp`, creates zero untracked files inside `writable_root`, and is removed on drop before `DeleteAppContainerProfile`.
   - Fallback path (if `GetAppContainerFolderPath` fails on a stripped Windows image): create an ephemeral directory inside `writable_root` (`.dc-sandbox-tmp-<pid>-<seq>`) and remove it on drop.
   - Build a sorted UTF-16 environment block (`CREATE_UNICODE_ENVIRONMENT`) replacing `TEMP` and `TMP` (case-insensitively) with the isolated temp path.

### 3.4 Network Capability Gating (`SECURITY_CAPABILITIES`)

1. `allow_network == false` (default):
   - `SECURITY_CAPABILITIES { AppContainerSid: sid, Capabilities: null_mut(), CapabilityCount: 0, Reserved: 0 }`.
   - Kernel WFP/AFD rejects outbound and inbound TCP/UDP sockets (including `127.0.0.1` loopback) with `WSAEACCES`.
2. `allow_network == true`:
   - Construct heap-pinned, 4-byte-aligned `WellKnownSidBuf` entries via `CreateWellKnownSid`:
     - `WinCapabilityInternetClientSid` (`S-1-15-3-1`) for outbound internet access.
     - `WinCapabilityPrivateNetworkClientServerSid` (`S-1-15-3-3`) for private/LAN client-server access.
   - Populate `Vec<SID_AND_ATTRIBUTES>` with `Attributes: SE_GROUP_ENABLED as u32`.
   - Keep `Vec<Box<WellKnownSidBuf>>`, `Vec<SID_AND_ATTRIBUTES>`, and `SECURITY_CAPABILITIES` alive at stable addresses until AFTER `DeleteProcThreadAttributeList`.

### 3.5 Process Creation, Pipes, Job Object & Teardown Order

1. Create three anonymous pipe pairs (`stdin`, `stdout`, `stderr`) with `bInheritHandle = 1`; clear `HANDLE_FLAG_INHERIT` on parent ends (`stdin_write`, `stdout_read`, `stderr_read`) and close `stdin_write` immediately after creation (or after spawn) so stdin delivers clean EOF.
2. Build `handle_list: [HANDLE; 3] = [stdin_read.0, stdout_write.0, stderr_write.0]` (guaranteed distinct valid inheritable handles).
3. Allocate pointer-aligned `ProcThreadAttrList` (`Vec<usize>`) for `dwAttributeCount = 2`:
   - `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize` -> `&sec_caps`
   - `PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize` -> `handle_list.as_ptr()`
4. Configure `STARTUPINFOEXW` (`StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32`, `STARTF_USESTDHANDLES`, `hStdInput/Output/Error`, `lpAttributeList`) and invoke `CreateProcessW` with:
   - `bInheritHandles = 1`
   - `dwCreationFlags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED | CREATE_NO_WINDOW`
   - `lpEnvironment = env_block.as_ptr().cast()`
   - `lpCurrentDirectory = cwd_wide.as_ptr()`
5. Immediately drop parent copies of child pipe ends (`stdin_read`, `stdout_write`, `stderr_write`) and drop `attr_list` (calling `DeleteProcThreadAttributeList` while `sec_caps` and `handle_list` remain live).
6. Assign `proc_info.hProcess` to a Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS` capped at 32, plus `JOB_OBJECT_UILIMIT_ALL`), then call `ResumeThread(proc_info.hThread)`.
7. Both `execute_in_sandbox` and `BackgroundJobManager::spawn` stream stdout/stderr concurrently from dedicated reader threads (for `BackgroundJobManager`, chunks are appended live into `BgJobState` so `get_output` observes progress before exit).
8. **Strict RAII teardown order** (on normal exit, timeout, cancellation, or drop):
   1. On timeout/cancel: `TerminateJobObject(job, 1)` + `WaitForSingleObject(child_proc, 2000)`.
   2. Drop `child_thread`, `child_proc`, `job` (guaranteed kill-on-close).
   3. Join stdout/stderr reader threads (pipes reach EOF once job exits).
   4. Drop `WorkspaceAclGuard` (revokes ephemeral SID ACE from `writable_root`).
   5. Remove isolated `<AC>\Temp` (or fallback temp dir) best-effort.
   6. Drop `AppContainerProfile` (`DeleteAppContainerProfile` + `FreeSid`).

### 3.6 Detection & Fail-Closed Downgrade Semantics

- `detect_sandbox_status()` on Windows probes AppContainer once (cached in `OnceLock<SandboxStatus>`):
  1. Checks `GetTokenInformation(TokenIsAppContainer)`: if the host process itself is already inside an AppContainer, fails closed with a clear diagnostic.
  2. Creates an ephemeral probe profile (`DevCommander.Probe.<pid>.<seq>`), verifies `IsValidSid(sid) != 0`, verifies `CreateWellKnownSid(WinCapabilityInternetClientSid)` succeeds, and immediately deletes the probe profile via `DeleteAppContainerProfile`.
  3. On success -> returns:
     ```rust
     SandboxStatus {
         available: true,
         backend: SandboxBackendKind::WindowsAppContainer,
         label: "Windows AppContainer".to_string(),
         isolates_filesystem: true,
         isolates_network: true,
         detail: "...",
     }
     ```
  4. On any probe failure -> fail-closed downgrade to `SandboxBackendKind::WindowsRestrictedJob` with `available: false`, `isolates_filesystem: false`, `isolates_network: false`.
- **Fail-closed execution rule:**
  - When `detect_sandbox_status()` reports `WindowsAppContainer` (`available: true`), `execute_in_sandbox` and `spawn_in_sandbox` MUST execute inside AppContainer and return `Err(...)` if setup or launch fails - NEVER silently downgrading to `WindowsRestrictedJob` or unsandboxed execution.
  - Only when `detect_sandbox_status()` itself reported `WindowsRestrictedJob` (`available: false`, causing `auto`/`allowlist` to downgrade to `ask` before execution) does execution run under `WindowsRestrictedJob` with `sandboxed: false`.

---

## 4. Frontend Type & Security Spec Sync

- Add `'windowsAppContainer'` to `SandboxBackendKind` in `packages/ide-workbench/src/ai-agent/ai-agent.models.ts` (and keep `packages/tauri-adapters/src/generated/ipc-types.ts` aligned if regenerated).
- Extend `apps/ide/src/app/honest-desktop-ui-security.spec.ts` to test both:
  1. `windowsAppContainer` (`available: true`, `isolatesFilesystem: true`, `isolatesNetwork: true`) -> allows `auto` and `allowlist` without downgrade (`sandboxDowngraded() === false`).
  2. `windowsRestrictedJob` (`available: false`, `isolatesFilesystem: false`, `isolatesNetwork: false`) -> downgrades `auto` and `allowlist` to `ask` (`sandboxDowngraded() === true`).

---

## 5. Production Windows Authenticode Signing & Verification

1. **Documentation (`docs/windows-signing.md`):**
   - Covers both `windows-latest` (`x86_64-pc-windows-msvc`) and `windows-11-arm` (`aarch64-pc-windows-msvc`).
   - Certificate options: OV/EV code signing `.pfx` via GitHub Secrets (`WINDOWS_CERTIFICATE` base64 + `WINDOWS_CERTIFICATE_PASSWORD`), plus hardware HSM / Azure Trusted Signing (`TrustedSigning`) roadmap.
   - Exact signing order and targets:
     1. Inner PE binaries (`dev-commander-ide.exe`, standalone app `.exe`s, `dc.exe`) before final installer/zip staging.
     2. Outer installers (`*-setup.exe` NSIS and `*.msi` WiX) after Tauri bundling.
     3. Digest: SHA-256 (`/fd SHA256`), RFC 3161 timestamping (`/tr http://timestamp.digicert.com /td SHA256`, fallback `http://timestamp.sectigo.com`).
   - End-to-end verification commands (`Get-AuthenticodeSignature` checking `Status -eq 'Valid'`, `TimeStamperCertificate -ne $null`, `SignerCertificate`, SHA-256 digest algorithm; `signtool verify /pa /v`; `SHA256SUMS.txt`; SmartScreen reputation note; orthogonality to Tauri Minisign `.sig` updater signatures).
   - Honest behavior when secrets are not set: builds proceed unsigned with explicit workflow summary notice (never faking a signed status, never blocking unsigned dev/dry-run builds).
2. **Workflow hardening (`.github/workflows/release.yml`):**
   - Applies symmetrically to both `windows-latest` and `windows-11-arm` (`if: runner.os == 'Windows' && inputs.dry_run != true`).
   - Signs `dc.exe` before archiving `dc-${{ matrix.cli_platform }}.zip` and signs staged `*.msi` and `*-setup.exe` (and inner `dev-commander-ide.exe`) when `WINDOWS_CERTIFICATE` + `WINDOWS_CERTIFICATE_PASSWORD` are configured.
   - Runs strict post-sign `Get-AuthenticodeSignature` verification (`Status -eq 'Valid'`, `TimeStamperCertificate -ne $null`, SHA-256 signature algorithm) on every signed Windows artifact.
   - Outputs an explicit, honest summary when signing secrets are not configured.
   - Adds a dedicated `if: always() && runner.os == 'Windows'` cleanup step removing any temporary `.pfx` file in `$env:RUNNER_TEMP`.
3. **Workflow validation tests (`scripts/release-scripts.test.mjs`):**
   - Parse `.github/workflows/release.yml` and assert:
     - Both `windows-latest` (`x86_64-pc-windows-msvc`) and `windows-11-arm` (`aarch64-pc-windows-msvc`) are in the release matrix.
     - Windows Authenticode signing applies generically to `runner.os == 'Windows'` (covering both x64 and arm64) using SHA-256 + RFC 3161 timestamping.
     - Post-sign `Get-AuthenticodeSignature` checks `Status`, `TimeStamperCertificate`, and SHA-256.
     - Temporary `.pfx` cleanup runs in an `if: always()` step.
     - Unsigned runs emit an honest notice without requiring real certificates.

---

## 6. Test & Verification Plan

1. **Cross-platform Rust unit tests (run on macOS, Linux, and Windows):**
   - `format_appcontainer_profile_name` length `<= 64`, allowed charset `[A-Za-z0-9.]`, deterministic workspace hash suffix, uniqueness across sequence IDs.
   - `plan_windows_capabilities(allow_network: false)` vs `plan_windows_capabilities(allow_network: true)`.
   - `validate_windows_acl_target` rejecting empty paths, NUL bytes, drive roots (`C:\`), and UNC roots (`\\server\share`).
   - `build_windows_environment_entries` + `encode_windows_env_block` replacing `TEMP`/`TMP` case-insensitively, sorting alphabetically case-insensitively, and terminating with double NUL (`0, 0`).
   - Fail-closed status helper tests verifying `WindowsAppContainer` (`available: true`, FS+net) vs `WindowsRestrictedJob` (`available: false`, neither).
2. **Real Windows integration tests (`#[cfg(target_os = "windows")]`, executed on `windows-latest` in GitHub CI):**
   - `detect_sandbox_status()` returns `available: true`, `backend: WindowsAppContainer`, `isolates_filesystem: true`, `isolates_network: true`.
   - Sandboxed `cmd.exe` CAN create/write a file inside `writable_root` and reports `sandboxed: true, backend: WindowsAppContainer`.
   - Sandboxed `cmd.exe` CANNOT create/write a file in a sibling `TempDir` outside `writable_root` (non-zero exit, file does not exist).
   - Sandboxed `C:\Windows\System32\curl.exe` starts (`--version` exits 0) and CANNOT connect via TCP to a local `127.0.0.1` listener when `allow_network: false` (non-zero exit, listener accepts 0 connections).
   - `BackgroundJobManager::spawn` executes inside `WindowsAppContainer`, streams output, and cleans up cleanly on kill/exit.
3. **Cross-target Windows compiler & Clippy verification:**
   - Verify every `#[cfg(target_os = "windows")]` symbol, type, cast, and import directly against `windows-sys 0.61.2` AND run `cargo clippy --target x86_64-pc-windows-msvc --all-targets -- -D warnings` on our sandbox module via an offline scratch verification harness.
4. **Stage-1 gate checks:**
   - `cargo fmt --all -- --check`
   - `cargo clippy -p dc-ai --all-targets -- -D warnings`
   - `cargo test -p dc-ai --lib sandbox`
   - `pnpm release:scripts:test`
   - Targeted Vitest for `apps/ide/src/app/honest-desktop-ui-security.spec.ts`
   - `wc -l crates/dc-ai/src/sandbox/*.rs` (every file `<= 1,000` lines)
