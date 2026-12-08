use super::*;
use crate::test_repo::TestRepo;

fn head_to_working_tree() -> DiffSides {
    DiffSides {
        before: DiffSide::Revision("HEAD".into()),
        after: DiffSide::WorkingTree,
    }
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
fn a_text_file_reads_both_texts() {
    let repo = TestRepo::new();
    repo.commit("f.txt", "a\r\nb\r\n", "add f");
    repo.write("f.txt", "a\r\nB\r\nc\r\n");

    let diff = file_diff(&repo.git(), "f.txt", &head_to_working_tree()).unwrap();
    assert_eq!(
        diff,
        FileDiff::Text {
            before: "a\r\nb\r\n".into(),
            after: "a\r\nB\r\nc\r\n".into(),
        }
    );
}

#[test]
fn a_new_file_diffs_against_nothing() {
    let repo = TestRepo::new();
    repo.write("new.txt", "x\n");
    let diff = file_diff(&repo.git(), "new.txt", &head_to_working_tree()).unwrap();
    assert_eq!(
        diff,
        FileDiff::Text {
            before: String::new(),
            after: "x\n".into(),
        }
    );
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

const LFS_OID: &str = "4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393";

fn commit_lfs_pointer(repo: &TestRepo, path: &str, size: u64) {
    let pointer =
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{LFS_OID}\nsize {size}\n");
    repo.commit(path, &pointer, "add lfs pointer");
}

fn head_parent_to_head() -> DiffSides {
    DiffSides {
        before: DiffSide::Revision("HEAD~1".into()),
        after: DiffSide::Revision("HEAD".into()),
    }
}

#[test]
fn an_lfs_pointer_reads_its_object_from_the_local_store() {
    let repo = TestRepo::new();
    let png = b"\x89PNG\r\n\x1a\n not really";
    commit_lfs_pointer(&repo, "a.png", png.len() as u64);
    let git = repo.git();
    let pointer =
        lfs::parse_pointer(&read_side(&git, "a.png", &DiffSide::Revision("HEAD".into())).unwrap())
            .unwrap();
    let object = lfs::object_path(&git, &pointer).unwrap();
    std::fs::create_dir_all(object.parent().unwrap()).unwrap();
    std::fs::write(&object, png).unwrap();

    let diff = file_diff(&git, "a.png", &head_parent_to_head()).unwrap();
    assert_eq!(
        diff,
        FileDiff::Image {
            before: Vec::new(),
            after: png.to_vec(),
        }
    );
}

#[test]
fn an_lfs_object_not_downloaded_is_reported_with_its_size() {
    let repo = TestRepo::new();
    commit_lfs_pointer(&repo, "a.png", 12345);
    let diff = file_diff(&repo.git(), "a.png", &head_parent_to_head()).unwrap();
    assert_eq!(diff, FileDiff::LfsMissing { size: 12345 });
}

#[test]
fn an_lfs_object_over_the_limit_is_too_large_without_reading_it() {
    let repo = TestRepo::new();
    let size = MAX_IMAGE_BYTES + 1;
    commit_lfs_pointer(&repo, "a.png", size);
    let diff = file_diff(&repo.git(), "a.png", &head_parent_to_head()).unwrap();
    assert_eq!(diff, FileDiff::TooLarge { size });
}
