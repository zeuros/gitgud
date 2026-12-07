use super::*;

#[test]
fn the_task_is_the_clis_prompt() {
    assert_eq!(task_args("claude", "Fix it"), ["Fix it"]);
    assert_eq!(task_args("gemini", "Fix it"), ["-i", "Fix it"]);
    assert!(task_args("codex", "").is_empty());
}
