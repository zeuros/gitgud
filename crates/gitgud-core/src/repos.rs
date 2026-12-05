//! The open repositories (one tab each), what git says about them and the projections the views read.
//! The UI returns [`Action`]s; [`Repos::apply`] makes them and tells which refresh they need.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gitgud_git::Git;
use gitgud_git::branch::{Branch, LocalAndRemoteBranch, to_local_and_remote_pairs};
use gitgud_git::commit::Commit;
use gitgud_git::operation::GitOperation;
use gitgud_git::remote::Remote;
use gitgud_git::stash::Stash;
use gitgud_git::status::WorkDirStatus;
use gitgud_git::tag::{
    LocalAndRemoteTag, Tag, local_and_remote_tags_by_name, tags_by_sha_and_name,
};
use gitgud_git::worktree::{Worktree, branches_checked_out_elsewhere, main_worktree_of};
use serde::{Deserialize, Serialize};

/// The log's first row, the working tree's changes: selected in a repository opened for the first time.
pub const INDEX_ROW_SHA: &str = "index";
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
    projections: Projections,
}

impl Repo {
    pub fn new(main_worktree_path: impl Into<PathBuf>) -> Self {
        let id: PathBuf = main_worktree_path.into();
        let name = folder_name(&id);
        Self {
            id,
            name,
            selected_commit_shas: vec![INDEX_ROW_SHA.to_string()],
            ..Self::default()
        }
    }

    /// Where git runs: the active worktree.
    pub fn cwd(&self) -> &Path {
        self.active_worktree_path.as_deref().unwrap_or(&self.id)
    }

    pub fn git(&self) -> Git {
        Git::new(self.cwd())
    }

    pub fn data(&self) -> &RepoData {
        &self.data
    }

