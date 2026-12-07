use gitgud_git::commit::CommittedFileChange;

use super::*;
use crate::commit_section::FileList;

fn committed(status: FileStatus) -> SelectedFile {
    SelectedFile::Committed(CommittedFileChange {
        path: "src/a.rs".into(),
        status,
        commitish: "abc".into(),
        base_commitish: None,
    })
}

#[test]
fn blames_a_deleted_file_as_it_was_before() {
    assert_eq!(
        blame_target(&committed(FileStatus::Deleted)),
        ("src/a.rs", Some("abc^".to_string()))
    );
    assert_eq!(
        blame_target(&committed(FileStatus::Modified)),
        ("src/a.rs", Some("abc".to_string()))
    );
}

#[test]
fn blames_working_tree_files_on_disk() {
    let file = SelectedFile::WorkingTree {
        path: "b.txt".into(),
        list: FileList::Unstaged,
    };
    assert_eq!(blame_target(&file), ("b.txt", None));
}

#[test]
fn labels_are_padded_and_cut() {
    let commit = BlameCommit {
        sha: "0123456789abcdef".into(),
        author: "A very long author name".into(),
        committed: true,
        ..BlameCommit::default()
    };
    let label = blame_label(&commit, "2026-01-31");
    assert_eq!(label, "012345 2026-01-31 A very long au ");
    assert_eq!(label.len(), LABEL_WIDTH);

    let uncommitted = blame_label(&BlameCommit::default(), "");
    assert!(uncommitted.starts_with("Not committed yet"));
    assert_eq!(uncommitted.len(), LABEL_WIDTH);
}

#[test]
fn ages_go_from_oldest_to_newest() {
    assert_eq!(age_fraction(100, (100, 300)), 0.0);
    assert_eq!(age_fraction(200, (100, 300)), 0.5);
    assert_eq!(age_fraction(300, (100, 300)), 1.0);
    assert_eq!(age_fraction(100, (100, 100)), 1.0);
}
