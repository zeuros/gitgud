use super::*;

#[test]
fn a_wider_area_crops_the_image_top_and_bottom() {
    let uv = cover_uv(vec2(200.0, 100.0), vec2(400.0, 100.0));
    assert_eq!(uv, Rect::from_min_max(pos2(0.0, 0.25), pos2(1.0, 0.75)));
}

#[test]
fn a_taller_area_crops_the_image_sides() {
    let uv = cover_uv(vec2(200.0, 100.0), vec2(100.0, 100.0));
    assert_eq!(uv, Rect::from_min_max(pos2(0.25, 0.0), pos2(0.75, 1.0)));
}
