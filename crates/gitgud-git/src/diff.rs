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
mod tests {
    use super::*;
    use crate::status::test_repo::TestRepo;

    fn lines(text: &str) -> Vec<String> {
        split_lines(text.as_bytes())
    }

    fn change(original: (usize, usize), modified: (usize, usize)) -> LineChange {
        LineChange {
            original_start: original.0,
            original_end: original.1,
            modified_start: modified.0,
            modified_end: modified.1,
        }
    }

    fn head_to_working_tree() -> DiffSides {
        DiffSides {
            before: DiffSide::Revision("HEAD".into()),
            after: DiffSide::WorkingTree,
        }
    }

    #[test]
    fn identical_texts_have_no_changes() {
        assert!(line_changes(&lines("a\nb\n"), &lines("a\nb\n")).is_empty());
        assert!(line_changes(&[], &[]).is_empty());
    }

    #[test]
    fn an_insertion_has_no_original_lines() {
        let changes = line_changes(&lines("a\nc\n"), &lines("a\nb\nc\n"));
        assert_eq!(changes, [change((1, 0), (2, 2))]);
    }

    #[test]
    fn a_deletion_has_no_modified_lines() {
        let changes = line_changes(&lines("a\nb\nc\n"), &lines("a\nc\n"));
        assert_eq!(changes, [change((2, 2), (1, 0))]);
    }

    #[test]
    fn a_replacement_covers_both_sides() {
        let changes = line_changes(&lines("a\nb\nc\nd\n"), &lines("a\nX\nY\nd\n"));
        assert_eq!(changes, [change((2, 3), (2, 3))]);
    }

    #[test]
    fn separate_blocks_stay_separate() {
        let changes = line_changes(&lines("a\nb\nc\nd\ne\n"), &lines("a\nB\nc\nd\ne\nf\n"));
        assert_eq!(changes, [change((2, 2), (2, 2)), change((5, 0), (6, 6))]);
    }

    #[test]
    fn everything_is_added_to_an_empty_file() {
        let changes = line_changes(&[], &lines("a\nb\n"));
        assert_eq!(changes, [change((0, 0), (1, 2))]);
    }

    #[test]
    fn lines_keep_their_carriage_return() {
        assert_eq!(lines("a\r\nb\r\n"), ["a\r", "b\r"]);
        assert_eq!(lines("a\nb"), ["a", "b"]);
        assert!(lines("").is_empty());
        assert_eq!(lines("\n"), [""]);
        let changes = line_changes(&lines("a\r\n"), &lines("a\n"));
        assert_eq!(changes, [change((1, 1), (1, 1))]);
    }

    #[test]
    fn sides_read_from_revisions_the_index_and_the_working_tree() {
        let repo = TestRepo::new();
        repo.commit("f.txt", "one\n", "add f");
        repo.write("f.txt", "two\n");
        repo.run(&["add", "f.txt"]);
        repo.write("f.txt", "three\n");
        let git = repo.git();
        let read = |side| read_side(&git, "f.txt", &side).unwrap();

        assert_eq!(read(DiffSide::Revision("HEAD".into())), b"one\n");
        assert_eq!(read(DiffSide::Revision(String::new())), b"two\n");
        assert_eq!(read(DiffSide::WorkingTree), b"three\n");
        let head = DiffSide::Revision("HEAD".into());
        assert!(read_side(&git, "nope", &head).unwrap().is_empty());
        assert!(
            read_side(&git, "nope", &DiffSide::WorkingTree)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_text_file_diffs_into_lines_and_changes() {
        let repo = TestRepo::new();
        repo.commit("f.txt", "a\r\nb\r\n", "add f");
        repo.write("f.txt", "a\r\nB\r\nc\r\n");

        let diff = file_diff(&repo.git(), "f.txt", &head_to_working_tree()).unwrap();
        assert_eq!(
            diff,
            FileDiff::Text(TextDiff {
                original: vec!["a\r".into(), "b\r".into()],
                modified: vec!["a\r".into(), "B\r".into(), "c\r".into()],
                changes: vec![change((2, 2), (2, 3))],
            })
        );
    }

    #[test]
    fn a_new_file_diffs_against_nothing() {
        let repo = TestRepo::new();
        repo.write("new.txt", "x\n");
        let diff = file_diff(&repo.git(), "new.txt", &head_to_working_tree()).unwrap();
        let FileDiff::Text(diff) = diff else {
            panic!("expected a text diff");
        };
        assert!(diff.original.is_empty());
        assert_eq!(diff.changes, [change((0, 0), (1, 1))]);
    }

    #[test]
    fn a_nul_in_the_first_bytes_makes_it_binary() {
        let repo = TestRepo::new();
        std::fs::write(repo.path.join("b.dat"), b"ab\0cd").unwrap();
        repo.run(&["add", "b.dat"]);
        repo.run(&["commit", "-q", "-m", "bin"]);
        std::fs::write(repo.path.join("b.dat"), b"ab\0cdef").unwrap();

        let diff = file_diff(&repo.git(), "b.dat", &head_to_working_tree()).unwrap();
        assert_eq!(
            diff,
            FileDiff::Binary {
                before_size: 5,
                after_size: 7
            }
        );
    }

    #[test]
    fn a_nul_past_the_sniffed_bytes_stays_text() {
        let mut bytes = vec![b'a'; BINARY_SNIFF_BYTES];
        bytes.push(0);
        assert!(!is_binary(&bytes));
        bytes[BINARY_SNIFF_BYTES - 1] = 0;
        assert!(is_binary(&bytes));
    }

    #[test]
    fn raster_images_return_their_bytes() {
        let repo = TestRepo::new();
        std::fs::write(repo.path.join("p.PNG"), [1u8, 0, 2]).unwrap();
        repo.run(&["add", "p.PNG"]);
        repo.run(&["commit", "-q", "-m", "png"]);
        std::fs::write(repo.path.join("p.PNG"), [3u8, 0, 4, 5]).unwrap();

        let diff = file_diff(&repo.git(), "p.PNG", &head_to_working_tree()).unwrap();
        assert_eq!(
            diff,
            FileDiff::Image {
                before: vec![1, 0, 2],
                after: vec![3, 0, 4, 5]
            }
        );
        assert!(!is_image("icon.svg"));
        assert!(!is_image("png"));
    }

    #[test]
    fn big_files_are_not_loaded() {
        let repo = TestRepo::new();
        let size = MAX_TEXT_BYTES as usize + 1;
        std::fs::write(repo.path.join("big.txt"), vec![b'x'; size]).unwrap();
        let diff = file_diff(&repo.git(), "big.txt", &head_to_working_tree()).unwrap();
        assert_eq!(diff, FileDiff::TooLarge { size: size as u64 });

        std::fs::write(repo.path.join("ok.png"), vec![b'x'; size]).unwrap();
        let diff = file_diff(&repo.git(), "ok.png", &head_to_working_tree()).unwrap();
        assert!(matches!(diff, FileDiff::Image { .. }));
    }

    #[test]
    fn revision_sizes_come_from_cat_file() {
        let repo = TestRepo::new();
        let size = MAX_TEXT_BYTES as usize + 1;
        repo.commit("big.txt", &"x".repeat(size), "big");
        let sides = DiffSides {
            before: DiffSide::Revision("HEAD".into()),
            after: DiffSide::Revision("HEAD~1".into()),
        };
        let diff = file_diff(&repo.git(), "big.txt", &sides).unwrap();
        assert_eq!(diff, FileDiff::TooLarge { size: size as u64 });
    }
}
