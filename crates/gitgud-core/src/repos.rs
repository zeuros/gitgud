//! The open repositories (one tab each), what git says about them and the projections the views read.
//! The UI returns [`Action`]s; [`Repos::apply`] makes them and tells which refresh they need.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gitgud_git::Git;
use gitgud_git::branch::{Branch, LocalAndRemoteBranch, to_local_and_remote_pairs};
use gitgud_git::commit::Commit;
use gitgud_git::log::IndexedLog;
use gitgud_git::operation::GitOperation;
use gitgud_git::remote::Remote;
use gitgud_git::stash::Stash;
use gitgud_git::status::WorkDirStatus;
use gitgud_git::tag::{
    LocalAndRemoteTag, Tag, local_and_remote_tags_by_name, tags_by_sha_and_name,
};
use gitgud_git::worktree::{Worktree, branches_checked_out_elsewhere, main_worktree_of};
use serde::{Deserialize, Serialize};

use crate::graph::{GraphLayout, LogGraphs, layout_log_graphs};

mod find;
mod repo;
mod tabs;

pub use find::*;

/// The log's first row, the working tree's changes: selected in a repository opened for the first time.
pub const INDEX_ROW_SHA: &str = "index";
/// The checked out commit: the tip of the local branch HEAD points to, else the detached HEAD.
pub fn head_sha<'a>(branches: &'a [Branch], detached_head_sha: Option<&'a str>) -> Option<&'a str> {
    branches
        .iter()
        .find(|branch| branch.is_local() && branch.is_head_pointed)
        .map(|branch| branch.tip_sha.as_str())
        .or(detached_head_sha)
}

/// How many repositories the welcome screen lists.
const RECENT_REPO_COUNT: usize = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffView {
    Hunk,
    Inline,
    #[default]
    Split,
}

/// What git says about a repository: refreshed from git, never saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RepoData {
    pub logs: Vec<Commit>,
    /// Each commit's [`crate::log_search::search_text`], computed with the log.
    pub log_search_texts: Vec<String>,
    /// Laid out with the log.
    pub log_graphs: LogGraphs,
    pub stashes: Vec<Stash>,
    pub tags: Vec<Tag>,
    pub remote_tags: Vec<Tag>,
    pub branches: Vec<Branch>,
    pub detached_head_sha: Option<String>,
    pub remotes: Vec<Remote>,
    pub worktrees: Vec<Worktree>,
    pub work_dir_status: WorkDirStatus,
    pub operation_in_progress: Option<GitOperation>,
}

/// Values derived from a revision of `RepoData`, computed when first read.
#[derive(Default)]
struct Projections {
    log_index_by_sha: OnceLock<HashMap<String, usize>>,
    log_search_texts: OnceLock<Vec<String>>,
    log_graphs: OnceLock<LogGraphs>,
    tags_by_name: OnceLock<Vec<LocalAndRemoteTag>>,
    tags_by_sha_and_name: OnceLock<HashMap<String, Vec<LocalAndRemoteTag>>>,
    branches_by_tip_sha: OnceLock<HashMap<String, Vec<Branch>>>,
}

/// An open repository: a tab.
#[derive(Default)]
pub struct Repo {
    /// The main worktree's path.
    pub id: PathBuf,
    pub name: String,
    /// The linked worktree git runs in, `None` for the main worktree.
    pub active_worktree_path: Option<PathBuf>,
    pub selected_commit_shas: Vec<String>,
    /// The log's first visible row.
    pub start_commit: usize,
    pub diff_view: DiffView,
    data: RepoData,
    revision: u64,
    log_revision: u64,
    projections: Projections,
}

/// What is kept of a repository between runs: the tab and where the user was in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedRepo {
    pub id: PathBuf,
    pub name: String,
    pub active_worktree_path: Option<PathBuf>,
    pub selected_commit_shas: Vec<String>,
    pub start_commit: usize,
    pub diff_view: DiffView,
}

/// What is kept of the tabs between runs, saved as JSON (`persistence`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedRepos {
    pub repos: Vec<SavedRepo>,
    pub selected_repo_id: Option<PathBuf>,
    pub recent_repo_ids: Vec<PathBuf>,
}

/// Which tab Ctrl+Tab, Ctrl+PageUp/PageDown or Ctrl+digit switch to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabSwitch {
    Next,
    Previous,
    /// Ctrl+1…8: that tab; Ctrl+9: the last one.
    Number(u8),
}

/// What the UI asks of the repositories.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Opens a repository (adding its tab if needed) in one of its worktrees; see [`find_repository`].
    OpenRepo(FoundRepository),
    SelectRepo(usize),
    CloseRepo(usize),
    /// Ctrl+W: closes the new tab when it's selected, else the selected repository.
    CloseSelectedTab,
    /// Ctrl+Shift+T.
    ReopenClosedRepo,
    MoveRepo {
        from: usize,
        to: usize,
    },
    /// Ctrl+T: without repositories the welcome screen already is the new tab.
    OpenNewTab,
    CloseNewTab,
    SelectNewTab,
    SelectTab(TabSwitch),
    /// Makes the selected repository work in the worktree at this path, the main worktree or a linked one.
    SwitchWorktree(PathBuf),
    SelectCommits(Vec<String>),
    ScrollLog {
        start_commit: usize,
    },
    SetDiffView(DiffView),
    RemoveRecent(PathBuf),
}

/// The git data an action makes outdated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// Everything, closing the tab of a repository removed from the disk.
    All,
    /// The working tree's changes and the operation in progress.
    Status,
    /// Log, refs, stashes, worktrees and remotes.
    LogsAndBranches,
}

/// A repository closed by the user, for Ctrl+Shift+T.
struct ClosedRepo {
    saved: SavedRepo,
    index: usize,
}

/// The open repositories, the selected one and the new tab.
#[derive(Default)]
pub struct Repos {
    repos: Vec<Repo>,
    selected_repo_id: Option<PathBuf>,
    recent_repo_ids: Vec<PathBuf>,
    closed_repos: Vec<ClosedRepo>,
    new_tab_open: bool,
    new_tab_selected: bool,
}

#[cfg(test)]
mod tests;
