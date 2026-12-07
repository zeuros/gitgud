use super::*;
use egui::{Key, Modifiers};

#[test]
fn encodes_keys_for_the_program() {
    assert_eq!(
        key_bytes(Key::Tab, Modifiers::NONE, false),
        Some(b"\t".to_vec())
    );
    assert_eq!(
        key_bytes(Key::Tab, Modifiers::SHIFT, false),
        Some(b"\x1b[Z".to_vec())
    );
    assert_eq!(
        key_bytes(Key::ArrowUp, Modifiers::NONE, false),
        Some(b"\x1b[A".to_vec())
    );
    assert_eq!(
        key_bytes(Key::ArrowUp, Modifiers::NONE, true),
        Some(b"\x1bOA".to_vec())
    );
    assert_eq!(key_bytes(Key::C, Modifiers::CTRL, false), Some(vec![3]));
    assert_eq!(key_bytes(Key::D, Modifiers::CTRL, false), Some(vec![4]));
    assert_eq!(key_bytes(Key::A, Modifiers::NONE, false), None);
}

#[test]
fn pastes_bracketed_or_with_carriage_returns() {
    assert_eq!(paste_bytes("a\nb", true), b"\x1b[200~a\nb\x1b[201~");
    assert_eq!(paste_bytes("a\r\nb\nc", false), b"a\rb\rc");
}

#[test]
fn finds_the_link_under_the_pointer() {
    let line = "see https://example.invalid/a, or http://b.invalid";
    assert_eq!(
        link_at(line, 6).as_deref(),
        Some("https://example.invalid/a")
    );
    assert_eq!(link_at(line, 30), None);
    assert_eq!(link_at(line, 40).as_deref(), Some("http://b.invalid"));
    assert_eq!(link_at(line, 1), None);
}

#[test]
fn maps_the_256_color_palette() {
    assert_eq!(indexed_color(1), hex_color(ANSI_COLORS[1]));
    assert_eq!(indexed_color(16), Color32::from_rgb(0, 0, 0));
    assert_eq!(indexed_color(231), Color32::from_rgb(255, 255, 255));
    assert_eq!(indexed_color(232), Color32::from_gray(8));
}
