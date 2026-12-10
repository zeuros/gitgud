//! Quests 15 and 16: Claude agents in worktrees of their own, played by the fake Claude, then merged. Live only:
//! the app finds the fake Claude on the PATH the live driver gives it.

use std::path::Path;
use std::time::Duration;

use gitgud_git::test_repo::TestRepo;
use tempfile::TempDir;

use super::{
    git, open_merge_editor, open_shop, save_merge_result, shop, subject_of, wait_for_conflict,
    wait_for_git,
};
use crate::driver::{DEFAULT_WAIT, Driver};
use crate::fake_claude::{Step, Task, write_tasks};
use crate::scenarios::Scenario;

/// How long an agent may take to play its task.
const AGENT_WAIT: Duration = Duration::from_secs(60);

const KONAMI_CODE: [&str; 10] = [
    "ArrowUp",
    "ArrowUp",
    "ArrowDown",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "ArrowLeft",
    "ArrowRight",
    "b",
    "a",
];

/// The shop and the Claude config dir the fake Claude plays `tasks` from.
pub struct AgentShop {
    repo: TestRepo,
    claude_config_dir: TempDir,
}

impl AgentShop {
    fn create(tasks: &[Task]) -> Self {
        let claude_config_dir = tempfile::tempdir().unwrap();
        write_tasks(claude_config_dir.path(), tasks);
        Self {
            repo: open_shop(),
            claude_config_dir,
        }
    }

    /// Waits for the agent in the worktree `name` to wait for the user, its task done.
    fn wait_for_agent_done(&self, app: &mut impl Driver, name: &str) {
        let sessions_dir = self.claude_config_dir.path().join("sessions");
        let worktree = format!("worktrees/{name}");
        app.wait_for(
            &format!("the agent {name} to be done"),
            AGENT_WAIT,
            &mut |_| {
                std::fs::read_dir(&sessions_dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|entry| {
                        let session = std::fs::read_to_string(entry.path()).unwrap_or_default();
                        session.contains(&worktree) && session.contains("\"status\":\"idle\"")
                    })
            },
        );
    }
}

/// The fire potions task: adds them to the shop, `pace` times slower than quick.
fn fire_task(pace: u64) -> Task {
    Task {
        matching: "fire".into(),
        name: "fire-potions".into(),
        title: "Sell fire potions".into(),
        steps: vec![
            Step::say(1500 * pace, "I'll add fire potions to the shop."),
            Step::write(
                1500 * pace,
                "shop.js",
                &shop(&[("health", 10), ("fire", 20)]),
            ),
            Step::commit(1500 * pace, "✨ feat: sell fire potions"),
            Step::say(
                800,
                "Done: fire potions sell for 20 gold, committed on agent/fire-potions.",
            ),
        ],
    }
}

/// Starts a worktree agent on `prompt` from the Agents section, pointing at its button with `caption`, then waits
/// for its view.
fn start_worktree_agent(app: &mut impl Driver, prompt: &str, caption: &str) {
    app.annotate("New agent", caption);
    app.click("New agent");
    app.wait_until_shows("Start");
    // The task's field has the focus.
    app.type_text(prompt);
    app.beat();
    app.click("Start");
    app.wait_until_shows("Close the agent view");
}

fn close_agent_view(app: &mut impl Driver) {
    app.click("Close the agent view");
    app.wait_for("the agent view to close", DEFAULT_WAIT, &mut |app| {
        !app.shows("Close the agent view")
    });
}

pub struct WorktreeAgent(AgentShop);

impl Scenario for WorktreeAgent {
    const NAME: &'static str = "15-worktree-agent";

    fn create() -> Self {
        Self(AgentShop::create(&[fire_task(1)]))
    }

    fn repo_path(&self) -> &Path {
        &self.0.repo.path
    }

    fn claude_config_dir(&self) -> Option<&Path> {
        Some(self.0.claude_config_dir.path())
    }

    /// An agent on a task in a worktree of its own, leaving main and the user's files alone.
    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0.repo;
        app.wait_until_shows("📝 docs: opening hours");
        app.annotate(
            "Agents",
            "Agents: the AI coding CLIs\nrunning in this repository",
        );

        start_worktree_agent(
            app,
            "Sell fire potions, 20 gold each",
            "New: Claude on a task,\nin a worktree of its own",
        );
        app.beat();
        app.annotate(
            "Close the agent view",
            "A new linked worktree and branch,\nnamed after the task",
        );
        wait_for_agent_commit(
            app,
            repo,
            "agent/fire-potions",
            "✨ feat: sell fire potions",
        );
        app.beat();
        close_agent_view(app);

