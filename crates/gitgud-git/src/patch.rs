//! Patches staging, unstaging or discarding some changed lines, applied with `git apply`.
//!
//! Patches have no context lines (`--unidiff-zero`) and are built from a [`TextDiff`]'s changes,
//! whose line numbers are 1-based; an end of 0 means no lines on that side, the start then being
//! the line after which the other side's lines go.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::diff::{LineChange, TextDiff};
use crate::{Git, Result};

/// What applying a patch does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchAction {
    /// Adds the working tree's lines to the index.
    Stage,
    /// Takes the index's lines back to HEAD's.
    Unstage,
    /// Takes the working tree's lines back to the index's.
    Discard,
}

/// Folder of the git dir the patches are written to before `git apply` reads them.
const PATCHES_DIR: &str = "gitgud-patches";

/// Patch files older than this are deleted when writing a new one: `git apply` has read them.
const PATCH_FILE_LIFETIME: Duration = Duration::from_secs(60);

fn line(lines: &[String], number: usize) -> &str {
    number
        .checked_sub(1)
        .and_then(|index| lines.get(index))
        .map_or("", String::as_str)
}

/// Lines `from..=to`, each prefixed with `+` or `-`.
fn prefixed_lines(lines: &[String], prefix: char, from: usize, to: usize) -> Vec<String> {
    (from..=to)
        .map(|number| format!("{prefix}{}", line(lines, number)))
        .collect()
}

/// `,count` in a hunk header; omitted for one line.
fn count_suffix(count: usize) -> String {
    if count == 1 {
        String::new()
    } else {
        format!(",{count}")
    }
}

fn hunk(header: String, lines: &[String]) -> String {
    format!("{header}\n{}\n", lines.join("\n"))
}

/// Hunk adding the modified lines `from..=to` after original line `after_original`.
fn insertion_hunk(diff: &TextDiff, after_original: usize, from: usize, to: usize) -> String {
    let lines = prefixed_lines(&diff.modified, '+', from, to);
    let header = format!(
        "@@ -{after_original},0 +{from}{} @@",
        count_suffix(lines.len())
    );
    hunk(header, &lines)
}

/// Hunk removing the original lines `from..=to`, after modified line `after_modified`.
fn deletion_hunk(diff: &TextDiff, from: usize, to: usize, after_modified: usize) -> String {
    let lines = prefixed_lines(&diff.original, '-', from, to);
    let header = format!(
        "@@ -{from}{} +{after_modified},0 @@",
        count_suffix(lines.len())
    );
    hunk(header, &lines)
}

/// One hunk per line pair of an equal-count replacement: original line `original_from + k` became modified line `modified_from + k`.
fn line_pair_hunks(
    diff: &TextDiff,
    original_from: usize,
    modified_from: usize,
    pair_count: usize,
) -> String {
    (0..pair_count)
        .map(|offset| {
            let original_line = original_from + offset;
            let modified_line = modified_from + offset;
            format!(
                "@@ -{original_line} +{modified_line} @@\n-{}\n+{}\n",
                line(&diff.original, original_line),
                line(&diff.modified, modified_line),
            )
        })
        .collect()
}

/// Hunk removing all of `change`'s original lines and adding its modified lines `from..=to`.
fn replacement_hunk(diff: &TextDiff, change: &LineChange, from: usize, to: usize) -> String {
    let mut lines = prefixed_lines(
        &diff.original,
        '-',
        change.original_start,
        change.original_end,
    );
    lines.extend(prefixed_lines(&diff.modified, '+', from, to));
    let header = format!(
        "@@ -{}{} +{}{} @@",
        change.original_start,
        count_suffix(change.original_end - change.original_start + 1),
        change.modified_start,
        count_suffix(to - from + 1),
    );
    hunk(header, &lines)
}

fn is_pure_insertion(change: &LineChange) -> bool {
    change.original_end == 0
}

fn is_pure_deletion(change: &LineChange) -> bool {
    change.modified_end == 0
}

