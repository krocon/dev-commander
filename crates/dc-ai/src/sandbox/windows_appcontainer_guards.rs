//! RAII Win32 resource guards for the Windows AppContainer sandbox (`#[cfg(target_os = "windows")]`):
//! - `OwnedSid` (`FreeSid`), `OwnedLocalMem` (`LocalFree`), `OwnedCoTaskMem` (`CoTaskMemFree`)
//! - `AppContainerProfile` (`CreateAppContainerProfile` / `DeriveAppContainerSidFromAppContainerName`
//!   / `DeleteAppContainerProfile` / `GetAppContainerFolderPath`)
//! - `WorkspaceAclGuard` (non-destructive `SetEntriesInAclW` + `SetNamedSecurityInfoW` grant and
//!   scoped `REVOKE_ACCESS` teardown serialized under `ACL_MUTEX`)
//! - `IsolatedTempDir` (`<AppContainerFolder>\Temp` or workspace-confined ephemeral fallback)
//! - `WellKnownSidBuf` & `CapabilitySet` (heap-pinned `SECURITY_CAPABILITIES`)
//! - `ProcThreadAttrList` (pointer-aligned `InitializeProcThreadAttributeList` /
//!   `DeleteProcThreadAttributeList`)

use super::windows::to_wide_null;
use super::{
    WindowsCapabilityKind, extract_windows_command_executables,
    is_safe_windows_readonly_toolchain_dir, plan_windows_capabilities, validate_windows_acl_target,
};
use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, GetLastError, HLOCAL, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    BuildTrusteeWithSidW, ConvertSidToStringSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS,
    GetNamedSecurityInfoW, REVOKE_ACCESS, SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW,
    TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile,
    DeriveAppContainerSidFromAppContainerName, GetAppContainerFolderPath,
};
use windows_sys::Win32::Security::{
    ACL, CreateWellKnownSid, DACL_SECURITY_INFORMATION, FreeSid, IsValidSid, PSECURITY_DESCRIPTOR,
    PSID, SECURITY_CAPABILITIES, SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, WELL_KNOWN_SID_TYPE, WinCapabilityInternetClientSid,
    WinCapabilityPrivateNetworkClientServerSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ACCESS_RIGHTS, FILE_DELETE_CHILD, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::SystemServices::SE_GROUP_ENABLED;
use windows_sys::Win32::System::Threading::{
    DeleteProcThreadAttributeList, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    UpdateProcThreadAttribute,
};

/// Least-privilege NTFS Modify mask for the sandboxed AppContainer workspace root: grants read,
/// write, create, delete, and execute while explicitly excluding `WRITE_DAC` and `WRITE_OWNER` so
/// untrusted code cannot alter workspace ACLs or persist unauthorized ACEs.
const WORKSPACE_MODIFY_ACCESS: FILE_ACCESS_RIGHTS =
    FILE_GENERIC_READ | FILE_GENERIC_WRITE | FILE_GENERIC_EXECUTE | DELETE | FILE_DELETE_CHILD;

/// Strictly read-only + execute NTFS mask for non-system `PATH` toolchain directories (e.g.
/// GitHub Actions `C:\hostedtoolcache\windows\node\...` or user-local toolchain bins). Grants
/// zero write, delete, or ACL-modification permissions.
const TOOLCHAIN_READ_EXECUTE_ACCESS: FILE_ACCESS_RIGHTS = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;

/// `HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)` (`0x800700B7`).
const HRESULT_ERROR_ALREADY_EXISTS: i32 = 0x8007_00B7_u32 as i32;

static ACL_MUTEX: Mutex<()> = Mutex::new(());

pub(super) struct OwnedSid(PSID);

impl Drop for OwnedSid {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated by `CreateAppContainerProfile` or
            // `DeriveAppContainerSidFromAppContainerName`, both of which require `FreeSid`.
            unsafe {
                FreeSid(self.0);
            }
        }
    }
}

pub(super) struct OwnedLocalMem(HLOCAL);

