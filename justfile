# The app.
run:
    cargo run -p gitgud

# The app, restarted at each commit, reset or checkout (needs `cargo install watchexec-cli`).
dev:
    watchexec --restart --no-default-ignore --watch .git/logs/HEAD -- cargo run -p gitgud

# The e2e scenarios on a hidden Xvfb display (xdotool, ffmpeg, AT-SPI): those named, or picked in fzf, "all" for all.
e2e *names:
    #!/usr/bin/env bash
    set -euo pipefail
    names="{{names}}"
    if [ -z "$names" ]; then
        names=$( { echo all; sed -n 's/^    \([a-z0-9_]*\): [A-Za-z:]*,$/\1/p' crates/gitgud-e2e/tests/live.rs; } | fzf --multi --prompt 'scenario> ')
        if grep -qx all <<<"$names"; then names=; fi
    fi
    cargo build -p gitgud
    cargo test -p gitgud-e2e --test live -- --ignored --test-threads=1 $names

# The unit tests.
test:
    cargo test --workspace --exclude gitgud-e2e

# The website's quest videos, its screenshots and the README's video (docs/show.mp4, to upload to GitHub): those named, or all.
website *names:
    cargo xtask website {{names}}
