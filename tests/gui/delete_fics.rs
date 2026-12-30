#[cfg(test)]
mod tests {
    use egui::Key;
    use egui::PointerButton::Primary;
    use ficflow::application::{add_to_shelf::add_to_shelf, create_shelf::create_shelf};
    use ficflow::domain::fanfiction::{FanfictionOps, ReadingStatus};
    use ficflow::domain::shelf::{AutoShelfCriteria, Clause, ClauseLogic};
    use ficflow::infrastructure::SqliteRepository;
    use ficflow::interfaces::gui::View;

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const DETAILS_DELETE: &str = "\u{1F5D1}  Delete Fic";
    const BAR_DELETE: &str = "\u{1F5D1}";

    fn library() -> GuiHarness {
        let (conn, db_path, td) = fixtures::given_test_database();
        for (id, title) in [(101, "Alpha"), (102, "Beta"), (103, "Gamma")] {
            let fic = fixtures::given_sample_fanfiction(id, title);
            fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        }
        let repo = SqliteRepository::new(&conn);
        let shelf = create_shelf(&repo, "Favourites", None).unwrap();
        add_to_shelf(&repo, 101, shelf.id).unwrap();
        add_to_shelf(&repo, 102, shelf.id).unwrap();

        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step();
        h
    }

    fn save_epub(h: &GuiHarness, fic_id: u64) -> std::path::PathBuf {
        std::fs::create_dir_all(h.epub_dir()).unwrap();
        let path = h.epub_dir().join(format!("{fic_id}.epub"));
        std::fs::write(&path, b"epub").unwrap();
        path
    }

    fn remaining(h: &GuiHarness) -> Vec<u64> {
        let repo = SqliteRepository::new(&h.conn);
        let mut ids: Vec<u64> = repo
            .list_fanfictions()
            .unwrap()
            .iter()
            .map(|f| f.id)
            .collect();
        ids.sort();
        ids
    }

    fn errors(screen: &[String]) -> Vec<&String> {
        screen
            .iter()
            .filter(|text| text.starts_with("Couldn't") || text.ends_with("failed"))
            .collect()
    }

    fn assert_clean_delete(screen: &[String], success: &str) {
        assert_eq!(errors(screen), Vec::<&String>::new());
        assert!(screen.iter().any(|text| text == success), "{screen:?}");
    }

    #[test]
    fn details_panel_button_deletes_a_fic_and_its_epub_without_an_error() {
        let mut h = library();
        let epub = save_epub(&h, 101);
        h.click_text("Alpha", Primary);

        let screen = h.click_text(DETAILS_DELETE, Primary);

        assert_clean_delete(&screen, "Fanfiction deleted");
        assert_eq!(remaining(&h), vec![102, 103]);
        assert!(!epub.exists());
    }

    #[test]
    fn delete_key_on_a_searched_fic_without_an_epub_shows_no_error() {
        let mut h = library();
        h.app.set_search("Gamma");
        h.app.select_fic(103);
        h.step_with_key(Key::Delete);

        let screen = h.click_text("Delete", Primary);

        assert_clean_delete(&screen, "Fanfiction deleted");
        assert_eq!(remaining(&h), vec![101, 102]);
    }

    #[test]
    fn selection_bar_button_deletes_a_fic_without_an_error() {
        let mut h = library();
        h.click_text("Beta", Primary);
        h.click_text(BAR_DELETE, Primary);

        let screen = h.click_text("Delete", Primary);

        assert_clean_delete(&screen, "Fanfiction deleted");
        assert_eq!(remaining(&h), vec![101, 103]);
    }

    #[test]
    fn deleting_everywhere_from_a_shelf_shows_no_error() {
        let mut h = library();
        let shelf_id = h.app.shelves()[0].id;
        h.app.open_view(View::Shelf(shelf_id));
        h.click_text("Alpha", Primary);
        h.step_with_key(Key::Delete);

        let screen = h.click_text("Delete from Ficflow", Primary);

        assert_clean_delete(&screen, "Fanfiction deleted");
        assert_eq!(remaining(&h), vec![102, 103]);
        assert_eq!(h.app.shelf_count(shelf_id), 1);
    }

    #[test]
    fn deleting_a_fic_just_removed_from_the_open_shelf_shows_no_error() {
        let mut h = library();
        let shelf_id = h.app.shelves()[0].id;
        h.app.open_view(View::Shelf(shelf_id));
        h.click_text("Alpha", Primary);
        h.step_with_key(Key::Delete);
        let screen = h.click_text("Remove from \"Favourites\"", Primary);
        assert_eq!(errors(&screen), Vec::<&String>::new());

        let screen = h.click_text(DETAILS_DELETE, Primary);

        assert_clean_delete(&screen, "Fanfiction deleted");
        assert_eq!(remaining(&h), vec![102, 103]);
    }

    #[test]
    fn deleting_from_an_auto_shelf_shows_no_error() {
        let mut h = library();
        let criteria = AutoShelfCriteria {
            logic: ClauseLogic::And,
            clauses: vec![Clause::Status(ReadingStatus::PlanToRead)],
        };
        h.app.upsert_auto_shelf(None, "Planned", criteria).unwrap();
        let shelf_id = h
            .app
            .shelves()
            .iter()
            .find(|s| s.name == "Planned")
            .unwrap()
            .id;
        h.app.open_view(View::Shelf(shelf_id));
        h.click_text("Gamma", Primary);
        h.step_with_key(Key::Delete);

        let screen = h.click_text("Delete", Primary);

        assert_clean_delete(&screen, "Fanfiction deleted");
        assert_eq!(remaining(&h), vec![101, 102]);
        assert_eq!(h.app.shelf_count(shelf_id), 2);
    }

    #[test]
    fn deleting_several_fics_at_once_shows_no_error() {
        let mut h = library();
        h.app.select_fics(&[101, 103]);
        h.step_with_key(Key::Delete);

        let screen = h.click_text("Delete", Primary);

        assert_clean_delete(&screen, "Deleted 2 fanfictions");
        assert_eq!(remaining(&h), vec![102]);
    }

    #[test]
    fn a_delete_that_fails_is_still_reported_and_keeps_the_fic() {
        let mut h = library();
        h.conn
            .execute_batch(
                "CREATE TRIGGER keep_alpha BEFORE UPDATE OF deleted_at ON fanfiction \
                 WHEN OLD.id = 101 BEGIN SELECT RAISE(FAIL, 'locked'); END",
            )
            .unwrap();
        h.click_text("Alpha", Primary);

        let screen = h.click_text(DETAILS_DELETE, Primary);

        assert_eq!(errors(&screen), vec!["Couldn't delete the fanfiction"]);
        assert_eq!(remaining(&h), vec![101, 102, 103]);
    }
}
