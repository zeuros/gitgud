//! The right panel: the working tree's changes and the commit form, or the selected commit's details.

mod commit_details;
mod commit_form;
mod file_list;
mod working_tree;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use egui::RichText;
use gitgud_core::repos::{Action, INDEX_ROW_SHA, Refresh, Repo};
use gitgud_git::commit::{ChangeSet, Commit, CommitIdentity, CommittedFileChange};
use gitgud_git::commit_files::{commits_files, stash_files};
use gitgud_git::stash::Stash;

pub use commit_form::CommitMessage;
pub use working_tree::FileList;

use crate::app::ViewContext;
use crate::theme;
use commit_details::DetailsAction;
use commit_form::CommitReadiness;
use working_tree::WorkingTreeAction;

/// The file whose diff is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum SelectedFile {
    WorkingTree { path: String, list: FileList },
    Committed(CommittedFileChange),
}

/// The view's state kept between frames.
#[derive(Default)]
pub struct CommitSection {
    pub selected_file: Option<SelectedFile>,
    /// Each repository's commit form.
    drafts: HashMap<PathBuf, CommitDraft>,
    changed_files: Loader<ChangeSet>,
    merge_message: Loader<String>,
    /// The repository and commits `selected_file` belongs to.
    selection_owner: (PathBuf, Vec<String>),
}

/// A value read off the UI thread, for the last key asked.
struct Loader<T> {
    key: Option<String>,
    result: Option<Result<T, String>>,
    receiver: Option<Receiver<Result<T, String>>>,
}

impl<T> Default for Loader<T> {
    fn default() -> Self {
        Self {
            key: None,
            result: None,
            receiver: None,
        }
    }
}

impl<T: Send + 'static> Loader<T> {
    fn is_for(&self, key: &str) -> bool {
        self.key.as_deref() == Some(key)
    }

    /// Starts `load` on a worker thread, dropping what was loaded for another key.
    fn load(
        &mut self,
        ctx: &egui::Context,
        key: String,
        load: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) {
        let (sender, receiver) = channel();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(load());
            repaint_ctx.request_repaint();
        });
        *self = Self {
            key: Some(key),
            result: None,
            receiver: Some(receiver),
        };
    }

    /// The value once loaded.
    fn result(&mut self) -> Option<&Result<T, String>> {
        if let Some(result) = self
            .receiver
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        {
            self.result = Some(result);
            self.receiver = None;
        }
        self.result.as_ref()
    }
}

/// A commit started from the form, until HEAD moves (it succeeded) or git ends without moving it.
#[derive(Clone, Debug, PartialEq)]
struct PendingCommit {
    head_sha: Option<String>,
    saw_git_running: bool,
}

/// A repository's commit form.
#[derive(Clone, Debug, Default, PartialEq)]
struct CommitDraft {
    message: CommitMessage,
    is_amending: bool,
    /// What was typed before amending, back once amending stops.
    message_before_amend: Option<CommitMessage>,
    /// What was typed before an operation preset its message, back once it ends.
    message_before_operation: Option<CommitMessage>,
    pending_commit: Option<PendingCommit>,
}

impl CommitDraft {
    /// Amending starts from the last commit's message and ends on what was typed before.
    fn toggle_amend(&mut self, head_message: Option<CommitMessage>) {
        if self.is_amending {
            self.message = self.message_before_amend.take().unwrap_or_default();
            self.is_amending = false;
        } else if let Some(head_message) = head_message {
            self.message_before_amend = Some(std::mem::replace(&mut self.message, head_message));
            self.is_amending = true;
        }
    }

    fn start_commit(&mut self, head_sha: Option<&str>) {
        self.pending_commit = Some(PendingCommit {
            head_sha: head_sha.map(str::to_string),
            saw_git_running: false,
        });
    }

    /// Clears the form once the pending commit moved HEAD; keeps it when git ended without moving it.
    fn follow_pending_commit(&mut self, head_sha: Option<&str>, is_git_running: bool) {
        let Some(pending) = &mut self.pending_commit else {
            return;
        };
        if pending.head_sha.as_deref() != head_sha {
            self.message = if self.is_amending {
                self.message_before_amend.take().unwrap_or_default()
            } else {
                CommitMessage::default()
            };
            self.is_amending = false;
            self.pending_commit = None;
        } else if is_git_running {
            pending.saw_git_running = true;
        } else if pending.saw_git_running {
            self.pending_commit = None;
        }
    }

