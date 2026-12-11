<p align="center">
  <img src="packaging/icons/256x256.png" width="128" height="128" alt="GitGud application icon">
</p>

<h1 align="center">GitGud ⚔️</h1>

<p align="center">
  <b>Get gud at git.</b><br>
  Every boss fight in git, made beatable. Rebase without fear, undo without shame:<br>
  a native Git GUI for Linux, Windows and macOS, written in Rust.
</p>

<p align="center">
  <a href="https://github.com/zeuros/gitgud/releases"><img alt="GitHub release" src="https://img.shields.io/github/v/release/zeuros/gitgud?style=flat-square&color=c0582a"></a>
  <a href="https://github.com/zeuros/gitgud/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/zeuros/gitgud/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/zeuros/gitgud/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/zeuros/gitgud/total?style=flat-square"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0-only" src="https://img.shields.io/badge/license-GPL--3.0--only-555?style=flat-square"></a>
  <a href="#loot"><img alt="Linux · Windows · macOS" src="https://img.shields.io/badge/Linux%20%C2%B7%20Windows%20%C2%B7%20macOS-desktop-357ec7?style=flat-square"></a>
  <br>
  <a href="https://www.egui.rs"><img alt="Rust + egui" src="https://img.shields.io/badge/Rust-egui-orange?style=flat-square&logo=rust"></a>
  <a href="https://sonarcloud.io/summary/new_code?id=zeuros_gitgud"><img alt="Scanned by SonarCloud" src="https://img.shields.io/badge/Scanned_by-SonarCloud-4b9fd5?style=flat-square&logo=sonarqubecloud&logoColor=white"></a>
  <a href="https://sonarcloud.io/summary/new_code?id=zeuros_gitgud"><img alt="SonarCloud quality gate" src="https://sonarcloud.io/api/project_badges/measure?project=zeuros_gitgud&metric=alert_status"></a>
  <a href="https://github.com/zeuros/gitgud/commits/main"><img alt="Last commit" src="https://img.shields.io/github/last-commit/zeuros/gitgud?style=flat-square"></a>
  <a href="https://github.com/zeuros/gitgud/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/zeuros/gitgud?style=social"></a>
</p>

<p align="center">
  <a href="#loot"><b>Download GitGud</b></a> ·
  <a href="https://git-gud.mooo.com/#quests"><img src="docs/img/bonfire.webp" height="16" alt=""> <b>Visit the bonfire</b></a> (video tutorials for git beginners) ·
  <a href="CONTRIBUTING.md"><b>Join the fight</b></a>
</p>

https://github.com/user-attachments/assets/ad504a3a-27cd-4026-bec1-8adc61d3a945

## Loot

Every platform, no account, no price. Just git gud.

