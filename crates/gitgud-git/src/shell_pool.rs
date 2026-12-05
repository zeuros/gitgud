//! Runs programs, on Unix through persistent bash processes: 6 per repository, fed commands on stdin.
//!
//! A fork+exec per git call costs ~30 ms; a shell kept alive doesn't. Each command is followed by a sentinel line
//! carrying its exit code on stdout, and one on stderr, so both streams are read up to it:
//!   stdin  ← `{ cd -- '<cwd>' && 'git' 'log'; } </dev/null; status=$?; printf '\nGITGUD_<id>:%d\n' $status; …`
//!   stdout → `<git output>\nGITGUD_<id>:0\n`
//! On Windows every command is spawned directly.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::RwLock;

/// Variables added to the environment of every program run here (credential helper, sequence editor), set at startup.
static EXTRA_ENV: RwLock<Vec<(String, OsString)>> = RwLock::new(Vec::new());

/// What a program wrote and how it exited.
#[derive(Debug, Default)]
pub struct Output {
    /// None when killed by a signal.
    pub status: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn success(&self) -> bool {
        self.status == Some(0)
    }
}

/// Adds a variable to the environment of every program started afterwards, replacing an earlier value.
pub fn set_env(key: &str, value: impl Into<OsString>) {
    let mut env = EXTRA_ENV
        .write()
        .unwrap_or_else(|poison| poison.into_inner());
    env.retain(|(existing, _)| existing != key);
    env.push((key.to_string(), value.into()));
}

/// A variable as programs run here see it: set with `set_env`, or inherited.
pub fn env_var(key: &str) -> Option<OsString> {
    let env = EXTRA_ENV
        .read()
        .unwrap_or_else(|poison| poison.into_inner());
    env.iter()
        .find(|(existing, _)| existing == key)
        .map(|(_, value)| value.clone())
        .or_else(|| std::env::var_os(key))
}

fn apply_env(command: &mut Command) {
    let env = EXTRA_ENV
        .read()
        .unwrap_or_else(|poison| poison.into_inner());
    command.envs(env.iter().map(|(key, value)| (key, value)));
}

/// POSIX single quotes: wrap in `'`, an embedded `'` becoming `'\''`.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(unix)]
type Child = Box<dyn process_wrap::std::ChildWrapper>;
#[cfg(not(unix))]
type Child = std::process::Child;

/// A started program and its pipes, those asked for.
struct Spawned {
    child: Child,
    stdin: Option<std::process::ChildStdin>,
    stdout: Option<std::process::ChildStdout>,
    stderr: Option<std::process::ChildStderr>,
}

/// Starts the command in a session of its own, without a controlling terminal. Git or ssh asking there (credentials,
/// a passphrase, a host key) in an app started from a terminal would otherwise be stopped by the kernel (SIGTTIN);
/// without a terminal they fail, as when the app is started from the desktop.
/// On Windows, starts it without the console window a console program started by a GUI app would get.
fn detach_from_terminal(command: Command) -> io::Result<Spawned> {
    #[cfg(unix)]
    {
        let mut wrapped = process_wrap::std::CommandWrap::from(command);
        wrapped.wrap(process_wrap::std::ProcessSession);
        let mut child = wrapped.spawn()?;
        Ok(Spawned {
            stdin: child.stdin().take(),
            stdout: child.stdout().take(),
            stderr: child.stderr().take(),
            child,
        })
    }
    #[cfg(not(unix))]
    {
        let mut command = command;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        Ok(Spawned {
            stdin: child.stdin.take(),
            stdout: child.stdout.take(),
            stderr: child.stderr.take(),
            child,
        })
    }
}

/// Runs `program` in `cwd`, through the repository's shell pool on Unix.
pub fn run(cwd: &Path, program: &str, args: &[&str]) -> io::Result<Output> {
    #[cfg(unix)]
    {
        pool::run(cwd, program, args)
    }
    #[cfg(not(unix))]
    {
        run_once(cwd, program, args, &[] as &[(&str, &str)], None)
    }
}

