use egui::{Context, Grid, Label, RichText, ScrollArea};

use super::super::super::config::{ColumnKey, LibraryTab};
use super::modal_window;

const WIDTH: f32 = 280.0;
const MARGIN: f32 = 60.0;

pub struct PickerState<'a> {
    pub tab: LibraryTab,
    pub tab_name: &'a str,
    pub own: bool,
    pub visible_columns: &'a [ColumnKey],
}

pub enum Outcome {
    None,
    SetOwn(bool),
    SetVisible(ColumnKey, bool),
}

pub fn this_place(tab: LibraryTab) -> &'static str {
    match tab {
        LibraryTab::Shelf(_) => "this shelf",
        LibraryTab::AllFics | LibraryTab::ByStatus(_) => "this tab",
    }
}

pub fn show(ctx: &Context, open: &mut bool, state: PickerState) -> Outcome {
    let mut outcome = Outcome::None;
    let screen = ctx.content_rect();
    let place = this_place(state.tab);
    modal_window(ctx, "Manage Columns")
        .open(open)
        .show(ctx, |ui| {
            ui.set_width(WIDTH.min(screen.width() - MARGIN));
            ScrollArea::vertical()
                .max_height(screen.height() - 2.0 * MARGIN)
                .show(ui, |ui| {
                    ui.add(Label::new(RichText::new(state.tab_name).strong()).truncate());
                    if ui.radio(!state.own, "Shared columns").clicked() && state.own {
                        outcome = Outcome::SetOwn(false);
                    }
                    let own_label = format!("Own columns for {place}");
                    if ui.radio(state.own, own_label).clicked() && !state.own {
                        outcome = Outcome::SetOwn(true);
                    }
                    ui.separator();
                    let rows = ColumnKey::ALL.len().div_ceil(2);
                    Grid::new("column-picker").show(ui, |ui| {
                        for row in 0..rows {
                            for column in ColumnKey::ALL.iter().skip(row).step_by(rows) {
                                let mut visible = state.visible_columns.contains(column);
                                if ui.checkbox(&mut visible, column.label()).changed() {
                                    outcome = Outcome::SetVisible(*column, visible);
                                }
                            }
                            ui.end_row();
                        }
                    });
                    ui.separator();
                    let applies_to = if state.own {
                        format!("Columns, their order and sorting apply to {place} only.")
                    } else {
                        "Columns, their order and sorting apply to every tab and shelf \
                         without its own columns."
                            .to_string()
                    };
                    ui.label(RichText::new(applies_to).weak());
                });
        });
    outcome
}
