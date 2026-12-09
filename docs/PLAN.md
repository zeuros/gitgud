# Plan: rewriting GitGud in Rust

GitGud moves from Tauri + Angular to a native egui app, on the long-lived `rust` branch. Angular stays on main and keeps shipping 2.x until the switch; the Rust app ships as 3.0.0.

## Decisions

- **UI:** egui/eframe on storytold's egui fork, with the same `[patch.crates-io]` revisions as GitCraft. `scripts/check_egui_fork.sh` checks they still match.
- **Editors:** rustext (`rustext-egui` with `storytold-egui`, `rustext-diff`, `rustext-syntax` with only the grammars GitGud needs).
- **Git:** the git CLI through the shell pool for reads and writes, porting the TS parsers. gix comes later (P10), one reader at a time, only where it is both measurably faster and simpler.
- **Look:** a simple look-alike of today's UI, not pixel-perfect. Same layout; the theme keeps the palette (light and dark), the font, radii and spacing.
- **GitCraft:** an independent app. Per piece, take GitCraft's code when it's better than the TS one, then cut it down to what GitGud does. Each borrowed piece is one commit naming its GitCraft source file. Borrowed code is GPL-3.0-only, so GitGud becomes GPL-3.0-only.
- **No 2.x compatibility:** no import of 2.x settings or saved data, no matching formats; clean code first, reusing 2.x logic only where it's better.
- **Style:** plain functions over data (`fn parse_log(&str) -> Vec<Commit>`) and small structs. No service layer, no trait without two implementations.
- **Platforms:** Linux, Windows, macOS.
- **Build:** cargo only, with an `xtask` crate. The `docs/` website stays plain HTML.

## What's being replaced

| Today | Rust replacement |
|---|---|
| Angular services, stores, utils, `lib/github-desktop` (~16k lines, 2.4k of specs) | `gitgud-git` and `gitgud-core`; the specs become Rust tests |
| Angular templates, SCSS, PrimeNG | `gitgud-ui`, an egui app |
| Monaco, mismerge, shiki, `monaco-patch-builder` | rustext editors and `rustext-diff` |
| xterm.js | `alacritty_terminal` with an egui view, from GitCraft |
| Tauri commands, `tauri-bridge.ts` | direct function calls |
| `src-tauri` (2.4k lines) | kept as modules: `shell_pool`, `watcher`, `credential_helper`, `sequence_editor`, `pty`, `transcript`, `process` |
| WebdriverIO e2e, `npm run video`, quests | Rust scenarios, headless and on Xvfb with ffmpeg |
| Tauri bundler, npm scripts | cargo-packager and `cargo xtask` |

## Workspace

```
crates/
  gitgud-git    run git (shell pool), parsers, models, credential helper, sequence editor
  gitgud-core   state, refresh pipeline, watcher, graph layout, undo, rebase planning, agents, transcripts, settings
  gitgud-ui     egui: theme, widgets, views, dialogs, context menus, drag and drop
  gitgud        binary: eframe, CLI modes (--git-credential, sequence editor)
  gitgud-e2e    scenarios, headless driver (kittest), live driver (Xvfb)   [P7]
xtask/          version, video, quests, screenshots, package                [P7, P8]
```

The core has no UI; the UI crate stays thin. `src-tauri` is excluded from the workspace until P9.

## Architecture

1. **Async.** Git work runs on a thread pool; each result goes through a channel, then `ctx.request_repaint()`. RxJS `switchMap` becomes a generation counter per query (status, log, branches): older results are dropped. Long CLI calls get a cancel token that kills the process.
2. **State.** `GitRepositoryStore` and `CurrentRepoStore` become `Repos` and `CurrentRepo` in `gitgud-core`. `computed()` values become projections cached per revision. The UI reads `&State` and returns `Action`s, which the core applies.
3. **Persistence.** JSON in the config dir (`directories`); eframe keeps the window state.
4. **Git.** Every call goes through the shell pool. Each reader is one function, `fn branches(git: &Git) -> Result<Vec<Branch>>`, so a later switch to gix stays local to it. Actions go through one function, as `gitAction` does, for history and undo. Credentials, `GIT_EDITOR=:`, the sequence editor and `detach_from_terminal` move over as they are.
   - Diffs: both versions come from `git show <rev>:<path>` and `rustext-diff` computes the hunks; no unified diff to parse. Partial staging writes the wanted content with `git hash-object -w` and `git update-index --cacheinfo`.