    /// An operation stopped on a conflict: its message replaces the typed one.
    fn preset_operation_message(&mut self, merge_msg: &str) {
        let message = commit_form::message_from_merge_msg(merge_msg);
        self.message_before_operation = Some(std::mem::replace(&mut self.message, message));
    }

    fn end_operation(&mut self) {
        if let Some(message) = self.message_before_operation.take() {
            self.message = message;
        }
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut CommitSection, view: &mut ViewContext) {
    let repos = view.repos;
    let Some(repo) = repos.current() else {
        return;
    };
    state.forget_selection_of_others(repo);

    let shas = &repo.selected_commit_shas;
    if shas.first().map(String::as_str) == Some(INDEX_ROW_SHA) {
        show_working_tree(ui, state, view, repo);
        return;
    }
    let frame = egui::Frame::new().inner_margin(egui::Margin::same(8));
    frame.show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        if let Some(stash) = repo.selected_stash() {
            show_stash(ui, state, view, repo, stash);
        } else if let Some(commit) = repo.selected_commit() {
            show_commit(ui, state, view, repo, commit);
        } else if shas.len() > 1 {
            show_commits(ui, state, repo);
        } else {
            ui.weak("No commit selected");
        }
    });
}

impl CommitSection {
    /// The selected file belongs to one repository and commit selection.
    fn forget_selection_of_others(&mut self, repo: &Repo) {
        let (repo_id, shas) = &self.selection_owner;
        if *repo_id != repo.id || *shas != repo.selected_commit_shas {
            self.selected_file = None;
            self.selection_owner = (repo.id.clone(), repo.selected_commit_shas.clone());
        }
    }

    fn selected_committed_path(&self) -> Option<&str> {
        match &self.selected_file {
            Some(SelectedFile::Committed(file)) => Some(file.path.as_str()),
            _ => None,
        }
    }
}

fn run_git(view: &mut ViewContext, args: &[String], refresh: Refresh) {
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    view.git(&arg_refs, refresh);
}

fn show_working_tree(
    ui: &mut egui::Ui,
    state: &mut CommitSection,
    view: &mut ViewContext,
    repo: &Repo,
) {
    let data = repo.data();
    let status = &data.work_dir_status;
    let head_sha = repo.head_sha();
    let draft = state.drafts.entry(repo.id.clone()).or_default();
    draft.follow_pending_commit(head_sha, view.is_refreshing);

    if data.operation_in_progress.is_some() {
        if draft.message_before_operation.is_none() {
            let key = format!("{}\0{:?}", repo.cwd().display(), data.operation_in_progress);
            if !state.merge_message.is_for(&key) {
                let git = repo.git();
                state.merge_message.load(ui.ctx(), key, move || {
                    let path = git
                        .git_path("MERGE_MSG")
                        .map_err(|error| error.to_string())?;
                    std::fs::read_to_string(path).map_err(|error| error.to_string())
                });
            }
            if let Some(Ok(merge_msg)) = state.merge_message.result() {
                draft.preset_operation_message(merge_msg);
            }
        }
    } else {
        draft.end_operation();
        state.merge_message = Loader::default();
    }

    let readiness = CommitReadiness {
        staged_count: status.staged.len(),
        conflicted_count: status.conflicted.len(),
        has_head: head_sha.is_some(),
        is_amending: draft.is_amending,
    };
    let selected = match &state.selected_file {
        Some(SelectedFile::WorkingTree { path, list }) => Some((path.as_str(), *list)),
        _ => None,
    };
    let mut form = commit_form::FormResponse::default();
    let actions = working_tree::show(ui, status, selected, |ui| {
        form = commit_form::show(ui, &mut draft.message, readiness);
    });

    if form.toggled_amend {
        let head_message = head_sha
            .and_then(|sha| repo.commit(sha))
            .map(|commit| CommitMessage::new(&commit.summary, &commit.body));
        draft.toggle_amend(head_message);
    }
    if form.committed {
        run_git(
            view,
            &commit_form::commit_args(&draft.message, draft.is_amending),
            Refresh::All,
        );
        draft.start_commit(head_sha);
    }
    for action in actions {
        match action {
            WorkingTreeAction::Select { path, list } => {
                state.selected_file = Some(SelectedFile::WorkingTree { path, list });
            }
            action => {
                if let Some(args) = working_tree::git_args(&action) {
                    run_git(view, &args, Refresh::Status);
                }
            }
        }
    }
}

