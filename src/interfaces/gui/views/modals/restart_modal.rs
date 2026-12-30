use std::path::Path;

use egui::Context;

use super::{ModalOutcome, show_modal};

pub fn draw_confirm(
    ctx: &Context,
    folder: &Path,
    has_library: bool,
    running_count: usize,
) -> ModalOutcome<()> {
    let outcome = show_modal(ctx, "Restart Ficflow", |ui| {
        ui.label(if has_library {
            "This folder already has a Ficflow library:"
        } else {
            "Your library will move to this folder when Ficflow restarts:"
        });
        ui.label(
            egui::RichText::new(folder.display().to_string())
                .weak()
                .italics(),
        );
        if has_library {
            ui.add_space(6.0);
            ui.label(
                "Ficflow will open that one after a restart. Your current library \
                 stays where it is, unchanged.",
            );
        }
        if running_count > 0 {
            ui.add_space(6.0);
            let noun = if running_count == 1 { "task" } else { "tasks" };
            ui.label(
                egui::RichText::new(format!(
                    "Restarting now will stop {running_count} unfinished {noun}."
                ))
                .weak()
                .italics(),
            );
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Restart now").clicked() {
                ModalOutcome::Submit(())
            } else if ui.button("Later").clicked() {
                ModalOutcome::Cancel
            } else {
                ModalOutcome::None
            }
        })
        .inner
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return ModalOutcome::Cancel;
    }
    outcome
}