impl Drop for OwnedLocalMem {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated by a Win32 API documented to require `LocalFree`
            // (`GetNamedSecurityInfoW`, `SetEntriesInAclW`, `ConvertSidToStringSidW`).
            unsafe {
                LocalFree(self.0);
            }
        }
    }
}

pub(super) struct OwnedCoTaskMem(*mut c_void);

impl Drop for OwnedCoTaskMem {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated by `GetAppContainerFolderPath`, which requires
            // `CoTaskMemFree`.
            unsafe {
                CoTaskMemFree(self.0.cast_const());
            }
        }
    }
}

pub(super) struct AppContainerProfile {
    name_wide: Vec<u16>,
    sid: OwnedSid,
}

impl AppContainerProfile {
    pub(super) fn create_ephemeral(
        name: &str,
        display_name: &str,
        description: &str,
    ) -> Result<Self, String> {
        let name_wide = to_wide_null(OsStr::new(name));
        let display_wide = to_wide_null(OsStr::new(display_name));
        let desc_wide = to_wide_null(OsStr::new(description));

        let mut sid: PSID = std::ptr::null_mut();
        // SAFETY: All wide strings are NUL-terminated; passing `null / 0` capabilities is valid
        // because runtime capabilities are supplied via `SECURITY_CAPABILITIES` at process launch.
        let mut hr = unsafe {
            CreateAppContainerProfile(
                name_wide.as_ptr(),
                display_wide.as_ptr(),
                desc_wide.as_ptr(),
                std::ptr::null(),
                0,
                &mut sid,
            )
        };

        if hr == HRESULT_ERROR_ALREADY_EXISTS {
            sid = std::ptr::null_mut();
            // SAFETY: `name_wide` is NUL-terminated; receives newly allocated SID on success.
            hr = unsafe { DeriveAppContainerSidFromAppContainerName(name_wide.as_ptr(), &mut sid) };
        }

        if hr < 0 || sid.is_null() {
            return Err(format!(
                "CreateAppContainerProfile('{name}') failed with HRESULT 0x{:08X}",
                hr as u32
            ));
        }

        let owned_sid = OwnedSid(sid);
        // SAFETY: `owned_sid.0` is non-null and returned by Win32 AppContainer APIs.
        if unsafe { IsValidSid(owned_sid.0) } == 0 {
            return Err(format!(
                "AppContainer profile '{name}' returned an invalid SID"
            ));
        }

        Ok(Self {
            name_wide,
            sid: owned_sid,
        })
    }

    pub(super) fn sid(&self) -> PSID {
        self.sid.0
    }

    pub(super) fn folder_path(&self) -> Option<PathBuf> {
        let mut sid_str_ptr: *mut u16 = std::ptr::null_mut();
        // SAFETY: `self.sid.0` is a valid SID; `sid_str_ptr` receives a `LocalAlloc` wide string.
        if unsafe { ConvertSidToStringSidW(self.sid.0, &mut sid_str_ptr) } == 0
            || sid_str_ptr.is_null()
        {
            return None;
        }
        let _sid_str_guard = OwnedLocalMem(sid_str_ptr.cast());

        let mut folder_ptr: *mut u16 = std::ptr::null_mut();
        // SAFETY: `sid_str_ptr` is NUL-terminated; `folder_ptr` receives a `CoTaskMem` wide string.
        let hr = unsafe { GetAppContainerFolderPath(sid_str_ptr.cast_const(), &mut folder_ptr) };
        if hr < 0 || folder_ptr.is_null() {
            return None;
        }
        let _folder_guard = OwnedCoTaskMem(folder_ptr.cast());

        // SAFETY: `folder_ptr` is a valid NUL-terminated UTF-16 string returned by Windows.
        let mut len = 0usize;
        unsafe {
            while *folder_ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(folder_ptr, len);
            Some(PathBuf::from(OsString::from_wide(slice)))
        }
    }
}

