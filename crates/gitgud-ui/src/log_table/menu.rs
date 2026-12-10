//! A commit's context menu in the log.

use egui::Key;
use gitgud_core::rebase_plan;
use gitgud_core::repos::{INDEX_ROW_SHA, Refresh, Repo};
use gitgud_git::commit::{Commit, short};
use gitgud_git::log::is_ancestor;
use gitgud_git::rebase::squashable_chain;

use crate::app::ViewContext;
use crate::commit_section::menus::{Confirmation, ask_confirmation, copy, repo_web_url};
use crate::dialogs::Dialog;
use crate::dialogs::create_worktree::CreateWorktree;
use crate::dialogs::fixup::Fixup;
use crate::dialogs::git_job::GitJob;
use crate::dialogs::interactive_rebase::InteractiveRebase;
use crate::dialogs::prompt::Prompt;
use crate::dialogs::squash::Squash;
use crate::menu;

/// The key the reset hard confirmation is skipped under.
const RESET_HARD_KEY: &str = "reset-hard";

/// Opens the row's menu on a right click; `sha` is the row's commit, or the working tree's row.
pub fn commit_menu(response: &egui::Response, repo: &Repo, sha: &str, view: &mut ViewContext) {
    if sha == INDEX_ROW_SHA {
        return;
    }
    if let Some(stash) = repo.stash_shown_at(sha) {
        crate::left_panel::menus::stash_menu(response, stash, view);
        return;
    }
    super::keyboard_menu::context_menu(response).show(|ui| {
        if is_in_multi_selection(repo, sha) {
            selection_items(ui, repo, view);
        } else {
            commit_items(ui, repo, sha, view);
        }
    });
}

/// Runs the item of the selection's menu whose shortcut was pressed: the selected commits', or the stash's.
pub fn selection_shortcuts(ui: &mut egui::Ui, repo: &Repo, view: &mut ViewContext) {
    let selection = &repo.selected_commit_shas;
    let [sha] = selection.as_slice() else {
        if selection.len() > 1 {
            menu::run_shortcuts(ui, |ui| selection_items(ui, repo, view));
        }
        return;
    };
    if sha == INDEX_ROW_SHA {
        return;
    }
    if let Some(stash) = repo.stash_shown_at(sha) {
        crate::left_panel::menus::stash_shortcuts(ui, stash, view);
        return;
    }
    menu::run_shortcuts(ui, |ui| commit_items(ui, repo, sha, view));
}

fn is_in_multi_selection(repo: &Repo, sha: &str) -> bool {
    let selection = &repo.selected_commit_shas;
    selection.len() > 1 && selection.iter().any(|selected| selected == sha)
}

