include!("src/command_manifest.rs");

fn main() {
    println!("cargo:rerun-if-changed=src/command_manifest.rs");
    println!("cargo:rerun-if-changed=permissions");
    println!("cargo:rerun-if-changed=capabilities");

    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(APP_COMMANDS)),
    )
    .expect("failed to run tauri-build with AppManifest");
}
