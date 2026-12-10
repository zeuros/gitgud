//! Port of `e2e/menu-shortcuts.spec.ts`: a letter typed in an open menu runs its item or opens its submenu, the
//! selected commit's shortcuts run from the focused log, and Shift+F10 opens its menu. Which letter each item gets is
//! unit tested in `gitgud_ui::menu::keys`.

use std::path::Path;

use gitgud_git::test_repo::TestRepo;

use super::Scenario;
use crate::driver::{DEFAULT_WAIT, Driver};

pub struct MenuShortcuts(TestRepo);

impl Scenario for MenuShortcuts {
    const NAME: &'static str = "menu-shortcuts";

    fn create() -> Self {
        let repo = TestRepo::new();
        repo.commit("b.txt", "b\n", "✨ feat: two");
        repo.commit("c.txt", "c\n", "✨ feat: three");
        Self(repo)
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;

        // B, the shortcut of "Create branch here…", is its letter too.
        open_menu(app, "✨ feat: two");
        app.type_text("b");
        wait_for_branch_prompt(app);

        // M, the first letter of "Reset main to this commit" not taken by an item above it, then S for Soft.
        let head_before = repo.head();
        open_menu(app, "✨ feat: two");
        app.type_text("m");
        app.wait_until_shows("Soft: undo the commits, keep their changes staged");
        app.type_text("s");
        app.wait_for("the soft reset", DEFAULT_WAIT, &mut |_| {
            repo.run(&["log", "-1", "--format=%s"]).trim() == "✨ feat: two"
        });
        assert_eq!(
            repo.run(&["diff", "--cached", "--name-only"]).trim(),
            "c.txt"
        );
        repo.run(&["reset", "--soft", &head_before]);
        app.wait_until_shows("✨ feat: three");

        // A click selects the row and focuses the log.
        app.click("✨ feat: two");
        app.beat();
        app.press("B");
        wait_for_branch_prompt(app);

        app.click("✨ feat: two");
        app.beat();
        app.press("shift+F10");
        app.wait_until_shows("Create tag here…");
        app.press("Escape");
        app.wait_for("the menu to close", DEFAULT_WAIT, &mut |app| {
            !app.shows("Create tag here…")
        });
    }
}

fn open_menu(app: &mut impl Driver, subject: &str) {
    app.wait_until_shows(subject);
    app.right_click(subject);
    app.wait_until_shows("Create branch here…");
    app.beat();
}

/// The prompt "Create branch here…" opens, its menu closed; closes it.
fn wait_for_branch_prompt(app: &mut impl Driver) {
    app.wait_until_shows("Create branch");
    assert!(!app.shows("Create branch here…"), "the menu stayed open");
    app.press("Escape");
    app.wait_for("the prompt to close", DEFAULT_WAIT, &mut |app| {
        !app.shows("Create branch")
    });
}
