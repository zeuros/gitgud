//! A commit's context menu in the log.

use std::sync::{Arc, Mutex};

use egui::Id;
use gitgud_core::conflict_prediction::{ConflictPredictions, conflict_warning};
use gitgud_core::repos::{INDEX_ROW_SHA, Refresh, Repo};
use gitgud_git::commit::short;
use gitgud_git::log::is_ancestor;
use gitgud_git::rebase::squashable_chain;

use crate::app::ViewContext;
use crate::commit_section::menus::{Confirmation, ask_confirmation, copy, repo_web_url};
use crate::dialogs::Dialog;
use crate::dialogs::create_worktree::CreateWorktree;
use crate::dialogs::interactive_rebase::InteractiveRebase;
use crate::dialogs::prompt::Prompt;
use crate::dialogs::squash::Squash;

/// Opens the row's menu on a right click; `sha` is the row's commit, or the working tree's row.
pub fn commit_menu(response: &egui::Response, repo: &Repo, sha: &str, view: &mut ViewContext) {
    if sha == INDEX_ROW_SHA || is_stash(repo, sha) {
        return;
    }
    response.context_menu(|ui| {
        if is_in_multi_selection(repo, sha) {
            selection_items(ui, repo, view);
        } else {
            commit_items(ui, repo, sha, view);
        }
    });
}

/// The log shows a stash as its index commit: the left panel has the stash's menu.
fn is_stash(repo: &Repo, sha: &str) -> bool {
    let stashes = &repo.data().stashes;
    stashes.iter().any(|stash| stash.index_sha() == Some(sha))
}

fn is_in_multi_selection(repo: &Repo, sha: &str) -> bool {
    let selection = &repo.selected_commit_shas;
    selection.len() > 1 && selection.iter().any(|selected| selected == sha)
}

/// HEAD or one of its ancestors.
fn is_on_head_history(repo: &Repo, sha: &str) -> bool {
    repo.head_sha()
        .is_some_and(|head_sha| head_sha == sha || is_ancestor(sha, head_sha, &repo.data().logs))
}

/// The commits a squash melds, newest first: the selection when right-clicked inside it, else the commit
/// and its parent; `None` unless they form a chain on HEAD's history.
fn squash_chain(repo: &Repo, sha: &str) -> Option<Vec<String>> {
    let shas: Vec<String> = if is_in_multi_selection(repo, sha) {
        repo.selected_commit_shas.clone()
    } else {
        let parent_sha = repo.commit(sha)?.parent_shas.first()?;
        vec![sha.to_string(), parent_sha.clone()]
    };
    let chain = squashable_chain(&shas, |sha| {
        repo.commit(sha).map(|commit| commit.parent_shas.clone())
    })?;
    is_on_head_history(repo, &chain[0]).then_some(chain)
}

/// The commit's page on the remote's website.
fn commit_web_url(web_url: &str, sha: &str) -> String {
    if web_url.contains("gitlab") {
        format!("{web_url}/-/commit/{sha}")
    } else if web_url.contains("bitbucket") {
        format!("{web_url}/commits/{sha}")
    } else {
        format!("{web_url}/commit/{sha}")
    }
}

fn run(view: &mut ViewContext, args: &[&str], refresh: Refresh) {
    view.git(args, refresh);
}

fn prompt(view: &mut ViewContext, title: &str, args: &[&str]) {
    let args = args.iter().map(|arg| arg.to_string()).collect();
    view.open_dialog(Dialog::Prompt(Prompt::new(
        title,
        "",
        args,
        Refresh::LogsAndBranches,
    )));
}

fn open_squash(repo: &Repo, chain: &[String], view: &mut ViewContext) {
    let commits = chain
        .iter()
        .filter_map(|sha| repo.commit(sha).cloned())
        .collect();
    view.open_dialog(Dialog::Squash(Squash::new(commits)));
}

/// The conflicts merging `theirs` into HEAD would make, predicted once per pair and kept for the session.
fn predicted_conflicts(ui: &egui::Ui, repo: &Repo, theirs: &str) -> Option<Vec<String>> {
    let head_sha = repo.head_sha()?;
    let predictions = ui.data_mut(|data| {
        data.get_temp_mut_or_default::<Arc<Mutex<ConflictPredictions>>>(Id::unique(
            "log-menu-conflict-predictions",
        ))
        .clone()
    });
    let mut predictions = predictions.lock().ok()?;
    predictions
        .predict(&repo.git(), head_sha, theirs)
        .map(<[String]>::to_vec)
}

