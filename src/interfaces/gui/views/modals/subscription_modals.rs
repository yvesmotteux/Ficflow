use egui::{Context, RichText};

use super::super::super::theme;
use super::{ModalOutcome, action_row, show_modal};
use crate::domain::subscription::SubscriptionTarget;
use crate::interfaces::utils::url_parser::parse_subscription;

#[derive(Default)]
pub struct NewSubscriptionState {
    pub input: String,
}

pub fn draw_new(
    ctx: &Context,
    state: &mut NewSubscriptionState,
) -> ModalOutcome<SubscriptionTarget> {
    show_modal(ctx, "New subscription", |ui| {
        ui.label("AO3 author name or link to their profile or works:");
        let resp = ui.text_edit_singleline(&mut state.input);
        if !resp.has_focus() && state.input.is_empty() {
            resp.request_focus();
        }
        let trimmed = state.input.trim();
        let target = parse_subscription(trimmed);
        match &target {
            Some(target) => {
                ui.label(RichText::new(target.label()).weak());
            }
            None if !trimmed.is_empty() => {
                ui.label(
                    RichText::new("Not an AO3 author name or link")
                        .color(theme::error(ui.visuals())),
                );
            }
            None => {}
        }
        ui.add_space(6.0);
        action_row(ui, "Subscribe", target.is_some(), Some(&resp), || {
            target.expect("Subscribe is only enabled with a valid target")
        })
    })
}

pub fn draw_delete_confirm(ctx: &Context, label: &str) -> ModalOutcome<()> {
    show_modal(ctx, "Unsubscribe", |ui| {
        ui.label(format!("Unsubscribe from {label}?"));
        ui.label(RichText::new("Fics it already added stay in your library.").weak());
        ui.add_space(6.0);
        action_row(ui, "Unsubscribe", true, None, || ())
    })
}
