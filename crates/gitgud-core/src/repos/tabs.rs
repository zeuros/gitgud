//! The open repositories: tabs, selection, and applying the UI's actions.

use super::*;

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
