use super::*;
use crate::test_repo::TestRepo;

// `git diff <older> <newer> --raw --numstat -z` output for one modified file.
const RANGE_OUTPUT: &str = ":100644 100644 aaaaaaa bbbbbbb M\0src/a.ts\x0036\t1\tsrc/a.ts\0";

fn paths_and_statuses(change_set: &ChangeSet) -> Vec<(&str, &FileStatus)> {
    change_set
        .files
        .iter()
        .map(|file| (file.path.as_str(), &file.status))
        .collect()
}

#[test]
fn diffs_a_range_against_the_older_commit_not_the_newer_commits_parent() {
    let change_set = parse_changed_files(RANGE_OUTPUT, &["older", "newer"]);
    assert_eq!(change_set.files.len(), 1);
    assert_eq!(change_set.files[0].before_revision(), "older");
    assert_eq!(change_set.files[0].commitish, "newer");
    assert_eq!((change_set.lines_added, change_set.lines_deleted), (36, 1));
}

#[test]
fn diffs_a_single_commit_against_its_parent() {
    let change_set = parse_changed_files(RANGE_OUTPUT, &["sha"]);
    assert_eq!(change_set.files[0].before_revision(), "sha^");
    assert_eq!(change_set.files[0].commitish, "sha");
}

#[test]
fn reads_renames_copies_and_binary_files_summing_the_numstat_line_counts() {
    let output = [
        ":100644 100644 a b R090",
        "old/r.ts",
        "new/r.ts",
        ":100644 100644 a b M",
        "img.png",
        ":100644 100644 a b C075",
        "c.ts",
        "c2.ts",
        "2\t3\t",
        "old/r.ts",
        "new/r.ts",
        "-\t-\timg.png",
        "4\t0\t",
        "c.ts",
        "c2.ts",
        "",
    ]
    .join("\0");

    let change_set = parse_changed_files(&output, &["sha"]);

    assert_eq!(
        paths_and_statuses(&change_set),
        vec![
            (
                "new/r.ts",
                &FileStatus::Renamed {
                    old_path: "old/r.ts".into()
                }
            ),
            ("img.png", &FileStatus::Modified),
            (
                "c2.ts",
                &FileStatus::Copied {
                    old_path: "c.ts".into()
                }
            ),
        ]
    );
    assert_eq!((change_set.lines_added, change_set.lines_deleted), (6, 3));
}

#[test]
fn reads_combined_diffs_the_path_inline_or_on_the_next_line() {
    let output = [
        "::100644 100644 100644 a b c MM",
        "p1",
        "::100644 100644 100644 a b c AD\tp2",
        "",
    ]
    .join("\0");
    let change_set = parse_changed_files(&output, &["a", "b", "c"]);
    assert_eq!(
        paths_and_statuses(&change_set),
        vec![("p1", &FileStatus::Modified), ("p2", &FileStatus::Deleted)]
    );
}

#[test]
fn maps_git_statuses() {
    assert_eq!(map_status("A", None), FileStatus::New);
    assert_eq!(map_status(" D ", None), FileStatus::Deleted);
    assert_eq!(map_status("R", None), FileStatus::Modified);
    assert_eq!(
        map_status("R100", Some("old")),
        FileStatus::Renamed {
            old_path: "old".into()
        }
    );
    assert_eq!(
        map_status("C", Some("old")),
        FileStatus::Copied {
            old_path: "old".into()
        }
    );
    assert_eq!(map_status("T", None), FileStatus::Modified);
}

#[test]
fn merges_change_sets() {
    let file = |path: &str, status: FileStatus, sha: &str| CommittedFileChange {
        path: path.into(),
        status,
        commitish: sha.into(),
        base_commitish: None,
    };
    let first = ChangeSet {
        files: vec![
            file("added.txt", FileStatus::New, "1"),
            file("temp.txt", FileStatus::New, "1"),
            file("edited.txt", FileStatus::Modified, "1"),
        ],
        ..ChangeSet::default()
    };
    let second = ChangeSet {
        files: vec![
            file("added.txt", FileStatus::Modified, "2"),
            file("temp.txt", FileStatus::Deleted, "2"),
            file("edited.txt", FileStatus::Deleted, "2"),
        ],
        ..ChangeSet::default()
    };

    let merged = merge_change_sets(vec![first, second]);

    assert_eq!(
        merged.files,
        vec![
            file("added.txt", FileStatus::New, "1"),
            file("edited.txt", FileStatus::Deleted, "2")
        ]
    );
}

#[test]
fn reads_the_files_of_commits_ranges_and_stashes() {
    let repo = TestRepo::empty();
    repo.write("a.txt", "one\ntwo\nthree\nfour\nfive\n");
    repo.write("b.txt", "b\n");
    let first_sha = repo.commit_all_at("First", "1700000000 +0000");
    repo.run(&["mv", "a.txt", "renamed.txt"]);
    repo.write("b.txt", "b\nmore\n");
    let second_sha = repo.commit_all_at("Second", "1700000100 +0000");
    repo.write("c.txt", "c\n");
    let third_sha = repo.commit_all_at("Third", "1700000200 +0000");

    let second = commit_files(&repo.git(), &second_sha).unwrap();
    assert_eq!(
        paths_and_statuses(&second),
        vec![
            ("b.txt", &FileStatus::Modified),
            (
                "renamed.txt",
                &FileStatus::Renamed {
                    old_path: "a.txt".into()
                }
            ),
        ]
    );
    assert_eq!((second.lines_added, second.lines_deleted), (1, 0));

    let range = commits_files(&repo.git(), &[&first_sha, &third_sha]).unwrap();
    assert_eq!(range.files.len(), 3);
    assert!(
        range
            .files
            .iter()
            .all(|file| file.before_revision() == first_sha)
    );

    let merged = commits_files(&repo.git(), &[&first_sha, &second_sha, &third_sha]).unwrap();
    assert!(
        merged
            .files
            .iter()
            .any(|file| file.path == "c.txt" && file.status == FileStatus::New)
    );

    let root = commit_files(&repo.git(), &first_sha).unwrap();
    assert_eq!(root.files.len(), 2);
    assert!(root.files.iter().all(|file| file.status == FileStatus::New));

    repo.write("b.txt", "stashed\n");
    repo.run(&["stash", "push", "-q"]);
    let stash_sha = repo.git().run(&["rev-parse", "stash@{0}"]).unwrap();
    let stash = stash_files(&repo.git(), stash_sha.trim()).unwrap();
    assert_eq!(
        paths_and_statuses(&stash),
        vec![("b.txt", &FileStatus::Modified)]
    );
    assert_eq!((stash.lines_added, stash.lines_deleted), (1, 2));
}
