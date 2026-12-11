use super::*;
use crate::commit_section::FileList;

fn file() -> SelectedFile {
    SelectedFile::WorkingTree {
        path: "a.txt".to_string(),
        list: FileList::Unstaged,
    }
}

/// Two hunks: lines 2 and 5 changed.
fn view_with_two_hunks() -> TextView {
    let mut view = TextView::default();
    let text = ShownText {
        before: "1\n2\n3\n4\n5\n6\n",
        after: "1\nB\n3\n4\nE\n6\n",
        generation: 1,
    };
    view.prepare(None, &file(), &text);
    view
}

#[test]
fn opens_on_the_first_hunk_of_all() {
    assert_eq!(view_with_two_hunks().hunk_position(), (1, 2));
}

#[test]
fn goes_to_the_next_and_previous_change_wrapping_around() {
    let mut view = view_with_two_hunks();
    view.go_to_change(true);
    assert_eq!(view.hunk_position(), (2, 2));
    view.go_to_change(true);
    assert_eq!(view.hunk_position(), (1, 2));
    view.go_to_change(false);
    assert_eq!(view.hunk_position(), (2, 2));
}

#[test]
fn has_no_hunk_before_a_diff_is_shown() {
    let mut view = TextView::default();
    view.go_to_change(true);
    assert_eq!(view.hunk_position(), (0, 0));
}

#[test]
fn follows_the_working_tree_editorconfig() {
    let working_tree = tempfile::tempdir().unwrap();
    std::fs::write(
        working_tree.path().join(".editorconfig"),
        "root = true\n[*.txt]\nindent_style = tab\ntab_width = 8\nmax_line_length = 80\n",
    )
    .unwrap();
    let mut view = TextView::default();
    let text = ShownText {
        before: "a\n",
        after: "\tb\n",
        generation: 1,
    };
    view.prepare(Some(working_tree.path()), &file(), &text);

    let document = &view.shown.as_ref().unwrap().document;
    assert_eq!(document.new.config.indentation.tab_size, 8);
    assert!(!document.old.config.indentation.insert_spaces);
    assert_eq!(view.style.view_config.rulers, vec![80]);
}
