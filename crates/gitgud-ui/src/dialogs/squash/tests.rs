use super::*;

fn commit(summary: &str, body: &str) -> Commit {
    Commit {
        summary: summary.into(),
        body: body.into(),
        ..Default::default()
    }
}

#[test]
fn prefills_the_oldest_summary_then_the_messages_oldest_first() {
    let chain = [
        commit("c", ""),
        commit("b", "b's body"),
        commit("a", "a's body\n"),
    ];

    let (summary, description) = prefilled_message(&chain);

    assert_eq!(summary, "a");
    assert_eq!(description, "a's body\n\nb\n\nb's body\n\nc");
}

#[test]
fn skips_an_empty_oldest_body() {
    let (_, description) = prefilled_message(&[commit("b", ""), commit("a", "")]);
    assert_eq!(description, "b");
}

#[test]
fn joins_summary_and_description() {
    assert_eq!(squash_message(" a ", "body\n"), "a\n\nbody");
    assert_eq!(squash_message("a", ""), "a");
}
