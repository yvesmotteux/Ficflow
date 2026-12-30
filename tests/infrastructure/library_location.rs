use rusqlite::Connection;
use std::error::Error;
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::Path;
use tempfile::TempDir;

use crate::common::{assertions, fixtures};

#[cfg(test)]
mod tests {
    use ficflow::infrastructure::persistence::database::connection::{
        move_library_into, open_configured_db, restore_backup,
    };

    use super::*;

    #[test]
    fn restore_overwrites_current_with_backup_and_clears_sidecars() -> Result<(), Box<dyn Error>> {
        let backup_dir = TempDir::new()?;
        let backup = backup_dir.path().join("backup.db");
        let backup_conn = open_configured_db(&backup)?;
        let fic = fixtures::given_sample_fanfiction(42, "Backed-up Fic");
        fixtures::when_fanfiction_added_to_db(&backup_conn, &fic)?;
        drop(backup_conn);

        let current_dir = TempDir::new()?;
        let current = current_dir.path().join("fanfictions.db");
        let current_conn = open_configured_db(&current)?;
        let other = fixtures::given_sample_fanfiction(7, "Current Fic");
        fixtures::when_fanfiction_added_to_db(&current_conn, &other)?;
        drop(current_conn);
        fs::write(current_dir.path().join("fanfictions.db-wal"), b"stale")?;

        restore_backup(&backup, &current)?;

        assert!(!current_dir.path().join("fanfictions.db-wal").exists());
        let restored = open_configured_db(&current)?;
        assertions::then_fanfiction_was_added(&restored, &fic)?;
        assertions::then_fanfiction_was_deleted(&restored, other.id)?;
        Ok(())
    }

    fn fic_ids(conn: &Connection) -> Vec<u64> {
        let mut statement = conn
            .prepare("SELECT id FROM fanfiction ORDER BY id")
            .unwrap();
        let ids = statement.query_map([], |row| row.get(0)).unwrap();
        ids.map(Result::unwrap).collect()
    }

    fn add_fics(conn: &Connection, ids: RangeInclusive<u64>) {
        for id in ids {
            let fic = fixtures::given_sample_fanfiction(id, &format!("Fic {id}"));
            fixtures::when_fanfiction_added_to_db(conn, &fic).unwrap();
        }
    }

    #[test]
    fn restoring_while_the_library_is_open_leaves_exactly_the_backup() -> Result<(), Box<dyn Error>>
    {
        for (earlier, this_session) in [(0, 5), (300, 5), (300, 0)] {
            let dir = TempDir::new()?;
            let library = dir.path().join("library.db");
            let backup = dir.path().join("backup.db");
            let conn = open_configured_db(&library)?;
            add_fics(&conn, 1..=20);
            drop(conn);
            fs::copy(&library, &backup)?;
            let conn = open_configured_db(&library)?;
            add_fics(&conn, 101..=100 + earlier);
            drop(conn);

            let window = open_configured_db(&library)?;
            let worker = open_configured_db(&library)?;
            add_fics(&window, 1001..=1000 + this_session);
            restore_backup(&backup, &library)?;
            window.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            drop(worker);
            drop(window);

            let case = format!("{earlier} earlier, {this_session} this session");
            let reopened = open_configured_db(&library).expect(&case);
            assert_eq!(fic_ids(&reopened), (1..=20).collect::<Vec<_>>(), "{case}");
        }
        Ok(())
    }

    fn given_library(path: &Path, ids: RangeInclusive<u64>) {
        add_fics(&open_configured_db(path).unwrap(), ids);
    }

    fn files_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_unusable_backup_leaves_the_open_library_untouched() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new()?;
        let good = dir.path().join("good.db");
        given_library(&good, 1..=200);

        let text = dir.path().join("text.db");
        fs::write(
            &text,
            "not a library, but long enough to have a header".repeat(50),
        )?;
        let empty = dir.path().join("empty.db");
        fs::write(&empty, "")?;
        let truncated = dir.path().join("truncated.db");
        fs::write(&truncated, &fs::read(&good)?[..40_960])?;
        let other_app = dir.path().join("other_app.db");
        Connection::open(&other_app)?.execute_batch("CREATE TABLE songs (id INTEGER);")?;
        let newer = dir.path().join("newer.db");
        fs::copy(&good, &newer)?;
        Connection::open(&newer)?.pragma_update(None, "user_version", 999)?;
        let missing = dir.path().join("missing.db");

