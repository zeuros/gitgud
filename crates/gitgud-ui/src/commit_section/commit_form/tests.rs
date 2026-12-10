use super::*;

fn ready() -> CommitReadiness {
    CommitReadiness {
        staged_count: 1,
        conflicted_count: 0,
        has_head: true,
        is_amending: false,
        is_picking_fixup_target: false,
    }
}

#[test]
fn commits_staged_changes_with_a_summary() {
    assert!(can_commit(&CommitMessage::new("Fix", ""), ready()));
}

#[test]
fn needs_a_summary() {
    assert!(!can_commit(&CommitMessage::new("", "body"), ready()));
    assert!(!can_commit(&CommitMessage::new("  ", ""), ready()));
}

#[test]
fn needs_staged_changes_unless_amending() {
    let nothing_staged = CommitReadiness {
        staged_count: 0,
        ..ready()
    };
    assert!(!can_commit(&CommitMessage::new("Fix", ""), nothing_staged));
    let rewording = CommitReadiness {
        is_amending: true,
        ..nothing_staged
    };
    assert!(can_commit(&CommitMessage::new("Fix", ""), rewording));
}

#[test]
fn cannot_amend_without_a_commit() {
    let unborn = CommitReadiness {
        has_head: false,
        is_amending: true,
        ..ready()
    };
    assert!(!can_commit(&CommitMessage::new("Fix", ""), unborn));
}

#[test]
fn conflicts_block_the_commit() {
    let conflicted = CommitReadiness {
        conflicted_count: 1,
        ..ready()
    };
    assert!(!can_commit(&CommitMessage::new("Merge", ""), conflicted));
}

#[test]
fn the_description_is_a_second_paragraph() {
    assert_eq!(
        commit_args(
            &CommitMessage::new(" Fix the log ", "\nWhy it broke.\n"),
            false
        ),
        ["commit", "-m", "Fix the log", "-m", "Why it broke."]
    );
}

#[test]
fn an_empty_description_is_left_out() {
    assert_eq!(
        commit_args(&CommitMessage::new("Fix", "  \n"), true),
        ["commit", "--amend", "-m", "Fix"]
    );
}

#[test]
fn reads_merge_msg_without_its_comments() {
    let merge_msg = "Revert \"Add x\"\n\nThis reverts commit abc.\n\n# Conflicts:\n#\tsrc/x.rs\n";
    assert_eq!(
        message_from_merge_msg(merge_msg),
        CommitMessage::new("Revert \"Add x\"", "This reverts commit abc.")
    );
}

#[test]
fn shows_the_summary_length_past_40_characters() {
    assert_eq!(summary_length_hint(&"a".repeat(40)), None);
    assert_eq!(
        summary_length_hint(&"a".repeat(41)),
        Some((41, SummaryLength::Fine))
    );
    assert_eq!(
        summary_length_hint(&"a".repeat(51)),
        Some((51, SummaryLength::Long))
    );
    assert_eq!(
        summary_length_hint(&"é".repeat(73)),
        Some((73, SummaryLength::TooLong))
    );
}
