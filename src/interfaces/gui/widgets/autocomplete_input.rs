//! Minimal autocomplete text field: a plain text edit that, while
//! typing, shows a filtered list of matching `options` below it.
//! Clicking a suggestion replaces the field's text. No keyboard
//! navigation — filter + list + click only; Enter closes the list and
//! stays in the field.

use egui::text::{CCursor, CCursorRange};
use egui::{Key, Popup, PopupCloseBehavior, Response, TextEdit, Ui};

pub fn draw(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    text: &mut String,
    options: &[String],
) -> Response {
    let resp = ui.add(
        TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .hint_text("Type to see suggestions"),
    );
    let query = text.trim().to_lowercase();
    let matches: Vec<&String> = if query.is_empty() {
        Vec::new()
    } else {
        options
            .iter()
            .filter(|o| o.to_lowercase().contains(&query))
            .take(8)
            .collect()
    };

    // Open/close state lives in egui's popup memory (keyed by `popup_id`),
    // not in the text field's own focus flag — the field surrenders
    // focus the instant a click lands anywhere outside its own rect
    // (including on a suggestion below it), *within the same frame* as
    // that click. Gating visibility on `resp.has_focus()` meant the
    // popup vanished before the click could ever reach a suggestion.
    let popup_id = ui.scope_id().with(("autocomplete-popup", &id_salt));
    let closed_with_enter = Popup::is_id_open(ui.ctx(), popup_id)
        && resp.lost_focus()
        && ui.input(|i| i.key_pressed(Key::Enter));
    if closed_with_enter {
        resp.request_focus();
    }
    if matches.is_empty() || closed_with_enter {
        Popup::close_id(ui.ctx(), popup_id);
    } else if resp.changed() || (resp.gained_focus() && !options.contains(text)) {
        Popup::open_id(ui.ctx(), popup_id);
    }

    Popup::from_response(&resp)
        .id(popup_id)
        .open_memory(None)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(resp.rect.width());
            for opt in &matches {
                if ui.selectable_label(false, opt.as_str()).clicked() {
                    *text = (*opt).clone();
                    Popup::close_id(ui.ctx(), popup_id);
                    let mut state = TextEdit::load_state(ui.ctx(), resp.id).unwrap_or_default();
                    let end = CCursor::new(text.chars().count());
                    state.cursor.set_char_range(Some(CCursorRange::one(end)));
                    state.store(ui.ctx(), resp.id);
                    resp.request_focus();
                }
            }
        });

    resp
}
