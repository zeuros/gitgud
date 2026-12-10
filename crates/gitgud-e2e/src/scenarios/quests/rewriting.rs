//! Quests 10 to 14: rewriting history by reword, fixup, squash and reordering, then undoing a mistake.

use gitgud_git::test_repo::TestRepo;

use super::{
    commit_files, git, menu_item, open_merge_editor, open_shop, quest, save_merge_result, shop,
    stage_all, wait_for_conflict, wait_for_git,
};
use crate::driver::{DEFAULT_WAIT, Driver};

/// The shop with mana committed in two steps, its first subject `mana_subject`.
fn mana_shop(mana_subject: &str) -> TestRepo {
    let repo = open_shop();
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 10)]))],
        mana_subject,
    );
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 15)]))],
        "✨ feat: mana costs more",
    );
    repo
}

quest!(
    Reword,
    "10-reword",
    mana_shop("✨ feat: sell mana potoins"),
    reword
);

/// Fixes a typo in a past commit's message.
fn reword(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("✨ feat: sell mana potoins");
    app.annotate("✨ feat: sell mana potoins", "A typo, two commits ago");

    app.click("✨ feat: sell mana potoins");
    app.wait_until_shows("Update message");
    app.annotate("Summary", "Edit the message here");
    app.click("Summary");
    app.press("ctrl+a");
    app.type_text("✨ feat: sell mana potions");
    app.beat();
    app.annotate("Update message", "Reword it");
    app.click("Update message");
    wait_for_git(
        app,
        repo,
        &["log", "-1", "--format=%s", "HEAD~"],
        "✨ feat: sell mana potions",
    );
    app.wait_until_shows("✨ feat: sell mana potions");
    app.annotate(
        "✨ feat: sell mana potions",
        "Fixed: this commit and the ones\nafter it got new SHAs",
    );
}

quest!(Fixup, "11-fixup", fixup_repo(), fixup);

fn fixup_repo() -> TestRepo {
    let repo = open_shop();
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 10)]))],
        "✨ feat: sell mana potions",
    );
    commit_files(
        &repo,
        &[(
            "README.md",
            "# Potion shop\n\nSells potions to adventurers.\n\nOpen from dawn to dusk. Thanks for visiting!\n",
        )],
        "📝 docs: thank the adventurers",
    );
    repo
}

/// Adds a forgotten file to a past commit.
fn fixup(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("📝 docs: thank the adventurers");
    // The recipe "✨ feat: sell mana potions" forgot.
    repo.write("recipes.md", "# Recipes\n\n- mana: blue herb + moonwater\n");
    app.wait_until_shows("WIP");
    app.annotate(
        "✨ feat: sell mana potions",
        "This commit forgot\nthe mana recipe",
    );

    app.click("WIP");
    app.wait_until_shows("recipes.md");
    app.click("recipes.md");
    app.annotate("recipes.md", "Here it is");
    stage_all(app, repo);

    app.wait_until_enabled("Fixup");
    app.annotate("Fixup", "Fixup: add the staged changes\nto a past commit");
    app.click("Fixup");
    app.wait_until_shows("Click a commit to fixup the staged changes into it");
    app.annotate("✨ feat: sell mana potions", "Then click the commit");
    app.click("✨ feat: sell mana potions");
    app.wait_for("the fixup to be squashed", DEFAULT_WAIT, &mut |_| {
        git(repo, &["show", "--name-only", "--format=", "HEAD~"]) == "recipes.md\nshop.js"
            && git(repo, &["--no-optional-locks", "status", "--porcelain"]).is_empty()
    });
    app.beat();
    app.click("✨ feat: sell mana potions");
    app.annotate(
        "✨ feat: sell mana potions",
        "The recipe is in it now:\nno extra \"fix\" commit",
    );
    assert_eq!(git(repo, &["rev-list", "--count", "HEAD"]), "4");
}

quest!(Squash, "12-squash", squash_repo(), squash);

fn squash_repo() -> TestRepo {
    let repo = open_shop();
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 10)]))],
        "✨ feat: sell mana potions",
    );
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 15)]))],
        "wip",
    );
    commit_files(
        &repo,
        &[("recipes.md", "# Recipes\n\n- mana: blue herb + moonwater\n")],
        "🚧 wip: forgot the recipe",
    );
    repo
}

/// Melds three commits of one feature into one.
fn squash(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("🚧 wip: forgot the recipe");
    app.annotate(
        "🚧 wip: forgot the recipe",
        "Three commits for one feature,\ntwo of them \"wip\"",
    );

    app.click("🚧 wip: forgot the recipe");
    app.beat();
    app.click_with("shift", "✨ feat: sell mana potions");
    app.annotate("wip", "Shift+click: select all three");

    menu_item(
        app,
        "wip",
        "Squash 3 commits…",
        "Squash: meld them into one",
    );
    app.wait_until_shows("Description");
    app.annotate(
        "Description",
        "Their messages, combined:\nwrite the one you want",
    );
    app.click("Description");
    app.press("ctrl+a");
    app.type_text("Mana costs 15, recipe included.");
    app.beat();
    app.click("Squash");
    wait_for_git(
        app,
        repo,
        &["log", "--format=%s"],
        "✨ feat: sell mana potions\n📝 docs: opening hours\n🔧 chore: open the potion shop",
    );
    app.wait_for(
        "the squashed commits to leave the log",
        DEFAULT_WAIT,
        &mut |app| !app.shows("wip"),
    );
    app.annotate(
        "✨ feat: sell mana potions",
        "One clean commit,\nready to push",
    );
}

