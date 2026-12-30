#[cfg(test)]
mod tests {
    use egui::PointerButton::{Primary, Secondary};
    use ficflow::domain::fanfiction::ReadingStatus;
    use ficflow::domain::shelf::AutoShelfCriteria;
    use ficflow::interfaces::gui::{ColumnKey, SortDirection, View};

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const OFFLINE: &str = "http://127.0.0.1:1";

    fn given_library_with_shelf() -> (GuiHarness, View) {
        let (conn, db_path, td) = fixtures::given_test_database();
        for (id, title) in [(1, "Alpha"), (2, "Beta")] {
            let fic = fixtures::given_sample_fanfiction(id, title);
            fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        }
        let mut h = GuiHarness::with_db(vec![OFFLINE.into()], conn, db_path, td);
        h.app.create_shelf("Long fics").unwrap();
        let shelf_id = h.app.shelves()[0].id;
        h.app.add_fic_to_shelf(1, shelf_id).unwrap();
        h.app.add_fic_to_shelf(2, shelf_id).unwrap();
        (h, View::Shelf(shelf_id))
    }

    fn columns_in(h: &mut GuiHarness, view: &View) -> Vec<ColumnKey> {
        h.app.open_view(view.clone());
        h.app.column_setup().columns
    }

    fn click(h: &mut GuiHarness, text: &str) -> Vec<String> {
        h.click_text(text, Primary)
    }

    #[test]
    fn tabs_share_their_columns_until_one_gets_its_own() {
        let (mut h, shelf) = given_library_with_shelf();
        let reading = View::ByStatus(ReadingStatus::InProgress);

        h.app.open_view(shelf.clone());
        click(&mut h, "Manage Columns");
        let shown = click(&mut h, "Words");
        assert!(!shown.contains(&"Manage Columns \u{25CF}".to_string()));
        for view in [&View::AllFics, &reading, &shelf] {
            assert!(columns_in(&mut h, view).contains(&ColumnKey::Words));
        }

        let shared = columns_in(&mut h, &shelf);
        let shown = click(&mut h, "Own columns for this shelf");
        assert!(shown.contains(&"Manage Columns \u{25CF}".to_string()));
        assert_eq!(h.app.column_setup().columns, shared);

        click(&mut h, "Author");
        click(&mut h, "Kudos");
        let own = columns_in(&mut h, &shelf);
        assert!(!own.contains(&ColumnKey::Author));
        assert_eq!(own.last(), Some(&ColumnKey::Kudos));
        for view in [&View::AllFics, &reading] {
            assert_eq!(columns_in(&mut h, view), shared);
        }

        h.app.open_view(reading.clone());
        click(&mut h, "Own columns for this tab");
        click(&mut h, "Hits");
        assert!(columns_in(&mut h, &reading).contains(&ColumnKey::Hits));
        assert_eq!(columns_in(&mut h, &View::AllFics), shared);
        assert_eq!(columns_in(&mut h, &shelf), own);

        h.restart(vec![OFFLINE.into()]);
        assert_eq!(columns_in(&mut h, &shelf), own);
        assert_eq!(columns_in(&mut h, &View::AllFics), shared);

        h.app.open_view(shelf.clone());
        click(&mut h, "Manage Columns \u{25CF}");
        click(&mut h, "Shared columns");
        assert_eq!(h.app.column_setup().columns, shared);
        h.restart(vec![OFFLINE.into()]);
        assert_eq!(columns_in(&mut h, &shelf), shared);
        assert!(columns_in(&mut h, &reading).contains(&ColumnKey::Hits));
    }

    #[test]
    fn sorting_a_shelf_with_its_own_columns_leaves_the_other_tabs_alone() {
        let (mut h, shelf) = given_library_with_shelf();
        h.app.open_view(shelf.clone());
        click(&mut h, "Title");
        h.app.open_view(View::AllFics);
        assert_eq!(h.app.sort().column, ColumnKey::Title);
        assert_eq!(h.app.visible_ids(), [2, 1]);

        h.app.open_view(shelf.clone());
        h.app.set_own_columns(true);
        assert_eq!(h.app.visible_ids(), [2, 1]);
        click(&mut h, "Title \u{25BC}");
        assert_eq!(h.app.visible_ids(), [1, 2]);
        h.app.open_view(View::AllFics);
        assert_eq!(h.app.visible_ids(), [2, 1]);
        click(&mut h, "Author");

        h.restart(vec![OFFLINE.into()]);
        assert_eq!(h.app.sort().column, ColumnKey::Author);
        h.app.open_view(shelf);
        assert_eq!(h.app.sort().column, ColumnKey::Title);
        assert_eq!(h.app.sort().direction, SortDirection::Ascending);
    }

    #[test]
    fn the_header_menu_says_which_columns_it_changes() {
        let (mut h, shelf) = given_library_with_shelf();
        h.app.open_view(shelf.clone());
        h.click_text("Author", Secondary);
        click(&mut h, "Remove from shared columns");
        assert!(!columns_in(&mut h, &View::AllFics).contains(&ColumnKey::Author));

        h.app.open_view(shelf.clone());
        h.click_text("Reads", Secondary);
        let shown = click(&mut h, "Manage Columns\u{2026}");
        assert!(shown.contains(&"Shared columns".to_string()));
        click(&mut h, "Own columns for this shelf");
        click(&mut h, "Manage Columns \u{25CF}");

        h.click_text("Reads", Secondary);
        click(&mut h, "Remove from this shelf");
        assert!(!h.app.column_setup().columns.contains(&ColumnKey::Reads));
        assert!(columns_in(&mut h, &View::AllFics).contains(&ColumnKey::Reads));

        h.app.open_view(View::AllFics);
        h.app.set_own_columns(true);
        let shown = h.click_text("Reads", Secondary);
        assert!(shown.contains(&"Remove from this tab".to_string()));
    }

