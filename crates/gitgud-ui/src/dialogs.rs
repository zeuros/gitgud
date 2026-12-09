//! Modal dialogs: one open at a time, over the window. Views open one with [`ViewContext::open_dialog`].

pub mod add_remote;
pub mod behind_remote;
pub mod clone_repo;
pub mod create_worktree;
pub mod diverged_branch;
pub mod edit_remote;
pub mod fixup;
pub mod form;
pub mod git_job;
pub mod init_repo;
pub mod interactive_rebase;
pub mod lfs_setup;
pub mod new_agent;
pub mod prompt;
pub mod set_upstream;
pub mod settings;
pub mod shell_history;
pub mod sign_in;
pub mod squash;

use gitgud_core::repos::Refresh;

use crate::app::ViewContext;

pub enum Dialog {
    Prompt(prompt::Prompt),
    AddRemote(add_remote::AddRemote),
    EditRemote(edit_remote::EditRemote),
    SetUpstream(set_upstream::SetUpstream),
    CreateWorktree(create_worktree::CreateWorktree),
    CloneRepo(clone_repo::CloneRepo),
    InitRepo(init_repo::InitRepo),
    BehindRemote(behind_remote::BehindRemote),
    DivergedBranch(diverged_branch::DivergedBranch),
    InteractiveRebase(interactive_rebase::InteractiveRebase),
    Squash(squash::Squash),
    Fixup(fixup::Fixup),
    /// Git work started from a menu, its spinner shown until it ends.
    GitJob {
        title: String,
        job: git_job::GitJob,
    },
    SignIn(sign_in::SignIn),
    Settings(settings::SettingsDialog),
    ShellHistory(shell_history::ShellHistory),
    NewAgent(new_agent::NewAgent),
    LfsSetup(lfs_setup::LfsSetupDialog),
}

impl Dialog {
    pub fn title(&self) -> String {
        match self {
            Dialog::Prompt(dialog) => dialog.title(),
            Dialog::AddRemote(_) => "Add remote".into(),
            Dialog::EditRemote(dialog) => dialog.title(),
            Dialog::SetUpstream(dialog) => dialog.title(),
            Dialog::CreateWorktree(_) => "Create worktree".into(),
            Dialog::CloneRepo(_) => "Clone repository".into(),
            Dialog::InitRepo(_) => "Not a git repository".into(),
            Dialog::BehindRemote(_) => "Push rejected".into(),
            Dialog::DivergedBranch(_) => "Branch has diverged".into(),
            Dialog::InteractiveRebase(dialog) => dialog.title(),
            Dialog::Squash(dialog) => dialog.title(),
            Dialog::Fixup(dialog) => dialog.title(),
            Dialog::GitJob { title, .. } => title.clone(),
            Dialog::SignIn(dialog) => dialog.title(),
            Dialog::Settings(_) => "Settings".into(),
            Dialog::ShellHistory(_) => "Git command history".into(),
            Dialog::NewAgent(_) => "New worktree agent".into(),
            Dialog::LfsSetup(_) => "Git LFS isn't set up".into(),
        }
    }

    pub fn width(&self) -> f32 {
        match self {
            Dialog::InteractiveRebase(_) => 850.0,
            Dialog::ShellHistory(_) => 700.0,
            Dialog::Squash(_)
            | Dialog::NewAgent(_)
            | Dialog::CreateWorktree(_)
            | Dialog::LfsSetup(_) => 540.0,
            _ => 440.0,
        }
    }

    /// Draws the dialog's content; returns true once it's done and should close.
    fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        match self {
            Dialog::Prompt(dialog) => dialog.show(ui, view),
            Dialog::AddRemote(dialog) => dialog.show(ui, view),
            Dialog::EditRemote(dialog) => dialog.show(ui, view),
            Dialog::SetUpstream(dialog) => dialog.show(ui, view),
            Dialog::CreateWorktree(dialog) => dialog.show(ui, view),
            Dialog::CloneRepo(dialog) => dialog.show(ui, view),
            Dialog::InitRepo(dialog) => dialog.show(ui, view),
            Dialog::BehindRemote(dialog) => dialog.show(ui, view),
            Dialog::DivergedBranch(dialog) => dialog.show(ui, view),
            Dialog::InteractiveRebase(dialog) => dialog.show(ui, view),
            Dialog::Squash(dialog) => dialog.show(ui, view),
            Dialog::Fixup(dialog) => dialog.show(ui, view),
            Dialog::GitJob { job, .. } => job.show(ui, view).is_some(),
            Dialog::SignIn(dialog) => dialog.show(ui, view),
            Dialog::Settings(dialog) => dialog.show(ui, view),
            Dialog::ShellHistory(dialog) => dialog.show(ui, view),
            Dialog::NewAgent(dialog) => dialog.show(ui, view),
            Dialog::LfsSetup(dialog) => dialog.show(ui, view),
        }
    }
}

/// The open dialog.
#[derive(Default)]
pub struct Dialogs {
    pub open: Option<Dialog>,
}

/// Draws the open dialog in a modal; Escape, a click outside or its close button closes it.
pub fn show(ui: &mut egui::Ui, state: &mut Dialogs, view: &mut ViewContext) {
    let Some(dialog) = &mut state.open else {
        return;
    };
    let mut is_done = false;
    let modal = crate::theme::modal(ui.ctx(), egui::Id::unique("dialog")).show(ui.ctx(), |ui| {
        ui.set_width(dialog.width());
        ui.horizontal(|ui| {
            ui.heading(dialog.title());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(crate::fonts::CLOSE).frame(false))
                    .on_hover_text("Close")
                    .clicked()
                {
                    is_done = true;
                }
            });
        });
        ui.separator();
        is_done |= dialog.show(ui, view);
    });
    if is_done || modal.should_close() {
        if let Some(Dialog::Settings(settings)) = &mut state.open {
            settings.close(view);
        }
        state.open = None;
    }
}

/// A dialog that answers a failed git action: signing in, or a push rejected because the branch is behind.
pub fn on_git_failed(args: &[String], refresh: &Refresh, error: &str) -> Option<Dialog> {
    sign_in::on_git_failed(args, refresh, error)
        .map(Dialog::SignIn)
        .or_else(|| behind_remote::on_git_failed(args, error).map(Dialog::BehindRemote))
}