    /// Counts the changes to `data`: what was drawn from an older revision is outdated.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn update_data(&mut self, update: impl FnOnce(&mut RepoData)) {
        update(&mut self.data);
        self.revision += 1;
        self.projections = Projections::default();
    }

    pub fn is_current_worktree(&self, path: &Path) -> bool {
        path == self.cwd()
    }

    /// The local branch checked out in another worktree: checking it out switches there.
    pub fn other_worktree_of(&self, local_branch_name: &str) -> Option<String> {
        branches_checked_out_elsewhere(&self.data.worktrees, self.cwd().to_str())
            .remove(local_branch_name)
    }

    pub fn head_branch(&self) -> Option<&Branch> {
        self.data
            .branches
            .iter()
            .find(|branch| branch.is_local() && branch.is_head_pointed)
    }

    pub fn head_sha(&self) -> Option<&str> {
        self.head_branch()
            .map(|branch| branch.tip_sha.as_str())
            .or(self.data.detached_head_sha.as_deref())
    }

    pub fn is_rebasing(&self) -> bool {
        self.data.operation_in_progress == Some(GitOperation::Rebase)
    }

    /// The selected commit when exactly one is.
    pub fn selected_commit_sha(&self) -> Option<&str> {
        match self.selected_commit_shas.as_slice() {
            [sha] => Some(sha),
            _ => None,
        }
    }

    pub fn log_index_of(&self, sha: &str) -> Option<usize> {
        self.projections
            .log_index_by_sha
            .get_or_init(|| {
                let logs = self.data.logs.iter().enumerate();
                logs.map(|(index, commit)| (commit.sha.clone(), index))
                    .collect()
            })
            .get(sha)
            .copied()
    }

    pub fn commit(&self, sha: &str) -> Option<&Commit> {
        self.log_index_of(sha).map(|index| &self.data.logs[index])
    }

    /// The selected commits, in the log's order.
    pub fn selected_commits(&self) -> Vec<&Commit> {
        let mut indexes: Vec<usize> = self
            .selected_commit_shas
            .iter()
            .filter_map(|sha| self.log_index_of(sha))
            .collect();
        indexes.sort_unstable();
        indexes
            .iter()
            .map(|index| &self.data.logs[*index])
            .collect()
    }

    pub fn selected_commit(&self) -> Option<&Commit> {
        self.commit(self.selected_commit_sha()?)
    }

    pub fn selected_commit_index(&self) -> Option<usize> {
        self.log_index_of(self.selected_commit_sha()?)
    }

    /// The stash whose row is selected: the log shows a stash as its index commit.
    pub fn selected_stash(&self) -> Option<&Stash> {
        let sha = self.selected_commit_sha()?;
        self.data
            .stashes
            .iter()
            .find(|stash| stash.index_sha() == Some(sha))
    }

    pub fn selected_tag(&self) -> Option<&Tag> {
        let sha = self.selected_commit_sha()?;
        self.data.tags.iter().find(|tag| tag.sha == sha)
    }

    /// One entry per tag name, local or remote.
    pub fn tags_by_name(&self) -> &[LocalAndRemoteTag] {
        self.projections
            .tags_by_name
            .get_or_init(|| local_and_remote_tags_by_name(&self.data.tags, &self.data.remote_tags))
    }

    /// The tags of each commit, a local and a remote tag of the same name together.
    pub fn tags_by_sha_and_name(&self) -> &HashMap<String, Vec<LocalAndRemoteTag>> {
        self.projections
            .tags_by_sha_and_name
            .get_or_init(|| tags_by_sha_and_name(&self.data.tags, &self.data.remote_tags))
    }

    /// The branches pointing to `sha`, each local branch paired with its remote branch.
    pub fn branch_pairs_at(&self, sha: &str) -> Vec<LocalAndRemoteBranch<'_>> {
        let branches_by_tip_sha = self.projections.branches_by_tip_sha.get_or_init(|| {
            let mut branches_by_tip_sha: HashMap<String, Vec<Branch>> = HashMap::new();
            for branch in &self.data.branches {
                let branches = branches_by_tip_sha
                    .entry(branch.tip_sha.clone())
                    .or_default();
                branches.push(branch.clone());
            }
            branches_by_tip_sha
        });
        branches_by_tip_sha
            .get(sha)
            .map(|branches| to_local_and_remote_pairs(branches))
            .unwrap_or_default()
    }

    fn saved(&self) -> SavedRepo {
        SavedRepo {
            id: self.id.clone(),
            name: self.name.clone(),
            active_worktree_path: self.active_worktree_path.clone(),
            selected_commit_shas: self.selected_commit_shas.clone(),
            start_commit: self.start_commit,
            diff_view: self.diff_view,
        }
    }

    fn from_saved(saved: SavedRepo) -> Self {
        Self {
            id: saved.id,
            name: saved.name,
            active_worktree_path: saved.active_worktree_path,
            selected_commit_shas: saved.selected_commit_shas,
            start_commit: saved.start_commit,
            diff_view: saved.diff_view,
            ..Self::default()
        }
    }
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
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

impl Repos {
    pub fn from_saved(saved: SavedRepos) -> Self {
        Self {
            repos: saved.repos.into_iter().map(Repo::from_saved).collect(),
            selected_repo_id: saved.selected_repo_id,
            recent_repo_ids: saved.recent_repo_ids,
            ..Self::default()
        }
    }

    pub fn saved(&self) -> SavedRepos {
        SavedRepos {
            repos: self.repos.iter().map(Repo::saved).collect(),
            selected_repo_id: self.selected_repo_id.clone(),
            recent_repo_ids: self.recent_repo_ids.clone(),
        }
    }

    pub fn repos(&self) -> &[Repo] {
        &self.repos
    }

    pub fn repo(&self, id: &Path) -> Option<&Repo> {
        self.repos.iter().find(|repo| repo.id == id)
    }

    pub fn repo_mut(&mut self, id: &Path) -> Option<&mut Repo> {
        self.repos.iter_mut().find(|repo| repo.id == id)
    }

    /// The selected repository, `None` with no repository open.
    pub fn current(&self) -> Option<&Repo> {
        self.repo(self.selected_repo_id.as_deref()?)
    }

