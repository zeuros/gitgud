//! Multiple row selection, as file managers do: click selects a row, Ctrl+click toggles one, Shift+click selects from
//! the anchor (the last row clicked without Shift) to the clicked row. Rows are identified by key, in row order.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowSelection {
    /// In the order they were selected.
    pub keys: Vec<String>,
    /// The row Shift ranges start from.
    pub anchor: Option<usize>,
    /// The other end of the last Shift range, replaced by the next Shift+click.
    pub range_end: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectModifiers {
    pub ctrl: bool,
    pub shift: bool,
}

fn range_keys(row_keys: &[&str], a: usize, b: usize) -> Vec<String> {
    row_keys[a.min(b)..=a.max(b)]
        .iter()
        .map(|key| key.to_string())
        .collect()
}

pub fn select_row(
    row_keys: &[&str],
    selection: &RowSelection,
    index: usize,
    modifiers: SelectModifiers,
) -> RowSelection {
    let Some(&key) = row_keys.get(index) else {
        return selection.clone();
    };

    if let (true, Some(anchor)) = (modifiers.shift, selection.anchor) {
        let anchor = anchor.min(row_keys.len() - 1);
        let range_end = selection
            .range_end
            .unwrap_or(anchor)
            .min(row_keys.len() - 1);
        // The previous range gives way to the new one; rows toggled with Ctrl stay selected
        let previous_range = range_keys(row_keys, anchor, range_end);
        let mut keys: Vec<String> = selection
            .keys
            .iter()
            .filter(|key| !previous_range.contains(key))
            .cloned()
            .collect();
        let range: Vec<String> = range_keys(row_keys, anchor, index)
            .into_iter()
            .filter(|key| !keys.contains(key))
            .collect();
        keys.extend(range);
        return RowSelection {
            keys,
            anchor: Some(anchor),
            range_end: Some(index),
        };
    }

    let keys = if modifiers.ctrl {
        if selection.keys.iter().any(|selected| selected == key) {
            selection
                .keys
                .iter()
                .filter(|selected| *selected != key)
                .cloned()
                .collect()
        } else {
            let mut keys = selection.keys.clone();
            keys.push(key.to_string());
            keys
        }
    } else {
        vec![key.to_string()]
    };
    RowSelection {
        keys,
        anchor: Some(index),
        range_end: Some(index),
    }
}

/// Up / down: moves from the last moved end of the selection by `delta` rows, extending it from the anchor with Shift.
pub fn move_selection(
    row_keys: &[&str],
    selection: &RowSelection,
    delta: isize,
    shift: bool,
) -> RowSelection {
    if row_keys.is_empty() {
        return selection.clone();
    }
    let from = selection
        .range_end
        .or(selection.anchor)
        .map_or(-1, |row| row as isize);
    let index = from
        .saturating_add(delta)
        .clamp(0, row_keys.len() as isize - 1) as usize;
    let modifiers = SelectModifiers {
        ctrl: false,
        shift: shift && selection.anchor.is_some(),
    };
    select_row(row_keys, selection, index, modifiers)
}

pub fn select_all(row_keys: &[&str]) -> RowSelection {
    RowSelection {
        keys: row_keys.iter().map(|key| key.to_string()).collect(),
        anchor: Some(0),
        range_end: Some(row_keys.len().saturating_sub(1)),
    }
}

#[cfg(test)]
mod tests {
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
}
