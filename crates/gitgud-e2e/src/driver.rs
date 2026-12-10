//! What a scenario can do to the app, whichever way it is driven.

use std::time::Duration;

/// The time a scenario waits for the app to catch up with git.
pub const DEFAULT_WAIT: Duration = Duration::from_secs(10);

pub trait Driver: Sized {
    /// Clicks the widget labelled `label` (the exact label, else the first containing it); panics when none shows.
    fn click(&mut self, label: &str);
    /// Clicks with modifiers held, as `ctrl` or `shift`.
    fn click_with(&mut self, keys: &str, label: &str);
    fn double_click(&mut self, label: &str);
    fn right_click(&mut self, label: &str);
    /// Drags the widget labelled `from` onto the one labelled `to`, in steps a viewer can follow.
    fn drag(&mut self, from: &str, to: &str);
    /// Focuses the field labelled `label`, then types `text`.
    fn type_into(&mut self, label: &str, text: &str);
    /// Types `text` where the keyboard focus is.
    fn type_text(&mut self, text: &str);
    /// A key with its modifiers, as `ctrl+shift+p` or `Escape`.
    fn press(&mut self, keys: &str);
    /// The labels of the selected rows now, in display order.
    fn selected(&mut self) -> Vec<String>;
    /// How many widgets have exactly the label `label` now.
    fn count(&mut self, label: &str) -> usize;
    /// Whether the widget `click` would pick for `label` shows and takes clicks now.
    fn enabled(&mut self, label: &str) -> bool;
    /// Lets the app run (frames, worker threads) until `condition` holds; panics after `timeout`.
    fn wait_for(
        &mut self,
        what: &str,
        timeout: Duration,
        condition: &mut dyn FnMut(&mut Self) -> bool,
    );
    /// A short pause so a recorded video can be followed.
    fn beat(&mut self);
    /// Holds still for `duration` on a recording, so its result can be watched.
    fn pause(&mut self, duration: Duration);
    /// Points at the widget labelled `label` with `caption` on a recording, long enough to read it.
    fn annotate(&mut self, label: &str, caption: &str);

    fn shows(&mut self, label: &str) -> bool {
        self.count(label) > 0
    }

    fn wait_until_enabled(&mut self, label: &str) {
        self.wait_for(
            &format!("`{label}` to be enabled"),
            DEFAULT_WAIT,
            &mut |driver| driver.enabled(label),
        );
    }

    fn wait_until_shows(&mut self, label: &str) {
        self.wait_for(&format!("`{label}` to show"), DEFAULT_WAIT, &mut |driver| {
            driver.shows(label)
        });
    }
}