fn commit_items(ui: &mut egui::Ui, repo: &Repo, sha: &str, view: &mut ViewContext) {
    let Some(commit) = repo.commit(sha) else {
        return;
    };
    let short_sha = short(sha);
    let parent_sha = commit.parent_shas.first();
    let head_sha = repo.head_sha();
    let is_head = head_sha == Some(sha);
    let on_head_history = is_on_head_history(repo, sha);
    let head_name = repo
        .head_branch()
        .map_or("HEAD".to_string(), |branch| branch.name.clone());

    if ui.button("Checkout this commit").clicked() {
        run(view, &["checkout", sha], Refresh::All);
    }
    if ui.button("Create worktree here…").clicked() {
        view.open_dialog(Dialog::CreateWorktree(CreateWorktree::new(Some(
            sha.to_string(),
        ))));
    }
    ui.separator();

    if ui.button("Create branch here…").clicked() {
        prompt(view, "Create branch", &["checkout", "-b", "{}", sha]);
    }
    if ui.button("Create tag here…").clicked() {
        prompt(view, "Create tag", &["tag", "{}", sha]);
    }
    if !on_head_history && ui.button("Cherry-pick commit").clicked() {
        run(view, &["cherry-pick", sha], Refresh::All);
    }
    if ui.button("Revert commit").clicked() {
        run(view, &["revert", "--no-edit", sha], Refresh::All);
    }
    if !is_head && head_sha.is_some() {
        ui.menu_button(format!("Reset {head_name} to this commit"), |ui| {
            if ui
                .button("Soft: undo the commits, keep their changes staged")
                .clicked()
            {
                run(view, &["reset", "--soft", sha], Refresh::All);
            }
            if ui
                .button("Mixed: undo the commits, keep their changes in the files")
                .clicked()
            {
                run(view, &["reset", "--mixed", sha], Refresh::All);
            }
            if ui.button("Hard: discard the commits' changes…").clicked() {
                ask_confirmation(
                    ui.ctx(),
                    Confirmation {
                        title: format!("Reset {head_name} hard to {short_sha}?"),
                        message: "The commits after it and all uncommitted changes are discarded."
                            .into(),
                        button_label: "Reset hard".into(),
                        args: ["reset", "--hard", sha].map(String::from).to_vec(),
                        refresh: Refresh::All,
                    },
                );
            }
        });
    }
    ui.separator();

    if !on_head_history && head_sha.is_some() {
        let label = format!("Rebase {head_name} onto this commit");
        let conflicts = predicted_conflicts(ui, repo, sha);
        let warning = conflict_warning(&label, conflicts.as_deref());
        let button = ui.button(
            warning
                .as_ref()
                .map_or(label.as_str(), |warning| &warning.label),
        );
        let button = match &warning {
            Some(warning) => button.on_hover_text(&warning.tooltip),
            None => button,
        };
        if button.clicked() {
            run(view, &["rebase", "--autostash", sha], Refresh::All);
        }
    }
    if on_head_history
        && let Some(parent_sha) = parent_sha
        && ui.button("Interactive rebase from this commit…").clicked()
    {
        view.open_dialog(Dialog::InteractiveRebase(InteractiveRebase::new(
            parent_sha,
        )));
    }
    if let Some(chain) = squash_chain(repo, sha)
        && ui.button("Squash into previous commit…").clicked()
    {
        open_squash(repo, &chain, view);
    }
    if on_head_history && commit.parent_shas.len() == 1 && ui.button("Drop commit").clicked() {
        if is_head {
            ask_confirmation(
                ui.ctx(),
                Confirmation {
                    title: format!("Drop {short_sha}?"),
                    message: "The commit and all uncommitted changes are discarded.".into(),
                    button_label: "Drop".into(),
                    args: ["reset", "--hard", &format!("{sha}~1")]
                        .map(String::from)
                        .to_vec(),
                    refresh: Refresh::All,
                },
            );
        } else {
            let base = format!("{sha}^");
            run(
                view,
                &["rebase", "--autostash", "--onto", &base, sha],
                Refresh::All,
            );
        }
    }
    ui.separator();

    if ui.button("Copy commit sha").clicked() {
        copy(ui, view, sha.to_string(), "SHA");
    }
    if ui.button("Copy commit message").clicked() {
        let message = if commit.body.is_empty() {
            commit.summary.clone()
        } else {
            format!("{}\n\n{}", commit.summary, commit.body)
        };
        copy(ui, view, message, "Message");
    }
    if let Some(web_url) = repo_web_url(repo)
        && ui.button("Copy link to commit").clicked()
    {
        copy(ui, view, commit_web_url(&web_url, sha), "Link");
    }
}

