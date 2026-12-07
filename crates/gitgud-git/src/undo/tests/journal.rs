//! Journaling and reflog parsing.

use super::*;

// journal

#[test]
fn journals_on_a_detached_head() {
    let f = Fixture::new();
    f.git(&["checkout", "-q", "--detach"]);
    f.act(&["branch", "feature"]).unwrap();

    assert_eq!(f.undo(), "Undo creation of branch feature");
    assert_eq!(f.git(&["branch", "--list", "feature"]), "");
}

/// A git that doesn't know `reflog write`.
#[cfg(unix)]
fn old_git(f: &Fixture) -> Git {
    use std::os::unix::fs::PermissionsExt;
    let script = f.repo.root.path().join("old-git");
    std::fs::write(
        &script,
        "#!/bin/sh\nif [ \"$1\" = reflog ]; then echo 'unknown subcommand' >&2; exit 1; fi\nexec git \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    Git {
        cwd: f.repo.path.clone(),
        bin: script.to_string_lossy().into_owned(),
    }
}

#[cfg(unix)]
#[test]
fn journals_with_a_git_too_old_for_reflog_write() {
    let f = Fixture::new();
    let old = old_git(&f);
    f.git(&["tag", "v1"]);
    run_journaled(&old, &["tag", "-d", "v1"], || old.run(&["tag", "-d", "v1"])).unwrap();

    let plan = plan_undo(&f.reflog()).unwrap();
    assert_eq!(plan.label, "Undo deletion of tag v1");
    run_plan(&old, &plan).unwrap();
    assert_eq!(f.git(&["tag"]), "v1");
    assert_eq!(f.redo_label().as_deref(), Some("Redo deletion of tag v1"));
}

#[test]
fn leaves_alone_commands_the_reflog_already_tells_about_and_read_only_ones() {
    let commands: [&[&str]; 8] = [
        &["commit", "-m", "x"],
        &["checkout", "main"],
        &["branch"],
        &["branch", "-d", "-r", "origin/x"],
        &["stash", "list"],
        &["tag", "v1"],
        &["fetch", "--prune"],
        &["push", "origin", "a:b"],
    ];
    for args in commands {
        assert!(journal_for(args).is_none(), "{}", args.join(" "));
    }
}

// reflog parsing

#[test]
fn keeps_tabs_of_the_subject() {
    assert_eq!(
        parse_reflog("abc\tcommit: a\tb\ndef\tcommit (initial): x\n"),
        vec![
            ReflogEntry {
                sha: "abc".into(),
                subject: "commit: a\tb".into()
            },
            ReflogEntry {
                sha: "def".into(),
                subject: "commit (initial): x".into()
            },
        ]
    );
}

#[test]
fn reads_back_the_action_behind_our_own_entries() {
    let entry = |sha: &str, subject: &str| ReflogEntry {
        sha: sha.into(),
        subject: subject.into(),
    };
    let actions = to_actions(&[
        entry("b", "gitgud redo: checkout: moving from main to feature"),
        entry("a", "gitgud undo: checkout: moving from main to feature"),
        entry("b", "gitgud redo: commit: tidy: updating HEAD"),
        entry("a", "gitgud undo: commit: tidy: moving to a"),
        entry("b", "commit: tidy"),
        entry("a", "commit (initial): start"),
    ]);
    let summary: Vec<_> = actions
        .iter()
        .map(|action| {
            (
                action.kind,
                action.marker,
                action.subject.as_str(),
                action.previous_sha.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                UndoKind::Checkout,
                Some(Marker::Redo),
                "checkout: moving from main to feature",
                Some("a")
            ),
            (
                UndoKind::Checkout,
                Some(Marker::Undo),
                "checkout: moving from main to feature",
                Some("b")
            ),
            (
                UndoKind::Commit,
                Some(Marker::Redo),
                "commit: tidy",
                Some("a")
            ),
            (
                UndoKind::Commit,
                Some(Marker::Undo),
                "commit: tidy",
                Some("b")
            ),
            (UndoKind::Commit, None, "commit: tidy", Some("a")),
            (UndoKind::Commit, None, "commit (initial): start", None),
        ]
    );
}

#[test]
fn journal_subjects_keep_the_2x_json() {
    let payload = JournalPayload::RemoteDelete {
        remote: "origin".into(),
        refname: "refs/tags/v1".into(),
        sha: "abc".into(),
    };
    assert_eq!(
        journal_subject(&payload, Some(Marker::Undo)),
        r#"gitgud undo: did: {"t":"remote-delete","remote":"origin","ref":"refs/tags/v1","sha":"abc"}"#
    );
    assert_eq!(
        parse_journal(r#"did: {"t":"stash","sha":"abc","msg":"WIP on main"}"#),
        Some(JournalPayload::Stash {
            sha: "abc".into(),
            message: "WIP on main".into()
        })
    );
}
