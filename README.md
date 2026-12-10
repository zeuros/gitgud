
# GitGud ⚔️

[![CI](https://github.com/zeuros/gitgud/actions/workflows/ci.yml/badge.svg)](https://github.com/zeuros/gitgud/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/zeuros/gitgud)](https://github.com/zeuros/gitgud/releases)
[![Downloads](https://img.shields.io/github/downloads/zeuros/gitgud/total)](https://github.com/zeuros/gitgud/releases)
[![License: GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
[![Platform](https://img.shields.io/badge/platform-linux%20%7C%20windows%20%7C%20mac-lightgrey)](https://github.com/zeuros/gitgud/releases)
[![Rust](https://img.shields.io/badge/Rust-egui-orange?logo=rust)](https://www.egui.rs)
[![Last commit](https://img.shields.io/github/last-commit/zeuros/gitgud)](https://github.com/zeuros/gitgud/commits/main)
[![Scanned by SonarCloud](https://img.shields.io/badge/Scanned%20by-SonarCloud-4E9BCD?logo=sonarcloud)](https://sonarcloud.io/summary/new_code?id=zeuros_gitgud)
[![Quality gate](https://sonarcloud.io/api/project_badges/measure?project=zeuros_gitgud&metric=alert_status)](https://sonarcloud.io/summary/new_code?id=zeuros_gitgud)
[![Stars](https://img.shields.io/github/stars/zeuros/gitgud?style=social)](https://github.com/zeuros/gitgud/stargazers)

> **Get gud at git.**

Every boss fight in git, made beatable. Rebase without fear, undo without shame: a native Git GUI for Linux, Windows and macOS, written in Rust.

[<img src="docs/img/bonfire.webp" height="20" alt=""> Visit the bonfire and see how gud you can get at git (video tutorials for git beginners)](https://git-gud.mooo.com/#quests)

https://github.com/user-attachments/assets/ad504a3a-27cd-4026-bec1-8adc61d3a945

## Loot

Every platform, no account, no price. Just git gud.

| Platform | x64 | ARM64 |
|----------|-----|-------|
| 🐧 Linux | [.deb](https://github.com/zeuros/gitgud/releases/download/v3.0.0/gitgud_3.0.0_amd64.deb) · [.rpm](https://github.com/zeuros/gitgud/releases/download/v3.0.0/gitgud-3.0.0-1.x86_64.rpm) · [AppImage](https://github.com/zeuros/gitgud/releases/download/v3.0.0/gitgud_3.0.0_x86_64.AppImage) · [Flatpak](https://github.com/zeuros/gitgud/releases/download/v3.0.0/GitGud-3.0.0-Linux-x64.flatpak) | [.deb](https://github.com/zeuros/gitgud/releases/download/v3.0.0/gitgud_3.0.0_arm64.deb) · [.rpm](https://github.com/zeuros/gitgud/releases/download/v3.0.0/gitgud-3.0.0-1.aarch64.rpm) · [AppImage](https://github.com/zeuros/gitgud/releases/download/v3.0.0/gitgud_3.0.0_aarch64.AppImage) |
| 🪟 Windows | [installer](https://github.com/zeuros/gitgud/releases/download/v3.0.0/gitgud_3.0.0_x64-setup.exe) | [installer](https://github.com/zeuros/gitgud/releases/download/v3.0.0/gitgud_3.0.0_arm64-setup.exe) |
| 🍎 macOS | [.dmg (Intel)](https://github.com/zeuros/gitgud/releases/download/v3.0.0/GitGud_3.0.0_x64.dmg) | [.dmg (Apple Silicon)](https://github.com/zeuros/gitgud/releases/download/v3.0.0/GitGud_3.0.0_aarch64.dmg) |

## Spells & miracles

Every spell a git user needs. No mana cost, no subscription, no telemetry.

- 🌿 **Branch map** — branches, merges, stashes and tags at a glance, with author avatars and search
- ⚡ **Truth seeker** — syntax-highlighted split, inline and image diffs, blame and file history
- 🎯 **Hunk parry** — stage, unstage or discard a hunk, a line or a selection by right-click
- 🔄 **Rebase & stash** — interactive rebase, drag a branch onto another to merge, rebase or fast-forward, conflict prediction and a three-way merge editor
- ✨ **Second chance** — undo and redo any git action, fixup, reword, reorder or drop commits
- 🎒 **Inventory** — push, pull and fetch, tags, worktrees, and several repositories open in tabs
- 🤖 **Summons** — coding agents in their own worktrees, their sessions and transcripts beside the history

---

## Next steps

- Find edge cases, list bugs, make it more reliable / practical. Found one? [Leave a message](https://github.com/zeuros/gitgud/issues).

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

## Many thanks & references

- [Gitkraken](https://github.com/Krf/gitcraken) — inspiring GUI and graph work
- [PVigier/gitamine](https://github.com/pvigier/gitamine) — open-source commit graph algorithm
- [Gitsquid](https://gitsquid.dev/) — Great interface ideas
- [github-desktop](https://github.com/desktop/desktop) — git layer reference (bit too complex)

## Built with

[egui](https://www.egui.rs) · [rustext](https://crates.io/crates/rustext-egui) · [cargo-packager](https://github.com/crabnebula-dev/cargo-packager)

GitGud 2.x, the Tauri and Angular app, is at the [v2.17.0 tag](https://github.com/zeuros/gitgud/tree/v2.17.0).

---