/// The menu of a multi-selection: squash, cherry-pick or copy the selected commits.
fn selection_items(ui: &mut egui::Ui, repo: &Repo, view: &mut ViewContext) {
    let commits = repo.selected_commits();
    let count = commits.len();
    let sha = commits.first().map_or("", |commit| commit.sha.as_str());

    if let Some(chain) = squash_chain(repo, sha)
        && ui
            .button(format!("Squash {} commits…", chain.len()))
            .clicked()
    {
        open_squash(repo, &chain, view);
    }
    let none_on_head_history = commits
        .iter()
        .all(|commit| !is_on_head_history(repo, &commit.sha));
    if none_on_head_history && ui.button(format!("Cherry-pick {count} commits")).clicked() {
        // Oldest first, as they were committed.
        let mut args = vec!["cherry-pick"];
        args.extend(commits.iter().rev().map(|commit| commit.sha.as_str()));
        run(view, &args, Refresh::All);
    }
    if ui.button(format!("Copy {count} commit shas")).clicked() {
        let shas: Vec<&str> = commits.iter().map(|commit| commit.sha.as_str()).collect();
        copy(ui, view, shas.join("\n"), "SHAs");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitgud_git::branch::{Branch, BranchType};
    use gitgud_git::commit::Commit;

    fn commit(sha: &str, parent_shas: &[&str]) -> Commit {
        Commit {
            sha: sha.into(),
            parent_shas: parent_shas.iter().map(|sha| sha.to_string()).collect(),
            ..Commit::default()
        }
    }

    /// main: c → b → a; side: d → a.
    fn repo(selection: &[&str]) -> Repo {
        let mut repo = Repo::new("/repo");
        repo.update_data(|data| {
            data.logs = vec![
                commit("d", &["a"]),
                commit("c", &["b"]),
                commit("b", &["a"]),
                commit("a", &[]),
            ];
            data.branches = vec![Branch {
                name: "main".into(),
                upstream: None,
                tip_sha: "c".into(),
                branch_type: BranchType::Local,
                ref_name: "refs/heads/main".into(),
                is_head_pointed: true,
            }];
        });
        repo.selected_commit_shas = selection.iter().map(|sha| sha.to_string()).collect();
        repo
    }

    #[test]
    fn squashes_a_commit_into_its_parent_on_head_history() {
        let repo = repo(&["c"]);
        assert_eq!(squash_chain(&repo, "c"), Some(vec!["c".into(), "b".into()]));
        assert_eq!(squash_chain(&repo, "d"), None);
        assert_eq!(squash_chain(&repo, "a"), None);
    }

    #[test]
    fn squashes_the_selection_when_right_clicked_inside_it() {
        let repo = repo(&["b", "c"]);
        assert_eq!(squash_chain(&repo, "b"), Some(vec!["c".into(), "b".into()]));
        let not_a_chain = self::repo(&["c", "a"]);
        assert_eq!(squash_chain(&not_a_chain, "c"), None);
    }

    #[test]
    fn tells_head_history() {
        let repo = repo(&[]);
        assert!(is_on_head_history(&repo, "c"));
        assert!(is_on_head_history(&repo, "a"));
        assert!(!is_on_head_history(&repo, "d"));
    }

    #[test]
    fn links_to_a_commit_per_host() {
        assert_eq!(
            commit_web_url("https://github.com/me/app", "abc"),
            "https://github.com/me/app/commit/abc"
        );
        assert_eq!(
            commit_web_url("https://gitlab.com/me/app", "abc"),
            "https://gitlab.com/me/app/-/commit/abc"
        );
        assert_eq!(
            commit_web_url("https://bitbucket.org/me/app", "abc"),
            "https://bitbucket.org/me/app/commits/abc"
        );
    }
}
