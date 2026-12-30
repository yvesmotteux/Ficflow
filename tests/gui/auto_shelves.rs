//! Auto-shelves: live-computed membership, never backed by `fic_shelf`.

#[cfg(test)]
mod tests {
    use egui::PointerButton::{Primary, Secondary};
    use ficflow::domain::fanfiction::ReadingStatus;
    use ficflow::domain::shelf::ShelfOps;
    use ficflow::domain::shelf::{AutoShelfCriteria, Clause, ClauseLogic, ShelfKind};
    use ficflow::infrastructure::SqliteRepository;
    use ficflow::interfaces::gui::View;

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    #[test]
    fn auto_shelf_membership_and_count_track_matching_fics_with_no_fic_shelf_rows() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut alpha = fixtures::given_sample_fanfiction(601, "Alpha");
        alpha.fandoms = vec!["Star Wars".to_string()];
        let mut beta = fixtures::given_sample_fanfiction(602, "Beta");
        beta.fandoms = vec!["Star Trek".to_string()];
        let mut gamma = fixtures::given_sample_fanfiction(603, "Gamma");
        gamma.fandoms = vec!["Star Trek".to_string()];
        gamma.reading_status = ReadingStatus::Read;
        fixtures::when_fanfiction_added_to_db(&conn, &alpha).unwrap();
        fixtures::when_fanfiction_added_to_db(&conn, &beta).unwrap();
        fixtures::when_fanfiction_added_to_db(&conn, &gamma).unwrap();

        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);

        // "Star Trek fics OR Read fics" — Beta matches via fandom, Gamma
        // matches via both, Alpha matches neither.
        let criteria = AutoShelfCriteria {
            logic: ClauseLogic::Or,
            clauses: vec![
                Clause::Fandom("Star Trek".to_string()),
                Clause::Status(ReadingStatus::Read),
            ],
        };
        h.app
            .upsert_auto_shelf(None, "Trek & Read", criteria)
            .expect("valid auto-shelf");
        let shelf_id = h.app.shelves()[0].id;

        assert_eq!(h.app.shelf_count(shelf_id), 2);

        h.app.open_view(View::Shelf(shelf_id));
        h.step();
        let mut visible = h.app.visible_ids();
        visible.sort();
        assert_eq!(visible, vec![602, 603]);

        // No fic_shelf rows were ever written for this shelf.
        let repo = SqliteRepository::new(&h.conn);
        assert!(repo.list_fics_in_shelf(shelf_id).unwrap().is_empty());

        // A second auto-shelf whose match depends solely on status, so a
        // plain `set_status` call (the only field-editing method the
        // harness can drive without a fic re-fetch) can flip it out of
        // membership and prove the cache reacts on the next mutation,
        // same as normal-shelf membership does.
        let status_only = AutoShelfCriteria {
            logic: ClauseLogic::And,
            clauses: vec![Clause::Status(ReadingStatus::Read)],
        };
        h.app
            .upsert_auto_shelf(None, "Read", status_only)
            .expect("valid auto-shelf");
        let status_shelf_id = h
            .app
            .shelves()
            .iter()
            .find(|s| s.name == "Read")
            .unwrap()
            .id;
        assert_eq!(h.app.shelf_count(status_shelf_id), 1);

        h.app
            .set_status(gamma.id, ReadingStatus::PlanToRead)
            .unwrap();

        assert_eq!(h.app.shelf_count(status_shelf_id), 0);
        h.app.open_view(View::Shelf(status_shelf_id));
        h.step();
        assert!(h.app.visible_ids().is_empty());
    }

    #[test]
    fn add_fic_to_shelf_rejects_auto_shelf() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let fic = fixtures::given_sample_fanfiction(701, "Solo");
        fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);

        let criteria = AutoShelfCriteria {
            logic: ClauseLogic::And,
            clauses: vec![Clause::Tag("Tag 1".to_string())],
        };
        h.app.upsert_auto_shelf(None, "Auto", criteria).unwrap();
        let shelf_id = h.app.shelves()[0].id;

        let repo = SqliteRepository::new(&h.conn);
        let err = repo.add_fic_to_shelf(701, shelf_id).unwrap_err();
        assert!(matches!(err, ficflow::error::FicflowError::InvalidInput(_)));
    }

    #[test]
    fn nesting_a_shelf_under_an_auto_shelf_is_rejected() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);

        let criteria = AutoShelfCriteria {
            logic: ClauseLogic::And,
            clauses: vec![Clause::Tag("Tag 1".to_string())],
        };
        h.app.upsert_auto_shelf(None, "Auto", criteria).unwrap();
        let auto_id = h.app.shelves()[0].id;

        let repo = SqliteRepository::new(&h.conn);
        let err = repo.create_shelf("Child", Some(auto_id)).unwrap_err();
        assert!(matches!(err, ficflow::error::FicflowError::InvalidInput(_)));
    }

    #[test]
    fn auto_shelf_criteria_round_trips_through_reload() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);

        let criteria = AutoShelfCriteria {
            logic: ClauseLogic::Or,
            clauses: vec![
                Clause::Fandom("Star Trek".to_string()),
                Clause::Author("Test Author".to_string()),
            ],
        };
        h.app
            .upsert_auto_shelf(None, "Round Trip", criteria.clone())
            .unwrap();
        let shelf_id = h.app.shelves()[0].id;

        let repo = SqliteRepository::new(&h.conn);
        let reloaded = repo.get_shelf_by_id(shelf_id).unwrap();
        match reloaded.kind {
            ficflow::domain::shelf::ShelfKind::Auto(loaded) => assert_eq!(loaded, criteria),
            ficflow::domain::shelf::ShelfKind::Normal => panic!("expected an auto-shelf"),
        }
    }

    #[test]
    fn editing_auto_shelf_criteria_updates_persisted_criteria_and_live_membership() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut wars = fixtures::given_sample_fanfiction(801, "Wars Fic");
        wars.fandoms = vec!["Star Wars".to_string()];
        let mut trek = fixtures::given_sample_fanfiction(802, "Trek Fic");
        trek.fandoms = vec!["Star Trek".to_string()];
        fixtures::when_fanfiction_added_to_db(&conn, &wars).unwrap();
        fixtures::when_fanfiction_added_to_db(&conn, &trek).unwrap();

        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);

        let initial = AutoShelfCriteria {
            logic: ClauseLogic::Or,
            clauses: vec![Clause::Fandom("Star Wars".to_string())],
        };
        h.app.upsert_auto_shelf(None, "Editable", initial).unwrap();
        let shelf_id = h.app.shelves()[0].id;
        assert_eq!(h.app.shelf_count(shelf_id), 1);

        // The single upsert also lets the same edit rename the shelf.
        let updated = AutoShelfCriteria {
            logic: ClauseLogic::Or,
            clauses: vec![Clause::Fandom("Star Trek".to_string())],
        };
        h.app
            .upsert_auto_shelf(Some(shelf_id), "Renamed", updated.clone())
            .unwrap();

        assert_eq!(h.app.shelf_count(shelf_id), 1);
        h.app.open_view(View::Shelf(shelf_id));
        h.step();
        assert_eq!(h.app.visible_ids(), vec![802]);

        let repo = SqliteRepository::new(&h.conn);
        let reloaded = repo.get_shelf_by_id(shelf_id).unwrap();
        assert_eq!(reloaded.name, "Renamed");
        match reloaded.kind {
            ficflow::domain::shelf::ShelfKind::Auto(loaded) => assert_eq!(loaded, updated),
            ficflow::domain::shelf::ShelfKind::Normal => panic!("expected an auto-shelf"),
        }
    }

    #[test]
    fn blank_name_defaults_to_unnamed_instead_of_blocking_creation() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);

        let criteria = AutoShelfCriteria {
            logic: ClauseLogic::And,
            clauses: vec![Clause::Tag("Tag 1".to_string())],
        };
        h.app
            .upsert_auto_shelf(None, "   ", criteria)
            .expect("blank name should not block creation");
        assert_eq!(h.app.shelves()[0].name, "Unnamed");
    }

    #[test]
    fn auto_shelves_are_excluded_from_manual_assignment() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);

        h.app.create_shelf("Curated").unwrap();
        let criteria = AutoShelfCriteria {
            logic: ClauseLogic::And,
            clauses: vec![Clause::Tag("Tag 1".to_string())],
        };
        h.app.upsert_auto_shelf(None, "Auto", criteria).unwrap();

        let assignable = h.app.assignable_shelves();
        assert_eq!(assignable.len(), 1);
        assert_eq!(assignable[0].name, "Curated");
    }

    fn assert_shows(texts: &[String], expected: &str) {
        assert!(
            texts.iter().any(|text| text == expected),
            "{expected:?} is not on screen: {texts:?}"
        );
    }

    #[test]
    fn auto_shelf_from_a_fandom_can_be_narrowed_to_the_exact_name() {
        let (conn, db_path, td) = fixtures::given_test_database();
        for (id, fandom) in [
            (901, "Zootopia (2016)"),
            (902, "Zootopia"),
            (903, "Zootopia (Disney Movies)"),
            (904, "Zootopia 2 (2025)"),
            (905, "Star Trek"),
        ] {
            let mut fic = fixtures::given_sample_fanfiction(id, &format!("Fic {id}"));
            fic.fandoms = vec![fandom.to_string()];
            fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        }
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.app.select_fic(901);
        h.step_n(2);

        h.click_text("Zootopia (2016)", Secondary);
        let editor = h.click_text("Create auto-shelf from this tag", Primary);
        assert_shows(&editor, "contains");
        assert_shows(
            &editor,
            "Catches 4 names in your library: Zootopia, Zootopia (2016), Zootopia (Disney Movies) +1 more",
        );
        assert_shows(&editor, "\u{2715}");
        assert_shows(&editor, "Still needed: a name");
        h.type_text("Zoo");
        h.click_text("Create", Primary);
        let shelf = h.app.shelves()[0].clone();
        assert_eq!(h.app.shelf_count(shelf.id), 4);

        h.click_text(&shelf.name, Secondary);
        h.click_text("Edit criteria", Primary);
        h.click_text("contains", Primary);
        let editor = h.click_text("is exactly", Primary);
        assert_shows(&editor, "Catches 1 name in your library: Zootopia");
        h.click_text("Save", Primary);
        assert_eq!(h.app.shelf_count(shelf.id), 1);

        h.click_text(&shelf.name, Secondary);
        let editor = h.click_text("Edit criteria", Primary);
        assert_shows(&editor, "is exactly");
    }

    #[test]
    fn auto_shelf_from_an_additional_tag_keeps_the_full_tag_and_offers_no_choice() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut fic = fixtures::given_sample_fanfiction(911, "Solo");
        fic.tags = Some(vec!["Alternate Universe - Canon Divergence".to_string()]);
        fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.app.select_fic(911);
        h.step_n(2);

        h.click_text("Alternate Universe - Canon Divergence", Secondary);
        let editor = h.click_text("Create auto-shelf from this tag", Primary);
        assert!(!editor.iter().any(|text| text == "contains"));
        h.type_text("Divergence");
        h.click_text("Create", Primary);
        let shelf_id = h.app.shelves()[0].id;
        assert_eq!(h.app.shelf_count(shelf_id), 1);
    }

    fn shelf_named(h: &GuiHarness, name: &str) -> u64 {
        let shelf = h.app.shelves().iter().find(|s| s.name == name);
        shelf.unwrap_or_else(|| panic!("no shelf {name:?}")).id
    }

    fn all_of(clauses: Vec<Clause>) -> AutoShelfCriteria {
        AutoShelfCriteria {
            logic: ClauseLogic::And,
            clauses,
        }
    }

    #[test]
    fn auto_shelf_based_on_a_shelf_follows_it_until_it_is_deleted() {
        let (conn, db_path, td) = fixtures::given_test_database();
        for id in 1..=3 {
            let mut fic = fixtures::given_sample_fanfiction(id, &format!("Fic {id}"));
            if id != 3 {
                fic.reading_status = ReadingStatus::Read;
            }
            fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        }
        let repo = SqliteRepository::new(&conn);
        let favourites = repo.create_shelf("Favourites", None).unwrap().id;
        let comfort = repo.create_shelf("Comfort", Some(favourites)).unwrap().id;
        repo.add_fic_to_shelf(1, comfort).unwrap();
        repo.add_fic_to_shelf(3, favourites).unwrap();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.app
            .upsert_auto_shelf(
                None,
                "Done",
                all_of(vec![Clause::Status(ReadingStatus::Read)]),
            )
            .unwrap();
        let done = shelf_named(&h, "Done");
        h.step_n(2);

        h.click_text("Done", Secondary);
        h.click_text("Edit criteria", Primary);
        h.click_text("+ Add rule", Primary);
        h.click_text("Tag", Primary);
        let editor = h.click_text("Shelf", Primary);
        assert_shows(&editor, "Choose a shelf");
        let list = h.click_text("Choose a shelf", Primary);
        assert_shows(&list, "Favourites \u{203A} Comfort");
        let editor = h.click_text("Favourites \u{203A} Comfort", Primary);
        assert_shows(&editor, "1 fanfiction in this shelf");
        h.click_text("Favourites \u{203A} Comfort", Primary);
        let editor = h.click_text("Favourites", Primary);
        assert_shows(&editor, "2 fanfictions in this shelf");
        h.click_text("Save", Primary);
        assert_eq!(h.app.shelf_count(done), 1);

        h.app
            .upsert_auto_shelf(None, "Chained", all_of(vec![Clause::Shelf(done)]))
            .unwrap();
        let chained = shelf_named(&h, "Chained");
        h.app.open_view(View::Shelf(chained));
        assert_eq!(h.app.visible_ids(), vec![1]);

        h.app.bulk_add_to_shelf(&[2], comfort);
        assert_eq!(h.app.shelf_count(done), 2);
        assert_eq!(h.app.shelf_count(chained), 2);
        assert_eq!(h.app.visible_ids().len(), 2);
        h.app.remove_fic_from_shelf(1, comfort).unwrap();
        assert_eq!(h.app.shelf_count(chained), 1);
        assert_eq!(h.app.visible_ids(), vec![2]);

        h.app.move_shelf(comfort, None).unwrap();
        assert_eq!(h.app.shelf_count(chained), 0);
        assert!(h.app.visible_ids().is_empty());
        h.app.move_shelf(comfort, Some(favourites)).unwrap();
        h.app.rename_shelf(favourites, "Best").unwrap();
        assert_eq!(h.app.visible_ids(), vec![2]);

        h.app.delete_shelf(favourites).unwrap();
        assert_eq!(h.app.shelf_count(done), 0);
        assert_eq!(h.app.shelf_count(chained), 0);
        assert!(h.app.visible_ids().is_empty());

        h.click_text("Done", Secondary);
        let editor = h.click_text("Edit criteria", Primary);
        assert_shows(&editor, "Deleted shelf");
        assert_shows(
            &editor,
            "This shelf was deleted, so this rule matches nothing",
        );
        h.click_text("Save", Primary);
        assert_eq!(h.app.shelf_count(done), 0);
        assert_eq!(
            h.app.shelves().iter().find(|s| s.id == done).unwrap().kind,
            ShelfKind::Auto(all_of(vec![
                Clause::Status(ReadingStatus::Read),
                Clause::Shelf(favourites),
            ]))
        );
    }

    #[test]
    fn shelf_picker_leaves_out_every_shelf_that_would_make_a_loop() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let repo = SqliteRepository::new(&conn);
        let source = repo.create_shelf("Source", None).unwrap().id;
        let auto = |name, clause| {
            repo.upsert_auto_shelf(None, name, None, all_of(vec![clause]))
                .unwrap()
                .id
        };
        let first = auto("First", Clause::Shelf(source));
        let second = auto("Second", Clause::Shelf(first));
        auto("Third", Clause::Shelf(second));
        auto("Unrelated", Clause::Status(ReadingStatus::Read));
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(2);

        h.click_text("First", Secondary);
        h.click_text("Edit criteria", Primary);
        let list = h.click_text("Source", Primary);
        assert_shows(&list, "\u{2699} Unrelated");
        for looping in ["First", "Second", "Third"] {
            let looping = format!("\u{2699} {looping}");
            assert!(!list.contains(&looping), "{looping} is offered: {list:?}");
        }
        h.click_text("\u{2699} Unrelated", Primary);
        h.click_text("Save", Primary);

        h.click_text("Third", Secondary);
        h.click_text("Edit criteria", Primary);
        let list = h.click_text("\u{2699} Second", Primary);
        assert_shows(&list, "\u{2699} First");
        assert!(!list.contains(&"\u{2699} Third".to_string()));
    }
}
