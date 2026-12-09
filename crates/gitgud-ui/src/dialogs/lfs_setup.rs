//! A repository opened that uses Git LFS without git-lfs set up: the commands that set it up, run for the user
//! once git-lfs is installed.

use std::path::PathBuf;

use egui::RichText;
use gitgud_git::Git;
use gitgud_git::lfs::{LfsSetup, missing_setup};

use super::form::{Task, button_row, error_label, progress_label};
use super::git_job::{GitJob, filled_button};
use crate::app::ViewContext;
use crate::toasts::Toast;

const SET_UP_COMMANDS: [&str; 2] = ["git lfs install", "git lfs pull"];
const INSTALL_PAGE_URL: &str = "https://git-lfs.com";

/// Checks a repository just opened, on a worker thread.
pub struct LfsCheck {
    worktree_path: PathBuf,
    task: Task<Option<LfsSetup>>,
}

impl LfsCheck {
    pub fn start(ctx: &egui::Context, worktree_path: PathBuf) -> Self {
        let git = Git::new(&worktree_path);
        let task = Task::spawn(ctx, move || missing_setup(&git).ok().flatten());
        Self {
            worktree_path,
            task,
        }
    }

    /// Once the check ended: the dialog to open, if the repository needs LFS set up.
    pub fn result(&self) -> Option<Option<LfsSetupDialog>> {
        let setup = self.task.result()?;
        Some(setup.map(|setup| LfsSetupDialog::new(self.worktree_path.clone(), setup)))
    }
}

pub struct LfsSetupDialog {
    worktree_path: PathBuf,
    setup: LfsSetup,
    install_command: Option<&'static str>,
    checking: Option<Task<Option<LfsSetup>>>,
    job: Option<GitJob>,
    error: Option<String>,
}

impl LfsSetupDialog {
    pub fn new(worktree_path: PathBuf, setup: LfsSetup) -> Self {
        Self {
            worktree_path,
            setup,
            install_command: install_command(std::env::consts::OS, &host_os_release()),
            checking: None,
            job: None,
            error: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(job) = &mut self.job {
            return job.show(ui, view).is_some();
        }
        if let Some(setup) = self.checking.as_ref().and_then(Task::result) {
            self.checking = None;
            match setup {
                None => {
                    view.toasts.push(Toast::success("Git LFS is set up"));
                    return true;
                }
                Some(LfsSetup::NotInstalled) => {
                    self.error = Some("git-lfs still isn't installed".into());
                }
                Some(setup) => self.setup = setup,
            }
        }

        ui.label(match self.setup {
            LfsSetup::NotInstalled => {
                "This repository stores files with Git LFS, but git-lfs isn't installed: those files are \
                 pointers instead of their content. Install it, then set it up in a terminal:"
            }
            LfsSetup::FilterMissing => {
                "This repository stores files with Git LFS, but git-lfs isn't set up for git: those files are \
                 pointers instead of their content. Set it up and download them:"
            }
        });
        ui.add_space(4.0);
        if self.setup == LfsSetup::NotInstalled {
            match self.install_command {
                Some(command) => command_row(ui, command),
                None => {
                    ui.horizontal(|ui| {
                        ui.label("Install it from");
                        ui.hyperlink(INSTALL_PAGE_URL);
                    });
                }
            }
        }
        for command in SET_UP_COMMANDS {
            command_row(ui, command);
        }

        if self.checking.is_some() {
            progress_label(ui, "Checking…");
        } else if let Some(error) = &self.error {
            error_label(ui, error);
        }
        ui.add_space(8.0);
        let mut is_done = false;
        button_row(ui, |ui| {
            let palette = crate::theme::palette(ui);
            let (label, hint) = match self.setup {
                LfsSetup::NotInstalled => {
                    ("Check again", "Checks whether git-lfs is installed now")
                }
                LfsSetup::FilterMissing => ("Set up", "Runs git lfs install, then git lfs pull"),
            };
            let button = filled_button(ui, label, palette.primary);
            if ui
                .add_enabled(self.checking.is_none(), button)
                .on_hover_text(hint)
                .clicked()
            {
                self.error = None;
                match self.setup {
                    LfsSetup::NotInstalled => self.check_again(ui.ctx()),
                    LfsSetup::FilterMissing => self.set_up(ui.ctx()),
                }
            }
            is_done = ui.add(egui::Button::new("Not now").frame(false)).clicked();
        });
        is_done
    }

    fn check_again(&mut self, ctx: &egui::Context) {
        let git = Git::new(&self.worktree_path);
        self.checking = Some(Task::spawn(ctx, move || missing_setup(&git).ok().flatten()));
    }

    fn set_up(&mut self, ctx: &egui::Context) {
        let git = Git::new(&self.worktree_path);
        self.job = Some(GitJob::start(
            ctx,
            "Setting up Git LFS and downloading its files…",
            "Git LFS is set up",
            "Couldn't set up Git LFS",
            move || {
                git.run(&["lfs", "install"])?;
                git.run(&["lfs", "pull"])?;
                Ok(())
            },
        ));
    }
}

/// A command in monospace, with a button copying it.
fn command_row(ui: &mut egui::Ui, command: &str) {
    ui.horizontal(|ui| {
        egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .corner_radius(4.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 32.0);
                ui.label(RichText::new(command).monospace());
            });
        if ui
            .add(egui::Button::new(crate::fonts::COPY).frame(false))
            .on_hover_text("Copy")
            .clicked()
        {
            ui.ctx().copy_text(command.to_string());
        }
    });
}

/// The host's `os-release`: inside Flatpak, the sandbox's own one is the runtime's.
fn host_os_release() -> String {
    ["/run/host/os-release", "/etc/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// The command installing git-lfs on `os` (`std::env::consts::OS`), its Linux distribution read from `os_release`;
/// `None` when it's unknown.
pub fn install_command(os: &str, os_release: &str) -> Option<&'static str> {
    match os {
        "macos" => return Some("brew install git-lfs"),
        "windows" => return Some("winget install GitHub.GitLFS"),
        _ => {}
    }
    let distribution_ids = os_release
        .lines()
        .filter_map(|line| line.strip_prefix("ID=").or(line.strip_prefix("ID_LIKE=")))
        .flat_map(|value| value.trim_matches('"').split_whitespace());
    for id in distribution_ids {
        let command = match id {
            "fedora" | "rhel" | "centos" => "sudo dnf install git-lfs",
            "debian" | "ubuntu" => "sudo apt install git-lfs",
            "arch" => "sudo pacman -S git-lfs",
            "suse" | "opensuse" => "sudo zypper install git-lfs",
            "alpine" => "sudo apk add git-lfs",
            _ => continue,
        };
        return Some(command);
    }
    None
}

#[cfg(test)]
mod tests;
