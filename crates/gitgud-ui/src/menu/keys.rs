//! A menu's keys: the items' shortcuts, run without opening the menu, and the underlined letters typed in an open one.

use std::collections::HashMap;

use egui::containers::menu::{MenuState, SubMenu};
use egui::{Event, Id, Key, KeyboardShortcut, Modifiers, Ui, UiBuilder};

pub const COPY: KeyboardShortcut = command(Key::C);
pub const COPY_FULL_PATH: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::C);
pub const RENAME: KeyboardShortcut = letter(Key::F2);

/// A key pressed alone.
pub const fn letter(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::NONE, key)
}

const fn command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, key)
}

const SHORTCUT_PASS_ID: &str = "menu-shortcut-pass";
const MNEMONICS_ID: &str = "menu-mnemonics";

/// Keys that move in lists rather than run an item.
const NAVIGATION_KEYS: [Key; 12] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Home,
    Key::End,
    Key::PageUp,
    Key::PageDown,
    Key::Enter,
    Key::Space,
    Key::Tab,
    Key::Escape,
];

/// The letter typed in an open menu to run an item, and where it is in the label, if it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mnemonic {
    pub letter: char,
    pub char_index: Option<usize>,
}

/// Runs the item of the menu drawn by `contents` whose shortcut was pressed, without showing the menu.
pub fn run_shortcuts(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    if !is_shortcut_pressed(ui) {
        return;
    }
    let mut hidden = ui.new_child(
        UiBuilder::new()
            .id_salt(SHORTCUT_PASS_ID)
            .invisible()
            .closable(),
    );
    let pass_id = Id::unique(SHORTCUT_PASS_ID);
    ui.data_mut(|data| data.insert_temp(pass_id, true));
    contents(&mut hidden);
    ui.data_mut(|data| data.remove::<bool>(pass_id));
}

/// Whether the menu is drawn to find the item of a pressed shortcut rather than shown.
pub fn is_shortcut_pass(ui: &Ui) -> bool {
    ui.data(|data| data.get_temp(Id::unique(SHORTCUT_PASS_ID)))
        .unwrap_or(false)
}

fn is_shortcut_pressed(ui: &Ui) -> bool {
    let ctx = ui.ctx();
    let is_free = ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        && !ctx.egui_wants_keyboard_input()
        && !egui::Popup::is_any_open(ctx);
    is_free
        && ui.input(|input| {
            input.events.iter().any(|event| match event {
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    ..
                } => !NAVIGATION_KEYS.contains(key),
                Event::Copy => true,
                _ => false,
            })
        })
}

/// Removes the press of `shortcut` from this frame's events; whether it was pressed. Ctrl+C comes as a copy event.
pub fn take_shortcut(ui: &Ui, shortcut: KeyboardShortcut) -> bool {
    ui.input_mut(|input| {
        let position = input.events.iter().position(|event| match event {
            Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } => *key == shortcut.logical_key && modifiers.matches_exact(shortcut.modifiers),
            Event::Copy => shortcut == COPY,
            _ => false,
        });
        position
            .map(|position| input.events.remove(position))
            .is_some()
    })
}

/// The lowercase letter a shortcut without modifiers types, which its item keeps as its mnemonic.
pub fn shortcut_letter(shortcut: Option<KeyboardShortcut>) -> Option<char> {
    let shortcut = shortcut.filter(|shortcut| shortcut.modifiers.is_none())?;
    let mut characters = shortcut.logical_key.name().chars();
    let letter = characters.next()?;
    characters
        .next()
        .is_none()
        .then(|| letter.to_ascii_lowercase())
}

/// Gives each item a distinct letter: its shortcut's, else the first of its label's letters not taken by an item above,
/// the words' first letters first. `items` are the shown, enabled items' labels and shortcut letters.
pub fn assign_mnemonics(items: &[(String, Option<char>)]) -> Vec<Option<Mnemonic>> {
    let mut taken: Vec<char> = items.iter().filter_map(|(_, letter)| *letter).collect();
    items
        .iter()
        .map(|(label, reserved)| {
            let candidates = candidates(label);
            match reserved {
                Some(letter) => Some(Mnemonic {
                    letter: *letter,
                    char_index: candidates
                        .iter()
                        .find(|(_, candidate)| candidate == letter)
                        .map(|(index, _)| *index),
                }),
                None => {
                    let (index, letter) = candidates
                        .into_iter()
                        .find(|(_, candidate)| !taken.contains(candidate))?;
                    taken.push(letter);
                    Some(Mnemonic {
                        letter,
                        char_index: Some(index),
                    })
                }
            }
        })
        .collect()
}

/// The label's letters and digits as tried: the words' first ones, then the others.
fn candidates(label: &str) -> Vec<(usize, char)> {
    let characters: Vec<char> = label.chars().collect();
    let starts_word = |index: usize| index == 0 || !characters[index - 1].is_alphanumeric();
    let letters = (0..characters.len()).filter(|index| characters[*index].is_alphanumeric());
    let (first, others): (Vec<usize>, Vec<usize>) = letters.partition(|index| starts_word(*index));
    first
        .into_iter()
        .chain(others)
        .flat_map(|index| {
            characters[index]
                .to_lowercase()
                .next()
                .map(|letter| (index, letter))
        })
        .collect()
}

/// The menu's items of the last pass and the letters they got.
#[derive(Clone, Default)]
struct MenuMnemonics {
    pass: u64,
    items: Vec<(String, Option<char>)>,
    mnemonics_by_label: HashMap<String, Mnemonic>,
}

/// The item's mnemonic, from the menu as drawn last pass; records the item for the next.
pub fn mnemonic(ui: &Ui, label: &str, reserved: Option<char>, enabled: bool) -> Option<Mnemonic> {
    let id = Id::unique(MNEMONICS_ID).with(ui.layer_id().id);
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| {
        let menu = data.get_temp_mut_or_default::<MenuMnemonics>(id);
        if menu.pass != pass {
            let items = std::mem::take(&mut menu.items);
            menu.mnemonics_by_label = assign_mnemonics(&items)
                .into_iter()
                .zip(items)
                .filter_map(|(mnemonic, (label, _))| mnemonic.map(|mnemonic| (label, mnemonic)))
                .collect();
            menu.pass = pass;
        }
        if enabled {
            menu.items.push((label.to_string(), reserved));
        }
        menu.mnemonics_by_label.get(label).copied()
    })
}

/// Removes the typing of `letter` from this frame's events, when this menu has no submenu open.
pub fn take_typed_letter(ui: &Ui, letter: char) -> bool {
    let is_deepest = MenuState::from_ui(ui, |state, _| state.open_item.is_none());
    is_deepest
        && ui.input_mut(|input| {
            let modifiers = input.modifiers;
            if modifiers.ctrl || modifiers.alt || modifiers.command || modifiers.mac_cmd {
                return false;
            }
            let position = input.events.iter().position(|event| {
                matches!(event, Event::Text(text) if text.to_lowercase() == letter.to_string())
            });
            position
                .map(|position| input.events.remove(position))
                .is_some()
        })
}

/// Opens the submenu of the row `response`.
pub fn open_submenu(ui: &Ui, response: &egui::Response) {
    MenuState::from_ui(ui, |state, _| {
        state.open_item = Some(SubMenu::id_from_widget_id(response.id));
    });
}

#[cfg(test)]
mod tests;
