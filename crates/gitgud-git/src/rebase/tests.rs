use super::*;
use crate::test_repo::TestRepo;

fn strings(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

// a ← b ← c ← d, and m merges c and x
fn parent_shas_of(sha: &str) -> Option<Vec<String>> {
    let parents: &[&str] = match sha {
        "m" => &["c", "x"],
        "d" => &["c"],
        "c" => &["b"],
        "x" => &["b"],
        "b" => &["a"],
        "a" => &[],
        _ => return None,
    };
    Some(strings(parents))
}

fn chain(shas: &[&str]) -> Option<Vec<String>> {
    squashable_chain(&strings(shas), parent_shas_of)
}

#[test]
fn orders_consecutive_commits_newest_first_whatever_the_selection_order() {
    assert_eq!(chain(&["b", "d", "c"]), Some(strings(&["d", "c", "b"])));
}

#[test]
fn rejects_a_single_commit() {
    assert_eq!(chain(&["d"]), None);
}

#[test]
fn rejects_commits_with_a_gap_between_them() {
    assert_eq!(chain(&["d", "b"]), None);
}

#[test]
fn rejects_merges() {
    assert_eq!(chain(&["m", "c"]), None);
}

#[test]
fn rejects_the_root_commit_there_is_nothing_to_rebase_from() {
    assert_eq!(chain(&["b", "a"]), None);
}

#[test]
fn rejects_commits_that_are_not_loaded() {
    assert_eq!(chain(&["d", "zzz"]), None);
}

const AMEND: &str =
    "exec git commit --amend -F '/repo/.git/COMMIT_EDIT_MSG' && rm '/repo/.git/COMMIT_EDIT_MSG'";

#[test]
fn melds_the_chain_into_its_oldest_commit_then_amends_it_matching_abbreviated_shas() {
    let actions = strings(&[
        "pick bbbbbbb Oldest",
        "pick ccccccc Middle",
        "pick ddddddd Newest",
        "pick eeeeeee After",
    ]);
    let chain = strings(&["ddddddd1", "ccccccc1", "bbbbbbb1"]);
    assert_eq!(
        squash_actions(&actions, Path::new("/repo/.git"), &chain),
        strings(&[
            "pick bbbbbbb Oldest",
            "fixup ccccccc Middle",
            "fixup ddddddd Newest",
            AMEND,
            "pick eeeeeee After",
        ])
    );
}

#[test]
fn writes_the_message_to_the_file_the_amend_reads() {
    let git_dir = tempfile::tempdir().unwrap();
    write_commit_message(git_dir.path(), "Squashed\n\nBody").unwrap();
    let written = std::fs::read_to_string(git_dir.path().join("COMMIT_EDIT_MSG")).unwrap();
    assert_eq!(written, "Squashed\n\nBody");
}

#[test]
fn ignores_a_commit_whose_message_mentions_a_squashed_sha() {
    let actions = strings(&["pick ccccccc Old", "pick eeeeeee revert ddddddd"]);
    let chain = strings(&["ddddddd1", "ccccccc1"]);
    assert_eq!(
        squash_actions(&actions, Path::new("/repo/.git"), &chain),
        actions
    );
}

#[test]
fn swaps_the_lines_picking_two_commits() {
    let actions = strings(&["pick aaaaaaa A", "pick bbbbbbb B", "pick ccccccc C"]);
    assert_eq!(
        swap_actions(&actions, "ccccccc123", "aaaaaaa123"),
        strings(&["pick ccccccc C", "pick bbbbbbb B", "pick aaaaaaa A"])
    );
    assert_eq!(swap_actions(&actions, "ccccccc123", "ddddddd123"), actions);
}

#[test]
fn rewords_by_amending_after_the_picked_commit() {
    let actions = strings(&["pick aaaaaaa First", "pick bbbbbbb Second"]);
    assert_eq!(
        reword_commit_actions(&actions, Path::new("/repo/.git"), "aaaaaaa123"),
        strings(&["pick aaaaaaa First", AMEND, "pick bbbbbbb Second"])
    );
}

#[test]
fn parses_a_todo_file_without_its_comments() {
    assert_eq!(
        parse_rebase_todo("pick a one\npick b two\n\n# Rebase a..b\n# Commands:\n"),
        strings(&["pick a one", "pick b two", ""])
    );
}

/// Does what GitGud's sequence editor does with the todo file.
#[cfg(unix)]
fn sequence_editor_script(dir: &Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("sequence-editor");
    std::fs::write(
        &script,
        "#!/bin/sh\n\
         if [ -n \"$GITGUD_COPY_REBASE_TODO_TO\" ]; then cp \"$1\" \"$GITGUD_COPY_REBASE_TODO_TO\"; exit 1; fi\n\
         mv \"$GITGUD_MOVE_REBASE_TODO_FROM\" \"$1\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script.to_string_lossy().into_owned()
}

#[cfg(unix)]
#[test]
fn squashes_a_real_chain_through_the_sequence_editor() {
    let repo = TestRepo::new();
    let b = repo.commit("b", "b", "add b");
    let c = repo.commit("c", "c", "add c");
    let d = repo.commit("d", "d", "add d");
    let editor = sequence_editor_script(repo.root.path());
    let git = repo.git();
    let git_dir = git.git_dirs().unwrap().git_dir;
    write_commit_message(&git_dir, "b, c and d").unwrap();

    let chain = strings(&[&d, &c, &b]);
    interactive_rebase(&git, &format!("{b}^"), false, &editor, |todo| {
        squash_actions(&todo, &git_dir, &chain)
    })
    .unwrap();

    assert_eq!(repo.run(&["log", "--format=%s"]), "b, c and d\nadd a");
    assert_eq!(repo.run(&["ls-files"]), "a\nb\nc\nd");
    assert!(!rebase_in_progress(&git).unwrap());
}

#[cfg(unix)]
#[test]
fn a_conflict_leaves_the_rebase_stopped_with_its_status() {
    let repo = TestRepo::new();
    let b = repo.commit("a", "b", "b");
    repo.commit("a", "c", "c");
    let editor = sequence_editor_script(repo.root.path());
    let git = repo.git();

    // Swapping b and c makes c conflict on a.
    let result = interactive_rebase(&git, &format!("{b}^"), false, &editor, |todo| {
        let mut picks: Vec<String> = todo.into_iter().filter(|line| !line.is_empty()).collect();
        picks.reverse();
        picks
    });

    assert!(result.is_err());
    let status = rebase_status(&git).unwrap().unwrap();
    assert_eq!(status.branch_name.as_deref(), Some("main"));
    assert_eq!(status.onto_sha, repo.run(&["rev-parse", &format!("{b}^")]));
    repo.run(&["rebase", "--abort"]);
    assert_eq!(rebase_status(&git).unwrap(), None);
}

#[test]
fn refuses_to_start_while_a_rebase_is_stopped() {
    let repo = TestRepo::new();
    let git = repo.git();
    std::fs::create_dir(git.git_dirs().unwrap().git_dir.join("rebase-merge")).unwrap();
    let result = interactive_rebase(&git, "HEAD", false, "true", |todo| todo);
    assert!(result.is_err());
}
