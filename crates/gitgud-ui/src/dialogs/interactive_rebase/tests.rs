use super::*;

#[test]
fn moves_an_entry_down_and_up() {
    let mut entries = vec!['a', 'b', 'c', 'd'];
    move_entry(&mut entries, 0, 2);
    assert_eq!(entries, ['b', 'c', 'a', 'd']);
    move_entry(&mut entries, 3, 0);
    assert_eq!(entries, ['d', 'b', 'c', 'a']);
}

#[test]
fn ignores_a_move_out_of_range() {
    let mut entries = vec!['a', 'b'];
    move_entry(&mut entries, 0, 2);
    move_entry(&mut entries, 1, 1);
    assert_eq!(entries, ['a', 'b']);
}

#[test]
fn names_onto_shortly() {
    assert_eq!(onto_label(""), "the root");
    assert_eq!(onto_label("main"), "main");
    assert_eq!(
        onto_label(&"ab12cd".repeat(7)[..40]),
        short(&"ab12cd".repeat(7))
    );
}

#[test]
fn warns_about_left_out_merges() {
    assert!(merges_warning(1).contains("1 merge commit is left out"));
    assert!(merges_warning(2).contains("2 merge commits are left out"));
}
