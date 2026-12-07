use super::*;

#[test]
fn task_name_takes_claudes_answer_as_a_slug() {
    assert_eq!(
        agent_task_name("  Fix-Login Redirect.\n", "whatever"),
        "fix-login-redirect"
    );
}

#[test]
fn task_name_falls_back_to_the_prompts_first_words() {
    assert_eq!(
        agent_task_name("", "Add dark mode to the settings page please"),
        "add-dark-mode-to"
    );
    assert_eq!(agent_task_name("", "!!"), "task");
}

#[test]
fn task_name_stays_short() {
    let answer = format!("{} {}", "a".repeat(30), "b".repeat(30));
    assert!(agent_task_name(&answer, "").len() <= MAX_TASK_NAME_LENGTH);
    assert_eq!(
        agent_task_name(&format!("{} b", "a".repeat(39)), ""),
        "a".repeat(39)
    );
}

#[test]
fn unique_name_appends_a_number_while_the_name_is_taken() {
    assert_eq!(
        unique_agent_name("fix", |name| ["fix", "fix-2"].contains(&name)),
        "fix-3"
    );
}

#[test]
fn agent_worktrees_go_inside_the_main_worktree_named_after_the_branch() {
    assert_eq!(
        agent_worktree_path("/repo", "agent/fix-login"),
        "/repo/.claude/worktrees/fix-login"
    );
}

#[test]
fn agent_worktrees_are_excluded_once() {
    assert_eq!(
        excluding_agent_worktrees("# git ls-files\n*.log").as_deref(),
        Some("# git ls-files\n*.log\n/.claude/worktrees/\n")
    );
    assert_eq!(excluding_agent_worktrees("/.claude/worktrees/\n"), None);
}

#[test]
fn commit_styles_follow_the_task() {
    assert_eq!(with_commit_styles("Fix", CommitStyles::default()), "Fix");
    assert_eq!(
        with_commit_styles(
            "Fix",
            CommitStyles {
                gitmoji: true,
                conventional_commits: true
            }
        ),
        "Fix\n\nCommit messages: follow Conventional Commits (type(scope): subject), and start the subject with a gitmoji (https://gitmoji.dev)."
    );
}

#[test]
fn an_ended_agent_is_one_of_the_repo_no_longer_running() {
    let temporary_worktree = |repo_id: &str, pid| TemporaryWorktree {
        repo_id: repo_id.into(),
        pid,
        tool: "claude".into(),
        worktree_path: "/repo/.claude/worktrees/fix".into(),
        branch_name: "agent/fix".into(),
    };
    let temporary_worktrees = [
        temporary_worktree("other", 1),
        temporary_worktree("repo", 2),
        temporary_worktree("repo", 3),
    ];
    let running_pids = HashSet::from([2]);
    assert_eq!(
        ended_agent_worktree(&temporary_worktrees, "repo", &running_pids),
        Some(&temporary_worktrees[2])
    );
    assert!(is_temporary_worktree_agent(&temporary_worktrees, "repo", 2));
    assert!(!is_temporary_worktree_agent(
        &temporary_worktrees,
        "repo",
        1
    ));
}

#[test]
fn adds_an_excluded_agent_worktree_on_a_unique_branch() {
    let dir = tempfile::tempdir().unwrap();
    let main_worktree_path = dir.path().to_str().unwrap();
    let git = Git::new(dir.path());
    git.run(&["init", "-q", "-b", "main"]).unwrap();
    git.run(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "first",
    ])
    .unwrap();

    let branch_names = HashSet::from(["agent/fix".to_string()]);
    let added = add_agent_worktree(&git, main_worktree_path, &branch_names, "fix").unwrap();
    assert_eq!(
        added,
        AgentWorktree {
            worktree_path: format!("{main_worktree_path}/.claude/worktrees/fix-2"),
            branch_name: "agent/fix-2".into(),
        }
    );
    assert!(git.run(&["status", "--porcelain"]).unwrap().is_empty());
}
