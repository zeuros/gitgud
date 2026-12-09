//! Files changed in commits, from `--raw --numstat -z` output.

use crate::commit::{ChangeSet, CommittedFileChange, FileStatus};
use crate::{Git, Result};

const DIFF_ARGS: [&str; 6] = ["-C", "-M", "--raw", "--numstat", "-z", "--no-color"];

/// Files changed in a commit, against its first parent.
pub fn commit_files(git: &Git, sha: &str) -> Result<ChangeSet> {
    let output = git.run(&[
        "log",
        sha,
        "-C",
        "-M",
        "-m",
        "-1",
        "--no-show-signature",
        "--first-parent",
        "--raw",
        "--format=format:",
        "--numstat",
        "-z",
        "--",
    ])?;
    Ok(parse_changed_files(&output, &[sha]))
}

/// Files changed in a stash, against the commit it was made on (`log --first-parent -m` gives no numstat for it).
pub fn stash_files(git: &Git, sha: &str) -> Result<ChangeSet> {
    let parent = format!("{sha}^1");
    let mut args = vec!["diff", parent.as_str(), sha];
    args.extend(DIFF_ARGS);
    args.push("--");
    Ok(parse_changed_files(&git.run(&args)?, &[sha]))
}

/// Files changed in the selected commits, ordered oldest first: one commit, a range of two, or each commit's changes merged.
pub fn commits_files(git: &Git, shas: &[&str]) -> Result<ChangeSet> {
    match shas {
        [] => Ok(ChangeSet::default()),
        [sha] => commit_files(git, sha),
        [older, newer] => {
            let mut args = vec!["diff", older, newer];
            args.extend(DIFF_ARGS);
            args.push("--");
            Ok(parse_changed_files(&git.run(&args)?, shas))
        }
        _ => {
            let change_sets = shas
                .iter()
                .map(|sha| commit_files(git, sha))
                .collect::<Result<Vec<_>>>()?;
            Ok(merge_change_sets(change_sets))
        }
    }
}

/// Parses `--raw --numstat -z` output of single commits, 2-commit ranges and combined diffs.
pub fn parse_changed_files(output: &str, shas: &[&str]) -> ChangeSet {
    let mut change_set = ChangeSet::default();
    let lines: Vec<&str> = output.split('\0').collect();
    let latest_sha = shas.last().copied().unwrap_or_default();
    // A 2-commit range diffs against the older commit, not the newer one's parent.
    let base_sha = match shas {
        [older, _] => Some(older.to_string()),
        _ => None,
    };
    let mut numstat_count = 0;

    let mut index = 0;
    while index + 1 < lines.len() {
        let line = lines[index];
        if line.starts_with("::") {
            let (file, last_index) = parse_combined_entry(&lines, index, latest_sha);
            change_set.files.extend(file);
            index = last_index + 1;
            continue;
        }
        if line.starts_with(':') {
            let (file, last_index) =
                parse_regular_entry(&lines, index, latest_sha, base_sha.clone());
            change_set.files.extend(file);
            index = last_index + 1;
            continue;
        }

        if let Some((added, deleted)) = parse_numstat(line) {
            change_set.lines_added += added;
            change_set.lines_deleted += deleted;
            // A copy or rename's numstat line is followed by its two paths.
            if change_set
                .files
                .get(numstat_count)
                .is_some_and(|file| file.status.is_copy_or_rename())
            {
                index += 2;
            }
            numstat_count += 1;
        }
        index += 1;
    }
    change_set
}

