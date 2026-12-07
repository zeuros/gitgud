use gitgud_git::commit::CommitIdentity;

use super::*;

fn commit(sha: &str, summary: &str, body: &str) -> Commit {
    let identity = CommitIdentity {
        name: "Ada".into(),
        email: "ada@example.com".into(),
        date_seconds: 0,
        timezone_offset_minutes: 0,
    };
    Commit {
        sha: sha.into(),
        summary: summary.into(),
        body: body.into(),
        author: identity.clone(),
        committer: identity,
        ..Default::default()
    }
}

#[test]
fn the_message_is_the_summary_then_the_description() {
    assert_eq!(
        message_text(&CommitMessage::new(" Fix ", "\nWhy\n")),
        "Fix\n\nWhy"
    );
    assert_eq!(message_text(&CommitMessage::new("Fix", "  ")), "Fix");
}

#[test]
fn rewording_needs_a_changed_message_with_a_summary() {
    let mut form = RewordForm::default();
    form.follow(&commit("abc", "Fix", "Why\n"));
    assert!(!form.can_reword());
    form.message.description.push_str(" not");
    assert!(form.can_reword());
    form.message.summary.clear();
    assert!(!form.can_reword());
}

#[test]
fn another_commit_starts_over_from_its_message() {
    let mut form = RewordForm::default();
    form.follow(&commit("abc", "Fix", ""));
    form.message.summary = "Typed".into();
    form.follow(&commit("abc", "Fix", ""));
    assert_eq!(form.message.summary, "Typed");
    form.follow(&commit("def", "Other", "Body"));
    assert_eq!(form.message, CommitMessage::new("Other", "Body"));
}
