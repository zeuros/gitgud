//! Repository tasks: `cargo xtask video [name…]` records the e2e scenarios on a real window under Xvfb into
//! `e2e-output/` (`--out <dir>` to change it); `cargo xtask website [name…]` remakes the website's quest videos into
//! `docs/quests/`, its screenshots into `docs/img/` and the README's video into `docs/show.mp4`;
//! `cargo xtask version x.y.z` stamps a release's version.

mod version;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use gitgud_e2e::driver::Driver;
use gitgud_e2e::live::{Live, app_binary};
use gitgud_e2e::scenarios::{
    Demo, NAMES, QUEST_NAMES, Scenario, ScenarioRunner, WEBSITE_NAMES, run_named,
};

const USAGE: &str = "usage: cargo xtask video [--out <dir>] [scenario…]\n       cargo xtask website [scenario…]\n\
scenarios: every one when none is named\n\
       cargo xtask version x.y.z";

const FULL_HD_SIZE: [u32; 2] = [1920, 1080];
/// Videos and screenshots alike, so they show the same layout.
const VIDEO_ZOOM: f32 = 1.3;
const FADE_IN_SECONDS: f64 = 0.5;
const FADE_OUT_SECONDS: f64 = 0.8;
/// The poster is the frame this long before the end, ahead of the fade.
const POSTER_BEFORE_END_SECONDS: f64 = 1.2;

fn main() {
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.is_empty() {
        eprintln!("{USAGE}\navailable: {}", NAMES.join(", "));
        std::process::exit(2);
    }
    let task = arguments.remove(0);
    if task == "version" {
        let [version] = arguments.as_slice() else {
            eprintln!("{USAGE}");
            std::process::exit(2);
        };
        version::run(version);
        return;
    }
    match task.as_str() {
        "video" => video(arguments),
        "website" => website(arguments),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}

/// Records the scenarios named, or all, into `e2e-output/` (`--out <dir>` to change it).
fn video(mut arguments: Vec<String>) {
    let mut out_dir = PathBuf::from("e2e-output");
    if let Some(position) = arguments.iter().position(|argument| argument == "--out") {
        arguments.remove(position);
        out_dir = PathBuf::from(arguments.remove(position));
    }
    let names = if arguments.is_empty() {
        NAMES.iter().map(|name| name.to_string()).collect()
    } else {
        arguments
    };
    std::fs::create_dir_all(&out_dir).expect("creates the output dir");
    build_app();
    let binary = app_binary();
    for name in &names {
        let mut recorder = Record {
            binary: &binary,
            out_dir: &out_dir,
        };
        if !run_named(name, &mut recorder) {
            exit_unknown(name, NAMES);
        }
    }
}

/// The scenario recorded as the README's video, uploaded to GitHub by hand.
const SHOWCASE_NAME: &str = "demo";
const SHOWCASE_PATH: &str = "docs/show.mp4";

/// Remakes the website's quest videos into `docs/quests/`, its screenshots into `docs/img/` and the README's video
/// into `docs/show.mp4`: those named, or all.
fn website(names: Vec<String>) {
    let all_names: Vec<&str> = QUEST_NAMES
        .iter()
        .chain(WEBSITE_NAMES)
        .chain([&SHOWCASE_NAME])
        .copied()
        .collect();
    let names = if names.is_empty() {
        all_names.iter().map(|name| name.to_string()).collect()
    } else {
        names
    };
    let quests_dir = Path::new("docs/quests");
    let screenshots_dir = Path::new("docs/img");
    build_app();
    let binary = app_binary();
    for name in &names {
        if name == SHOWCASE_NAME {
            record::<Demo>(&binary, Path::new(SHOWCASE_PATH));
            println!("{SHOWCASE_PATH}");
            continue;
        }
        let known = if QUEST_NAMES.contains(&name.as_str()) {
            run_named(
                name,
                &mut Quest {
                    binary: &binary,
                    out_dir: quests_dir,
                },
            )
        } else {
            run_named(
                name,
                &mut Screenshot {
                    binary: &binary,
                    out_dir: screenshots_dir,
                },
            )
        };
        if !known {
            exit_unknown(name, &all_names);
        }
    }
}

fn exit_unknown(name: &str, available: &[&str]) -> ! {
    eprintln!(
        "no scenario called `{name}`; available: {}",
        available.join(", ")
    );
    std::process::exit(2);
}

/// The app the scenarios drive, in the same profile as this tool.
fn build_app() {
    let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "build",
            "-p",
            "gitgud",
            "-p",
            "gitgud-e2e",
            "--bin",
            "gitgud",
            "--bin",
            "fake-claude",
        ])
        .status()
        .expect("cargo runs");
    assert!(status.success(), "building the app failed");
}

