use crate::error::FicflowError;
use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};

pub fn run_migrations(conn: &mut Connection) -> Result<(), FicflowError> {
    let migrations = Migrations::new(vec![
        M::up(
            r#"
            CREATE TABLE IF NOT EXISTS fanfiction (
                id INTEGER PRIMARY KEY,
                title TEXT NOT NULL,
                authors TEXT NOT NULL,
                categories TEXT,
                chapters_total INTEGER,
                chapters_published INTEGER NOT NULL,
                characters TEXT,
                complete BOOLEAN NOT NULL,
                fandoms TEXT NOT NULL,
                hits INTEGER NOT NULL,
                kudos INTEGER NOT NULL,
                language TEXT NOT NULL,
                rating TEXT NOT NULL,
                relationships TEXT,
                restricted BOOLEAN NOT NULL,
                summary TEXT NOT NULL,
                tags TEXT,
                warnings TEXT NOT NULL,
                words INTEGER NOT NULL,
                date_published TEXT NOT NULL,
                date_updated TEXT NOT NULL,
                last_chapter_read INTEGER,
                reading_status TEXT NOT NULL,
                read_count INTEGER NOT NULL,
                user_rating INTEGER,
                personal_note TEXT,
                last_checked_date TEXT NOT NULL
            )
        "#,
        ),
        M::up(
            r#"
            CREATE TABLE IF NOT EXISTS shelf (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                name       TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS fic_shelf (
                fic_id   INTEGER NOT NULL REFERENCES fanfiction(id) ON DELETE CASCADE,
                shelf_id INTEGER NOT NULL REFERENCES shelf(id)      ON DELETE CASCADE,
                added_at TEXT NOT NULL,
                PRIMARY KEY (fic_id, shelf_id)
            );
        "#,
        ),
        M::up(
            r#"
            ALTER TABLE fanfiction ADD COLUMN deleted_at TEXT;
            ALTER TABLE shelf      ADD COLUMN deleted_at TEXT;
        "#,
        ),
        M::up(
            r#"
            ALTER TABLE shelf ADD COLUMN parent_shelf_id INTEGER REFERENCES shelf(id);
            CREATE INDEX IF NOT EXISTS idx_shelf_parent ON shelf(parent_shelf_id);
        "#,
        ),
        M::up(
            r#"
            ALTER TABLE shelf ADD COLUMN pinned BOOLEAN NOT NULL DEFAULT 0;
        "#,
        ),
        M::up(
            r#"
            ALTER TABLE shelf ADD COLUMN kind TEXT NOT NULL DEFAULT 'normal';
            ALTER TABLE shelf ADD COLUMN auto_criteria TEXT;
        "#,
        ),
        M::up(
            r#"
            CREATE TABLE inbox_message (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                content TEXT NOT NULL,
                created_at TEXT NOT NULL,
                read_at TEXT
            );
        "#,
        ),
        M::up(
            r#"
            CREATE TABLE series (
                id INTEGER PRIMARY KEY,
                title TEXT NOT NULL,
                authors TEXT NOT NULL,
                description TEXT,
                notes TEXT,
                date_begun TEXT,
                date_updated TEXT,
                words INTEGER NOT NULL,
                works_count INTEGER NOT NULL,
                complete BOOLEAN NOT NULL,
                bookmarks INTEGER NOT NULL,
                last_checked_date TEXT NOT NULL,
                deleted_at TEXT
            );
            CREATE TABLE series_work (
                series_id INTEGER NOT NULL REFERENCES series(id) ON DELETE CASCADE,
                work_id INTEGER NOT NULL,
                part INTEGER NOT NULL,
                title TEXT NOT NULL,
                authors TEXT NOT NULL,
                PRIMARY KEY (series_id, work_id)
            );
            CREATE INDEX idx_series_work_work ON series_work(work_id);
        "#,
        ),
        M::up(
            r#"
            ALTER TABLE fanfiction ADD COLUMN removed_from_ao3 BOOLEAN NOT NULL DEFAULT 0;
        "#,
        ),
        M::up(
            r#"
            CREATE TABLE subscription (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                target TEXT NOT NULL,
                created_at TEXT NOT NULL,
                last_checked_at TEXT,
                newest_seen TEXT,
                seen_ids TEXT,
                UNIQUE (kind, target)
            );
        "#,
        ),
        M::up(
            r#"
            ALTER TABLE subscription ADD COLUMN title TEXT;
        "#,
        ),
        M::up(
            r#"
            ALTER TABLE series ADD COLUMN hidden_by_user BOOLEAN NOT NULL DEFAULT 0;
        "#,
        ),
    ]);

    migrations.to_latest(conn)?;

    Ok(())
}
