use super::*;

#[test]
fn a_remote_name_is_one_new_word() {
    assert_eq!(remote_name_error("upstream", &["origin"]), None);
    assert!(remote_name_error("my fork", &[]).is_some());
    assert!(remote_name_error("origin", &["origin"]).is_some());
}
