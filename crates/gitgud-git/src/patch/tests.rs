use super::*;

#[test]
fn apply_args_follow_the_action() {
    assert_eq!(
        apply_args("p", PatchAction::Stage),
        [
            "apply",
            "--cached",
            "--unidiff-zero",
            "--allow-overlap",
            "p"
        ]
    );
    assert_eq!(
        apply_args("p", PatchAction::Unstage),
        [
            "apply",
            "--cached",
            "-R",
            "--unidiff-zero",
            "--allow-overlap",
            "p"
        ]
    );
    assert_eq!(
        apply_args("p", PatchAction::Discard),
        ["apply", "-R", "--unidiff-zero", "--allow-overlap", "p"]
    );
}

// Applied by git: a b c d e  became  a X b C e f.

const ALL_CHANGES: &str = "--- a/file.txt\n+++ b/file.txt\n@@ -1,0 +2 @@\n+X\n@@ -3,2 +4 @@\n-c\n-d\n+C\n@@ -5,0 +6 @@\n+f\n";

fn file_text(lines: &[&str]) -> String {
    lines.join("\n") + "\n"
}

fn git_repo() -> (tempfile::TempDir, Git) {
    let dir = tempfile::tempdir().unwrap();
    let git = Git::new(dir.path());
    git.run(&["init", "-q"]).unwrap();
    git.run(&["config", "core.autocrlf", "false"]).unwrap();
    let file = dir.path().join("file.txt");
    std::fs::write(&file, file_text(&["a", "b", "c", "d", "e"])).unwrap();
    git.run(&["add", "file.txt"]).unwrap();
    std::fs::write(&file, file_text(&["a", "X", "b", "C", "e", "f"])).unwrap();
    (dir, git)
}

fn index_file(git: &Git) -> String {
    git.run(&["show", ":file.txt"]).unwrap()
}

fn working_tree_file(git: &Git) -> String {
    std::fs::read_to_string(git.cwd().join("file.txt")).unwrap()
}

#[test]
fn stages_and_unstages_a_patch_with_git() {
    let (_dir, git) = git_repo();

    apply_patch(&git, ALL_CHANGES, PatchAction::Stage).unwrap();
    assert_eq!(index_file(&git), file_text(&["a", "X", "b", "C", "e", "f"]));

    apply_patch(&git, ALL_CHANGES, PatchAction::Unstage).unwrap();
    assert_eq!(index_file(&git), file_text(&["a", "b", "c", "d", "e"]));
}

#[test]
fn discards_some_lines_with_git() {
    let (_dir, git) = git_repo();
    let last_line = "--- a/file.txt\n+++ b/file.txt\n@@ -5,0 +6 @@\n+f\n";

    apply_patch(&git, last_line, PatchAction::Discard).unwrap();
    assert_eq!(
        working_tree_file(&git),
        file_text(&["a", "X", "b", "C", "e"])
    );
}
