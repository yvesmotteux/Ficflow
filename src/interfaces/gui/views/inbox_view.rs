use chrono::Utc;
use egui::{Align, Layout, RichText, ScrollArea, Sides, TextStyle, Ui};

use crate::domain::inbox::{InboxMessage, MessageContent};

use super::super::format::{ao3_work_url, relative_time};

pub enum Outcome {
    None,
    Open { message_id: u64, url: String },
    ShowInLibrary { message_id: u64, fic_id: u64 },
    OpenEpub { message_id: u64, fic_id: u64 },
    AddToLibrary { message_id: u64, fic_id: u64 },
    Delete(u64),
    MarkAllRead,
    ClearAll,
}

static NO_FANDOMS: Vec<String> = Vec::new();

pub fn draw(
    ui: &mut Ui,
    messages: &[InboxMessage],
    in_library: impl Fn(u64) -> bool,
    has_epub: impl Fn(u64) -> bool,
) -> Outcome {
    let mut outcome = Outcome::None;
    let unread = messages.iter().filter(|m| m.is_unread()).count();

    ui.horizontal(|ui| {
        ui.label(match unread {
            0 => "No unread messages".to_string(),
            1 => "1 unread message".to_string(),
            n => format!("{n} unread messages"),
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(!messages.is_empty(), egui::Button::new("Clear all"))
                .clicked()
            {
                outcome = Outcome::ClearAll;
            }
            if ui
                .add_enabled(unread > 0, egui::Button::new("Mark all as read"))
                .clicked()
            {
                outcome = Outcome::MarkAllRead;
            }
        });
    });
    ui.separator();

    if messages.is_empty() {
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Nothing here yet. New chapters of the fics in your library will show up here.",
            )
            .italics()
            .weak(),
        );
        return outcome;
    }

    let now = Utc::now();
    ScrollArea::vertical()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for message in messages {
                if let Some(action) = message_row(ui, message, now, &in_library, &has_epub) {
                    outcome = action;
                }
                ui.separator();
            }
        });
    outcome
}

fn message_row(
    ui: &mut Ui,
    message: &InboxMessage,
    now: chrono::DateTime<Utc>,
    in_library: &impl Fn(u64) -> bool,
    has_epub: &impl Fn(u64) -> bool,
) -> Option<Outcome> {
    let (fic_id, title, authors, fandoms, summary, read_url) = match &message.content {
        MessageContent::NewChapters {
            fic_id,
            title,
            authors,
            fandoms,
            previous_count,
            new_count,
            first_new_chapter_id,
        } => {
            let added = new_count.saturating_sub(*previous_count);
            let summary = if added == 1 {
                format!("New chapter {new_count} is out")
            } else {
                format!(
                    "{added} new chapters are out ({}\u{2013}{new_count})",
                    previous_count + 1
                )
            };
            let url = ao3_work_url(*fic_id, *first_new_chapter_id);
            (fic_id, title, authors, fandoms, summary, Some(url))
        }
        MessageContent::NewFromSubscription {
            fic_id,
            title,
            authors,
            fandoms,
            subscription,
        } => {
            let url = ao3_work_url(*fic_id, None);
            let summary = format!("New work from your subscription: {subscription}");
            (fic_id, title, authors, fandoms, summary, Some(url))
        }
        MessageContent::NewSeriesPart {
            fic_id,
            title,
            authors,
            series_title,
            part,
            ..
        } => {
            let url = ao3_work_url(*fic_id, None);
            let summary = format!("New part {part} of the series {series_title}");
            (fic_id, title, authors, &NO_FANDOMS, summary, Some(url))
        }
        MessageContent::RemovedFromAo3 {
            fic_id,
            title,
            authors,
            fandoms,
        } => {
            let summary = if has_epub(*fic_id) {
                "Seems to have been removed from AO3. Your saved EPUB is still here."
            } else {
                "Seems to have been removed from AO3."
            };
            (fic_id, title, authors, fandoms, summary.to_string(), None)
        }
    };
    let offer_add =
        matches!(message.content, MessageContent::NewSeriesPart { .. }) && !in_library(*fic_id);
    let mut outcome = None;
    let unread_color = ui.visuals().selection.bg_fill;

    let row_height = ui.text_style_height(&TextStyle::Body) * 3.0;
    Sides::new().height(row_height).shrink_left().wrap().show(
        ui,
        |ui| {
            let dot = if message.is_unread() { "\u{25CF}" } else { " " };
            ui.label(RichText::new(dot).color(unread_color));
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(title).strong());
                    ui.label(format!("by {}", authors.join(", ")));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(summary);
                    ui.label(RichText::new(relative_time(message.created_at, now)).weak());
                });
                if !fandoms.is_empty() {
                    ui.label(RichText::new(fandoms.join(", ")).weak().small());
                }
            });
        },
        |ui| {
            if ui
                .small_button("\u{2715}")
                .on_hover_text("Delete message")
                .clicked()
            {
                outcome = Some(Outcome::Delete(message.id));
            }
            if offer_add && ui.button("Add to library").clicked() {
                outcome = Some(Outcome::AddToLibrary {
                    message_id: message.id,
                    fic_id: *fic_id,
                });
            }
            if in_library(*fic_id) && ui.button("Show in library").clicked() {
                outcome = Some(Outcome::ShowInLibrary {
                    message_id: message.id,
                    fic_id: *fic_id,
                });
            }
            match read_url {
                Some(url) => {
                    if ui.button("Read on AO3 \u{2197}").clicked() {
                        outcome = Some(Outcome::Open {
                            message_id: message.id,
                            url,
                        });
                    }
                }
                None => {
                    if has_epub(*fic_id) && ui.button("Open EPUB").clicked() {
                        outcome = Some(Outcome::OpenEpub {
                            message_id: message.id,
                            fic_id: *fic_id,
                        });
                    }
                }
            }
        },
    );
    outcome
}
