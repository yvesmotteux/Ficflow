use crate::error::FicflowError;
use crate::infrastructure::persistence::database::migration::run_migrations;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, ffi};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

// Single canonical path to obtain a ready-to-use Connection: create the parent
// directory, open, migrate, then enable FK enforcement and WAL journaling.
// SQLite FKs are off by default per-connection, so production and test code
// must go through here to keep cascades working. WAL mode lets the GUI
// thread's reads and the task-worker thread's writes proceed concurrently —
// without it, the worker can busy-wait for several seconds while the GUI keeps
// grabbing SHARED locks during render(), which manifests as tasks stuck on the
// `Running` state.
pub fn open_configured_db(path: &Path) -> Result<Connection, FicflowError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut conn = Connection::open(path)?;
    run_migrations(&mut conn)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;\
         PRAGMA foreign_keys = ON;",
    )?;
    Ok(conn)
}

/// Moves the library into `folder`, keeping its file name, and returns the new
/// path once `remember` has saved it. A library already there is adopted as-is
/// rather than overwritten, and with no library yet there is nothing to move.
/// Ficflow must not have the library open: changes made during the move are lost.
pub fn move_library_into(
    current: &Path,
    folder: &Path,
    remember: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<PathBuf, FicflowError> {
    let target = library_path_in(current, folder)?;
    let moving = target != current && !target.exists() && current.exists();
    if moving {
        copy_library(current, &target)?;
    }
    if let Err(err) = remember(&target) {
        if moving {
            remove_library(&target);
        }
        return Err(err.into());
    }
    if moving {
        remove_library(current);
    }
    Ok(target)
}

pub fn library_path_in(current: &Path, folder: &Path) -> Result<PathBuf, FicflowError> {
    let file_name = current.file_name().ok_or_else(|| {
        FicflowError::InvalidInput(format!("{} is not a library file", current.display()))
    })?;
    Ok(folder.join(file_name))
}

/// Replaces the library at `current` with `backup`. On any error the current
/// library is left as it was, and other open connections stay usable.
pub fn restore_backup(backup: &Path, current: &Path) -> Result<(), FicflowError> {
    CheckedBackup::new(backup, current)?.replace_library()
}

/// A private copy of a backup, known to be a sound library of this version.
pub struct CheckedBackup {
    copy: PathBuf,
    library: PathBuf,
}

impl CheckedBackup {
    pub fn new(backup: &Path, library: &Path) -> Result<Self, FicflowError> {
        if library.exists() && fs::canonicalize(backup)? == fs::canonicalize(library)? {
            return Err(FicflowError::Other(
                "the backup is the library itself".into(),
            ));
        }
        if let Some(parent) = library.parent() {
            fs::create_dir_all(parent)?;
        }
        let checked = Self {
            copy: sidecar(library, "-restore"),
            library: library.to_path_buf(),
        };
        remove_library(&checked.copy);
        copy_contents(backup, &checked.copy)?;
        let backup_wal = sidecar(backup, "-wal");
        if backup_wal.exists() {
            copy_contents(&backup_wal, &sidecar(&checked.copy, "-wal"))?;
        }
        check_library(&checked.copy)?;
        open_configured_db(&checked.copy)?;
        Ok(checked)
    }

    pub fn replace_library(self) -> Result<(), FicflowError> {
        copy_database(&self.copy, &self.library)
    }
}

impl Drop for CheckedBackup {
    fn drop(&mut self) {
        remove_library(&self.copy);
    }
}

fn check_library(path: &Path) -> Result<(), FicflowError> {
    let conn = Connection::open(path)?;
    match conn.table_exists(None, "fanfiction") {
        Ok(true) => {}
        Ok(false) => return Err(not_a_library()),
        Err(err) if err.sqlite_error_code() == Some(ErrorCode::NotADatabase) => {
            return Err(not_a_library());
        }
        Err(err) => return Err(err.into()),
    }
    let verdict: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if verdict != "ok" {
        return Err(FicflowError::Other("the backup is damaged".into()));
    }
    Ok(())
}

fn not_a_library() -> FicflowError {
    FicflowError::Other("this file isn't a Ficflow library".into())
}

fn copy_library(from: &Path, to: &Path) -> Result<(), FicflowError> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    let unfinished = sidecar(to, "-moving");
    remove_library(&unfinished);
    let copied = copy_database(from, &unfinished)
        .and_then(|()| Ok(fs::rename(&unfinished, to)?))
        .and_then(|()| sync_folder(to));
    if copied.is_err() {
        remove_library(&unfinished);
    }
    copied
}

/// One SQLite transaction on `to`: it lands entirely or not at all, even when
/// other connections have `to` open.
fn copy_database(from: &Path, to: &Path) -> Result<(), FicflowError> {
    let from = Connection::open(from)?;
    let mut to = Connection::open(to)?;
    let mut copied = copy_all_pages(&from, &mut to);
    if let Err(err) = &copied
        && matches!(
            err.sqlite_error_code(),
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
        )
    {
        // Lets SQLite overwrite a file too damaged for it to read.
        to.set_db_config(DbConfig::SQLITE_DBCONFIG_RESET_DATABASE, true)?;
        copied = copy_all_pages(&from, &mut to);
    }
    Ok(copied?)
}

fn copy_all_pages(from: &Connection, to: &mut Connection) -> rusqlite::Result<()> {
    let copy = Backup::new(from, to)?;
    let deadline = Instant::now() + LOCK_TIMEOUT;
    while copy.step(-1)? != StepResult::Done {
        if Instant::now() > deadline {
            return Err(rusqlite::Error::SqliteFailure(
                ffi::Error::new(ffi::SQLITE_BUSY),
                Some("the library is in use".into()),
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

// Unlike `fs::copy`, doesn't carry over a read-only flag.
fn copy_contents(from: &Path, to: &Path) -> io::Result<()> {
    io::copy(&mut fs::File::open(from)?, &mut fs::File::create(to)?)?;
    Ok(())
}

// The old copy is deleted right after a move, so the new name must survive a
// power cut.
#[cfg(unix)]
fn sync_folder(file: &Path) -> Result<(), FicflowError> {
    match file.parent() {
        Some(folder) if folder != Path::new("") => Ok(fs::File::open(folder)?.sync_all()?),
        _ => Ok(()),
    }
}

#[cfg(not(unix))]
fn sync_folder(_file: &Path) -> Result<(), FicflowError> {
    Ok(())
}

fn remove_library(path: &Path) {
    for file in [
        path.to_path_buf(),
        sidecar(path, "-wal"),
        sidecar(path, "-shm"),
    ] {
        if let Err(err) = fs::remove_file(&file)
            && err.kind() != io::ErrorKind::NotFound
        {
            log::warn!("couldn't delete {}: {err}", file.display());
        }
    }
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
