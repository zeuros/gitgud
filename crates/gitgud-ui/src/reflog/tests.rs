use super::*;
use egui::Key;

#[test]
fn the_konami_code_summons_the_lord_once() {
    let mut recent_keys = Vec::new();
    assert!(!push_key(&mut recent_keys, Key::ArrowUp));
    let summoned: Vec<bool> = KONAMI_CODE
        .iter()
        .map(|key| push_key(&mut recent_keys, *key))
        .collect();
    assert_eq!(summoned.iter().filter(|summoned| **summoned).count(), 1);
    assert!(summoned[9]);
    assert!(recent_keys.is_empty());
}

#[test]
fn a_wrong_key_breaks_the_code() {
    let mut recent_keys = Vec::new();
    for key in &KONAMI_CODE[..9] {
        push_key(&mut recent_keys, *key);
    }
    assert!(!push_key(&mut recent_keys, Key::C));
    assert!(!push_key(&mut recent_keys, Key::A));
}

#[test]
fn the_lord_rises_leaves_then_the_player_dies() {
    let start = scene_at(0.0);
    assert_eq!(start.lord_offset, 1.0);
    assert_eq!(start.died_opacity, 0.0);

    let risen = scene_at(3.0);
    assert!(risen.lord_offset.abs() < 1e-6);
    assert_eq!(risen.lord_opacity, 1.0);
    assert_eq!(risen.speech_opacity, 1.0);
    assert_eq!(risen.dim_alpha, 0.45);
    assert_eq!(risen.flash_alpha, 0.0);

    let gone = scene_at(5.0);
    assert_eq!(gone.lord_opacity, 0.0);
    assert!(gone.died_opacity > 0.0);
    assert_eq!(gone.button_opacity, 0.0);

    let still = scene_at(STILL_AT);
    assert_eq!(still.died_opacity, 1.0);
    assert_eq!(still.button_opacity, 1.0);
    assert!((still.died_scale - 1.08).abs() < 1e-6);
}
