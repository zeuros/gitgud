use super::*;

fn identity(name: &str, email: &str) -> Identity {
    Identity {
        name: name.into(),
        email: email.into(),
    }
}

#[test]
fn writes_only_what_changed() {
    let commands = identity_commands(
        "--global",
        &identity("Ada", "ada@example.com"),
        &identity(" Ada Lovelace ", "ada@example.com"),
    );
    assert_eq!(
        commands,
        [["config", "--global", "user.name", "Ada Lovelace"]]
    );
}

#[test]
fn unsets_an_emptied_local_value_and_keeps_a_global_one() {
    let saved = identity("Ada", "ada@example.com");
    let emptied = identity("", "ada@example.com");
    assert_eq!(
        identity_commands("--local", &saved, &emptied),
        [["config", "--local", "--unset", "user.name"]]
    );
    assert!(identity_commands("--global", &saved, &emptied).is_empty());
}

#[test]
fn a_missing_binary_is_not_git() {
    assert!(git_version("/nonexistent/git").is_err());
    assert!(git_version("git").is_ok());
}
