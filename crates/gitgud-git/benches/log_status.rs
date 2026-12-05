//! Log and status on a large repo: git itself, the parser alone, and both.
//! The repo is `GITGUD_BENCH_REPO`, else this repository.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use gitgud_git::Git;
use gitgud_git::log::{LOG_FORMAT_ARGS, log, parse_log};
use gitgud_git::status::{STATUS_ARGS, parse_status, status};

const ITERATIONS: usize = 20;
// The app's first page of the log.
const LOG_MAX_COUNT: usize = 1200;
const LOG_EXTRA_ARGS: [&str; 5] = [
    "--remotes",
    "--tags",
    "--source",
    "--date-order",
    "--ignore-missing",
];

fn main() {
    let repo_path = std::env::var_os("GITGUD_BENCH_REPO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let git = Git::new(&repo_path);
    if git.run(&["rev-parse", "--git-dir"]).is_err() {
        println!("skipped: no git repository at {}", repo_path.display());
        return;
    }
    println!("repo: {}", repo_path.display());

    let max_count_arg = format!("--max-count={LOG_MAX_COUNT}");
    let mut log_args = vec!["log", "--branches", max_count_arg.as_str(), "--skip=0"];
    log_args.extend(LOG_EXTRA_ARGS);
    log_args.push("HEAD");
    log_args.extend(LOG_FORMAT_ARGS);
    let log_output = git.run(&log_args).unwrap();
    let commit_count = parse_log(&log_output).len();
    println!(
        "log: {commit_count} commits, {} KiB",
        log_output.len() / 1024
    );
    bench("log: git alone", || run_git_process(&repo_path, &log_args));
    bench("log: run git", || git.run(&log_args).unwrap().len());
    bench("log: parse", || parse_log(&log_output).len());
    bench("log: both", || {
        log(
            &git,
            Some("--branches"),
            Some(LOG_MAX_COUNT),
            Some(0),
            &LOG_EXTRA_ARGS,
        )
        .unwrap()
        .len()
    });

    let status_output = git.run(STATUS_ARGS).unwrap();
    println!("status: {} KiB", status_output.len() / 1024);
    bench("status: git alone", || {
        run_git_process(&repo_path, STATUS_ARGS)
    });
    bench("status: run git", || git.run(STATUS_ARGS).unwrap().len());
    bench("status: parse", || {
        parse_status(&status_output).unwrap().has_changes() as usize
    });
    bench("status: both", || {
        status(&git).unwrap().has_changes() as usize
    });
}

// git spawned directly, outside the shell pool, as `time git …` measures it.
fn run_git_process(repo_path: &Path, args: &[&str]) -> usize {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo_path)
        .output()
        .unwrap();
    output.stdout.len()
}

// Prints the median and the fastest of `ITERATIONS` runs, after one warm-up.
fn bench(name: &str, mut run: impl FnMut() -> usize) {
    std::hint::black_box(run());
    let mut durations: Vec<Duration> = (0..ITERATIONS)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(run());
            start.elapsed()
        })
        .collect();
    durations.sort();
    println!(
        "{name:<18} median {:>9.3} ms   min {:>9.3} ms",
        milliseconds(durations[ITERATIONS / 2]),
        milliseconds(durations[0])
    );
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}
