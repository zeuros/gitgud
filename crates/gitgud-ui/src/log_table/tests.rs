use gitgud_git::status::{FileStatusKind, WorkingDirectoryFileChange};

use super::*;

#[test]
fn scrolls_up_to_a_row_above_the_viewport() {
    assert_eq!(
        offset_to_show_row(2, 10.0 * ROW_HEIGHT, 300.0),
        Some(2.0 * ROW_HEIGHT)
    );
}

#[test]
fn scrolls_down_until_a_row_below_the_viewport_is_whole() {
    let viewport_height = 5.5 * ROW_HEIGHT;
    let offset = offset_to_show_row(8, 0.0, viewport_height).unwrap();
    assert_eq!(offset + viewport_height, 9.0 * ROW_HEIGHT);
}

#[test]
fn leaves_a_visible_row_where_it_is() {
    assert_eq!(offset_to_show_row(3, ROW_HEIGHT, 10.0 * ROW_HEIGHT), None);
}

fn repo_with_one_commit(has_changes: bool) -> Repo {
    let mut repo = Repo::new("/repo");
    repo.update_data(|data| {
        data.logs = vec![gitgud_git::commit::Commit {
            sha: "abc".into(),
            ..Default::default()
        }];
        if has_changes {
            data.work_dir_status.unstaged = vec![WorkingDirectoryFileChange {
                path: "a.txt".into(),
                kind: FileStatusKind::Modified,
                old_path: None,
                staged: false,
                unmerged: None,
            }];
        }
    });
    repo
}

#[test]
fn lists_the_working_tree_row_first_while_it_has_changes() {
    let repo = repo_with_one_commit(true);
    assert_eq!(row_keys(&repo), [INDEX_ROW_SHA, "abc"]);
    assert_eq!(row_sha(&repo, 1), "abc");
}

#[test]
fn a_clean_working_tree_has_no_row() {
    let repo = repo_with_one_commit(false);
    assert_eq!(row_keys(&repo), ["abc"]);
    assert_eq!(row_sha(&repo, 0), "abc");
}

#[test]
fn reveals_the_first_selected_row_out_of_the_viewport() {
    let keys = ["a", "b", "c", "d"];
    let selected = vec!["d".to_string(), "c".to_string()];
    assert_eq!(row_to_reveal(&keys, &selected, 0.0, ROW_HEIGHT), Some(2));
}

#[test]
fn leaves_a_visible_selected_row_where_it_is() {
    let keys = ["a", "b", "c"];
    let selected = vec!["b".to_string()];
    assert_eq!(
        row_to_reveal(&keys, &selected, 0.0, 10.0 * ROW_HEIGHT),
        None
    );
    assert_eq!(row_to_reveal(&keys, &[], 0.0, ROW_HEIGHT), None);
}