/// Spawns `program` on its own: for an environment of its own (a credential…) or stdin input, which the pool's
/// shells don't take.
pub fn run_once<Key: AsRef<OsStr>, Value: AsRef<OsStr>>(
    cwd: &Path,
    program: &str,
    args: &[&str],
    env: &[(Key, Value)],
    input: Option<&[u8]>,
) -> io::Result<Output> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_env(&mut command);
    command.env("GIT_EDITOR", crate::git::NOOP_EDITOR);
    command.envs(env.iter().map(|(key, value)| (key, value)));
    let mut spawned = detach_from_terminal(command).map_err(|error| name_cwd(cwd, error))?;

    // Read and write on their own threads: a full pipe would block the others.
    std::thread::scope(|scope| {
        let stdin = spawned.stdin.take();
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            scope.spawn(move || stdin.write_all(input));
        }
        let stderr = spawned.stderr.take();
        let stderr_reader = scope.spawn(move || read_all(stderr));
        let stdout = read_all(spawned.stdout.take())?;
        let stderr = stderr_reader
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("stderr reader panicked")))?;
        let status = spawned.child.wait()?;
        Ok(Output {
            status: status.code(),
            stdout,
            stderr,
        })
    })
}

fn read_all(stream: Option<impl Read>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(mut stream) = stream {
        stream.read_to_end(&mut bytes)?;
    }
    Ok(bytes)
}

/// Spawn errors in a missing directory almost always mean the repository is gone, not the program.
fn name_cwd(cwd: &Path, error: io::Error) -> io::Error {
    let hint = if cwd.is_dir() {
        ""
    } else {
        " (cwd does not exist)"
    };
    io::Error::new(error.kind(), format!("spawn in {cwd:?}{hint}: {error}"))
}

#[cfg(unix)]
mod pool {
    use std::collections::HashMap;
    use std::io::{self, BufRead, BufReader, Write};
    use std::path::{Path, PathBuf};
    use std::process::{ChildStdin, ChildStdout, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Arc, Condvar, LazyLock, Mutex};

    use super::{Child, Output, apply_env, detach_from_terminal, name_cwd, shell_quote};

    const POOL_SIZE: usize = 6;

    static COMMAND_ID: AtomicU64 = AtomicU64::new(0);
    static POOLS: LazyLock<Mutex<HashMap<PathBuf, Arc<Pool>>>> = LazyLock::new(Default::default);

    /// One bash process; dropping it closes its stdin, ending it.
    struct Shell {
        stdin: ChildStdin,
        stdout: BufReader<ChildStdout>,
        /// Lines read from stderr by a thread of its own, so neither pipe fills while the other is read.
        stderr_lines: Receiver<Vec<u8>>,
        child: Child,
    }

