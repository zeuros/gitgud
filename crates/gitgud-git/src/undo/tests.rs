use super::*;
use crate::test_repo::{TestRepo, configure, git_in, try_git_in};

mod history;
mod journal;
mod refs;
mod stash;

// Runs the plans against a real repository: what matters is where git ends up, not the commands picked.
struct Fixture {
    repo: TestRepo,
}

impl Fixture {
    fn new() -> Self {
        Self {
            repo: TestRepo::new(),
        }
    }

    fn git(&self, args: &[&str]) -> String {
        self.repo.run(args)
    }

    fn fails(&self, args: &[&str]) -> bool {
        !try_git_in(&self.repo.path, args, &[]).status.success()
    }

    #[cfg(unix)]
    fn git_with(&self, args: &[&str], extra_env: &[(&str, &str)]) {
        let output = try_git_in(&self.repo.path, args, extra_env);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn write(&self, file: &str, content: &str) {
        self.repo.write(file, content);
    }

    fn commit(&self, file: &str) -> String {
        self.repo.commit(file, file, &format!("add {file}"))
    }

    fn commit_with(&self, file: &str, content: &str, message: &str) -> String {
        self.repo.commit(file, content, message)
    }

    fn head(&self) -> String {
        self.repo.head()
    }

    fn branch(&self) -> String {
        self.git(&["rev-parse", "--abbrev-ref", "HEAD"])
    }

    fn status(&self) -> String {
        self.git(&["status", "--porcelain"])
    }

    fn reflog(&self) -> Vec<ReflogEntry> {
        reflog(&self.repo.git()).unwrap()
    }

    /// A git command run by the user through the app.
    fn act(&self, args: &[&str]) -> Result<()> {
        let git = self.repo.git();
        run_journaled(&git, args, || {
            run_git(&git, &strings(args), None, None).map(|_| ())
        })
    }

    fn run(&self, plan: Option<UndoPlan>) -> String {
        let plan = plan.expect("Nothing to do");
        run_plan(&self.repo.git(), &plan).unwrap();
        plan.label
    }

    fn undo(&self) -> String {
        self.run(plan_undo(&self.reflog()))
    }

    fn redo(&self) -> String {
        self.run(plan_redo(&self.reflog()))
    }

    fn undo_label(&self) -> Option<String> {
        plan_undo(&self.reflog()).map(|plan| plan.label)
    }

    fn redo_label(&self) -> Option<String> {
        plan_redo(&self.reflog()).map(|plan| plan.label)
    }
}

/// Commits `file` on a new `feature` branch, back on main; returns the commit.
fn feature_with(f: &Fixture, file: &str) -> String {
    f.git(&["checkout", "-q", "-b", "feature"]);
    let tip = f.commit(file);
    f.git(&["checkout", "-q", "main"]);
    tip
}
