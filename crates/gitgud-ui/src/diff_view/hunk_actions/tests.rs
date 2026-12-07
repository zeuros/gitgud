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
