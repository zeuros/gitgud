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
mod tests {
    use super::*;
    use crate::commit::test_repo::TestRepo;

    // `git diff <older> <newer> --raw --numstat -z` output for one modified file.
    const RANGE_OUTPUT: &str = ":100644 100644 aaaaaaa bbbbbbb M\0src/a.ts\x0036\t1\tsrc/a.ts\0";

    fn paths_and_statuses(change_set: &ChangeSet) -> Vec<(&str, &FileStatus)> {
        change_set
            .files
            .iter()
            .map(|file| (file.path.as_str(), &file.status))
            .collect()
    }

    #[test]
    fn diffs_a_range_against_the_older_commit_not_the_newer_commits_parent() {
        let change_set = parse_changed_files(RANGE_OUTPUT, &["older", "newer"]);
        assert_eq!(change_set.files.len(), 1);
        assert_eq!(change_set.files[0].before_revision(), "older");
        assert_eq!(change_set.files[0].commitish, "newer");
        assert_eq!((change_set.lines_added, change_set.lines_deleted), (36, 1));
    }

    #[test]
    fn diffs_a_single_commit_against_its_parent() {
        let change_set = parse_changed_files(RANGE_OUTPUT, &["sha"]);
        assert_eq!(change_set.files[0].before_revision(), "sha^");
        assert_eq!(change_set.files[0].commitish, "sha");
    }

    #[test]
    fn reads_renames_copies_and_binary_files_summing_the_numstat_line_counts() {
        let output = [
            ":100644 100644 a b R090",
            "old/r.ts",
            "new/r.ts",
            ":100644 100644 a b M",
            "img.png",
            ":100644 100644 a b C075",
            "c.ts",
            "c2.ts",
            "2\t3\t",
            "old/r.ts",
            "new/r.ts",
            "-\t-\timg.png",
            "4\t0\t",
            "c.ts",
            "c2.ts",
            "",
        ]
        .join("\0");

        let change_set = parse_changed_files(&output, &["sha"]);

        assert_eq!(
            paths_and_statuses(&change_set),
            vec![
                (
                    "new/r.ts",
                    &FileStatus::Renamed {
                        old_path: "old/r.ts".into()
                    }
                ),
                ("img.png", &FileStatus::Modified),
                (
                    "c2.ts",
                    &FileStatus::Copied {
                        old_path: "c.ts".into()
                    }
                ),
            ]
        );
        assert_eq!((change_set.lines_added, change_set.lines_deleted), (6, 3));
    }

    #[test]
    fn reads_combined_diffs_the_path_inline_or_on_the_next_line() {
        let output = [
            "::100644 100644 100644 a b c MM",
            "p1",
            "::100644 100644 100644 a b c AD\tp2",
            "",
        ]
        .join("\0");
        let change_set = parse_changed_files(&output, &["a", "b", "c"]);
        assert_eq!(
            paths_and_statuses(&change_set),
            vec![("p1", &FileStatus::Modified), ("p2", &FileStatus::Deleted)]
        );
    }

    #[test]
    fn maps_git_statuses() {
        assert_eq!(map_status("A", None), FileStatus::New);
        assert_eq!(map_status(" D ", None), FileStatus::Deleted);
        assert_eq!(map_status("R", None), FileStatus::Modified);
        assert_eq!(
            map_status("R100", Some("old")),
            FileStatus::Renamed {
                old_path: "old".into()
            }
        );
        assert_eq!(
            map_status("C", Some("old")),
            FileStatus::Copied {
                old_path: "old".into()
            }
        );
        assert_eq!(map_status("T", None), FileStatus::Modified);
    }

    #[test]
    fn merges_change_sets() {
        let file = |path: &str, status: FileStatus, sha: &str| CommittedFileChange {
            path: path.into(),
            status,
            commitish: sha.into(),
            base_commitish: None,
        };
        let first = ChangeSet {
            files: vec![
                file("added.txt", FileStatus::New, "1"),
                file("temp.txt", FileStatus::New, "1"),
                file("edited.txt", FileStatus::Modified, "1"),
            ],
            ..ChangeSet::default()
        };
        let second = ChangeSet {
            files: vec![
                file("added.txt", FileStatus::Modified, "2"),
                file("temp.txt", FileStatus::Deleted, "2"),
                file("edited.txt", FileStatus::Deleted, "2"),
            ],
            ..ChangeSet::default()
        };

        let merged = merge_change_sets(vec![first, second]);

        assert_eq!(
            merged.files,
            vec![
                file("added.txt", FileStatus::New, "1"),
                file("edited.txt", FileStatus::Deleted, "2")
            ]
        );
    }

    #[test]
    fn reads_the_files_of_commits_ranges_and_stashes() {
        let repo = TestRepo::new();
        repo.write("a.txt", "one\ntwo\nthree\nfour\nfive\n");
        repo.write("b.txt", "b\n");
        let first_sha = repo.commit("First", "1700000000 +0000");
        repo.run_as_ada(&["mv", "a.txt", "renamed.txt"]);
        repo.write("b.txt", "b\nmore\n");
        let second_sha = repo.commit("Second", "1700000100 +0000");
        repo.write("c.txt", "c\n");
        let third_sha = repo.commit("Third", "1700000200 +0000");

        let second = commit_files(&repo.git, &second_sha).unwrap();
        assert_eq!(
            paths_and_statuses(&second),
            vec![
                ("b.txt", &FileStatus::Modified),
                (
                    "renamed.txt",
                    &FileStatus::Renamed {
                        old_path: "a.txt".into()
                    }
                ),
            ]
        );
        assert_eq!((second.lines_added, second.lines_deleted), (1, 0));

        let range = commits_files(&repo.git, &[&first_sha, &third_sha]).unwrap();
        assert_eq!(range.files.len(), 3);
        assert!(
            range
                .files
                .iter()
                .all(|file| file.before_revision() == first_sha)
        );

        let merged = commits_files(&repo.git, &[&first_sha, &second_sha, &third_sha]).unwrap();
        assert!(
            merged
                .files
                .iter()
                .any(|file| file.path == "c.txt" && file.status == FileStatus::New)
        );

        let root = commit_files(&repo.git, &first_sha).unwrap();
        assert_eq!(root.files.len(), 2);
        assert!(root.files.iter().all(|file| file.status == FileStatus::New));

        repo.write("b.txt", "stashed\n");
        repo.run_as_ada(&["stash", "push", "-q"]);
        let stash_sha = repo.git.run(&["rev-parse", "stash@{0}"]).unwrap();
        let stash = stash_files(&repo.git, stash_sha.trim()).unwrap();
        assert_eq!(
            paths_and_statuses(&stash),
            vec![("b.txt", &FileStatus::Modified)]
        );
        assert_eq!((stash.lines_added, stash.lines_deleted), (1, 2));
    }
}
