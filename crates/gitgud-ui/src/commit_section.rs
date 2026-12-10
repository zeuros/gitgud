//! The right panel: the working tree's changes and the commit form, or the selected commit's details.

mod commit_details;
mod commit_form;
mod file_list;
mod file_tree;
pub mod menus;
mod reword_form;
mod working_tree;

use std::collections::HashMap;
use std::path::PathBuf;

use egui::RichText;
use gitgud_core::repos::{Action, INDEX_ROW_SHA, Refresh, Repo};
use gitgud_git::commit::{ChangeSet, Commit, CommitIdentity, CommittedFileChange};
use gitgud_git::commit_files::{commits_files, stash_files};
use gitgud_git::stash::Stash;
use gitgud_git::status::WorkDirStatus;

pub use commit_form::CommitMessage;
pub use working_tree::FileList;

use crate::agent_view::AgentViewRequest;
use crate::app::{UiAction, ViewContext};
use crate::loader::Loader;
use crate::theme;
use commit_details::DetailsAction;
use commit_form::CommitReadiness;
use file_list::FileMenu;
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
    /// The working tree files selected, one or more of a list; a single one is `selected_file`.
    working_selection: Option<working_tree::selection::Selection>,
    /// List or tree, and the collapsed folders, of every file list.
    file_list_view: file_list::FileListView,
    /// Each repository's commit form.
    drafts: HashMap<PathBuf, CommitDraft>,
    changed_files: Loader<ChangeSet>,
    merge_message: Loader<String>,
    /// The repository and commits `selected_file` belongs to.
    selection_owner: (PathBuf, Vec<String>),
    reword_form: reword_form::RewordForm,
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
    menus::show_confirmation(ui, view);
    state.forget_selection_of_others(repo);
    // Picking stops in another repository, or once nothing is staged.
    if view.fixup_picking_repo_id.as_ref() != Some(&repo.id)
        || repo.data().work_dir_status.staged.is_empty()
    {
        *view.fixup_picking_repo_id = None;
    }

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
            show_commits(ui, state, view, repo);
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
            self.working_selection = None;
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
        is_picking_fixup_target: view.fixup_picking_repo_id.is_some(),
    };
    // A file with nothing left to show in its list (discarded, staged) closes its diff.
    if let Some(SelectedFile::WorkingTree { path, list }) = &state.selected_file
        && !is_listed(status, path, *list)
    {
        state.selected_file = None;
    }
    // A diff closed elsewhere (Esc) leaves nothing selected.
    if let Some(single) = state
        .working_selection
        .as_ref()
        .and_then(|selection| selection.single_path().map(|path| (selection.list, path)))
        && !matches!(&state.selected_file,
            Some(SelectedFile::WorkingTree { path, list }) if (*list, path.as_str()) == single)
    {
        state.working_selection = None;
    }
    let mut form = commit_form::FormResponse::default();
    let mut row_menu = |menu: FileMenu, files: &[&_], list| match menu {
        FileMenu::Context(response) => {
            menus::working_tree_file_menu(response, repo, files, list, view);
        }
        FileMenu::Shortcuts(ui) => menus::working_tree_file_shortcuts(ui, repo, files, list, view),
    };
    let actions = working_tree::show(
        ui,
        status,
        state.working_selection.as_ref(),
        &mut state.file_list_view,
        &mut row_menu,
        |ui| {
            form = commit_form::show(ui, &mut draft.message, readiness);
        },
    );

    if form.toggled_amend {
        let head_message = head_sha
            .and_then(|sha| repo.commit(sha))
            .map(|commit| CommitMessage::new(&commit.summary, &commit.body));
        draft.toggle_amend(head_message);
    }
    if form.toggled_fixup_picking {
        *view.fixup_picking_repo_id = match view.fixup_picking_repo_id {
            Some(_) => None,
            None => Some(repo.id.clone()),
        };
        // The log shows, to click the commit in.
        state.selected_file = None;
        *view.agent_view_request = Some(AgentViewRequest::Close);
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
            WorkingTreeAction::Select { path, list, click } => {
                state.working_selection = working_tree::selection::clicked(
                    state.working_selection.as_ref(),
                    list,
                    &path,
                    click,
                );
                // One file shows its diff, several or none close it.
                state.selected_file = state.working_selection.as_ref().and_then(|selection| {
                    selection
                        .single_path()
                        .map(|path| SelectedFile::WorkingTree {
                            path: path.to_string(),
                            list,
                        })
                });
            }
            action => {
                if let Some(steps) = working_tree::git_steps(&action) {
                    view.actions.push(UiAction::GitSteps {
                        steps,
                        refresh: Refresh::Status,
                    });
                }
            }
        }
    }
}

fn is_listed(status: &WorkDirStatus, path: &str, list: FileList) -> bool {
    let files = match list {
        FileList::Conflicted => &status.conflicted,
        FileList::Unstaged => &status.unstaged,
        FileList::Staged => &status.staged,
    };
    files.iter().any(|file| file.path == path)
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
fn show_changed_files(
    ui: &mut egui::Ui,
    state: &mut CommitSection,
    view: &mut ViewContext,
    repo: &Repo,
) {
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
                // Before the right-to-left toggle, which takes the rest of the row.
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
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    file_list::view_toggle(ui, &mut state.file_list_view);
                });
            });
            file_list::committed_files(
                ui,
                &change_set.files,
                &mut state.file_list_view,
                selected_path.as_deref(),
                |menu, file| match menu {
                    FileMenu::Context(response) => {
                        menus::committed_file_menu(response, repo, file, view);
                    }
                    FileMenu::Shortcuts(ui) => {
                        menus::committed_file_shortcuts(ui, repo, file, view)
                    }
                },
            )
            .cloned()
        }
    };
    if let Some(file) = clicked {
        // Clicking the file already shown closes its diff.
        let is_shown = state.selected_committed_path() == Some(file.path.as_str());
        state.selected_file = (!is_shown).then_some(SelectedFile::Committed(file));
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
    let reword_form = &mut state.reword_form;
    let action = commit_details::commit_details(
        ui,
        commit,
        |ui| reword_form::show(ui, reword_form, view, commit),
        |sha| repo.log_index_of(sha).is_some(),
    );
    ui.separator();
    show_changed_files(ui, state, view, repo);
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
                        RichText::new(gitgud_git::commit::short(parent_sha))
                            .monospace()
                            .color(palette.primary),
                    ),
                )
                .on_hover_text(parent_sha);
            if link.clicked() {
                action = Some(DetailsAction::SelectCommit(parent_sha.clone()));
            }
        });
    }
    ui.separator();
    show_changed_files(ui, state, view, repo);
    select_commit(view, action);
}

fn show_commits(ui: &mut egui::Ui, state: &mut CommitSection, view: &mut ViewContext, repo: &Repo) {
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
    show_changed_files(ui, state, view, repo);
}

#[cfg(test)]
mod tests;
