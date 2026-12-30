#[cfg(test)]
mod tests {
    use egui::{Pos2, Rect, Shape, pos2, vec2};
    use ficflow::interfaces::gui::View;

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const RESIZABLE: [&str; 6] = ["Title", "Author", "Status", "Last Ch.", "Rating", "Reads"];

    fn given_library() -> GuiHarness {
        let (conn, db_path, td) = fixtures::given_test_database();
        let fic = fixtures::given_sample_fanfiction(1, "A fic");
        fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        GuiHarness::with_db(vec!["http://127.0.0.1:1".into()], conn, db_path, td)
    }

    fn separators(h: &mut GuiHarness, y: f32) -> Vec<f32> {
        let output = h.step_output();
        let mut xs: Vec<f32> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                Shape::LineSegment { points: [a, b], .. }
                    if a.x == b.x && a.y.min(b.y) <= y && y <= a.y.max(b.y) =>
                {
                    Some(a.x)
                }
                _ => None,
            })
            .collect();
        xs.sort_by(f32::total_cmp);
        xs
    }

    fn header(h: &mut GuiHarness, label: &str) -> (Pos2, f32) {
        let center = h.find_text(label).unwrap();
        let right = separators(h, center.y)
            .into_iter()
            .find(|x| *x > center.x)
            .unwrap();
        (center, right)
    }

    fn width(h: &mut GuiHarness, label: &str) -> f32 {
        let (center, right) = header(h, label);
        (2.0 * (right - center.x)).round()
    }

    fn widen(h: &mut GuiHarness, label: &str, by: f32) {
        let (center, right) = header(h, label);
        let edge = pos2(right, center.y);
        h.drag(edge, edge + vec2(by, 0.0));
    }

    fn drop_before(h: &mut GuiHarness, label: &str, target: &str) {
        let (from, _) = header(h, label);
        let (center, _) = header(h, target);
        h.drag(from, center - vec2(8.0, 0.0));
    }

    fn assert_same(before: f32, after: f32) {
        assert!((before - after).abs() <= 2.0, "{before} became {after}");
    }

    fn a_moved_column_keeps_its_width(h: &mut GuiHarness) {
        h.step_n(3);
        let title = width(h, "Title");
        let author = width(h, "Author");
        widen(h, "Title", 60.0);
        let widened = width(h, "Title");
        assert_same(title + 60.0, widened);

        drop_before(h, "Author", "Title");

        assert!(h.find_text("Author").unwrap().x < h.find_text("Title").unwrap().x);
        assert_same(widened, width(h, "Title"));
        assert_same(author, width(h, "Author"));

        widen(h, "Title", -30.0);
        drop_before(h, "Title", "Author");
        assert!(h.find_text("Title").unwrap().x < h.find_text("Author").unwrap().x);
        assert_same(widened - 30.0, width(h, "Title"));
        assert_same(author, width(h, "Author"));
    }

    #[test]
    fn a_moved_column_keeps_its_width_when_everything_fits() {
        a_moved_column_keeps_its_width(&mut given_library());
    }

    #[test]
    fn a_moved_column_keeps_its_width_when_the_table_scrolls() {
        let mut h = given_library();
        h.step_with_input(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 600.0))),
            ..Default::default()
        });
        a_moved_column_keeps_its_width(&mut h);
    }

    #[test]
    fn widths_survive_a_visit_to_another_page() {
        let mut h = given_library();
        h.step_n(3);
        widen(&mut h, "Author", 90.0);
        let before: Vec<f32> = RESIZABLE.iter().map(|l| width(&mut h, l)).collect();

        h.app.open_view(View::Settings);
        h.step_n(2);
        h.app.open_view(View::AllFics);
        h.step_n(2);

        let after: Vec<f32> = RESIZABLE.iter().map(|l| width(&mut h, l)).collect();
        assert_eq!(before, after);
    }
}
