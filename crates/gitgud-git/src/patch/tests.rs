use super::*;

fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

fn change(
    original_start: usize,
    original_end: usize,
    modified_start: usize,
    modified_end: usize,
) -> LineChange {
    LineChange {
        original_start,
        original_end,
        modified_start,
        modified_end,
    }
}

fn header(path: &str) -> String {
    format!("--- a/{path}\n+++ b/{path}\n")
}

const FILE: &str = "src/app/service.ts";

// ORIGINAL (index / HEAD):           MODIFIED (working tree):
//  1  import {A} from './a';          1  import {A} from './a';
//  2  import {B} from './b';          2  import {B} from './b';
//  3                                  3  import {C} from './c';   inserted
//  4  @Injectable()                   4  @Injectable()
//  5  export class MyService {        5  export class MyService {
//  6    private x = 1;                6    private x = 42;        equal-count replacement
//  7    private y = 2;                7    private y = 99;
//  8                                                              deleted
//  9    foo() {                       8    foo() {
// 10      return this.x;              9      return this.x;
// 11    }                            10    }
// 12                                 11
// 13    bar() {                      12    bar() {
// 14      const a = 1;               13      const a = 10;        unequal replacement (2 to 3)
// 15      const b = 2;               14      const b = 20;
//                                    15      const c = 30;
// 16    }                            16    }
// 17  }                              17  }
fn sample(changes: Vec<LineChange>) -> TextDiff {
    TextDiff {
        original: lines(&[
            "import {A} from './a';",
            "import {B} from './b';",
            "",
            "@Injectable()",
            "export class MyService {",
            "  private x = 1;",
            "  private y = 2;",
            "",
            "  foo() {",
            "    return this.x;",
            "  }",
            "",
            "  bar() {",
            "    const a = 1;",
            "    const b = 2;",
            "  }",
            "}",
        ]),
        modified: lines(&[
            "import {A} from './a';",
            "import {B} from './b';",
            "import {C} from './c';",
            "@Injectable()",
            "export class MyService {",
            "  private x = 42;",
            "  private y = 99;",
            "  foo() {",
            "    return this.x;",
            "  }",
            "",
            "  bar() {",
            "    const a = 10;",
            "    const b = 20;",
            "    const c = 30;",
            "  }",
            "}",
        ]),
        changes,
    }
}

// Inserted after original line 2.
const INSERT: LineChange = LineChange {
    original_start: 2,
    original_end: 0,
    modified_start: 3,
    modified_end: 3,
};
const EQUAL: LineChange = LineChange {
    original_start: 6,
    original_end: 7,
    modified_start: 6,
    modified_end: 7,
};
// Deleted after modified line 7.
const DELETE: LineChange = LineChange {
    original_start: 8,
    original_end: 8,
    modified_start: 7,
    modified_end: 0,
};
const UNEQUAL: LineChange = LineChange {
    original_start: 14,
    original_end: 15,
    modified_start: 13,
    modified_end: 15,
};

fn all_changes() -> TextDiff {
    sample(vec![INSERT, EQUAL, DELETE, UNEQUAL])
}

fn stage(changes: &[LineChange], start: usize, end: usize) -> Option<String> {
    staging_patch(&sample(changes.to_vec()), FILE, start, end)
}

fn revert(changes: &[LineChange], start: usize, end: usize, in_original: bool) -> Option<String> {
    reverting_patch(&sample(changes.to_vec()), FILE, start, end, in_original)
}

fn expected(hunks: &str) -> Option<String> {
    Some(header(FILE) + hunks)
}

const X_PAIR: &str = "@@ -6 +6 @@\n-  private x = 1;\n+  private x = 42;\n";
const Y_PAIR: &str = "@@ -7 +7 @@\n-  private y = 2;\n+  private y = 99;\n";
const INSERTED_C: &str = "@@ -2,0 +3 @@\n+import {C} from './c';\n";
const DELETED_BLANK: &str = "@@ -8 +7,0 @@\n-\n";
const WHOLE_UNEQUAL: &str = "@@ -14,2 +13,3 @@\n-    const a = 1;\n-    const b = 2;\n+    const a = 10;\n+    const b = 20;\n+    const c = 30;\n";

// Staging, the selection in modified lines.

#[test]
fn stages_an_inserted_line() {
    assert_eq!(stage(&[INSERT], 3, 3), expected(INSERTED_C));
}

