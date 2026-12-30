#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::ops::RangeInclusive;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Duration;

    use httpmock::Method::GET;
    use httpmock::MockServer;
    use rusqlite::Connection;

    use ficflow::infrastructure::open_configured_db;
    use ficflow::interfaces::gui::View;

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const NO_AO3: &str = "http://127.0.0.1:1";
    const TIME_TO_SAVE: Duration = Duration::from_secs(1);
    const FIC_ON_AO3: u64 = 53960491;

    fn add_fics(conn: &Connection, ids: RangeInclusive<u64>) {
        for id in ids {
            let fic = fixtures::given_sample_fanfiction(id, &format!("Fic {id}"));
            fixtures::when_fanfiction_added_to_db(conn, &fic).unwrap();
        }
    }

    fn fic_ids(path: &Path) -> Vec<u64> {
        let conn = open_configured_db(path).unwrap();
        let mut statement = conn
            .prepare("SELECT id FROM fanfiction ORDER BY id")
            .unwrap();
        let ids = statement.query_map([], |row| row.get(0)).unwrap();
        ids.map(Result::unwrap).collect()
    }

    fn shown_ids(h: &GuiHarness) -> Vec<u64> {
        let mut ids: Vec<u64> = h.app.fics().iter().map(|f| f.id).collect();
        ids.sort();
        ids
    }

    fn given_backup_of_20_fics(earlier: u64, ao3: &str) -> (GuiHarness, PathBuf) {
        let (conn, db_path, td) = fixtures::given_test_database();
        add_fics(&conn, 1..=20);
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        let backup = td.path().join("backup.db");
        std::fs::copy(&db_path, &backup).unwrap();
        add_fics(&conn, 101..=100 + earlier);
        let mut h = GuiHarness::with_db(vec![ao3.into()], conn, db_path, td);
        h.app.open_view(View::Settings);
        h.step();
        (h, backup)
    }

    fn restore(h: &mut GuiHarness, backup: &Path) -> Vec<String> {
        h.app.ask_to_restore(backup.to_path_buf());
        h.click_text("Restore", egui::PointerButton::Primary)
    }

    fn ao3_page() -> String {
        std::fs::read_to_string("tests/fixtures/ao3_fic_example1.html").unwrap()
    }

    fn given_ao3() -> MockServer {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path(format!("/works/{FIC_ON_AO3}"));
            then.status(200).body(ao3_page());
        });
        server
    }

    struct WaitingAo3 {
        url: String,
        asked: Receiver<()>,
        answer: Sender<()>,
    }

    impl WaitingAo3 {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let (asked_tx, asked) = mpsc::channel();
            let (answer, answer_rx) = mpsc::channel();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let _ = stream.read(&mut [0; 8192]);
                    let _ = asked_tx.send(());
                    if answer_rx.recv().is_err() {
                        return;
                    }
                    let page = ao3_page();
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{page}",
                        page.len()
                    );
                }
            });
            Self { url, asked, answer }
        }

        fn wait_until_asked(&self) {
            self.asked.recv_timeout(Duration::from_secs(10)).unwrap();
        }

        fn answer(&self) {
            self.answer.send(()).unwrap();
        }
    }

    #[test]
    fn a_restored_backup_is_loaded_at_once_and_still_there_after_a_restart() {
        for earlier in [0, 100, 300] {
            let (mut h, backup) = given_backup_of_20_fics(earlier, NO_AO3);
            h.app.create_shelf("From the old library").unwrap();
            h.app.select_fic(1);

            let texts = restore(&mut h, &backup);

            assert!(texts.iter().any(|t| t == "Backup restored"), "{texts:?}");
            assert_eq!(shown_ids(&h), (1..=20).collect::<Vec<_>>());
            assert!(h.app.shelves().is_empty());

            h.app.create_shelf("After the restore").unwrap();
            h.app.before_exit();
            h.restart(vec![NO_AO3.into()]);
            assert_eq!(shown_ids(&h), (1..=20).collect::<Vec<_>>());
            assert_eq!(h.app.shelves().len(), 1);
            assert_eq!(fic_ids(&h.db_path), (1..=20).collect::<Vec<_>>());
        }
    }

    #[test]
    fn restoring_from_a_shelf_missing_from_the_backup_goes_back_to_all_fics() {
        let (mut h, backup) = given_backup_of_20_fics(0, NO_AO3);
        h.app.create_shelf("Not in the backup").unwrap();
        h.app.open_view(View::Shelf(h.app.shelves()[0].id));

        restore(&mut h, &backup);

        assert_eq!(*h.app.current_view(), View::AllFics);
    }

    #[test]
    fn a_task_started_before_a_restore_cannot_add_to_the_restored_library() {
        let ao3 = WaitingAo3::start();
        let (mut h, backup) = given_backup_of_20_fics(0, &ao3.url);
        h.app.submit_add_fic(FIC_ON_AO3.to_string());
        ao3.wait_until_asked();

        let texts = restore(&mut h, &backup);

        assert!(texts.iter().any(|t| t == "Backup restored"), "{texts:?}");
        assert!(!h.app.has_running_tasks());
        ao3.answer();
        std::thread::sleep(TIME_TO_SAVE);
        h.step();
        assert_eq!(shown_ids(&h), (1..=20).collect::<Vec<_>>());
        assert_eq!(fic_ids(&h.db_path), (1..=20).collect::<Vec<_>>());
    }

    #[test]
    fn a_check_started_before_a_restore_does_not_bring_a_fic_back() {
        let ao3 = WaitingAo3::start();
        let (mut h, backup) = given_backup_of_20_fics(0, &ao3.url);
        let fic = fixtures::given_sample_fanfiction(FIC_ON_AO3, "Not in the backup");
        fixtures::when_fanfiction_added_to_db(&h.conn, &fic).unwrap();
        h.restart(vec![ao3.url.clone()]);
        h.app.select_fic(FIC_ON_AO3);
        h.app.refresh_selected();
        ao3.wait_until_asked();

        restore(&mut h, &backup);
        ao3.answer();
        std::thread::sleep(TIME_TO_SAVE);

        assert_eq!(fic_ids(&h.db_path), (1..=20).collect::<Vec<_>>());
    }

    #[test]
    fn new_tasks_work_after_a_restore() {
        let server = given_ao3();
        let (mut h, backup) = given_backup_of_20_fics(5, &server.base_url());
        restore(&mut h, &backup);

        h.app.submit_add_fic(FIC_ON_AO3.to_string());

        assert!(h.wait_for_tasks(600));
        let expected: Vec<u64> = (1..=20).chain([FIC_ON_AO3]).collect();
        assert_eq!(fic_ids(&h.db_path), expected);
    }

    #[test]
    fn a_failed_restore_keeps_the_library_and_its_running_tasks() {
        let ao3 = WaitingAo3::start();
        let (mut h, backup) = given_backup_of_20_fics(5, &ao3.url);
        std::fs::write(&backup, "this is not a library").unwrap();
        h.app.submit_add_fic(FIC_ON_AO3.to_string());
        ao3.wait_until_asked();

        let texts = restore(&mut h, &backup);

        assert!(
            texts
                .iter()
                .any(|t| t.contains("your library hasn't changed")),
            "{texts:?}"
        );
        ao3.answer();
        assert!(h.wait_for_tasks(600));
        let expected: Vec<u64> = (1..=20).chain(101..=105).chain([FIC_ON_AO3]).collect();
        assert_eq!(shown_ids(&h), expected);
        assert_eq!(fic_ids(&h.db_path), expected);
    }

    #[test]
    fn tasks_still_work_after_a_restore_that_could_not_replace_the_library() {
        let server = given_ao3();
        let (mut h, backup) = given_backup_of_20_fics(5, &server.base_url());
        h.conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        restore(&mut h, &backup);
        h.conn.execute_batch("ROLLBACK;").unwrap();

        h.app.submit_add_fic(FIC_ON_AO3.to_string());

        assert!(h.wait_for_tasks(600));
        let expected: Vec<u64> = (1..=20).chain(101..=105).chain([FIC_ON_AO3]).collect();
        assert_eq!(shown_ids(&h), expected);
        assert_eq!(fic_ids(&h.db_path), expected);
    }

    #[test]
    fn restoring_says_that_unfinished_tasks_will_be_cancelled() {
        let ao3 = WaitingAo3::start();
        let (mut h, backup) = given_backup_of_20_fics(0, &ao3.url);
        h.app.ask_to_restore(backup);
        h.step_n(3);
        assert!(
            h.find_text("1 unfinished task will be cancelled.")
                .is_none()
        );

        h.app.submit_add_fic(FIC_ON_AO3.to_string());
        h.step_n(3);

        assert!(
            h.find_text("1 unfinished task will be cancelled.")
                .is_some()
        );
    }

    fn shows_draft(h: &mut GuiHarness) -> bool {
        format!("{:?}", h.step_output().shapes).contains("draft ")
    }

    #[test]
    fn a_note_being_written_does_not_survive_a_restore() {
        let (mut h, backup) = given_backup_of_20_fics(0, NO_AO3);
        h.app.set_note(1, Some("old note")).unwrap();
        h.app.open_view(View::AllFics);
        h.app.select_fic(1);
        let info = h.find_text("No shelves").unwrap();
        for event in [
            egui::Event::PointerMoved(info),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -500.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::default(),
            },
        ] {
            h.step_with_input(egui::RawInput {
                events: vec![event],
                ..Default::default()
            });
        }
        h.click_text("old note", egui::PointerButton::Primary);
        h.step_with_input(egui::RawInput {
            events: vec![egui::Event::Text("draft ".into())],
            ..Default::default()
        });
        assert!(shows_draft(&mut h));
        h.app.open_view(View::Settings);
        h.step();

        restore(&mut h, &backup);
        h.app.open_view(View::AllFics);
        h.app.select_fic(1);

        h.step_n(3);
        assert!(!shows_draft(&mut h));
    }

    #[test]
    fn a_moved_library_keeps_every_change_made_before_the_restart() {
        let ao3 = WaitingAo3::start();
        let (mut h, _) = given_backup_of_20_fics(0, &ao3.url);
        let old_path = h.db_path.clone();
        let folder = old_path.parent().unwrap().join("elsewhere");
        h.app.submit_add_fic(FIC_ON_AO3.to_string());
        ao3.wait_until_asked();

        h.app.change_library_location(folder.clone());
        h.app.create_shelf("After choosing").unwrap();
        assert_eq!(h.app.library_path(), old_path);
        ao3.answer();
        assert!(h.wait_for_tasks(600));
        h.app.before_exit();
        h.restart(vec![NO_AO3.into()]);

        assert_eq!(h.app.library_path(), folder.join("test.db"));
        let expected: Vec<u64> = (1..=20).chain([FIC_ON_AO3]).collect();
        assert_eq!(shown_ids(&h), expected);
        assert_eq!(h.app.shelves().len(), 1);
        assert!(!old_path.exists());
        assert_eq!(fic_ids(&folder.join("test.db")), expected);
    }

    #[test]
    fn a_library_that_cannot_be_moved_stays_in_use_and_says_so() {
        let (mut h, backup) = given_backup_of_20_fics(5, NO_AO3);
        let old_path = h.db_path.clone();
        h.app.change_library_location(backup.join("not a folder"));
        h.app.before_exit();
        h.restart(vec![NO_AO3.into()]);
        h.step_n(3);

        assert_eq!(h.app.library_path(), old_path);
        assert_eq!(h.app.fics().len(), 25);
        let shown = h.step_output();
        assert!(format!("{:?}", shown.shapes).contains("it stays where it was"));

        h.restart(vec![NO_AO3.into()]);
        assert_eq!(h.app.library_path(), old_path);
    }

    #[test]
    fn choosing_the_current_folder_cancels_a_move() {
        let (mut h, _) = given_backup_of_20_fics(0, NO_AO3);
        let old_path = h.db_path.clone();
        let folder = old_path.parent().unwrap().to_path_buf();
        h.app.change_library_location(folder.join("elsewhere"));

        h.app.change_library_location(folder);
        h.restart(vec![NO_AO3.into()]);

        assert_eq!(h.app.library_path(), old_path);
        assert!(old_path.exists());
    }
}
