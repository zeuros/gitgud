use super::*;
use gitgud_git::status::FileStatusKind;

#[test]
fn many_paths_are_split_into_several_commands() {
    let paths: Vec<String> = (0..10_000)
        .map(|index| format!("node_modules/{index}"))
        .collect();
    let steps = path_steps(&["add", "--"], paths.iter().map(String::as_str));
    assert!(steps.len() > 1);
    for step in &steps {
        assert_eq!(step[..2], ["add", "--"]);
        assert!(
            step[2..].iter().map(|path| path.len() + 1).sum::<usize>()
                <= MAX_PATHS_BYTES_PER_COMMAND
        );
    }
    let split_paths: Vec<&String> = steps.iter().flat_map(|step| &step[2..]).collect();
    assert_eq!(split_paths, paths.iter().collect::<Vec<_>>());
}

#[test]
fn no_paths_no_command() {
    assert!(path_steps(&["clean", "-f", "--"], []).is_empty());
}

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
        git_steps(&WorkingTreeAction::Unstage(vec![rename])).unwrap(),
        [["reset", "-q", "--", "new.rs", "old.rs"]]
    );
}

#[test]
fn stages_a_file_by_path() {
    assert_eq!(
        git_steps(&WorkingTreeAction::Stage(vec![
            "src/a b.rs".to_string(),
            "c".to_string()
        ]))
        .unwrap(),
        [["add", "--", "src/a b.rs", "c"]]
    );
}
