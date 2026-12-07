use super::*;

#[test]
fn close_button_is_right_aligned() {
    let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, HEIGHT));
    let close = close_button_rect(bar);
    assert_eq!(close.right(), 800.0 - BUTTON_PADDING);
    assert_eq!(close.center().y, HEIGHT / 2.0);
}

#[test]
fn resize_zones_cover_each_border_without_overlap() {
    let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    let zones = resize_zones(window);
    let find = |point| {
        zones
            .iter()
            .filter(|(rect, _)| rect.contains(point))
            .map(|(_, direction)| *direction)
            .collect::<Vec<_>>()
    };
    assert_eq!(find(pos2(400.0, 1.0)), [ResizeDirection::North]);
    assert_eq!(find(pos2(400.0, 599.0)), [ResizeDirection::South]);
    assert_eq!(find(pos2(1.0, 300.0)), [ResizeDirection::West]);
    assert_eq!(find(pos2(799.0, 300.0)), [ResizeDirection::East]);
    assert_eq!(find(pos2(1.0, 1.0)), [ResizeDirection::NorthWest]);
    assert_eq!(find(pos2(799.0, 599.0)), [ResizeDirection::SouthEast]);
    assert!(find(pos2(400.0, 300.0)).is_empty());
}
