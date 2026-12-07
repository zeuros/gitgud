use super::*;

const MERGE_STYLE: &str = "\
start
<<<<<<< HEAD
ours 1
ours 2
=======
theirs
>>>>>>> feature
end
";

const DIFF3_STYLE: &str = "\
<<<<<<< HEAD
ours
||||||| 1234abc
base
=======
theirs
>>>>>>> feature
";

fn conflicts(regions: &[Region]) -> Vec<&Conflict> {
    regions
        .iter()
        .filter_map(|region| match region {
            Region::Conflict(conflict) => Some(conflict),
            Region::Common(_) => None,
        })
        .collect()
}

#[test]
fn parses_merge_style_conflict() {
    let regions = parse_conflicts(MERGE_STYLE);

    assert_eq!(regions.len(), 3);
    assert_eq!(regions[0], Region::Common("start\n".to_string()));
    assert_eq!(regions[2], Region::Common("end\n".to_string()));
    let conflict = conflicts(&regions)[0];
    assert_eq!(conflict.ours_label, "HEAD");
    assert_eq!(conflict.ours, "ours 1\nours 2\n");
    assert_eq!(conflict.base, None);
    assert_eq!(conflict.theirs_label, "feature");
    assert_eq!(conflict.theirs, "theirs\n");
}

#[test]
fn parses_diff3_base() {
    let regions = parse_conflicts(DIFF3_STYLE);

    let conflict = conflicts(&regions)[0];
    assert_eq!(
        conflict.base,
        Some(("1234abc".to_string(), "base\n".to_string()))
    );
    assert_eq!(conflict.ours, "ours\n");
    assert_eq!(conflict.theirs, "theirs\n");
}

#[test]
fn parses_several_conflicts_and_empty_sides() {
    let text =
        "<<<<<<< HEAD\n=======\nadded\n>>>>>>> b\nmid\n<<<<<<< HEAD\nx\n=======\n>>>>>>> b\n";
    let regions = parse_conflicts(text);

    assert_eq!(conflict_count(&regions), 2);
    let found = conflicts(&regions);
    assert_eq!(found[0].ours, "");
    assert_eq!(found[0].theirs, "added\n");
    assert_eq!(found[1].ours, "x\n");
    assert_eq!(found[1].theirs, "");
}

#[test]
fn keeps_crlf_line_endings() {
    let text = "a\r\n<<<<<<< HEAD\r\nours\r\n=======\r\ntheirs\r\n>>>>>>> b\r\nz\r\n";
    let regions = parse_conflicts(text);

    let conflict = conflicts(&regions)[0];
    assert_eq!(conflict.ours, "ours\r\n");
    assert_eq!(conflict.theirs_label, "b");
    assert_eq!(resolved_text(&regions, &[None]), text);
}

#[test]
fn honors_longer_markers() {
    let text = "<<<<<<<<< HEAD\n======= kept\n=========\nt\n>>>>>>>>> b\n";
    let regions = parse_conflicts(text);

    let conflict = conflicts(&regions)[0];
    assert_eq!(conflict.marker_size, 9);
    assert_eq!(conflict.ours, "======= kept\n");
    assert_eq!(conflict.theirs, "t\n");
}

#[test]
fn keeps_unterminated_markers_as_text() {
    let text = "<<<<<<< HEAD\nours\n=======\ntheirs\n";

    assert_eq!(
        parse_conflicts(text),
        vec![Region::Common(text.to_string())]
    );
}

#[test]
fn ignores_short_markers() {
    let text = "<<<<<< a\n======\n>>>>>> b\n";

    assert_eq!(conflict_count(&parse_conflicts(text)), 0);
}

#[test]
fn handles_missing_final_newline() {
    let text = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> b";
    let regions = parse_conflicts(text);

    assert_eq!(conflict_count(&regions), 1);
    assert_eq!(resolved_text(&regions, &[None]), text);
}

#[test]
fn takes_each_choice() {
    let regions = parse_conflicts(DIFF3_STYLE);
    let conflict = conflicts(&regions)[0];

    assert_eq!(conflict.take(Choice::Ours), "ours\n");
    assert_eq!(conflict.take(Choice::Theirs), "theirs\n");
    assert_eq!(conflict.take(Choice::Base), "base\n");
    assert_eq!(conflict.take(Choice::Both), "ours\ntheirs\n");
}

#[test]
fn both_adds_a_line_break_between_sides() {
    let regions = parse_conflicts("<<<<<<< a\nx\n=======\ny\n>>>>>>> b");
    let conflict = conflicts(&regions)[0];

    assert_eq!(conflict.take(Choice::Both), "x\ny\n");
}

#[test]
fn builds_resolved_text() {
    let regions = parse_conflicts(MERGE_STYLE);

    assert_eq!(
        resolved_text(&regions, &[Some("merged\n".to_string())]),
        "start\nmerged\nend\n"
    );
}

#[test]
fn unresolved_conflicts_keep_their_markers() {
    assert_eq!(
        resolved_text(&parse_conflicts(MERGE_STYLE), &[]),
        MERGE_STYLE
    );
    assert_eq!(
        resolved_text(&parse_conflicts(DIFF3_STYLE), &[]),
        DIFF3_STYLE
    );
}