| Platform | x64 | ARM64 |
|----------|-----|-------|
| 🐧 Linux | [.deb](https://github.com/zeuros/gitgud/releases/download/v3.1.0/gitgud_3.1.0_amd64.deb) · [.rpm](https://github.com/zeuros/gitgud/releases/download/v3.1.0/gitgud-3.1.0-1.x86_64.rpm) · [AppImage](https://github.com/zeuros/gitgud/releases/download/v3.1.0/gitgud_3.1.0_x86_64.AppImage) · [Flatpak](https://github.com/zeuros/gitgud/releases/download/v3.1.0/GitGud-3.1.0-Linux-x64.flatpak) | [.deb](https://github.com/zeuros/gitgud/releases/download/v3.1.0/gitgud_3.1.0_arm64.deb) · [.rpm](https://github.com/zeuros/gitgud/releases/download/v3.1.0/gitgud-3.1.0-1.aarch64.rpm) · [AppImage](https://github.com/zeuros/gitgud/releases/download/v3.1.0/gitgud_3.1.0_aarch64.AppImage) |
| 🪟 Windows | [installer](https://github.com/zeuros/gitgud/releases/download/v3.1.0/gitgud_3.1.0_x64-setup.exe) | [installer](https://github.com/zeuros/gitgud/releases/download/v3.1.0/gitgud_3.1.0_arm64-setup.exe) |
| 🍎 macOS | [.dmg (Intel)](https://github.com/zeuros/gitgud/releases/download/v3.1.0/GitGud_3.1.0_x64.dmg) | [.dmg (Apple Silicon)](https://github.com/zeuros/gitgud/releases/download/v3.1.0/GitGud_3.1.0_aarch64.dmg) |

## Spells & miracles

Every spell a git user needs. No mana cost, no subscription, no telemetry.

- 🌿 **Branch map** — branches, merges, stashes and tags at a glance, with author avatars and search
- ⚡ **Truth seeker** — syntax-highlighted split, inline and image diffs, blame and file history
- 🎯 **Hunk parry** — stage, unstage or discard a hunk, a line or a selection by right-click
- 🔄 **Rebase & stash** — interactive rebase, drag a branch onto another to merge, rebase or fast-forward, conflict prediction and a three-way merge editor
- ✨ **Second chance** — undo and redo any git action, fixup, reword, reorder or drop commits
- 🎒 **Inventory** — push, pull and fetch, tags, worktrees, and several repositories open in tabs
- 🤖 **Summons** — coding agents in their own worktrees, their sessions and transcripts beside the history

## Boss fights

### See the conflict coming

Both branches changed the same line? GitGud tells you before you merge, right in the branch's menu. The merge then waits on the three-way merge editor: pick each side's lines, save, and continue to record the merge commit.



https://github.com/user-attachments/assets/0d56d150-f1ac-4075-8d7c-118ccf34acc8



### Reorder commits, through a conflict

Move a commit up or down and GitGud runs the interactive rebase for you. When two commits edit the same lines it stops on the conflict: pick a side in the merge editor, then continue, or abort to get everything back.


https://github.com/user-attachments/assets/6db42450-9990-4b1f-95d0-166af31fec9b


### Fixup a past commit

Forgot a file in an older commit? Stage it and make it a fixup of that commit from its menu: the change melts into it, keeping its message. Squash, reword and drop are one right-click away too.


https://github.com/user-attachments/assets/cb32178a-4050-4bae-8f58-f479bcb86268


### Undo anything

Dropped the wrong commit? The undo button reads git's reflog for you and puts HEAD back where it was. Redo if you change your mind.

https://github.com/user-attachments/assets/3dd0574c-21fd-4d18-8ade-eff335bc33ab


### Summon an agent in its own worktree

New starts Claude on your task in a linked worktree named after it: the agent edits and commits on its own branch while main and your files stay untouched. The Agents section shows when it needs you, and its commits appear in the log as it makes them.


https://github.com/user-attachments/assets/4e50544c-ed00-4be8-bd29-3e25de2f8171


---

## Development

Needs a [Rust toolchain](https://rustup.rs) and [just](https://just.systems).

```bash
just run          # the app
just dev          # the app, restarted at each commit (watchexec)
just e2e          # e2e scenarios on a hidden Xvfb (xdotool, ffmpeg, AT-SPI)
just test         # unit tests
just website      # the website's quest videos, screenshots and the README's video
```

---

## Join the fight

Every bug squashed is a boss felled. Bugs, features, docs and first-timers are all welcome.

- 🗺️ [Contributing guide](CONTRIBUTING.md): build, code style and how to open a pull request
- 🌱 [Good first issues](https://github.com/zeuros/gitgud/labels/good%20first%20issue): the tutorial area
- 🔥 [Discussions](https://github.com/zeuros/gitgud/discussions): questions and ideas, at the bonfire
- 🐉 [Report a bug or wish for a feature](https://github.com/zeuros/gitgud/issues/new/choose)
- 🛡️ [Security policy](SECURITY.md) · 🤝 [Code of conduct](CODE_OF_CONDUCT.md)

---

## Many thanks & references

- [Gitkraken](https://github.com/Krf/gitcraken) — inspiring GUI and graph work
- [PVigier/gitamine](https://github.com/pvigier/gitamine) — open-source commit graph algorithm
- [Gitsquid](https://gitsquid.dev/) — Great interface ideas
- [github-desktop](https://github.com/desktop/desktop) — git layer reference (bit too complex)

## Built with

[egui](https://www.egui.rs) · [rustext](https://crates.io/crates/rustext-egui) · [cargo-packager](https://github.com/crabnebula-dev/cargo-packager)

GitGud 2.x, the Tauri and Angular app, is at the [v2.17.0 tag](https://github.com/zeuros/gitgud/tree/v2.17.0).

---
