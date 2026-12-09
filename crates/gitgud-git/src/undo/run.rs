//! Running journaled commands and undo / redo plans.

use super::*;

/// Runs git with an optional GIT_REFLOG_ACTION and stdin, failing when git does.
pub(super) fn run_git(
    git: &Git,
    args: &[String],
    reflog_action: Option<&str>,
    input: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let mut command = Command::new(&git.bin);
    command
        .args(args)
        .current_dir(&git.cwd)
        .env("GIT_EDITOR", NOOP_EDITOR)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(reflog_action) = reflog_action {
        command.env("GIT_REFLOG_ACTION", reflog_action);
    }
    let mut child = command.spawn()?;

    let output = std::thread::scope(|scope| {
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            // Written on its own thread: git may fill stdout before reading all of stdin.
            scope.spawn(move || stdin.write_all(input));
        }
        child.wait_with_output()
    })?;

    if !output.status.success() {
        return Err(Error::Git {
            args: args.to_vec(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(output.stdout)
}

/// Its trimmed output, `None` when git fails or prints nothing.
pub(super) fn try_git(git: &Git, args: &[String]) -> Option<String> {
    let output = run_git(git, args, None, None).ok()?;
    let text = String::from_utf8_lossy(&output).trim().to_string();
    (!text.is_empty()).then_some(text)
}

pub(super) fn capture(git: &Git, wanted: &[(&'static str, Vec<String>)]) -> Captured {
    wanted
        .iter()
        .filter_map(|(key, args)| Some((*key, try_git(git, args)?)))
        .collect()
}

// Logs an entry on HEAD without moving it. Best effort: the action it tells about is already done.
pub(super) fn write_marker(git: &Git, subject: &str) {
    let Some(head) = try_git(git, &strings(&["rev-parse", "-q", "--verify", "HEAD"])) else {
        return;
    };
    // `reflog write` came with git 2.51; update-ref logs nothing on a detached HEAD.
    let written = run_git(
        git,
        &strings(&["reflog", "write", "HEAD", &head, &head, subject]),
        None,
        None,
    );
    if written.is_err() {
        let _ = run_git(
            git,
            &strings(&["update-ref", "-m", subject, "HEAD", "HEAD"]),
            None,
            None,
        );
    }
}

/// Runs a git command of the user (`run` runs `args`), journaling it when the reflog of HEAD wouldn't show it.
pub fn run_journaled<T>(git: &Git, args: &[&str], run: impl FnOnce() -> Result<T>) -> Result<T> {
    let Some(recorder) = journal_for(args) else {
        return run();
    };

    let before = capture(git, &recorder.before);
    let result = run()?;
    let after = capture(git, &recorder.after);
    if let Some(payload) = (recorder.payload)(&before, &after) {
        write_marker(git, &journal_subject(&payload, None));
    }
    Ok(result)
}

pub(super) fn run_steps(git: &Git, steps: &[UndoStep], reflog_action: Option<&str>) -> Result<()> {
    let stash_shas: Vec<String> = if needs_stash_list(steps) {
        let output = run_git(git, &strings(&["stash", "list", "--format=%H"]), None, None)?;
        String::from_utf8_lossy(&output)
            .lines()
            .map(|sha| sha.trim().to_string())
            .collect()
    } else {
        Vec::new()
    };

    for step in steps {
        let ran = (|| {
            let input = match &step.input_from {
                Some(input_from) => Some(run_git(git, input_from, None, None)?),
                None => None,
            };
            if input
                .as_ref()
                .is_some_and(|input| input.trim_ascii().is_empty())
            {
                return Ok(());
            }
            let args = resolve_stash_refs(&step.args, &stash_shas)?;
            run_git(git, &args, reflog_action, input.as_deref()).map(|_| ())
        })();
        if !step.optional {
            ran?;
        }
    }
    Ok(())
}

/// Runs an undo / redo plan, falling back to its fallback steps when its steps fail.
pub fn run_plan(git: &Git, plan: &UndoPlan) -> Result<()> {
    let reflog_action = plan.reflog_action.as_deref();
    if let Err(error) = run_steps(git, &plan.steps, reflog_action) {
        let Some(fallback_steps) = &plan.fallback_steps else {
            return Err(error);
        };
        run_steps(git, fallback_steps, reflog_action)?;
    }
    if let Some(journal) = &plan.journal {
        write_marker(git, &journal_subject(journal, Some(plan.marker)));
    }
    Ok(())
}
