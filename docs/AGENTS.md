# Agent guide

Read this when running agents.

## Agent tasks

### Working on a task in an agent worktree

- Read only what the prompt names: the module and its tests. Don't read `docs/PLAN.md`, the git history or other crates unless the prompt says to.
- Write only the files you own. A shared line (a `mod` in `lib.rs`, a `Cargo.toml` dependency) is fine; name it in the report. No new crate unless the prompt allows it.
- Build and test only your crate (`-p`), never `--workspace` or `--release`; don't run the app.
- Commit on your worktree branch, one commit per area. No rebase, merge or push.
- Report in at most 10 lines: commit hashes and subjects, deviations from the prompt as bullets, open questions. Don't summarize the code.

### Orchestrating agents

- "Do the next N items" means N commits at least, one per item, even when the tests run once at the end.
- Prompts of a few lines: the task and the modules owned. Don't repeat the `CLAUDE.md` or worktree rules.
- `model: "sonnet"` for mechanical ports (parsers and their specs); the default model for design work (layout, refresh pipeline, graph, editors).
- Group small areas into one agent; send follow-ups to a finished agent with `SendMessage` rather than spawning another.
- Assembly: cherry-pick each agent branch onto `main` and resolve `lib.rs`/`Cargo.toml` conflicts. Then run `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` once. Remove the agent worktrees and branches afterwards.
