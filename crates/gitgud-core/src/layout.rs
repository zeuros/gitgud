//! The window's layout kept between runs: its size and position, the panels' sizes and the log's column widths.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub window: Option<WindowGeometry>,
    pub left_panel_width: Option<f32>,
    pub commit_section_width: Option<f32>,
    /// Each left panel section's share of the panel's height.
    pub left_panel_section_shares: Option<Vec<f32>>,
    /// Each log column's share of the table's width.
    pub log_column_shares: Option<Vec<f32>>,
}

/// The window's size and position when not maximized, in points.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub inner_size: [f32; 2],
    /// `None` on Wayland, where the compositor places windows.
    pub outer_position: Option<[f32; 2]>,
    pub maximized: bool,
}
