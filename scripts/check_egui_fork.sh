#!/usr/bin/env bash
# Checks the [patch.crates-io] block matches GitCraft's: GITCRAFT_CARGO_TOML, by default the
# GitCraft checkout next to the main worktree.
set -euo pipefail
cd "$(dirname "$0")/.."

main_worktree_path=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")
gitcraft_cargo_toml=${GITCRAFT_CARGO_TOML:-$main_worktree_path/../GitCraft/Cargo.toml}
[ -f "$gitcraft_cargo_toml" ] || { echo "no GitCraft Cargo.toml at $gitcraft_cargo_toml" >&2; exit 1; }
patches() { sed -n '/^\[patch.crates-io\]/,/^\[/p' "$1" | grep -E '^[a-z_-]+ = '; }

if diff <(patches "$gitcraft_cargo_toml") <(patches Cargo.toml); then
    echo "egui fork patches match GitCraft's"
else
    echo "egui fork patches differ from GitCraft's (< GitCraft, > GitGud)" >&2
    exit 1
fi
