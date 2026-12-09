# Run `just` to list the recipes.
default:
    @just --list

# The app.
run:
    cargo run -p gitgud

# The app, restarted at each commit, reset or checkout (needs `cargo install watchexec-cli`).
dev:
    watchexec --restart --no-default-ignore --watch .git/logs/HEAD -- cargo run -p gitgud

# Unit tests of the whole workspace.
test:
    cargo test --workspace

# The e2e scenarios headless.
e2e:
    cargo test -p gitgud-e2e

# The scenarios on a hidden Xvfb display; name some to run only those.
live *names:
    names=$(just pick {{names}}) && cargo build -p gitgud && cargo test -p gitgud-e2e --test live -- --ignored --test-threads=1 $names

# The scenarios in a window on your desktop (needs Xephyr), slowed down to follow.
watch *names:
    names=$(just pick {{names}}) && cargo build -p gitgud && GITGUD_E2E_WATCH=1 cargo test -p gitgud-e2e --test live -- --ignored --test-threads=1 --nocapture $names

# The names given, or else those picked in fzf (Tab for several); nothing for "all".
[private]
pick *names:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -n "{{names}}" ]; then echo {{names}}; exit; fi
    picked=$( { echo all; sed -n 's/^    \([a-z_]*\): [A-Za-z]*,$/\1/p' crates/gitgud-e2e/tests/live.rs; } | fzf --multi --prompt 'scenario> ')
    if grep -qx all <<<"$picked"; then exit; fi
    echo $picked

# Videos of the scenarios into e2e-output/.
video *names:
    names=$(just pick {{names}}) && names=$(echo $names | tr _ -) && cargo xtask video $names

# Screenshots of the scenarios into e2e-output/.
screenshots *names:
    names=$(just pick {{names}}) && names=$(echo $names | tr _ -) && cargo xtask screenshots $names
