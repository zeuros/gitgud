//! A file's two versions and the lines that changed between them.

use crate::{Error, Git, Result};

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

const MAX_TEXT_BYTES: u64 = 5 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 50 * 1024 * 1024;
/// Like git, a NUL in the first 8000 bytes means binary.
const BINARY_SNIFF_BYTES: usize = 8000;
/// Raster formats shown as images; svg stays a text diff.
const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "avif"];

/// The changed blocks between two texts.
pub fn line_changes(original: &[String], modified: &[String]) -> Vec<LineChange> {
    similar::capture_diff_slices(similar::Algorithm::Myers, original, modified)
        .into_iter()
        .filter(|op| !matches!(op, similar::DiffOp::Equal { .. }))
        .map(|op| {
            let (original_start, original_end) = block_lines(op.old_range());
            let (modified_start, modified_end) = block_lines(op.new_range());
            LineChange {
                original_start,
                original_end,
                modified_start,
                modified_end,
            }
        })
        .collect()
}

/// A 0-based range as 1-based inclusive bounds; with no lines, the line before it and an end of 0.
fn block_lines(range: std::ops::Range<usize>) -> (usize, usize) {
    if range.is_empty() {
        (range.start, 0)
    } else {
        (range.start + 1, range.end)
    }
}

/// The file's bytes on one side; empty when the file doesn't exist there.
pub fn read_side(git: &Git, path: &str, side: &DiffSide) -> Result<Vec<u8>> {
    match side {
        DiffSide::WorkingTree => match std::fs::read(git.cwd().join(path)) {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        },
        DiffSide::Revision(revision) => {
            match git.run_bytes(&["show", &object_name(revision, path)]) {
                Ok(bytes) => Ok(bytes),
                Err(Error::Git { .. }) => Ok(Vec::new()),
                Err(error) => Err(error),
            }
        }
    }
}

/// `<rev>:<path>`; the index is `:<path>`.
fn object_name(revision: &str, path: &str) -> String {
    format!("{revision}:{path}")
}

/// A side's size in bytes without reading it; 0 when the file doesn't exist there.
fn side_size(git: &Git, path: &str, side: &DiffSide) -> Result<u64> {
    match side {
        DiffSide::WorkingTree => match std::fs::metadata(git.cwd().join(path)) {
            Ok(metadata) => Ok(metadata.len()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(error) => Err(error.into()),
        },
        DiffSide::Revision(revision) => {
            match git.run(&["cat-file", "-s", &object_name(revision, path)]) {
                Ok(output) => Ok(output.trim().parse().unwrap_or(0)),
                Err(Error::Git { .. }) => Ok(0),
                Err(error) => Err(error),
            }
        }
    }
}

fn is_image(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| {
        IMAGE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
    })
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF_BYTES).any(|&byte| byte == 0)
}

/// Lines without their `\n` (a `\r` stays); a final newline doesn't start another line.
fn split_lines(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// Reads both sides and diffs them.
pub fn file_diff(git: &Git, path: &str, sides: &DiffSides) -> Result<FileDiff> {
    let before_size = side_size(git, path, &sides.before)?;
    let after_size = side_size(git, path, &sides.after)?;

    let image = is_image(path);
    let size = before_size.max(after_size);
    if size
        > if image {
            MAX_IMAGE_BYTES
        } else {
            MAX_TEXT_BYTES
        }
    {
        return Ok(FileDiff::TooLarge { size });
    }

    let before = read_side(git, path, &sides.before)?;
    let after = read_side(git, path, &sides.after)?;
    if image {
        return Ok(FileDiff::Image { before, after });
    }
    if is_binary(&before) || is_binary(&after) {
        return Ok(FileDiff::Binary {
            before_size,
            after_size,
        });
    }

    let original = split_lines(&before);
    let modified = split_lines(&after);
    let changes = line_changes(&original, &modified);
    Ok(FileDiff::Text(TextDiff {
        original,
        modified,
        changes,
    }))
}

#[cfg(test)]
mod tests;
