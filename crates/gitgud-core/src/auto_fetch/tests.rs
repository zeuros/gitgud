use super::*;

const INTERVAL: Duration = Duration::from_secs(300);

#[test]
fn never_fetched_is_due_now() {
    assert_eq!(
        time_until_next_fetch(None, SystemTime::now(), INTERVAL),
        Duration::ZERO
    );
}

#[test]
fn waits_for_the_rest_of_the_interval() {
    let now = SystemTime::now();
    let last = now - Duration::from_secs(100);
    assert_eq!(
        time_until_next_fetch(Some(last), now, INTERVAL),
        Duration::from_secs(200)
    );
}

#[test]
fn overdue_is_due_now() {
    let now = SystemTime::now();
    let last = now - Duration::from_secs(900);
    assert_eq!(
        time_until_next_fetch(Some(last), now, INTERVAL),
        Duration::ZERO
    );
}

#[test]
fn a_fetch_in_the_future_waits_a_whole_interval() {
    let now = SystemTime::now();
    let last = now + Duration::from_secs(60);
    assert_eq!(time_until_next_fetch(Some(last), now, INTERVAL), INTERVAL);
}

#[test]
fn tells_each_repository_once() {
    let mut reminders = SignInReminders::default();
    assert!(reminders.should_tell(Path::new("/a")));
    assert!(!reminders.should_tell(Path::new("/a")));
    assert!(reminders.should_tell(Path::new("/b")));
}
