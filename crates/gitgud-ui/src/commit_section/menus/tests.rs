use super::*;

fn file(path: &str, kind: FileStatusKind) -> WorkingDirectoryFileChange {
    WorkingDirectoryFileChange {
        path: path.into(),
        kind,
        old_path: None,
        staged: false,
        unmerged: None,
    }
}

#[test]
fn discards_from_the_index_and_deletes_the_untracked_files() {
    let modified = file("a.rs", FileStatusKind::Modified);
    let untracked = file("new.rs", FileStatusKind::Untracked);
    assert_eq!(discard_steps(&[&modified]), [["checkout", "--", "a.rs"]]);
    assert_eq!(
        discard_steps(&[
            &untracked,
            &modified,
            &file("b.rs", FileStatusKind::Deleted)
        ]),
        [
            vec!["checkout", "--", "a.rs", "b.rs"],
            vec!["clean", "-f", "--", "new.rs"]
        ]
    );
}

#[test]
fn offers_the_file_its_extension_and_its_folder() {
    assert_eq!(
        ignore_patterns("logs/out.log"),
        [
            ("Ignore this file".to_string(), "/logs/out.log".to_string()),
            ("Ignore all .log files".to_string(), "*.log".to_string()),
            ("Ignore logs/".to_string(), "/logs/".to_string()),
        ]
    );
    assert_eq!(ignore_patterns(".env").len(), 1);
}

#[test]
fn escapes_gitignore_syntax() {
    assert_eq!(escape_ignore_pattern("!a[1]*.txt"), "\\!a\\[1]\\*.txt");
    assert_eq!(escape_ignore_pattern("#notes"), "\\#notes");
    assert_eq!(escape_ignore_pattern("a#b"), "a#b");
}

#[test]
fn appends_the_pattern_on_its_own_line() {
    assert_eq!(with_ignore_pattern("", "/a"), "/a\n");
    assert_eq!(with_ignore_pattern("b\n", "/a"), "b\n/a\n");
    assert_eq!(with_ignore_pattern("b", "/a"), "b\n/a\n");
}

#[test]
fn encodes_file_uris() {
    assert_eq!(
        file_uri(Path::new("/home/me/my file#1.txt")),
        "file:///home/me/my%20file%231.txt"
    );
}
