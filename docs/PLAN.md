# Plan: GitGud in Rust

GitGud 3.0 is a native egui app, replacing the Tauri + Angular app that shipped up to 2.17.0 (its sources are at the `v2.17.0` tag). The rewrite is on main; 3.0.0 ships once the release checklist below is done.

## Decisions

- **UI:** egui/eframe on storytold's egui fork, following its `next` branch, with the latest rustext; Renovate updates both in its weekly PR.
- **Editors:** rustext (`rustext-egui` with `storytold-egui`, `rustext-diff`, `rustext-syntax` with only the grammars GitGud needs).
- **Git:** the git CLI through the shell pool for reads and writes. gix only later, one reader at a time, where it is both measurably faster and simpler.
- **Look:** a simple look-alike of 2.x, not pixel-perfect: same layout, palettes (light, dark, Forest, Submarine, Darcula, Ember), font, radii and spacing.
- **GitCraft:** an independent app. The terminal view and the titlebar came from it, so GitGud is GPL-3.0-only; nothing more is taken or kept in sync.
- **No 2.x compatibility:** no import of 2.x settings or saved data; 2.x logic reused only where it's better.
- **Style:** plain functions over data and small structs. No service layer, no trait without two implementations.
- **Platforms:** Linux, Windows, macOS.
- **Build:** cargo only, with an `xtask` crate and a `justfile`. The `docs/` website stays plain HTML.

## What replaced 2.x

| 2.x | 3.0 |
|---|---|
| Angular services, stores, utils, `lib/github-desktop` | `gitgud-git` and `gitgud-core`; the specs became Rust tests |
| Angular templates, SCSS, PrimeNG | `gitgud-ui` |
| Monaco, mismerge, shiki | rustext editors and `rustext-diff` |
| xterm.js | `alacritty_terminal` with an egui view |
| Tauri commands, `src-tauri` | direct calls; its modules kept (shell pool, watcher, credential helper, sequence editor, pty, transcripts) |
| WebdriverIO e2e, videos, quests | Rust scenarios, headless (kittest) and live (Xvfb, ffmpeg) |
| Tauri bundler, npm scripts | cargo-packager, cargo-generate-rpm and `cargo xtask` |

## Workspace

```
crates/
  gitgud-git    run git (shell pool), parsers, models, credential helper, sequence editor
  gitgud-core   state, refresh pipeline, watcher, graph layout, undo, rebase planning, agents, transcripts, settings
  gitgud-ui     egui: theme, widgets, views, dialogs, context menus, drag and drop
  gitgud        binary: eframe, CLI modes (--git-credential, sequence editor), installers' config
  gitgud-e2e    scenarios, headless driver (kittest), live driver (Xvfb)
xtask/          version, video, screenshots, quests, website
```

The core has no UI; the UI crate stays thin.

## Architecture

1. **Async.** Git work runs on threads; each result goes through a channel, then `ctx.request_repaint()`. A generation counter per query (status, log, branches) drops older results. Long CLI calls get a cancel token that kills the process.
2. **State.** `Repos` and `CurrentRepo` in `gitgud-core`, with projections cached per revision. The UI reads the state and returns `UiAction`s, which the core applies.
3. **Persistence.** JSON in the config dir: settings, and `layout.json` for the window and panel sizes.
4. **Git.** Every call goes through the shell pool. Each reader is one function, `fn branches(git: &Git) -> Result<Vec<Branch>>`, so a switch to gix stays local to it. Actions go through one runner, for history and undo.
   - Diffs: both versions come from `git show <rev>:<path>` and `rustext-diff` computes the hunks. Partial staging writes the wanted content with `git hash-object -w` and `git update-index --cacheinfo`.
5. **Refresh.** Working-tree batches refresh the status; git-state batches newer than the last log load run a full refresh; window focus refreshes status and rebase state.

## Done

P0 setup, P1 `gitgud-git`, P2 `gitgud-core`, P3 UI shell, P4 editors and diffs, P5 interactions and dialogs, P6 agents and terminals, P6b first-run fixes, P7 e2e scenarios, videos and screenshots, P8 packaging and workflows, P9 switchover to main. Their item lists are in this file's git history.

## Release 3.0.0

