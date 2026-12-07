use super::*;

const CTRL: Modifiers = Modifiers::CTRL;
const CTRL_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::CTRL
};

#[test]
fn tab_shortcuts() {
    assert_eq!(
        shortcut_action(Key::T, Some(Key::T), CTRL),
        Some(Action::OpenNewTab)
    );
    assert_eq!(
        shortcut_action(Key::T, Some(Key::T), CTRL_SHIFT),
        Some(Action::ReopenClosedRepo)
    );
    assert_eq!(
        shortcut_action(Key::W, Some(Key::Z), CTRL),
        Some(Action::CloseSelectedTab)
    );
    assert_eq!(shortcut_action(Key::W, Some(Key::W), CTRL_SHIFT), None);
    assert_eq!(
        shortcut_action(Key::Tab, None, CTRL),
        Some(Action::SelectTab(TabSwitch::Next))
    );
    assert_eq!(
        shortcut_action(Key::Tab, None, CTRL_SHIFT),
        Some(Action::SelectTab(TabSwitch::Previous))
    );
    assert_eq!(
        shortcut_action(Key::PageUp, None, CTRL),
        Some(Action::SelectTab(TabSwitch::Previous))
    );
    assert_eq!(
        shortcut_action(Key::PageDown, None, CTRL),
        Some(Action::SelectTab(TabSwitch::Next))
    );
}

#[test]
fn digits_are_the_physical_keys() {
    // AZERTY: the 1 key types "&".
    assert_eq!(
        shortcut_action(Key::Num1, Some(Key::Num1), CTRL),
        Some(Action::SelectTab(TabSwitch::Number(1)))
    );
    assert_eq!(
        shortcut_action(Key::Minus, Some(Key::Num6), CTRL),
        Some(Action::SelectTab(TabSwitch::Number(6)))
    );
    assert_eq!(
        shortcut_action(Key::Num1, Some(Key::Num1), CTRL_SHIFT),
        None
    );
    assert_eq!(shortcut_action(Key::Num0, Some(Key::Num0), CTRL), None);
}

#[test]
fn shortcuts_need_ctrl_without_alt() {
    assert_eq!(shortcut_action(Key::T, Some(Key::T), Modifiers::NONE), None);
    assert_eq!(shortcut_action(Key::Tab, None, Modifiers::SHIFT), None);
    let ctrl_alt = Modifiers {
        alt: true,
        ..Modifiers::CTRL
    };
    assert_eq!(shortcut_action(Key::T, Some(Key::T), ctrl_alt), None);
    assert_eq!(shortcut_action(Key::A, Some(Key::A), CTRL), None);
}

#[test]
fn a_tab_dropped_takes_the_place_its_center_reaches() {
    let centers = [50.0, 150.0, 250.0, 350.0];
    assert_eq!(drop_index(&centers, 1, 0.0), 1);
    assert_eq!(drop_index(&centers, 1, 40.0), 1);
    assert_eq!(drop_index(&centers, 1, 110.0), 2);
    assert_eq!(drop_index(&centers, 1, 1000.0), 3);
    assert_eq!(drop_index(&centers, 1, -110.0), 0);
    assert_eq!(drop_index(&centers, 3, -1000.0), 0);
    assert_eq!(drop_index(&centers, 0, 210.0), 2);
    assert_eq!(drop_index(&centers, 9, 0.0), 9);
}

#[test]
fn tabs_between_slide_to_make_room() {
    // Tab 1 dragged to 3: 2 and 3 slide left.
    let slides: Vec<i8> = (0..5).map(|index| slide_slots(index, 1, 3)).collect();
    assert_eq!(slides, [0, 0, -1, -1, 0]);
    // Tab 3 dragged to 0: 0 to 2 slide right.
    let slides: Vec<i8> = (0..5).map(|index| slide_slots(index, 3, 0)).collect();
    assert_eq!(slides, [1, 1, 1, 0, 0]);
    let slides: Vec<i8> = (0..3).map(|index| slide_slots(index, 1, 1)).collect();
    assert_eq!(slides, [0, 0, 0]);
}

#[test]
fn tabs_that_fit_keep_their_width() {
    assert_eq!(fit_widths(&[100.0, 120.0], 500.0), [100.0, 120.0]);
    assert_eq!(fit_widths(&[400.0], 500.0), [MAX_TAB_WIDTH]);
}

#[test]
fn the_widest_tabs_shrink_first() {
    assert_eq!(
        fit_widths(&[100.0, 200.0, 220.0], 400.0),
        [100.0, 150.0, 150.0]
    );
    assert_eq!(fit_widths(&[200.0, 200.0], 300.0), [150.0, 150.0]);
}

#[test]
fn tabs_never_shrink_below_the_minimum() {
    assert_eq!(fit_widths(&[200.0, 200.0, 200.0], 90.0), [MIN_TAB_WIDTH; 3]);
}
