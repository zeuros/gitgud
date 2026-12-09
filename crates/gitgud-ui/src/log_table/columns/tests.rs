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
