#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::Duration;

    use egui::ViewportCommand;
    use httpmock::Method::GET;
    use httpmock::MockServer;

    use ficflow::infrastructure::open_configured_db;
    use ficflow::interfaces::gui::View;
    use ficflow::interfaces::gui::restart::{READY, RESTARTED_FLAG};

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const FIC_ON_AO3: u64 = 53960491;
    const PLANNED: &str = "Location after a restart";
    const FAILED: &str = "Ficflow couldn't restart by itself";

    fn given_program(h: &GuiHarness, script: &str) {
        let program = h.program();
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn given_program_that_starts(h: &GuiHarness) {
        given_program(
            h,
            &format!("echo \"$@\" > \"$0.args\"\necho {READY}\ncat > /dev/null"),
        );
    }

    fn given_library_with_a_fic(ao3: &str) -> (GuiHarness, PathBuf) {
        let (conn, db_path, td) = fixtures::given_test_database();
        let fic = fixtures::given_sample_fanfiction(1, "Moving fic");
        fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        let folder = td.path().join("elsewhere");
        let mut h = GuiHarness::with_db(vec![ao3.into()], conn, db_path, td);
        h.app.open_view(View::Settings);
        h.step();
        (h, folder)
    }

    fn given_slow_ao3() -> MockServer {
        let html = std::fs::read_to_string("tests/fixtures/ao3_fic_example1.html").unwrap();
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(GET).path(format!("/works/{FIC_ON_AO3}"));
            then.status(200).delay(Duration::from_secs(20)).body(html);
        });
        server
    }

    fn commands(out: &egui::FullOutput) -> &[ViewportCommand] {
        &out.viewport_output[&egui::ViewportId::ROOT].commands
    }

    fn restart_now_closes_the_window(h: &mut GuiHarness) -> bool {
        h.step_n(5);
        let pos = h.find_text("Restart now").unwrap();
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        [egui::Event::PointerMoved(pos), press(true), press(false)]
            .into_iter()
            .any(|event| {
                let out = h.step_with_input(egui::RawInput {
                    events: vec![event],
                    ..Default::default()
                });
                commands(&out).contains(&ViewportCommand::Close)
            })
    }

    fn shows(h: &mut GuiHarness, text: &str) -> bool {
        h.step_n(5);
        format!("{:?}", h.step_output().shapes).contains(text)
    }

    #[test]
    fn restarting_now_really_quits_and_the_next_start_moves_the_library() {
        let ao3 = given_slow_ao3();
        let (mut h, folder) = given_library_with_a_fic(&ao3.base_url());
        let old_path = h.db_path.clone();
        given_program_that_starts(&h);
        h.app.set_run_in_background(true);
        h.app.submit_add_fic(FIC_ON_AO3.to_string());

        h.app.change_library_location(folder.clone());

        assert!(shows(&mut h, "Your library will move to this folder"));
        assert!(shows(&mut h, folder.to_str().unwrap()));
        assert!(shows(&mut h, "Restarting now will stop 1 unfinished task."));
        assert!(restart_now_closes_the_window(&mut h));
        let args = std::fs::read_to_string(h.program().with_extension("args")).unwrap();
        assert_eq!(args.trim(), RESTARTED_FLAG);
        assert!(!h.app.keeps_running_in_background());
        let out = h.step_with_close_request();
        assert!(!commands(&out).contains(&ViewportCommand::CancelClose));
        assert_eq!(h.app.library_path(), old_path);

        h.app.before_exit();
        h.restart(vec!["http://127.0.0.1:1".into()]);
        assert_eq!(h.app.library_path(), folder.join("test.db"));
        assert_eq!(h.app.fics().len(), 1);
        assert!(!old_path.exists());
    }

    #[test]
    fn a_folder_that_already_has_a_library_is_opened_and_the_current_one_stays() {
        let (mut h, folder) = given_library_with_a_fic("http://127.0.0.1:1");
        let old_path = h.db_path.clone();
        let there = open_configured_db(&folder.join("test.db")).unwrap();
        for id in [2, 3] {
            let fic = fixtures::given_sample_fanfiction(id, &format!("Already there {id}"));
            fixtures::when_fanfiction_added_to_db(&there, &fic).unwrap();
        }
        drop(there);
        given_program_that_starts(&h);

        h.app.change_library_location(folder.clone());

        assert!(shows(&mut h, "This folder already has a Ficflow library:"));
        assert!(shows(&mut h, "Ficflow will open that one after a restart."));
        assert!(shows(&mut h, "stays where it is, unchanged."));
        assert!(!shows(&mut h, "Your library will move"));
        assert!(h.find_text("Later").is_some());
        assert!(restart_now_closes_the_window(&mut h));

        h.app.before_exit();
        h.restart(vec!["http://127.0.0.1:1".into()]);
        assert_eq!(h.app.library_path(), folder.join("test.db"));
        let mut ids: Vec<u64> = h.app.fics().iter().map(|f| f.id).collect();
        ids.sort();
        assert_eq!(ids, [2, 3]);
        let kept: String = open_configured_db(&old_path)
            .unwrap()
            .query_row("SELECT group_concat(id) FROM fanfiction", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(kept, "1");
    }

    #[test]
    fn restarting_later_keeps_the_move_planned() {
        let later: [fn(&mut GuiHarness); 2] = [
            |h| {
                h.click_text("Later", egui::PointerButton::Primary);
            },
            |h| {
                h.press_key(egui::Key::Escape);
            },
        ];
        for choose_later in later {
            let (mut h, folder) = given_library_with_a_fic("http://127.0.0.1:1");
            given_program_that_starts(&h);
            h.app.change_library_location(folder.clone());
            assert!(shows(&mut h, "Restart now"));
            assert!(!shows(&mut h, "unfinished task"));

            choose_later(&mut h);

            assert!(!shows(&mut h, "Restart now"));
            assert!(shows(&mut h, PLANNED));
            assert!(!h.program().with_extension("args").exists());
            h.app.before_exit();
            h.restart(vec!["http://127.0.0.1:1".into()]);
            assert_eq!(h.app.library_path(), folder.join("test.db"));
        }
    }

    #[test]
    fn ficflow_stays_open_and_says_so_when_it_cannot_start_again() {
        for script in [None, Some("exit 2")] {
            let (mut h, folder) = given_library_with_a_fic("http://127.0.0.1:1");
            if let Some(script) = script {
                given_program(&h, script);
            }
            h.app.set_run_in_background(true);
            h.app.change_library_location(folder);

            assert!(!restart_now_closes_the_window(&mut h));

            assert!(shows(&mut h, FAILED));
            assert!(shows(&mut h, PLANNED));
            assert!(h.app.keeps_running_in_background());
        }
    }

    #[test]
    fn choosing_the_current_folder_does_not_offer_to_restart() {
        let (mut h, folder) = given_library_with_a_fic("http://127.0.0.1:1");
        let current = h.db_path.parent().unwrap().to_path_buf();
        h.app.change_library_location(folder);
        h.click_text("Later", egui::PointerButton::Primary);

        h.app.change_library_location(current);

        assert!(!shows(&mut h, "Restart now"));
        assert!(!shows(&mut h, PLANNED));
    }
}
