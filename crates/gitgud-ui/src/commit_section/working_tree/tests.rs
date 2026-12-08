use super::*;
use gitgud_git::status::FileStatusKind;

#[test]
fn unstaging_a_rename_resets_both_paths() {
    let rename = WorkingDirectoryFileChange {
        path: "new.rs".to_string(),
        kind: FileStatusKind::Renamed,
        old_path: Some("old.rs".to_string()),
        staged: true,
        unmerged: None,
    };
    assert_eq!(
        git_args(&WorkingTreeAction::Unstage(vec![rename])).unwrap(),
        ["reset", "-q", "--", "new.rs", "old.rs"]
    );
}

#[test]
fn stages_a_file_by_path() {
    assert_eq!(
        git_args(&WorkingTreeAction::Stage(vec![
            "src/a b.rs".to_string(),
            "c".to_string()
        ]))
        .unwrap(),
        ["add", "--", "src/a b.rs", "c"]
    );
}
