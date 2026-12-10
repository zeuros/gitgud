//! Port of `e2e/push.spec.ts`: a branch already on the remote without an upstream, its history rewritten since:
//! once the upstream is chosen, push offers to force push rather than running a push git rejects.

use std::path::Path;

use gitgud_git::test_repo::git_in;
use tempfile::TempDir;

use super::Scenario;
use crate::demo_repo::DemoRepos;
use crate::driver::{DEFAULT_WAIT, Driver};

const PUSH: &str = "Push";

pub struct Push {
    demo: DemoRepos,
    remote: TempDir,
}

impl Scenario for Push {
    const NAME: &'static str = "push";

    fn create() -> Self {
        let demo = DemoRepos::create();
        let remote = tempfile::tempdir().unwrap();
        git_in(remote.path(), &["init", "-q", "--bare"]);
        demo.git(&["remote", "add", "origin", remote.path().to_str().unwrap()]);
        demo.git(&["push", "-q", "origin", "main"]);
        demo.git(&[
            "commit",
            "-q",
            "--amend",
            "-m",
            "📝 docs: update the README",
        ]);
        Self { demo, remote }
    }

    fn repo_path(&self) -> &Path {
        &self.demo.base
    }

    fn run(&self, app: &mut impl Driver) {
        let Self { demo, remote } = self;
        app.wait_until_shows("📝 docs: update the README");

        // Chooses the upstream.
        app.right_click("main");
        app.click("Set upstream");
        app.wait_until_shows("Submit");
        app.beat();
        app.click("Submit");
        app.wait_for("the upstream", DEFAULT_WAIT, &mut |_| {
            demo.try_git(&["config", "branch.main.remote"]).as_deref() == Some("origin")
        });

        // The remote has the old commit: push asks how to reconcile instead of failing.
        // Until the branch's counts are loaded, push runs plain and git rejects it: press it again.
        app.wait_for("the push to ask", DEFAULT_WAIT, &mut |app| {
            if !app.shows("Force push") {
                app.click(PUSH);
            }
            app.shows("Force push")
        });
        app.beat();
        app.click("Force push");
        app.wait_for(
            "the rewritten main on the remote",
            DEFAULT_WAIT,
            &mut |_| {
                git_in(remote.path(), &["rev-parse", "main"]).trim()
                    == demo.git(&["rev-parse", "main"])
            },
        );
        assert_eq!(
            demo.git(&["rev-parse", "--abbrev-ref", "main@{u}"]),
            "origin/main"
        );
    }
}
