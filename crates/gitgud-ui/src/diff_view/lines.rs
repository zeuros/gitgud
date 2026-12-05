//! The text diff's lines as drawn: tabs expanded, word highlights, and the rows of each view.

use std::collections::HashSet;
use std::ops::{Range, RangeInclusive};

use gitgud_core::repos::DiffView;
use gitgud_git::diff::{LineChange, TextDiff};

use super::hunk_actions::{DiffEditorSide, LineSelection};

const TAB_WIDTH: usize = 4;
/// Unchanged lines the hunk view keeps around each change.
const CONTEXT_LINES: usize = 3;
/// The hunk view shows runs of unchanged lines shorter than this: folding them would hide almost nothing.
const MIN_FOLDED_LINES: usize = 5;
/// Changes longer than this get no word highlights: diffing their words costs more than it shows.
const MAX_WORD_DIFF_LINES: usize = 500;
/// Lines with more tokens than this get no word highlights.
const MAX_WORD_DIFF_TOKENS: usize = 400;

/// A line as drawn, in a monospace font: one column per char.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayLine {
    pub text: String,
    pub columns: usize,
    /// The columns of the words that changed from the paired line on the other side.
    pub word_highlights: Vec<Range<usize>>,
}

/// Both sides' lines as drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayText {
    pub original: Vec<DisplayLine>,
    pub modified: Vec<DisplayLine>,
    pub max_columns: usize,
}

/// A row of the diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A line of either side or both, 0-based; `change` is its index in `diff.changes`.
    Lines {
        original: Option<usize>,
        modified: Option<usize>,
        change: Option<usize>,
    },
    /// Unchanged lines the hunk view hides, starting at these 0-based lines.
    Folded {
        original: usize,
        modified: usize,
        count: usize,
    },
    /// Above each change in the hunk view, for its buttons.
    ChangeHeader(usize),
}

impl Row {
    /// The 0-based line the row shows on `side`.
    pub fn line(&self, side: DiffEditorSide) -> Option<usize> {
        match (self, side) {
            (Row::Lines { original, .. }, DiffEditorSide::Original) => *original,
            (Row::Lines { modified, .. }, DiffEditorSide::Modified) => *modified,
            _ => None,
        }
    }

    pub fn change(&self) -> Option<usize> {
        match self {
            Row::Lines { change, .. } => *change,
            Row::ChangeHeader(change) => Some(*change),
            Row::Folded { .. } => None,
        }
    }
}

/// The 0-based lines a change spans on its original side.
pub fn original_lines(change: &LineChange) -> Range<usize> {
    side_lines(change.original_start, change.original_end)
}

/// The 0-based lines a change spans on its modified side.
pub fn modified_lines(change: &LineChange) -> Range<usize> {
    side_lines(change.modified_start, change.modified_end)
}

fn side_lines(start: usize, end: usize) -> Range<usize> {
    if end == 0 {
        start..start
    } else {
        start.saturating_sub(1)..end
    }
}

/// The lines as drawn, with the words that changed in each pair of changed lines.
pub fn display_text(diff: &TextDiff) -> DisplayText {
    let mut original: Vec<DisplayLine> = diff
        .original
        .iter()
        .map(|line| display_line(line))
        .collect();
    let mut modified: Vec<DisplayLine> = diff
        .modified
        .iter()
        .map(|line| display_line(line))
        .collect();
    for change in &diff.changes {
        let original_range = original_lines(change);
        let modified_range = modified_lines(change);
        if original_range.len().max(modified_range.len()) > MAX_WORD_DIFF_LINES {
            continue;
        }
        for (original_index, modified_index) in original_range.zip(modified_range) {
            let (Some(original_line), Some(modified_line)) = (
                original.get_mut(original_index),
                modified.get_mut(modified_index),
            ) else {
                continue;
            };
            let (original_words, modified_words) =
                changed_words(&original_line.text, &modified_line.text);
            original_line.word_highlights = original_words;
            modified_line.word_highlights = modified_words;
        }
    }
    let max_columns = original
        .iter()
        .chain(&modified)
        .map(|line| line.columns)
        .max()
        .unwrap_or(0);
    DisplayText {
        original,
        modified,
        max_columns,
    }
}

