use chrono::Utc;
use egui::{Align, Label, Layout, RichText, ScrollArea, Sides, TextStyle, Ui};

use crate::domain::shelf::Shelf;
use crate::domain::subscription::Subscription;

use super::super::format::relative_time;
use super::super::widgets::shelf_picker::shelf_picker;

pub enum Outcome {
    None,
    New,
    CheckNow(u64),
    Delete(u64),
    SetShelf {
        subscription_id: u64,
        shelf_id: Option<u64>,
    },
}

pub fn draw(
    ui: &mut Ui,
    subscriptions: &[Subscription],
    shelves: &[Shelf],
    checking: impl Fn(u64) -> bool,
) -> Outcome {
    let mut outcome = Outcome::None;

    ui.horizontal(|ui| {
        ui.label(match subscriptions.len() {
            0 => "No subscriptions".to_string(),
            1 => "1 subscription".to_string(),
            n => format!("{n} subscriptions"),
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("+ New subscription").clicked() {
                outcome = Outcome::New;
            }
        });
    });
    ui.separator();

    if subscriptions.is_empty() {
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Follow an AO3 author, collection, series or search: new works \
                 are added to your library and show up in your Inbox.",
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
            let row_height =
                ui.text_style_height(&TextStyle::Body) * 2.0 + ui.spacing().item_spacing.y;
            for subscription in subscriptions {
                Sides::new()
                    .height(row_height)
                    .shrink_left()
                    .truncate()
                    .show(
                        ui,
                        |ui| {
                            ui.vertical(|ui| {
                                draw_name(ui, subscription);
                                let status = if checking(subscription.id) {
                                    "Checking…".to_string()
                                } else {
                                    match subscription.last_checked_at {
                                        Some(at) => format!("Checked {}", relative_time(at, now)),
                                        None => "Not checked yet".to_string(),
                                    }
                                };
                                ui.label(RichText::new(status).weak());
                            });
                        },
                        |ui| {
                            if ui
                                .small_button("\u{2715}")
                                .on_hover_text("Unsubscribe")
                                .clicked()
                            {
                                outcome = Outcome::Delete(subscription.id);
                            }
                            if ui
                                .add_enabled(
                                    !checking(subscription.id),
                                    egui::Button::new("Check now"),
                                )
                                .clicked()
                            {
                                outcome = Outcome::CheckNow(subscription.id);
                            }
                            let mut shelf_id = subscription.shelf_id;
                            shelf_picker(
                                ui,
                                ("subscription-shelf", subscription.id),
                                shelves,
                                &mut shelf_id,
                            );
                            if shelf_id != subscription.shelf_id {
                                outcome = Outcome::SetShelf {
                                    subscription_id: subscription.id,
                                    shelf_id,
                                };
                            }
                        },
                    );
                ui.separator();
            }
        });
    outcome
}

fn draw_name(ui: &mut Ui, subscription: &Subscription) {
    let criteria = subscription.criteria();
    let name = ui.add(
        Label::new(RichText::new(subscription.label()).strong())
            .truncate()
            .show_tooltip_when_elided(criteria.is_empty()),
    );
    if !criteria.is_empty() {
        name.on_hover_text(criteria.join("\n"));
    }
}
