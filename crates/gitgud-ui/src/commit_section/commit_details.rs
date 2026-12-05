//! A selected commit's (or stash's) details, and the selected commits' authors and timeline.

use egui::{Align2, Color32, FontId, RichText, Sense, vec2};
use gitgud_git::commit::{Commit, CommitIdentity, short};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::theme;

const AVATAR_SIZE: f32 = 32.0;
const MAX_AVATARS: usize = 5;
const MAX_NAMES: usize = 2;
const MINUTE_SECONDS: i64 = 60;

/// `5/3/2026 @ 14:07`, in `time_zone`.
pub fn format_date(date_seconds: i64, time_zone: &TimeZone) -> String {
    Timestamp::from_second(date_seconds).map_or_else(
        |_| String::new(),
        |timestamp| {
            timestamp
                .to_zoned_datetime(time_zone.clone())
                .strftime("%-d/%-m/%Y @ %H:%M")
                .to_string()
        },
    )
}

fn local_date(date_seconds: i64) -> String {
    format_date(date_seconds, &TimeZone::system())
}

fn same_local_day(first_seconds: i64, second_seconds: i64) -> bool {
    let day = |seconds| {
        Timestamp::from_second(seconds)
            .ok()
            .map(|timestamp| timestamp.to_zoned_datetime(TimeZone::system()).date())
    };
    day(first_seconds) == day(second_seconds)
}

/// A rounded duration: `12 min`, `5 h` (under two days), `3 days`; empty under a minute.
pub fn duration_text(seconds: i64) -> String {
    let minutes = (seconds as f64 / MINUTE_SECONDS as f64).round() as i64;
    if minutes < 1 {
        String::new()
    } else if minutes < 60 {
        format!("{minutes} min")
    } else if minutes < 48 * 60 {
        format!("{} h", (minutes as f64 / 60.0).round() as i64)
    } else {
        format!("{} days", (minutes as f64 / (24.0 * 60.0)).round() as i64)
    }
}

/// An author of the selected commits and how many of them they wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthorCount<'a> {
    pub identity: &'a CommitIdentity,
    pub commit_count: usize,
}

/// One entry per author email, the most prolific first.
pub fn authors<'a>(commits: &[&'a Commit]) -> Vec<AuthorCount<'a>> {
    let mut authors: Vec<AuthorCount<'a>> = Vec::new();
    for commit in commits {
        match authors
            .iter_mut()
            .find(|author| author.identity.email == commit.author.email)
        {
            Some(author) => author.commit_count += 1,
            None => authors.push(AuthorCount {
                identity: &commit.author,
                commit_count: 1,
            }),
        }
    }
    authors.sort_by_key(|author| std::cmp::Reverse(author.commit_count));
    authors
}

/// `Ada, Grace +2 others`.
pub fn author_names(authors: &[AuthorCount]) -> String {
    let names: Vec<&str> = authors
        .iter()
        .take(MAX_NAMES)
        .map(|author| author.identity.name.as_str())
        .collect();
    let other_count = authors.len().saturating_sub(MAX_NAMES);
    let others = match other_count {
        0 => String::new(),
        1 => " +1 other".to_string(),
        count => format!(" +{count} others"),
    };
    format!("{}{others}", names.join(", "))
}

/// Where each commit's author date sits on the span the commits cover, from 0 to 1 (the middle when they share one date).
pub fn timeline_positions(commits: &[&Commit]) -> Vec<f32> {
    let dates = commits.iter().map(|commit| commit.author.date_seconds);
    let (Some(from), Some(to)) = (dates.clone().min(), dates.max()) else {
        return Vec::new();
    };
    let span = to - from;
    commits
        .iter()
        .map(|commit| {
            if span == 0 {
                0.5
            } else {
                (commit.author.date_seconds - from) as f32 / span as f32
            }
        })
        .collect()
}

/// A stable color for an email.
fn avatar_color(email: &str) -> Color32 {
    // FNV-1a.
    let hash = email.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let hue = (hash % 360) as f32 / 360.0;
    egui::ecolor::Hsva::new(hue, 0.45, 0.65, 1.0).into()
}

/// A disc with the identity's initials.
pub fn avatar(ui: &mut egui::Ui, identity: &CommitIdentity) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(AVATAR_SIZE, AVATAR_SIZE), Sense::hover());
    let painter = ui.painter();
    painter.circle_filled(
        rect.center(),
        AVATAR_SIZE / 2.0,
        avatar_color(&identity.email),
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        identity.initials(),
        FontId::proportional(13.0),
        Color32::WHITE,
    );
    response
}

