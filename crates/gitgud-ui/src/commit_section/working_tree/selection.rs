//! Which working tree files are selected: in one list at a time, with ctrl-click and shift-click.

use std::collections::HashSet;

use egui::Modifiers;

use super::FileList;

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub list: FileList,
    pub paths: Vec<String>,
    /// The file a shift-click extends from: the last one clicked.
    pub anchor: String,
}

impl Selection {
    fn single(list: FileList, path: &str) -> Self {
        Self {
            list,
            paths: vec![path.to_string()],
            anchor: path.to_string(),
        }
    }

    /// The only selected file, the one whose diff is shown.
    pub fn single_path(&self) -> Option<&str> {
        match self.paths.as_slice() {
            [path] => Some(path),
            _ => None,
        }
    }

    /// The selected paths of `list`.
    pub fn paths_in(&self, list: FileList) -> HashSet<&str> {
        if self.list == list {
            self.paths.iter().map(String::as_str).collect()
        } else {
            HashSet::new()
        }
    }
}

/// How a click changes the selection.
#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    /// Selects the file alone; clicking the only selected file unselects it.
    Single,
    /// Ctrl-click adds or removes the file.
    Toggle,
    /// Shift-click selects these files, from the anchor to the clicked one.
    Range(Vec<String>),
}

/// The click `modifiers` make on `clicked`, among the list's `visible_paths` in display order.
pub fn click_kind(
    modifiers: Modifiers,
    selection: Option<&Selection>,
    list: FileList,
    visible_paths: &[&str],
    clicked: &str,
) -> Click {
    if modifiers.shift
        && let Some(selection) = selection.filter(|selection| selection.list == list)
        && let Some(from) = visible_paths
            .iter()
            .position(|path| *path == selection.anchor)
        && let Some(to) = visible_paths.iter().position(|path| *path == clicked)
    {
        let range = &visible_paths[from.min(to)..=from.max(to)];
        return Click::Range(range.iter().map(|path| path.to_string()).collect());
    }
    if modifiers.command {
        Click::Toggle
    } else {
        Click::Single
    }
}

/// The selection after `click` on `path` of `list`.
pub fn clicked(
    selection: Option<&Selection>,
    list: FileList,
    path: &str,
    click: Click,
) -> Option<Selection> {
    let current = selection.filter(|selection| selection.list == list);
    match (click, current) {
        (Click::Single, Some(current)) if current.paths == [path] => None,
        (Click::Toggle, Some(current)) => {
            let mut paths = current.paths.clone();
            match paths.iter().position(|selected| selected == path) {
                Some(position) => {
                    paths.remove(position);
                }
                None => paths.push(path.to_string()),
            }
            (!paths.is_empty()).then(|| Selection {
                list,
                paths,
                anchor: path.to_string(),
            })
        }
        (Click::Range(paths), Some(current)) => Some(Selection {
            list,
            paths,
            anchor: current.anchor.clone(),
        }),
        _ => Some(Selection::single(list, path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(paths: &[&str]) -> Selection {
        Selection {
            list: FileList::Unstaged,
            paths: paths.iter().map(|path| path.to_string()).collect(),
            anchor: paths.last().unwrap().to_string(),
        }
    }

    #[test]
    fn a_click_selects_one_file_and_a_second_click_unselects_it() {
        let first = clicked(None, FileList::Unstaged, "a", Click::Single);
        assert_eq!(first, Some(selection(&["a"])));
        assert_eq!(
            clicked(first.as_ref(), FileList::Unstaged, "a", Click::Single),
            None
        );
        let other = clicked(first.as_ref(), FileList::Unstaged, "b", Click::Single);
        assert_eq!(other, Some(selection(&["b"])));
    }

    #[test]
    fn ctrl_click_adds_and_removes() {
        let one = selection(&["a"]);
        let two = clicked(Some(&one), FileList::Unstaged, "b", Click::Toggle).unwrap();
        assert_eq!(two.paths, ["a", "b"]);
        let back = clicked(Some(&two), FileList::Unstaged, "a", Click::Toggle).unwrap();
        assert_eq!(back.paths, ["b"]);
        assert_eq!(
            clicked(Some(&back), FileList::Unstaged, "b", Click::Toggle),
            None
        );
    }

    #[test]
    fn a_click_in_another_list_starts_over() {
        let unstaged = selection(&["a", "b"]);
        let staged = clicked(Some(&unstaged), FileList::Staged, "c", Click::Toggle).unwrap();
        assert_eq!(
            (staged.list, staged.paths),
            (FileList::Staged, vec!["c".to_string()])
        );
    }

    #[test]
    fn shift_click_selects_from_the_anchor_in_display_order() {
        let visible = ["a", "b", "c", "d"];
        let anchored = selection(&["b"]);
        let shift = Modifiers::SHIFT;
        let click = click_kind(shift, Some(&anchored), FileList::Unstaged, &visible, "d");
        assert_eq!(
            click,
            Click::Range(vec!["b".into(), "c".into(), "d".into()])
        );
        let extended = clicked(Some(&anchored), FileList::Unstaged, "d", click).unwrap();
        assert_eq!((extended.paths.len(), extended.anchor.as_str()), (3, "b"));
        let upwards = click_kind(shift, Some(&anchored), FileList::Unstaged, &visible, "a");
        assert_eq!(upwards, Click::Range(vec!["a".into(), "b".into()]));
    }

    #[test]
    fn shift_without_an_anchor_in_the_list_is_a_plain_click() {
        let click = click_kind(Modifiers::SHIFT, None, FileList::Unstaged, &["a"], "a");
        assert_eq!(click, Click::Single);
        assert_eq!(
            click_kind(Modifiers::COMMAND, None, FileList::Unstaged, &["a"], "a"),
            Click::Toggle
        );
    }
}
