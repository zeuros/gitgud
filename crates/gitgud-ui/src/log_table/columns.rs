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
            Column::Date => 130.0,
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
mod tests {
    use super::*;

    const MINS: [f32; 5] = [150.0, 80.0, 150.0, 110.0, 170.0];

    #[test]
    fn keeps_column_shares_when_there_is_room() {
        assert_eq!(
            fit_column_widths(1300.0, &[1.0, 1.0, 2.0, 1.0, 1.0], &MINS),
            [216.0, 216.0, 433.0, 216.0, 216.0]
        );
    }

    #[test]
    fn pins_columns_at_their_min_and_shrinks_the_others() {
        let widths = fit_column_widths(800.0, &[1.0; 5], &MINS);
        assert_eq!(widths, [157.0, 157.0, 157.0, 157.0, 170.0]);
        assert!(widths.iter().zip(MINS).all(|(&width, min)| width >= min));
    }

    #[test]
    fn puts_every_column_at_its_min_when_squished_below_the_sum_of_mins() {
        assert_eq!(fit_column_widths(400.0, &[1.0; 5], &MINS), MINS);
    }

    #[test]
    fn never_exceeds_the_available_width() {
        for width in [660.0, 700.0, 900.0, 1234.0, 2000.0] {
            let widths = fit_column_widths(width, &[260.0, 90.0, 500.0, 140.0, 190.0], &MINS);
            assert!(widths.iter().sum::<f32>() <= width);
        }
    }

    #[test]
    fn keeps_the_fixed_columns_at_their_min() {
        let widths = fit_column_widths(1600.0, &default_shares(), &min_widths());
        assert_eq!(widths[4], Column::Date.min_width());
        assert_eq!(widths[5], Column::Sha.min_width());
        assert!(widths[2] > widths[0]);
    }

    #[test]
    fn trades_width_with_the_next_column_down_to_either_min() {
        let start = [200.0, 200.0, 300.0];
        let mins = [150.0, 80.0, 150.0];
        assert_eq!(
            resize_columns(&start, 0, 30.0, &mins),
            [230.0, 170.0, 300.0]
        );
        assert_eq!(
            resize_columns(&start, 0, 500.0, &mins),
            [320.0, 80.0, 300.0]
        );
        assert_eq!(
            resize_columns(&start, 0, -500.0, &mins),
            [150.0, 250.0, 300.0]
        );
        // The last column has no edge to drag
        assert_eq!(resize_columns(&start, 2, 30.0, &mins), start);
    }

    #[test]
    fn keeps_the_fixed_columns_out_of_the_shares() {
        assert_eq!(
            shares_of(&[100.0, 90.0, 300.0, 120.0, 130.0, 70.0]),
            [100.0, 90.0, 300.0, 120.0, 0.0, 0.0]
        );
    }
}
