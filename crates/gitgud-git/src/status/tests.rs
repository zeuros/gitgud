use super::*;
use crate::test_repo::TestRepo;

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
    let merge = crate::test_repo::try_git_in(&repo.path, &["merge", "feature"], &[]);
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
