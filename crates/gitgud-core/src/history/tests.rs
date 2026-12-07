use super::*;
use gitgud_git::test_repo::TestRepo;

#[test]
fn keeps_the_newest_records_first() {
    let history = CommandHistory::default();
    for index in 0..MAX_RECORDS + 2 {
        history.record(&[index.to_string()], Path::new("/repo"), true);
    }
    let records = history.records();
    assert_eq!(records.len(), MAX_RECORDS);
    assert_eq!(records[0].args, [(MAX_RECORDS + 1).to_string()]);
    assert_eq!(records.last().unwrap().args, ["2"]);
}

#[test]
fn records_actions_and_whether_they_succeeded() {
    let repo = TestRepo::new();
    let history = CommandHistory::default();
    git_action(&repo.git(), &history, &["branch", "feature"]).unwrap();
    assert!(git_action(&repo.git(), &history, &["branch", "feature"]).is_err());

    let records = history.records();
    assert_eq!(records.len(), 2);
    assert!(!records[0].success);
    assert!(records[1].success);
    assert_eq!(records[1].args, ["branch", "feature"]);
    assert_eq!(records[1].cwd, repo.path);
}

#[test]
fn journals_actions_the_reflog_of_head_misses() {
    let repo = TestRepo::new();
    git_action(
        &repo.git(),
        &CommandHistory::default(),
        &["branch", "feature"],
    )
    .unwrap();
    let subject = repo.run(&["reflog", "-1", "--format=%gs"]);
    assert!(subject.starts_with("gitgud did: "), "{subject}");
}
