//! The window that creates normal shelves and auto-shelves, and edits the latter.

#[cfg(test)]
mod tests {
    use egui::Key;
    use egui::PointerButton::{Primary, Secondary};
    use ficflow::domain::shelf::{AutoShelfCriteria, Clause, ClauseLogic, ShelfKind};
    use ficflow::interfaces::gui::Selection;

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const EMPTY_RULE: &str = "Type to see suggestions";

    fn library_with_fandoms(fandoms: &[&str]) -> GuiHarness {
        let (conn, db_path, td) = fixtures::given_test_database();
        for (id, fandom) in (1..).zip(fandoms) {
            let mut fic = fixtures::given_sample_fanfiction(id, &format!("Fic {id}"));
            fic.fandoms = vec![fandom.to_string()];
            fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        }
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.resize(1100.0, 700.0);
        h.step_n(2);
        h
    }

    fn open_form(h: &mut GuiHarness) -> Vec<String> {
        h.click_text("+", Primary)
    }

    fn shows(texts: &[String], expected: &str) -> bool {
        texts.iter().any(|text| text == expected)
    }

    fn assert_shows(texts: &[String], expected: &str) {
        assert!(shows(texts, expected), "no {expected:?} in {texts:?}");
    }

    fn assert_hides(texts: &[String], unexpected: &str) {
        assert!(!shows(texts, unexpected), "{unexpected:?} in {texts:?}");
    }

    fn all_of(clauses: Vec<Clause>) -> ShelfKind {
        ShelfKind::Auto(AutoShelfCriteria {
            logic: ClauseLogic::And,
            clauses,
        })
    }

    #[test]
    fn switching_kind_keeps_the_name_and_the_rules() {
        let mut h = library_with_fandoms(&["Star Trek"]);
        let form = open_form(&mut h);
        assert_shows(&form, "You choose which fics go on it.");
        assert_shows(&form, "Still needed: a name");
        assert_hides(&form, "+ Add rule");

        h.type_text("Space");
        let form = h.click_text("Auto-shelf", Primary);
        assert_shows(
            &form,
            "Fills itself with every fic that matches your rules.",
        );
        assert_shows(&form, "Space");
        assert_shows(&form, EMPTY_RULE);
        assert_shows(&form, "Still needed: at least one complete rule");
        assert_shows(&h.type_text(" trips"), "Space trips");

        h.click_text(EMPTY_RULE, Primary);
        h.type_text("Tag 1");
        let form = h.click_text("Normal shelf", Primary);
        assert_shows(&form, "Space trips");
        assert_hides(&form, "Tag 1");
        let form = h.click_text("Auto-shelf", Primary);
        assert_shows(&form, "Tag 1");
        assert!(!form.iter().any(|text| text.starts_with("Still needed")));

        h.click_text("Create", Primary);
        let shelves = h.app.shelves();
        assert_eq!(shelves.len(), 1);
        assert_eq!(shelves[0].name, "Space trips");
        assert_eq!(shelves[0].kind, all_of(vec![Clause::Tag("Tag 1".into())]));

        open_form(&mut h);
        h.type_text("By hand");
        let after = h.press_key(Key::Enter);
        assert_hides(&after, "Create shelf");
        let by_hand = h.app.shelves().iter().find(|s| s.name == "By hand");
        assert_eq!(by_hand.unwrap().kind, ShelfKind::Normal);
    }