struct Record<'a> {
    binary: &'a Path,
    out_dir: &'a Path,
}

/// Runs the scenario on a real window, recording it in 1920x1080 at 130% to `<out>/<name>.mp4`.
impl ScenarioRunner for Record<'_> {
    fn run<S: Scenario>(&mut self) {
        let video_path = self.out_dir.join(format!("{}.mp4", S::NAME));
        record::<S>(self.binary, &video_path);
        println!("{}", video_path.display());
    }
}

/// Runs the scenario on a 1920x1080 window zoomed to 130%, recording it to `video_path`.
fn record<S: Scenario>(binary: &Path, video_path: &Path) {
    let scenario = S::create();
    let mut app = Live::launch(binary, &scenario, FULL_HD_SIZE, VIDEO_ZOOM);
    app.record(video_path);
    app.beat();
    scenario.run(&mut app);
    // Lets the last frame sit, so the video doesn't end on the click.
    app.beat();
    app.beat();
    app.stop_recording();
}

struct Screenshot<'a> {
    binary: &'a Path,
    out_dir: &'a Path,
}

/// Runs the scenario on a 1920x1080 window zoomed to 130%, keeping the window as it ends in `<out>/<name>.png`.
impl ScenarioRunner for Screenshot<'_> {
    fn run<S: Scenario>(&mut self) {
        let scenario = S::create();
        let mut app = Live::launch(self.binary, &scenario, FULL_HD_SIZE, VIDEO_ZOOM);
        scenario.run(&mut app);
        std::thread::sleep(Duration::from_millis(500));
        let png_path = self.out_dir.join(format!("{}.png", S::NAME));
        app.screenshot(&png_path);
        println!("{}", png_path.display());
    }
}

struct Quest<'a> {
    binary: &'a Path,
    out_dir: &'a Path,
}

/// Records the quest at 1920x1080, then encodes the website's `<name>.mp4`, `.webm` and `.jpg` poster from it,
/// faded in and out.
impl ScenarioRunner for Quest<'_> {
    fn run<S: Scenario>(&mut self) {
        let work_dir = tempfile::tempdir().unwrap();
        let raw_video_path = work_dir.path().join(format!("{}.mkv", S::NAME));
        record::<S>(self.binary, &raw_video_path);

        let duration_seconds = duration_seconds(&raw_video_path);
        let fades = format!(
            "fade=in:st=0:d={FADE_IN_SECONDS},fade=out:st={:.2}:d={FADE_OUT_SECONDS}",
            duration_seconds - FADE_OUT_SECONDS
        );
        let output = |extension: &str| self.out_dir.join(format!("{}.{extension}", S::NAME));
        let encode = |extra_args: &[&str], output_path: PathBuf| {
            let mut ffmpeg = Command::new("ffmpeg");
            ffmpeg
                .args(["-nostdin", "-loglevel", "error", "-y"])
                .args(extra_args)
                .arg(output_path);
            assert!(
                ffmpeg.status().expect("ffmpeg runs").success(),
                "ffmpeg failed"
            );
        };
        let raw = raw_video_path.to_str().unwrap();
        encode(
            &[
                "-i",
                raw,
                "-vf",
                &fades,
                "-an",
                "-c:v",
                "libx264",
                "-preset",
                "slow",
                "-crf",
                "24",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ],
            output("mp4"),
        );
        encode(
            &[
                "-i",
                raw,
                "-vf",
                &fades,
                "-an",
                "-c:v",
                "libvpx-vp9",
                "-crf",
                "38",
                "-b:v",
                "0",
                "-row-mt",
                "1",
                "-pix_fmt",
                "yuv420p",
            ],
            output("webm"),
        );
        let poster_seconds = format!("{:.2}", duration_seconds - POSTER_BEFORE_END_SECONDS);
        encode(
            &[
                "-ss",
                &poster_seconds,
                "-i",
                raw,
                "-frames:v",
                "1",
                "-q:v",
                "4",
            ],
            output("jpg"),
        );
        println!("{}", output("mp4").display());
    }
}

fn duration_seconds(video_path: &Path) -> f64 {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(video_path)
        .output()
        .expect("ffprobe runs");
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("ffprobe prints the duration")
}
