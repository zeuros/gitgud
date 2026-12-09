use super::*;
use gitgud_git::test_repo::TestRepo;

fn strings(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

#[test]
fn reads_conflicted_paths_once_each() {
    assert_eq!(
        parse_merge_tree_conflicts(Some(1), "abc123\nsrc/a.ts\nsrc/a.ts\nb.txt\n"),
        strings(&["src/a.ts", "b.txt"])
    );
}

#[test]
fn reports_nothing_for_a_clean_merge_or_when_git_failed() {
    assert!(parse_merge_tree_conflicts(Some(0), "abc123\n").is_empty());
    assert!(parse_merge_tree_conflicts(Some(129), "").is_empty());
    assert!(parse_merge_tree_conflicts(None, "abc123\na\n").is_empty());
}

#[test]
fn warns_only_when_there_are_conflicts() {
    assert_eq!(conflict_warning("Merge a into b", Some(&[])), None);
    assert_eq!(conflict_warning("Merge a into b", None), None);
    assert_eq!(
        conflict_warning("Merge a into b", Some(&strings(&["x", "y"]))),
        Some(ConflictWarning {
            label: "Merge a into b (2 conflicting files)".into(),
            tooltip: "x\ny".into(),
        })
    );
}

#[test]
fn counts_the_files_past_the_listed_ones() {
    let conflicts: Vec<String> = (0..14).map(|index| index.to_string()).collect();
    let warning = conflict_warning("Rebase", Some(&conflicts)).unwrap();
    assert_eq!(warning.label, "Rebase (14 conflicting files)");
    assert_eq!(warning.tooltip.lines().count(), MAX_LISTED_FILES + 1);
    assert!(warning.tooltip.ends_with("11\n… and 2 more"));
    assert_eq!(
        conflict_warning("Merge", Some(&strings(&["x"])))
            .unwrap()
            .label,
        "Merge (1 conflicting file)"
    );
}

#[test]
fn predicts_a_real_conflict_without_touching_the_repository() {
    let repo = TestRepo::new();
    repo.run(&["branch", "other"]);
    let ours = repo.commit("a", "ours", "ours");
    repo.run(&["checkout", "-q", "other"]);
    let theirs = repo.commit("a", "theirs", "theirs");
    let clean = repo.commit("c", "c", "add c");
    let git = repo.git();

    let mut predictions = ConflictPredictions::default();
    assert_eq!(predictions.conflicts_between(&ours, &theirs), None);
    assert_eq!(
        predictions.predict(&git, &ours, &theirs),
        Some(strings(&["a"]).as_slice())
    );
    assert_eq!(
        predictions.conflicts_between(&ours, &theirs),
        Some(strings(&["a"]).as_slice())
    );
    assert_eq!(predictions.predict(&git, &theirs, &clean), Some(&[][..]));
    assert_eq!(predictions.predict(&git, &ours, &ours), None);
    assert_eq!(repo.head(), clean);
    assert_eq!(repo.run(&["status", "--porcelain"]), "");
}
