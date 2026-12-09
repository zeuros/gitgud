//! The working tree's changes, from `git status --porcelain=v2`.

use std::collections::BTreeMap;

use crate::{Error, Git, Result};

/// What happened to a file, as the app shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileStatusKind {
    New,
    Modified,
    Deleted,
    Copied,
    Renamed,
    Unchanged,
    Conflicted,
    Untracked,
    Ignored,
    UpdatedButUnmerged,
}

/// Which sides of a merge changed a conflicted file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnmergedEntrySummary {
    AddedByUs,
    DeletedByUs,
    AddedByThem,
    DeletedByThem,
    BothDeleted,
    BothAdded,
    BothModified,
}

/// A change to a file in the working tree or the index.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkingDirectoryFileChange {
    /// Relative to the worktree, with `/` separators.
    pub path: String,
    pub kind: FileStatusKind,
    /// Source of a staged rename or copy.
    pub old_path: Option<String>,
    pub staged: bool,
    /// Set on conflicted files.
    pub unmerged: Option<UnmergedEntrySummary>,
}

impl WorkingDirectoryFileChange {
    /// Identifies the change in a list: its kind and paths.
    pub fn id(&self) -> String {
        match &self.old_path {
            Some(old_path) => format!("{:?}+{}+{}", self.kind, self.path, old_path),
            None => format!("{:?}+{}", self.kind, self.path),
        }
    }
}

/// The working tree's changes; a file changed both in the index and the working tree is in both lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkDirStatus {
    pub unstaged: Vec<WorkingDirectoryFileChange>,
    pub staged: Vec<WorkingDirectoryFileChange>,
    pub conflicted: Vec<WorkingDirectoryFileChange>,
    /// Each changed path's blob in the index: changes when more of the file is staged, though the lists don't.
    pub index_blob_ids: BTreeMap<String, String>,
}

impl WorkDirStatus {
    pub fn has_changes(&self) -> bool {
        !self.unstaged.is_empty() || !self.staged.is_empty() || !self.conflicted.is_empty()
    }
}

pub const STATUS_ARGS: &[&str] = &[
    "--no-optional-locks",
    "status",
    "--porcelain=v2",
    "-z",
    "--untracked-files=all",
    "--",
];

/// Reads the working tree's changes.
pub fn status(git: &Git) -> Result<WorkDirStatus> {
    parse_status(&git.run(STATUS_ARGS)?)
}

/// Parses `git status --porcelain=v2 -z` output.
pub fn parse_status(output: &str) -> Result<WorkDirStatus> {
    let mut status = WorkDirStatus::default();
    let mut entries = output.split('\0').filter(|entry| !entry.is_empty());

    while let Some(entry) = entries.next() {
        let malformed = || Error::Parse(format!("status entry {entry:?}"));
        let (entry_type, rest) = entry.split_once(' ').ok_or_else(malformed)?;
        match entry_type {
            "1" => {
                let (xy, index_blob_id, path) = code_and_path(rest, 8).ok_or_else(malformed)?;
                status
                    .index_blob_ids
                    .insert(path.to_string(), index_blob_id.to_string());
                push_changes(&mut status, xy, path, None);
            }
            "2" => {
                let (xy, index_blob_id, path) = code_and_path(rest, 9).ok_or_else(malformed)?;
                status
                    .index_blob_ids
                    .insert(path.to_string(), index_blob_id.to_string());
                let old_path = entries.next().ok_or_else(malformed)?;
                push_changes(&mut status, xy, path, Some(old_path));
            }
            "u" => {
                let (xy, _, path) = code_and_path(rest, 10).ok_or_else(malformed)?;
                status.conflicted.push(WorkingDirectoryFileChange {
                    path: path.to_string(),
                    kind: FileStatusKind::Conflicted,
                    old_path: None,
                    staged: false,
                    unmerged: unmerged_summary(xy),
                });
            }
            "?" => status.unstaged.push(WorkingDirectoryFileChange {
                path: rest.to_string(),
                kind: FileStatusKind::Untracked,
                old_path: None,
                staged: false,
                unmerged: None,
            }),
            // Ignored files are listed only with --ignored.
            "!" => {}
            _ => return Err(malformed()),
        }
    }

    Ok(status)
}

/// The XY code, the index's blob id and the path of an entry with `field_count` space-separated fields, the path last.
fn code_and_path(entry: &str, field_count: usize) -> Option<(&str, &str, &str)> {
    let fields: Vec<&str> = entry.splitn(field_count, ' ').collect();
    if fields.len() != field_count {
        return None;
    }
    Some((fields[0], fields[6], fields[field_count - 1]))
}

fn push_changes(status: &mut WorkDirStatus, xy: &str, path: &str, old_path: Option<&str>) {
    let mut codes = xy.chars();
    let (Some(index_code), Some(worktree_code)) = (codes.next(), codes.next()) else {
        return;
    };

    if let Some(kind) = index_kind(index_code) {
        let is_copy_or_rename = matches!(kind, FileStatusKind::Renamed | FileStatusKind::Copied);
        status.staged.push(WorkingDirectoryFileChange {
            path: path.to_string(),
            kind,
            old_path: old_path.filter(|_| is_copy_or_rename).map(str::to_string),
            staged: true,
            unmerged: None,
        });
    }
    if let Some(kind) = worktree_kind(worktree_code) {
        status.unstaged.push(WorkingDirectoryFileChange {
            path: path.to_string(),
            kind,
            old_path: None,
            staged: false,
            unmerged: None,
        });
    }
}

fn index_kind(code: char) -> Option<FileStatusKind> {
    match code {
        'A' => Some(FileStatusKind::New),
        'M' | 'T' => Some(FileStatusKind::Modified),
        'D' => Some(FileStatusKind::Deleted),
        'R' => Some(FileStatusKind::Renamed),
        'C' => Some(FileStatusKind::Copied),
        _ => None,
    }
}

fn worktree_kind(code: char) -> Option<FileStatusKind> {
    match code {
        'M' | 'T' => Some(FileStatusKind::Modified),
        'D' => Some(FileStatusKind::Deleted),
        // A file added with `git add --intent-to-add`.
        'A' => Some(FileStatusKind::New),
        _ => None,
    }
}

fn unmerged_summary(xy: &str) -> Option<UnmergedEntrySummary> {
    match xy {
        "DD" => Some(UnmergedEntrySummary::BothDeleted),
        "AU" => Some(UnmergedEntrySummary::AddedByUs),
        "UD" => Some(UnmergedEntrySummary::DeletedByThem),
        "UA" => Some(UnmergedEntrySummary::AddedByThem),
        "DU" => Some(UnmergedEntrySummary::DeletedByUs),
        "AA" => Some(UnmergedEntrySummary::BothAdded),
        "UU" => Some(UnmergedEntrySummary::BothModified),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