fn is_equal_count(change: &LineChange) -> bool {
    change.original_end - change.original_start == change.modified_end - change.modified_start
}

/// The whole change.
fn change_hunk(diff: &TextDiff, change: &LineChange) -> String {
    if is_pure_insertion(change) {
        insertion_hunk(
            diff,
            change.original_start,
            change.modified_start,
            change.modified_end,
        )
    } else if is_pure_deletion(change) {
        deletion_hunk(
            diff,
            change.original_start,
            change.original_end,
            change.modified_start,
        )
    } else {
        replacement_hunk(diff, change, change.modified_start, change.modified_end)
    }
}

/// The selected part of `change` to stage, the selection being modified lines `start..=end`.
///
/// - Pure deletion: nothing to stage on the modified side.
/// - Pure insertion: the selected lines.
/// - Equal-count replacement: one hunk per selected line pair.
/// - Unequal-count replacement: all original lines go at once, with only the selected modified lines.
fn staging_hunk(diff: &TextDiff, change: &LineChange, start: usize, end: usize) -> Option<String> {
    if is_pure_deletion(change) || end < change.modified_start || start > change.modified_end {
        return None;
    }

    let selection_start = start.max(change.modified_start);
    let selection_end = end.min(change.modified_end);
    if is_pure_insertion(change) {
        return Some(insertion_hunk(
            diff,
            change.original_start,
            selection_start,
            selection_end,
        ));
    }
    if is_equal_count(change) {
        return Some(line_pair_hunks(
            diff,
            change.original_start + (selection_start - change.modified_start),
            selection_start,
            selection_end - selection_start + 1,
        ));
    }
    Some(replacement_hunk(
        diff,
        change,
        selection_start,
        selection_end,
    ))
}

/// The selected part of `change` to unstage or discard, as a forward patch to apply with `-R`.
/// The selection is in original lines, or in modified lines when `in_original` is false.
///
/// - Pure insertion: the selected modified lines.
/// - Pure deletion: the selected lines; the whole block when selected from the modified side,
///   where it shows below `modified_start`.
/// - Equal-count replacement: one hunk per selected line pair.
/// - Unequal-count replacement: the whole change.
fn reverting_hunk(
    diff: &TextDiff,
    change: &LineChange,
    start: usize,
    end: usize,
    in_original: bool,
) -> Option<String> {
    if is_pure_insertion(change) {
        if end < change.modified_start || start > change.modified_end {
            return None;
        }
        return Some(insertion_hunk(
            diff,
            change.original_start,
            start.max(change.modified_start),
            end.min(change.modified_end),
        ));
    }

    let overlaps_selection = if in_original {
        end >= change.original_start && start <= change.original_end
    } else {
        let modified_line = change.modified_start + usize::from(is_pure_deletion(change));
        start <= modified_line && end >= modified_line
    };
    if !overlaps_selection {
        return None;
    }

    let selection_start = start.max(change.original_start);
    let selection_end = end.min(change.original_end);
    if is_pure_deletion(change) {
        let (from, to) = if in_original {
            (selection_start, selection_end)
        } else {
            (change.original_start, change.original_end)
        };
        return Some(deletion_hunk(diff, from, to, change.modified_start));
    }
    if is_equal_count(change) && selection_start <= selection_end {
        return Some(line_pair_hunks(
            diff,
            selection_start,
            change.modified_start + (selection_start - change.original_start),
            selection_end - selection_start + 1,
        ));
    }
    Some(change_hunk(diff, change))
}

fn patch(path: &str, hunks: impl IntoIterator<Item = String>) -> Option<String> {
    let hunks: String = hunks.into_iter().collect();
    if hunks.is_empty() {
        return None;
    }
    Some(format!("--- a/{path}\n+++ b/{path}\n{hunks}"))
}

/// Patch staging the selected modified lines `start..=end` of `path`; `None` when no change has any.
pub fn staging_patch(diff: &TextDiff, path: &str, start: usize, end: usize) -> Option<String> {
    patch(
        path,
        diff.changes
            .iter()
            .filter_map(|change| staging_hunk(diff, change, start, end)),
    )
}

