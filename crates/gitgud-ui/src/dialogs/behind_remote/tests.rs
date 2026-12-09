use super::*;

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}

const FETCH_FIRST: &str = "git push origin main:main: To /tmp/remote\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to '/tmp/remote'\nhint: Updates were rejected because the remote contains work that you do not\n";

#[test]
fn opens_on_a_push_rejected_as_behind() {
    let dialog = on_git_failed(&strings(&["push", "origin", "main:main"]), FETCH_FIRST).unwrap();
    assert_eq!(dialog.local_ref, "main");
    assert_eq!(dialog.remote_ref, "origin/main");
    assert_eq!(dialog.remote_branch, "main");
    assert!(!dialog.sets_upstream);

    let non_fast_forward = " ! [rejected]        main -> main (non-fast-forward)";
    assert!(on_git_failed(&strings(&["push", "origin", "main"]), non_fast_forward).is_some());
}

#[test]
fn ignores_other_failures() {
    let push = strings(&["push", "origin", "main:main"]);
    assert!(on_git_failed(&push, "fatal: Authentication failed").is_none());
    assert!(on_git_failed(&push, " ! [rejected]        main -> main (stale info)").is_none());
    assert!(on_git_failed(&strings(&["pull"]), FETCH_FIRST).is_none());
}

#[test]
fn parses_push_arguments() {
    assert_eq!(
        parse_push(&strings(&[
            "push",
            "--set-upstream",
            "upstream",
            "refs/heads/feature:refs/heads/topic",
        ])),
        Some(Push {
            remote: "upstream".into(),
            local_branch: "feature".into(),
            remote_branch: "topic".into(),
            sets_upstream: true,
        })
    );
    assert_eq!(parse_push(&strings(&["push"])), None);
}

#[test]
fn splits_the_remote_ref_at_the_remote() {
    let dialog = BehindRemote::new("feature", "origin/team/feature", false, None);
    assert_eq!(dialog.remote, "origin");
    assert_eq!(dialog.remote_branch, "team/feature");
}

#[test]
fn each_choice_hints_at_what_it_does_to_both_branches() {
    let hint = Choice::ForcePush.hint("rust", "origin/rust");
    assert!(hint.starts_with("Replaces origin/rust with rust"));
    assert!(
        Choice::Rebase
            .hint("rust", "origin/rust")
            .contains("new hashes")
    );
}
