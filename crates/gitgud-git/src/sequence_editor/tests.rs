use super::*;

fn temp_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gitgud-sequence-editor-{test}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn copy_to_hands_git_sequence_to_the_app_and_cancels_the_rebase() {
    let dir = temp_dir("copy");
    let (todo, copy) = (dir.join(REBASE_TODO_FILE_NAME), dir.join("copy"));
    std::fs::write(&todo, "pick 1234567 subject\n").unwrap();
    assert_eq!(edit_rebase_todo(&todo, Some(&copy), None), CANCEL_REBASE);
    assert_eq!(
        std::fs::read_to_string(&copy).unwrap(),
        "pick 1234567 subject\n"
    );
}

#[test]
fn move_from_replaces_git_sequence_and_runs_the_rebase() {
    let dir = temp_dir("move");
    let (todo, sequence) = (dir.join(REBASE_TODO_FILE_NAME), dir.join("sequence"));
    std::fs::write(&todo, "pick 1234567 subject\n").unwrap();
    std::fs::write(&sequence, "drop 1234567 subject\n").unwrap();
    assert_eq!(edit_rebase_todo(&todo, None, Some(&sequence)), RUN_REBASE);
    assert_eq!(
        std::fs::read_to_string(&todo).unwrap(),
        "drop 1234567 subject\n"
    );
    assert!(!sequence.exists());
}

#[test]
fn a_missing_sequence_cancels_the_rebase() {
    let dir = temp_dir("missing");
    let todo = dir.join(REBASE_TODO_FILE_NAME);
    std::fs::write(&todo, "pick 1234567 subject\n").unwrap();
    assert_eq!(
        edit_rebase_todo(&todo, None, Some(&dir.join("missing"))),
        CANCEL_REBASE
    );
    assert_eq!(edit_rebase_todo(&todo, None, None), CANCEL_REBASE);
}
