//! File-Compare (Myers/Patience/Histogram), 3-way merge, and directory diff engine (`crates/dc-diff`).

pub mod diff;
pub mod dir_diff;
pub mod merge;

pub use diff::{
    DiffAlgorithm, DiffHunk, DiffLine, DiffLineKind, DiffOptions, DiffSummary, FullDiffResult,
    InlineSegment, SideBySideRow, WhitespaceMode, apply_hunk_to_left, apply_hunk_to_right,
    compute_diff, compute_inline_segments, compute_line_diff,
};
pub use dir_diff::{
    DirCompareOptions, DirDiffEntry, DirDiffFilter, DirDiffStatus, compare_directories,
    compare_directories_with_options, sync_entry_left_to_right,
    sync_entry_left_to_right_with_options, sync_entry_right_to_left,
    sync_entry_right_to_left_with_options,
};
pub use merge::{
    ConflictResolution, MergeChunk, MergeChunkKind, MergeResult, apply_non_conflicting,
    merge_three_way, resolve_conflict,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;
    use std::time::Instant;

    #[test]
    fn computes_added_removed_and_unchanged_lines() {
        let diff = compute_line_diff("alpha\nbeta\ngamma\n", "alpha\nBETA\ngamma\ndelta\n");
        assert_eq!(diff.unchanged, 2);
        assert_eq!(diff.removed, 1);
        assert_eq!(diff.added, 2);
    }

    #[test]
    fn computes_50k_line_diff_fast() {
        let mut left = String::with_capacity(50_000 * 32);
        let mut right = String::with_capacity(50_000 * 32);

        for i in 0..50_000_usize {
            let _ = writeln!(&mut left, "const line_{i:05} = {i}; // payload");
            if i % 500 == 250 {
                let _ = writeln!(&mut right, "const line_{i:05} = {}; // updated", i + 1);
            } else {
                let _ = writeln!(&mut right, "const line_{i:05} = {i}; // payload");
            }
        }

        let options = DiffOptions {
            algorithm: DiffAlgorithm::Myers,
            whitespace: WhitespaceMode::Exact,
            ignore_eol: true,
            ignore_case: false,
        };

        let start = Instant::now();
        let result = compute_diff(&left, &right, &options);
        let elapsed = start.elapsed();

        assert_eq!(result.modified, 100);
        assert_eq!(result.unchanged, 49_900);
        assert_eq!(result.hunks.len(), 100);

        #[cfg(not(debug_assertions))]
        assert!(
            elapsed.as_millis() < 100,
            "50k-line diff took {}ms (budget < 100ms in release)",
            elapsed.as_millis()
        );

        #[cfg(debug_assertions)]
        assert!(
            elapsed.as_millis() < 2000,
            "50k-line diff took {}ms (budget < 2000ms in debug)",
            elapsed.as_millis()
        );
    }
}
