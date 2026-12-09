use super::*;

#[test]
fn stages_only_working_tree_files_outside_conflicts() {
    let file = |list| SelectedFile::WorkingTree {
        path: "a.txt".into(),
        list,
    };
    assert_eq!(
        working_tree_file(&file(FileList::Unstaged)),
        Some(("a.txt", FileList::Unstaged))
    );
    assert_eq!(working_tree_file(&file(FileList::Conflicted)), None);
    assert_eq!(labels(&file(FileList::Staged)), ["Unstage"]);
    assert!(labels(&file(FileList::Conflicted)).is_empty());
}

#[test]
fn a_hunk_patch_stages_its_lines() {
    let document = DiffDocument::new("a\nb\nc\n", "a\nB\nc\nd\n");
    let lines = LineSelection::hunk(document.diff(), 0);
    assert_eq!(
        line_patch(&document, &lines, PatchDirection::Stage, "f.txt").as_deref(),
        Some("--- a/f.txt\n+++ b/f.txt\n@@ -2 +2 @@\n-b\n+B\n")
    );
}

#[test]
fn only_changed_lines_are_selected() {
    let mut document = DiffDocument::new("a\nb\nc\n", "a\nB\nc\n");
    rustext_egui::diff_editor::select_lines(&mut document.new, 0, 2);
    let lines = changed_lines(&document);
    assert!(lines.old_lines.is_empty());
    assert_eq!(lines.new_lines.into_iter().collect::<Vec<_>>(), [1]);
}

#[test]
fn names_the_lines_discarded() {
    assert_eq!(describe_lines(1), "this line");
    assert_eq!(describe_lines(3), "these 3 lines");
}

#[test]
fn discarding_an_added_blank_line_removes_only_that_line() {
    let index_text =
        "pub mod selection;\nuse selection::{Click, Selection};\nuse super::file_list;\n";
    let working_text =
        "pub mod selection;\n\nuse selection::{Click, Selection};\n\nuse super::file_list;\n";
    let dir = tempfile::tempdir().unwrap();
    let git = gitgud_git::Git::new(dir.path());
    git.run(&["init", "-q"]).unwrap();
    git.run(&["config", "core.autocrlf", "false"]).unwrap();
    std::fs::write(dir.path().join("f.rs"), index_text).unwrap();
    git.run(&["add", "f.rs"]).unwrap();
    std::fs::write(dir.path().join("f.rs"), working_text).unwrap();

    let document = DiffDocument::new(index_text, working_text);
    let lines = LineSelection::hunk(document.diff(), 1);
    let patch = line_patch(&document, &lines, PatchDirection::Revert, "f.rs").unwrap();
    patch::apply_patch(&git, &patch, PatchAction::Discard).unwrap();

    assert_eq!(
        std::fs::read_to_string(dir.path().join("f.rs")).unwrap(),
        "pub mod selection;\n\nuse selection::{Click, Selection};\nuse super::file_list;\n"
    );
}