/// Loads the files changed by `shas` (oldest first), or by the stash `stash_sha`.
fn load_changed_files(
    ctx: &egui::Context,
    state: &mut CommitSection,
    repo: &Repo,
    shas: Vec<String>,
    stash_sha: Option<String>,
) {
    let key = format!(
        "{}\0{}\0{}",
        repo.cwd().display(),
        stash_sha.as_deref().unwrap_or_default(),
        shas.join(",")
    );
    if state.changed_files.is_for(&key) {
        return;
    }
    let git = repo.git();
    state.changed_files.load(ctx, key, move || {
        let change_set = match stash_sha {
            Some(stash_sha) => stash_files(&git, &stash_sha),
            None => {
                let sha_refs: Vec<&str> = shas.iter().map(String::as_str).collect();
                commits_files(&git, &sha_refs)
            }
        };
        change_set.map_err(|error| error.to_string())
    });
}

/// The loaded files, a spinner while they load; a click selects one.
fn show_changed_files(ui: &mut egui::Ui, state: &mut CommitSection) {
    let palette = theme::palette(ui);
    let selected_path = state.selected_committed_path().map(str::to_string);
    let clicked = match state.changed_files.result() {
        None => {
            ui.add(egui::Spinner::new());
            None
        }
        Some(Err(error)) => {
            ui.label(RichText::new(error).color(palette.danger));
            None
        }
        Some(Ok(change_set)) => {
            ui.horizontal(|ui| {
                let file_word = if change_set.files.len() == 1 {
                    "file"
                } else {
                    "files"
                };
                ui.strong(format!("{} {file_word} changed", change_set.files.len()));
                if change_set.lines_added + change_set.lines_deleted > 0 {
                    ui.label(
                        RichText::new(format!("+{}", change_set.lines_added))
                            .color(palette.success),
                    );
                    ui.label(
                        RichText::new(format!("−{}", change_set.lines_deleted))
                            .color(palette.danger),
                    );
                }
            });
            file_list::committed_files(ui, &change_set.files, selected_path.as_deref()).cloned()
        }
    };
    if let Some(file) = clicked {
        state.selected_file = Some(SelectedFile::Committed(file));
    }
}

fn select_commit(view: &mut ViewContext, action: Option<DetailsAction>) {
    if let Some(DetailsAction::SelectCommit(sha)) = action {
        view.act(Action::SelectCommits(vec![sha]));
    }
}

fn show_commit(
    ui: &mut egui::Ui,
    state: &mut CommitSection,
    view: &mut ViewContext,
    repo: &Repo,
    commit: &Commit,
) {
    load_changed_files(ui.ctx(), state, repo, vec![commit.sha.clone()], None);
    let action = commit_details::commit_details(ui, commit, |sha| repo.log_index_of(sha).is_some());
    ui.separator();
    show_changed_files(ui, state);
    select_commit(view, action);
}