    pub fn current_mut(&mut self) -> Option<&mut Repo> {
        let id = self.selected_repo_id.clone()?;
        self.repo_mut(&id)
    }

    pub fn selected_index(&self) -> Option<usize> {
        let id = self.selected_repo_id.as_deref()?;
        self.repos.iter().position(|repo| repo.id == id)
    }

    /// The repositories opened last, most recent first.
    pub fn recent_repo_ids(&self) -> &[PathBuf] {
        &self.recent_repo_ids
    }

    pub fn is_new_tab_open(&self) -> bool {
        self.new_tab_open
    }

    pub fn is_new_tab_selected(&self) -> bool {
        self.new_tab_selected
    }

    /// Applies `action`, returning the refresh it needs.
    pub fn apply(&mut self, action: Action) -> Option<Refresh> {
        match action {
            Action::OpenRepo(found) => {
                self.open_repo(found);
                Some(Refresh::All)
            }
            Action::SelectRepo(index) => {
                self.select_repo_at(index);
                Some(Refresh::All)
            }
            Action::CloseRepo(index) => self.close_repo(index),
            Action::CloseSelectedTab => {
                if self.new_tab_selected {
                    self.close_new_tab();
                    None
                } else {
                    self.close_repo(self.selected_index()?)
                }
            }
            Action::ReopenClosedRepo => {
                let id = self.reopen_closed_repo()?;
                self.select_repo(&id);
                Some(Refresh::All)
            }
            Action::MoveRepo { from, to } => {
                self.move_repo(from, to);
                None
            }
            Action::OpenNewTab => {
                if !self.repos.is_empty() {
                    self.new_tab_open = true;
                    self.new_tab_selected = true;
                }
                None
            }
            Action::CloseNewTab => {
                self.close_new_tab();
                None
            }
            Action::SelectNewTab => {
                self.new_tab_selected = self.new_tab_open;
                None
            }
            Action::SelectTab(switch) => self.select_tab(switch),
            Action::SwitchWorktree(path) => {
                let repo = self.current_mut()?;
                repo.active_worktree_path = (path != repo.id).then_some(path);
                Some(Refresh::All)
            }
            Action::SelectCommits(shas) => {
                self.current_mut()?.selected_commit_shas = shas;
                None
            }
            Action::ScrollLog { start_commit } => {
                self.current_mut()?.start_commit = start_commit;
                None
            }
            Action::SetDiffView(diff_view) => {
                self.current_mut()?.diff_view = diff_view;
                None
            }
            Action::RemoveRecent(id) => {
                self.recent_repo_ids.retain(|recent_id| *recent_id != id);
                None
            }
        }
    }

    /// Closes the selected repository's tab when its folder is gone, selecting the next one; returns its path.
    pub fn close_removed_repo(&mut self) -> Option<PathBuf> {
        let index = self.selected_index()?;
        if self.repos[index].id.exists() {
            return None;
        }
        let id = self.repos[index].id.clone();
        self.remove_repo(index);
        Some(id)
    }

    /// Back to the main worktree when the selected repository's linked worktree folder is gone.
    pub fn leave_removed_worktree(&mut self) {
        if let Some(repo) = self.current_mut()
            && repo
                .active_worktree_path
                .as_ref()
                .is_some_and(|path| !path.exists())
        {
            repo.active_worktree_path = None;
        }
    }

    fn open_repo(&mut self, found: FoundRepository) {
        if self.repo(&found.main_worktree_path).is_none() {
            self.repos.push(Repo::new(&found.main_worktree_path));
        }
        self.select_repo(&found.main_worktree_path);
        self.close_new_tab();
        if let Some(repo) = self.current_mut() {
            repo.active_worktree_path =
                (found.worktree_path != repo.id).then_some(found.worktree_path);
        }
    }

    fn select_repo(&mut self, id: &Path) {
        self.new_tab_selected = false;
        self.selected_repo_id = Some(id.to_path_buf());
        self.recent_repo_ids.retain(|recent_id| recent_id != id);
        self.recent_repo_ids.insert(0, id.to_path_buf());
        self.recent_repo_ids.truncate(RECENT_REPO_COUNT);
    }

