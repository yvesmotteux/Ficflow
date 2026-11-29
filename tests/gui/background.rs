#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use httpmock::Method::GET;
    use httpmock::MockServer;

    use ficflow::interfaces::gui::{Control, DesktopNotification, View, Wake};

    use crate::common::fixtures;
    use crate::harness::{GuiHarness, TEST_PROGRAM};

    fn has_command(out: &egui::FullOutput, wanted: fn(&egui::ViewportCommand) -> bool) -> bool {
        out.viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_some_and(|v| v.commands.iter().any(wanted))
    }

    fn wait_without_window_until(h: &mut GuiHarness, done: impl Fn(&GuiHarness) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            assert_eq!(
                h.app.wait_without_window(Duration::from_millis(50)),
                Wake::Stay
            );
            if done(h) {
                return true;
            }
        }
        false
    }

    fn given_slow_add() -> (MockServer, u64) {
        let fic_id = 53960491;
        let html = std::fs::read_to_string("tests/fixtures/ao3_fic_example1.html").unwrap();
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path(format!("/works/{fic_id}"));
            then.status(200).delay(Duration::from_secs(2)).body(html);
        });
        (server, fic_id)
    }

    #[test]
    fn closing_the_window_only_keeps_ficflow_running_once_the_setting_is_on() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.step();
        assert!(!h.app.keeps_running_in_background());

        h.app.set_run_in_background(true);

        assert!(h.app.keeps_running_in_background());
        let saved = std::fs::read_to_string(
            std::env::var("XDG_CONFIG_HOME").unwrap() + "/ficflow/config.toml",
        )
        .unwrap();
        assert!(saved.contains("run_in_background = true"));
    }

    #[test]
    fn closing_with_running_tasks_does_not_ask_when_ficflow_keeps_running() {
        let (server, fic_id) = given_slow_add();
        let mut h = GuiHarness::new(vec![server.base_url()]);
        h.app.set_run_in_background(true);
        h.app.submit_add_fic(fic_id.to_string());
        h.step();
        assert!(h.app.has_running_tasks());

        let out = h.step_with_close_request();

        assert!(!has_command(&out, |c| matches!(
            c,
            egui::ViewportCommand::CancelClose
        )));
        assert!(!h.app.confirm_quit_open());
    }

    #[test]
    fn new_chapters_found_without_a_window_are_notified_and_open_the_inbox() {
        let (server, fic_id) = fixtures::given_mock_up_to_date_ao3_server();
        let (conn, db_path, td) = fixtures::given_test_database();
        let mut fic = fixtures::given_sample_fanfiction(fic_id, "Outdated");
        fic.chapters_published = 18;
        fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        let mut h = GuiHarness::with_db(vec![server.base_url()], conn, db_path, td);
        h.app.set_run_in_background(true);
        h.step();
        h.app.select_fic(fic_id);
        h.app.detach_window();

        h.app.refresh_selected();

        assert!(wait_without_window_until(&mut h, |h| !h
            .app
            .inbox_messages()
            .is_empty()));
        assert_eq!(
            h.notifier.sent(),
            vec![DesktopNotification {
                summary: "14 new chapters of Under My Skin".to_string(),
                body: "by whamgram".to_string(),
            }]
        );

        h.notifier.click(0);
        assert_eq!(
            h.app.wait_without_window(Duration::from_secs(1)),
            Wake::OpenWindow
        );
        h.app.attach_window(&h.ctx.clone());
        h.step();
        assert_eq!(*h.app.current_view(), View::Inbox);
    }

    #[test]
    fn the_first_close_explains_once_that_ficflow_is_still_running() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.app.set_run_in_background(true);
        h.step();
        h.app.detach_window();

        h.app.went_to_background();
        h.app.went_to_background();

        let sent = h.notifier.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].summary, "Ficflow is still running");
        h.notifier.click(0);
        assert_eq!(
            h.app.wait_without_window(Duration::from_secs(1)),
            Wake::OpenWindow
        );
    }

    #[test]
    fn opening_from_the_tray_brings_the_window_back() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.app.set_run_in_background(true);
        h.step();
        h.app.detach_window();

        h.app.control().send(Control::Show);

        assert_eq!(
            h.app.wait_without_window(Duration::from_secs(1)),
            Wake::OpenWindow
        );
    }

    #[test]
    fn quitting_from_the_tray_without_a_window_quits() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.app.set_run_in_background(true);
        h.step();
        h.app.detach_window();

        h.app.control().send(Control::Quit);

        assert_eq!(
            h.app.wait_without_window(Duration::from_secs(1)),
            Wake::Quit
        );
        assert!(!h.app.keeps_running_in_background());
    }

    #[test]
    fn quitting_from_the_tray_with_running_tasks_opens_the_window_and_asks() {
        let (server, fic_id) = given_slow_add();
        let mut h = GuiHarness::new(vec![server.base_url()]);
        h.app.set_run_in_background(true);
        h.step();
        h.app.detach_window();
        h.app.submit_add_fic(fic_id.to_string());
        assert!(h.app.has_running_tasks());

        h.app.control().send(Control::Quit);

        assert_eq!(
            h.app.wait_without_window(Duration::from_secs(1)),
            Wake::OpenWindow
        );
        assert!(h.app.confirm_quit_open());
    }

    #[test]
    fn quitting_from_the_tray_with_the_window_open_closes_it_for_good() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.app.set_run_in_background(true);
        h.step();

        h.app.control().send(Control::Quit);
        let out = h.step_output();

        assert!(has_command(&out, |c| matches!(
            c,
            egui::ViewportCommand::Close
        )));
        assert!(!h.app.keeps_running_in_background());
    }

    #[test]
    fn starting_at_login_needs_ficflow_to_keep_running_in_the_background() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.step();

        h.app.set_start_at_login(true);

        assert!(!h.app.starts_at_login());
        assert!(!h.login_entry().exists());
    }

    #[test]
    fn starting_at_login_starts_ficflow_without_its_window() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.app.set_run_in_background(true);
        h.step();

        h.app.set_start_at_login(true);

        assert!(h.app.starts_at_login());
        let entry = std::fs::read_to_string(h.login_entry()).unwrap();
        assert!(entry.contains(&format!("Exec=\"{TEST_PROGRAM}\" --background\n")));
        assert!(h.app.starts_without_window(true));
        assert!(!h.app.starts_without_window(false));
    }

    #[test]
    fn turning_start_at_login_off_removes_it() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.app.set_run_in_background(true);
        h.app.set_start_at_login(true);

        h.app.set_start_at_login(false);

        assert!(!h.app.starts_at_login());
        assert!(!h.login_entry().exists());
    }

    #[test]
    fn no_longer_keeping_ficflow_in_the_background_stops_it_starting_at_login() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.app.set_run_in_background(true);
        h.app.set_start_at_login(true);

        h.app.set_run_in_background(false);

        assert!(!h.app.starts_at_login());
        assert!(!h.login_entry().exists());
        assert!(!h.app.starts_without_window(true));
    }

    #[test]
    fn start_at_login_follows_ficflow_when_it_moves() {
        let mut h = GuiHarness::new(vec!["http://127.0.0.1:1".into()]);
        h.app.set_run_in_background(true);
        h.app.set_start_at_login(true);
        std::fs::write(
            h.login_entry(),
            "[Desktop Entry]\nExec=\"/old/place/ficflow\" --background\n",
        )
        .unwrap();

        h.restart(vec!["http://127.0.0.1:1".into()]);

        assert!(h.app.starts_at_login());
        let entry = std::fs::read_to_string(h.login_entry()).unwrap();
        assert!(entry.contains(TEST_PROGRAM));
        assert!(!entry.contains("/old/place"));
    }
}
