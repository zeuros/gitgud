//! A repository's data and the projections the views read.

use super::*;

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

    /// Counts the changes to everything but the status: the log, branches, tags… and their projections.
    pub fn log_revision(&self) -> u64 {
        self.log_revision
    }

    pub fn update_data(&mut self, update: impl FnOnce(&mut RepoData)) {
        update(&mut self.data);
        self.revision += 1;
        self.log_revision += 1;
        self.projections = Projections::default();
    }

    /// Changes the working tree's status only: the projections, all of the log and branches, are kept.
    pub fn update_status(
        &mut self,
        work_dir_status: WorkDirStatus,
        operation_in_progress: Option<GitOperation>,
    ) {
        self.data.work_dir_status = work_dir_status;
        self.data.operation_in_progress = operation_in_progress;
        self.revision += 1;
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
        head_sha(&self.data.branches, self.data.detached_head_sha.as_deref())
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

    fn log_index_by_sha(&self) -> &HashMap<String, usize> {
        let logs = &self.data.logs;
        self.projections
            .log_index_by_sha
            .get_or_init(|| gitgud_git::log::index_by_sha(logs))
    }

    /// The log with its cached index by SHA, for ancestry walks.
    pub fn indexed_log(&self) -> IndexedLog<'_> {
        IndexedLog::with_index(&self.data.logs, self.log_index_by_sha())
    }

    pub fn log_index_of(&self, sha: &str) -> Option<usize> {
        self.log_index_by_sha().get(sha).copied()
    }

    /// Each commit's search text: loaded with the log, else computed on first read (a log set without them).
    pub fn log_search_texts(&self) -> &[String] {
        if self.data.log_search_texts.len() == self.data.logs.len() {
            return &self.data.log_search_texts;
        }
        self.projections
            .log_search_texts
            .get_or_init(|| crate::log_search::search_texts(&self.data.logs))
    }

    /// The log's graph, with the working tree's row or without: laid out with the log, else on first read (a log set
    /// without it).
    pub fn log_graph(&self, work_in_progress: bool) -> &GraphLayout {
        let graphs = if self.data.log_graphs.fit(self.data.logs.len()) {
            &self.data.log_graphs
        } else {
            self.projections
                .log_graphs
                .get_or_init(|| layout_log_graphs(&self.data.logs, self.head_sha()))
        };
        graphs.get(work_in_progress)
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
        self.stash_shown_at(self.selected_commit_sha()?)
    }

    /// The stash whose row is the commit `sha`: the log shows a stash as its index commit.
    pub fn stash_shown_at(&self, sha: &str) -> Option<&Stash> {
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

    pub(super) fn saved(&self) -> SavedRepo {
        SavedRepo {
            id: self.id.clone(),
            name: self.name.clone(),
            active_worktree_path: self.active_worktree_path.clone(),
            selected_commit_shas: self.selected_commit_shas.clone(),
            start_commit: self.start_commit,
            diff_view: self.diff_view,
        }
    }

    pub(super) fn from_saved(saved: SavedRepo) -> Self {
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

pub(super) fn folder_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}
