use super::*;

#[test]
fn the_line_is_transparent_at_its_ends_and_colored_between() {
    let mesh = faded_line(pos2(10.0, 0.0), pos2(10.0, 100.0), Color32::RED);
    let colors: Vec<Color32> = mesh.vertices.iter().map(|vertex| vertex.color).collect();
    assert_eq!(colors.first(), Some(&Color32::TRANSPARENT));
    assert_eq!(colors.last(), Some(&Color32::TRANSPARENT));
    assert_eq!(colors[2], Color32::RED);
    assert!((mesh.vertices[2].pos.y - 15.0).abs() < 1e-4);
}

#[test]
fn the_line_is_one_pixel_wide_across_its_direction() {
    let mesh = faded_line(pos2(0.0, 5.0), pos2(100.0, 5.0), Color32::RED);
    let width = (mesh.vertices[1].pos - mesh.vertices[0].pos).length();
    assert!((width - 1.0).abs() < 1e-5);
    assert_eq!(mesh.indices.len(), 18);
}
