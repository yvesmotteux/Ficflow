use std::path::Path;

use super::*;
use crate::infrastructure::persistence::database::connection::{
    CheckedBackup, library_path_in, move_library_into,
};

impl FicflowApp {
    /// Fold the write-ahead log back into the main database file on exit so a
    /// cleanly-closed library is a single self-contained `.db` — this empties
    /// the `-wal` sidecar and makes "copy the file to back it up" reliable.
    /// Best-effort: the worker thread may still hold the WAL open, in which
    /// case SQLite still flushes committed frames into the `.db` even if it
    /// can't fully truncate the log.
    pub(super) fn checkpoint_wal(&self) {
        if let Err(err) = self
            .connection
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        {
            log::warn!("Failed to checkpoint the database on exit: {}", err);
        }
    }

    /// Opens the native folder/file picker for a Library action, parented to
    /// our own window so the portal dialog stacks above Ficflow instead of
    /// behind it. Called from `ui()`, the only place with a window handle.
    pub(super) fn open_library_picker(
        &mut self,
        request: settings_view::LibraryRequest,
        frame: &eframe::Frame,
    ) {
        let start_dir = self.current_db_path.parent().map(|p| p.to_path_buf());
        match request {
            settings_view::LibraryRequest::ChangeLocation => {
                let mut dialog = rfd::FileDialog::new().set_parent(frame);
                if let Some(dir) = &start_dir {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(folder) = dialog.pick_folder() {
                    self.change_library_location(folder);
                }
            }
            settings_view::LibraryRequest::Restore => {
                let mut dialog = rfd::FileDialog::new()
                    .add_filter("SQLite database", &["db"])
                    .set_parent(frame);
                if let Some(dir) = &start_dir {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(backup) = dialog.pick_file() {
                    self.ask_to_restore(backup);
                }
            }
        }
    }

    /// The move itself waits for the next start, when nothing has the library open.
    pub fn change_library_location(&mut self, folder: PathBuf) {
        let target = library_path_in(&self.current_db_path, &folder).ok();
        let staying = target.as_ref() == Some(&self.current_db_path);
        self.config.shared.move_library_to = (!staying).then(|| folder.clone());
        self.save_config();
        if !staying {
            self.active_modal = ActiveModal::ConfirmRestart {
                folder,
                has_library: target.is_some_and(|target| target.exists()),
            };
        }
    }

    pub(super) fn restart(&mut self, ctx: &egui::Context) {
        let started = match &self.program {
            Some(program) => restart::start_next(program),
            None => Err(std::io::ErrorKind::NotFound.into()),
        };
        match started {
            Ok(()) => {
                self.confirm_quit();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(err) => {
                log::error!("couldn't restart Ficflow: {err}");
                self.toasts
                    .error(
                        "Ficflow couldn't restart by itself. Quit it and open it again \
                         to use the new location.",
                    )
                    .duration(None);
            }
        }
    }

    pub fn ask_to_restore(&mut self, backup: PathBuf) {
        self.active_modal = ActiveModal::ConfirmRestore(backup);
    }

    pub(super) fn restore_library_backup(&mut self, ctx: &egui::Context, backup: &Path) {
        let restored = CheckedBackup::new(backup, &self.current_db_path).and_then(|checked| {
            self.task_executor.refuse_writes(true);
            checked
                .replace_library()
                .inspect_err(|_| self.task_executor.refuse_writes(false))
        });
        match restored {
            Ok(()) => {
                self.reload_library(ctx);
                self.toasts.success("Backup restored");
            }
            Err(err) => {
                self.toasts.error(format!(
                    "Couldn't restore the backup, your library hasn't changed: {err}"
                ));
            }
        }
    }

    fn reload_library(&mut self, ctx: &egui::Context) {
        self.task_executor = TaskExecutor::spawn(
            self.fetcher_setup.clone(),
            self.current_db_path.clone(),
            self.epubs.clone(),
            self.refresh_schedule,
            self.config.background_checks,
            self.config.backup_epubs,
        );
        self.cache = LibraryCache::load(&self.connection);
        self.clear_selection();
        if matches!(self.current_view, View::Shelf(id) if self.cache.shelf(id).is_none()) {
            self.open_view(View::AllFics);
        }
        details_panel::forget_drafts(ctx);
        self.refresh_shelf_members();
    }
}

pub(super) fn move_library_if_asked(
    config: &mut AppConfig,
    library: PathBuf,
) -> (PathBuf, Option<String>) {
    let Some(folder) = config.shared.move_library_to.take() else {
        return (library, None);
    };
    let moved = move_library_into(&library, &folder, |target| {
        let previous = config.shared.library_path.replace(target.to_path_buf());
        config
            .save()
            .inspect_err(|_| config.shared.library_path = previous)
    });
    match moved {
        Ok(target) => (target, None),
        Err(err) => {
            log::error!("couldn't move the library: {err}");
            if let Err(err) = config.save() {
                log::warn!("Failed to save config: {err}");
            }
            let error = format!(
                "Couldn't move the library to {}, it stays where it was: {err}",
                folder.display()
            );
            (library, Some(error))
        }
    }
}