/// Patch unstaging or discarding the selected lines `start..=end` of `path`, in original lines
/// or, when `in_original` is false, modified ones; `None` when no change has any.
pub fn reverting_patch(
    diff: &TextDiff,
    path: &str,
    start: usize,
    end: usize,
    in_original: bool,
) -> Option<String> {
    patch(
        path,
        diff.changes
            .iter()
            .filter_map(|change| reverting_hunk(diff, change, start, end, in_original)),
    )
}

/// Patch of whole changes of `diff`, by index, for any [`PatchAction`].
pub fn changes_patch(diff: &TextDiff, path: &str, change_indexes: &[usize]) -> Option<String> {
    patch(
        path,
        change_indexes
            .iter()
            .filter_map(|&index| diff.changes.get(index))
            .map(|change| change_hunk(diff, change)),
    )
}

/// `git apply` arguments applying the patch file at `patch_file`.
pub fn apply_args(patch_file: &str, action: PatchAction) -> Vec<String> {
    let action_args: &[&str] = match action {
        PatchAction::Stage => &["--cached"],
        PatchAction::Unstage => &["--cached", "-R"],
        PatchAction::Discard => &["-R"],
    };
    ["apply"]
        .iter()
        .chain(action_args)
        .chain(&["--unidiff-zero", "--allow-overlap", patch_file])
        .map(|arg| arg.to_string())
        .collect()
}

/// Writes `patch` to a file in the git dir, deleting the stale ones, and returns the `git apply`
/// arguments applying it.
pub fn write_patch(git: &Git, patch: &str, action: PatchAction) -> Result<Vec<String>> {
    let patches_dir = git.git_path(PATCHES_DIR)?;
    std::fs::create_dir_all(&patches_dir)?;
    delete_stale_patches(&patches_dir);

    let mut hasher = DefaultHasher::new();
    patch.hash(&mut hasher);
    let patch_file = patches_dir.join(format!("{:016x}.patch", hasher.finish()));
    std::fs::write(&patch_file, patch)?;
    Ok(apply_args(&patch_file.to_string_lossy(), action))
}

