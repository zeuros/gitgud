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
        push_target: None,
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

#[test]
fn log_search_texts_are_the_loaded_ones_else_computed() {
    let mut repo = Repo::new("/a");
    repo.update_data(|data| {
        data.logs = vec![commit("c1")];
        data.log_search_texts = vec!["loaded".to_string()];
    });
    assert_eq!(repo.log_search_texts(), ["loaded"]);

    repo.update_data(|data| data.logs = vec![commit("c2"), commit("c1")]);
    assert_eq!(repo.log_search_texts().len(), 2);
}

#[test]
fn log_graph_is_the_loaded_one_else_laid_out() {
    let mut repo = Repo::new("/a");
    repo.update_data(|data| data.logs = vec![commit("c2"), commit("c1")]);
    assert_eq!(repo.log_graph(false).rows.len(), 2);
    assert_eq!(repo.log_graph(true).rows.len(), 3);

    let mut loaded = crate::graph::layout_log_graphs(&[commit("c1")], None);
    loaded.without_work_in_progress.lane_count = 9;
    repo.update_data(|data| {
        data.logs = vec![commit("c1")];
        data.log_graphs = loaded;
    });
    assert_eq!(repo.log_graph(false).lane_count, 9);
}

#[test]
fn the_indexed_log_follows_the_loaded_log() {
    let mut repo = Repo::new("/a");
    let mut child = commit("c2");
    child.parent_shas = vec!["c1".into()];
    repo.update_data(|data| data.logs = vec![child, commit("c1")]);
    assert!(gitgud_git::log::is_ancestor(
        "c1",
        "c2",
        &repo.indexed_log()
    ));

    repo.update_data(|data| data.logs = vec![commit("c2"), commit("c1")]);
    assert!(!gitgud_git::log::is_ancestor(
        "c1",
        "c2",
        &repo.indexed_log()
    ));
}

#[test]
fn a_status_change_keeps_the_log_revision() {
    let mut repo = Repo::new("/a");
    repo.update_data(|data| data.logs = vec![commit("c1")]);
    let (revision, log_revision) = (repo.revision(), repo.log_revision());

    repo.update_status(WorkDirStatus::default(), Some(GitOperation::Rebase));

    assert_eq!(repo.revision(), revision + 1);
    assert_eq!(repo.log_revision(), log_revision);
    assert!(repo.is_rebasing());
    assert_eq!(repo.log_index_of("c1"), Some(0));
}
