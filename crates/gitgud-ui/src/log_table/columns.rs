//! The log's columns: they fill the table's width, keep their share of it when it changes, never go below their
//! min width, and trade width with the next column when their edge is dragged.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Chips,
    Graph,
    Message,
    Author,
    Date,
    Sha,
}

pub const COLUMNS: [Column; 6] = [
    Column::Chips,
    Column::Graph,
    Column::Message,
    Column::Author,
    Column::Date,
    Column::Sha,
];

impl Column {
    pub fn title(self) -> &'static str {
        match self {
            Column::Chips => "BRANCH / TAG",
            Column::Graph => "GRAPH",
            Column::Message => "COMMIT MESSAGE",
            Column::Author => "AUTHOR",
            Column::Date => "DATE / TIME",
            Column::Sha => "SHA",
        }
    }

    pub fn min_width(self) -> f32 {
        match self {
            Column::Chips => 150.0,
            Column::Graph => 80.0,
            Column::Message => 150.0,
            Column::Author => 110.0,
            Column::Date => 150.0,
            Column::Sha => 70.0,
        }
    }

    /// The default share of the table's width; 0 keeps the column at its min width, which fits its content.
    fn default_share(self) -> f32 {
        match self {
            Column::Chips => 3.0,
            Column::Graph => 2.0,
            Column::Message => 5.0,
            Column::Author => 1.5,
            Column::Date | Column::Sha => 0.0,
        }
    }
}

/// Whether the edge after column `index` can be dragged: not next to a fixed column, which keeps its width.
pub fn is_resizable_edge(index: usize) -> bool {
    let is_fixed = |column: Column| column.default_share() == 0.0;
    index + 1 < COLUMNS.len() && !is_fixed(COLUMNS[index]) && !is_fixed(COLUMNS[index + 1])
}

pub fn default_shares() -> Vec<f32> {
    COLUMNS
        .iter()
        .map(|column| column.default_share())
        .collect()
}

pub fn min_widths() -> Vec<f32> {
    COLUMNS.iter().map(|column| column.min_width()).collect()
}

/// The shares giving these widths, the fixed columns kept at 0.
pub fn shares_of(widths: &[f32]) -> Vec<f32> {
    COLUMNS
        .iter()
        .zip(widths)
        .map(|(column, &width)| {
            if column.default_share() > 0.0 {
                width
            } else {
                0.0
            }
        })
        .collect()
}

/// Splits `available_width` between columns proportionally to their shares, never below their min widths: columns
/// that would go below their min are pinned to it and the rest is split among the others. Below the sum of min
/// widths, every column is at its min (the table overflows).
pub fn fit_column_widths(available_width: f32, shares: &[f32], min_widths: &[f32]) -> Vec<f32> {
    let mut pinned = vec![false; shares.len()];
    loop {
        let free: Vec<usize> = (0..shares.len()).filter(|&i| !pinned[i]).collect();
        let pinned_width: f32 = (0..shares.len())
            .filter(|&i| pinned[i])
            .map(|i| min_widths[i])
            .sum();
        let free_width = available_width - pinned_width;
        let free_shares: f32 = free.iter().map(|&i| shares[i]).sum();
        let widths: Vec<f32> = (0..shares.len())
            .map(|i| {
                if pinned[i] {
                    min_widths[i]
                } else if free_shares > 0.0 {
                    free_width * shares[i] / free_shares
                } else {
                    free_width / free.len() as f32
                }
            })
            .collect();
        let too_small: Vec<usize> = free
            .into_iter()
            .filter(|&i| widths[i] < min_widths[i])
            .collect();
        if too_small.is_empty() {
            return widths.into_iter().map(f32::floor).collect();
        }
        for i in too_small {
            pinned[i] = true;
        }
    }
}

/// The widths after dragging the edge between `column` and the next one by `dx`, down to either one's min width.
pub fn resize_columns(
    start_widths: &[f32],
    column: usize,
    dx: f32,
    min_widths: &[f32],
) -> Vec<f32> {
    let mut widths = start_widths.to_vec();
    if column + 1 >= widths.len() {
        return widths;
    }
    let min_dx = min_widths[column] - start_widths[column];
    let max_dx = start_widths[column + 1] - min_widths[column + 1];
    let dx = dx.max(min_dx).min(max_dx);
    widths[column] += dx;
    widths[column + 1] -= dx;
    widths
}

#[cfg(test)]
mod tests;
