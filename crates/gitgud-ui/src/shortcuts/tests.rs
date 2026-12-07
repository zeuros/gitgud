use super::*;

#[test]
fn zoom_steps_through_the_levels_and_stops_at_the_ends() {
    assert_eq!(stepped_zoom_percent(100, 1), 110);
    assert_eq!(stepped_zoom_percent(100, -1), 90);
    assert_eq!(stepped_zoom_percent(150, 1), 150);
    assert_eq!(stepped_zoom_percent(70, -1), 70);
    assert_eq!(stepped_zoom_percent(125, 1), 110);
}

#[test]
fn shift_shortcuts_come_before_their_plain_key() {
    for (index, (shortcut, _)) in SHORTCUTS.iter().enumerate() {
        let shadowed_by_earlier = SHORTCUTS[..index].iter().any(|(earlier, _)| {
            earlier.logical_key == shortcut.logical_key
                && shortcut.modifiers.shift
                && !earlier.modifiers.shift
        });
        assert!(!shadowed_by_earlier, "{shortcut:?}");
    }
}
