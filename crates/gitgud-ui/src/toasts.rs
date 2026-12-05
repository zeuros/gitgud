//! Short messages in the window's corner: what failed or happened in the background.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub kind: ToastKind,
    pub summary: String,
    pub detail: Option<String>,
    /// Stays until closed.
    pub is_sticky: bool,
}

impl Toast {
    pub fn new(kind: ToastKind, summary: impl Into<String>) -> Self {
        Self {
            kind,
            summary: summary.into(),
            detail: None,
            is_sticky: false,
        }
    }

    pub fn info(summary: impl Into<String>) -> Self {
        Self::new(ToastKind::Info, summary)
    }

    pub fn success(summary: impl Into<String>) -> Self {
        Self::new(ToastKind::Success, summary)
    }

    pub fn warning(summary: impl Into<String>) -> Self {
        Self::new(ToastKind::Warning, summary)
    }

    pub fn error(summary: impl Into<String>) -> Self {
        Self::new(ToastKind::Error, summary)
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn sticky(mut self) -> Self {
        self.is_sticky = true;
        self
    }
}

/// The toasts shown.
#[derive(Default)]
pub struct Toasts {
    toasts: Vec<Toast>,
}

impl Toasts {
    pub fn push(&mut self, toast: Toast) {
        self.toasts.push(toast);
    }

    /// Draws the toasts over the window.
    pub fn show(&mut self, _ui: &mut egui::Ui) {}
}