fn delete_stale_patches(patches_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(patches_dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let is_stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|modified| {
                now.duration_since(modified)
                    .is_ok_and(|age| age > PATCH_FILE_LIFETIME)
            });
        if is_stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Applies `patch` with `git apply`, through a file in the git dir.
pub fn apply_patch(git: &Git, patch: &str, action: PatchAction) -> Result<()> {
    let args = write_patch(git, patch, action)?;
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    git.run(&arg_refs)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    fn change(
        original_start: usize,
        original_end: usize,
        modified_start: usize,
        modified_end: usize,
    ) -> LineChange {
        LineChange {
            original_start,
            original_end,
            modified_start,
            modified_end,
        }
    }

    fn header(path: &str) -> String {
        format!("--- a/{path}\n+++ b/{path}\n")
    }

    const FILE: &str = "src/app/service.ts";

    // ORIGINAL (index / HEAD):           MODIFIED (working tree):
    //  1  import {A} from './a';          1  import {A} from './a';
    //  2  import {B} from './b';          2  import {B} from './b';
    //  3                                  3  import {C} from './c';   inserted
    //  4  @Injectable()                   4  @Injectable()
    //  5  export class MyService {        5  export class MyService {
    //  6    private x = 1;                6    private x = 42;        equal-count replacement
    //  7    private y = 2;                7    private y = 99;
    //  8                                                              deleted
    //  9    foo() {                       8    foo() {
    // 10      return this.x;              9      return this.x;
    // 11    }                            10    }
    // 12                                 11
    // 13    bar() {                      12    bar() {
    // 14      const a = 1;               13      const a = 10;        unequal replacement (2 to 3)
    // 15      const b = 2;               14      const b = 20;
    //                                    15      const c = 30;
    // 16    }                            16    }
    // 17  }                              17  }
    fn sample(changes: Vec<LineChange>) -> TextDiff {
        TextDiff {
            original: lines(&[
                "import {A} from './a';",
                "import {B} from './b';",
                "",
                "@Injectable()",
                "export class MyService {",
                "  private x = 1;",
                "  private y = 2;",
                "",
                "  foo() {",
                "    return this.x;",
                "  }",
                "",
                "  bar() {",
                "    const a = 1;",
                "    const b = 2;",
                "  }",
                "}",
            ]),
            modified: lines(&[
                "import {A} from './a';",
                "import {B} from './b';",
                "import {C} from './c';",
                "@Injectable()",
                "export class MyService {",
                "  private x = 42;",
                "  private y = 99;",
                "  foo() {",
                "    return this.x;",
                "  }",
                "",
                "  bar() {",
                "    const a = 10;",
                "    const b = 20;",
                "    const c = 30;",
                "  }",
                "}",
            ]),
            changes,
        }
    }

    // Inserted after original line 2.
    const INSERT: LineChange = LineChange {
        original_start: 2,
        original_end: 0,
        modified_start: 3,
        modified_end: 3,
    };
    const EQUAL: LineChange = LineChange {
        original_start: 6,
        original_end: 7,
        modified_start: 6,
        modified_end: 7,
    };
    // Deleted after modified line 7.
    const DELETE: LineChange = LineChange {
        original_start: 8,
        original_end: 8,
        modified_start: 7,
        modified_end: 0,
    };
    const UNEQUAL: LineChange = LineChange {
        original_start: 14,
        original_end: 15,
        modified_start: 13,
        modified_end: 15,
    };

    fn all_changes() -> TextDiff {
        sample(vec![INSERT, EQUAL, DELETE, UNEQUAL])
    }

    fn stage(changes: &[LineChange], start: usize, end: usize) -> Option<String> {
        staging_patch(&sample(changes.to_vec()), FILE, start, end)
    }

    fn revert(
        changes: &[LineChange],
        start: usize,
        end: usize,
        in_original: bool,
    ) -> Option<String> {
        reverting_patch(&sample(changes.to_vec()), FILE, start, end, in_original)
    }

    fn expected(hunks: &str) -> Option<String> {
        Some(header(FILE) + hunks)
    }

    const X_PAIR: &str = "@@ -6 +6 @@\n-  private x = 1;\n+  private x = 42;\n";
    const Y_PAIR: &str = "@@ -7 +7 @@\n-  private y = 2;\n+  private y = 99;\n";
    const INSERTED_C: &str = "@@ -2,0 +3 @@\n+import {C} from './c';\n";
    const DELETED_BLANK: &str = "@@ -8 +7,0 @@\n-\n";
    const WHOLE_UNEQUAL: &str = "@@ -14,2 +13,3 @@\n-    const a = 1;\n-    const b = 2;\n+    const a = 10;\n+    const b = 20;\n+    const c = 30;\n";

    // Staging, the selection in modified lines.

    #[test]
    fn stages_an_inserted_line() {
        assert_eq!(stage(&[INSERT], 3, 3), expected(INSERTED_C));
    }

    #[test]
    fn stages_one_line_pair_of_an_equal_count_replacement() {
        assert_eq!(stage(&[EQUAL], 6, 6), expected(X_PAIR));
        assert_eq!(stage(&[EQUAL], 7, 7), expected(Y_PAIR));
    }

    #[test]
    fn stages_each_selected_line_pair_as_its_own_hunk() {
        assert_eq!(
            stage(&[EQUAL], 6, 7),
            expected(&format!("{X_PAIR}{Y_PAIR}"))
        );
    }

    #[test]
    fn has_nothing_to_stage_from_a_pure_deletion() {
        assert_eq!(stage(&[DELETE], 6, 9), None);
    }

    #[test]
    fn stages_the_selected_lines_of_an_unequal_replacement_with_all_its_removed_lines() {
        assert_eq!(
            stage(&[UNEQUAL], 13, 13),
            expected("@@ -14,2 +13 @@\n-    const a = 1;\n-    const b = 2;\n+    const a = 10;\n")
        );
        assert_eq!(
            stage(&[UNEQUAL], 13, 14),
            expected(
                "@@ -14,2 +13,2 @@\n-    const a = 1;\n-    const b = 2;\n+    const a = 10;\n+    const b = 20;\n"
            )
        );
        assert_eq!(stage(&[UNEQUAL], 13, 15), expected(WHOLE_UNEQUAL));
    }

    #[test]
    fn starts_the_hunk_where_the_change_does_when_its_first_line_is_not_selected() {
        assert_eq!(
            stage(&[UNEQUAL], 14, 15),
            expected(
                "@@ -14,2 +13,2 @@\n-    const a = 1;\n-    const b = 2;\n+    const b = 20;\n+    const c = 30;\n"
            )
        );
    }

    #[test]
    fn stages_several_changes_in_one_patch() {
        let patch = staging_patch(&all_changes(), FILE, 3, 7).unwrap();
        assert!(patch.contains(INSERTED_C));
        assert!(patch.contains(X_PAIR));
        assert!(patch.contains(Y_PAIR));
    }

    // Unstaging and discarding, the selection in original lines unless said otherwise.

    #[test]
    fn reverts_an_inserted_line_selected_on_the_modified_side() {
        assert_eq!(revert(&[INSERT], 3, 3, false), expected(INSERTED_C));
        assert_eq!(revert(&[INSERT], 1, 2, false), None);
    }

    #[test]
    fn reverts_a_deleted_line() {
        assert_eq!(revert(&[DELETE], 8, 8, true), expected(DELETED_BLANK));
        assert_eq!(revert(&[DELETE], 5, 7, true), None);
    }

    #[test]
    fn reverts_a_whole_deletion_selected_on_the_modified_side_below_it() {
        assert_eq!(revert(&[DELETE], 8, 8, false), expected(DELETED_BLANK));
        assert_eq!(revert(&[DELETE], 5, 7, false), None);
    }

    #[test]
    fn reverts_line_pairs_of_an_equal_count_replacement() {
        assert_eq!(revert(&[EQUAL], 6, 6, true), expected(X_PAIR));
        assert_eq!(
            revert(&[EQUAL], 6, 7, true),
            expected(&format!("{X_PAIR}{Y_PAIR}"))
        );
    }

    #[test]
    fn reverts_a_whole_unequal_replacement() {
        assert_eq!(revert(&[UNEQUAL], 14, 15, true), expected(WHOLE_UNEQUAL));
    }

    // Edge cases.

    #[test]
    fn has_no_patch_without_changes() {
        assert_eq!(stage(&[], 1, 1), None);
    }

    #[test]
    fn has_no_patch_when_no_change_is_selected() {
        assert_eq!(staging_patch(&all_changes(), FILE, 1, 2), None);
    }

    #[test]
    fn names_the_file_in_the_header() {
        let patch = staging_patch(&sample(vec![INSERT]), "deep/path/file.ts", 3, 3).unwrap();
        assert!(patch.starts_with("--- a/deep/path/file.ts\n+++ b/deep/path/file.ts\n"));
    }

    #[test]
    fn keeps_carriage_returns() {
        let diff = TextDiff {
            original: lines(&["line\rend"]),
            modified: lines(&["line\rend2"]),
            changes: vec![change(1, 1, 1, 1)],
        };
        assert!(
            staging_patch(&diff, FILE, 1, 1)
                .unwrap()
                .contains("-line\rend\n+line\rend2\n")
        );
    }

    #[test]
    fn inserts_at_the_top_of_the_file_after_line_0() {
        let diff = TextDiff {
            original: Vec::new(),
            modified: lines(&["first"]),
            changes: vec![change(0, 0, 1, 1)],
        };
        assert!(
            staging_patch(&diff, FILE, 1, 1)
                .unwrap()
                .contains("@@ -0,0 +1 @@\n+first\n")
        );
    }

    // Whole changes.

    #[test]
    fn builds_a_patch_of_whole_changes() {
        assert_eq!(
            changes_patch(&all_changes(), FILE, &[0, 2, 3]),
            expected(&format!("{INSERTED_C}{DELETED_BLANK}{WHOLE_UNEQUAL}"))
        );
        assert_eq!(
            changes_patch(&all_changes(), FILE, &[1]),
            expected(
                "@@ -6,2 +6,2 @@\n-  private x = 1;\n-  private y = 2;\n+  private x = 42;\n+  private y = 99;\n"
            )
        );
        assert_eq!(changes_patch(&all_changes(), FILE, &[9]), None);
    }

    #[test]
    fn apply_args_follow_the_action() {
        assert_eq!(
            apply_args("p", PatchAction::Stage),
            [
                "apply",
                "--cached",
                "--unidiff-zero",
                "--allow-overlap",
                "p"
            ]
        );
        assert_eq!(
            apply_args("p", PatchAction::Unstage),
            [
                "apply",
                "--cached",
                "-R",
                "--unidiff-zero",
                "--allow-overlap",
                "p"
            ]
        );
        assert_eq!(
            apply_args("p", PatchAction::Discard),
            ["apply", "-R", "--unidiff-zero", "--allow-overlap", "p"]
        );
    }

    // Applied by git.

    // a b c d e  became  a X b C e f.
    fn git_diff() -> TextDiff {
        TextDiff {
            original: lines(&["a", "b", "c", "d", "e"]),
            modified: lines(&["a", "X", "b", "C", "e", "f"]),
            changes: vec![change(1, 0, 2, 2), change(3, 4, 4, 4), change(5, 0, 6, 6)],
        }
    }

    fn file_text(lines: &[&str]) -> String {
        lines.join("\n") + "\n"
    }

    fn git_repo() -> (tempfile::TempDir, Git) {
        let dir = tempfile::tempdir().unwrap();
        let git = Git::new(dir.path());
        git.run(&["init", "-q"]).unwrap();
        let file = dir.path().join("file.txt");
        std::fs::write(&file, file_text(&["a", "b", "c", "d", "e"])).unwrap();
        git.run(&["add", "file.txt"]).unwrap();
        std::fs::write(&file, file_text(&["a", "X", "b", "C", "e", "f"])).unwrap();
        (dir, git)
    }

    fn index_file(git: &Git) -> String {
        git.run(&["show", ":file.txt"]).unwrap()
    }

    fn working_tree_file(git: &Git) -> String {
        std::fs::read_to_string(git.cwd().join("file.txt")).unwrap()
    }

    #[test]
    fn stages_and_unstages_whole_changes_with_git() {
        let (_dir, git) = git_repo();
        let patch = changes_patch(&git_diff(), "file.txt", &[0, 1, 2]).unwrap();

        apply_patch(&git, &patch, PatchAction::Stage).unwrap();
        assert_eq!(index_file(&git), file_text(&["a", "X", "b", "C", "e", "f"]));

        apply_patch(&git, &patch, PatchAction::Unstage).unwrap();
        assert_eq!(index_file(&git), file_text(&["a", "b", "c", "d", "e"]));
    }

    #[test]
    fn discards_and_stages_some_lines_with_git() {
        let (_dir, git) = git_repo();

        let last_line = changes_patch(&git_diff(), "file.txt", &[2]).unwrap();
        apply_patch(&git, &last_line, PatchAction::Discard).unwrap();
        assert_eq!(
            working_tree_file(&git),
            file_text(&["a", "X", "b", "C", "e"])
        );

        let inserted = staging_patch(&git_diff(), "file.txt", 2, 2).unwrap();
        apply_patch(&git, &inserted, PatchAction::Stage).unwrap();
        assert_eq!(index_file(&git), file_text(&["a", "X", "b", "c", "d", "e"]));
    }
}