    impl Drop for Shell {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Shell {
        fn spawn(cwd: &Path) -> io::Result<Self> {
            let mut command = Command::new("bash");
            command
                .args(["--norc", "--noprofile"])
                .current_dir(cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            apply_env(&mut command);
            command.env("GIT_EDITOR", crate::git::NOOP_EDITOR);
            let spawned = detach_from_terminal(command).map_err(|error| name_cwd(cwd, error))?;
            let (Some(stdin), Some(stdout), Some(stderr)) =
                (spawned.stdin, spawned.stdout, spawned.stderr)
            else {
                return Err(io::Error::other("shell without pipes"));
            };

            let (sender, stderr_lines) = channel();
            std::thread::spawn(move || {
                let mut stderr = BufReader::new(stderr);
                loop {
                    let mut line = Vec::new();
                    match stderr.read_until(b'\n', &mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if sender.send(line).is_err() => break,
                        Ok(_) => {}
                    }
                }
            });
            Ok(Shell {
                stdin,
                stdout: BufReader::new(stdout),
                stderr_lines,
                child: spawned.child,
            })
        }

        /// Any error leaves the shell out of step with its pipes: the caller drops it.
        fn run(&mut self, cwd: &Path, program: &str, args: &[&str]) -> io::Result<Output> {
            let id = COMMAND_ID.fetch_add(1, Ordering::Relaxed);
            let sentinel = format!("GITGUD_{}_{id}", std::process::id());
            let command = std::iter::once(program)
                .chain(args.iter().copied())
                .map(shell_quote)
                .collect::<Vec<_>>()
                .join(" ");
            // cd first: the shell's directory may have been deleted and created again at the same path.
            let cwd = shell_quote(&cwd.to_string_lossy());
            let payload = format!(
                "{{ cd -- {cwd} && {command}; }} </dev/null; status=$?; \
                 printf '\\n{sentinel}:%d\\n' $status; printf '\\n{sentinel}\\n' >&2\n"
            );
            self.stdin.write_all(payload.as_bytes())?;
            self.stdin.flush()?;

            // Raw bytes: binary blobs (git show of an image…) aren't UTF-8.
            let mut stdout = Vec::new();
            let status = loop {
                let mut line = Vec::new();
                if self.stdout.read_until(b'\n', &mut line)? == 0 {
                    return Err(io::Error::other("shell closed unexpectedly"));
                }
                let status = line
                    .trim_ascii_end()
                    .strip_prefix(sentinel.as_bytes())
                    .and_then(|rest| rest.strip_prefix(b":"));
                if let Some(status) = status {
                    break std::str::from_utf8(status)
                        .ok()
                        .and_then(|code| code.parse().ok());
                }
                stdout.extend_from_slice(&line);
            };
            let mut stderr = Vec::new();
            loop {
                let line = self
                    .stderr_lines
                    .recv()
                    .map_err(|_| io::Error::other("shell closed unexpectedly"))?;
                if line.trim_ascii_end() == sentinel.as_bytes() {
                    break;
                }
                stderr.extend_from_slice(&line);
            }
            // Drop the line break printf put before each sentinel.
            stdout.pop();
            stderr.pop();
            Ok(Output {
                status,
                stdout,
                stderr,
            })
        }
    }

    #[derive(Default)]
    struct Shells {
        idle: Vec<Shell>,
        started_count: usize,
    }

    /// Up to POOL_SIZE shells for one working directory, started when needed.
    #[derive(Default)]
    struct Pool {
        shells: Mutex<Shells>,
        shell_returned: Condvar,
    }

    impl Pool {
        fn take_shell(&self, cwd: &Path) -> io::Result<Shell> {
            let mut shells = self
                .shells
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            loop {
                if let Some(shell) = shells.idle.pop() {
                    return Ok(shell);
                }
                if shells.started_count < POOL_SIZE {
                    shells.started_count += 1;
                    drop(shells);
                    return Shell::spawn(cwd).inspect_err(|_| self.forget_shell());
                }
                shells = self
                    .shell_returned
                    .wait(shells)
                    .unwrap_or_else(|poison| poison.into_inner());
            }
        }

        fn return_shell(&self, shell: Shell) {
            let mut shells = self
                .shells
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            shells.idle.push(shell);
            self.shell_returned.notify_one();
        }

        /// Frees the place of a shell that died or didn't start.
        fn forget_shell(&self) {
            let mut shells = self
                .shells
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            shells.started_count -= 1;
            self.shell_returned.notify_one();
        }
    }

    pub fn run(cwd: &Path, program: &str, args: &[&str]) -> io::Result<Output> {
        let pool = {
            let mut pools = POOLS.lock().unwrap_or_else(|poison| poison.into_inner());
            pools.entry(cwd.to_path_buf()).or_default().clone()
        };
        let mut shell = pool.take_shell(cwd)?;
        let result = shell.run(cwd, program, args);
        if result.is_ok() {
            pool.return_shell(shell);
        } else {
            drop(shell);
            pool.forget_shell();
        }
        result
    }
}

#[cfg(test)]
mod tests {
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
}
