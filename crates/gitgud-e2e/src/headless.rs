//! The driver on `egui_kittest`: the real app in-process, read and clicked through AccessKit, without a window.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gitgud_core::persistence::{JsonFile, override_config_dir};
use gitgud_core::repos::{SavedRepo, SavedRepos};
use gitgud_git::{sequence_editor, shell_pool};
use gitgud_ui::app::App;

use crate::driver::{DEFAULT_WAIT, Driver};

/// The pointer moves a drag makes between its ends.
const DRAG_STEPS: usize = 8;

/// The config dir is process-wide: one headless app at a time.
static APP_LOCK: Mutex<()> = Mutex::new(());

pub struct Headless {
    harness: Harness<'static, Option<App>>,
    _config_dir: tempfile::TempDir,
    _lock: MutexGuard<'static, ()>,
}

impl Headless {
    /// The app on an empty config dir, with the repository at `repo_path` open.
    pub fn open(repo_path: &Path) -> Self {
        let lock = APP_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let config_dir = tempfile::tempdir().unwrap();
        override_config_dir(Some(config_dir.path().to_path_buf()));
        // The test binary can't be git's sequence editor, as the app's is: a script does its part.
        let sequence_editor = gitgud_git::test_repo::write_sequence_editor(config_dir.path());
        shell_pool::set_env(sequence_editor::BINARY_NAME, sequence_editor);
        let saved = SavedRepos {
            repos: vec![SavedRepo {
                id: repo_path.to_path_buf(),
                name: "demo".to_owned(),
                ..SavedRepo::default()
            }],
            selected_repo_id: Some(repo_path.to_path_buf()),
            ..SavedRepos::default()
        };
        JsonFile::in_config_dir("repos.json")
            .unwrap()
            .save(&saved)
            .unwrap();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(crate::WINDOW_SIZE[0], crate::WINDOW_SIZE[1]))
            // The real app finds symbols in the system's fonts; the harness has none.
            .allow_missing_glyphs()
            .build_ui_state(
                |ui, app: &mut Option<App>| {
                    let app = app.get_or_insert_with(|| {
                        gitgud_ui::fonts::install(ui.ctx());
                        App::new(ui.ctx())
                    });
                    app.show(ui);
                },
                None,
            );
        harness.run_steps(2);
        Self {
            harness,
            _config_dir: config_dir,
            _lock: lock,
        }
    }

    /// The widget named `label`: an exact name first, a control before text (a dialog's title and its button),
    /// else the first one containing it, else the empty text field with `label` as its hint.
    fn widget<'a>(&'a self, label: &'a str) -> egui_kittest::Node<'a> {
        self.find_widget(label)
            .unwrap_or_else(|| panic!("no widget labelled `{label}`"))
    }

    fn find_widget<'a>(&'a self, label: &'a str) -> Option<egui_kittest::Node<'a>> {
        let is_text = |node: &egui_kittest::Node<'_>| {
            matches!(
                node.accesskit_node().role(),
                egui::accesskit::Role::Label | egui::accesskit::Role::TextRun
            )
        };
        let exact = self
            .harness
            .query_all_by_label(label)
            .min_by_key(|node| is_text(node));
        exact
            .or_else(|| {
                self.harness
                    .query_all(egui_kittest::kittest::by().label_contains(label))
                    .next()
            })
            .or_else(|| {
                self.harness
                    .query_all(
                        egui_kittest::kittest::by()
                            .predicate(move |node| node.placeholder() == Some(label)),
                    )
                    .next()
            })
    }

    /// Lets layout settle and scrolls the widget into view, so the click lands on it rather than a neighbour.
    /// Waits for it first: the refresh that draws it runs in the background.
    fn reveal(&mut self, label: &str) {
        self.wait_for(&format!("`{label}` to show"), DEFAULT_WAIT, &mut |driver| {
            driver.harness.run_steps(1);
            driver.find_widget(label).is_some()
        });
        self.settle();
        self.widget(label).scroll_to_me();
        self.settle();
    }

    fn settle(&mut self) {
        self.harness.run_steps(3);
    }

    /// Every labelled widget now showing, one per line: what a scenario can click.
    pub fn dump_labels(&mut self) -> String {
        self.harness.run_steps(1);
        let mut lines = Vec::new();
        for node in self.harness.root().query_all(egui_kittest::kittest::by()) {
            let node = node.accesskit_node();
            lines.push(format!(
                "{:?} {:?} {:?}",
                node.role(),
                node.label(),
                node.value()
            ));
        }
        lines.join("\n")
    }
}

