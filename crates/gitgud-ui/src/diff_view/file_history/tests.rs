use gitgud_git::commit::CommittedFileChange;

use super::*;
use crate::commit_section::FileList;

fn committed(commitish: &str, base_commitish: Option<&str>) -> SelectedFile {
    SelectedFile::Committed(CommittedFileChange {
        path: "a.txt".into(),
        status: FileStatus::Modified,
        commitish: commitish.into(),
        base_commitish: base_commitish.map(str::to_string),
    })
}

fn entry(sha: &str) -> FileHistoryEntry {
    FileHistoryEntry {
        sha: sha.into(),
        author: "Ann".into(),
        date_seconds: 0,
        summary: "Change".into(),
        path: "a.txt".into(),
        status: FileStatus::Modified,
    }
}

#[test]
fn starts_from_the_commit_shown_or_head() {
    assert_eq!(
        history_revision(&committed("abc", None), Some("head")),
        "abc"
    );
    let working_tree = SelectedFile::WorkingTree {
        path: "a.txt".into(),
        list: FileList::Unstaged,
    };
    assert_eq!(history_revision(&working_tree, Some("head")), "head");
    assert_eq!(history_revision(&working_tree, None), "HEAD");
}

#[test]
fn marks_the_revision_shown_but_not_a_range() {
    assert!(is_shown(&entry("abc"), &committed("abc", None)));
    assert!(!is_shown(&entry("abc"), &committed("abc", Some("def"))));
    assert!(!is_shown(&entry("abc"), &committed("def", None)));
}
