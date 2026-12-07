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
mod tests;