impl Drop for Headless {
    fn drop(&mut self) {
        override_config_dir(None);
    }
}

impl Driver for Headless {
    fn click(&mut self, label: &str) {
        self.reveal(label);
        self.widget(label).click();
        self.settle();
    }

    fn click_with(&mut self, keys: &str, label: &str) {
        self.reveal(label);
        let (modifiers, _) = parse_keys(&format!("{keys}+a"));
        self.widget(label).click_modifiers(modifiers);
        self.settle();
    }

    fn enabled(&mut self, label: &str) -> bool {
        self.harness.run_steps(1);
        self.find_widget(label)
            .is_some_and(|node| !node.accesskit_node().is_disabled())
    }

    fn selected(&mut self) -> Vec<String> {
        self.harness.run_steps(1);
        self.harness
            .query_all(
                egui_kittest::kittest::by()
                    .predicate(|node| node.toggled() == Some(egui::accesskit::Toggled::True)),
            )
            .filter_map(|node| node.accesskit_node().label())
            .collect()
    }

    fn double_click(&mut self, label: &str) {
        self.reveal(label);
        // In one frame: the harness runs a frame per queued event, a quarter second each, past egui's double
        // click delay.
        let center = self.widget(label).rect().center();
        let press = |pressed| egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.harness.input_mut().events.extend([
            egui::Event::PointerMoved(center),
            press(true),
            press(false),
            press(true),
            press(false),
        ]);
        self.settle();
    }

    fn right_click(&mut self, label: &str) {
        self.reveal(label);
        self.widget(label).click_secondary();
        self.settle();
    }

    fn drag(&mut self, from: &str, to: &str) {
        self.reveal(from);
        let start = self.widget(from).rect().center();
        let end = self.widget(to).rect().center();
        let mut pointer = |event| {
            self.harness.input_mut().events.push(event);
            self.harness.run_steps(1);
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        pointer(egui::Event::PointerMoved(start));
        pointer(button(start, true));
        for step in 1..=DRAG_STEPS {
            pointer(egui::Event::PointerMoved(
                start.lerp(end, step as f32 / DRAG_STEPS as f32),
            ));
        }
        pointer(button(end, false));
        self.settle();
    }

    fn type_into(&mut self, label: &str, text: &str) {
        self.reveal(label);
        let field = self.widget(label);
        field.focus();
        field.type_text(text);
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        self.harness
            .input_mut()
            .events
            .push(egui::Event::Text(text.to_owned()));
        self.settle();
    }

    fn press(&mut self, keys: &str) {
        let (modifiers, key) = parse_keys(keys);
        self.harness.key_press_modifiers(modifiers, key);
        self.settle();
    }

    fn count(&mut self, label: &str) -> usize {
        self.harness.run_steps(1);
        self.harness.query_all_by_label(label).count()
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
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn beat(&mut self) {
        self.settle();
    }

    fn pause(&mut self, _duration: Duration) {
        self.settle();
    }

    fn annotate(&mut self, label: &str, _caption: &str) {
        self.reveal(label);
    }
}

/// `ctrl+shift+p` → modifiers and key; `ctrl` is the platform's command key.
pub fn parse_keys(keys: &str) -> (egui::Modifiers, egui::Key) {
    let mut modifiers = egui::Modifiers::NONE;
    let mut key = None;
    for part in keys.split('+') {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "cmd" => modifiers |= egui::Modifiers::COMMAND,
            "shift" => modifiers |= egui::Modifiers::SHIFT,
            "alt" => modifiers |= egui::Modifiers::ALT,
            _ => {
                key = Some(
                    egui::Key::from_name(part)
                        .unwrap_or_else(|| panic!("unknown key `{part}` in `{keys}`")),
                )
            }
        }
    }
    (
        modifiers,
        key.unwrap_or_else(|| panic!("no key in `{keys}`")),
    )
}
