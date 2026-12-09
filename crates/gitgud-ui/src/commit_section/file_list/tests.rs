use super::*;

#[test]
fn splits_the_folder_from_the_file_name() {
    assert_eq!(split_path("src/app/main.rs"), ("src/app", "main.rs"));
    assert_eq!(split_path("README.md"), ("", "README.md"));
}

#[test]
fn arrow_keys_move_within_the_files() {
    assert_eq!(next_file_position(None, 1, 3), Some(0));
    assert_eq!(next_file_position(None, -1, 3), Some(2));
    assert_eq!(next_file_position(Some(1), 1, 3), Some(2));
    assert_eq!(next_file_position(Some(2), 1, 3), Some(2));
    assert_eq!(next_file_position(Some(0), -1, 3), Some(0));
    assert_eq!(next_file_position(None, 1, 0), None);
}

#[test]
fn untracked_files_show_as_new() {
    assert_eq!(
        working_tree_icon(FileStatusKind::Untracked),
        working_tree_icon(FileStatusKind::New)
    );
}
