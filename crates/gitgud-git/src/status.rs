//! The working tree's changes, from `git status --porcelain=v2`.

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
                let (xy, path) = code_and_path(rest, 8).ok_or_else(malformed)?;
                push_changes(&mut status, xy, path, None);
            }
            "2" => {
                let (xy, path) = code_and_path(rest, 9).ok_or_else(malformed)?;
                let old_path = entries.next().ok_or_else(malformed)?;
                push_changes(&mut status, xy, path, Some(old_path));
            }
            "u" => {
                let (xy, path) = code_and_path(rest, 10).ok_or_else(malformed)?;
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

/// The XY code and the path of an entry with `field_count` space-separated fields, the path last.
fn code_and_path(entry: &str, field_count: usize) -> Option<(&str, &str)> {
    let fields: Vec<&str> = entry.splitn(field_count, ' ').collect();
    if fields.len() != field_count {
        return None;
    }
    Some((fields[0], fields[field_count - 1]))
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

/// A repository in a temp dir, for the tests that run real git.
#[cfg(test)]
pub(crate) mod test_repo {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use tempfile::TempDir;

    use crate::Git;

    pub(crate) struct TestRepo {
        pub root: TempDir,
        pub path: PathBuf,
    }

    impl TestRepo {
        /// A repo on `main` with one commit adding `a`.
        pub(crate) fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            git_in(root.path(), &["init", "-q", "-b", "main", "repo"]);
            let path = root.path().join("repo");
            configure(&path);
            let repo = Self { root, path };
            repo.commit("a", "a", "add a");
            repo
        }

        pub(crate) fn git(&self) -> Git {
            Git::new(&self.path)
        }

        pub(crate) fn run(&self, args: &[&str]) -> String {
            git_in(&self.path, args)
        }

        pub(crate) fn write(&self, file: &str, content: &str) {
            std::fs::write(self.path.join(file), content).unwrap();
        }

        pub(crate) fn commit(&self, file: &str, content: &str, message: &str) -> String {
            self.write(file, content);
            self.run(&["add", file]);
            self.run(&["commit", "-q", "-m", message]);
            self.head()
        }

        pub(crate) fn head(&self) -> String {
            self.run(&["rev-parse", "HEAD"])
        }
    }

    /// The library's calls don't get the tests' environment: the repo's own config overrides the user's.
    pub(crate) fn configure(path: &Path) {
        for (key, value) in [
            ("user.name", "Solaire"),
            ("user.email", "solaire@astora"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git_in(path, &["config", key, value]);
        }
    }

    /// Runs git isolated from the user's config, panicking when it fails; stdout without trailing whitespace.
    pub(crate) fn git_in(cwd: &Path, args: &[&str]) -> String {
        let output = try_git_in(cwd, args, &[]);
        assert!(
            output.status.success(),
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_string()
    }

    pub(crate) fn try_git_in(
        cwd: &Path,
        args: &[&str],
        extra_env: &[(&str, &str)],
    ) -> std::process::Output {
        Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "nul" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Solaire")
            .env("GIT_AUTHOR_EMAIL", "solaire@astora")
            .env("GIT_COMMITTER_NAME", "Solaire")
            .env("GIT_COMMITTER_EMAIL", "solaire@astora")
            .env("GIT_EDITOR", "true")
            .envs(extra_env.iter().copied())
            .output()
            .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::test_repo::TestRepo;
    use super::*;

    fn change(path: &str, kind: FileStatusKind, staged: bool) -> WorkingDirectoryFileChange {
        WorkingDirectoryFileChange {
            path: path.into(),
            kind,
            old_path: None,
            staged,
            unmerged: None,
        }
    }

    fn summary(status: &WorkDirStatus) -> [Vec<(String, FileStatusKind)>; 3] {
        let list = |changes: &[WorkingDirectoryFileChange]| {
            changes
                .iter()
                .map(|change| (change.path.clone(), change.kind))
                .collect()
        };
        [
            list(&status.staged),
            list(&status.unstaged),
            list(&status.conflicted),
        ]
    }

    #[test]
    fn parses_ordinary_renamed_unmerged_and_untracked_entries() {
        let output = [
            "1 M. N... 100644 100644 100644 aaa bbb staged.txt",
            "1 .M N... 100644 100644 100644 aaa aaa with space.txt",
            "1 AM N... 000000 100644 100644 000 bbb both.txt",
            "1 .D N... 100644 100644 000000 aaa aaa gone.txt",
            "2 R. N... 100644 100644 100644 aaa aaa R100 new name.txt",
            "old name.txt",
            "u UU N... 100644 100644 100644 100644 aaa bbb ccc conflict.txt",
            "? untracked dir/file.txt",
            "",
        ]
        .join("\0");

        let status = parse_status(&output).unwrap();

        assert_eq!(
            status.staged,
            vec![
                change("staged.txt", FileStatusKind::Modified, true),
                change("both.txt", FileStatusKind::New, true),
                WorkingDirectoryFileChange {
                    old_path: Some("old name.txt".into()),
                    ..change("new name.txt", FileStatusKind::Renamed, true)
                },
            ]
        );
        assert_eq!(
            status.unstaged,
            vec![
                change("with space.txt", FileStatusKind::Modified, false),
                change("both.txt", FileStatusKind::Modified, false),
                change("gone.txt", FileStatusKind::Deleted, false),
                change("untracked dir/file.txt", FileStatusKind::Untracked, false),
            ]
        );
        assert_eq!(
            status.conflicted,
            vec![WorkingDirectoryFileChange {
                unmerged: Some(UnmergedEntrySummary::BothModified),
                ..change("conflict.txt", FileStatusKind::Conflicted, false)
            }]
        );
    }

    #[test]
    fn tells_each_conflict() {
        let entry = |xy: &str| format!("u {xy} N... 100644 100644 100644 100644 a b c f\0");
        for (xy, expected) in [
            ("DD", UnmergedEntrySummary::BothDeleted),
            ("AU", UnmergedEntrySummary::AddedByUs),
            ("UD", UnmergedEntrySummary::DeletedByThem),
            ("UA", UnmergedEntrySummary::AddedByThem),
            ("DU", UnmergedEntrySummary::DeletedByUs),
            ("AA", UnmergedEntrySummary::BothAdded),
            ("UU", UnmergedEntrySummary::BothModified),
        ] {
            let status = parse_status(&entry(xy)).unwrap();
            assert_eq!(status.conflicted[0].unmerged, Some(expected), "{xy}");
        }
    }

    #[test]
    fn an_empty_output_is_a_clean_working_tree() {
        let status = parse_status("").unwrap();
        assert!(!status.has_changes());
    }

    #[test]
    fn rejects_a_truncated_entry() {
        assert!(parse_status("1 M. N... 100644\0").is_err());
        assert!(parse_status("2 R. N... 100644 100644 100644 a a R100 new\0").is_err());
    }

    #[test]
    fn identifies_changes_by_kind_and_paths() {
        let renamed = WorkingDirectoryFileChange {
            old_path: Some("a".into()),
            ..change("b", FileStatusKind::Renamed, true)
        };
        assert_eq!(renamed.id(), "Renamed+b+a");
        assert_eq!(change("a", FileStatusKind::New, false).id(), "New+a");
    }

    #[test]
    fn reads_a_real_working_tree() {
        let repo = TestRepo::new();
        repo.commit("b", "b", "add b");
        repo.commit("c", "c", "add c");
        repo.write("a", "edited");
        repo.write("new file", "new");
        repo.run(&["add", "new file"]);
        repo.write("new file", "edited after staging");
        repo.run(&["mv", "b", "renamed b"]);
        std::fs::remove_file(repo.path.join("c")).unwrap();
        std::fs::create_dir(repo.path.join("dir")).unwrap();
        repo.write("dir/untracked", "u");

        let status = status(&repo.git()).unwrap();

        let entry = |path: &str, kind| (path.to_string(), kind);
        assert_eq!(
            summary(&status),
            [
                vec![
                    entry("new file", FileStatusKind::New),
                    entry("renamed b", FileStatusKind::Renamed),
                ],
                vec![
                    entry("a", FileStatusKind::Modified),
                    entry("c", FileStatusKind::Deleted),
                    entry("new file", FileStatusKind::Modified),
                    entry("dir/untracked", FileStatusKind::Untracked),
                ],
                vec![],
            ]
        );
        assert_eq!(status.staged[1].old_path.as_deref(), Some("b"));
    }

    #[test]
    fn reads_a_real_conflict() {
        let repo = TestRepo::new();
        repo.run(&["checkout", "-q", "-b", "feature"]);
        repo.commit("a", "theirs", "theirs");
        repo.run(&["checkout", "-q", "main"]);
        repo.commit("a", "ours", "ours");
        let merge = super::test_repo::try_git_in(&repo.path, &["merge", "feature"], &[]);
        assert!(!merge.status.success());

        let status = status(&repo.git()).unwrap();

        assert_eq!(
            summary(&status),
            [
                vec![],
                vec![],
                vec![("a".to_string(), FileStatusKind::Conflicted)]
            ]
        );
        assert_eq!(
            status.conflicted[0].unmerged,
            Some(UnmergedEntrySummary::BothModified)
        );
    }
}
