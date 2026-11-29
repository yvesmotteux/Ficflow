mod ao3_account;
pub mod app;
mod assets;
mod auto_shelf;
mod chrome;
mod config;
pub mod desktop_notifications;
mod format;
mod library_cache;
mod selection;
mod selection_controller;
mod tasks;
mod theme;
mod update_check;
mod view;
mod views;
mod widgets;
#[cfg(all(unix, not(target_os = "macos")))]
mod window_activation;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

pub use app::{FicflowApp, FicflowConfig, InitError};
pub use config::{AppConfig, ColumnKey, SortDirection, SortPref, ThemeChoice};
pub use desktop_notifications::{DesktopNotification, DesktopNotifier};
pub use selection::{RowKey, Selection};
pub use tasks::{IMPORT_LIMIT, ImportSource, TaskKind, TaskState, TaskStatus};
pub use view::View;

pub fn run_gui() -> ExitCode {
    let app = match FicflowApp::without_window(FicflowConfig::default()) {
        Ok(app) => Rc::new(RefCell::new(app)),
        Err(err) => {
            log::error!("Failed to initialise GUI: {}", err);
            return ExitCode::FAILURE;
        }
    };
    let result = open_window(&app);
    app.borrow_mut().detach_window();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            log::error!("GUI failed to start: {}", err);
            ExitCode::FAILURE
        }
    }
}

fn open_window(app: &Rc<RefCell<FicflowApp>>) -> eframe::Result {
    // Borderless + transparent so the Art Nouveau chrome paints in
    // place of the OS title bar (`FicflowApp::clear_color` returns
    // `[0;4]` so the alpha channel reaches the compositor).
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Ficflow")
        .with_app_id("ficflow")
        .with_decorations(false)
        .with_transparent(true)
        .with_inner_size([1100.0, 700.0])
        .with_min_inner_size([280.0, 200.0]);
    match eframe::icon_data::from_png_bytes(assets::ICON_PNG) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(err) => log::warn!("Failed to decode window icon: {}", err),
    }
    let native_options = eframe::NativeOptions {
        viewport,
        // Window geometry, side-panel widths, and table column widths
        // persist across launches via egui's memory.
        persist_window: true,
        ..Default::default()
    };
    let app = Rc::clone(app);
    eframe::run_native(
        "Ficflow",
        native_options,
        Box::new(move |cc| {
            app.borrow_mut().attach_window(&cc.egui_ctx);
            Ok(Box::new(Window(app)))
        }),
    )
}

struct Window(Rc<RefCell<FicflowApp>>);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        eframe::App::ui(&mut *self.0.borrow_mut(), ui, frame);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        eframe::App::clear_color(&*self.0.borrow(), visuals)
    }

    fn on_exit(&mut self) {
        eframe::App::on_exit(&mut *self.0.borrow_mut());
    }
}
