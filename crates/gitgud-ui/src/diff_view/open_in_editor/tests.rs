use gitgud_git::commit::CommittedFileChange;

use super::*;

fn committed(path: &str, status: FileStatus) -> SelectedFile {
    SelectedFile::Committed(CommittedFileChange {
        path: path.into(),
        status,
        commitish: "abc".into(),
        base_commitish: None,
    })
}

#[test]
fn the_old_side_of_a_rename_opens_its_old_path() {
    let renamed = committed(
        "new.rs",
        FileStatus::Renamed {
            old_path: "old.rs".into(),
        },
    );
    assert_eq!(side_path(&renamed, Side::Old), "old.rs");
    assert_eq!(side_path(&renamed, Side::New), "new.rs");
    let modified = committed("a.rs", FileStatus::Modified);
    assert_eq!(side_path(&modified, Side::Old), "a.rs");
}
