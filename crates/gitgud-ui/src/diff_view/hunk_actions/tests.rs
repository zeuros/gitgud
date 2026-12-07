use super::*;

fn change(
    original_start: usize,
    original_end: usize,
    modified_start: usize,
    modified_end: usize,
) -> LineChange {
    LineChange {
        original_start,
        original_end,
        modified_start,
        modified_end,
    }
}

#[test]
fn finds_the_changes_with_selected_original_lines() {
    let changes = [change(1, 0, 2, 2), change(3, 4, 4, 4), change(6, 6, 6, 0)];
    assert_eq!(changes_with_original_lines(&changes, 1, 3), [1]);
    assert_eq!(changes_with_original_lines(&changes, 4, 6), [1, 2]);
    assert_eq!(
        changes_with_original_lines(&changes, 5, 5),
        [] as [usize; 0]
    );
}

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
}
