use egui::{Context, RichText};

use super::super::super::theme;
use super::{ModalOutcome, action_row, show_modal};
use crate::domain::shelf::Shelf;
use crate::domain::subscription::{SubscriptionKind, SubscriptionTarget};
use crate::interfaces::gui::widgets::shelf_picker::shelf_picker;
use crate::interfaces::utils::url_parser::parse_subscription;

pub struct NewSubscriptionState {
    pub input: String,
    pub kind: SubscriptionKind,
    pub shelf_id: Option<u64>,
    pub restore_deleted: bool,
}

impl Default for NewSubscriptionState {
    fn default() -> Self {
        Self {
            input: String::new(),
            kind: SubscriptionKind::User,
            shelf_id: None,
            restore_deleted: false,
        }
    }
}

pub fn draw_new(
    ctx: &Context,
    state: &mut NewSubscriptionState,
    shelves: &[Shelf],
) -> ModalOutcome<(SubscriptionTarget, Option<u64>, bool)> {
    show_modal(ctx, "New subscription", |ui| {
        ui.horizontal(|ui| {
            for kind in SubscriptionKind::ALL {
                ui.selectable_value(&mut state.kind, kind, kind_name(kind));
            }
        });
        ui.label(match state.kind {
            SubscriptionKind::User => "Author name, or a link to their profile or works:",
            SubscriptionKind::Collection => "Collection name, or a link to it:",
            SubscriptionKind::Series => "Series number, or a link to it:",
            SubscriptionKind::Search => {
                "Link to AO3 search results or a tag's works (set up the search on AO3, \
                 then paste the link here):"
            }
        });
        let resp = ui.text_edit_singleline(&mut state.input);
        if !resp.has_focus() && state.input.is_empty() {
            resp.request_focus();
        }
        let trimmed = state.input.trim();
        let target = parse_subscription(trimmed, state.kind);
        if let Some(target) = &target
            && target.kind() != state.kind
        {
            state.kind = target.kind();
        }
        match &target {
            Some(target @ SubscriptionTarget::Search { .. }) => {
                ui.label(RichText::new(target.label()).weak());
                ui.label(
                    RichText::new(
                        "Broad searches can bring in a lot of works: you'll be asked \
                         before more than 100 are added at once.",
                    )
                    .weak()
                    .small(),
                );
            }
            Some(target) => {
                ui.label(RichText::new(target.label()).weak());
            }
            None if !trimmed.is_empty() => {
                ui.label(
                    RichText::new("Not an AO3 author, collection, series or search")
                        .color(theme::error(ui.visuals())),
                );
            }
            None => {}
        }
        ui.horizontal(|ui| {
            ui.label("Add new fics to");
            shelf_picker(ui, "new-subscription-shelf", shelves, &mut state.shelf_id);
        });
        ui.checkbox(&mut state.restore_deleted, "Bring back fics I deleted");
        if state.restore_deleted {
            ui.label(
                RichText::new(
                    "They come back as if newly added, without the notes, rating, \
                     status, progress or shelves they had.",
                )
                .weak()
                .small(),
            );
        }
        ui.add_space(6.0);
        action_row(ui, "Subscribe", target.is_some(), Some(&resp), || {
            (
                target.expect("Subscribe is only enabled with a valid target"),
                state.shelf_id,
                state.restore_deleted,
            )
        })
    })
}

fn kind_name(kind: SubscriptionKind) -> &'static str {
    match kind {
        SubscriptionKind::User => "Author",
        SubscriptionKind::Collection => "Collection",
        SubscriptionKind::Series => "Series",
        SubscriptionKind::Search => "AO3 search",
    }
}

pub fn draw_delete_confirm(ctx: &Context, label: &str) -> ModalOutcome<()> {
    show_modal(ctx, "Unsubscribe", |ui| {
        ui.label(format!("Unsubscribe from {label}?"));
        ui.label(
            RichText::new("Fics it already added stay in your library and on their shelf.").weak(),
        );
        ui.add_space(6.0);
        action_row(ui, "Unsubscribe", true, None, || ())
    })
}
