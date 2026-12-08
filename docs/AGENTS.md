# Agent guide

Read this when porting a module from 2.x or running agents.

## Module map

2.x paths are under `src/app/` (`model/` is `lib/github-desktop/model/`); `{a,b}` lists several files.

| `gitgud-git` | 2.x sources |
|---|---|
| `git`, `error`, `shell_pool`, `git_path`, `error_message`, `credential`, `sequence_editor` | `src-tauri/src/{shell_pool,credential_helper,sequence_editor}.rs`, `services/git/{git-api,git-sign-in}.service.ts`, `utils/{git-path,error-message,git-credential}.utils.ts` |
| `log`, `commit`, `commit_files`, `file_history` | `services/git/{log-reader,file-history-reader}.service.ts`, `lib/github-desktop/{log,commit-files-changes*}.ts`, `model/{commit,commit-identity}.ts`, `utils/{log-utils,file-history.utils}.ts` |
| `branch`, `tag`, `remote`, `stash`, `worktree`, `permalink` | `services/git/{branch,tag,remote,stash,worktree}-reader.service.ts`, `model/{branch,display-ref}.ts`, `utils/{branch-utils,tag-utils,worktree-utils,permalink.utils}.ts` |
| `status`, `operation`, `diff`, `lfs`, `patch` | `services/git/working-directory.service.ts`, `services/conflict.service.ts`, `model/{status,workdir,change-set}.ts`, `lib/github-desktop/diff/`, `components/monaco-editor-view/monaco-patch-builder.ts`, `utils/operation-in-progress.utils.ts` |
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

## Agent tasks

### Working on a task in an agent worktree

- Read only what the prompt and the module map name: the module, its 2.x sources and their specs. Don't read `docs/PLAN.md`, the git history or other crates unless the prompt says to.
- Write only the files you own. A shared line (a `mod` in `lib.rs`, a `Cargo.toml` dependency) is fine; name it in the report. No new crate unless the prompt allows it.
- Build and test only your crate (`-p`), never `--workspace` or `--release`; don't run the app.
- Commit on your worktree branch, one commit per area. No rebase, merge or push.
- Report in at most 10 lines: commit hashes and subjects, deviations from 2.x as bullets, open questions. Don't summarize the code.

### Orchestrating agents

- "Do the next N items" means N commits at least, one per item, even when the tests run once at the end.
- Prompts of a few lines: the task, the modules owned, anything the map lacks. Don't repeat the `CLAUDE.md` or worktree rules.
- `model: "sonnet"` for mechanical ports (parsers and their specs); the default model for design work (layout, refresh pipeline, graph, editors).
- Group small areas into one agent; send follow-ups to a finished agent with `SendMessage` rather than spawning another.
- Assembly: cherry-pick each agent branch onto `rust` and resolve `lib.rs`/`Cargo.toml` conflicts. Then run `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` once. Remove the agent worktrees and branches afterwards.
