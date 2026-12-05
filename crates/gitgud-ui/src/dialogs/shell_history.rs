//! The git commands GitGud ran, newest first.

use egui::RichText;
use gitgud_core::history::CommandRecord;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::app::ViewContext;
use crate::{fonts, theme};

const CHECK: &str = "\u{f00c}";

#[derive(Default)]
pub struct ShellHistory {}

impl ShellHistory {
    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        let records = view.history.records();
        let palette = theme::palette(ui);
        if records.is_empty() {
            ui.weak("No commands recorded yet.");
        }
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .auto_shrink([false, true])
            .show_rows(
                ui,
                ui.text_style_height(&egui::TextStyle::Body) + 6.0,
                records.len(),
                |ui, rows| {
                    for record in &records[rows] {
                        ui.horizontal(|ui| {
                            ui.weak(RichText::new(time_of_day(record)).monospace());
                            let (icon, color, tooltip) = if record.success {
                                (CHECK, palette.success, "Succeeded")
                            } else {
                                (fonts::CLOSE, palette.danger, "Failed")
                            };
                            ui.colored_label(color, icon).on_hover_text(tooltip);
                            let command = command_line(record);
                            let text = RichText::new(&command).monospace();
                            let text = if record.success {
                                text
                            } else {
                                text.color(palette.danger)
                            };
                            let label = ui
                                .add(
                                    egui::Label::new(text)
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_text(format!(
                                    "{command}\nin {}\nClick to copy",
                                    record.cwd.display()
                                ));
                            if label.clicked() {
                                ui.ctx().copy_text(command);
                            }
                        });
                    }
                },
            );
        ui.add_space(8.0);
        let mut is_done = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            is_done = ui.button("Close").clicked();
        });
        is_done
    }
}

/// `git <args>`, each argument quoted for a shell when needed.
pub fn command_line(record: &CommandRecord) -> String {
    std::iter::once("git".to_string())
        .chain(record.args.iter().map(|arg| shell_quoted(arg)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn shell_quoted(arg: &str) -> String {
    let is_plain = !arg.is_empty()
        && arg.chars().all(|character| {
            character.is_ascii_alphanumeric() || "-_./:=@%+,^~".contains(character)
        });
    if is_plain {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', r"'\''"))
    }
}

fn time_of_day(record: &CommandRecord) -> String {
    Timestamp::try_from(record.timestamp)
        .map(|timestamp| {
            timestamp
                .to_zoned_datetime(TimeZone::system())
                .strftime("%H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::SystemTime;

    use super::*;

    fn record(args: &[&str]) -> CommandRecord {
        CommandRecord {
            args: args.iter().map(|arg| arg.to_string()).collect(),
            cwd: PathBuf::from("/repo"),
            timestamp: SystemTime::now(),
            success: true,
        }
    }

    #[test]
    fn quotes_arguments_a_shell_would_split() {
        assert_eq!(
            command_line(&record(&["commit", "-m", "it's done", ""])),
            r"git commit -m 'it'\''s done' ''"
        );
        assert_eq!(
            command_line(&record(&["push", "origin", "main:main"])),
            "git push origin main:main"
        );
    }
}
