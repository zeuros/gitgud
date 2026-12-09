//! Claude Code as the agent scenarios script it (see `gitgud_e2e::fake_claude`). `claude -p <prompt>` prints the
//! task's name; `claude <prompt>` plays its steps in the terminal, editing and committing files in its cwd, and
//! writes what Claude Code writes for GitGud: its status in `sessions/<pid>.json`, its transcript in
//! `projects/<cwd>/<session id>.jsonl`. Then it waits for the user until its terminal closes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gitgud_e2e::fake_claude::{Step, Task, read_tasks, task_for};
use serde_json::{Value, json};

const ORANGE: &str = "\x1b[38;5;209m";
const GREY: &str = "\x1b[90m";
const GREEN: &str = "\x1b[32m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

struct Session {
    config_dir: PathBuf,
    cwd: PathBuf,
    session_id: String,
    transcript_path: PathBuf,
}

fn main() {
    let config_dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .expect("CLAUDE_CONFIG_DIR names the scenario's Claude config dir");
    let tasks = read_tasks(&config_dir);
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let prompt = arguments
        .iter()
        .rfind(|argument| !argument.starts_with('-'))
        .cloned()
        .unwrap_or_default();
    let task = task_for(&tasks, &prompt);
    if arguments.iter().any(|argument| argument == "-p") {
        println!("{}", task.map_or("task", |task| task.name.as_str()));
        return;
    }

    let cwd = std::env::current_dir().unwrap();
    let project_dir_name: String = cwd
        .to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect();
    let session_id = session_id();
    let session = Session {
        transcript_path: config_dir
            .join("projects")
            .join(project_dir_name)
            .join(format!("{session_id}.jsonl")),
        config_dir,
        cwd,
        session_id,
    };
    std::fs::create_dir_all(session.transcript_path.parent().unwrap()).unwrap();
    std::fs::create_dir_all(session.config_dir.join("sessions")).unwrap();

    session.set_status("busy");
    write(&format!(
        "{ORANGE}✻{RESET} Welcome to {BOLD}Claude Code{RESET}\n{GREY}  cwd: {}{RESET}\n\n",
        session.cwd.display()
    ));
    if !prompt.is_empty() {
        write(&format!("{GREY}>{RESET} {prompt}\n\n"));
        session.record(json!({ "type": "user", "message": { "role": "user", "content": prompt } }));
    }
    if let Some(task) = task {
        play(&session, task);
    }
    session.set_status("idle");
    write(&format!("{GREY}>{RESET} "));
    // The terminal echoes what the user types; its end (the agent closed) ends the session.
    let mut buffer = [0; 256];
    while std::io::stdin()
        .read(&mut buffer)
        .is_ok_and(|count| count > 0)
    {}
    let _ = std::fs::remove_file(session.status_path());
}

fn play(session: &Session, task: &Task) {
    session.record(json!({ "type": "ai-title", "aiTitle": task.title }));
    for (index, step) in task.steps.iter().enumerate() {
        std::thread::sleep(Duration::from_millis(step.delay_ms));
        play_step(session, index, step);
    }
}

fn play_step(session: &Session, index: usize, step: &Step) {
    if let Some(text) = &step.say {
        write(&format!("{ORANGE}⏺{RESET} {text}\n\n"));
        session.record(
            json!({ "type": "assistant", "message": { "role": "assistant",
            "content": [{ "type": "text", "text": text }] } }),
        );
    }
    if let Some((path, contents)) = &step.file {
        let file_path = session.cwd.join(path);
        std::fs::create_dir_all(file_path.parent().unwrap()).unwrap();
        std::fs::write(file_path, contents).unwrap();
        write(&format!(
            "{GREEN}⏺{RESET} {BOLD}Update{RESET}({path})\n  {GREY}⎿  Updated {path}{RESET}\n\n"
        ));
        session.record_tool(
            &format!("edit-{index}"),
            json!({ "name": "Edit", "input": { "file_path": path } }),
            &format!("Updated {path}"),
        );
    }
    if let Some(message) = &step.commit {
        git(&session.cwd, &["add", "-A"]);
        git(&session.cwd, &["commit", "-q", "-m", message]);
        let command = format!("git commit -m \"{message}\"");
        write(&format!(
            "{GREEN}⏺{RESET} {BOLD}Bash{RESET}({command})\n  {GREY}⎿  1 file changed{RESET}\n\n"
        ));
        session.record_tool(
            &format!("commit-{index}"),
            json!({ "name": "Bash", "input": { "command": command } }),
            "1 file changed",
        );
    }
}

impl Session {
    fn status_path(&self) -> PathBuf {
        self.config_dir
            .join("sessions")
            .join(format!("{}.json", std::process::id()))
    }

    fn set_status(&self, status: &str) {
        let json = json!({ "pid": std::process::id(), "sessionId": self.session_id,
            "cwd": self.cwd, "status": status });
        std::fs::write(self.status_path(), json.to_string()).unwrap();
    }

    /// Appends `line` to the transcript, with the fields every line has.
    fn record(&self, mut line: Value) {
        line["sessionId"] = json!(self.session_id);
        line["cwd"] = json!(self.cwd);
        let mut transcript = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.transcript_path)
            .unwrap();
        writeln!(transcript, "{line}").unwrap();
    }

    /// A tool call and its result.
    fn record_tool(&self, id: &str, mut call: Value, result: &str) {
        call["type"] = json!("tool_use");
        call["id"] = json!(id);
        self.record(
            json!({ "type": "assistant", "message": { "role": "assistant", "content": [call] } }),
        );
        self.record(json!({ "type": "user", "message": { "role": "user",
            "content": [{ "type": "tool_result", "tool_use_id": id, "content": result }] } }));
    }
}

/// Text on the terminal, whose raw mode wants `\r\n`.
fn write(text: &str) {
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(text.replace('\n', "\r\n").as_bytes());
    let _ = stdout.flush();
}

/// Commits as the scenarios' author, not the user's git identity.
fn git(cwd: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_AUTHOR_NAME", "Claude")
        .env("GIT_AUTHOR_EMAIL", "claude@gitgud.dev")
        .env("GIT_COMMITTER_NAME", "Claude")
        .env("GIT_COMMITTER_EMAIL", "claude@gitgud.dev")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?} failed");
}

fn session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let hex = format!("{:032x}", nanos ^ (u128::from(std::process::id()) << 64));
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}
