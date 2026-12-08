# Run `just` to list the recipes.
default:
    @just --list

# The app.
run:
    cargo run -p gitgud

# Unit tests of the whole workspace.
test:
    cargo test --workspace

# The e2e scenarios headless.
e2e:
    cargo test -p gitgud-e2e

# The scenarios on a hidden Xvfb display; name some to run only those.
live *names:
    cargo build -p gitgud
    cargo test -p gitgud-e2e --test live -- --ignored --test-threads=1 {{names}}

# The scenarios in a window on your desktop (needs Xephyr), slowed down to follow.
watch *names:
    cargo build -p gitgud
    GITGUD_E2E_WATCH=1 cargo test -p gitgud-e2e --test live -- --ignored --test-threads=1 --nocapture {{names}}

# Videos of the scenarios into e2e-output/.
video *names:
    cargo xtask video {{names}}

# Screenshots of the scenarios into e2e-output/.
screenshots *names:
    cargo xtask screenshots {{names}}
