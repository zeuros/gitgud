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
mod tests;
