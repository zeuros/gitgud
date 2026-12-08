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

- The module map below names each module's 2.x sources. Every module starts with a `//!` line: `grep -rm1 '^//!' crates/<crate>/src` lists what is where without opening files.
- A module's tests are in `<module>/tests.rs` (`#[cfg(test)] mod tests;`): read them only when changing tests. Tests that run real git use `gitgud_git::test_repo::TestRepo` (other crates: the `test-support` feature in dev-dependencies).
- Read the files the task touches, not whole crates. Keep files under ~400 lines: split a bigger one into submodules (`<module>/<area>.rs`, each with its `//!` line), re-exported from the module root so callers' paths don't change.

## Module map

2.x paths are under `src/app/` (`model/` is `lib/github-desktop/model/`); `{a,b}` lists several files.

| `gitgud-git` | 2.x sources |
|---|---|
| `git`, `error`, `shell_pool`, `git_path`, `error_message`, `credential`, `sequence_editor` | `src-tauri/src/{shell_pool,credential_helper,sequence_editor}.rs`, `services/git/{git-api,git-sign-in}.service.ts`, `utils/{git-path,error-message,git-credential}.utils.ts` |
| `log`, `commit`, `commit_files`, `file_history` | `services/git/{log-reader,file-history-reader}.service.ts`, `lib/github-desktop/{log,commit-files-changes*}.ts`, `model/{commit,commit-identity}.ts`, `utils/{log-utils,file-history.utils}.ts` |
| `branch`, `tag`, `remote`, `stash`, `worktree`, `permalink` | `services/git/{branch,tag,remote,stash,worktree}-reader.service.ts`, `model/{branch,display-ref}.ts`, `utils/{branch-utils,tag-utils,worktree-utils,permalink.utils}.ts` |
| `status`, `operation`, `diff`, `patch` | `services/git/working-directory.service.ts`, `services/conflict.service.ts`, `model/{status,workdir,change-set}.ts`, `lib/github-desktop/diff/`, `components/monaco-editor-view/monaco-patch-builder.ts`, `utils/operation-in-progress.utils.ts` |
| `rebase`, `interactive_rebase`, `undo` (`reflog`, `plan`, `journal`, `run`), `test_repo` (tests' temp repos) | `utils/{rebase,interactive-rebase,undo}.utils.ts` |

| `gitgud-core` | 2.x sources |
|---|---|
| `repos` (`repo`, `tabs`, `find`), `persistence`, `layout`, `settings`, `editor_command` | `stores/{git-repos,current-repo}.store.ts`, `services/{git-repository,settings}.service.ts`, `utils/{repository-utils,local-storage,store.utils,editor-command.utils}.ts` |
| `refresh` (`load`, `watch`), `watcher` | `services/{git-refresh,file-watcher}.service.ts`, `utils/file-watcher.utils.ts`, `src-tauri/src/commands/watcher.rs` |
| `graph` | `services/{graph-layout,log-builder.service}.ts` |
| `history`, `undo`, `rebase_plan` | `services/{git-command-history,undo,rebase,interactive-rebase,fixup,squash}.service.ts` |
| `auto_fetch`, `ahead_behind`, `conflict_prediction`, `update_check`, `report_issue`, `avatar` | `services/{auto-fetch,branch-ahead-behind,conflict-prediction,update-check,identicon-pipe}.service.ts`, `utils/{conflict-prediction,report-issue}.utils.ts`, `components/commit-section/commit-infos/avatar/` |
| `agents` (`processes`, `claude_files`, `labels`, `worktrees`, `search`), `agent_worktree`, `transcript`, `pty` | `services/{llm-sessions,agent-worktree,agent-terminals}.service.ts`, `utils/{llm-session-utils,agent-worktree-utils,claude-transcript-utils}.ts`, `src-tauri/src/commands/{agent,pty,transcript,process}.rs` |

| `gitgud-ui` | 2.x sources (`components/` unless named) |
|---|---|
| `app`, `tabs`, `titlebar`, `welcome` (`art`) | `repositories-view`, `repository-view`, `new-tab`, `window-controls`, `app-title`, `welcome-screen` |
| `toolbar` (`buttons`, `facts`, `links`) | `toolbar`, `worktree-badge`, `services/{push,git-workflow,update-check}.service.ts`, `utils/report-issue.utils.ts` |
| `left_panel` (`tree`, `rows`, `sections`, `interaction`, `background`, `menus`: `branch`, `other_refs`, `actions`) | `left-panel`, `tree-list`, `services/{branch,tag,stash,worktree}-context-menu.service.ts`, `services/create-{branch,tag}.service.ts`, `utils/tree-utils.ts` |
| `log_table` (`header`, `rows`, `columns`, `graph`, `chips`, `search`, `search_bar`, `selection`, `menu`) | `logs/` (canvas drawer, columns, row selection, search), `logs/chips`, `search-logs`, `services/commit-context-menu.service.ts` |
| `drag_drop` (`targets`, `items`, `steps`, `menu`) | `services/{branch,tag,log}-drag-drop.service.ts` |
| `commit_section` (`commit_details`, `commit_form`, `reword_form`, `file_list`, `file_tree`, `working_tree`, `menus`) | `commit-section/` (`commit-infos`, `avatar`, `identity-card`, `make-a-commit`, `commit-file-list`, `commits-timeline`), `services/{commit,working-dir-file-selection,committed-file-context-menu,unstaged-file-context-menu,identicon-pipe}.service.ts` |
| `diff_view` (`text_view`, `hunk_actions`, `open_in_editor`, `blame`, `file_history`, `image_view`), `merge_editor` | `monaco-editor-view/`, `merge-editor`, `services/file-diff{,-panel}.service.ts`, `utils/{diff-editor,editor-command,language-detection}.ts` |
| `dialogs/<name>` (`form`, `git_job` shared) | `dialogs/<name>-dialog`, `services/{gitgud-dialog,prompt,git-repository}.service.ts` |
| `agent_view`, `terminal` | `agent-view`, `services/agent-terminals.service.ts` |
| `toasts`, `shortcuts`, `theme`, `fonts`, `reflog`, `avatar` | `services/{toast,theme}.service.ts`, `utils/menu-shortcuts.ts`, `theme/gitgud-preset.ts`, `lord-reflog`, `commit-section/commit-infos/avatar` |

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

### Working on a task in an agent worktree

- Read only what the prompt and the module map name: the module, its 2.x sources and their specs. Don't read `docs/PLAN.md`, the git history or other crates unless the prompt says to.
- Write only the files you own. A shared line (a `mod` in `lib.rs`, a `Cargo.toml` dependency) is fine; name it in the report. No new crate unless the prompt allows it.
- Build and test only your crate (`-p`), never `--workspace` or `--release`; don't run the app.
- Commit on your worktree branch, one commit per area. No rebase, merge or push.
- Report in at most 10 lines: commit hashes and subjects, deviations from 2.x as bullets, open questions. Don't summarize the code.

### Orchestrating agents

- "Do the next N items" means N commits at least, one per item, even when the tests run once at the end.
- Prompts of a few lines: the task, the modules owned, anything the map lacks. Don't repeat the rules above.
- `model: "sonnet"` for mechanical ports (parsers and their specs); the default model for design work (layout, refresh pipeline, graph, editors).
- Group small areas into one agent; send follow-ups to a finished agent with `SendMessage` rather than spawning another.
- Assembly: cherry-pick each agent branch onto `rust` and resolve `lib.rs`/`Cargo.toml` conflicts. Then run `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` once. Remove the agent worktrees and branches afterwards.
