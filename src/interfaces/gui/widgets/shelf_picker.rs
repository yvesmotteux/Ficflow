use egui::{AsIdSalt, AtomExt, ComboBox, Ui};

use crate::domain::shelf::{Shelf, ShelfKind};

const WIDTH: f32 = 150.0;
const TEXT_WIDTH: f32 = 115.0;
const NO_SHELF: &str = "No shelf";

pub fn shelf_picker(
    ui: &mut Ui,
    id_salt: impl AsIdSalt,
    shelves: &[Shelf],
    selected: &mut Option<u64>,
) {
    let mut choices = Vec::new();
    list_choices(shelves, None, "", &mut choices);
    let name = shelves
        .iter()
        .find(|s| Some(s.id) == *selected)
        .map_or(NO_SHELF, |s| &s.name);
    let path = choices
        .iter()
        .find(|(id, _)| Some(*id) == *selected)
        .map_or(NO_SHELF, |(_, path)| path);
    ComboBox::from_id_salt(id_salt)
        .width(WIDTH)
        .truncate()
        .selected_text(name.atom_max_width(TEXT_WIDTH))
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, NO_SHELF);
            for (id, path) in &choices {
                ui.selectable_value(selected, Some(*id), path);
            }
        })
        .response
        .on_hover_text(format!("Add new fics to: {path}"));
}

fn list_choices(
    shelves: &[Shelf],
    parent: Option<u64>,
    prefix: &str,
    choices: &mut Vec<(u64, String)>,
) {
    for shelf in shelves
        .iter()
        .filter(|s| s.parent_shelf_id == parent && matches!(s.kind, ShelfKind::Normal))
    {
        let path = format!("{prefix}{}", shelf.name);
        let below = format!("{path} \u{203A} ");
        choices.push((shelf.id, path));
        list_choices(shelves, Some(shelf.id), &below, choices);
    }
}
