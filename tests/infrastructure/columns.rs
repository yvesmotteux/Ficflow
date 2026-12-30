#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use ficflow::domain::columns::{
        ColumnKey, ColumnOps, ColumnSetup, LibraryTab, SortDirection, SortPref,
    };
    use ficflow::domain::fanfiction::ReadingStatus;
    use ficflow::domain::shelf::ShelfOps;
    use ficflow::infrastructure::{SqliteRepository, open_configured_db};

    use crate::common::fixtures;

    fn setup(columns: &[ColumnKey], sorted_by: ColumnKey) -> ColumnSetup {
        ColumnSetup {
            columns: columns.to_vec(),
            sort: SortPref {
                column: sorted_by,
                direction: SortDirection::Ascending,
            },
        }
    }

    #[test]
    fn every_kind_of_tab_keeps_its_columns_in_the_library() {
        let (conn, db_path, _dir) = fixtures::given_test_database();
        let repo = SqliteRepository::new(&conn);
        let shelf = LibraryTab::Shelf(repo.create_shelf("Long fics", None).unwrap().id);
        let mut expected = HashMap::from([
            (
                LibraryTab::AllFics,
                setup(&ColumnKey::ALL, ColumnKey::Title),
            ),
            (
                shelf,
                setup(&[ColumnKey::Words, ColumnKey::Title], ColumnKey::Words),
            ),
        ]);
        for status in ReadingStatus::ALL {
            expected.insert(LibraryTab::ByStatus(status), setup(&[], ColumnKey::Hits));
        }
        for (tab, setup) in &expected {
            repo.save_own_columns(*tab, setup).unwrap();
        }
        drop(conn);

        let conn = open_configured_db(&db_path).unwrap();
        let repo = SqliteRepository::new(&conn);
        assert_eq!(repo.list_own_columns().unwrap(), expected);

        let LibraryTab::Shelf(shelf_id) = shelf else {
            unreachable!()
        };
        repo.delete_shelf(shelf_id).unwrap();
        expected.remove(&shelf);
        assert_eq!(repo.list_own_columns().unwrap(), expected);
    }

    #[test]
    fn names_from_a_newer_version_are_skipped() {
        let (conn, _db_path, _dir) = fixtures::given_test_database();
        conn.execute_batch(
            r#"INSERT INTO own_columns VALUES
                ('all', '["Title","Mood","Words"]', 'Mood', 'Ascending'),
                ('status:Someday', '["Title"]', 'Title', 'Ascending'),
                ('author:12', '["Title"]', 'Title', 'Ascending');"#,
        )
        .unwrap();

        let setups = SqliteRepository::new(&conn).list_own_columns().unwrap();

        assert_eq!(
            setups,
            HashMap::from([(
                LibraryTab::AllFics,
                ColumnSetup {
                    columns: vec![ColumnKey::Title, ColumnKey::Words],
                    sort: SortPref::default(),
                }
            )])
        );
    }
}
