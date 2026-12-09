use super::*;

#[test]
fn formats_sizes() {
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(2048), "2.0 KB");
    assert_eq!(format_size(5 * 1024 * 1024 + 300 * 1024), "5.3 MB");
}

#[test]
fn images_shrink_to_fit_but_never_grow() {
    assert_eq!(
        fit(Vec2::new(200.0, 100.0), Vec2::new(100.0, 100.0)),
        Vec2::new(100.0, 50.0)
    );
    assert_eq!(
        fit(Vec2::new(20.0, 10.0), Vec2::new(100.0, 100.0)),
        Vec2::new(20.0, 10.0)
    );
}

#[test]
fn empty_bytes_are_a_missing_image() {
    let side = decode(&[]);
    assert!(side.image.is_none());
    assert_eq!(side.byte_size, 0);
}
