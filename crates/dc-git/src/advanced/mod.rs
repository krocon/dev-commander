//! Advanced Git workflows (`crates/dc-git`): hunk/line staging, changelists & shelf,
//! interactive rebase with automatic recovery refs, and Conventional Commits scope suggestion.

mod changelists;
mod helpers;
mod hunks;
mod rebase;
mod scopes;
#[cfg(test)]
mod tests;

pub use changelists::{
    CHANGELISTS_FILE_NAME, Changelist, ChangelistState, ShelvedPatch, assign_files_to_changelist,
    create_changelist, delete_changelist, load_changelist_state, read_shelved_patch,
    save_changelist_state, shelve_changes, unshelve_patch,
};
pub use helpers::extract_diff_git_path;
pub use hunks::{
    HunkPatchRequest, build_hunk_patch, parse_unified_diff_hunks, revert_hunk_patch,
    stage_hunk_patch, unstage_hunk_patch,
};
pub use rebase::{
    InteractiveRebaseResult, RebasePlanItem, RebaseTodoAction, abort_rebase, continue_rebase,
    execute_interactive_rebase, format_rebase_todo, validate_rebase_plan,
};
pub use scopes::suggest_conventional_scopes;
