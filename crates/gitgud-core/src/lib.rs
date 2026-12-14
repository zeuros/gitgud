//! Repos state, refresh pipeline and everything else without a UI.

// Repositories: state, persistence, refresh pipeline, watcher.
pub mod layout;
pub mod persistence;
pub mod refresh;
pub mod repos;
pub mod watcher;

pub mod graph;
pub mod log_search;

// Actions: command history, undo, rebases, conflict prediction.
pub mod conflict_prediction;
pub mod history;
pub mod rebase_plan;
pub mod undo;

// Settings, background fetch, update check and avatars.
pub mod ahead_behind;
pub mod auto_fetch;
pub mod avatar;
pub mod editor_command;
pub mod report_issue;
pub mod settings;
pub mod update_check;

// Agents: LLM sessions, subagents, transcripts, agent worktrees.
pub mod agent_worktree;
pub mod agents;
pub mod pty;
pub mod transcript;