    fn select_repo_at(&mut self, index: usize) {
        match self.repos.get(index) {
            Some(repo) => self.select_repo(&repo.id.clone()),
            None => {
                self.new_tab_selected = false;
                self.selected_repo_id = None;
            }
        }
    }

    // The repository selected instead may not have its git data loaded yet.
    fn close_repo(&mut self, index: usize) -> Option<Refresh> {
        let was_selected = self.selected_index() == Some(index);
        self.remove_repo(index);
        (was_selected && !self.repos.is_empty()).then_some(Refresh::All)
    }

    fn remove_repo(&mut self, index: usize) {
        if index >= self.repos.len() {
            return;
        }
        let was_selected = self.selected_index() == Some(index);
        let repo = self.repos.remove(index);
        self.closed_repos.push(ClosedRepo {
            saved: repo.saved(),
            index,
        });
        if was_selected {
            let next_index = index.min(self.repos.len().saturating_sub(1));
            self.selected_repo_id = self.repos.get(next_index).map(|repo| repo.id.clone());
        }
    }

    /// Puts the last closed repository back where it was, unselected; returns its id.
    fn reopen_closed_repo(&mut self) -> Option<PathBuf> {
        let closed = loop {
            let closed = self.closed_repos.pop()?;
            // Skips the ones opened again by hand since.
            if self.repo(&closed.saved.id).is_none() {
                break closed;
            }
        };
        let id = closed.saved.id.clone();
        let index = closed.index.min(self.repos.len());
        self.repos.insert(index, Repo::from_saved(closed.saved));
        Some(id)
    }

    fn move_repo(&mut self, from: usize, to: usize) {
        if from >= self.repos.len() {
            return;
        }
        let repo = self.repos.remove(from);
        self.repos.insert(to.min(self.repos.len()), repo);
    }

    fn close_new_tab(&mut self) {
        self.new_tab_open = false;
        self.new_tab_selected = false;
    }

    /// Repositories' tabs, then the new tab when open.
    fn tab_count(&self) -> usize {
        self.repos.len() + usize::from(self.new_tab_open)
    }

    fn selected_tab_index(&self) -> Option<usize> {
        if self.new_tab_selected {
            Some(self.repos.len())
        } else {
            self.selected_index()
        }
    }

    // Wraps around.
    fn select_tab(&mut self, switch: TabSwitch) -> Option<Refresh> {
        let count = self.tab_count() as isize;
        if count == 0 {
            return None;
        }
        let selected = self.selected_tab_index().map_or(-1, |index| index as isize);
        let index = match switch {
            TabSwitch::Next => selected + 1,
            TabSwitch::Previous => selected - 1,
            TabSwitch::Number(9) => count - 1,
            TabSwitch::Number(digit) => (isize::from(digit) - 1).min(count - 1),
        };
        let tab_index = index.rem_euclid(count);
        if tab_index == selected {
            return None;
        }

        let tab_index = tab_index as usize;
        if tab_index == self.repos.len() {
            self.new_tab_selected = true;
            None
        } else {
            self.select_repo_at(tab_index);
            Some(Refresh::All)
        }
    }
}

/// A repository found from a folder the user picked or dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundRepository {
    pub main_worktree_path: PathBuf,
    /// The worktree the folder is in: the main worktree or a linked one.
    pub worktree_path: PathBuf,
}