5. **Refresh.** As today: working-tree batches refresh the status; git-state batches newer than the last log load run a full refresh; window focus refreshes status and rebase state.

## Phases

Each phase ends with `cargo clippy -D warnings` and `cargo test` green on Linux, Windows and macOS.

**P0. Setup**
- [x] Workspace, fork patches, rustext dependency, empty eframe window.
- [x] CI on three OSes: clippy, tests, the egui fork check.
- [x] Fonts: Nunito and an icon font (check licenses before bundling).
- [x] Theme module: palette light and dark, font, radii, spacing.
- [x] Custom titlebar: `decorations(false)`, window controls, resize edges.

**P1. `gitgud-git`**
- [x] Models: `Commit`, `Branch`, `Tag`, `Stash`, `Worktree`, `WorkingDirectoryFileChange`.
- [x] Port the unit specs first: they're the specification.
- [x] Port the readers and parsers from `services/git/*-reader` and `lib/github-desktop`, and the utils: `log`, `branch`, `rebase`, `undo`, `operation-in-progress`, `git-path`, `worktree`, `git-credential`, `permalink`, `error-message`.
- [x] Benchmarks: log and status on a large repo, against the current app.

**P2. `gitgud-core`**, headless and unit-tested
- [x] Stores and persistence, refresh pipeline, watcher.
- [x] Graph layout (from `graph-layout.ts` with its spec).
- [x] Conflict prediction, undo, command history, interactive rebase/squash/fixup planning.
- [x] Auto-fetch, ahead/behind, update check, settings.
- [x] Agents: LLM sessions, subagents, transcripts, agent worktrees.

**P3. UI shell**
- [x] Repo tabs and new-tab page, welcome screen, toolbar, left panel (branches, remotes, tags, stashes, worktrees, agents, keyboard navigation).
- [x] Log table: resizable columns, rows virtualized with `ScrollArea::show_rows`, graph drawn with `Painter`.
- [x] Search (Ctrl+F), commit section, toasts, splitters.

**P4. Editors and diffs**
- [x] File diff, side-by-side and inline; stage, unstage and discard by hunk or line.
- [x] Blame, file history, commit file tree; merge editor with "save and mark resolved".

**P5. Interactions and dialogs**
- [x] Context menus, drag and drop, the 14 dialogs, menu shortcuts, undo menu and reflog.

**P6. Agents and terminals**
- [x] PTY sessions that outlive a view; terminal widget from GitCraft; agent view, subagents under their worktrees.

