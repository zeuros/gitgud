//! Quests 4 to 8: combining branches by fast-forward, merge, a merge with a conflict, rebase and cherry-pick.

use gitgud_git::test_repo::TestRepo;

use super::{
    commit_files, diverged_shop, git, menu_item, open_merge_editor, open_shop, quest,
    save_merge_result, sell_mana, shop, subject_of, wait_for_conflict, wait_for_git,
};
use crate::driver::{DEFAULT_WAIT, Driver};

quest!(
    FastForward,
    "04-fast-forward",
    fast_forward_repo(),
    fast_forward
);

fn fast_forward_repo() -> TestRepo {
    let repo = open_shop();
    sell_mana(&repo);
    repo.run(&["switch", "-q", "main"]);
    repo
}

/// main is an ancestor of feature/mana: merging just slides main forward, no merge commit.
fn fast_forward(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("✨ feat: mana costs more");
    app.annotate(
        "main",
        "main is behind:\nfeature/mana only adds commits on top",
    );
    app.annotate("✨ feat: mana costs more", "Drag main onto feature/mana");

    app.drag("📝 docs: opening hours", "✨ feat: mana costs more");
    let item = "Fast-forward main to feature/mana (2 commits)";
    app.wait_until_shows(item);
    app.annotate(item, "Nothing to combine:\nmain can just move forward");
    app.click(item);
    wait_for_git(
        app,
        repo,
        &["log", "-1", "--format=%s"],
        "✨ feat: mana costs more",
    );
    app.beat();
    app.annotate(
        "✨ feat: mana costs more",
        "Fast-forward: the label slid up,\nno merge commit, history stays straight",
    );
}

quest!(Merge, "05-merge", diverged_shop(), merge);

/// Both branches moved on: merging them makes a merge commit with two parents.
fn merge(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("🐛 fix: typo in the README");
    app.annotate("mana", "feature/mana has commits\nmain doesn't…");
    app.annotate(
        "🐛 fix: typo in the README",
        "…and main moved on too:\nthe branches diverged",
    );

    menu_item(
        app,
        "mana",
        "Merge feature/mana into main",
        "Right-click → Merge",
    );
    let merge_subject = wait_for_merge_commit(app, repo);
    app.annotate(
        &merge_subject,
        "A merge commit:\ntwo parents join both histories",
    );
}

/// Waits for HEAD to be a merge commit, then for its row; its subject.
fn wait_for_merge_commit(app: &mut impl Driver, repo: &TestRepo) -> String {
    app.wait_for("the merge commit", DEFAULT_WAIT, &mut |_| {
        git(repo, &["rev-list", "--parents", "-1", "HEAD"])
            .split(' ')
            .count()
            == 3
    });
    let subject = subject_of(repo, "HEAD");
    app.wait_until_shows(&subject);
    app.beat();
    subject
}

quest!(
    MergeConflict,
    "06-merge-conflict",
    merge_conflict_repo(),
    merge_conflict
);

/// main and feature/mana each add a potion at the same place in the prices.
fn merge_conflict_repo() -> TestRepo {
    let repo = open_shop();
    repo.run(&["switch", "-q", "-c", "feature/mana"]);
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 15)]))],
        "✨ feat: sell mana potions",
    );
    repo.run(&["switch", "-q", "main"]);
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 10), ("fire", 20)]))],
        "✨ feat: sell fire potions",
    );
    repo
}

/// The merge's conflict, announced in the menu, then resolved in the merge editor.
fn merge_conflict(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("✨ feat: sell fire potions");
    app.annotate("✨ feat: sell fire potions", "main added fire potions…");
    app.annotate(
        "✨ feat: sell mana potions",
        "…and feature/mana added mana\nat the same place",
    );

    menu_item(
        app,
        "mana",
        "Merge feature/mana into main (1 conflicting file)",
        "GitGud sees it coming:\na conflict, before you merge",
    );
    wait_for_conflict(app, repo);
    app.annotate("Continue", "The merge waits for you");

    open_merge_editor(app, "shop.js");
    app.annotate("Ours", "\"ours\": main,\nthe branch you merge into");
    app.annotate("Theirs", "\"theirs\": feature/mana");
    app.click("Ours then theirs");
    app.beat();
    app.annotate("Result", "Keep both potions");
    save_merge_result(app, repo);
    app.annotate("Continue", "Continue: commit the merge");
    app.click("Continue");
    let merge_subject = wait_for_merge_commit(app, repo);
    assert_eq!(
        git(repo, &["show", "HEAD:shop.js"]) + "\n",
        shop(&[("health", 10), ("fire", 20), ("mana", 15)])
    );
    app.annotate(
        &merge_subject,
        "Conflict resolved:\nboth changes, one merge commit",
    );
}

quest!(Rebase, "07-rebase", rebase_repo(), rebase);

fn rebase_repo() -> TestRepo {
    let repo = diverged_shop();
    repo.run(&["switch", "-q", "feature/mana"]);
    repo
}

/// Replays feature/mana's commits on top of main, by dragging it there.
fn rebase(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("🐛 fix: typo in the README");
    app.annotate(
        "🐛 fix: typo in the README",
        "Diverged again:\nmain got a commit since",
    );
    app.annotate("✨ feat: mana costs more", "Drag feature/mana onto main");

    app.drag("✨ feat: mana costs more", "🐛 fix: typo in the README");
    let item = "Rebase feature/mana onto main (2 commits)";
    app.wait_until_shows(item);
    app.annotate(item, "Rebase: replay its commits\non top of main");
    app.click(item);
    wait_for_git(
        app,
        repo,
        &["log", "--format=%s"],
        "✨ feat: mana costs more\n✨ feat: sell mana potions\n🐛 fix: typo in the README\n📝 docs: opening hours\n\
         🔧 chore: open the potion shop",
    );
    app.beat();
    app.annotate(
        "✨ feat: mana costs more",
        "Same changes, new commits (new SHAs)\nhistory is a straight line",
    );
}

quest!(
    CherryPick,
    "08-cherry-pick",
    cherry_pick_repo(),
    cherry_pick
);

fn cherry_pick_repo() -> TestRepo {
    let repo = open_shop();
    repo.run(&["switch", "-q", "-c", "feature/mana"]);
    commit_files(
        &repo,
        &[("recipes.md", "# Recipes\n\n- mana: blue herb + moonwater\n")],
        "✨ feat: mana recipe",
    );
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 5)]))],
        "🐛 fix: health potions cost 5",
    );
    commit_files(
        &repo,
        &[(
            "recipes.md",
            "# Recipes\n\n- mana: blue herb + moonwater\n- label: TODO\n",
        )],
        "🚧 wip: mana potion label",
    );
    repo.run(&["switch", "-q", "main"]);
    repo
}

/// Copies one commit of feature/mana onto main.
fn cherry_pick(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("🐛 fix: health potions cost 5");
    app.annotate("🐛 fix: health potions cost 5", "main needs this fix…");
    app.annotate(
        "🚧 wip: mana potion label",
        "…but not the unfinished rest\nof feature/mana",
    );

    menu_item(
        app,
        "🐛 fix: health potions cost 5",
        "Cherry-pick commit",
        "Cherry-pick: copy this commit onto HEAD",
    );
    wait_for_git(
        app,
        repo,
        &["log", "-1", "--format=%s", "main"],
        "🐛 fix: health potions cost 5",
    );
    app.beat();
    app.annotate("main", "A copy on main: same change,\nnew commit, new SHA");
    app.annotate("mana", "feature/mana is untouched");
    assert_eq!(
        subject_of(repo, "feature/mana"),
        "🚧 wip: mana potion label"
    );
}