quest!(
    ReorderConflict,
    "13-reorder-conflict",
    reorder_repo(),
    reorder_conflict
);

fn reorder_repo() -> TestRepo {
    let repo = TestRepo::empty();
    commit_files(
        &repo,
        &[
            ("potions.txt", "health\n"),
            ("README.md", "# Potion shop\n"),
        ],
        "🔧 chore: open the potion shop",
    );
    commit_files(
        &repo,
        &[("potions.txt", "health\nmana\n")],
        "✨ feat: sell mana potions",
    );
    commit_files(
        &repo,
        &[("potions.txt", "health\nmana\nfire\n")],
        "✨ feat: sell fire potions",
    );
    commit_files(
        &repo,
        &[("README.md", "# Potion shop\n\nOpen from dawn to dusk.\n")],
        "📝 docs: opening hours",
    );
    repo
}

/// Moves fire before mana in an interactive rebase, through a conflict on each commit replayed.
fn reorder_conflict(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("✨ feat: sell fire potions");
    app.annotate("✨ feat: sell fire potions", "Fire should come before mana");

    menu_item(
        app,
        "✨ feat: sell mana potions",
        "Interactive rebase from this commit…",
        "An interactive rebase\nfrom mana on",
    );
    let move_down = "Move ✨ feat: sell fire potions down";
    app.wait_until_shows(move_down);
    app.annotate(move_down, "Move fire below mana:\nreplayed before it");
    app.click(move_down);
    app.beat();
    app.click("Rebase");

    // Replaying fire onto the shop's opening, which has no mana yet.
    wait_for_conflict(app, repo);
    app.annotate("Continue", "Conflict! Both commits\nedited the same lines");
    open_merge_editor(app, "potions.txt");
    app.annotate(
        "Ours",
        "\"ours\": in a rebase, the base\nyou replay onto (no mana yet)",
    );
    app.annotate("Theirs", "\"theirs\": your commit,\nwritten after mana");
    app.click("Accept ours");
    app.click("Result");
    app.press("ctrl+End");
    app.type_text("fire\n");
    app.beat();
    app.annotate("Result", "Keep only fire's change:\nmana comes later");
    save_merge_result(app, repo);
    continue_rebase(app, repo);

    // Replaying mana on top of fire.
    wait_for_conflict(app, repo);
    app.annotate("Continue", "Now mana replays\nonto fire: one more");
    open_merge_editor(app, "potions.txt");
    app.click("Ours then theirs");
    app.beat();
    app.annotate("Result", "Keep both potions");
    save_merge_result(app, repo);
    continue_rebase(app, repo);

    app.wait_for("the rebase to end", DEFAULT_WAIT, &mut |app| {
        !app.shows("Continue") && !repo.path.join(".git/rebase-merge").exists()
    });
    assert_eq!(
        git(repo, &["log", "--format=%s"]),
        "📝 docs: opening hours\n✨ feat: sell mana potions\n✨ feat: sell fire potions\n🔧 chore: open the potion shop"
    );
    assert_eq!(git(repo, &["show", "HEAD~2:potions.txt"]), "health\nfire");
    assert_eq!(
        git(repo, &["show", "HEAD:potions.txt"]),
        "health\nfire\nmana"
    );
    app.beat();
    app.annotate(
        "✨ feat: sell fire potions",
        "Quest cleared:\nfire now comes first",
    );
}

/// Continues the rebase, then waits for git to move past the resolved commit.
fn continue_rebase(app: &mut impl Driver, repo: &TestRepo) {
    let done_path = repo.path.join(".git/rebase-merge/done");
    let applied_count =
        || std::fs::read_to_string(&done_path).map_or(0, |done| done.lines().count());
    let applied_before = applied_count();
    app.annotate("Continue", "Continue the rebase");
    app.click("Continue");
    app.wait_for(
        "git to move past the resolved commit",
        DEFAULT_WAIT,
        &mut |_| applied_count() != applied_before,
    );
    app.beat();
}

quest!(
    Undo,
    "14-undo",
    mana_shop("✨ feat: sell mana potions"),
    undo
);

/// Drops a commit by mistake, then undoes it.
fn undo(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("✨ feat: mana costs more");
    menu_item(
        app,
        "✨ feat: mana costs more",
        "Drop commit",
        "Oops: dropping the wrong commit",
    );
    // Dropping HEAD asks first.
    app.wait_until_shows("Drop");
    app.click("Drop");
    wait_for_git(
        app,
        repo,
        &["log", "-1", "--format=%s"],
        "✨ feat: sell mana potions",
    );
    app.wait_for(
        "the dropped commit to leave the log",
        DEFAULT_WAIT,
        &mut |app| !app.shows("✨ feat: mana costs more"),
    );
    app.annotate("✨ feat: sell mana potions", "It's gone…");

    app.annotate("Undo", "Undo: git's reflog remembers\nwhere HEAD was");
    app.click("Undo");
    wait_for_git(
        app,
        repo,
        &["log", "-1", "--format=%s"],
        "✨ feat: mana costs more",
    );
    app.wait_until_shows("✨ feat: mana costs more");
    app.annotate(
        "✨ feat: mana costs more",
        "…and back. Nothing committed\nis ever really lost",
    );
}