- [ ] Left panel: after a mouse click on a branch, the arrow keys and Home don't move the tree's selection (the `left-panel-keyboard` scenario fails live, passes headless).
- [ ] CI green on main.
- [ ] Push the `v3.0.0` tag: `release.yml` builds the installers, `flatpak.yml` updates the Flathub manifest.

## After 3.0

**gix, per reader (optional)**
- Candidates: log, refs, status on large repos.
- Benchmark each against its CLI version; switch only if gix is faster and the code is shorter or clearer.

**Translations**
- Translate the UI.
- A system-font fallback (`fontdb`) for CJK: until then, Chinese, Japanese or Korean in commits, names or paths shows as boxes.

## Risks

- **Immediate-mode cost on large repos:** virtualize every list, cache layouts per revision.
- **Fork drift:** `next` can break rustext-egui; rustext's CI checks it against the fork.
- **Graphics on Windows and macOS:** CI builds and tests there, but rendering and the titlebar need checking on screen.

## Open questions

Known gaps and choices left, none blocking 3.0.

Look and window:

- **Fonts:** Nunito at 400, 600 and 700 only. Font Awesome's minimize glyph sits low.
- **Titlebar:** macOS gets the app's own buttons instead of the native traffic lights (2.x kept them); no rounded window corners (needs a transparent window); no logo.
- **Ctrl+Tab:** may also move egui's keyboard focus; check on screen.
- **Toasts:** errors with a detail stay 10 s, the others 5 s. Keep, or keep errors until closed?

Git and core:

- **Git binary path:** saved in the settings, but `Git::new` still runs plain `git`.
- **Two file status enums:** `commit::FileStatus` (committed changes) and `status::FileStatusKind` (working tree). Unify them?
- **Logical errors:** "a rebase is already in progress", "this stash no longer exists"… come back as `Error::Io(io::Error::other(..))`. Add an `Error` variant for them?
- **Credentials and undo journal formats:** the keyring items and the undo journal's JSON still match 2.x. Keep them (2.x credentials keep working), or clean them up?
- **Shell pool on Windows:** every call spawns a process, as in 2.x. Worth a pool there?
- **Unix-only tests:** the real-git rebase tests and the "older git" undo test use shell or perl scripts. Port them to Windows?
- **`remote_tags`:** fails instead of returning an empty list when the remote can't be reached. Is the refresher's handling right (no toast on every offline refresh)?
- **Ahead/behind and agent sessions:** the left panel and the toolbar each read ahead/behind on their own threads, and the left panel polls agent sessions every 3 s. Move both into `RepoData` and the refresher?
- **Git actions in parallel:** each `UiAction::Git` runs on its own thread, so two pushed one after the other can race (the merge editor works around it). Queue them per repository?
- **Two sequential git runners:** `UiAction::GitSteps` and the dialogs' `form`/`git_job` helpers. Merge them?
- **Undo/redo:** run from the toolbar on its own thread. Make them a `UiAction`, like other git actions?

Views and dialogs:

- **Branch chips in the log:** a checkout menu?
- **Renamed files:** the diff's before side isn't read from the old path.
- **Diff view:** stays open when a working-tree file no longer has changes; 2.x closes it.
- **Blame and history:** a click selects the commit in the log; 2.x opened that revision's diff.
- **File tree:** no per-file line counts.
- **Sign-in:** one dialog per failed action (2.x shared one per server); cancelling gives no error.
- **Settings:** saved on the Save button only, not on close or blur as in 2.x; no Browse button for git.
- **Push behind its upstream:** the push runs, and the dialog opens on git's rejection after fetching; 2.x checked ahead/behind first.
- **Diverged branch:** opens only on true divergence; a branch only behind is checked out.
- **Dialog jobs:** closing a dialog while its git job runs loses that job's toast and refresh.

Agents and terminals:

- **Agent's PTY:** matched by CLI and folder, as `PtyInfo` has no pid.
- **Not ported:** "Agent ended: remove the worktree?", "Wrap up", resuming an ended session, opening an agent in the user's terminal. `TemporaryWorktree` is unused.
- **CLIs other than Claude:** gemini and qwen get the task with `-i`, the others as an argument; unchecked.
- **Agent view:** stays open when switching repository tab; an agent not started from GitGud shows the status it had when opened.
