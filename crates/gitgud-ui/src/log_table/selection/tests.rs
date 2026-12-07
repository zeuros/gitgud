use super::*;

const ROWS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];
const CTRL: SelectModifiers = SelectModifiers {
    ctrl: true,
    shift: false,
};
const SHIFT: SelectModifiers = SelectModifiers {
    ctrl: false,
    shift: true,
};

fn none() -> RowSelection {
    RowSelection::default()
}

fn click(selection: &RowSelection, index: usize) -> RowSelection {
    select_row(&ROWS, selection, index, SelectModifiers::default())
}

fn selection(keys: &[&str], anchor: usize, range_end: usize) -> RowSelection {
    RowSelection {
        keys: keys.iter().map(|key| key.to_string()).collect(),
        anchor: Some(anchor),
        range_end: Some(range_end),
    }
}

#[test]
fn selects_the_clicked_row_only() {
    assert_eq!(
        click(&selection(&["a", "b"], 0, 1), 3),
        selection(&["d"], 3, 3)
    );
}

#[test]
fn toggles_rows_with_ctrl_in_selection_order() {
    let one = click(&none(), 3);
    let two = select_row(&ROWS, &one, 1, CTRL);
    assert_eq!(two.keys, ["d", "b"]);
    assert_eq!(select_row(&ROWS, &two, 3, CTRL).keys, ["b"]);
}

#[test]
fn selects_from_the_anchor_to_the_row_with_shift_either_way() {
    let anchored = click(&none(), 1);
    assert_eq!(
        select_row(&ROWS, &anchored, 4, SHIFT).keys,
        ["b", "c", "d", "e"]
    );
    let anchored = click(&none(), 4);
    assert_eq!(
        select_row(&ROWS, &anchored, 1, SHIFT).keys,
        ["b", "c", "d", "e"]
    );
}

#[test]
fn replaces_the_previous_shift_range_keeping_the_anchor() {
    let range = select_row(&ROWS, &click(&none(), 2), 5, SHIFT);
    assert_eq!(
        select_row(&ROWS, &range, 0, SHIFT),
        selection(&["a", "b", "c"], 2, 0)
    );
}

#[test]
fn keeps_rows_toggled_with_ctrl_outside_the_shift_range() {
    // a, e; anchor e
    let toggled = select_row(&ROWS, &click(&none(), 0), 4, CTRL);
    assert_eq!(select_row(&ROWS, &toggled, 5, SHIFT).keys, ["a", "e", "f"]);
}

#[test]
fn selects_the_row_with_shift_when_nothing_anchors_a_range() {
    assert_eq!(
        select_row(&ROWS, &none(), 2, SHIFT),
        selection(&["c"], 2, 2)
    );
}

#[test]
fn ignores_an_index_out_of_the_rows() {
    let selected = selection(&["a"], 0, 0);
    assert_eq!(click(&selected, 9), selected);
}

#[test]
fn moves_a_single_selection_down_and_up_staying_within_the_rows() {
    let at_4 = click(&none(), 4);
    assert_eq!(move_selection(&ROWS, &at_4, 1, false).keys, ["f"]);
    let at_5 = move_selection(&ROWS, &at_4, 1, false);
    assert_eq!(move_selection(&ROWS, &at_5, 1, false).keys, ["f"]);
    assert_eq!(move_selection(&ROWS, &at_4, -1, false).keys, ["d"]);
}

#[test]
fn starts_from_the_first_row_when_nothing_is_selected() {
    assert_eq!(move_selection(&ROWS, &none(), 1, false).keys, ["a"]);
}

#[test]
fn extends_from_the_anchor_with_shift() {
    let at_2 = click(&none(), 2);
    let down_1 = move_selection(&ROWS, &at_2, 1, true);
    let down_2 = move_selection(&ROWS, &down_1, 1, true);
    assert_eq!(down_2.keys, ["c", "d", "e"]);
    assert_eq!(move_selection(&ROWS, &down_2, -3, true).keys, ["b", "c"]);
}

#[test]
fn moves_from_the_extended_end_of_a_range_without_shift() {
    let at_1 = click(&none(), 1);
    let range = move_selection(&ROWS, &move_selection(&ROWS, &at_1, 1, true), 1, true);
    assert_eq!(
        move_selection(&ROWS, &range, -1, false),
        selection(&["c"], 2, 2)
    );
}

#[test]
fn jumps_to_the_first_and_last_row() {
    let at_3 = click(&none(), 3);
    assert_eq!(move_selection(&ROWS, &at_3, isize::MIN, false).keys, ["a"]);
    assert_eq!(move_selection(&ROWS, &at_3, isize::MAX, false).keys, ["f"]);
}

#[test]
fn selects_every_row_in_order() {
    assert_eq!(select_all(&ROWS).keys, ROWS);
}
