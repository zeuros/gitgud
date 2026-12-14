//! The search field over the table, and how its steps move the selection.

use super::*;
use older_matches::{OlderMatches, older_matches_label};

/// The search field over the table, open from Ctrl+F to Esc.
#[derive(Default)]
pub(super) struct SearchBar {
    pub(super) query: String,
    pub(super) search: LogSearch,
    /// The repository, log revision, first commit row and query `search` was made with.
    pub(super) searched_key: Option<(PathBuf, u64, usize, String)>,
    pub(super) focus_requested: bool,
    pub(super) older: OlderMatches,
}

enum SearchStep {
    /// To the next (1) or previous (-1) match.
    Go(isize),
    Close,
}

/// The search field, its match count and arrows, over the table's top right corner.
fn show_search_bar(
    ui: &egui::Ui,
    bar: &mut SearchBar,
    table_rect: Rect,
    field_id: Id,
) -> Option<SearchStep> {
    let mut step = None;
    let palette = theme::palette(ui);
    let position = pos2(table_rect.right() - 360.0, table_rect.top() + 8.0).max(table_rect.min);
    egui::Area::new(field_id.with("area"))
        .order(Order::Foreground)
        .fixed_pos(position)
        .show(ui.ctx(), |ui| {
            theme::popover_frame(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(SEARCH_ICON).color(palette.text_muted));
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut bar.query)
                            .id(field_id)
                            .hint_text("Search…")
                            .desired_width(180.0),
                    );
                    if std::mem::take(&mut bar.focus_requested) {
                        field.request_focus();
                        if let Some(mut text_state) =
                            egui::text_edit::TextEditState::load(ui.ctx(), field_id)
                        {
                            let all = egui::text::CCursorRange::select_all_str(&bar.query);
                            text_state.cursor.set_char_range(Some(all));
                            text_state.store(ui.ctx(), field_id);
                        }
                    }
                    if field.lost_focus() {
                        let (enter, escape, shift) = ui.input(|input| {
                            (
                                input.key_pressed(Key::Enter),
                                input.key_pressed(Key::Escape),
                                input.modifiers.shift,
                            )
                        });
                        if escape {
                            step = Some(SearchStep::Close);
                        } else if enter {
                            step = Some(SearchStep::Go(if shift { -1 } else { 1 }));
                            field.request_focus();
                        }
                    }

                    let match_count = bar.search.matches.len();
                    let current = bar.search.current_match.map_or(0, |index| index + 1);
                    ui.label(
                        egui::RichText::new(format!("{current}/{match_count}"))
                            .color(palette.text_muted),
                    );
                    let has_matches = match_count > 0;
                    if ui
                        .add_enabled(has_matches, egui::Button::new(fonts::CHEVRON_UP))
                        .on_hover_text("Previous match (Shift+Enter)")
                        .clicked()
                    {
                        step = Some(SearchStep::Go(-1));
                    }
                    if ui
                        .add_enabled(has_matches, egui::Button::new(fonts::CHEVRON_DOWN))
                        .on_hover_text("Next match (Enter)")
                        .clicked()
                    {
                        step = Some(SearchStep::Go(1));
                    }
                    if ui.button(CLOSE).on_hover_text("Close (Esc)").clicked() {
                        step = Some(SearchStep::Close);
                    }
                });
                show_older_matches(ui, &mut bar.older, palette.text_muted);
            });
        });
    step
}

/// Ctrl+F opens the bar; the search runs again when the query, the repository, its log or the working tree's row
/// changed, and git's search past the loaded log once the query settled.
pub(super) fn update_search(ui: &egui::Ui, state: &mut LogTable, repo: &Repo) {
    let find = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
    if ui.input_mut(|input| input.consume_shortcut(&find)) {
        state
            .search_bar
            .get_or_insert_with(SearchBar::default)
            .focus_requested = true;
    }
    let Some(bar) = &mut state.search_bar else {
        return;
    };
    let key = (
        repo.id.clone(),
        repo.log_revision(),
        first_commit_row(repo),
        bar.query.clone(),
    );
    if bar.searched_key.as_ref() != Some(&key) {
        let query_changed = bar.search.query != bar.query;
        bar.search.search(
            &bar.query,
            &repo.data().logs,
            repo.log_search_texts(),
            first_commit_row(repo),
        );
        bar.searched_key = Some(key);
        if let Some(&row) = bar.search.matches.first().filter(|_| query_changed) {
            state.scroll_request =
                offset_to_show_row(row, state.scroll_offset, state.viewport_height)
                    .or(state.scroll_request);
        }
    }
    let loaded_match_count = bar.search.matches.len();
    older_matches::update(
        ui.ctx(),
        &mut bar.older,
        repo,
        &bar.query,
        loaded_match_count,
    );
}

/// The matches git found past the loaded log, and the button loading the log down to them.
fn show_older_matches(ui: &mut egui::Ui, older: &mut OlderMatches, muted: Color32) {
    if older.is_searching() {
        ui.label(egui::RichText::new("Searching older commits…").color(muted));
        return;
    }
    let Some(oldest_date) = older
        .matches
        .last()
        .map(|found| found.committer_date_seconds)
    else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(older_matches_label(older.matches.len())).color(muted));
        if ui
            .button("Load them")
            .on_hover_text("Load the log down to the oldest of them")
            .clicked()
        {
            older.load_requested = Some(oldest_date);
        }
    });
}

/// Draws the open bar; returns the selection its step moved to.
pub(super) fn show_open_search_bar(
    ui: &egui::Ui,
    state: &mut LogTable,
    repo: &Repo,
    table_rect: Rect,
    table_response: &egui::Response,
    field_id: Id,
) -> Option<RowSelection> {
    let bar = state.search_bar.as_mut()?;
    match show_search_bar(ui, bar, table_rect, field_id)? {
        SearchStep::Close => {
            state.search_bar = None;
            table_response.request_focus();
            None
        }
        SearchStep::Go(step) => {
            let selected_shas = selected_shas(repo);
            let row = bar
                .search
                .go_to_match(step, |row| selected_shas.contains(row_sha(repo, row)))?;
            state.scroll_request =
                offset_to_show_row(row, state.scroll_offset, state.viewport_height);
            Some(RowSelection {
                keys: vec![row_sha(repo, row).to_string()],
                anchor: Some(row),
                range_end: Some(row),
            })
        }
    }
}
