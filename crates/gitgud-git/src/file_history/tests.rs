use super::*;
use crate::test_repo::TestRepo;

#[test]
fn reads_commits_with_the_path_the_file_had_in_each_of_them() {
    let output = "\x1eccc\x1fAda\x1f1767430800\x1fEdit\n\nM\tnew.txt\n\
                  \x1ebbb\x1fBob\x1f1767344400\x1fRename\n\nR100\told.txt\tnew.txt\n\
                  \x1eaaa\x1fBob\x1f1767258000\x1fAdd\n\nA\told.txt\n";

    let history = parse_file_history(output);

    let summaries: Vec<(&str, &str, &str)> = history
        .iter()
        .map(|entry| {
            (
                entry.sha.as_str(),
                entry.summary.as_str(),
                entry.path.as_str(),
            )
        })
        .collect();
    assert_eq!(
        summaries,
        vec![
            ("ccc", "Edit", "new.txt"),
            ("bbb", "Rename", "new.txt"),
            ("aaa", "Add", "old.txt")
        ]
    );
    assert_eq!(
        history[1].status,
        FileStatus::Renamed {
            old_path: "old.txt".into()
        }
    );
    assert_eq!(history[2].status, FileStatus::New);
    assert_eq!(history[0].author, "Ada");
    assert_eq!(history[0].date_seconds, 1767430800);
}

#[test]
fn returns_nothing_for_an_empty_log() {
    assert!(parse_file_history("").is_empty());
}

fn blame_output() -> String {
    let a = "a".repeat(40);
    let b = "b".repeat(40);
    let not_committed = "0".repeat(40);
    [
        format!("{a} 1 1 2"),
        "author Ada".into(),
        "author-mail <ada@x>".into(),
        "author-time 1767225600".into(),
        "author-tz +0000".into(),
        "summary First".into(),
        "filename old.txt".into(),
        "\tline one".into(),
        format!("{a} 2 2"),
        "\t\tindented".into(),
        format!("{b} 3 3 1"),
        "author Bob".into(),
        "author-time 1767312000".into(),
        "summary Second".into(),
        format!("previous {a} old.txt"),
        "filename new.txt".into(),
        "\tline three".into(),
        format!("{not_committed} 4 4 1"),
        "author Not Committed Yet".into(),
        "author-time 1767312000".into(),
        "summary Version of new.txt".into(),
        "filename new.txt".into(),
        "\tauthor of nothing".into(),
        String::new(),
    ]
    .join("\n")
}

#[test]
fn attributes_each_line_to_its_commit() {
    let blame = parse_blame(&blame_output());

    let lines: Vec<(char, &str)> = blame
        .lines
        .iter()
        .map(|line| (line.sha.chars().next().unwrap(), line.text.as_str()))
        .collect();
    assert_eq!(
        lines,
        vec![
            ('a', "line one"),
            ('a', "\tindented"),
            ('b', "line three"),
            ('0', "author of nothing")
        ]
    );
    let a = &blame.commits[&"a".repeat(40)];
    assert_eq!(
        (
            a.author.as_str(),
            a.summary.as_str(),
            a.path.as_str(),
            a.committed
        ),
        ("Ada", "First", "old.txt", true)
    );
    let b = &blame.commits[&"b".repeat(40)];
    assert_eq!(
        (b.author.as_str(), b.summary.as_str(), b.path.as_str()),
        ("Bob", "Second", "new.txt")
    );
    assert_eq!(b.date_seconds, 1767312000);
    assert!(!blame.commits[&"0".repeat(40)].committed);
}

#[test]
fn finds_where_blocks_start() {
    let blame = parse_blame(&blame_output());
    let starts: Vec<bool> = (0..blame.lines.len())
        .map(|index| starts_blame_block(&blame, index))
        .collect();
    assert_eq!(starts, vec![true, false, true, true]);
}

#[test]
fn follows_a_file_across_a_rename_and_blames_it() {
    let repo = TestRepo::empty();
    repo.write("old.txt", "one\ntwo\nthree\nfour\n");
    let add_sha = repo.commit_all_at("Add", "1700000000 +0000");
    repo.run(&["mv", "old.txt", "new.txt"]);
    let rename_sha = repo.commit_all_at("Rename", "1700000100 +0000");
    repo.write("new.txt", "one\ntwo\nthree\nfour\nfive\n");
    let edit_sha = repo.commit_all_at("Edit", "1700000200 +0000");

    let history = file_history(&repo.git(), "new.txt", "HEAD").unwrap();

    let shas: Vec<&str> = history.iter().map(|entry| entry.sha.as_str()).collect();
    assert_eq!(
        shas,
        vec![edit_sha.as_str(), rename_sha.as_str(), add_sha.as_str()]
    );
    assert_eq!(
        history[1].status,
        FileStatus::Renamed {
            old_path: "old.txt".into()
        }
    );
    assert_eq!(history[2].path, "old.txt");
    assert_eq!(history[0].author, "Solaire");
    assert_eq!(history[0].date_seconds, 1700000200);

    repo.write("new.txt", "one\ntwo\nthree\nfour\nfive\nsix\n");
    let blame = blame(&repo.git(), "new.txt", None).unwrap();
    let line_shas: Vec<&str> = blame.lines.iter().map(|line| line.sha.as_str()).collect();
    assert_eq!(line_shas[0], add_sha);
    assert_eq!(line_shas[4], edit_sha);
    assert!(!blame.commits[line_shas[5]].committed);
    assert_eq!(blame.commits[&add_sha].path, "old.txt");

    let at_rename = super::blame(&repo.git(), "new.txt", Some(&rename_sha)).unwrap();
    assert_eq!(at_rename.lines.len(), 4);
    assert!(repo.path.join("new.txt").exists());
}
