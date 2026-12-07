use super::*;

fn draft(summary: &str) -> CommitDraft {
    CommitDraft {
        message: CommitMessage::new(summary, ""),
        ..CommitDraft::default()
    }
}

#[test]
fn amending_starts_from_the_last_commit_and_ends_on_the_typed_message() {
    let mut draft = draft("typed");
    draft.toggle_amend(Some(CommitMessage::new("last", "body")));
    assert!(draft.is_amending);
    assert_eq!(draft.message, CommitMessage::new("last", "body"));
    draft.toggle_amend(None);
    assert!(!draft.is_amending);
    assert_eq!(draft.message, CommitMessage::new("typed", ""));
}

#[test]
fn cannot_amend_without_a_last_commit() {
    let mut draft = draft("typed");
    draft.toggle_amend(None);
    assert!(!draft.is_amending);
}

#[test]
fn a_commit_moving_head_clears_the_form() {
    let mut draft = draft("Fix");
    draft.start_commit(Some("aaa"));
    draft.follow_pending_commit(Some("aaa"), true);
    assert_eq!(draft.message.summary, "Fix");
    draft.follow_pending_commit(Some("bbb"), true);
    assert_eq!(draft.message, CommitMessage::default());
    assert_eq!(draft.pending_commit, None);
}

#[test]
fn an_amend_moving_head_restores_the_typed_message() {
    let mut draft = draft("typed");
    draft.toggle_amend(Some(CommitMessage::new("last", "")));
    draft.start_commit(Some("aaa"));
    draft.follow_pending_commit(Some("bbb"), false);
    assert!(!draft.is_amending);
    assert_eq!(draft.message.summary, "typed");
}

#[test]
fn a_failed_commit_keeps_the_form() {
    let mut draft = draft("Fix");
    draft.start_commit(Some("aaa"));
    draft.follow_pending_commit(Some("aaa"), true);
    draft.follow_pending_commit(Some("aaa"), false);
    assert_eq!(draft.pending_commit, None);
    assert_eq!(draft.message.summary, "Fix");
    // A later commit made outside the app leaves the form alone.
    draft.follow_pending_commit(Some("ccc"), false);
    assert_eq!(draft.message.summary, "Fix");
}

#[test]
fn an_operation_presets_its_message_until_it_ends() {
    let mut draft = draft("typed");
    draft.preset_operation_message("Merge branch 'topic'\n# Conflicts:\n");
    assert_eq!(draft.message.summary, "Merge branch 'topic'");
    draft.end_operation();
    assert_eq!(draft.message.summary, "typed");
}