/// HEAD or one of its ancestors.
pub(super) fn is_on_head_history(repo: &Repo, sha: &str) -> bool {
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

    if menu::button(ui, "Checkout this commit").clicked() {
        run(view, &["checkout", sha], Refresh::All);
    }
    if menu::button(ui, "Create worktree here…").clicked() {
        view.open_dialog(Dialog::CreateWorktree(CreateWorktree::new(Some(
            sha.to_string(),
        ))));
    }
    ui.separator();

    if menu::shortcut_button(ui, true, "Create branch here…", Some(menu::letter(Key::B))).clicked()
    {
        prompt(view, "Create branch", &["checkout", "-b", "{}", sha]);
    }
    if menu::shortcut_button(ui, true, "Create tag here…", Some(menu::letter(Key::T))).clicked() {
        prompt(view, "Create tag", &["tag", "{}", sha]);
    }
    if !on_head_history && menu::button(ui, "Cherry-pick commit").clicked() {
        run(view, &["cherry-pick", sha], Refresh::All);
    }
    if menu::button(ui, "Revert commit").clicked() {
        run(view, &["revert", "--no-edit", sha], Refresh::All);
    }
    if !is_head && head_sha.is_some() {
        menu::submenu(ui, format!("Reset {head_name} to this commit"), |ui| {
            if menu::button(ui, "Soft: undo the commits, keep their changes staged").clicked() {
                run(view, &["reset", "--soft", sha], Refresh::All);
            }
            if menu::button(
                ui,
                "Mixed: undo the commits, keep their changes in the files",
            )
            .clicked()
            {
                run(view, &["reset", "--mixed", sha], Refresh::All);
            }
            if menu::button(ui, "Hard: discard the commits' changes…").clicked() {
                ask_confirmation(
                    ui.ctx(),
                    Confirmation {
                        title: format!("Reset {head_name} hard to {short_sha}?"),
                        message: "The commits after it and all uncommitted changes are discarded."
                            .into(),
                        button_label: "Reset hard".into(),
                        steps: vec![["reset", "--hard", sha].map(String::from).to_vec()],
                        refresh: Refresh::All,
                        dont_ask_again_key: Some(RESET_HARD_KEY),
                    },
                );
            }
        });
    }
    ui.separator();

    if !on_head_history && head_sha.is_some() {
        let label = format!("Rebase {head_name} onto this commit");
        let warning = menu::predicted_conflict_warning(ui, repo, &label, sha);
        let button = menu::button(
            ui,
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
        && menu::shortcut_button(
            ui,
            true,
            "Interactive rebase from this commit…",
            Some(menu::letter(Key::I)),
        )
        .clicked()
    {
        view.open_dialog(Dialog::InteractiveRebase(InteractiveRebase::new(
            parent_sha,
        )));
    }
    if let Some(chain) = squash_chain(repo, sha)
        && menu::shortcut_button(
            ui,
            true,
            "Squash into previous commit…",
            Some(menu::letter(Key::S)),
        )
        .clicked()
    {
        open_squash(repo, &chain, view);
    }
    let has_staged_changes = !repo.data().work_dir_status.staged.is_empty();
    if on_head_history
        && has_staged_changes
        && commit.parent_shas.len() <= 1
        && menu::button(ui, "Fixup with the staged changes…").clicked()
    {
        view.open_dialog(Dialog::Fixup(Fixup::new(commit.clone())));
    }
    if on_head_history && commit.parent_shas.len() == 1 && menu::button(ui, "Drop commit").clicked()
    {
        if is_head {
            ask_confirmation(
                ui.ctx(),
                Confirmation {
                    title: format!("Drop {short_sha}?"),
                    message: "The commit and all uncommitted changes are discarded.".into(),
                    button_label: "Drop".into(),
                    steps: vec![
                        ["reset", "--hard", &format!("{sha}~1")]
                            .map(String::from)
                            .to_vec(),
                    ],
                    refresh: Refresh::All,
                    dont_ask_again_key: None,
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
    move_items(ui, repo, commit, on_head_history, view);
    ui.separator();

    if menu::shortcut_button(ui, true, "Copy commit sha", Some(menu::COPY)).clicked() {
        copy(ui, view, sha.to_string(), "SHA");
    }
    if menu::button(ui, "Copy commit message").clicked() {
        let message = if commit.body.is_empty() {
            commit.summary.clone()
        } else {
            format!("{}\n\n{}", commit.summary, commit.body)
        };
        copy(ui, view, message, "Message");
    }
    if let Some(web_url) = repo_web_url(repo)
        && menu::button(ui, "Copy link to commit").clicked()
    {
        copy(ui, view, commit_web_url(&web_url, sha), "Link");
    }
}

/// Exchanges the commit with its child or parent on HEAD's history, neither a merge.
fn move_items(
    ui: &mut egui::Ui,
    repo: &Repo,
    commit: &Commit,
    on_head_history: bool,
    view: &mut ViewContext,
) {
    if !on_head_history || commit.parent_shas.len() > 1 {
        return;
    }
    let child = repo.data().logs.iter().find(|child| {
        child.parent_shas == [commit.sha.as_str()] && is_on_head_history(repo, &child.sha)
    });
    if let Some(child) = child
        && menu::button(ui, "Move commit up").clicked()
    {
        swap_commits(ui.ctx(), view, &child.sha, &commit.sha, "up");
    }
    let parent = commit
        .parent_shas
        .first()
        .and_then(|parent_sha| repo.commit(parent_sha))
        .filter(|parent| parent.parent_shas.len() <= 1);
    if let Some(parent) = parent
        && menu::button(ui, "Move commit down").clicked()
    {
        swap_commits(ui.ctx(), view, &commit.sha, &parent.sha, "down");
    }
}

/// Exchanges `sha` and its parent `parent_sha`, the commit clicked having moved `direction`.
fn swap_commits(
    ctx: &egui::Context,
    view: &mut ViewContext,
    sha: &str,
    parent_sha: &str,
    direction: &str,
) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    let git = repo.git();
    let (sha, parent_sha) = (sha.to_string(), parent_sha.to_string());
    let job = GitJob::start(
        ctx,
        format!("Moving the commit {direction}…"),
        format!("Moved the commit {direction}"),
        "Move failed",
        move || {
            let sequence_editor = rebase_plan::sequence_editor()?;
            rebase_plan::swap_commits(&git, &sequence_editor, &sha, &parent_sha)
        },
    );
    view.open_dialog(Dialog::GitJob {
        title: format!("Move commit {direction}"),
        job,
    });
}

/// The menu of a multi-selection: squash, cherry-pick or copy the selected commits.
fn selection_items(ui: &mut egui::Ui, repo: &Repo, view: &mut ViewContext) {
    let commits = repo.selected_commits();
    let count = commits.len();
    let sha = commits.first().map_or("", |commit| commit.sha.as_str());

    if let Some(chain) = squash_chain(repo, sha)
        && menu::shortcut_button(
            ui,
            true,
            format!("Squash {} commits…", chain.len()),
            Some(menu::letter(Key::S)),
        )
        .clicked()
    {
        open_squash(repo, &chain, view);
    }
    let none_on_head_history = commits
        .iter()
        .all(|commit| !is_on_head_history(repo, &commit.sha));
    if none_on_head_history && menu::button(ui, format!("Cherry-pick {count} commits")).clicked() {
        // Oldest first, as they were committed.
        let mut args = vec!["cherry-pick"];
        args.extend(commits.iter().rev().map(|commit| commit.sha.as_str()));
        run(view, &args, Refresh::All);
    }
    if menu::shortcut_button(
        ui,
        true,
        format!("Copy {count} commit shas"),
        Some(menu::COPY),
    )
    .clicked()
    {
        let shas: Vec<&str> = commits.iter().map(|commit| commit.sha.as_str()).collect();
        copy(ui, view, shas.join("\n"), "SHAs");
    }
}

#[cfg(test)]
mod tests;