#[test]
fn stages_one_line_pair_of_an_equal_count_replacement() {
    assert_eq!(stage(&[EQUAL], 6, 6), expected(X_PAIR));
    assert_eq!(stage(&[EQUAL], 7, 7), expected(Y_PAIR));
}

#[test]
fn stages_each_selected_line_pair_as_its_own_hunk() {
    assert_eq!(
        stage(&[EQUAL], 6, 7),
        expected(&format!("{X_PAIR}{Y_PAIR}"))
    );
}

#[test]
fn has_nothing_to_stage_from_a_pure_deletion() {
    assert_eq!(stage(&[DELETE], 6, 9), None);
}

#[test]
fn stages_the_selected_lines_of_an_unequal_replacement_with_all_its_removed_lines() {
    assert_eq!(
        stage(&[UNEQUAL], 13, 13),
        expected("@@ -14,2 +13 @@\n-    const a = 1;\n-    const b = 2;\n+    const a = 10;\n")
    );
    assert_eq!(
        stage(&[UNEQUAL], 13, 14),
        expected(
            "@@ -14,2 +13,2 @@\n-    const a = 1;\n-    const b = 2;\n+    const a = 10;\n+    const b = 20;\n"
        )
    );
    assert_eq!(stage(&[UNEQUAL], 13, 15), expected(WHOLE_UNEQUAL));
}

#[test]
fn starts_the_hunk_where_the_change_does_when_its_first_line_is_not_selected() {
    assert_eq!(
        stage(&[UNEQUAL], 14, 15),
        expected(
            "@@ -14,2 +13,2 @@\n-    const a = 1;\n-    const b = 2;\n+    const b = 20;\n+    const c = 30;\n"
        )
    );
}

#[test]
fn stages_several_changes_in_one_patch() {
    let patch = staging_patch(&all_changes(), FILE, 3, 7).unwrap();
    assert!(patch.contains(INSERTED_C));
    assert!(patch.contains(X_PAIR));
    assert!(patch.contains(Y_PAIR));
}

// Unstaging and discarding, the selection in original lines unless said otherwise.

#[test]
fn reverts_an_inserted_line_selected_on_the_modified_side() {
    assert_eq!(revert(&[INSERT], 3, 3, false), expected(INSERTED_C));
    assert_eq!(revert(&[INSERT], 1, 2, false), None);
}

#[test]
fn reverts_a_deleted_line() {
    assert_eq!(revert(&[DELETE], 8, 8, true), expected(DELETED_BLANK));
    assert_eq!(revert(&[DELETE], 5, 7, true), None);
}

#[test]
fn reverts_a_whole_deletion_selected_on_the_modified_side_below_it() {
    assert_eq!(revert(&[DELETE], 8, 8, false), expected(DELETED_BLANK));
    assert_eq!(revert(&[DELETE], 5, 7, false), None);
}

#[test]
fn reverts_line_pairs_of_an_equal_count_replacement() {
    assert_eq!(revert(&[EQUAL], 6, 6, true), expected(X_PAIR));
    assert_eq!(
        revert(&[EQUAL], 6, 7, true),
        expected(&format!("{X_PAIR}{Y_PAIR}"))
    );
}

#[test]
fn reverts_a_whole_unequal_replacement() {
    assert_eq!(revert(&[UNEQUAL], 14, 15, true), expected(WHOLE_UNEQUAL));
}

// Edge cases.

#[test]
fn has_no_patch_without_changes() {
    assert_eq!(stage(&[], 1, 1), None);
}

#[test]
fn has_no_patch_when_no_change_is_selected() {
    assert_eq!(staging_patch(&all_changes(), FILE, 1, 2), None);
}

#[test]
fn names_the_file_in_the_header() {
    let patch = staging_patch(&sample(vec![INSERT]), "deep/path/file.ts", 3, 3).unwrap();
    assert!(patch.starts_with("--- a/deep/path/file.ts\n+++ b/deep/path/file.ts\n"));
}

#[test]
fn keeps_carriage_returns() {
    let diff = TextDiff {
        original: lines(&["line\rend"]),
        modified: lines(&["line\rend2"]),
        changes: vec![change(1, 1, 1, 1)],
    };
    assert!(
        staging_patch(&diff, FILE, 1, 1)
            .unwrap()
            .contains("-line\rend\n+line\rend2\n")
    );
}

