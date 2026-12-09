use super::*;

#[test]
fn an_item_gets_the_icon_of_its_leading_verb() {
    assert_eq!(
        icon_for("Merge rust into main (3 commits)"),
        fonts::COMPRESS
    );
    assert_eq!(
        icon_for("Interactive rebase from this commit…"),
        fonts::LIST_OL
    );
    assert_eq!(icon_for("Rebase main onto this commit"), fonts::CODE_FORK);
    assert_eq!(icon_for("Create tag here…"), fonts::TAG);
    assert_eq!(icon_for("Create branch here…"), fonts::PLUS);
    assert_eq!(icon_for("Unstage"), fonts::MINUS);
    assert_eq!(icon_for("Move commit up"), fonts::ARROW_UP);
    assert_eq!(icon_for("Something new"), "");
}

#[test]
fn destructive_items_are_red_and_conflicting_ones_warned() {
    assert_eq!(tone_for("Delete main"), Tone::Danger);
    assert_eq!(tone_for("Discard changes…"), Tone::Danger);
    assert_eq!(
        tone_for("Merge a into b (2 conflicting files)"),
        Tone::Warning
    );
    assert_eq!(tone_for("Copy commit sha"), Tone::Normal);
}