        let library_dir = TempDir::new()?;
        let library = library_dir.path().join("library.db");
        let open = open_configured_db(&library)?;
        add_fics(&open, 301..=305);
        for backup in [&text, &empty, &truncated, &other_app, &newer, &missing] {
            assert!(restore_backup(backup, &library).is_err(), "{backup:?}");
            assert_eq!(fic_ids(&open), (301..=305).collect::<Vec<_>>());
        }
        add_fics(&open, 306..=306);
        drop(open);

        assert_eq!(files_in(library_dir.path()), ["library.db"]);
        let reopened = open_configured_db(&library)?;
        assert_eq!(fic_ids(&reopened), (301..=306).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn a_read_only_backup_gives_a_library_that_can_be_changed() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new()?;
        let backup = dir.path().join("backup.db");
        given_library(&backup, 1..=3);
        let mut permissions = fs::metadata(&backup)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&backup, permissions)?;
        let library = dir.path().join("library.db");
        given_library(&library, 4..=4);

        restore_backup(&backup, &library)?;

        given_library(&library, 5..=5);
        assert_eq!(fic_ids(&open_configured_db(&library)?), [1, 2, 3, 5]);
        Ok(())
    }

    #[test]
    fn a_backup_copied_with_its_pending_changes_is_restored_whole() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new()?;
        let source = dir.path().join("source.db");
        let backup = dir.path().join("backup.db");
        let library = dir.path().join("library.db");
        let open = open_configured_db(&source)?;
        add_fics(&open, 1..=3);
        fs::copy(&source, &backup)?;
        fs::copy(
            dir.path().join("source.db-wal"),
            dir.path().join("backup.db-wal"),
        )?;
        given_library(&library, 9..=9);
        let backup_before = fs::read(&backup)?;

        restore_backup(&backup, &library)?;

        assert_eq!(fic_ids(&open_configured_db(&library)?), [1, 2, 3]);
        assert_eq!(fs::read(&backup)?, backup_before);
        assert!(dir.path().join("backup.db-wal").exists());
        Ok(())
    }

    #[test]
    fn a_damaged_library_can_be_restored() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new()?;
        let backup = dir.path().join("backup.db");
        given_library(&backup, 1..=20);
        let sound = dir.path().join("sound.db");
        given_library(&sound, 1..=200);
        let sound = fs::read(&sound)?;

        let mut no_header = sound.clone();
        no_header[..100].fill(7);
        let mut no_schema = sound.clone();
        no_schema[100..4096].fill(7);
        for (name, content) in [
            ("no_header", no_header),
            ("no_schema", no_schema),
            ("truncated", sound[..40_960].to_vec()),
        ] {
            let library = dir.path().join(name);
            fs::write(&library, content)?;

            restore_backup(&backup, &library).expect(name);

            let reopened = open_configured_db(&library).expect(name);
            assert_eq!(fic_ids(&reopened), (1..=20).collect::<Vec<_>>(), "{name}");
        }
        Ok(())
    }

    #[test]
    fn moving_the_library_takes_its_pending_changes_along() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new()?;
        let source = dir.path().join("source.db");
        let open = open_configured_db(&source)?;
        add_fics(&open, 1..=3);
        let old_dir = TempDir::new()?;
        let library = old_dir.path().join("library.db");
        fs::copy(&source, &library)?;
        fs::copy(
            dir.path().join("source.db-wal"),
            old_dir.path().join("library.db-wal"),
        )?;
        let new_dir = TempDir::new()?;
        let folder = new_dir.path().join("nested").join("deeper");

        let mut remembered = None;
        let moved = move_library_into(&library, &folder, |target| {
            assert!(library.exists() && target.exists());
            remembered = Some(target.to_path_buf());
            Ok(())
        })?;

        assert_eq!(moved, folder.join("library.db"));
        assert_eq!(remembered, Some(moved.clone()));
        assert!(files_in(old_dir.path()).is_empty());
        assert_eq!(files_in(&folder), ["library.db"]);
        assert_eq!(fic_ids(&open_configured_db(&moved)?), [1, 2, 3]);
        Ok(())
    }

    #[test]
    fn a_move_that_cannot_be_remembered_changes_nothing() -> Result<(), Box<dyn Error>> {
        let old_dir = TempDir::new()?;
        let library = old_dir.path().join("library.db");
        given_library(&library, 1..=3);
        let new_dir = TempDir::new()?;

        let moved = move_library_into(&library, new_dir.path(), |_| {
            Err(io::Error::other("the settings can't be saved"))
        });

        assert!(moved.is_err());
        assert!(files_in(new_dir.path()).is_empty());
        assert_eq!(fic_ids(&open_configured_db(&library)?), [1, 2, 3]);
        Ok(())
    }
}