**P6b. First run fixes**
- [x] Icons and emoji: Font Awesome glyphs and gitmoji show as `[]` (the log, the commit details). Add an emoji font fallback. Font Awesome rendered; emoji in color from the system's emoji font.
- [x] Drag and drop: only the valid targets for the dragged item are drop zones. A log row is one when one of its chips is, as in 2.x.
- [x] Panel sizes: remember the left panel, commit section and log column widths across restarts (`layout.json`). The commit section is cut off on the right.
- [x] Window: remember its size, position (not on Wayland) and maximized state in `layout.json`; panels capped by the window's width.
- [x] Left panel: its own scrollbar, and Local, Remote, Tags, Stashes, Worktrees and Agents share the height as in 2.x. Shares are saved globally, not per repository.
- [x] Window chrome: tabs form the top row of the app, with no system title bar and only a close button on the right. Center the toolbar.
- [x] Little fire (bonfire) at the top left, with the version in its tooltip; animated on hover and while refreshing.
- [x] Commit details: the author as in 2.x (avatar, name, email on hover, authored date).
- [x] Editors: use rustext (`rustext-egui`, `rustext-diff`, `rustext-syntax`) for the diff view, merge editor and blame; it's a dependency, but no code uses it yet.
- [x] Auto-fetch: broken (the toolbar shows "Fetch 23h ago"). Fix it and check it runs on its interval.
- [x] Zoom: only in the toolbar's top-right control; remove it from the settings dialog.
- [x] Settings: remove "Worktree agents' commits" (Gitmoji, Conventional Commits). The commit style is the user's to set in their agent.
- [x] Toolbar: an update-available button, a "Report an issue" button (prefilled GitHub issue), and the worktree badge naming the linked worktree the repository works in.
- [x] New-tab page: 2.x's background art.
- [x] Commit details: reword the selected commit (2.x's "Amend commit message" form).
- [x] Avatars: GitHub/Gravatar pictures with an identicon fallback, instead of initials.
- [x] Diff view: "Open in Editor at This Line", with the editor command setting.
- [x] Themes: 2.x's Forest, Submarine, Darcula and Ember palettes.
- [x] A folder that isn't a repository: offer `git init`.
- [x] Double-click a remote branch: check it out, creating the local branch.
- [x] Log: no working tree row ("No changes in the working tree") when there are no changes, as in 2.x.

**P7. E2E, videos, screenshots**
- [ ] Convert the e2e suites (`e2e/*.spec.ts`, `e2e/videos`) to Rust scenarios. Left: `menu-shortcuts` (all 4), and from `interactive-rebase-actions` moving a commit down, fixup with the staged changes, fixup conflicting then aborted.
- [x] A `Driver` (click by label, type, key, wait for, read state) with a kittest/AccessKit implementation and a live one under Xvfb recorded with ffmpeg.
- [x] Port `git-ops`, `diff-staging`, `log-table`, `push`, `rebase-conflict`, `left-panel-keyboard`, `stash-menu`, `search-merge`, `interactive-rebase`, `worktrees`, the demo.
- [x] `cargo xtask video` and `cargo xtask screenshots`; `cargo xtask quests` (`just quests`) records the 16 website quests at 1920x1080, agents through a fake claude.

**P8. Packaging and release**
- cargo-packager: deb, rpm, AppImage, msi/nsis, dmg. The Flatpak drops webkit2gtk (you write the manifest).
- `cargo xtask version x.y.z` replaces `scripts/version.sh`.
- Rewrite `ci.yml`, `release.yml`, `flatpak.yml`. Release 3.0.0.

**P9. Switchover**
- Merge into main; delete `src/`, Angular/Node/Tauri config, `package.json`, `e2e/*.ts`; rewrite CLAUDE.md; refresh the website media.

**P10. gix, per reader (after 3.0, optional)**
- Candidates: log, refs, status on large repos.
- Benchmark each against its CLI version; switch only if gix is faster and the code is shorter or clearer.

## GitCraft pieces to consider

- Likely taken: terminal (`terminal.rs`), keyring and credentials (`accounts.rs`, `credential_status.rs`), watcher plan (`watch.rs`, `watch_plan.rs`), process trees, eframe/GPU setup on Windows, cargo-packager config.
- GitGud's own port: git readers and parsers, refresh pipeline, graph layout, undo, rebase planning, agents, transcripts.
- Not taken: hosting APIs, AI helpers, LFS, publishing. GitGud runs git, so LFS works through its filters; diffs read LFS objects from the local store.

## Risks

- **Immediate-mode cost on large repos:** virtualize every list, cache layouts per revision.
- **Fork drift:** pinned to GitCraft's revisions, checked in CI.
- **Graphics on Windows and macOS:** borrow GitCraft's eframe setup.
- **Two codebases:** 2.x on main gets fixes only; features added there go into this plan.

## Open questions

To settle before the phase that needs them.

From P0:

- **CI never ran:** the Windows and macOS jobs are untested until the first push to `rust`. No apt step on Linux (eframe loads its libraries at runtime); add one if tests open real windows.
- **Fork check:** downloads GitCraft's `Cargo.toml` from `ThyMystifiedSky/GitCraft` on `main`; it fails if that repo is renamed or made private. Pin it another way?
- **Theme:** follows the system's; `Settings::theme` isn't applied yet. Wire it with the settings dialog (P5)?
- **Fonts:** Nunito at 400, 600 and 700 only; no CJK or system-font fallback (GitCraft loads them with `fontdb`). Needed for 3.0? Font Awesome's minimize glyph sits low.
- **Window drag:** with the tabs as the top row, which areas drag the window?
- **Titlebar:** macOS gets the app's own buttons instead of the native traffic lights (2.x keeps them); no rounded window corners (needs a transparent window); no logo.

From P1:

- **Two file status enums:** `commit::FileStatus` (committed changes) and `status::FileStatusKind` (working tree). Unify them?
- **Logical errors:** "a rebase is already in progress", "this stash no longer exists"… come back as `Error::Io(io::Error::other(..))`. Add an `Error` variant for them?
- **Sign-in retry:** 2.x's `GitSignInService` (rerun a command with the credential once the user signs in) isn't ported; only auto-fetch uses `authentication_failure`. Where does it go: the core's git action runner, with the sign-in dialog in P5?
- **Credentials and undo journal formats:** the keyring items and the undo journal's JSON still match 2.x. Keep them (2.x credentials keep working), or clean them up under "no 2.x compatibility"?
- **Shell pool on Windows:** every call spawns a process, as in 2.x. Worth a pool there?
- **Unix-only tests:** the real-git rebase tests and the "older git" undo test use shell or perl scripts. Port them to Windows?
- **`remote_tags`:** fails instead of returning an empty list when the remote can't be reached; the caller decides. Is the refresher's handling right (no toast on every offline refresh)?

From P3:

- **Ahead/behind and agent sessions in the core:** the left panel and the toolbar each read ahead/behind on their own threads, and the left panel polls agent sessions every 3 s. Move both into `RepoData` and the refresher, before P6?
- **Toasts:** errors with a detail stay 10 s, the others 5 s. Keep, or keep errors until closed?
- **Ctrl+Tab:** may also move egui's keyboard focus; check on screen.
- **Undo/redo:** run from the toolbar on its own thread. Make them a `UiAction`, like other git actions?
- **Branch chips in the log:** a checkout menu and drag and drop, in P5?
- **Commit section:** single file selection, no keyboard navigation in the file lists, initials instead of avatar images. Enough for 3.0?

From P4:

- **Git actions in parallel:** each `UiAction::Git` runs on its own thread, so two pushed one after the other can race (the merge editor works around it). Queue them per repository?
- **Merge editor:** reads the conflict markers, so the base column needs `merge.conflictStyle` diff3 or zdiff3. Read the index stages (`:1:`, `:2:`, `:3:`) instead?
- **Renamed files:** the diff's before side isn't read from the old path.
- **Diff view:** stays open when a working-tree file no longer has changes; 2.x closes it.
- **Blame and history:** a click selects the commit in the log; 2.x opened that revision's diff.
- **File tree:** no per-file line counts.

From P5:

- **Git binary path:** saved in the settings, but `Git::new` still runs plain `git`.
- **Sign-in:** one dialog per failed action (2.x shared one per server); cancelling gives no error.
- **Settings:** saved on the Save button only, not on close or blur as in 2.x; no Browse button for git.
- **Push behind its upstream:** the push runs, and the dialog opens on git's rejection after fetching; 2.x checked ahead/behind first.
- **Diverged branch:** opens only on true divergence; a branch only behind is checked out.
- **Dialog jobs:** closing a dialog while its git job runs loses that job's toast and refresh.
- **Two sequential git runners:** `UiAction::GitSteps` and the dialogs' `form`/`git_job` helpers. Merge them?

From P6:

- **Terminal path:** not run in the real app yet.
- **Agent's PTY:** matched by CLI and folder, as `PtyInfo` has no pid.
- **Not ported:** "Agent ended: remove the worktree?", "Wrap up", resuming an ended session, opening an agent in the user's terminal. `TemporaryWorktree` is unused.
- **CLIs other than Claude:** gemini and qwen get the task with `-i`, the others as an argument; unchecked.
- **Agent view:** stays open when switching repository tab; an agent not started from GitGud shows the status it had when opened.
