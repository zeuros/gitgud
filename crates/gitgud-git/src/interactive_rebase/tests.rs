use super::*;
use crate::status::test_repo::TestRepo;

fn entry(sha: &str, action: RebaseAction) -> RebaseEntry {
    RebaseEntry {
        sha: sha.into(),
        author: "me".into(),
        message: sha.into(),
        action,
    }
}

#[test]
fn parses_the_log_keeping_multi_line_messages() {
    let entries =
        parse_rebase_log("bbb\x1fAda\x1fSecond\n\nWith a body\n\x1e\naaa\x1fBob\x1fFirst\n\x1e\n");
    assert_eq!(
        entries,
        vec![
            RebaseEntry {
                sha: "bbb".into(),
                author: "Ada".into(),
                message: "Second\n\nWith a body".into(),
                action: RebaseAction::Pick,
            },
            RebaseEntry {
                sha: "aaa".into(),
                author: "Bob".into(),
                message: "First".into(),
                action: RebaseAction::Pick,
            },
        ]
    );
}

#[test]
fn writes_the_todo_oldest_first() {
    let entries = [
        entry("c", RebaseAction::Fixup),
        entry("b", RebaseAction::Drop),
        entry("a", RebaseAction::Pick),
    ];
    assert_eq!(
        build_rebase_todo(&entries, Path::new("/repo/.git")),
        ["pick a", "drop b", "fixup c"]
    );
}

#[test]
fn rewords_by_amending_from_a_message_file() {
    let entries = [
        entry("b", RebaseAction::Reword),
        entry("a", RebaseAction::Pick),
    ];
    assert_eq!(
        build_rebase_todo(&entries, Path::new("/repo/.git")),
        [
            "pick a",
            "pick b",
            "exec git commit --amend -F '/repo/.git/gitgud-reword-b' && rm '/repo/.git/gitgud-reword-b'",
        ]
    );
}

#[test]
fn refuses_to_squash_the_oldest_kept_commit() {
    use RebaseAction::*;
    assert!(invalid_rebase_reason(&[entry("b", Pick), entry("a", Squash)]).is_some());
    assert!(
        invalid_rebase_reason(&[entry("c", Pick), entry("b", Fixup), entry("a", Drop)]).is_some()
    );
    assert!(invalid_rebase_reason(&[entry("b", Squash), entry("a", Pick)]).is_none());
    assert!(invalid_rebase_reason(&[entry("a", Drop)]).is_none());
}

#[test]
fn refuses_an_empty_reworded_message() {
    let mut reworded = entry("a", RebaseAction::Reword);
    reworded.message = " ".into();
    assert!(invalid_rebase_reason(&[reworded]).is_some());
}

#[test]
fn summary_is_the_first_line() {
    assert_eq!(summary("Title\n\nBody"), "Title");
}

#[test]
fn offers_the_real_commits_above_the_base() {
    let repo = TestRepo::new();
    let base = repo.head();
    repo.commit("b", "b", "add b\n\nbody");
    repo.commit("c", "c", "add c");

    let (entries, merges_count) = rebase_entries(&repo.git(), Some(&base)).unwrap();

    let messages: Vec<&str> = entries.iter().map(|entry| entry.message.as_str()).collect();
    assert_eq!(messages, ["add c", "add b\n\nbody"]);
    assert_eq!(entries[0].author, "Solaire");
    assert_eq!(merges_count, 0);
    assert_eq!(rebase_entries(&repo.git(), None).unwrap().0.len(), 3);
}
