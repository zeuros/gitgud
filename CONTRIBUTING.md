# Contributing to GitGud ⚔️

> *Ashen one, the bonfire is lit. Rest, then help us make git beatable.*

Every bug fixed is one less player blaming their own skill, and every doc fix is a sign left for the next traveler. Small, focused changes are the easiest to review.

Questions and early feature ideas go to [Discussions](https://github.com/zeuros/gitgud/discussions), our bonfire. Be kind there and everywhere else: see the [code of conduct](CODE_OF_CONDUCT.md).

## 🐉 Report a bug (not a skill issue) or wish for a spell (feature)

Search [existing issues](https://github.com/zeuros/gitgud/issues?q=is%3Aissue) first: someone may already be fighting it. Then pick an [issue form](https://github.com/zeuros/gitgud/issues/new/choose).

For a bug, give the starting state, the steps, what you expected and what happened, and your GitGud, OS and Git versions. Reproduce it in a disposable repository, and remove credentials, private URLs and personal data from logs and screenshots.

🛡️ Security vulnerabilities are reported privately: see [SECURITY.md](SECURITY.md).

## 🗺️ Choose your quest

Take a [good first issue](https://github.com/zeuros/gitgud/labels/good%20first%20issue) or propose a focused improvement, and comment on the issue when you start so no two heroes take the same quest. Open an issue before a large feature or an architectural change. The plan and its open questions are in [docs/PLAN.md](docs/PLAN.md).

## 🧭 The map

GitGud is a Rust workspace with an [egui](https://www.egui.rs) UI, in `crates/`:

| Crate | What it holds |
|---|---|
| `gitgud-git` | Running git and parsing its output. No state. |
| `gitgud-core` | Open repositories, refresh pipeline, watcher, settings, agents: everything without a UI. |
| `gitgud-ui` | The egui views. |
| `gitgud` | The binary and its installers' config. |
| `gitgud-e2e`, `xtask` | The e2e scenarios; videos, screenshots and versions. |

Every module starts with a `//!` line, so `grep -rm1 '^//!' crates/<crate>/src` maps a crate without opening files. A module's tests are in `<module>/tests.rs`.

## 🔥 Kindle your bonfire (build and check)

Equip Git, stable [Rust](https://rustup.rs) and [just](https://just.systems). Then:

```bash
just run      # the app
just test     # unit tests
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
```

`cargo test -p gitgud-e2e` runs the e2e scenarios headless. `just e2e` runs them on Xvfb (Linux, needs `xdotool`, `ffmpeg`, ImageMagick and AT-SPI). CI fights on all three fronts: format, clippy and tests on Linux, Windows and macOS.

Try your change in the app on a disposable repository. For git operations, check the resulting branch, index and working tree, not only what the window shows: illusory walls are real.

## 📜 The code of the realm

- Plain functions over data and small structs. No trait with a single implementation.
- Names say what the value is, with its kind or unit: `main_worktree_path`, `poll_ms`. No abbreviations.
- Use git's own vocabulary (upstream, linked worktree…), one term per concept across code, tests and UI.
- Comments: one short line, only when the code can't say it.
- Keep files under ~400 lines: split bigger ones into submodules.
- A feature comes with its tests. Widgets are found by accessible label in e2e scenarios, so give new views one.

## ⚔️ Enter the arena (pull requests)

1. Fork, branch from `main`, and open a PR into `zeuros/gitgud:main`. Use a draft while you want early feedback.
2. Fill in the PR template and link the issue.
3. Commits use a gitmoji and a conventional subject, e.g. `✨ feat(git): status reader and parser`, one body line at most. One commit per area, each building and passing its tests. Keep a core change apart from the UI that uses it.

- Add before/after screenshots for visible changes, with sample data.
- For a bug fix, add a regression test or repeatable steps: GitGud broken once shouldn't break again.
- Keep `Cargo.lock` in sync and explain new dependencies.

## 🪙 Oaths

Contributions are distributed under the [GPL-3.0-only license](LICENSE). Third-party code or assets need their source and license. Summoning AI help is allowed: say so in the PR template. You're responsible for what you submit.
