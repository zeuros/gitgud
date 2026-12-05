//! A file's two versions and the lines that changed between them.

use crate::{Git, Result};

/// One side of a diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffSide {
    /// A git revision; `""` is the index.
    Revision(String),
    WorkingTree,
}

/// Which versions of a file a diff compares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffSides {
    pub before: DiffSide,
    pub after: DiffSide,
}

/// A block of changed lines, 1-based and inclusive. An end of 0 means no lines on that side:
/// the start is then the line after which the other side's lines go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineChange {
    pub original_start: usize,
    pub original_end: usize,
    pub modified_start: usize,
    pub modified_end: usize,
}

/// A file's two versions, split into lines (without their `\n`), and their changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextDiff {
    pub original: Vec<String>,
    pub modified: Vec<String>,
    pub changes: Vec<LineChange>,
}

/// What a diff shows instead of text.
#[derive(Clone, Debug, PartialEq)]
pub enum FileDiff {
    Text(TextDiff),
    Binary { before_size: u64, after_size: u64 },
    Image { before: Vec<u8>, after: Vec<u8> },
    TooLarge { size: u64 },
}

/// The changed blocks between two texts.
pub fn line_changes(original: &[String], modified: &[String]) -> Vec<LineChange> {
    let _ = (original, modified);
    Vec::new()
}

/// The file's bytes on one side; empty when the file doesn't exist there.
pub fn read_side(git: &Git, path: &str, side: &DiffSide) -> Result<Vec<u8>> {
    let _ = (git, path, side);
    Ok(Vec::new())
}

/// Reads both sides and diffs them.
pub fn file_diff(git: &Git, path: &str, sides: &DiffSides) -> Result<FileDiff> {
    let _ = (git, path, sides);
    Ok(FileDiff::Text(TextDiff::default()))
}
