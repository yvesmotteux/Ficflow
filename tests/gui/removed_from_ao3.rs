#[cfg(test)]
mod tests {
    use std::time::Duration;

    use chrono::Utc;
    use httpmock::Method::GET;
    use httpmock::{Mock, MockServer};

    use ficflow::application::background_refresh::RefreshSchedule;
    use ficflow::domain::fanfiction::{Fanfiction, ReadingStatus};
    use ficflow::domain::inbox::MessageContent;
    use ficflow::interfaces::gui::{TaskKind, TaskStatus};

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const FIC_ID: u64 = 53960491;
    const EPUB_PATH: &str = "/downloads/53960491/Featherlight.epub";

    fn given_work(server: &MockServer) -> Mock<'_> {
        let page = std::fs::read_to_string("tests/fixtures/ao3_fic_example1.html").unwrap();
        server.mock(|when, then| {
            when.method(GET).path(format!("/works/{FIC_ID}"));
            then.status(200).body(page);
        })
    }

    fn given_harness(server: &MockServer) -> GuiHarness {
        let mut h = GuiHarness::new(vec![server.base_url()]);
        h.step();
        h
    }

    fn add_fic(h: &mut GuiHarness) {
        h.app.submit_add_fic(FIC_ID.to_string());
        assert!(h.wait_for_tasks(400), "add did not finish");
    }

    fn refresh_fic(h: &mut GuiHarness) {
        h.app.select_fic(FIC_ID);
        h.app.refresh_selected();
        assert!(h.wait_for_tasks(400), "refresh did not finish");
        h.step_n(3);
    }

    fn wait_until(h: &mut GuiHarness, frames: usize, done: impl Fn(&GuiHarness) -> bool) -> bool {
        for _ in 0..frames {
            h.step();
            if done(h) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        false
    }

    fn the_fic(h: &GuiHarness) -> Fanfiction {
        h.app
            .fics()
            .iter()
            .find(|f| f.id == FIC_ID)
            .cloned()
            .expect("fic is still in the library")
    }

    fn removal_messages(h: &GuiHarness) -> usize {
        h.app
            .inbox_messages()
            .iter()
            .filter(|m| matches!(m.content, MessageContent::RemovedFromAo3 { fic_id, .. } if fic_id == FIC_ID))
            .count()
    }

    #[test]
    fn a_refresh_that_finds_the_fic_gone_flags_it_and_posts_one_inbox_message() {
        let server = MockServer::start();
        let mut work = given_work(&server);
        let mut h = given_harness(&server);
        add_fic(&mut h);
        let title = the_fic(&h).title;
        work.delete();

        refresh_fic(&mut h);

        let fic = the_fic(&h);
        assert!(fic.removed_from_ao3);
        assert_eq!(fic.title, title);
        assert_eq!(removal_messages(&h), 1);
        assert_eq!(h.app.failed_task_count(), 0);
        assert!(
            h.app
                .task_states()
                .iter()
                .any(|t| t.kind == TaskKind::Refresh { fic_id: FIC_ID }
                    && matches!(t.status, TaskStatus::Done))
        );

        refresh_fic(&mut h);

        assert!(the_fic(&h).removed_from_ao3);
        assert_eq!(removal_messages(&h), 1);
    }

    #[test]
    fn a_fic_that_comes_back_on_ao3_loses_the_flag() {
        let server = MockServer::start();
        let mut work = given_work(&server);
        let mut h = given_harness(&server);
        add_fic(&mut h);
        work.delete();
        refresh_fic(&mut h);
        assert!(the_fic(&h).removed_from_ao3);

        given_work(&server);
        refresh_fic(&mut h);

        assert!(!the_fic(&h).removed_from_ao3);
    }

    #[test]
    fn the_saved_epub_survives_the_fic_disappearing() {
        let server = MockServer::start();
        let mut work = given_work(&server);
        let epub = server.mock(|when, then| {
            when.method(GET).path(EPUB_PATH);
            then.status(200).body(b"epub v1");
        });
        let mut h = given_harness(&server);
        h.app.set_epub_backups(true);
        add_fic(&mut h);
        assert!(wait_until(&mut h, 400, |h| h
            .app
            .epub_path(FIC_ID)
            .is_some()));
        work.delete();

        refresh_fic(&mut h);
        std::thread::sleep(Duration::from_millis(200));
        h.step_n(3);

        epub.assert_calls(1);
        let path = h.app.epub_path(FIC_ID).expect("EPUB is still saved");
        assert_eq!(std::fs::read(path).unwrap(), b"epub v1");
        assert_eq!(removal_messages(&h), 1);
        assert_eq!(h.app.failed_task_count(), 0);
    }

    fn schedule() -> RefreshSchedule {
        RefreshSchedule {
            idle_poll: Duration::from_millis(20),
            frequent_every: chrono::Duration::zero(),
            occasional_every: chrono::Duration::hours(1),
            ..RefreshSchedule::default()
        }
    }

    fn unfinished_fic(checked_days_ago: i64) -> Fanfiction {
        let mut fic = fixtures::given_sample_fanfiction(FIC_ID, "Seeded");
        fic.complete = false;
        fic.chapters_total = None;
        fic.last_checked_date = Utc::now() - chrono::Duration::days(checked_days_ago);
        fic
    }

    fn boot(server: &MockServer, fic: &Fanfiction) -> GuiHarness {
        let (conn, db_path, td) = fixtures::given_test_database();
        fixtures::when_fanfiction_added_to_db(&conn, fic).unwrap();
        GuiHarness::with_background_refresh(vec![server.base_url()], conn, db_path, td, schedule())
    }

    #[test]
    fn background_checks_flag_a_vanished_fic_instead_of_giving_up_on_it() {
        let server = MockServer::start();
        let mut h = boot(&server, &unfinished_fic(2));

        assert!(wait_until(&mut h, 400, |h| removal_messages(h) == 1));
        assert!(wait_until(&mut h, 50, |h| the_fic(h).removed_from_ao3));
        wait_until(&mut h, 60, |_| false);

        assert_eq!(removal_messages(&h), 1);
        assert!(h.app.task_states().is_empty());
    }

    #[test]
    fn a_vanished_library_only_fic_is_still_reported() {
        let server = MockServer::start();
        let mut fic = unfinished_fic(20);
        fic.reading_status = ReadingStatus::LibraryOnly;
        let mut h = boot(&server, &fic);

        assert!(wait_until(&mut h, 400, |h| removal_messages(h) == 1));
    }

    #[test]
    fn background_checks_leave_an_already_flagged_fic_alone_until_it_is_stale() {
        let server = MockServer::start();
        let work = given_work(&server);
        let mut fic = unfinished_fic(2);
        fic.removed_from_ao3 = true;
        let mut h = boot(&server, &fic);

        wait_until(&mut h, 60, |_| false);

        work.assert_calls(0);
        assert!(the_fic(&h).removed_from_ao3);
    }
}
