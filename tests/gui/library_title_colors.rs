#[cfg(test)]
mod tests {
    use chrono::Utc;
    use egui::epaint::TextShape;
    use egui::{Color32, Shape};
    use ficflow::domain::series::{Series, SeriesOps, SeriesWork};
    use ficflow::infrastructure::persistence::repository::SqliteRepository;
    use ficflow::interfaces::gui::{RowKey, ThemeChoice};

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const DARK_TEXT: Color32 = Color32::from_gray(140);
    const LIGHT_TEXT: Color32 = Color32::from_gray(80);
    const DARK_SELECTION_TEXT: Color32 = Color32::from_rgb(0xC0, 0xDE, 0xFF);
    const LIGHT_SELECTION_TEXT: Color32 = Color32::from_rgb(0x00, 0x53, 0x7D);
    const DARK_ACCENT: Color32 = Color32::from_rgb(0xC9, 0xC4, 0xBC);
    const LIGHT_ACCENT: Color32 = Color32::from_rgb(0x6B, 0x64, 0x58);
    const DARK_REMOVED: Color32 = Color32::from_rgb(220, 100, 100);
    const LIGHT_REMOVED: Color32 = Color32::from_rgb(185, 40, 40);

    fn series(id: u64, works: &[(u64, u32)]) -> Series {
        Series {
            id,
            title: format!("Series {id}"),
            authors: vec!["Series Writer".to_string()],
            description: None,
            notes: None,
            date_begun: None,
            date_updated: None,
            words: 5000,
            works_count: works.len() as u32,
            complete: false,
            bookmarks: 0,
            last_checked_date: Utc::now(),
            hidden_by_user: false,
            works: works
                .iter()
                .map(|&(work_id, part)| SeriesWork {
                    work_id,
                    part,
                    title: format!("Part {part}"),
                    authors: vec!["Author".to_string()],
                })
                .collect(),
        }
    }

    fn given_library() -> GuiHarness {
        let (conn, db_path, td) = fixtures::given_test_database();
        for id in 1..=4 {
            let fic = fixtures::given_sample_fanfiction(id, &format!("Fic {id}"));
            fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        }
        let repo = SqliteRepository::new(&conn);
        repo.save_series(&series(10, &[(1, 1), (2, 2), (99, 3), (3, 4)]))
            .unwrap();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);
        h
    }

    fn given_theme(h: &mut GuiHarness, choice: ThemeChoice) {
        let ctx = h.ctx.clone();
        h.app.set_theme(&ctx, choice);
        h.step();
    }

    fn collect_text<'a>(shape: &'a Shape, out: &mut Vec<&'a TextShape>) {
        match shape {
            Shape::Text(text) => out.push(text),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_text(s, out)),
            _ => {}
        }
    }

    fn painted_color(text: &TextShape) -> Color32 {
        text.override_text_color
            .or_else(|| {
                text.galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.color)
                    .filter(|c| *c != Color32::PLACEHOLDER)
            })
            .unwrap_or(text.fallback_color)
    }

    fn painted_colors_of(h: &mut GuiHarness, label: &str) -> Vec<Color32> {
        let output = h.step_output();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect_text(&clipped.shape, &mut texts);
        }
        texts
            .into_iter()
            .filter(|t| t.galley.job.text == label)
            .map(painted_color)
            .collect()
    }

    fn painted_color_of(h: &mut GuiHarness, label: &str) -> Color32 {
        let colors = painted_colors_of(h, label);
        assert!(!colors.is_empty(), "no text painted for {label:?}");
        assert!(
            colors.iter().all(|c| *c == colors[0]),
            "{label:?} painted in several colours: {colors:?}"
        );
        colors[0]
    }

    #[test]
    fn series_titles_use_the_muted_accent_in_dark_mode() {
        let mut h = given_library();
        given_theme(&mut h, ThemeChoice::Dark);

        assert_eq!(painted_color_of(&mut h, "Series 10 (3/4)"), DARK_ACCENT);
    }

    #[test]
    fn series_titles_use_the_muted_accent_in_light_mode() {
        let mut h = given_library();
        given_theme(&mut h, ThemeChoice::Clear);

        assert_eq!(painted_color_of(&mut h, "Series 10 (3/4)"), LIGHT_ACCENT);
    }

    #[test]
    fn fic_titles_are_brighter_than_series_titles_in_dark_mode() {
        let mut h = given_library();
        given_theme(&mut h, ThemeChoice::Dark);

        assert_eq!(painted_color_of(&mut h, "Fic 4"), Color32::WHITE);
        assert_ne!(
            painted_color_of(&mut h, "Fic 4"),
            painted_color_of(&mut h, "Series 10 (3/4)")
        );
    }

    #[test]
    fn fic_titles_are_brighter_than_series_titles_in_light_mode() {
        let mut h = given_library();
        given_theme(&mut h, ThemeChoice::Clear);

        assert_eq!(painted_color_of(&mut h, "Fic 4"), Color32::BLACK);
        assert_ne!(
            painted_color_of(&mut h, "Fic 4"),
            painted_color_of(&mut h, "Series 10 (3/4)")
        );
    }

    #[test]
    fn only_the_title_of_a_fic_row_is_brightened() {
        let mut h = given_library();
        given_theme(&mut h, ThemeChoice::Dark);

        assert_eq!(painted_color_of(&mut h, "Test Author"), DARK_TEXT);

        given_theme(&mut h, ThemeChoice::Clear);

        assert_eq!(painted_color_of(&mut h, "Test Author"), LIGHT_TEXT);
    }

    #[test]
    fn only_the_title_of_a_series_row_uses_the_accent() {
        let mut h = given_library();
        given_theme(&mut h, ThemeChoice::Dark);

        assert_eq!(painted_color_of(&mut h, "Series Writer"), DARK_TEXT);

        given_theme(&mut h, ThemeChoice::Clear);

        assert_eq!(painted_color_of(&mut h, "Series Writer"), LIGHT_TEXT);
    }

    #[test]
    fn removed_from_ao3_titles_stay_red() {
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut fic = fixtures::given_sample_fanfiction(7, "Gone Fic");
        fic.removed_from_ao3 = true;
        fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        let mut h = GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td);
        h.step_n(1);

        given_theme(&mut h, ThemeChoice::Dark);
        assert_eq!(painted_color_of(&mut h, "Gone Fic"), DARK_REMOVED);

        given_theme(&mut h, ThemeChoice::Clear);
        assert_eq!(painted_color_of(&mut h, "Gone Fic"), LIGHT_REMOVED);
    }

    #[test]
    fn selected_series_row_shows_the_selection_text_colour() {
        let mut h = given_library();
        given_theme(&mut h, ThemeChoice::Dark);
        h.app.select_row(RowKey::Series(10));
        h.step();

        assert_eq!(
            painted_color_of(&mut h, "Series 10 (3/4)"),
            DARK_SELECTION_TEXT
        );

        given_theme(&mut h, ThemeChoice::Clear);
        h.app.select_row(RowKey::Series(10));
        h.step();

        assert_eq!(
            painted_color_of(&mut h, "Series 10 (3/4)"),
            LIGHT_SELECTION_TEXT
        );
    }

    #[test]
    fn selected_fic_title_stays_brighter_than_its_selected_series() {
        let mut h = given_library();
        given_theme(&mut h, ThemeChoice::Dark);
        h.app.select_row(RowKey::Series(10));
        h.step();
        h.app.select_fic(4);
        h.step();

        assert_eq!(painted_color_of(&mut h, "Fic 4"), Color32::WHITE);
    }
}
