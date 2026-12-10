//! The driver on a real window: the app on an Xvfb display, read through AT-SPI, driven with xdotool, optionally
//! recorded by ffmpeg. Needs `Xvfb`, `dbus-daemon`, `at-spi-bus-launcher`, `at-spi2-registryd`, `gdbus`, `xdotool`
//! and `ffmpeg`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use atspi::connection::AccessibilityConnection;
use atspi::proxy::accessible::ObjectRefExt;
use atspi::proxy::component::ComponentProxy;
use atspi::zbus::{self, names::BusName};
use atspi::{CoordType, ScrollType, State};
use futures_lite::future::block_on;
use gitgud_core::layout::{Layout, WindowGeometry};
use gitgud_core::repos::{SavedRepo, SavedRepos};
use gitgud_core::settings::Settings;

use crate::WINDOW_SIZE;
use crate::driver::{DEFAULT_WAIT, Driver};
use crate::scenarios::Scenario;

/// The pause `beat` makes, so a recording can be followed.
const BEAT: Duration = Duration::from_millis(700);

/// How long a caption shows: a base, then a little per character.
const CAPTION_BASE: Duration = Duration::from_millis(1200);
const CAPTION_PER_CHARACTER: Duration = Duration::from_millis(40);

/// The pointer moves a drag makes between its ends, and the pause after each.
const DRAG_STEPS: usize = 24;
const DRAG_STEP_PAUSE: Duration = Duration::from_millis(40);

/// What xdotool types and presses with: slow enough for the app's frames to follow.
const TYPE_DELAY_MS: &str = "25";

pub struct Live {
    display: String,
    /// The display's size in pixels.
    screen_size: [u32; 2],
    /// The app's zoom factor, which the captions follow.
    zoom: f32,
    a11y: AccessibilityConnection,
    recorder: Option<(Child, ChildStdin)>,
    /// The text the recording draws over the window, read again every frame: empty for none.
    caption_path: PathBuf,
    // Held for its drop.
    _processes: Processes,
    _config_dir: tempfile::TempDir,
}

/// Killed on drop in reverse order of start, the app first, the buses last: also when launching panics.
struct Processes(Vec<Child>);

impl Drop for Processes {
    fn drop(&mut self) {
        for process in self.0.iter_mut().rev() {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", process.id())])
                .stderr(Stdio::null())
                .status();
            let _ = process.kill();
            let _ = process.wait();
        }
    }
}

/// A widget found in the accessibility tree.
struct Found {
    reference: atspi::ObjectRefOwned,
    name: String,
    states: atspi::StateSet,
}

