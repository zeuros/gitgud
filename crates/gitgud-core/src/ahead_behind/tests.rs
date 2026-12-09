use super::*;

#[test]
fn parses_tab_separated_counts() {
    let counts = parse_counts("3\t0\n").unwrap();
    assert_eq!(
        counts,
        AheadBehind {
            ahead: 3,
            behind: 0
        }
    );
    assert!(!counts.is_diverged());
}

#[test]
fn both_sides_ahead_is_diverged() {
    assert!(parse_counts("2\t5\n").unwrap().is_diverged());
}

#[test]
fn rejects_other_output() {
    assert!(parse_counts("").is_err());
    assert!(parse_counts("x\ty").is_err());
}
