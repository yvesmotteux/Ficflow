mod ao3_account;
pub mod app;
mod assets;
mod auto_shelf;
pub mod background;
mod chrome;
mod config;
pub mod desktop_notifications;
mod format;
mod library_cache;
pub mod restart;
mod selection;
mod selection_controller;
pub mod single_instance;
mod tasks;
mod theme;
#[cfg(any(target_os = "linux", windows))]
mod tray;
mod update_check;
mod view;
mod views;
mod widgets;
#[cfg(all(unix, not(target_os = "macos")))]
mod window_activation;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use single_instance::Instance;

pub use app::{FicflowApp, FicflowConfig, InitError};
pub use background::{Control, ControlHandle, Wake};
pub use config::{
    AppConfig, ColumnKey, ColumnSetup, LibraryTab, SortDirection, SortPref, ThemeChoice,
};
pub use desktop_notifications::{DesktopNotification, DesktopNotifier};
pub use selection::{RowKey, Selection};
pub use tasks::{IMPORT_LIMIT, ImportSource, TaskKind, TaskState, TaskStatus};
pub use view::View;

const BACKGROUND_TICK: Duration = Duration::from_secs(30);

pub fn run_gui(start_without_window: bool) -> ExitCode {
    let library = AppConfig::load().shared.resolved_db_path().ok();
    let mut listener = None;
    if let Some(library) = &library {
        match single_instance::claim(library, !start_without_window) {
            Instance::AlreadyRunning => return ExitCode::SUCCESS,
            Instance::First(claimed) => listener = claimed,
        }
    }
    let app = match FicflowApp::without_window(FicflowConfig::default()) {
        Ok(app) => Rc::new(RefCell::new(app)),
        Err(err) => {
            log::error!("Failed to initialise GUI: {}", err);
            return ExitCode::FAILURE;
        }
    };
    if library.is_some_and(|library| library != app.borrow().library_path()) {
        match single_instance::claim(app.borrow().library_path(), !start_without_window) {
            Instance::AlreadyRunning => return ExitCode::SUCCESS,
            Instance::First(claimed) => listener = claimed,
        }
    }
    if let Some(listener) = listener {
        single_instance::forward_launches(listener, app.borrow().control());
    }
    let open_window_first = !app.borrow().starts_without_window(start_without_window);
    let code = run_until_quit(&app, open_window_first);
    app.borrow().before_exit();
    code
}

fn run_until_quit(app: &Rc<RefCell<FicflowApp>>, mut open_window_first: bool) -> ExitCode {
    loop {
        if open_window_first {
            let result = open_window(app);
            app.borrow_mut().detach_window();
            if let Err(err) = result {
                log::error!("GUI failed to start: {}", err);
                return ExitCode::FAILURE;
            }
            if !app.borrow().keeps_running_in_background() {
                return ExitCode::SUCCESS;
            }
            app.borrow_mut().went_to_background();
        }
        open_window_first = true;
        loop {
            match app.borrow_mut().wait_without_window(BACKGROUND_TICK) {
                Wake::Stay => {}
                Wake::OpenWindow => break,
                Wake::Quit => return ExitCode::SUCCESS,
            }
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