impl Live {
    /// Starts the buses, a display of `screen_size` pixels and `app_binary` filling it, zoomed by `zoom`, with the
    /// scenario's repository open.
    pub fn launch(
        app_binary: &Path,
        scenario: &impl Scenario,
        screen_size: [u32; 2],
        zoom: f32,
    ) -> Self {
        let repo_path = scenario.repo_path();
        let config_dir = tempfile::tempdir().unwrap();
        let gitgud_config = config_dir.path().join("gitgud");
        std::fs::create_dir_all(&gitgud_config).unwrap();
        let write_json = |file_name: &str, json: String| {
            std::fs::write(gitgud_config.join(file_name), json).unwrap();
        };
        if zoom != 1.0 || screen_size != WINDOW_SIZE.map(|points| points as u32) {
            let settings = Settings {
                zoom_factor: f64::from(zoom),
                ..Settings::default()
            };
            write_json("settings.json", serde_json::to_string(&settings).unwrap());
            let layout = Layout {
                window: Some(WindowGeometry {
                    inner_size: screen_size.map(|pixels| pixels as f32),
                    outer_position: Some([0.0, 0.0]),
                    maximized: false,
                }),
                ..Layout::default()
            };
            write_json("layout.json", serde_json::to_string(&layout).unwrap());
        }
        let saved = SavedRepos {
            repos: vec![SavedRepo {
                id: repo_path.to_path_buf(),
                name: "demo".to_owned(),
                ..SavedRepo::default()
            }],
            selected_repo_id: Some(repo_path.to_path_buf()),
            ..SavedRepos::default()
        };
        write_json("repos.json", serde_json::to_string(&saved).unwrap());

        let caption_path = config_dir.path().join("caption.txt");
        std::fs::write(&caption_path, "").unwrap();

        let mut processes = Processes(Vec::new());
        let (session_address, session_bus) = start_session_bus();
        processes.0.push(session_bus);
        let (display, xvfb) = start_display(screen_size);
        processes.0.push(xvfb);
        let on_session = |command: &mut Command| {
            command
                .env("DBUS_SESSION_BUS_ADDRESS", &session_address)
                .env("DISPLAY", &display)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        };

        let mut launcher = Command::new("/usr/libexec/at-spi-bus-launcher");
        launcher.arg("--launch-immediately");
        on_session(&mut launcher);
        // Its own process group, so dropping can take the dbus-broker it starts down with it.
        launcher.process_group(0);
        processes
            .0
            .push(launcher.spawn().expect("at-spi-bus-launcher starts"));
        wait_until("the accessibility bus", || {
            gdbus(
                &session_address,
                &["org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus.GetAddress"],
            )
            .is_some()
        });
        gdbus(
            &session_address,
            &[
                "org.a11y.Bus",
                "/org/a11y/bus",
                "org.freedesktop.DBus.Properties.Set",
                "org.a11y.Status",
                "IsEnabled",
                "<true>",
            ],
        )
        .expect("the accessibility bus accepts being enabled");
        let mut registry = Command::new("/usr/libexec/at-spi2-registryd");
        on_session(&mut registry);
        processes
            .0
            .push(registry.spawn().expect("at-spi2-registryd starts"));

        let a11y_address = gdbus(
            &session_address,
            &["org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus.GetAddress"],
        )
        .and_then(|output| output.split('\'').nth(1).map(str::to_owned))
        .expect("the accessibility bus has an address");
        // Connecting before the registry owns its name makes the bus activate one through systemd, which fails.
        wait_until("the accessibility registry", || {
            gdbus(
                &a11y_address,
                &[
                    "org.freedesktop.DBus",
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus.NameHasOwner",
                    "org.a11y.atspi.Registry",
                ],
            )
            .is_some_and(|output| output.contains("true"))
        });
        let a11y = block_on(AccessibilityConnection::from_address(
            a11y_address.parse::<zbus::Address>().unwrap(),
        ))
        .expect("connects to the accessibility bus");

        let mut app = Command::new(app_binary);
        on_session(&mut app);
        app.env("XDG_CONFIG_HOME", config_dir.path())
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env_remove("WAYLAND_DISPLAY");
        if let Some(claude_config_dir) = scenario.claude_config_dir() {
            // The fake Claude, first on PATH under Claude's name.
            let bin_dir = config_dir.path().join("bin");
            std::fs::create_dir_all(&bin_dir).unwrap();
            std::os::unix::fs::symlink(sibling_binary("fake-claude"), bin_dir.join("claude"))
                .unwrap();
            let path = std::env::var_os("PATH").unwrap_or_default();
            let paths = std::iter::once(bin_dir).chain(std::env::split_paths(&path));
            app.env("PATH", std::env::join_paths(paths).unwrap())
                .env("CLAUDE_CONFIG_DIR", claude_config_dir);
        }
        processes.0.push(app.spawn().expect("the app starts"));

        let mut live = Self {
            display,
            screen_size,
            zoom,
            a11y,
            recorder: None,
            caption_path,
            _processes: processes,
            _config_dir: config_dir,
        };
        live.wait_for("the app's window", Duration::from_secs(30), &mut |live| {
            live.application().is_some()
        });
        // No window manager gives it the keyboard focus.
        live.xdotool(&[
            "search",
            "--sync",
            "--onlyvisible",
            "--name",
            "GitGud",
            "windowfocus",
        ]);
        live
    }