impl Drop for AppContainerProfile {
    fn drop(&mut self) {
        // SAFETY: `self.name_wide` is NUL-terminated; delete the ephemeral profile BEFORE
        // `self.sid` is freed. Best-effort cleanup ignores errors on drop.
        unsafe {
            let _ = DeleteAppContainerProfile(self.name_wide.as_ptr());
        }
    }
}

/// Applies a single `EXPLICIT_ACCESS_W` modification (`GRANT_ACCESS` or `REVOKE_ACCESS`) to
/// `path_wide`'s DACL under `ACL_MUTEX`, preserving existing inherited ACEs.
fn apply_directory_dacl_entry(
    path_wide: &[u16],
    sid: PSID,
    access_permissions: u32,
    access_mode: i32,
    inheritance: u32,
) -> Result<(), u32> {
    let _lock = ACL_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let mut old_dacl: *mut ACL = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `path_wide` is NUL-terminated; `old_dacl` points inside `sd`, freed via `OwnedLocalMem`.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            path_wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut old_dacl,
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(rc);
    }
    let _sd_guard = OwnedLocalMem(sd);

    // SAFETY: Zero-initializing C POD `TRUSTEE_W` before `BuildTrusteeWithSidW` is valid.
    let mut trustee: TRUSTEE_W = unsafe { std::mem::zeroed() };
    // SAFETY: `sid` is a valid SID kept alive by the caller for the duration of this function.
    unsafe {
        BuildTrusteeWithSidW(&mut trustee, sid);
    }

    let ea = EXPLICIT_ACCESS_W {
        grfAccessPermissions: access_permissions,
        grfAccessMode: access_mode,
        grfInheritance: inheritance,
        Trustee: trustee,
    };

    let mut new_dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: `ea` and `old_dacl` are valid; `new_dacl` is freed via `OwnedLocalMem`.
    let rc = unsafe { SetEntriesInAclW(1, &ea, old_dacl.cast_const(), &mut new_dacl) };
    if rc != ERROR_SUCCESS || new_dacl.is_null() {
        return Err(rc);
    }
    let _new_dacl_guard = OwnedLocalMem(new_dacl.cast());

    // SAFETY: `DACL_SECURITY_INFORMATION` without `PROTECTED_DACL_SECURITY_INFORMATION` preserves
    // inherited ACEs and propagates our inheritable ACE across children.
    let rc = unsafe {
        SetNamedSecurityInfoW(
            path_wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            new_dacl.cast_const(),
            std::ptr::null(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(rc);
    }
    Ok(())
}

/// Temporarily grants `WORKSPACE_MODIFY_ACCESS` (inheritable NTFS Modify without
/// `WRITE_DAC`/`WRITE_OWNER`) for a single ephemeral AppContainer SID on `canonical_root`, and
/// revokes ONLY that SID's ACE on `Drop`.
pub(super) struct WorkspaceAclGuard<'a> {
    path_wide: Vec<u16>,
    profile: &'a AppContainerProfile,
}

impl<'a> WorkspaceAclGuard<'a> {
    pub(super) fn grant(
        canonical_root: &Path,
        profile: &'a AppContainerProfile,
    ) -> Result<Self, String> {
        let raw_path = canonical_root
            .to_str()
            .ok_or_else(|| "Windows AppContainer workspace root is not valid UTF-8".to_string())?;
        validate_windows_acl_target(raw_path)?;
        if !canonical_root.is_dir() {
            return Err(format!(
                "Windows AppContainer workspace root '{}' is not an existing directory",
                canonical_root.display()
            ));
        }

        let path_wide = to_wide_null(canonical_root.as_os_str());
        apply_directory_dacl_entry(
            &path_wide,
            profile.sid(),
            WORKSPACE_MODIFY_ACCESS,
            GRANT_ACCESS,
            SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        )
        .map_err(|rc| {
            format!(
                "Failed to grant AppContainer workspace ACL on '{}': Win32 error {rc}",
                canonical_root.display()
            )
        })?;

        Ok(Self { path_wide, profile })
    }
}