    #[test]
    fn a_shelf_is_only_created_once_nothing_is_missing() {
        let mut h = library_with_fandoms(&["Star Trek"]);
        open_form(&mut h);
        let form = h.click_text("Auto-shelf", Primary);
        assert_shows(&form, "Still needed: a name and at least one complete rule");
        h.press_key(Key::Enter);
        h.click_text(EMPTY_RULE, Primary);
        let form = h.type_text("Tag 1");
        assert_shows(&form, "Still needed: a name");
        let form = h.click_text("Create", Primary);
        assert_shows(&form, "Create shelf");
        assert!(h.app.shelves().is_empty());

        h.click_text("+ Add rule", Primary);
        let form = h.type_text("Tag 2");
        assert_shows(&form, "Tag 1");
        assert_shows(&form, "Tag 2");
        h.click_text("+ Add rule", Primary);
        h.click_text("Auto-shelf", Primary);
        let form = h.type_text("Tagged");
        assert_shows(&form, "Unfinished rules will be left out");
        h.press_key(Key::Enter);
        assert_eq!(
            h.app.shelves()[0].kind,
            all_of(vec![
                Clause::Tag("Tag 1".into()),
                Clause::Tag("Tag 2".into())
            ])
        );
    }

    #[test]
    fn enter_and_escape_deal_with_the_suggestions_before_the_window() {
        let mut h = library_with_fandoms(&["Star Trek", "Star Wars"]);
        h.app.select_fic(1);
        h.click_text("Star Trek", Secondary);
        let form = h.click_text("Create auto-shelf from this tag", Primary);
        assert_shows(&form, "Create shelf");
        assert_shows(&form, "Still needed: a name");
        h.type_text("Stars");

        h.click_text("+ Add rule", Primary);
        h.click_text("Tag", Primary);
        h.click_text("Fandom", Primary);
        h.click_text(EMPTY_RULE, Primary);
        assert_shows(&h.type_text("Star"), "Star Wars");
        let form = h.press_key(Key::Escape);
        assert_shows(&form, "Create shelf");
        assert_hides(&form, "Star Wars");

        h.click_text("Star", Primary);
        h.press_key(Key::End);
        assert_shows(&h.type_text(" "), "Star Wars");
        let form = h.press_key(Key::Enter);
        assert_shows(&form, "Create shelf");
        assert_hides(&form, "Star Wars");
        assert!(h.app.shelves().is_empty());

        h.type_text("W");
        let form = h.click_text("Star Wars", Primary);
        assert_shows(&form, "Create shelf");
        h.press_key(Key::Enter);
        assert_eq!(
            h.app.shelves()[0].kind,
            all_of(vec![
                Clause::Fandom("Star Trek".into()),
                Clause::Fandom("Star Wars".into()),
            ])
        );

        open_form(&mut h);
        h.type_text("Never mind");
        let after = h.press_key(Key::Escape);
        assert_hides(&after, "Create shelf");
        assert_eq!(h.app.shelves().len(), 1);
        assert!(matches!(h.app.selection(), Selection::Single(1)));
    }

    #[test]
    fn buttons_stay_on_screen_with_many_rules_in_a_small_window() {
        for (width, height) in [(1100.0, 700.0), (550.0, 350.0), (300.0, 200.0)] {
            let mut h = library_with_fandoms(&["Star Trek"]);
            h.app
                .upsert_auto_shelf(
                    None,
                    "Long",
                    AutoShelfCriteria {
                        logic: ClauseLogic::Or,
                        clauses: vec![Clause::Fandom("Star Trek".into()); 30],
                    },
                )
                .unwrap();
            let shelf_id = h.app.shelves()[0].id;
            h.click_text("Long", Secondary);
            h.click_text("Edit criteria", Primary);
            h.resize(width, height);
            let form = h.type_text(&" and much too long to fit in the window".repeat(5));
            assert_shows(&form, "Save");
            assert_shows(&form, "Cancel");
            h.click_text("Save", Primary);
            assert_eq!(h.app.shelf_count(shelf_id), 1);
        }
    }

    #[test]
    fn switching_kind_does_not_move_the_window() {
        let mut h = library_with_fandoms(&["Star Trek"]);
        open_form(&mut h);
        let before = h.find_text("Auto-shelf");
        assert!(before.is_some());
        h.click_text("Auto-shelf", Primary);
        assert_eq!(h.find_text("Auto-shelf"), before);
        h.click_text("Normal shelf", Primary);
        assert_eq!(h.find_text("Auto-shelf"), before);
    }
}