    #[test]
    fn the_window_follows_the_open_tab_and_hides_elsewhere() {
        let (mut h, shelf) = given_library_with_shelf();
        h.app.open_view(shelf);
        let shown = click(&mut h, "Manage Columns");
        assert!(shown.contains(&"Own columns for this shelf".to_string()));

        h.app.open_view(View::Settings);
        h.step_n(2);
        assert!(h.find_text("Shared columns").is_none());

        h.app.open_view(View::AllFics);
        h.step_n(2);
        assert!(h.find_text("Own columns for this tab").is_some());
    }

    #[test]
    fn new_shelves_start_shared_and_deleted_ones_leave_nothing_behind() {
        let (mut h, shelf) = given_library_with_shelf();
        let View::Shelf(shelf_id) = shelf else {
            unreachable!()
        };
        h.app.open_view(shelf.clone());
        h.app.set_own_columns(true);
        h.app.change_columns(|setup| setup.columns.clear());

        h.app.create_shelf("Sub-shelf").unwrap();
        h.app
            .upsert_auto_shelf(None, "Auto", AutoShelfCriteria::default())
            .unwrap();
        for new in h.app.shelves().to_vec() {
            if new.id == shelf_id {
                continue;
            }
            if new.name == "Sub-shelf" {
                h.app.move_shelf(new.id, Some(shelf_id)).unwrap();
            }
            h.app.open_view(View::Shelf(new.id));
            assert!(!h.app.has_own_columns());
            assert!(!h.app.column_setup().columns.is_empty());
        }

        h.app.delete_shelf(shelf_id).unwrap();
        let left: i64 = h
            .conn
            .query_row("SELECT COUNT(*) FROM own_columns", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn own_columns_belong_to_the_library_they_were_made_in() {
        let (mut h, shelf) = given_library_with_shelf();
        h.app.open_view(shelf.clone());
        h.app.set_own_columns(true);
        h.app
            .change_columns(|setup| setup.set_visible(ColumnKey::Hits, true));
        let first_library = h.db_path.clone();

        let (_conn, other_library, _dir) = fixtures::given_test_database();
        h.db_path = other_library;
        h.restart(vec![OFFLINE.into()]);
        h.app.create_shelf("Unrelated").unwrap();
        assert!(!columns_in(&mut h, &shelf).contains(&ColumnKey::Hits));

        h.db_path = first_library;
        h.restart(vec![OFFLINE.into()]);
        assert!(columns_in(&mut h, &shelf).contains(&ColumnKey::Hits));
    }

    #[test]
    fn using_columns_everywhere_asks_first_and_replaces_every_other_choice() {
        let (mut h, shelf) = given_library_with_shelf();
        let reading = View::ByStatus(ReadingStatus::InProgress);
        h.app.open_view(View::AllFics);
        click(&mut h, "Manage Columns");
        click(&mut h, "Use these columns everywhere");
        assert!(h.find_text("Use everywhere").is_none());

        h.app.open_view(reading.clone());
        h.app.set_own_columns(true);
        h.app
            .change_columns(|setup| setup.set_visible(ColumnKey::Hits, true));
        h.app.open_view(shelf.clone());
        h.app.set_own_columns(true);
        h.app
            .change_columns(|setup| setup.columns = vec![ColumnKey::Words, ColumnKey::Title]);
        h.app.set_sort(ColumnKey::Words, SortDirection::Ascending);

        let shown = click(&mut h, "Use these columns everywhere");
        assert!(shown.contains(&"\u{2022} In Progress".to_string()));
        assert!(!shown.contains(&"\u{2022} Long fics".to_string()));
        click(&mut h, "Cancel");
        assert!(columns_in(&mut h, &reading).contains(&ColumnKey::Hits));

        h.app.open_view(shelf.clone());
        click(&mut h, "Use these columns everywhere");
        h.app.open_view(View::AllFics);
        click(&mut h, "Use everywhere");

        h.restart(vec![OFFLINE.into()]);
        for view in [&View::AllFics, &reading, &shelf] {
            let columns = columns_in(&mut h, view);
            assert_eq!(columns, [ColumnKey::Words, ColumnKey::Title]);
            assert_eq!(h.app.sort().column, ColumnKey::Words);
            assert!(!h.app.has_own_columns());
        }
    }

    #[test]
    fn a_long_shelf_name_leaves_the_header_buttons_in_reach() {
        let (mut h, _) = given_library_with_shelf();
        let name = "Everything to reread one rainy weekend ".repeat(4);
        h.app.create_shelf(&name).unwrap();
        let shelf = h.app.shelves().iter().find(|s| s.name != "Long fics");
        let view = View::Shelf(shelf.unwrap().id);
        for (width, opens) in [(1100.0, true), (700.0, false), (450.0, true)] {
            h.step_with_input(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.0),
                )),
                ..Default::default()
            });
            h.app.open_view(view.clone());
            let button = if width > 1000.0 {
                "Manage Columns"
            } else {
                "\u{2261}"
            };
            let shown = click(&mut h, button);
            assert_eq!(shown.contains(&"Shared columns".to_string()), opens);
        }
    }
}