impl Drop for WorkspaceAclGuard<'_> {
    fn drop(&mut self) {
        let _ =
            apply_directory_dacl_entry(&self.path_wide, self.profile.sid(), 0, REVOKE_ACCESS, 0);
    }
}

/// Temporarily grants strictly read-only + execute (`TOOLCHAIN_READ_EXECUTE_ACCESS`, zero write)
/// on up to 3 resolved non-system toolchain directories needed by the command (e.g. `node`/`npm`
/// under `C:\hostedtoolcache`), and revokes every granted ACE on `Drop`.
pub(super) struct ToolchainReadOnlyAclGuard<'a> {
    granted_paths: Vec<Vec<u16>>,
    profile: &'a AppContainerProfile,
}

fn resolve_executable_parent_dir(name: &str) -> Option<PathBuf> {
    let candidate = Path::new(name);
    if candidate.is_absolute() || name.contains('\\') || name.contains('/') {
        let resolved = if candidate.is_file() {
            Some(candidate.to_path_buf())
        } else {
            ["exe", "cmd", "bat", "com"]
                .iter()
                .map(|ext| candidate.with_extension(ext))
                .find(|p| p.is_file())
        }?;
        return resolved.parent().map(Path::to_path_buf);
    }

    let path_var = std::env::var_os("PATH")?;
    let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
    let exts: Vec<String> = pathext
        .split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    let has_ext = Path::new(name).extension().is_some();

    for dir in std::env::split_paths(&path_var) {
        if has_ext {
            let full = dir.join(name);
            if full.is_file() {
                return Some(dir);
            }
        } else {
            for ext in &exts {
                let full = dir.join(format!("{name}{ext}"));
                if full.is_file() {
                    return Some(dir);
                }
            }
        }
    }
    None
}