    /// Starts recording the display into `video_path` (an `.mp4`).
    pub fn record(&mut self, video_path: &Path) {
        let mut ffmpeg = Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "x11grab",
                "-framerate",
                "30",
            ])
            .args(["-video_size", &size_text(self.screen_size)])
            .args(["-i", &self.display])
            .args(["-vf", &caption_filter(&self.caption_path, self.zoom)])
            .args([
                "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
            ])
            .arg(video_path)
            .stdin(Stdio::piped())
            .spawn()
            .expect("ffmpeg starts");
        let stdin = ffmpeg.stdin.take().unwrap();
        self.recorder = Some((ffmpeg, stdin));
    }

    /// Ends the recording, waiting for the file to be written.
    pub fn stop_recording(&mut self) {
        if let Some((mut ffmpeg, mut stdin)) = self.recorder.take() {
            let _ = stdin.write_all(b"q");
            let _ = stdin.flush();
            drop(stdin);
            let _ = ffmpeg.wait();
        }
    }

    pub fn screenshot(&mut self, png_path: &Path) {
        let status = Command::new("import")
            .args(["-window", "root"])
            .arg(png_path)
            .env("DISPLAY", &self.display)
            .status()
            .expect("import (ImageMagick) runs");
        assert!(status.success(), "the screenshot failed");
    }

    /// Shows `caption` on the recording, empty to hide it; written whole, as ffmpeg reads it every frame.
    fn set_caption(&self, caption: &str) {
        let next_path = self.caption_path.with_extension("next");
        std::fs::write(&next_path, caption).unwrap();
        std::fs::rename(&next_path, &self.caption_path).unwrap();
    }

    fn xdotool(&self, args: &[&str]) {
        let status = Command::new("xdotool")
            .args(args)
            .env("DISPLAY", &self.display)
            .status()
            .expect("xdotool runs");
        assert!(status.success(), "xdotool {args:?} failed");
    }

    /// The app's root in the accessibility tree.
    fn application(&self) -> Option<atspi::ObjectRefOwned> {
        block_on(async {
            let root = self.a11y.root_accessible_on_registry().await.ok()?;
            for child in root.get_children().await.ok()? {
                let proxy = child
                    .as_accessible_proxy(self.a11y.connection())
                    .await
                    .ok()?;
                // The binary's name, or the window's title, whichever the toolkit reports.
                let name = proxy.name().await.ok()?;
                if name.eq_ignore_ascii_case("gitgud") {
                    return Some(child);
                }
            }
            None
        })
    }

    /// Every widget of the app, depth first.
    fn walk(&self) -> Vec<Found> {
        let Some(application) = self.application() else {
            return Vec::new();
        };
        block_on(async {
            let connection = self.a11y.connection();
            let mut found = Vec::new();
            let mut pending = vec![application];
            while let Some(reference) = pending.pop() {
                let Ok(proxy) = reference.as_accessible_proxy(connection).await else {
                    continue;
                };
                let (Ok(mut name), Ok(states), Ok(children)) = (
                    proxy.name().await,
                    proxy.get_state().await,
                    proxy.get_children().await,
                ) else {
                    continue;
                };
                // An empty text field is named by its hint.
                if name.is_empty()
                    && let Ok(attributes) = proxy.get_attributes().await
                    && let Some(hint) = attributes.get("placeholder-text")
                {
                    name = hint.clone();
                }
                pending.extend(children.into_iter().rev());
                found.push(Found {
                    reference,
                    name,
                    states,
                });
            }
            found
        })
    }

    /// Every widget's name and states, one per line: what a scenario can address.
    pub fn dump(&self) -> String {
        let connection = self.a11y.connection();
        self.walk()
            .iter()
            .map(|widget| {
                block_on(async {
                    let proxy = widget
                        .reference
                        .as_accessible_proxy(connection)
                        .await
                        .unwrap();
                    format!(
                        "{:?} role={:?} description={:?} attributes={:?}",
                        widget.name,
                        proxy.get_role_name().await,
                        proxy.description().await,
                        proxy.get_attributes().await
                    )
                })
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The widget named `label`: an exact name first, else the first containing it.
    /// Retried a while, as the tree lags the frames (rows come back a frame after a view closes).
    fn widget(&self, label: &str) -> Found {
        let started = Instant::now();
        loop {
            if let Some(widget) = find_widget(self.walk(), label) {
                return widget;
            }
            assert!(
                started.elapsed() < DEFAULT_WAIT,
                "no widget labelled `{label}`"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn component<'a>(&'a self, widget: &'a Found) -> ComponentProxy<'a> {
        let connection = self.a11y.connection();
        let name: BusName = widget.reference.name().expect("a bus name").clone().into();
        block_on(
            ComponentProxy::builder(connection)
                .destination(name)
                .unwrap()
                .path(widget.reference.path())
                .unwrap()
                .build(),
        )
        .expect("a component proxy")
    }

    /// The center of the widget on the screen, after scrolling it into view.
    fn center_of(&mut self, label: &str) -> (i32, i32) {
        let widget = self.widget(label);
        let component = self.component(&widget);
        let _ = block_on(component.scroll_to(ScrollType::Anywhere));
        std::thread::sleep(Duration::from_millis(150));
        self.current_center_of(label)
    }

    /// The center of the widget on the screen, where it is now.
    fn current_center_of(&mut self, label: &str) -> (i32, i32) {
        let widget = self.widget(label);
        let component = self.component(&widget);
        let (x, y, width, height) = block_on(component.get_extents(CoordType::Screen))
            .unwrap_or_else(|error| panic!("no extents for `{label}`: {error}"));
        (x + width / 2, y + height / 2)
    }

    fn move_to(&mut self, label: &str) {
        let mut center = self.center_of(label);
        // A scroll only runs on the next frame, which the mouse move triggers: follows the widget until it stays.
        for _ in 0..10 {
            let (x, y) = center;
            self.xdotool(&["mousemove", &x.to_string(), &y.to_string()]);
            std::thread::sleep(Duration::from_millis(120));
            let current_center = self.current_center_of(label);
            if current_center == center {
                break;
            }
            center = current_center;
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop_recording();
    }
}

impl Driver for Live {
    fn click(&mut self, label: &str) {
        self.move_to(label);
        self.xdotool(&["click", "1"]);
        std::thread::sleep(Duration::from_millis(150));
    }

    fn click_with(&mut self, keys: &str, label: &str) {
        self.move_to(label);
        let key = xdotool_keys(keys);
        self.xdotool(&["keydown", &key]);
        self.xdotool(&["click", "1"]);
        self.xdotool(&["keyup", &key]);
        std::thread::sleep(Duration::from_millis(150));
    }

    fn double_click(&mut self, label: &str) {
        self.move_to(label);
        self.xdotool(&["click", "--repeat", "2", "--delay", "80", "1"]);
        std::thread::sleep(Duration::from_millis(150));
    }

    fn right_click(&mut self, label: &str) {
        self.move_to(label);
        self.xdotool(&["click", "3"]);
        std::thread::sleep(Duration::from_millis(150));
    }

    fn drag(&mut self, from: &str, to: &str) {
        let start = self.center_of(from);
        let end = self.center_of(to);
        let move_to = |live: &Self, (x, y): (i32, i32)| {
            live.xdotool(&["mousemove", &x.to_string(), &y.to_string()]);
        };
        move_to(self, start);
        self.xdotool(&["mousedown", "1"]);
        for step in 1..=DRAG_STEPS {
            let progress = step as f32 / DRAG_STEPS as f32;
            let along = |from: i32, to: i32| from + ((to - from) as f32 * progress).round() as i32;
            move_to(self, (along(start.0, end.0), along(start.1, end.1)));
            std::thread::sleep(DRAG_STEP_PAUSE);
        }
        std::thread::sleep(BEAT);
        self.xdotool(&["mouseup", "1"]);
        std::thread::sleep(Duration::from_millis(150));
    }

    fn type_into(&mut self, label: &str, text: &str) {
        self.click(label);
        // The click puts the cursor where it lands: type at the end, as headless.
        self.press("ctrl+End");
        self.type_text(text);
    }

    fn type_text(&mut self, text: &str) {
        self.xdotool(&["type", "--delay", TYPE_DELAY_MS, "--", text]);
    }

    fn press(&mut self, keys: &str) {
        // Modifiers held around the key, so the app sees them change before the key.
        let keys = xdotool_keys(keys);
        let mut parts: Vec<&str> = keys.split('+').collect();
        let key = parts.pop().unwrap_or_default();
        for modifier in &parts {
            self.xdotool(&["keydown", modifier]);
        }
        if !parts.is_empty() {
            std::thread::sleep(Duration::from_millis(80));
        }
        self.xdotool(&["key", key]);
        for modifier in parts.iter().rev() {
            self.xdotool(&["keyup", modifier]);
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    fn selected(&mut self) -> Vec<String> {
        self.walk()
            .into_iter()
            // Toggled, as headless: a button reports pressed, the other roles checked.
            .filter(|widget| {
                widget.states.contains(State::Pressed) || widget.states.contains(State::Checked)
            })
            .map(|widget| widget.name)
            .collect()
    }

    fn enabled(&mut self, label: &str) -> bool {
        find_widget(self.walk(), label).is_some_and(|widget| widget.states.contains(State::Enabled))
    }

    fn count(&mut self, label: &str) -> usize {
        self.walk()
            .iter()
            .filter(|widget| widget.name == label)
            .count()
    }

    fn wait_for(
        &mut self,
        what: &str,
        timeout: Duration,
        condition: &mut dyn FnMut(&mut Self) -> bool,
    ) {
        let started = Instant::now();
        while !condition(self) {
            assert!(started.elapsed() < timeout, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn beat(&mut self) {
        std::thread::sleep(BEAT);
    }

    fn pause(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }

    fn annotate(&mut self, label: &str, caption: &str) {
        self.move_to(label);
        if self.recorder.is_none() {
            return;
        }
        self.set_caption(caption);
        std::thread::sleep(CAPTION_BASE + CAPTION_PER_CHARACTER * caption.chars().count() as u32);
        self.set_caption("");
        self.beat();
    }
}

/// ffmpeg's filter drawing the caption file as a subtitle, its sizes in points times `zoom`.
fn caption_filter(caption_path: &Path, zoom: f32) -> String {
    let pixels = |points: f32| (points * zoom).round();
    format!(
        "drawtext=textfile='{}':reload=1:font=Sans:fontsize={}:fontcolor=white:box=1:boxcolor=black@0.75:\
         boxborderw={}:line_spacing={}:text_align=C:x=(w-text_w)/2:y=h-text_h-{}",
        caption_path.display(),
        pixels(28.0),
        pixels(18.0),
        pixels(8.0),
        pixels(56.0),
    )
}

fn size_text([width, height]: [u32; 2]) -> String {
    format!("{width}x{height}")
}

/// `ctrl+shift+ArrowDown` as xdotool names it.
fn xdotool_keys(keys: &str) -> String {
    keys.split('+')
        .map(|part| match part {
            "ArrowDown" => "Down".to_owned(),
            "ArrowUp" => "Up".to_owned(),
            "ArrowLeft" => "Left".to_owned(),
            "ArrowRight" => "Right".to_owned(),
            "Space" => "space".to_owned(),
            // A letter names its key, unshifted, as headless.
            letter if letter.len() == 1 => letter.to_ascii_lowercase(),
            other => other.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// A private session bus; its address and process.
fn start_session_bus() -> (String, Child) {
    let mut bus = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("dbus-daemon starts");
    let mut address = String::new();
    BufReader::new(bus.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    (address.trim().to_owned(), bus)
}

/// An Xvfb display of `screen_size`; its name (`:99`) and process.
fn start_display(screen_size: [u32; 2]) -> (String, Child) {
    let size = size_text(screen_size);
    // `GITGUD_E2E_WATCH` nests the display in a window on the desktop, to watch the run.
    if std::env::var_os("GITGUD_E2E_WATCH").is_some() {
        // Xephyr ignores `-displayfd`, so it gets the first free number from 90.
        let number = (90..)
            .find(|number| !Path::new(&format!("/tmp/.X11-unix/X{number}")).exists())
            .unwrap();
        let display = format!(":{number}");
        let xephyr = Command::new("Xephyr")
            .args([&display, "-screen", &size])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("Xephyr starts");
        wait_until("Xephyr's display", || {
            Path::new(&format!("/tmp/.X11-unix/X{number}")).exists()
        });
        return (display, xephyr);
    }
    let mut xvfb = Command::new("Xvfb")
        .args(["-displayfd", "1", "-screen", "0"])
        .arg(format!("{size}x24"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Xvfb starts");
    let mut number = String::new();
    BufReader::new(xvfb.stdout.take().unwrap())
        .read_line(&mut number)
        .unwrap();
    (format!(":{}", number.trim()), xvfb)
}

/// `gdbus call` on the session bus; its output when it succeeds.
fn gdbus(session_address: &str, call: &[&str]) -> Option<String> {
    let (destination, path, method) = (call[0], call[1], call[2]);
    let mut command = Command::new("gdbus");
    command
        .args(["call", "--address", session_address])
        .args([
            "--dest",
            destination,
            "--object-path",
            path,
            "--method",
            method,
        ])
        .args(&call[3..]);
    let output = command.output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The app binary a scenario runs, next to the test or tool running now (built by `cargo build -p gitgud`).
pub fn app_binary() -> PathBuf {
    sibling_binary("gitgud")
}

/// The binary `name` of the target dir the test or tool running now is in.
fn sibling_binary(name: &str) -> PathBuf {
    let executable = std::env::current_exe().unwrap();
    executable
        .ancestors()
        .skip(1)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| {
            panic!("target/debug/{name}: build it with `cargo build -p gitgud -p gitgud-e2e`")
        })
}

/// The widget named `label` among `widgets`: an exact name first, else the first containing it, like a shortcut's
/// button whose name ends with its keys.
fn find_widget(mut widgets: Vec<Found>, label: &str) -> Option<Found> {
    // A widget before a text of the same name, as headless: texts aren't focusable.
    let exact = widgets
        .iter()
        .enumerate()
        .filter(|(_, widget)| widget.name == label)
        .min_by_key(|(_, widget)| !widget.states.contains(State::Focusable))
        .map(|(index, _)| index);
    let index = exact.or_else(|| {
        widgets
            .iter()
            .position(|widget| widget.name.contains(label))
    })?;
    Some(widgets.swap_remove(index))
}
