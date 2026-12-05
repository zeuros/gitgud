//! Agents started on a task in a linked worktree and branch named after it. When such an agent ends, the user is
//! asked whether to keep the worktree or remove it, keeping its branch.

use std::collections::HashSet;
use std::path::Path;

use gitgud_git::{Git, Result, shell_pool};

/// What Claude is asked to name a task by, before the prompt.
pub const TASK_NAMING_PROMPT: &str = "Reply with only a 2 to 4 word kebab-case name for this coding task, for a git branch, nothing else. The task:\n\n";

/// Where an agent's worktree goes: inside the main worktree, where Claude Code puts its own, so Claude's shell may
/// work there (it resets to its working folder when a command leaves it).
pub const AGENT_WORKTREES_DIR: &str = ".claude/worktrees";

/// The prefix of an agent's branch.
pub const AGENT_BRANCH_PREFIX: &str = "agent/";

const MAX_TASK_NAME_LENGTH: usize = 40;
const FALLBACK_TASK_NAME_WORDS: usize = 4;

/// A linked worktree GitGud created for an agent, asked about when the agent ends.
#[derive(Clone, Debug, PartialEq)]
pub struct TemporaryWorktree {
    pub repo_id: String,
    pub pid: u32,
    pub tool: String,
    pub worktree_path: String,
    pub branch_name: String,
}

/// The commit message styles an agent is asked to follow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CommitStyles {
    pub gitmoji: bool,
    pub conventional_commits: bool,
}

/// A new agent worktree, on its branch.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentWorktree {
    pub worktree_path: String,
    pub branch_name: String,
}

/// Lowercase words joined by dashes, nothing else.
fn slug(text: &str) -> String {
    text.to_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// The task, followed by the commit message styles the agent should follow.
pub fn with_commit_styles(prompt: &str, styles: CommitStyles) -> String {
    let rules: Vec<&str> = [
        styles
            .conventional_commits
            .then_some("follow Conventional Commits (type(scope): subject)"),
        styles
            .gitmoji
            .then_some("start the subject with a gitmoji (https://gitmoji.dev)"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if rules.is_empty() {
        prompt.to_string()
    } else {
        format!("{prompt}\n\nCommit messages: {}.", rules.join(", and "))
    }
}

/// A worktree and branch name for the task: Claude's answer as a slug, else the prompt's first words.
pub fn agent_task_name(answer: &str, prompt: &str) -> String {
    let cut = |name: String| {
        let cut: String = name.chars().take(MAX_TASK_NAME_LENGTH).collect();
        cut.strip_suffix('-').map(String::from).unwrap_or(cut)
    };
    let last_answer_line = answer.trim().lines().last().unwrap_or_default();
    let first_words = prompt
        .split_whitespace()
        .take(FALLBACK_TASK_NAME_WORDS)
        .collect::<Vec<_>>()
        .join(" ");
    [last_answer_line, &first_words]
        .into_iter()
        .map(|text| cut(slug(text)))
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| "task".into())
}

/// `name`, or `name-2`, `name-3`… if taken.
pub fn unique_agent_name(name: &str, mut is_taken: impl FnMut(&str) -> bool) -> String {
    let mut unique = name.to_string();
    let mut suffix = 2;
    while is_taken(&unique) {
        unique = format!("{name}-{suffix}");
        suffix += 1;
    }
    unique
}

/// The agent worktree of `branch_name`, inside the main worktree.
pub fn agent_worktree_path(main_worktree_path: &str, branch_name: &str) -> String {
    let name = branch_name
        .strip_prefix(AGENT_BRANCH_PREFIX)
        .unwrap_or(branch_name)
        .replace('/', "-");
    format!("{main_worktree_path}/{AGENT_WORKTREES_DIR}/{name}")
}

/// The exclude file's text with the agents' worktrees in it, `None` when it already has them.
pub fn excluding_agent_worktrees(exclude: &str) -> Option<String> {
    let line = format!("/{AGENT_WORKTREES_DIR}/");
    if exclude.lines().any(|existing| existing.trim() == line) {
        return None;
    }
    let separator = if exclude.is_empty() || exclude.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    Some(format!("{exclude}{separator}{line}\n"))
}

/// Claude's name for the task, empty when it fails. Run outside the repo, so this session isn't listed among its
/// ended ones.
pub fn ask_task_name(prompt: &str) -> String {
    let naming_prompt = format!("{TASK_NAMING_PROMPT}{prompt}");
    let output = shell_pool::run_once(
        &std::env::temp_dir(),
        "claude",
        &["-p", "--model", "haiku", &naming_prompt],
        &[] as &[(&str, &str)],
        None,
    );
    match output {
        Ok(output) if output.success() => String::from_utf8_lossy(&output.stdout).into_owned(),
        _ => String::new(),
    }
}

/// The agents' worktrees are inside the main worktree: they shouldn't show as untracked there.
pub fn exclude_agent_worktrees(git: &Git) -> Result<()> {
    let exclude_path = git.git_dirs()?.common_dir.join("info").join("exclude");
    let exclude = std::fs::read_to_string(&exclude_path).unwrap_or_default();
    if let Some(excluded) = excluding_agent_worktrees(&exclude) {
        std::fs::create_dir_all(exclude_path.parent().unwrap_or(Path::new(".")))?;
        std::fs::write(&exclude_path, excluded)?;
    }
    Ok(())
}

/// Creates a linked worktree for the task `task_name` from HEAD, on a new branch `agent/<name>`, the name made
/// unique among `branch_names` and the folders there.
pub fn add_agent_worktree(
    git: &Git,
    main_worktree_path: &str,
    branch_names: &HashSet<String>,
    task_name: &str,
) -> Result<AgentWorktree> {
    let unique_name = unique_agent_name(task_name, |candidate| {
        branch_names.contains(&format!("{AGENT_BRANCH_PREFIX}{candidate}"))
            || Path::new(&agent_worktree_path(main_worktree_path, candidate)).exists()
    });
    let branch_name = format!("{AGENT_BRANCH_PREFIX}{unique_name}");
    let worktree_path = agent_worktree_path(main_worktree_path, &branch_name);

    exclude_agent_worktrees(git)?;
    git.run(&[
        "worktree",
        "add",
        "-b",
        &branch_name,
        &worktree_path,
        "HEAD",
    ])?;
    Ok(AgentWorktree {
        worktree_path,
        branch_name,
    })
}

/// The repo's temporary worktree whose agent no longer runs, to ask about.
pub fn ended_agent_worktree<'a>(
    temporary_worktrees: &'a [TemporaryWorktree],
    repo_id: &str,
    running_pids: &HashSet<u32>,
) -> Option<&'a TemporaryWorktree> {
    temporary_worktrees.iter().find(|temporary_worktree| {
        temporary_worktree.repo_id == repo_id && !running_pids.contains(&temporary_worktree.pid)
    })
}

/// Whether the agent runs in a linked worktree GitGud created for it, in the repo.
pub fn is_temporary_worktree_agent(
    temporary_worktrees: &[TemporaryWorktree],
    repo_id: &str,
    pid: u32,
) -> bool {
    temporary_worktrees.iter().any(|temporary_worktree| {
        temporary_worktree.repo_id == repo_id && temporary_worktree.pid == pid
    })
}

#[cfg(test)]
mod tests {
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
}
