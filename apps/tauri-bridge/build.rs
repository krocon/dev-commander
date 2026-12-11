//! Build script of `dc-tauri-bridge`.
//!
//! Its only job is the Windows unit-test executable. The crate links Tauri's dialog code, which
//! imports `TaskDialogIndirect` from Common Controls v6. Windows only loads v6 for executables
//! whose manifest asks for it; without one the loader picks v5 and the process dies before
//! `main` with `STATUS_ENTRYPOINT_NOT_FOUND` (0xc0000139). The apps get that manifest from
//! `tauri-build`; a library crate has no `tauri-build` step, so its own test executable needs
//! the manifest embedded here. Tauri does the same for its own tests (tauri-apps/tauri#4383).
//!
//! `cargo:rustc-link-arg` only applies to this package's link steps (the test executable); it
//! is not passed on to the apps that depend on the crate.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set");
    let manifest = std::path::Path::new(&manifest_dir).join("windows-test-manifest.xml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
}
