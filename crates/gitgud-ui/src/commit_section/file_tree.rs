//! Changed files grouped under folders, single-child folder chains compacted (`src/app/lib`).

use std::collections::{BTreeMap, HashSet};

/// One visible row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeRow {
    /// `folder_path` is the compacted folder's whole path, the key of `collapsed_folder_paths`.
    Folder {
        label: String,
        folder_path: String,
        depth: usize,
        is_collapsed: bool,
    },
    /// `file_index` is the file's position in the paths the tree was built from.
    File {
        name: String,
        file_index: usize,
        depth: usize,
    },
}

#[derive(Default)]
struct Node {
    folders: BTreeMap<String, Node>,
    files: Vec<(String, usize)>,
}

/// The rows to draw: folders first, then files, both by name; the content of a collapsed folder is left out.
pub fn rows(paths: &[&str], collapsed_folder_paths: &HashSet<String>) -> Vec<TreeRow> {
    let mut root = Node::default();
    for (file_index, path) in paths.iter().enumerate() {
        let mut node = &mut root;
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_some() {
                node = node.folders.entry(part.to_string()).or_default();
            } else {
                node.files.push((part.to_string(), file_index));
            }
        }
    }
    let mut rows = Vec::new();
    flatten(&root, "", 0, collapsed_folder_paths, &mut rows);
    rows
}

fn flatten(
    node: &Node,
    parent_path: &str,
    depth: usize,
    collapsed_folder_paths: &HashSet<String>,
    rows: &mut Vec<TreeRow>,
) {
    for (name, child) in &node.folders {
        let mut label = name.clone();
        let mut folder_path = join(parent_path, name);
        let mut folder = child;
        while folder.files.is_empty() && folder.folders.len() == 1 {
            let (only_name, only_child) = folder.folders.iter().next().expect("one folder");
            label = join(&label, only_name);
            folder_path = join(&folder_path, only_name);
            folder = only_child;
        }
        let is_collapsed = collapsed_folder_paths.contains(&folder_path);
        rows.push(TreeRow::Folder {
            label,
            folder_path: folder_path.clone(),
            depth,
            is_collapsed,
        });
        if !is_collapsed {
            flatten(
                folder,
                &folder_path,
                depth + 1,
                collapsed_folder_paths,
                rows,
            );
        }
    }
    let mut files: Vec<&(String, usize)> = node.files.iter().collect();
    files.sort();
    for (name, file_index) in files {
        rows.push(TreeRow::File {
            name: name.clone(),
            file_index: *file_index,
            depth,
        });
    }
}

fn join(parent_path: &str, name: &str) -> String {
    if parent_path.is_empty() {
        name.to_string()
    } else {
        format!("{parent_path}/{name}")
    }
}

#[cfg(test)]
mod tests;
