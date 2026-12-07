//! The window's layout kept between runs: the panels' sizes and the log's column widths.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub left_panel_width: Option<f32>,
    pub commit_section_width: Option<f32>,
    /// Each left panel section's share of the panel's height.
    pub left_panel_section_shares: Option<Vec<f32>>,
    /// Each log column's share of the table's width.
    pub log_column_shares: Option<Vec<f32>>,
}
