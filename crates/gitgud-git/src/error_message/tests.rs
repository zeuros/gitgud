use super::*;

fn git_error(stderr: &str) -> Error {
    Error::Git {
        args: vec!["status".into()],
        status: Some(128),
        stderr: stderr.into(),
    }
}

#[test]
fn reads_an_io_error() {
    let error = Error::Io(std::io::Error::other("boom"));
    assert_eq!(error_message(&error), "boom");
}

#[test]
fn strips_the_exit_status_of_a_git_error() {
    assert_eq!(
        strip_exit_status("exited 128\nfatal: not a git repository\n"),
        "fatal: not a git repository"
    );
    assert_eq!(
        error_message(&git_error("exited 128\nfatal: not a git repository\n")),
        "fatal: not a git repository"
    );
    assert_eq!(
        error_message(&git_error("fatal: not a git repository\n")),
        "fatal: not a git repository"
    );
}

#[test]
fn keeps_text_that_does_not_start_with_an_exit_status() {
    assert_eq!(
        strip_exit_status("exited early\nmore"),
        "exited early\nmore"
    );
}

#[test]
fn names_the_command_when_git_said_nothing() {
    assert_eq!(error_message(&git_error("")), "git status exited 128");
}
