use chrono::Utc;
use egui::{Align, Layout, RichText, ScrollArea, Ui};

use crate::domain::subscription::Subscription;

use super::super::format::relative_time;

pub enum Outcome {
    None,
    New,
    CheckNow(u64),
    Delete(u64),
}

pub fn draw(
    ui: &mut Ui,
    subscriptions: &[Subscription],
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
            for subscription in subscriptions {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(subscription.label()).strong());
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
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .small_button("\u{2715}")
                            .on_hover_text("Unsubscribe")
                            .clicked()
                        {
                            outcome = Outcome::Delete(subscription.id);
                        }
                        if ui
                            .add_enabled(!checking(subscription.id), egui::Button::new("Check now"))
                            .clicked()
                        {
                            outcome = Outcome::CheckNow(subscription.id);
                        }
                    });
                });
                ui.separator();
            }
        });
    outcome
}