/// The repository `path` (a folder or a file) is in, walking up to a folder holding `.git`;
/// `None` when it isn't in one, for the UI to offer `git init`.
pub fn find_repository(path: &Path) -> Option<FoundRepository> {
    let folder = if path.is_file() { path.parent()? } else { path };
    let worktree_path = folder
        .ancestors()
        .find(|folder| folder.join(".git").exists())?;
    let worktree_path = PathBuf::from(gitgud_git::worktree::without_trailing_slash(
        worktree_path.to_str()?,
    ));
    let main_worktree_path = Git::new(&worktree_path)
        .git_dirs()
        .ok()
        .and_then(|dirs| {
            let main_worktree =
                main_worktree_of(dirs.common_dir.to_str()?, worktree_path.to_str()?)?;
            Some(PathBuf::from(main_worktree))
        })
        .unwrap_or_else(|| worktree_path.clone());
    Some(FoundRepository {
        main_worktree_path,
        worktree_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitgud_git::branch::BranchType;

    fn found(path: &str) -> FoundRepository {
        FoundRepository {
            main_worktree_path: path.into(),
            worktree_path: path.into(),
        }
    }

    fn repos_with(ids: &[&str]) -> Repos {
        let mut repos = Repos::default();
        for id in ids {
            repos.apply(Action::OpenRepo(found(id)));
        }
        repos
    }

    fn ids(repos: &Repos) -> Vec<&str> {
        repos
            .repos()
            .iter()
            .map(|repo| repo.id.to_str().unwrap())
            .collect()
    }

    fn selected_id(repos: &Repos) -> Option<&str> {
        repos.current().map(|repo| repo.id.to_str().unwrap())
    }

    fn branch(name: &str, tip_sha: &str, branch_type: BranchType, is_head_pointed: bool) -> Branch {
        Branch {
            name: name.into(),
            upstream: None,
            tip_sha: tip_sha.into(),
            branch_type,
            ref_name: format!("refs/heads/{name}"),
            is_head_pointed,
        }
    }

    fn commit(sha: &str) -> Commit {
        Commit {
            sha: sha.into(),
            ..Commit::default()
        }
    }

    #[test]
    fn opening_a_repo_adds_and_selects_it_once() {
        let mut repos = repos_with(&["/a", "/b"]);

        assert_eq!(
            repos.apply(Action::OpenRepo(found("/a"))),
            Some(Refresh::All)
        );

        assert_eq!(ids(&repos), ["/a", "/b"]);
        assert_eq!(selected_id(&repos), Some("/a"));
        assert_eq!(
            repos.recent_repo_ids(),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        assert_eq!(repos.current().unwrap().name, "a");
        assert_eq!(
            repos.current().unwrap().selected_commit_shas,
            [INDEX_ROW_SHA]
        );
    }

    #[test]
    fn opening_a_linked_worktree_works_in_it() {
        let mut repos = Repos::default();

        repos.apply(Action::OpenRepo(FoundRepository {
            main_worktree_path: "/repo".into(),
            worktree_path: "/repo-feature".into(),
        }));

        let repo = repos.current().unwrap();
        assert_eq!(repo.id, Path::new("/repo"));
        assert_eq!(repo.cwd(), Path::new("/repo-feature"));
        assert!(repo.is_current_worktree(Path::new("/repo-feature")));

        repos.apply(Action::SwitchWorktree("/repo".into()));
        assert_eq!(repos.current().unwrap().active_worktree_path, None);
    }

    #[test]
    fn recent_repos_keep_the_last_seven() {
        let paths: Vec<String> = (0..9).map(|index| format!("/{index}")).collect();
        let repos = repos_with(&paths.iter().map(String::as_str).collect::<Vec<_>>());

        let recent: Vec<&str> = repos
            .recent_repo_ids()
            .iter()
            .map(|id| id.to_str().unwrap())
            .collect();
        assert_eq!(recent, ["/8", "/7", "/6", "/5", "/4", "/3", "/2"]);
    }

    #[test]
    fn closing_the_selected_repo_selects_the_next_one() {
        let mut repos = repos_with(&["/a", "/b", "/c"]);
        repos.apply(Action::SelectRepo(1));

        assert_eq!(repos.apply(Action::CloseRepo(1)), Some(Refresh::All));
        assert_eq!(selected_id(&repos), Some("/c"));

        assert_eq!(repos.apply(Action::CloseRepo(1)), Some(Refresh::All));
        assert_eq!(selected_id(&repos), Some("/a"));

        assert_eq!(repos.apply(Action::CloseRepo(0)), None);
        assert_eq!(selected_id(&repos), None);
    }

    #[test]
    fn closing_another_repo_keeps_the_selection() {
        let mut repos = repos_with(&["/a", "/b", "/c"]);

        assert_eq!(repos.apply(Action::CloseRepo(0)), None);

        assert_eq!(selected_id(&repos), Some("/c"));
        assert_eq!(repos.selected_index(), Some(1));
    }

    #[test]
    fn reopening_puts_the_last_closed_repo_back_in_place() {
        let mut repos = repos_with(&["/a", "/b", "/c"]);
        repos.apply(Action::CloseRepo(1));
        repos.apply(Action::CloseRepo(0));

        repos.apply(Action::ReopenClosedRepo);
        assert_eq!(ids(&repos), ["/a", "/c"]);
        assert_eq!(selected_id(&repos), Some("/a"));

        repos.apply(Action::ReopenClosedRepo);
        assert_eq!(ids(&repos), ["/a", "/b", "/c"]);

        assert_eq!(repos.apply(Action::ReopenClosedRepo), None);
    }

    #[test]
    fn reopening_skips_repos_opened_again_by_hand() {
        let mut repos = repos_with(&["/a", "/b"]);
        repos.apply(Action::CloseRepo(0));
        repos.apply(Action::CloseRepo(0));
        repos.apply(Action::OpenRepo(found("/b")));

        repos.apply(Action::ReopenClosedRepo);

        assert_eq!(ids(&repos), ["/a", "/b"]);
        assert_eq!(repos.apply(Action::ReopenClosedRepo), None);
    }

    #[test]
    fn moving_a_repo_keeps_it_selected() {
        let mut repos = repos_with(&["/a", "/b", "/c"]);
        repos.apply(Action::SelectRepo(0));

        repos.apply(Action::MoveRepo { from: 0, to: 2 });

        assert_eq!(ids(&repos), ["/b", "/c", "/a"]);
        assert_eq!(repos.selected_index(), Some(2));
    }

    #[test]
    fn the_new_tab_opens_only_with_repos() {
        let mut repos = Repos::default();
        repos.apply(Action::OpenNewTab);
        assert!(!repos.is_new_tab_open());

        let mut repos = repos_with(&["/a"]);
        repos.apply(Action::OpenNewTab);
        assert!(repos.is_new_tab_open() && repos.is_new_tab_selected());

        repos.apply(Action::SelectRepo(0));
        assert!(repos.is_new_tab_open() && !repos.is_new_tab_selected());

        repos.apply(Action::OpenRepo(found("/b")));
        assert!(!repos.is_new_tab_open());
    }

    #[test]
    fn ctrl_w_closes_the_new_tab_then_the_repo() {
        let mut repos = repos_with(&["/a", "/b"]);
        repos.apply(Action::OpenNewTab);

        repos.apply(Action::CloseSelectedTab);
        assert!(!repos.is_new_tab_open());
        assert_eq!(ids(&repos), ["/a", "/b"]);

        repos.apply(Action::CloseSelectedTab);
        assert_eq!(ids(&repos), ["/a"]);
    }

    #[test]
    fn tab_switches_wrap_around_through_the_new_tab() {
        let mut repos = repos_with(&["/a", "/b"]);
        repos.apply(Action::OpenNewTab);

        assert_eq!(
            repos.apply(Action::SelectTab(TabSwitch::Next)),
            Some(Refresh::All)
        );
        assert_eq!(selected_id(&repos), Some("/a"));

        assert_eq!(repos.apply(Action::SelectTab(TabSwitch::Previous)), None);
        assert!(repos.is_new_tab_selected());

        repos.apply(Action::SelectTab(TabSwitch::Previous));
        assert_eq!(selected_id(&repos), Some("/b"));
        assert!(!repos.is_new_tab_selected());
    }

    #[test]
    fn ctrl_digits_select_that_tab_and_nine_the_last() {
        let mut repos = repos_with(&["/a", "/b", "/c"]);

        repos.apply(Action::SelectTab(TabSwitch::Number(1)));
        assert_eq!(selected_id(&repos), Some("/a"));

        repos.apply(Action::SelectTab(TabSwitch::Number(8)));
        assert_eq!(selected_id(&repos), Some("/c"));

        repos.apply(Action::SelectTab(TabSwitch::Number(2)));
        repos.apply(Action::SelectTab(TabSwitch::Number(9)));
        assert_eq!(selected_id(&repos), Some("/c"));

        assert_eq!(repos.apply(Action::SelectTab(TabSwitch::Number(3))), None);
    }

    #[test]
    fn saved_repos_keep_the_tabs_without_git_data() {
        let mut repos = repos_with(&["/a", "/b"]);
        repos.apply(Action::SelectCommits(vec!["abc".into()]));
        repos.apply(Action::ScrollLog { start_commit: 40 });
        repos
            .current_mut()
            .unwrap()
            .update_data(|data| data.logs = vec![commit("abc")]);

        let saved = repos.saved();
        let json = serde_json::to_string(&saved).unwrap();
        let restored = Repos::from_saved(serde_json::from_str(&json).unwrap());

        assert_eq!(restored.saved(), saved);
        let repo = restored.current().unwrap();
        assert_eq!(repo.id, Path::new("/b"));
        assert_eq!(repo.selected_commit_shas, ["abc"]);
        assert_eq!(repo.start_commit, 40);
        assert!(repo.data().logs.is_empty());
    }

    #[test]
    fn projections_follow_the_data() {
        let mut repo = Repo::new("/a");
        repo.update_data(|data| {
            data.logs = vec![commit("c2"), commit("c1")];
            data.branches = vec![
                branch("main", "c2", BranchType::Local, true),
                branch("origin/main", "c2", BranchType::Remote, false),
            ];
        });
        repo.selected_commit_shas = vec!["c1".into()];

        assert_eq!(repo.selected_commit_index(), Some(1));
        assert_eq!(repo.head_sha(), Some("c2"));
        let pairs = repo.branch_pairs_at("c2");
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].remote_branch.unwrap().name, "origin/main");

        let revision = repo.revision();
        repo.update_data(|data| data.logs.insert(0, commit("c3")));

        assert!(repo.revision() > revision);
        assert_eq!(repo.selected_commit_index(), Some(2));
    }

    #[test]
    fn selected_commits_follow_the_log_order() {
        let mut repo = Repo::new("/a");
        repo.update_data(|data| data.logs = vec![commit("c3"), commit("c2"), commit("c1")]);
        repo.selected_commit_shas = vec!["c1".into(), "missing".into(), "c3".into()];

        let shas: Vec<&str> = repo
            .selected_commits()
            .iter()
            .map(|commit| commit.sha.as_str())
            .collect();

        assert_eq!(shas, ["c3", "c1"]);
        assert_eq!(repo.selected_commit(), None);
    }

    #[test]
    fn head_sha_falls_back_to_the_detached_head() {
        let mut repo = Repo::new("/a");
        repo.update_data(|data| data.detached_head_sha = Some("c1".into()));

        assert_eq!(repo.head_sha(), Some("c1"));
    }

    #[test]
    fn a_removed_repo_folder_closes_its_tab() {
        let folder = tempfile::tempdir().unwrap();
        let kept = folder.path().join("kept");
        std::fs::create_dir(&kept).unwrap();
        let mut repos = repos_with(&[kept.to_str().unwrap(), "/gone/for/sure"]);

        assert_eq!(
            repos.close_removed_repo(),
            Some(PathBuf::from("/gone/for/sure"))
        );
        assert_eq!(repos.current().unwrap().id, kept);
        assert_eq!(repos.close_removed_repo(), None);
    }

    #[test]
    fn a_removed_linked_worktree_falls_back_to_the_main_one() {
        let mut repos = Repos::default();
        repos.apply(Action::OpenRepo(FoundRepository {
            main_worktree_path: "/repo".into(),
            worktree_path: "/gone/worktree".into(),
        }));

        repos.leave_removed_worktree();

        assert_eq!(repos.current().unwrap().cwd(), Path::new("/repo"));
    }
}
