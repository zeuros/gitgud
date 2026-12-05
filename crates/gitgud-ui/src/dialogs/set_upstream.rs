//! Picks the remote branch a local branch tracks.

use gitgud_core::repos::Refresh;
use gitgud_git::branch::default_upstream_remote;

use super::form::{Footer, footer};
use crate::app::ViewContext;

pub struct SetUpstream {
    pub branch_name: String,
    /// Pushes the branch there, setting the upstream, instead of only setting it.
    pub push: bool,
    remote_name: Option<String>,
    remote_branch_name: String,
}

impl SetUpstream {
    pub fn new(branch_name: &str) -> Self {
        Self {
            branch_name: branch_name.into(),
            push: false,
            remote_name: None,
            remote_branch_name: branch_name.into(),
        }
    }

    /// For a push of a branch without upstream.
    pub fn for_push(branch_name: &str) -> Self {
        Self {
            push: true,
            ..Self::new(branch_name)
        }
    }

    pub fn title(&self) -> String {
        format!("Set upstream for \"{}\"", self.branch_name)
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        let repos = view.repos;
        let Some(repo) = repos.current() else {
            return true;
        };
        let remote_names: Vec<String> = repo
            .data()
            .remotes
            .iter()
            .map(|remote| remote.name.clone())
            .collect();
        if self.remote_name.is_none() {
            let remote_branches: Vec<_> = repo
                .data()
                .branches
                .iter()
                .filter(|branch| branch.is_remote())
                .cloned()
                .collect();
            self.remote_name =
                default_upstream_remote(&remote_names, &self.branch_name, &remote_branches)
                    .map(str::to_string);
        }

        ui.horizontal_wrapped(|ui| {
            ui.label("What remote/branch should");
            ui.strong(format!("\"{}\"", self.branch_name));
            ui.label("push to and pull from?");
        });
        ui.add_space(4.0);
        let mut entered = false;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("upstream_remote")
                .selected_text(self.remote_name.as_deref().unwrap_or("remote"))
                .show_ui(ui, |ui| {
                    for remote_name in &remote_names {
                        ui.selectable_value(
                            &mut self.remote_name,
                            Some(remote_name.clone()),
                            remote_name,
                        );
                    }
                });
            ui.strong("/");
            let branch_edit = ui.add(
                egui::TextEdit::singleline(&mut self.remote_branch_name)
                    .desired_width(f32::INFINITY),
            );
            entered =
                branch_edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        });

        let remote_branch_name = self.remote_branch_name.trim();
        let Some(remote_name) = self
            .remote_name
            .as_deref()
            .filter(|_| !remote_branch_name.is_empty())
        else {
            return footer(ui, self.submit_label(), false) == Footer::Cancel;
        };
        let submitted = match footer(ui, self.submit_label(), true) {
            Footer::Cancel => return true,
            Footer::Submit => true,
            Footer::None => entered,
        };
        if submitted {
            let args = upstream_args(
                self.push,
                &self.branch_name,
                remote_name,
                remote_branch_name,
            );
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            view.git(&arg_refs, Refresh::LogsAndBranches);
        }
        submitted
    }

    fn submit_label(&self) -> &'static str {
        if self.push { "Push" } else { "Submit" }
    }
}

/// Git's arguments to set `branch_name`'s upstream to `remote_name/remote_branch_name`, pushing it there with `push`.
fn upstream_args(
    push: bool,
    branch_name: &str,
    remote_name: &str,
    remote_branch_name: &str,
) -> Vec<String> {
    if push {
        vec![
            "push".into(),
            "--set-upstream".into(),
            remote_name.into(),
            format!("{branch_name}:{remote_branch_name}"),
        ]
    } else {
        vec![
            "branch".into(),
            format!("--set-upstream-to={remote_name}/{remote_branch_name}"),
            branch_name.into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_the_upstream_or_pushes_there() {
        assert_eq!(
            upstream_args(false, "feature", "origin", "feature-x"),
            ["branch", "--set-upstream-to=origin/feature-x", "feature"]
        );
        assert_eq!(
            upstream_args(true, "feature", "fork", "feature"),
            ["push", "--set-upstream", "fork", "feature:feature"]
        );
    }
}
