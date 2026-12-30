use crate::error::FicflowError;
use crate::infrastructure::persistence::database::migration::run_migrations;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, ffi};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

// SQLite writes two sidecar files next to the database in WAL mode; any move
// or delete of the database has to account for them.
const SIDECAR_SUFFIXES: [&str; 2] = ["-wal", "-shm"];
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

/// Moves the library file (and its `-wal`/`-shm` sidecars) from `from` to `to`.
/// On Linux a plain rename keeps a live connection's open descriptors valid
/// through the next restart; if the destination is on another filesystem the
/// rename fails, so we fall back to copy-then-remove.
pub fn relocate_library(from: &Path, to: &Path) -> Result<(), FicflowError> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    move_file(from, to)?;
    for suffix in SIDECAR_SUFFIXES {
        let from_sidecar = sidecar(from, suffix);
        if from_sidecar.exists() {
            move_file(&from_sidecar, &sidecar(to, suffix))?;
        }
    }
    Ok(())
}

/// Moves the library into `folder`, keeping its file name, and returns the new
/// path. A library already at that path is adopted as-is rather than overwritten,
/// and with no library yet there is nothing to move.
pub fn move_library_into(current: &Path, folder: &Path) -> Result<PathBuf, FicflowError> {
    let file_name = current.file_name().ok_or_else(|| {
        FicflowError::InvalidInput(format!("{} is not a library file", current.display()))
    })?;
    let target = folder.join(file_name);
    if target != current && !target.exists() && current.exists() {
        relocate_library(current, &target)?;
    }
    Ok(target)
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

fn move_file(from: &Path, to: &Path) -> Result<(), FicflowError> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        // Cross-device rename isn't allowed; copy then delete the original.
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            fs::copy(from, to)?;
            fs::remove_file(from)?;
            Ok(())
        }
        Err(err) => Err(err.into()),
    }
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