#[test]
fn inserts_at_the_top_of_the_file_after_line_0() {
    let diff = TextDiff {
        original: Vec::new(),
        modified: lines(&["first"]),
        changes: vec![change(0, 0, 1, 1)],
    };
    assert!(
        staging_patch(&diff, FILE, 1, 1)
            .unwrap()
            .contains("@@ -0,0 +1 @@\n+first\n")
    );
}

// Whole changes.

#[test]
fn builds_a_patch_of_whole_changes() {
    assert_eq!(
        changes_patch(&all_changes(), FILE, &[0, 2, 3]),
        expected(&format!("{INSERTED_C}{DELETED_BLANK}{WHOLE_UNEQUAL}"))
    );
    assert_eq!(
        changes_patch(&all_changes(), FILE, &[1]),
        expected(
            "@@ -6,2 +6,2 @@\n-  private x = 1;\n-  private y = 2;\n+  private x = 42;\n+  private y = 99;\n"
        )
    );
    assert_eq!(changes_patch(&all_changes(), FILE, &[9]), None);
}

#[test]
fn apply_args_follow_the_action() {
    assert_eq!(
        apply_args("p", PatchAction::Stage),
        [
            "apply",
            "--cached",
            "--unidiff-zero",
            "--allow-overlap",
            "p"
        ]
    );
    assert_eq!(
        apply_args("p", PatchAction::Unstage),
        [
            "apply",
            "--cached",
            "-R",
            "--unidiff-zero",
            "--allow-overlap",
            "p"
        ]
    );
    assert_eq!(
        apply_args("p", PatchAction::Discard),
        ["apply", "-R", "--unidiff-zero", "--allow-overlap", "p"]
    );
}

// Applied by git.

// a b c d e  became  a X b C e f.
fn git_diff() -> TextDiff {
    TextDiff {
        original: lines(&["a", "b", "c", "d", "e"]),
        modified: lines(&["a", "X", "b", "C", "e", "f"]),
        changes: vec![change(1, 0, 2, 2), change(3, 4, 4, 4), change(5, 0, 6, 6)],
    }
}

fn file_text(lines: &[&str]) -> String {
    lines.join("\n") + "\n"
}

fn git_repo() -> (tempfile::TempDir, Git) {
    let dir = tempfile::tempdir().unwrap();
    let git = Git::new(dir.path());
    git.run(&["init", "-q"]).unwrap();
    let file = dir.path().join("file.txt");
    std::fs::write(&file, file_text(&["a", "b", "c", "d", "e"])).unwrap();
    git.run(&["add", "file.txt"]).unwrap();
    std::fs::write(&file, file_text(&["a", "X", "b", "C", "e", "f"])).unwrap();
    (dir, git)
}

fn index_file(git: &Git) -> String {
    git.run(&["show", ":file.txt"]).unwrap()
}

fn working_tree_file(git: &Git) -> String {
    std::fs::read_to_string(git.cwd().join("file.txt")).unwrap()
}

#[test]
fn stages_and_unstages_whole_changes_with_git() {
    let (_dir, git) = git_repo();
    let patch = changes_patch(&git_diff(), "file.txt", &[0, 1, 2]).unwrap();

    apply_patch(&git, &patch, PatchAction::Stage).unwrap();
    assert_eq!(index_file(&git), file_text(&["a", "X", "b", "C", "e", "f"]));

    apply_patch(&git, &patch, PatchAction::Unstage).unwrap();
    assert_eq!(index_file(&git), file_text(&["a", "b", "c", "d", "e"]));
}

#[test]
fn discards_and_stages_some_lines_with_git() {
    let (_dir, git) = git_repo();

    let last_line = changes_patch(&git_diff(), "file.txt", &[2]).unwrap();
    apply_patch(&git, &last_line, PatchAction::Discard).unwrap();
    assert_eq!(
        working_tree_file(&git),
        file_text(&["a", "X", "b", "C", "e"])
    );

    let inserted = staging_patch(&git_diff(), "file.txt", 2, 2).unwrap();
    apply_patch(&git, &inserted, PatchAction::Stage).unwrap();
    assert_eq!(index_file(&git), file_text(&["a", "X", "b", "c", "d", "e"]));
}