fn show_stash(
    ui: &mut egui::Ui,
    state: &mut CommitSection,
    view: &mut ViewContext,
    repo: &Repo,
    stash: &Stash,
) {
    load_changed_files(ui.ctx(), state, repo, Vec::new(), Some(stash.sha.clone()));
    let palette = theme::palette(ui);
    let mut action = None;
    ui.horizontal(|ui| {
        ui.strong(format!("Stash {}:", stash.stash_ref));
        if let Some(index_sha) = stash.index_sha() {
            commit_details::copyable_sha(ui, index_sha);
        }
    });
    ui.separator();
    ui.add(
        egui::Label::new(
            RichText::new(&stash.summary)
                .strong()
                .color(palette.text_strong),
        )
        .wrap(),
    );
    let author = CommitIdentity {
        name: stash.author_name.clone(),
        email: stash.author_email.clone(),
        date_seconds: stash.author_timestamp,
        timezone_offset_minutes: 0,
    };
    commit_details::identity_card(ui, &author, None);
    if let Some(parent_sha) = stash.parent_shas.first() {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Stashed on:").color(palette.text_muted));
            let in_log = repo.log_index_of(parent_sha).is_some();
            let link = ui
                .add_enabled(
                    in_log,
                    egui::Link::new(
                        RichText::new(gitgud_git::commit::short(parent_sha)).monospace(),
                    ),
                )
                .on_hover_text(parent_sha);
            if link.clicked() {
                action = Some(DetailsAction::SelectCommit(parent_sha.clone()));
            }
        });
    }
    ui.separator();
    show_changed_files(ui, state);
    select_commit(view, action);
}

fn show_commits(ui: &mut egui::Ui, state: &mut CommitSection, repo: &Repo) {
    let commits = repo.selected_commits();
    // The log lists the newest first; the files are read oldest first.
    let shas: Vec<String> = commits
        .iter()
        .rev()
        .map(|commit| commit.sha.clone())
        .collect();
    load_changed_files(ui.ctx(), state, repo, shas, None);
    commit_details::commits_overview(ui, &commits);
    ui.separator();
    show_changed_files(ui, state);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(summary: &str) -> CommitDraft {
        CommitDraft {
            message: CommitMessage::new(summary, ""),
            ..CommitDraft::default()
        }
    }

    #[test]
    fn amending_starts_from_the_last_commit_and_ends_on_the_typed_message() {
        let mut draft = draft("typed");
        draft.toggle_amend(Some(CommitMessage::new("last", "body")));
        assert!(draft.is_amending);
        assert_eq!(draft.message, CommitMessage::new("last", "body"));
        draft.toggle_amend(None);
        assert!(!draft.is_amending);
        assert_eq!(draft.message, CommitMessage::new("typed", ""));
    }

    #[test]
    fn cannot_amend_without_a_last_commit() {
        let mut draft = draft("typed");
        draft.toggle_amend(None);
        assert!(!draft.is_amending);
    }

    #[test]
    fn a_commit_moving_head_clears_the_form() {
        let mut draft = draft("Fix");
        draft.start_commit(Some("aaa"));
        draft.follow_pending_commit(Some("aaa"), true);
        assert_eq!(draft.message.summary, "Fix");
        draft.follow_pending_commit(Some("bbb"), true);
        assert_eq!(draft.message, CommitMessage::default());
        assert_eq!(draft.pending_commit, None);
    }

    #[test]
    fn an_amend_moving_head_restores_the_typed_message() {
        let mut draft = draft("typed");
        draft.toggle_amend(Some(CommitMessage::new("last", "")));
        draft.start_commit(Some("aaa"));
        draft.follow_pending_commit(Some("bbb"), false);
        assert!(!draft.is_amending);
        assert_eq!(draft.message.summary, "typed");
    }

    #[test]
    fn a_failed_commit_keeps_the_form() {
        let mut draft = draft("Fix");
        draft.start_commit(Some("aaa"));
        draft.follow_pending_commit(Some("aaa"), true);
        draft.follow_pending_commit(Some("aaa"), false);
        assert_eq!(draft.pending_commit, None);
        assert_eq!(draft.message.summary, "Fix");
        // A later commit made outside the app leaves the form alone.
        draft.follow_pending_commit(Some("ccc"), false);
        assert_eq!(draft.message.summary, "Fix");
    }

    #[test]
    fn an_operation_presets_its_message_until_it_ends() {
        let mut draft = draft("typed");
        draft.preset_operation_message("Merge branch 'topic'\n# Conflicts:\n");
        assert_eq!(draft.message.summary, "Merge branch 'topic'");
        draft.end_operation();
        assert_eq!(draft.message.summary, "typed");
    }
}
