//! Values read off the UI thread.

use std::sync::mpsc::{Receiver, channel};

/// A value read off the UI thread, for the last key asked.
pub struct Loader<T> {
    key: Option<String>,
    result: Option<Result<T, String>>,
    receiver: Option<Receiver<Result<T, String>>>,
}

impl<T> Default for Loader<T> {
    fn default() -> Self {
        Self {
            key: None,
            result: None,
            receiver: None,
        }
    }
}

impl<T: Send + 'static> Loader<T> {
    pub fn is_for(&self, key: &str) -> bool {
        self.key.as_deref() == Some(key)
    }

    /// Starts `load` on a worker thread, dropping what was loaded for another key.
    pub fn load(
        &mut self,
        ctx: &egui::Context,
        key: String,
        load: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) {
        let (sender, receiver) = channel();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(load());
            repaint_ctx.request_repaint();
        });
        *self = Self {
            key: Some(key),
            result: None,
            receiver: Some(receiver),
        };
    }

    /// The value once loaded.
    pub fn result(&mut self) -> Option<&Result<T, String>> {
        if let Some(result) = self
            .receiver
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        {
            self.result = Some(result);
            self.receiver = None;
        }
        self.result.as_ref()
    }
}