// Combined diff (merges): `::mode mode mode hash hash hash MM`, the path inline after a tab or on the next line.
fn parse_combined_entry(
    lines: &[&str],
    index: usize,
    latest_sha: &str,
) -> (Option<CommittedFileChange>, usize) {
    let (header, inline_path) = match lines[index].split_once('\t') {
        Some((header, path)) if !path.is_empty() => (header, Some(path)),
        _ => (lines[index], None),
    };
    let last_index = if inline_path.is_some() {
        index
    } else {
        index + 1
    };
    let Some(path) = inline_path.or(lines.get(last_index).copied()) else {
        return (None, last_index);
    };
    // The last letter of the combined status: `MD` gives `D`.
    let status_letter = header
        .rsplit(' ')
        .next()
        .and_then(|status| status.chars().last());
    let status = map_status(&status_letter.map(String::from).unwrap_or_default(), None);
    let file = CommittedFileChange {
        path: path.into(),
        status,
        commitish: latest_sha.into(),
        base_commitish: None,
    };
    (Some(file), last_index)
}

// Regular diff: `:mode mode hash hash status`, then the path, or the old and new paths of a copy or rename.
fn parse_regular_entry(
    lines: &[&str],
    index: usize,
    latest_sha: &str,
    base_sha: Option<String>,
) -> (Option<CommittedFileChange>, usize) {
    let status = lines[index].rsplit(' ').next().unwrap_or_default();
    let is_copy_or_rename = status.starts_with(['R', 'C']);
    let old_path = if is_copy_or_rename {
        lines.get(index + 1).copied()
    } else {
        None
    };
    let last_index = if is_copy_or_rename {
        index + 2
    } else {
        index + 1
    };
    let Some(path) = lines.get(last_index) else {
        return (None, last_index);
    };
    let file = CommittedFileChange {
        path: path.to_string(),
        status: map_status(status, old_path),
        commitish: latest_sha.into(),
        base_commitish: base_sha,
    };
    (Some(file), last_index)
}

// `added<TAB>deleted<TAB>path`, `-` counting as 0 for binary files.
fn parse_numstat(line: &str) -> Option<(usize, usize)> {
    let mut columns = line.splitn(3, '\t');
    let added = parse_line_count(columns.next()?)?;
    let deleted = parse_line_count(columns.next()?)?;
    columns.next()?;
    Some((added, deleted))
}

fn parse_line_count(column: &str) -> Option<usize> {
    if column == "-" {
        return Some(0);
    }
    if column.is_empty() || !column.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    column.parse().ok()
}

/// Maps git's status letter (`M`, `A`, `D`, `R100`, `C75`…) to a file status, defaulting to modified.
fn map_status(raw_status: &str, old_path: Option<&str>) -> FileStatus {
    let status = raw_status.trim();
    let with_score = |letter: char| {
        status.strip_prefix(letter).is_some_and(|score| {
            score.is_empty() || score.bytes().all(|byte| byte.is_ascii_digit())
        })
    };
    match (status, old_path) {
        ("A", _) => FileStatus::New,
        ("D", _) => FileStatus::Deleted,
        (_, Some(old_path)) if with_score('R') => FileStatus::Renamed {
            old_path: old_path.into(),
        },
        (_, Some(old_path)) if with_score('C') => FileStatus::Copied {
            old_path: old_path.into(),
        },
        _ => FileStatus::Modified,
    }
}

/// Merges the change sets of several commits: a file keeps its latest status, stays new once added,
/// and is dropped when added then deleted. Line counts are not merged.
pub fn merge_change_sets(change_sets: Vec<ChangeSet>) -> ChangeSet {
    let mut files: Vec<CommittedFileChange> = Vec::new();
    for file in change_sets
        .into_iter()
        .flat_map(|change_set| change_set.files)
    {
        let Some(position) = files.iter().position(|existing| existing.path == file.path) else {
            files.push(file);
            continue;
        };
        match (&files[position].status, &file.status) {
            (FileStatus::New, FileStatus::Deleted) => {
                files.remove(position);
            }
            (FileStatus::New, FileStatus::Modified) => {}
            _ => files[position] = file,
        }
    }
    ChangeSet {
        files,
        ..ChangeSet::default()
    }
}

#[cfg(test)]
mod tests;
