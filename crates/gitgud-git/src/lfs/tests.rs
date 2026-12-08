use super::*;
use crate::test_repo::TestRepo;

const OID: &str = "4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393";

fn pointer_text(oid: &str, size: u64) -> String {
    format!("{VERSION_LINE}\noid sha256:{oid}\nsize {size}\n")
}

#[test]
fn a_pointer_file_gives_its_oid_and_size() {
    assert_eq!(
        parse_pointer(pointer_text(OID, 12345).as_bytes()),
        Some(LfsPointer {
            oid: OID.into(),
            size: 12345,
        })
    );
}

#[test]
fn other_content_is_not_a_pointer() {
    let wrong_version = pointer_text(OID, 1).replace("spec/v1", "spec/v2");
    let bad_oid = pointer_text("xyz", 1);
    let no_size = format!("{VERSION_LINE}\noid sha256:{OID}\n");
    let too_long = format!("{}{}", pointer_text(OID, 1), "x".repeat(1024));
    for text in [&wrong_version, &bad_oid, &no_size, &too_long, "hello\n"] {
        assert_eq!(parse_pointer(text.as_bytes()), None, "{text:?}");
    }
    assert_eq!(parse_pointer(&[0xff, 0xfe]), None);
}

#[test]
fn objects_live_under_the_common_dir_by_oid_prefix() {
    let repo = TestRepo::new();
    let git = repo.git();
    let pointer = parse_pointer(pointer_text(OID, 3).as_bytes()).unwrap();
    let path = object_path(&git, &pointer).unwrap();
    let expected = git
        .git_dirs()
        .unwrap()
        .common_dir
        .join("lfs/objects/4d/7a")
        .join(OID);
    assert_eq!(path, expected);

    assert_eq!(read_object(&git, &pointer).unwrap(), None);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"abc").unwrap();
    assert_eq!(read_object(&git, &pointer).unwrap(), Some(b"abc".to_vec()));
}
