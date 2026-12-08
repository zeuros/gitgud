//! Repository tasks: `cargo xtask video [name…]` and `cargo xtask screenshots [name…]` run the e2e scenarios on a
//! real window under Xvfb and keep what they recorded in `e2e-output/` (`--out <dir>` to change it).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use gitgud_e2e::driver::Driver;
use gitgud_e2e::live::{Live, app_binary};
use gitgud_e2e::scenarios::{NAMES, Scenario};
use gitgud_e2e::with_scenario;

const USAGE: &str = "usage: cargo xtask <video|screenshots> [--out <dir>] [scenario…]\n\
scenarios: every one when none is named";

fn main() {
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.is_empty() {
        eprintln!("{USAGE}\navailable: {}", NAMES.join(", "));
        std::process::exit(2);
    }
    let task = arguments.remove(0);
    let mut out_dir = PathBuf::from("e2e-output");
    if let Some(position) = arguments.iter().position(|argument| argument == "--out") {
        arguments.remove(position);
        out_dir = PathBuf::from(arguments.remove(position));
    }
    let names: Vec<String> = if arguments.is_empty() {
        NAMES.iter().map(|name| name.to_string()).collect()
    } else {
        arguments
    };
    std::fs::create_dir_all(&out_dir).expect("creates the output dir");

    build_app();
    let binary = app_binary();
    for name in &names {
        let known = match task.as_str() {
            "video" => with_scenario!(name.as_str(), record(&binary, &out_dir)),
            "screenshots" => with_scenario!(name.as_str(), screenshot(&binary, &out_dir)),
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
        };
        if !known {
            eprintln!(
                "no scenario called `{name}`; available: {}",
                NAMES.join(", ")
            );
            std::process::exit(2);
        }
    }
}

/// The app the scenarios drive, in the same profile as this tool.
fn build_app() {
    let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["build", "-p", "gitgud"])
        .status()
        .expect("cargo runs");
    assert!(status.success(), "building the app failed");
}

/// Runs the scenario on a real window, recording it to `<out>/<name>.mp4`.
fn record<S: Scenario>(binary: &Path, out_dir: &Path) {
    let scenario = S::create();
    let mut app = Live::launch(binary, scenario.repo_path());
    let video_path = out_dir.join(format!("{}.mp4", S::NAME));
    app.record(&video_path);
    app.beat();
    scenario.run(&mut app);
    // Lets the last frame sit, so the video doesn't end on the click.
    app.beat();
    app.beat();
    app.stop_recording();
    println!("{}", video_path.display());
}

/// Runs the scenario on a real window, keeping the window as it ends in `<out>/<name>.png`.
fn screenshot<S: Scenario>(binary: &Path, out_dir: &Path) {
    let scenario = S::create();
    let mut app = Live::launch(binary, scenario.repo_path());
    scenario.run(&mut app);
    std::thread::sleep(Duration::from_millis(500));
    let png_path = out_dir.join(format!("{}.png", S::NAME));
    app.screenshot(&png_path);
    println!("{}", png_path.display());
}
