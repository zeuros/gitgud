//! The egui views: reads the core's state, returns what the user did.

pub mod app;
pub mod auto_fetcher;
pub mod avatar;
pub mod dialogs;
pub mod drag_drop;
pub mod editor;
pub mod fonts;
pub mod loader;
pub mod menu;
pub mod scrollbars;
pub mod shortcuts;
pub mod splitter;
pub mod terminal;
pub mod theme;
pub mod titlebar;
pub mod toasts;

// Views.
pub mod agent_view;
pub mod commit_section;
pub mod diff_view;
pub mod left_panel;
pub mod log_table;
pub mod merge_editor;
pub mod reflog;
pub mod tabs;
pub mod toolbar;
pub mod welcome;
