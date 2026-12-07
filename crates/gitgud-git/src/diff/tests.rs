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
