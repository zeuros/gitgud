use super::*;

fn args(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}

#[test]
fn ignores_other_failures() {
    let error = "fatal: couldn't find remote ref main";
    assert!(on_git_failed(&args(&["pull"]), &Refresh::All, error).is_none());
}

#[test]
fn asks_when_git_had_no_credential() {
    let error =
        "fatal: could not read Username for 'https://github.com': terminal prompts disabled";
    let dialog = on_git_failed(&args(&["push", "origin", "main"]), &Refresh::All, error).unwrap();
    assert_eq!(dialog.server_url, "https://github.com");
    assert_eq!(dialog.username, "");
    assert_eq!(dialog.reason, None);
    assert_eq!(dialog.args, args(&["push", "origin", "main"]));
    assert_eq!(dialog.title(), "Sign in to github.com");
}

#[test]
fn says_the_server_rejected_the_credential() {
    let error = "remote: Invalid username or password.\n\
                 fatal: Authentication failed for 'https://ada@gitlab.com/owner/repo.git/'";
    let dialog = on_git_failed(&args(&["fetch"]), &Refresh::All, error).unwrap();
    assert_eq!(dialog.server_url, "https://gitlab.com");
    assert_eq!(dialog.username, "ada");
    assert_eq!(dialog.reason, Some(Reason::Rejected));
}

#[test]
fn says_the_server_refused_on_403() {
    let error = "fatal: unable to access 'https://github.com/owner/repo.git/': \
                 The requested URL returned error: 403";
    let dialog = on_git_failed(&args(&["push"]), &Refresh::All, error).unwrap();
    assert_eq!(dialog.reason, Some(Reason::Forbidden));
}

#[test]
fn runs_the_action_again_with_the_credential() {
    let mut dialog = SignIn::new(
        "https://github.com",
        Some("ada"),
        args(&["push"]),
        Refresh::LogsAndBranches,
    );
    dialog.password = "token".into();
    let UiAction::GitWithEnv {
        args: retried,
        refresh,
        env,
    } = dialog.retry()
    else {
        panic!("not a git action");
    };
    assert_eq!(retried, args(&["push"]));
    assert_eq!(refresh, Refresh::LogsAndBranches);
    let value = |key: &str| {
        env.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(value("GITGUD_CREDENTIAL_URL"), Some("https://github.com"));
    assert_eq!(value("GITGUD_CREDENTIAL_USERNAME"), Some("ada"));
    assert_eq!(value("GITGUD_CREDENTIAL_PASSWORD"), Some("token"));
}