/// A short SHA as a link copying the whole SHA.
pub fn copyable_sha(ui: &mut egui::Ui, sha: &str) {
    let link = ui
        .link(RichText::new(short(sha)).monospace())
        .on_hover_text(format!("{sha}\nClick to copy"));
    if link.clicked() {
        ui.ctx().copy_text(sha.to_string());
    }
}

/// Avatar, author and date; the committer too when someone else committed.
pub fn identity_card(
    ui: &mut egui::Ui,
    author: &CommitIdentity,
    committer: Option<&CommitIdentity>,
) {
    let palette = theme::palette(ui);
    ui.horizontal(|ui| {
        avatar(ui, author).on_hover_text(&author.email);
        ui.vertical(|ui| {
            ui.label(RichText::new(&author.name).color(palette.text_strong))
                .on_hover_text(&author.email);
            ui.label(
                RichText::new(format!("authored {}", local_date(author.date_seconds)))
                    .small()
                    .color(palette.text_muted),
            );
            if let Some(committer) = committer {
                ui.label(
                    RichText::new(format!(
                        "committed by {} {}",
                        committer.name,
                        local_date(committer.date_seconds)
                    ))
                    .small()
                    .color(palette.text_muted),
                )
                .on_hover_text(&committer.email);
            }
        });
    });
}

/// What a click in the details asks for.
pub enum DetailsAction {
    SelectCommit(String),
}

/// One commit: SHA, message, author and committer, parents.
pub fn commit_details(
    ui: &mut egui::Ui,
    commit: &Commit,
    is_parent_in_log: impl Fn(&str) -> bool,
) -> Option<DetailsAction> {
    let palette = theme::palette(ui);
    let mut action = None;
    ui.horizontal(|ui| {
        ui.strong("Commit:");
        copyable_sha(ui, &commit.sha);
    });
    ui.separator();

    ui.add(
        egui::Label::new(
            RichText::new(&commit.summary)
                .strong()
                .color(palette.text_strong),
        )
        .wrap(),
    );
    if !commit.body.trim().is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("commit_body")
            .max_height(160.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add(egui::Label::new(commit.body.trim()).wrap().selectable(true));
            });
    }
    ui.separator();

    let committer = (!commit.authored_by_committer()).then_some(&commit.committer);
    identity_card(ui, &commit.author, committer);

    if !commit.parent_shas.is_empty() {
        ui.horizontal_wrapped(|ui| {
            let label = if commit.is_merge() {
                "Parents:"
            } else {
                "Parent:"
            };
            ui.label(RichText::new(label).color(palette.text_muted));
            for parent_sha in &commit.parent_shas {
                let in_log = is_parent_in_log(parent_sha);
                let link = ui
                    .add_enabled(
                        in_log,
                        egui::Link::new(RichText::new(short(parent_sha)).monospace()),
                    )
                    .on_hover_text(parent_sha);
                if link.clicked() {
                    action = Some(DetailsAction::SelectCommit(parent_sha.clone()));
                }
            }
        });
    }
    action
}

/// Several commits: their authors and where they sit in time.
pub fn commits_overview(ui: &mut egui::Ui, commits: &[&Commit]) {
    let palette = theme::palette(ui);
    let verb = if commits.len() == 2 { "between" } else { "of" };
    ui.strong(format!("Diffs {verb} {} commits:", commits.len()));
    ui.separator();

    let authors = authors(commits);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for author in authors.iter().take(MAX_AVATARS) {
            let commit_word = if author.commit_count > 1 {
                "commits"
            } else {
                "commit"
            };
            avatar(ui, author.identity).on_hover_text(format!(
                "{} · {} {commit_word}",
                author.identity.name, author.commit_count
            ));
        }
        if authors.len() > MAX_AVATARS {
            ui.label(
                RichText::new(format!("+{}", authors.len() - MAX_AVATARS))
                    .color(palette.text_muted),
            );
        }
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.label(author_names(&authors));
            timeline(ui, commits);
        });
    });
}