impl<'a> ToolchainReadOnlyAclGuard<'a> {
    pub(super) fn grant_for_command(
        program: &str,
        args: &[String],
        canonical_root: &Path,
        profile: &'a AppContainerProfile,
    ) -> Self {
        let user_profile = std::env::var("USERPROFILE").ok();
        let host_temp = std::env::var("TEMP").or_else(|_| std::env::var("TMP")).ok();
        let root_norm = canonical_root
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_ascii_lowercase();

        let mut unique_dirs: Vec<PathBuf> = Vec::new();
        for exe in extract_windows_command_executables(program, args) {
            if unique_dirs.len() >= 3 {
                break;
            }
            let Some(parent) = resolve_executable_parent_dir(&exe) else {
                continue;
            };
            let canonical_dir = dc_core::canonicalize(&parent).unwrap_or(parent);
            let dir_str = canonical_dir.to_string_lossy();
            if !is_safe_windows_readonly_toolchain_dir(
                &dir_str,
                user_profile.as_deref(),
                host_temp.as_deref(),
            ) {
                continue;
            }
            let norm = dir_str.trim_start_matches(r"\\?\").to_ascii_lowercase();
            if norm == root_norm || norm.starts_with(&format!(r"{root_norm}\")) {
                continue;
            }
            if !unique_dirs.iter().any(|existing| {
                existing
                    .to_string_lossy()
                    .trim_start_matches(r"\\?\")
                    .eq_ignore_ascii_case(&norm)
            }) {
                unique_dirs.push(canonical_dir);
            }
        }

        let mut granted_paths = Vec::with_capacity(unique_dirs.len());
        for dir in unique_dirs {
            let path_wide = to_wide_null(dir.as_os_str());
            if apply_directory_dacl_entry(
                &path_wide,
                profile.sid(),
                TOOLCHAIN_READ_EXECUTE_ACCESS,
                GRANT_ACCESS,
                SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            )
            .is_ok()
            {
                granted_paths.push(path_wide);
            }
        }
        Self {
            granted_paths,
            profile,
        }
    }
}

impl Drop for ToolchainReadOnlyAclGuard<'_> {
    fn drop(&mut self) {
        for path_wide in &self.granted_paths {
            let _ = apply_directory_dacl_entry(path_wide, self.profile.sid(), 0, REVOKE_ACCESS, 0);
        }
    }
}

pub(super) struct IsolatedTempDir {
    path: PathBuf,
}

impl IsolatedTempDir {
    fn create_subdirs(root: &Path) -> Result<(), String> {
        for sub in ["home", "appdata-local", "appdata-roaming", "npm-cache"] {
            std::fs::create_dir_all(root.join(sub)).map_err(|err| {
                format!(
                    "Failed to create isolated AppContainer subdir '{}/{}': {err}",
                    root.display(),
                    sub
                )
            })?;
        }
        Ok(())
    }

    pub(super) fn create(
        profile: &AppContainerProfile,
        canonical_root: &Path,
        pid: u32,
        seq: u64,
    ) -> Result<Self, String> {
        // Prefer the OS-managed AppContainer isolated folder (`%LOCALAPPDATA%\Packages\<name>\AC\Temp`)
        // so git workspaces stay completely free of untracked temp directories and the host's
        // `%USERPROFILE%\AppData\Local\Temp` remains inaccessible.
        if let Some(ac_folder) = profile.folder_path() {
            let ac_temp = ac_folder.join("Temp");
            if std::fs::create_dir_all(&ac_temp).is_ok() && Self::create_subdirs(&ac_temp).is_ok() {
                return Ok(Self { path: ac_temp });
            }
        }

        let fallback_temp = canonical_root.join(format!(".dc-sandbox-tmp-{pid}-{seq:x}"));
        std::fs::create_dir_all(&fallback_temp).map_err(|err| {
            format!(
                "Failed to create isolated AppContainer temp directory '{}': {err}",
                fallback_temp.display()
            )
        })?;
        Self::create_subdirs(&fallback_temp)?;
        Ok(Self {
            path: fallback_temp,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for IsolatedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// 4-byte-aligned buffer for a Win32 well-known capability SID. Stored inside a fixed-capacity
/// `Box<[WellKnownSidBuf]>` before pointers are taken for `SID_AND_ATTRIBUTES`, guaranteeing stable
/// addresses across moves.
pub(super) struct WellKnownSidBuf {
    words: [u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(std::mem::size_of::<u32>())],
}

impl WellKnownSidBuf {
    pub(super) fn create(kind: WELL_KNOWN_SID_TYPE) -> Result<Self, String> {
        let mut sid = Self {
            words: [0u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(std::mem::size_of::<u32>())],
        };
        let mut cb_sid = std::mem::size_of_val(&sid.words) as u32;
        // SAFETY: `sid.words` is 4-byte-aligned and sized >= `SECURITY_MAX_SID_SIZE`.
        let ok = unsafe {
            CreateWellKnownSid(
                kind,
                std::ptr::null_mut(),
                sid.words.as_mut_ptr().cast(),
                &mut cb_sid,
            )
        };
        if ok == 0 {
            return Err(format!(
                "CreateWellKnownSid({kind}) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: `sid.as_psid()` points to the newly initialized SID buffer.
        if unsafe { IsValidSid(sid.as_psid()) } == 0 {
            return Err(format!(
                "CreateWellKnownSid({kind}) produced an invalid SID"
            ));
        }
        Ok(sid)
    }

    pub(super) fn as_psid(&mut self) -> PSID {
        self.words.as_mut_ptr().cast()
    }
}

pub(super) struct CapabilitySet {
    sid_bufs: Box<[WellKnownSidBuf]>,
    attrs: Vec<SID_AND_ATTRIBUTES>,
}

impl CapabilitySet {
    pub(super) fn build(allow_network: bool) -> Result<Self, String> {
        let planned = plan_windows_capabilities(allow_network);
        let mut raw_bufs = Vec::with_capacity(planned.len());
        for cap in planned {
            let sid_type = match cap {
                WindowsCapabilityKind::InternetClient => WinCapabilityInternetClientSid,
                WindowsCapabilityKind::PrivateNetworkClientServer => {
                    WinCapabilityPrivateNetworkClientServerSid
                }
            };
            raw_bufs.push(WellKnownSidBuf::create(sid_type)?);
        }
        Ok(Self {
            sid_bufs: raw_bufs.into_boxed_slice(),
            attrs: Vec::new(),
        })
    }

    /// Populates `self.attrs` in place once `CapabilitySet` is stationary on the caller's stack so
    /// raw `PSID` pointers remain strictly valid under Stacked Borrows for `CreateProcessW`.
    pub(super) fn security_capabilities(
        &mut self,
        app_container_sid: PSID,
    ) -> SECURITY_CAPABILITIES {
        self.attrs.clear();
        self.attrs.reserve(self.sid_bufs.len());
        for buf in self.sid_bufs.iter_mut() {
            self.attrs.push(SID_AND_ATTRIBUTES {
                Sid: buf.as_psid(),
                Attributes: SE_GROUP_ENABLED as u32,
            });
        }
        let (capabilities_ptr, capability_count) = if self.attrs.is_empty() {
            (std::ptr::null_mut(), 0)
        } else {
            (self.attrs.as_mut_ptr(), self.attrs.len() as u32)
        };
        SECURITY_CAPABILITIES {
            AppContainerSid: app_container_sid,
            Capabilities: capabilities_ptr,
            CapabilityCount: capability_count,
            Reserved: 0,
        }
    }
}

/// Pointer-aligned RAII wrapper around Win32 `PROC_THREAD_ATTRIBUTE_LIST`.
pub(super) struct ProcThreadAttrList {
    storage: Vec<usize>,
}

impl ProcThreadAttrList {
    pub(super) fn new(attr_count: u32) -> Result<Self, String> {
        let mut size: usize = 0;
        // SAFETY: Passing NULL queries the required byte size for `attr_count` attributes.
        let ok = unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), attr_count, 0, &mut size)
        };
        if ok == 0 {
            // SAFETY: Reads thread-local Win32 error set by the failed size query above.
            let err = unsafe { GetLastError() };
            if err != ERROR_INSUFFICIENT_BUFFER {
                return Err(format!(
                    "InitializeProcThreadAttributeList(size query) failed with Win32 error {err}"
                ));
            }
        }
        if size == 0 {
            return Err(
                "InitializeProcThreadAttributeList returned zero attribute list size".to_string(),
            );
        }

        let words = size.div_ceil(std::mem::size_of::<usize>());
        let mut storage = vec![0usize; words];
        // SAFETY: `storage` is pointer-aligned (`align_of::<usize>()`) and has at least `size` bytes.
        let init_ok = unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), attr_count, 0, &mut size)
        };
        if init_ok == 0 {
            return Err(format!(
                "InitializeProcThreadAttributeList failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        Ok(Self { storage })
    }

    pub(super) fn as_mut_ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_mut_ptr().cast()
    }

    /// Registers an attribute pointer in the list.
    ///
    /// # Safety
    /// The caller must ensure `value` points to valid memory of at least `size` bytes that
    /// remains alive and immobile until this `ProcThreadAttrList` is dropped.
    pub(super) unsafe fn update(
        &mut self,
        attribute: usize,
        value: *const c_void,
        size: usize,
    ) -> Result<(), String> {
        // SAFETY: Upheld by caller contract and valid initialized `self.as_mut_ptr()`.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                self.as_mut_ptr(),
                0,
                attribute,
                value,
                size,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if ok == 0 {
            return Err(format!(
                "UpdateProcThreadAttribute(0x{attribute:X}) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }
}

impl Drop for ProcThreadAttrList {
    fn drop(&mut self) {
        // SAFETY: `self.storage` holds an initialized `PROC_THREAD_ATTRIBUTE_LIST` and is still
        // alive until after `Drop::drop` completes.
        unsafe {
            DeleteProcThreadAttributeList(self.storage.as_mut_ptr().cast());
        }
    }
}
