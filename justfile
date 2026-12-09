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
    names=$(just pick scenario {{names}}) && cargo build -p gitgud && cargo test -p gitgud-e2e --test live -- --ignored --test-threads=1 $names

# The scenarios in a window on your desktop (needs Xephyr), slowed down to follow.
watch *names:
    names=$(just pick scenario {{names}}) && cargo build -p gitgud && GITGUD_E2E_WATCH=1 cargo test -p gitgud-e2e --test live -- --ignored --test-threads=1 --nocapture $names

# The names given, or else those picked in fzf (Tab for several, `quest` lists only the quests); nothing for "all".
[private]
pick kind *names:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -n "{{names}}" ]; then echo {{names}}; exit; fi
    filter=$([ {{kind}} = quest ] && echo '^quest_' || echo .)
    picked=$( { echo all; sed -n 's/^    \([a-z0-9_]*\): [A-Za-z:]*,$/\1/p' crates/gitgud-e2e/tests/live.rs | grep "$filter"; } | fzf --multi --prompt '{{kind}}> ')
    if grep -qx all <<<"$picked"; then exit; fi
    echo $picked

# Videos of the scenarios into e2e-output/.
video *names:
    names=$(just pick scenario {{names}}) && names=$(echo $names | tr _ -) && cargo xtask video $names

# Screenshots of the scenarios into e2e-output/.
screenshots *names:
    names=$(just pick scenario {{names}}) && names=$(echo $names | tr _ -) && cargo xtask screenshots $names

# The website's quest videos into docs/quests/ (1920x1080), or `--out <dir>` first to keep them elsewhere.
quests *arguments:
    #!/usr/bin/env bash
    set -euo pipefail
    out=(); arguments=({{arguments}})
    if [ "${arguments[0]:-}" = --out ]; then out=(--out "${arguments[1]}"); arguments=("${arguments[@]:2}"); fi
    names=$(just pick quest "${arguments[@]}" | sed 's/quest_//g' | tr _ -)
    cargo xtask quests "${out[@]}" $names
