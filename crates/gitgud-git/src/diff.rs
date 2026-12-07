//! A file's two versions, read for the diff view.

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

/// A file's two versions, as text when they are.
#[derive(Clone, Debug, PartialEq)]
pub enum FileDiff {
    Text { before: String, after: String },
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

/// Reads both sides, as text unless they are an image, binary or too large.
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

    Ok(FileDiff::Text {
        before: String::from_utf8_lossy(&before).into_owned(),
        after: String::from_utf8_lossy(&after).into_owned(),
    })
}

#[cfg(test)]
mod tests;
