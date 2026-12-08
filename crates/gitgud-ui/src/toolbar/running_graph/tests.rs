use super::*;

#[test]
fn a_commit_is_fully_lit_once_risen_then_back_at_rest() {
    for index in 0..COMMIT_COUNT {
        let lit_s = index as f64 * STEP_S;
        assert_eq!(commit_opacity(lit_s, index), REST_OPACITY);
        assert!((commit_opacity(lit_s + RISE_S, index) - 1.0).abs() < 1e-4);
        assert_eq!(commit_opacity(lit_s + RISE_S + FALL_S, index), REST_OPACITY);
    }
}

#[test]
fn a_commit_rises_then_fades() {
    let rising = commit_opacity(RISE_S / 2.0, 0);
    let falling = commit_opacity(RISE_S + FALL_S / 2.0, 0);
    assert!(REST_OPACITY < rising && rising < 1.0);
    assert!(REST_OPACITY < falling && falling < 1.0);
    assert!(commit_opacity(RISE_S + 0.1, 0) > commit_opacity(RISE_S + 0.3, 0));
}

#[test]
fn the_pulse_is_clear_at_both_ends_of_its_edge() {
    let (edge, progress, opacity) = pulse(STEP_S / 2.0).unwrap();
    assert_eq!((edge, progress), (0, 0.5));
    assert!((opacity - 1.0).abs() < 1e-4);
    assert!(pulse(0.0).unwrap().2.abs() < 1e-4);
    assert_eq!(pulse(STEP_S * 1.5).unwrap().0, 1);
}

#[test]
fn the_pulse_rests_on_the_last_step_and_wraps_each_cycle() {
    assert_eq!(pulse(STEP_S * 2.5), None);
    assert_eq!(pulse(CYCLE_S + STEP_S / 2.0), pulse(STEP_S / 2.0));
}
