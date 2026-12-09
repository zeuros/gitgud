//! A scripted stand-in for Claude Code, so the agent scenarios play the same every time: the `fake-claude` binary,
//! which the live driver puts first on the app's PATH as `claude`, plays the tasks a scenario writes here.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Where the tasks are, in Claude's config dir (`CLAUDE_CONFIG_DIR`).
const TASKS_FILE_NAME: &str = "fake-claude.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Task {
    /// The task played is the first whose `matching` the prompt holds.
    pub matching: String,
    /// The answer when asked to name the task (`claude -p`).
    pub name: String,
    /// The transcript's title.
    pub title: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Step {
    /// Waited before the step.
    pub delay_ms: u64,
    pub say: Option<String>,
    /// Written in the agent's worktree: path, then contents.
    pub file: Option<(String, String)>,
    /// Commits everything with this message.
    pub commit: Option<String>,
}

impl Step {
    pub fn say(delay_ms: u64, text: &str) -> Self {
        Self {
            delay_ms,
            say: Some(text.to_owned()),
            ..Self::default()
        }
    }

    pub fn write(delay_ms: u64, path: &str, contents: &str) -> Self {
        Self {
            delay_ms,
            file: Some((path.to_owned(), contents.to_owned())),
            ..Self::default()
        }
    }

    pub fn commit(delay_ms: u64, message: &str) -> Self {
        Self {
            delay_ms,
            commit: Some(message.to_owned()),
            ..Self::default()
        }
    }
}

pub fn write_tasks(claude_config_dir: &Path, tasks: &[Task]) {
    std::fs::create_dir_all(claude_config_dir).unwrap();
    std::fs::write(
        claude_config_dir.join(TASKS_FILE_NAME),
        serde_json::to_string(tasks).unwrap(),
    )
    .unwrap();
}

/// The tasks written in `claude_config_dir`, none when there is no file.
pub fn read_tasks(claude_config_dir: &Path) -> Vec<Task> {
    std::fs::read(claude_config_dir.join(TASKS_FILE_NAME))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The task whose `matching` `prompt` holds.
pub fn task_for<'a>(tasks: &'a [Task], prompt: &str) -> Option<&'a Task> {
    let prompt = prompt.to_lowercase();
    tasks
        .iter()
        .find(|task| prompt.contains(&task.matching.to_lowercase()))
}
