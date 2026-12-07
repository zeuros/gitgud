use super::*;

#[test]
fn toasts_expire_after_their_lifetime() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::info("fetched"));
    toasts.advance(LIFETIME_SECONDS - 1.0);
    assert_eq!(toasts.toasts.len(), 1);
    toasts.advance(1.0);
    assert!(toasts.toasts.is_empty());
}

#[test]
fn sticky_toasts_stay() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::warning("watch limit reached").sticky());
    toasts.advance(LIFETIME_SECONDS * 10.0);
    assert_eq!(toasts.toasts.len(), 1);
}

#[test]
fn pushing_a_shown_toast_restarts_its_timeout() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::error("git push failed").with_detail("rejected"));
    toasts.advance(LIFETIME_SECONDS - 1.0);
    toasts.push(Toast::error("git push failed").with_detail("rejected"));
    toasts.advance(LIFETIME_SECONDS - 1.0);
    assert_eq!(toasts.toasts.len(), 1);
}

#[test]
fn closing_removes_only_that_toast() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::info("one"));
    toasts.push(Toast::info("two"));
    let first_id = toasts.toasts[0].id;
    toasts.close(first_id);
    let summaries: Vec<&str> = toasts
        .toasts
        .iter()
        .map(|shown| shown.toast.summary.as_str())
        .collect();
    assert_eq!(summaries, ["two"]);
}
