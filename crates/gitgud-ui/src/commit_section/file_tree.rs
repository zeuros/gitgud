//! Changed files grouped under folders, single-child folder chains compacted (`src/app/lib`).

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

/// One visible row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeRow {
    /// `folder_path` is the compacted folder's whole path, the key of `collapsed_folder_paths`.
    Folder {
        label: String,
        folder_path: String,
        depth: usize,
        is_collapsed: bool,
        /// The files under the folder, collapsed ones too: positions in `Tree::file_order`.
        files_under: Range<usize>,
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

/// The rows to draw, and every file in tree order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub rows: Vec<TreeRow>,
    /// The file indexes in tree order, the files of collapsed folders included.
    pub file_order: Vec<usize>,
}

/// Folders first, then files, both by name; the content of a collapsed folder is left out of the rows.
pub fn tree(paths: &[&str], collapsed_folder_paths: &HashSet<String>) -> Tree {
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
    let mut tree = Tree::default();
    flatten(&root, "", 0, collapsed_folder_paths, true, &mut tree);
    tree
}

/// A list's collapsed folders and its tree, built again only when they or the list's paths change.
#[derive(Default)]
pub struct TreeState {
    collapsed_folder_paths: HashSet<String>,
    built: Option<(Vec<String>, Tree)>,
}

impl TreeState {
    /// Collapses an expanded folder, expands a collapsed one.
    pub fn toggle(&mut self, folder_path: &str) {
        if !self.collapsed_folder_paths.remove(folder_path) {
            self.collapsed_folder_paths.insert(folder_path.to_string());
        }
        self.built = None;
    }

    pub fn tree(&mut self, paths: &[&str]) -> &Tree {
        let is_current = self.built.as_ref().is_some_and(|(built_paths, _)| {
            built_paths
                .iter()
                .map(String::as_str)
                .eq(paths.iter().copied())
        });
        if !is_current {
            let built_paths = paths.iter().map(|path| path.to_string()).collect();
            self.built = Some((built_paths, tree(paths, &self.collapsed_folder_paths)));
        }
        &self.built.as_ref().expect("built above").1
    }
}

fn flatten(
    node: &Node,
    parent_path: &str,
    depth: usize,
    collapsed_folder_paths: &HashSet<String>,
    is_shown: bool,
    tree: &mut Tree,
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
        let row_position = tree.rows.len();
        let first_file = tree.file_order.len();
        if is_shown {
            tree.rows.push(TreeRow::Folder {
                label,
                folder_path: folder_path.clone(),
                depth,
                is_collapsed,
                files_under: first_file..first_file,
            });
        }
        flatten(
            folder,
            &folder_path,
            depth + 1,
            collapsed_folder_paths,
            is_shown && !is_collapsed,
            tree,
        );
        if let Some(TreeRow::Folder { files_under, .. }) = tree.rows.get_mut(row_position)
            && is_shown
        {
            files_under.end = tree.file_order.len();
        }
    }
    let mut files: Vec<&(String, usize)> = node.files.iter().collect();
    files.sort();
    for (name, file_index) in files {
        tree.file_order.push(*file_index);
        if is_shown {
            tree.rows.push(TreeRow::File {
                name: name.clone(),
                file_index: *file_index,
                depth,
            });
        }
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
