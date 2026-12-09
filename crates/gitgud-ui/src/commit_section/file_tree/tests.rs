use super::*;

fn rows(paths: &[&str], collapsed_folder_paths: &HashSet<String>) -> Vec<TreeRow> {
    tree(paths, collapsed_folder_paths).rows
}

fn folder(label: &str, depth: usize, is_collapsed: bool, files_under: Range<usize>) -> TreeRow {
    TreeRow::Folder {
        label: label.to_string(),
        folder_path: label.to_string(),
        depth,
        is_collapsed,
        files_under,
    }
}

fn file(name: &str, file_index: usize, depth: usize) -> TreeRow {
    TreeRow::File {
        name: name.to_string(),
        file_index,
        depth,
    }
}

#[test]
fn compacts_single_child_folder_chains() {
    let built = rows(&["src/app/lib/a.ts"], &HashSet::new());
    assert_eq!(
        built,
        [folder("src/app/lib", 0, false, 0..1), file("a.ts", 0, 1)]
    );
}

#[test]
fn stops_compacting_where_a_folder_branches_or_holds_files() {
    let built = rows(
        &["src/app/lib/a.ts", "src/app/b.ts", "src/main/c.ts"],
        &HashSet::new(),
    );
    let labels: Vec<String> = built
        .iter()
        .map(|row| match row {
            TreeRow::Folder { label, depth, .. } => format!("{depth}:{label}/"),
            TreeRow::File { name, depth, .. } => format!("{depth}:{name}"),
        })
        .collect();
    assert_eq!(
        labels,
        [
            "0:src/", "1:app/", "2:lib/", "3:a.ts", "2:b.ts", "1:main/", "2:c.ts"
        ]
    );
}

#[test]
fn lists_folders_before_files_sorted_by_name() {
    let built = rows(
        &["z.rs", "b/x.rs", "a.rs", "a/x.rs", "a/y.rs"],
        &HashSet::new(),
    );
    assert_eq!(
        built,
        [
            folder("a", 0, false, 0..2),
            file("x.rs", 3, 1),
            file("y.rs", 4, 1),
            folder("b", 0, false, 2..3),
            file("x.rs", 1, 1),
            file("a.rs", 2, 0),
            file("z.rs", 0, 0),
        ]
    );
}

#[test]
fn hides_the_content_of_collapsed_folders() {
    let collapsed = HashSet::from(["src/app".to_string()]);
    let built = rows(&["src/app/a.ts", "src/app/b.ts", "README.md"], &collapsed);
    assert_eq!(
        built,
        [folder("src/app", 0, true, 0..2), file("README.md", 2, 0)]
    );
}

#[test]
fn a_folder_holds_the_files_of_its_subfolders_collapsed_or_not() {
    let collapsed = HashSet::from(["src/b".to_string()]);
    let built = tree(
        &["src/a/x.rs", "src/b/y.rs", "src/z.rs", "top.rs"],
        &collapsed,
    );
    assert_eq!(built.file_order, [0, 1, 2, 3]);
    let ranges: Vec<(String, Range<usize>)> = built
        .rows
        .iter()
        .filter_map(|row| match row {
            TreeRow::Folder {
                folder_path,
                files_under,
                ..
            } => Some((folder_path.clone(), files_under.clone())),
            TreeRow::File { .. } => None,
        })
        .collect();
    assert_eq!(
        ranges,
        [
            ("src".to_string(), 0..3),
            ("src/a".to_string(), 0..1),
            ("src/b".to_string(), 1..2),
        ]
    );
}

#[test]
fn the_tree_is_built_again_when_the_paths_or_a_folder_change() {
    let mut state = TreeState::default();
    assert_eq!(state.tree(&["src/a.rs"]).rows.len(), 2);
    state.toggle("src");
    assert_eq!(
        state.tree(&["src/a.rs"]).rows,
        [folder("src", 0, true, 0..1)]
    );
    state.toggle("src");
    assert_eq!(state.tree(&["src/a.rs", "b.rs"]).rows.len(), 3);
}
