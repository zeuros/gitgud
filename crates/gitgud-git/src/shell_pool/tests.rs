use super::*;

#[test]
fn quotes_for_the_shell() {
    assert_eq!(shell_quote("it's"), r"'it'\''s'");
}

// These run sh and coreutils.
#[cfg(unix)]
#[test]
fn separates_stdout_stderr_and_the_exit_status() {
    let cwd = std::env::temp_dir();
    let script = "printf out; printf err >&2; exit 3";
    let output = run(&cwd, "sh", &["-c", script]).unwrap();
    assert_eq!(output.status, Some(3));
    assert_eq!(output.stdout, b"out");
    assert_eq!(output.stderr, b"err");

    let output = run(&cwd, "printf", &["a\\nb\\n"]).unwrap();
    assert!(output.success());
    assert_eq!(output.stdout, b"a\nb\n");
}

#[cfg(unix)]
#[test]
fn keeps_binary_output_and_quoted_arguments() {
    let cwd = std::env::temp_dir();
    let output = run(&cwd, "printf", &["\\377\\000'$HOME"]).unwrap();
    assert_eq!(output.stdout, b"\xff\0'$HOME");
}

#[cfg(unix)]
#[test]
fn runs_commands_in_parallel_with_more_callers_than_shells() {
    let cwd = std::env::temp_dir();
    std::thread::scope(|scope| {
        let runs: Vec<_> = (0..20)
            .map(|index| {
                let cwd = &cwd;
                scope.spawn(move || run(cwd, "echo", &[&index.to_string()]).unwrap())
            })
            .collect();
        for (index, handle) in runs.into_iter().enumerate() {
            assert_eq!(
                handle.join().unwrap().stdout,
                format!("{index}\n").as_bytes()
            );
        }
    });
}

#[cfg(unix)]
#[test]
fn run_once_passes_env_and_input() {
    let cwd = std::env::temp_dir();
    let output = run_once(
        &cwd,
        "sh",
        &["-c", "printf \"$GITGUD_TEST_VALUE\"; cat"],
        &[("GITGUD_TEST_VALUE", "value ")],
        Some(b"input"),
    )
    .unwrap();
    assert_eq!(output.stdout, b"value input");
}

#[cfg(unix)]
#[test]
fn commands_read_no_stdin() {
    let output = run(&std::env::temp_dir(), "cat", &[]).unwrap();
    assert!(output.success());
    assert!(output.stdout.is_empty());
}
