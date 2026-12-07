use super::*;

fn lines(text: &str) -> Vec<String> {
    text.split(' ').map(str::to_string).collect()
}

fn columns(ranges: &[(usize, usize)]) -> Vec<Range<usize>> {
    ranges.iter().map(|&(start, end)| start..end).collect()
}

fn change(original: (usize, usize), modified: (usize, usize)) -> LineChange {
    LineChange {
        original_start: original.0,
        original_end: original.1,
        modified_start: modified.0,
        modified_end: modified.1,
    }
}

fn line(original: Option<usize>, modified: Option<usize>, change: Option<usize>) -> Row {
    Row::Lines {
        original,
        modified,
        change,
    }
}

/// `a b c` → `a B X c`: line 2 replaced by two lines.
fn replaced_line() -> TextDiff {
    TextDiff {
        original: lines("a b c"),
        modified: lines("a B X c"),
        changes: vec![change((2, 2), (2, 3))],
    }
}

#[test]
fn a_change_without_lines_on_one_side_spans_no_line() {
    let inserted = change((1, 0), (2, 3));
    assert_eq!(original_lines(&inserted), 1..1);
    assert_eq!(modified_lines(&inserted), 1..3);
    assert_eq!(original_lines(&change((0, 0), (1, 1))), 0..0);
}

#[test]
fn the_split_view_pairs_removed_and_added_lines() {
    assert_eq!(
        rows(&replaced_line(), DiffView::Split, &HashSet::new()),
        [
            line(Some(0), Some(0), None),
            line(Some(1), Some(1), Some(0)),
            line(None, Some(2), Some(0)),
            line(Some(2), Some(3), None),
        ]
    );
}

#[test]
fn the_inline_view_shows_removed_lines_above_added_ones() {
    assert_eq!(
        rows(&replaced_line(), DiffView::Inline, &HashSet::new()),
        [
            line(Some(0), Some(0), None),
            line(Some(1), None, Some(0)),
            line(None, Some(1), Some(0)),
            line(None, Some(2), Some(0)),
            line(Some(2), Some(3), None),
        ]
    );
}

#[test]
fn the_hunk_view_folds_unchanged_lines_away_from_changes() {
    let unchanged: Vec<String> = (0..20).map(|line| line.to_string()).collect();
    let mut modified = unchanged.clone();
    modified[10] = "ten".to_string();
    let diff = TextDiff {
        original: unchanged,
        modified,
        changes: vec![change((11, 11), (11, 11))],
    };

    let hunk_rows = rows(&diff, DiffView::Hunk, &HashSet::new());
    assert_eq!(
        hunk_rows[0],
        Row::Folded {
            original: 0,
            modified: 0,
            count: 7
        }
    );
    assert_eq!(hunk_rows[1], line(Some(7), Some(7), None));
    assert_eq!(hunk_rows[4], Row::ChangeHeader(0));
    assert_eq!(hunk_rows[5], line(Some(10), None, Some(0)));
    assert_eq!(hunk_rows[9], line(Some(13), Some(13), None));
    assert_eq!(
        hunk_rows[10],
        Row::Folded {
            original: 14,
            modified: 14,
            count: 6
        }
    );
    assert_eq!(hunk_rows.len(), 11);

    let expanded = rows(&diff, DiffView::Hunk, &HashSet::from([0]));
    assert_eq!(expanded[0], line(Some(0), Some(0), None));
    assert_eq!(expanded.len(), 17);
}

#[test]
fn the_hunk_view_keeps_short_runs_of_unchanged_lines() {
    let hunk_rows = rows(&replaced_line(), DiffView::Hunk, &HashSet::new());
    assert!(
        !hunk_rows
            .iter()
            .any(|row| matches!(row, Row::Folded { .. }))
    );
}

#[test]
fn tabs_expand_to_the_next_tab_stop() {
    let line = display_line("a\tb\r");
    assert_eq!(line.text, "a   b␍");
    assert_eq!(line.columns, 6);
}

#[test]
fn highlights_the_words_that_changed() {
    let (original, modified) = changed_words("let x = old_name(1);", "let x = new_name(1, 2);");
    assert_eq!(original, columns(&[(8, 16)]));
    assert_eq!(modified, columns(&[(8, 16), (18, 21)]));
}

#[test]
fn identical_lines_have_no_highlights() {
    assert_eq!(changed_words("same", "same"), (Vec::new(), Vec::new()));
}

#[test]
fn display_text_highlights_paired_lines_only() {
    let text = display_text(&replaced_line());
    assert_eq!(text.original[1].word_highlights, columns(&[(0, 1)]));
    assert_eq!(text.modified[1].word_highlights, columns(&[(0, 1)]));
    assert!(text.modified[2].word_highlights.is_empty());
    assert_eq!(text.max_columns, 1);
}

#[test]
fn selected_lines_are_those_of_the_side_selected() {
    let inline_rows = rows(&replaced_line(), DiffView::Inline, &HashSet::new());
    assert_eq!(
        selected_lines(&inline_rows, DiffEditorSide::Modified, 1..=3),
        Some(LineSelection {
            side: DiffEditorSide::Modified,
            start: 2,
            end: 3
        })
    );
    assert_eq!(
        selected_lines(&inline_rows, DiffEditorSide::Original, 2..=3),
        None
    );
    assert_eq!(
        selected_lines(&inline_rows, DiffEditorSide::Original, 9..=9),
        None
    );
}
