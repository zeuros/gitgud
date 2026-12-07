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

#[test]
fn lists_the_working_tree_row_first() {
    let mut repo = Repo::new("/repo");
    repo.update_data(|data| {
        data.logs = vec![gitgud_git::commit::Commit {
            sha: "abc".into(),
            ..Default::default()
        }];
    });
    assert_eq!(row_keys(&repo), [INDEX_ROW_SHA, "abc"]);
}
