## GitGud 3: the Rust rewrite

GitGud 2.x is a Tauri 2 + Angular app (`src/`, `src-tauri/`, `e2e/`). This branch rewrites it in Rust with egui (storytold's fork, as GitCraft uses), in `crates/`; the plan and its open questions are in `docs/PLAN.md`. The 2.x sources stay in the tree until the switchover (P9): read them only to port a feature or check how 2.x behaves; never edit, build or run them.

| Crate | What it holds |
|---|---|
| `gitgud-git` | Running git (`Git`, shell pool, credentials, sequence editor) and parsing its output. No state. |
| `gitgud-core` | The open repositories, refresh pipeline, watcher, settings, agents: everything without a UI. |
| `gitgud-ui` | The egui views. |
| `gitgud` | The binary. |

## Commands

- Builds share one target dir, `<git common dir>/cargo-target`: on this machine `.claude/worktrees/.cargo/config.toml` sets it for every worktree. Elsewhere, `export CARGO_TARGET_DIR="$(git rev-parse --path-format=absolute --git-common-dir)/cargo-target"`.
- `cargo test -p <crate>`, `cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo fmt`. `--workspace` for the whole check.
- `cargo run -p gitgud` runs the app.
- `scripts/check_egui_fork.sh` checks the egui fork revisions match GitCraft's.
- `cargo test -p gitgud-e2e` runs the e2e scenarios headless (HD, 1280x720). `cargo xtask video|screenshots [name…]` runs them on Xvfb (needs `xdotool`, `ffmpeg`, `import`, AT-SPI) into `e2e-output/`. Scenarios are in `crates/gitgud-e2e/src/scenarios/`, written against `Driver`; widgets are found by accessible label, so give new views one.

## Finding code

- `docs/AGENTS.md` maps each module to its 2.x sources. Every module starts with a `//!` line: `grep -rm1 '^//!' crates/<crate>/src` lists what is where without opening files.
- A module's tests are in `<module>/tests.rs` (`#[cfg(test)] mod tests;`): read them only when changing tests. Tests that run real git use `gitgud_git::test_repo::TestRepo` (other crates: the `test-support` feature in dev-dependencies).
- Read the files the task touches, not whole crates. Keep files under ~400 lines: split a bigger one into submodules (`<module>/<area>.rs`, each with its `//!` line), re-exported from the module root so callers' paths don't change.

## Code rules

- No compatibility with 2.x: don't keep its file, keyring or JSON formats, names or quirks. Reuse its logic only where it's better than the clean Rust way.
- Plain functions over data, small structs, no trait with a single implementation; readers are `fn branches(git: &Git) -> Result<Vec<Branch>>`.
- Port a feature's 2.x spec with it, into the module's `tests.rs`. No e2e or release build unless asked.
- A name says what the value is, including its kind or unit: `main_worktree_path`, `poll_ms`, `branch_name`. No abbreviations or one-letter names, except loop indexes and short closure parameters. If a name needs a comment, rename it.
- Git's own vocabulary (main worktree, linked worktree, upstream…), one term per concept across code, tests and UI.
- Comments: one terse line, only when needed, saying what the code does or why, not its history.
- Commits: gitmoji + conventional subject (`✨ feat(git): status reader and parser`), one body line at most.
- One commit per plan item or area, each building and passing its tests. Split a core change from the UI using it,
  and a removal from an addition. Aim for under ~300 changed lines, not counting tests, assets and `Cargo.lock`.

## Agent tasks

Working in an agent worktree or orchestrating agents: read `docs/AGENTS.md` first.
