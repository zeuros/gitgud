//! Shift+F10 on the focused log opens the selected commit's menu under its row, as a right click on it would.

use egui::{Id, Key, KeyboardShortcut, Modifiers, Popup, Pos2, Response, Ui};

const OPEN_MENU: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F10);

fn request_id() -> Id {
    Id::unique("log-keyboard-menu-request")
}

fn position_id(response: &Response) -> Id {
    response.id.with("keyboard menu position")
}

/// After the rows: on Shift+F10, asks the selected row to open its menu when drawn next frame. A request the row
/// didn't take, scrolled out of view, is dropped.
pub fn request_on_shortcut(ui: &Ui, log_has_focus: bool) {
    ui.data_mut(|data| data.remove::<bool>(request_id()));
    if log_has_focus && ui.input_mut(|input| input.consume_shortcut(&OPEN_MENU)) {
        ui.data_mut(|data| data.insert_temp(request_id(), true));
        ui.ctx().request_repaint();
    }
}

/// Opens the menu of the row `response`, the selected one, when Shift+F10 asked; whether it did.
pub fn open_if_requested(ui: &Ui, response: &Response) -> bool {
    let requested = ui.data_mut(|data| data.remove_temp::<bool>(request_id()));
    if requested != Some(true) {
        return false;
    }
    let position = response.rect.left_bottom();
    ui.data_mut(|data| data.insert_temp(position_id(response), position));
    Popup::open_id(ui.ctx(), Popup::default_response_id(response));
    true
}

/// The row's context menu: at the pointer on a right click, under the row once opened from the keyboard.
pub fn context_menu<'a>(response: &'a Response) -> Popup<'a> {
    let popup = Popup::context_menu(response);
    if response.secondary_clicked() {
        response
            .ctx
            .data_mut(|data| data.remove::<Pos2>(position_id(response)));
        return popup;
    }
    match response
        .ctx
        .data(|data| data.get_temp::<Pos2>(position_id(response)))
    {
        Some(position) => popup.at_position(position),
        None => popup,
    }
}
