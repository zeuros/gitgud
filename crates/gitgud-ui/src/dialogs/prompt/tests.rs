use super::*;

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}

#[test]
fn the_text_replaces_the_placeholder() {
    assert_eq!(
        with_text(&strings(&["branch", "-m", "old", "{}"]), "new"),
        ["branch", "-m", "old", "new"]
    );
    assert_eq!(
        with_text(&strings(&["tag", "{}", "abc"]), "v1"),
        ["tag", "v1", "abc"]
    );
}

#[test]
fn only_ref_names_are_checked() {
    assert!(names_a_ref(&strings(&["branch", "{}", "abc"])));
    assert!(names_a_ref(&strings(&["checkout", "-b", "{}"])));
    assert!(!names_a_ref(&strings(&["tag", "-a", "v1", "-m", "{}"])));
    assert!(!names_a_ref(&strings(&["stash", "push", "-m", "{}"])));
}

#[test]
fn valid_ref_names_pass() {
    for name in ["main", "feature/login", "fix-1.2", "v1.0", "a@b"] {
        assert_eq!(ref_name_error(name), None, "{name}");
    }
}

#[test]
fn invalid_ref_names_are_refused() {
    for name in [
        "@", "-x", "/x", "x/", "a//b", "x.", "x.lock", "a..b", "a@{b", ".x", "a/.b", "a b", "a~b",
        "a^b", "a:b", "a?b", "a*b", "a[b", "a\\b", "a\tb",
    ] {
        assert!(ref_name_error(name).is_some(), "{name}");
    }
}