fn timeline(ui: &mut egui::Ui, commits: &[&Commit]) {
    let palette = theme::palette(ui);
    let positions = timeline_positions(commits);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    let painter = ui.painter();
    painter.line_segment(
        [rect.left_center(), rect.right_center()],
        egui::Stroke::new(2.0, palette.border),
    );
    let tick_rect = |position: f32| {
        egui::Rect::from_center_size(
            egui::pos2(
                rect.left() + 4.0 + position * (rect.width() - 8.0),
                rect.center().y,
            ),
            vec2(4.0, 12.0),
        )
    };
    for (commit, position) in commits.iter().zip(&positions) {
        let tick = tick_rect(*position);
        painter.rect_filled(tick, 2.0, palette.primary);
        let response = ui.interact(
            tick.expand(2.0),
            egui::Id::NULL.with(("timeline_tick", &commit.sha)),
            Sense::hover(),
        );
        response.on_hover_text(format!(
            "{} · {}",
            commit.summary,
            local_date(commit.author.date_seconds)
        ));
    }

    let dates = commits.iter().map(|commit| commit.author.date_seconds);
    let (Some(from), Some(to)) = (dates.clone().min(), dates.max()) else {
        return;
    };
    let duration = duration_text(to - from);
    ui.horizontal(|ui| {
        let muted = |text: String| RichText::new(text).small().color(palette.text_muted);
        ui.label(muted(local_date(from)));
        if !duration.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let to_text = if same_local_day(from, to) {
                    Timestamp::from_second(to)
                        .map(|timestamp| {
                            timestamp
                                .to_zoned_datetime(TimeZone::system())
                                .strftime("%H:%M")
                                .to_string()
                        })
                        .unwrap_or_default()
                } else {
                    local_date(to)
                };
                ui.label(muted(to_text));
                ui.label(muted(duration));
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(sha: &str, email: &str, name: &str, date_seconds: i64) -> Commit {
        Commit {
            sha: sha.to_string(),
            author: CommitIdentity {
                name: name.to_string(),
                email: email.to_string(),
                date_seconds,
                timezone_offset_minutes: 0,
            },
            ..Commit::default()
        }
    }

    #[test]
    fn formats_dates_as_2x() {
        // 2026-03-05T14:07:00Z
        assert_eq!(
            format_date(1_772_719_620, &TimeZone::UTC),
            "5/3/2026 @ 14:07"
        );
    }

    #[test]
    fn rounds_durations() {
        assert_eq!(duration_text(20), "");
        assert_eq!(duration_text(12 * 60), "12 min");
        assert_eq!(duration_text(5 * 3600 + 20 * 60), "5 h");
        assert_eq!(duration_text(47 * 3600), "47 h");
        assert_eq!(duration_text(3 * 24 * 3600), "3 days");
    }

    #[test]
    fn counts_authors_most_prolific_first() {
        let commits = [
            commit("a", "ada@x", "Ada", 0),
            commit("b", "grace@x", "Grace", 0),
            commit("c", "grace@x", "Grace", 0),
        ];
        let commit_refs: Vec<&Commit> = commits.iter().collect();
        let authors = authors(&commit_refs);
        let counts: Vec<(&str, usize)> = authors
            .iter()
            .map(|author| (author.identity.name.as_str(), author.commit_count))
            .collect();
        assert_eq!(counts, [("Grace", 2), ("Ada", 1)]);
    }

    #[test]
    fn names_two_authors_then_counts_the_others() {
        let commits = [
            commit("a", "a@x", "Ada", 0),
            commit("b", "b@x", "Grace", 0),
            commit("c", "c@x", "Linus", 0),
            commit("d", "d@x", "Ken", 0),
        ];
        let commit_refs: Vec<&Commit> = commits.iter().collect();
        assert_eq!(author_names(&authors(&commit_refs)), "Ada, Grace +2 others");
        assert_eq!(
            author_names(&authors(&commit_refs[..3])),
            "Ada, Grace +1 other"
        );
        assert_eq!(author_names(&authors(&commit_refs[..1])), "Ada");
    }

    #[test]
    fn places_commits_on_their_time_span() {
        let commits = [
            commit("a", "", "", 200),
            commit("b", "", "", 100),
            commit("c", "", "", 150),
        ];
        let commit_refs: Vec<&Commit> = commits.iter().collect();
        assert_eq!(timeline_positions(&commit_refs), [1.0, 0.0, 0.5]);
        let same_date = [commit("a", "", "", 100), commit("b", "", "", 100)];
        let same_date_refs: Vec<&Commit> = same_date.iter().collect();
        assert_eq!(timeline_positions(&same_date_refs), [0.5, 0.5]);
    }
}
