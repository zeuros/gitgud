//! Repos state, refresh pipeline and everything else without a UI.

// Repositories: state, persistence, refresh pipeline, watcher.
pub mod persistence;
pub mod refresh;
pub mod repos;
pub mod watcher;
pub mod graph;
// Actions: command history, undo, rebases, conflict prediction.
pub mod conflict_prediction;
pub mod history;
pub mod rebase_plan;
pub mod undo;

#[cfg(test)]
mod test_repo;
// Settings, background fetch and update check.
pub mod ahead_behind;
pub mod auto_fetch;
pub mod settings;
pub mod update_check;