/// Tabs expanded to the next tab stop; a carriage return shown as `␍`.
fn display_line(line: &str) -> DisplayLine {
    let mut text = String::with_capacity(line.len());
    let mut columns = 0;
    for char in line.chars() {
        match char {
            '\t' => {
                let spaces = TAB_WIDTH - columns % TAB_WIDTH;
                text.extend(std::iter::repeat_n(' ', spaces));
                columns += spaces;
            }
            '\r' => {
                text.push('␍');
                columns += 1;
            }
            _ => {
                text.push(char);
                columns += 1;
            }
        }
    }
    DisplayLine {
        text,
        columns,
        word_highlights: Vec::new(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Word,
    Space,
    Other,
}

fn char_class(char: char) -> CharClass {
    if char.is_alphanumeric() || char == '_' {
        CharClass::Word
    } else if char.is_whitespace() {
        CharClass::Space
    } else {
        CharClass::Other
    }
}

/// Runs of word chars, runs of spaces, and each other char, as column ranges.
fn tokens(chars: &[char]) -> Vec<Range<usize>> {
    let mut tokens: Vec<Range<usize>> = Vec::new();
    for (column, &char) in chars.iter().enumerate() {
        let class = char_class(char);
        match tokens.last_mut() {
            Some(last) if class != CharClass::Other && char_class(chars[last.start]) == class => {
                last.end = column + 1;
            }
            _ => tokens.push(column..column + 1),
        }
    }
    tokens
}

/// The columns of the tokens each line has and the other lacks, adjacent ones merged.
fn changed_words(original: &str, modified: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let original_chars: Vec<char> = original.chars().collect();
    let modified_chars: Vec<char> = modified.chars().collect();
    let original_tokens = tokens(&original_chars);
    let modified_tokens = tokens(&modified_chars);
    if original_tokens.len() > MAX_WORD_DIFF_TOKENS || modified_tokens.len() > MAX_WORD_DIFF_TOKENS
    {
        return (Vec::new(), Vec::new());
    }

    let original_words: Vec<&[char]> = original_tokens
        .iter()
        .map(|token| &original_chars[token.clone()])
        .collect();
    let modified_words: Vec<&[char]> = modified_tokens
        .iter()
        .map(|token| &modified_chars[token.clone()])
        .collect();
    let (original_matched, modified_matched) = common_subsequence(&original_words, &modified_words);
    (
        unmatched_columns(&original_tokens, &original_matched),
        unmatched_columns(&modified_tokens, &modified_matched),
    )
}

/// Which items of each list belong to their longest common subsequence.
fn common_subsequence<T: PartialEq>(original: &[T], modified: &[T]) -> (Vec<bool>, Vec<bool>) {
    let width = modified.len() + 1;
    // lengths[i * width + j]: the longest common subsequence of original[i..] and modified[j..].
    let mut lengths = vec![0u32; (original.len() + 1) * width];
    for i in (0..original.len()).rev() {
        for j in (0..modified.len()).rev() {
            lengths[i * width + j] = if original[i] == modified[j] {
                lengths[(i + 1) * width + j + 1] + 1
            } else {
                lengths[(i + 1) * width + j].max(lengths[i * width + j + 1])
            };
        }
    }

    let mut original_matched = vec![false; original.len()];
    let mut modified_matched = vec![false; modified.len()];
    let (mut i, mut j) = (0, 0);
    while i < original.len() && j < modified.len() {
        if original[i] == modified[j] {
            original_matched[i] = true;
            modified_matched[j] = true;
            i += 1;
            j += 1;
        } else if lengths[(i + 1) * width + j] >= lengths[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    (original_matched, modified_matched)
}

fn unmatched_columns(tokens: &[Range<usize>], matched: &[bool]) -> Vec<Range<usize>> {
    let mut columns: Vec<Range<usize>> = Vec::new();
    for (token, _) in tokens.iter().zip(matched).filter(|(_, matched)| !**matched) {
        match columns.last_mut() {
            Some(last) if last.end == token.start => last.end = token.end,
            _ => columns.push(token.clone()),
        }
    }
    columns
}

/// The rows of `view`: side by side in the split view, removed lines above added ones otherwise.
/// The hunk view folds unchanged lines away from changes, except the folds in `expanded_folds`
/// (keyed by their first original line).
pub fn rows(diff: &TextDiff, view: DiffView, expanded_folds: &HashSet<usize>) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut original, mut modified) = (0, 0);
    for (index, change) in diff.changes.iter().enumerate() {
        let original_range = original_lines(change);
        let modified_range = modified_lines(change);
        let count = original_range
            .start
            .saturating_sub(original)
            .max(modified_range.start.saturating_sub(modified));
        let context = Context {
            after_change: index > 0,
            before_change: true,
        };
        push_unchanged(
            &mut rows,
            diff,
            view,
            expanded_folds,
            (original, modified),
            count,
            context,
        );

        if view == DiffView::Hunk {
            rows.push(Row::ChangeHeader(index));
        }
        let change_index = Some(index);
        if view == DiffView::Split {
            for offset in 0..original_range.len().max(modified_range.len()) {
                rows.push(Row::Lines {
                    original: (offset < original_range.len())
                        .then_some(original_range.start + offset),
                    modified: (offset < modified_range.len())
                        .then_some(modified_range.start + offset),
                    change: change_index,
                });
            }
        } else {
            rows.extend(original_range.clone().map(|line| Row::Lines {
                original: Some(line),
                modified: None,
                change: change_index,
            }));
            rows.extend(modified_range.clone().map(|line| Row::Lines {
                original: None,
                modified: Some(line),
                change: change_index,
            }));
        }
        original = original_range.end;
        modified = modified_range.end;
    }

    let count = diff
        .original
        .len()
        .saturating_sub(original)
        .max(diff.modified.len().saturating_sub(modified));
    let context = Context {
        after_change: !diff.changes.is_empty(),
        before_change: false,
    };
    push_unchanged(
        &mut rows,
        diff,
        view,
        expanded_folds,
        (original, modified),
        count,
        context,
    );
    rows
}

/// Which changes a run of unchanged lines touches, each keeping its context lines.
#[derive(Clone, Copy)]
struct Context {
    after_change: bool,
    before_change: bool,
}

fn push_unchanged(
    rows: &mut Vec<Row>,
    diff: &TextDiff,
    view: DiffView,
    expanded_folds: &HashSet<usize>,
    (original, modified): (usize, usize),
    count: usize,
    context: Context,
) {
    let line_row = |offset: usize| {
        let original_line = original + offset;
        let modified_line = modified + offset;
        Row::Lines {
            original: (original_line < diff.original.len()).then_some(original_line),
            modified: (modified_line < diff.modified.len()).then_some(modified_line),
            change: None,
        }
    };
    let leading = if context.after_change {
        CONTEXT_LINES
    } else {
        0
    };
    let trailing = if context.before_change {
        CONTEXT_LINES
    } else {
        0
    };
    let folded = count.saturating_sub(leading + trailing);
    let fold_start = leading.min(count);
    if view != DiffView::Hunk
        || folded < MIN_FOLDED_LINES
        || expanded_folds.contains(&(original + fold_start))
    {
        rows.extend((0..count).map(line_row));
        return;
    }

    rows.extend((0..fold_start).map(line_row));
    rows.push(Row::Folded {
        original: original + fold_start,
        modified: modified + fold_start,
        count: folded,
    });
    rows.extend((fold_start + folded..count).map(line_row));
}

/// The lines of `side` shown by `selected_rows`, 1-based; `None` when they show none.
pub fn selected_lines(
    rows: &[Row],
    side: DiffEditorSide,
    selected_rows: RangeInclusive<usize>,
) -> Option<LineSelection> {
    let mut lines = rows
        .get(selected_rows)?
        .iter()
        .filter_map(|row| row.line(side));
    let first = lines.next()?;
    let last = lines.next_back().unwrap_or(first);
    Some(LineSelection {
        side,
        start: first.min(last) + 1,
        end: first.max(last) + 1,
    })
}

#[cfg(test)]
mod tests {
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
}