        self.0.wait_for_agent_done(app, "fire-potions");
        app.wait_until_shows("Sell fire potions");
        app.annotate("Sell fire potions", "Done: it waits for you");
        app.annotate("fire-potions", "Its worktree, on agent/fire-potions");
        app.wait_until_shows("✨ feat: sell fire potions");
        app.annotate(
            "✨ feat: sell fire potions",
            "Its commit, on its own branch:\nreview it, then merge",
        );
        assert_eq!(
            git(repo, &["status", "--porcelain", "--untracked-files=no"]),
            ""
        );
        assert_eq!(subject_of(repo, "main"), "📝 docs: opening hours");
        app.annotate("main", "main and your files: untouched");
    }
}

fn wait_for_agent_commit(app: &mut impl Driver, repo: &TestRepo, branch_name: &str, subject: &str) {
    app.wait_for(
        &format!("the commit on {branch_name}"),
        AGENT_WAIT,
        &mut |_| git(repo, &["log", "-1", "--format=%s", branch_name]) == subject,
    );
}

pub struct LordReflog(AgentShop);

impl Scenario for LordReflog {
    const NAME: &'static str = "16-lord-reflog";

    fn create() -> Self {
        let ice_task = Task {
            matching: "ice".into(),
            name: "ice-potions".into(),
            title: "Sell ice potions".into(),
            steps: vec![
                Step::say(1500, "I'll add ice potions to the shop."),
                Step::write(2000, "shop.js", &shop(&[("health", 10), ("ice", 25)])),
                Step::commit(2000, "✨ feat: sell ice potions"),
                Step::say(800, "Done: ice potions sell for 25 gold."),
            ],
        };
        Self(AgentShop::create(&[fire_task(3), ice_task]))
    }

    fn repo_path(&self) -> &Path {
        &self.0.repo.path
    }

    fn claude_config_dir(&self) -> Option<&Path> {
        Some(self.0.claude_config_dir.path())
    }

    /// The final boss: the Konami code summons him, then two agents' work joins one history through a conflict.
    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0.repo;
        app.wait_until_shows("📝 docs: opening hours");
        app.beat();
        for key in KONAMI_CODE {
            app.press(key);
        }
        app.wait_until_shows("Rest at bonfire");
        app.beat();
        app.annotate(
            "Rest at bonfire",
            "Rest, then face him:\ntwo agents, one history",
        );
        app.click("Rest at bonfire");
        app.wait_for("Lord Reflog to leave", DEFAULT_WAIT, &mut |app| {
            !app.shows("Rest at bonfire")
        });
        app.beat();

        start_worktree_agent(
            app,
            "Sell fire potions, 20 gold each",
            "Summon a first agent",
        );
        app.beat();
        close_agent_view(app);
        start_worktree_agent(
            app,
            "Sell ice potions, 25 gold each",
            "And a second one, at once",
        );
        app.beat();
        close_agent_view(app);
        app.annotate(
            "Agents",
            "Two agents working at once,\neach in its own worktree",
        );

        self.0.wait_for_agent_done(app, "ice-potions");
        self.0.wait_for_agent_done(app, "fire-potions");
        app.wait_until_shows("✨ feat: sell fire potions");
        app.annotate(
            "Sell fire potions",
            "Both done: their work\nwaits on their branches",
        );

        app.drag("📝 docs: opening hours", "✨ feat: sell fire potions");
        let fast_forward = "Fast-forward main to agent/fire-potions (1 commit)";
        app.wait_until_shows(fast_forward);
        app.annotate(fast_forward, "First: fire potions join main");
        app.click(fast_forward);
        wait_for_git(
            app,
            repo,
            &["log", "-1", "--format=%s", "main"],
            "✨ feat: sell fire potions",
        );
        app.beat();

        app.right_click("ice-potions");
        let merge = "Merge agent/ice-potions into main (1 conflicting file)";
        app.wait_until_shows(merge);
        app.annotate(merge, "Both agents changed the prices:\na conflict ahead");
        app.click(merge);
        wait_for_conflict(app, repo);
        open_merge_editor(app, "shop.js");
        app.click("Ours then theirs");
        app.beat();
        app.annotate("Result", "Keep both: fire and ice");
        save_merge_result(app, repo);
        app.click("Continue");
        app.wait_for("the merge commit", DEFAULT_WAIT, &mut |_| {
            git(repo, &["rev-list", "--parents", "-1", "HEAD"])
                .split(' ')
                .count()
                == 3
        });
        assert_eq!(
            git(repo, &["show", "HEAD:shop.js"]) + "\n",
            shop(&[("health", 10), ("fire", 20), ("ice", 25)])
        );
        let merge_subject = subject_of(repo, "HEAD");
        app.wait_until_shows(&merge_subject);
        app.beat();
        app.annotate(
            &merge_subject,
            "Lord Reflog defeated:\nboth agents' work, one history",
        );
        // The undo button is his: the reflog keeps every step of the fight.
        app.annotate("Undo", "And should you fall,\nthe reflog remembers");
    }
}
