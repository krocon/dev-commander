use super::*;
use std::fs;
use tempfile::TempDir;

#[test]
fn previews_and_applies_safe_move_for_ts_and_records_local_history() {
    let ws = TempDir::new().expect("workspace temp dir");
    let cfg = TempDir::new().expect("config temp dir");

    let utils_dir = ws.path().join("src").join("utils");
    let core_dir = ws.path().join("src").join("core");
    let features_dir = ws.path().join("src").join("features");
    fs::create_dir_all(&utils_dir).expect("create utils");
    fs::create_dir_all(&features_dir).expect("create features");

    let shared_file = utils_dir.join("shared.ts");
    let helper_file = utils_dir.join("helper.ts");
    let app_file = features_dir.join("app.ts");

    fs::write(&shared_file, "export const VALUE = 42;\n").expect("write shared");
    fs::write(
        &helper_file,
        "import { VALUE } from './shared';\nexport const calc = () => VALUE * 2;\n",
    )
    .expect("write helper");
    fs::write(
        &app_file,
        "import { calc } from '../utils/helper';\nexport const run = () => calc();\n",
    )
    .expect("write app");

    let new_helper = core_dir.join("math.ts");
    let preview =
        preview_safe_move_file(ws.path(), &helper_file, &new_helper).expect("preview move");
    assert_eq!(preview.affected_files, 2);
    assert!(preview.history_snapshot_ids.is_empty());
    assert!(
        preview
            .edits
            .iter()
            .any(|e| e.old_import == "../utils/helper" && e.new_import == "../core/math")
    );
    assert!(
        preview
            .edits
            .iter()
            .any(|e| e.old_import == "./shared" && e.new_import == "../utils/shared")
    );
    // Preview must not touch disk.
    assert!(helper_file.exists());
    assert!(!new_helper.exists());

    let applied =
        apply_safe_move_file(ws.path(), &helper_file, &new_helper, cfg.path()).expect("apply move");
    assert!(!helper_file.exists());
    assert!(new_helper.exists());
    assert_eq!(applied.history_snapshot_ids.len(), 2);

    let updated_app = fs::read_to_string(&app_file).expect("read updated app");
    assert!(updated_app.contains("from '../core/math'"));

    let updated_math = fs::read_to_string(&new_helper).expect("read updated math");
    assert!(updated_math.contains("from '../utils/shared'"));

    // Verify local history snapshots exist and can restore prior contents.
    let history = LocalHistoryStore::new(cfg.path().join("local-history"));
    let app_snaps = history.list_snapshots(&app_file).expect("list app snaps");
    assert_eq!(app_snaps.len(), 1);
    let original_app = history
        .read_snapshot_content(&app_snaps[0].id)
        .expect("read original app snapshot");
    assert!(String::from_utf8_lossy(&original_app).contains("../utils/helper"));
}

#[test]
fn rewrites_rust_mod_and_crate_use_paths_and_detects_safe_delete_usages() {
    let ws = TempDir::new().expect("workspace temp dir");
    let cfg = TempDir::new().expect("config temp dir");
    let src = ws.path().join("src");
    fs::create_dir_all(&src).expect("create src");

    let lib_rs = src.join("lib.rs");
    let helper_rs = src.join("helper.rs");
    let consumer_rs = src.join("consumer.rs");
    let unused_rs = src.join("unused.rs");

    fs::write(&lib_rs, "pub mod consumer;\npub mod helper;\n").expect("write lib.rs");
    fs::write(&helper_rs, "pub fn answer() -> u32 { 42 }\n").expect("write helper.rs");
    fs::write(
        &consumer_rs,
        "use crate::helper::answer;\npub fn run() -> u32 { answer() }\n",
    )
    .expect("write consumer.rs");
    fs::write(&unused_rs, "pub fn noop() {}\n").expect("write unused.rs");

    // Safe delete must warn for referenced file and allow unused file.
    let busy_report = check_safe_delete(ws.path(), &helper_rs).expect("check busy delete");
    assert!(!busy_report.can_safely_delete);
    assert_eq!(busy_report.usages.len(), 2);

    let clean_report = check_safe_delete(ws.path(), &unused_rs).expect("check clean delete");
    assert!(clean_report.can_safely_delete);
    assert!(clean_report.usages.is_empty());

    // Safe rename of `helper.rs` -> `utils.rs` updates both `lib.rs` and `consumer.rs`.
    let renamed_rs = src.join("utils.rs");
    let applied = apply_safe_move_file(ws.path(), &helper_rs, &renamed_rs, cfg.path())
        .expect("apply rust rename");
    assert_eq!(applied.affected_files, 2);
    assert!(
        fs::read_to_string(&lib_rs)
            .expect("lib")
            .contains("pub mod utils;")
    );
    assert!(
        fs::read_to_string(&consumer_rs)
            .expect("consumer")
            .contains("use crate::utils::answer;")
    );
}
