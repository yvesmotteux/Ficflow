#[cfg(test)]
mod tests {
    use std::time::Duration;

    use chrono::Utc;
    use egui::PointerButton::Primary;
    use httpmock::Method::GET;
    use httpmock::{Mock, MockServer};
    use rusqlite::Connection;

    use ficflow::domain::fanfiction::{FanfictionOps, ReadingStatus, UserRating};
    use ficflow::domain::inbox::MessageContent;
    use ficflow::domain::shelf::{AutoShelfCriteria, Clause, ClauseLogic, ShelfOps};
    use ficflow::domain::subscription::{SubscriptionOps, SubscriptionTarget};
    use ficflow::infrastructure::SqliteRepository;
    use ficflow::infrastructure::persistence::database::connection::open_configured_db;
    use ficflow::interfaces::gui::{ImportSource, TaskKind, TaskState, TaskStatus, View};

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const SERIES_ID: u64 = 777;

    fn author() -> SubscriptionTarget {
        SubscriptionTarget::User {
            name: "Robin".to_string(),
            pseud: None,
        }
    }

    fn collection() -> SubscriptionTarget {
        SubscriptionTarget::Collection {
            name: "Yuletide".to_string(),
        }
    }

    fn every_kind() -> [SubscriptionTarget; 4] {
        [
            author(),
            collection(),
            SubscriptionTarget::Series { id: SERIES_ID },
            SubscriptionTarget::Search {
                path: "/works/search?work_search%5Bquery%5D=Arslan".to_string(),
            },
        ]
    }

    fn listing(total: usize, works: &[(u64, &str)]) -> String {
        let blurbs: String = works
            .iter()
            .enumerate()
            .map(|(i, (id, date))| {
                format!(
                    r#"<li id="work_{id}" class="work blurb group">
                        <h4 class="heading"><a href="/works/{id}">Work {id}</a>
                        <a rel="author" href="/users/Robin">Robin</a></h4>
                        <ul class="series"><li>Part <strong>{}</strong> of
                        <a href="/series/{SERIES_ID}">Saga</a></li></ul>
                        <p class="datetime">{date}</p></li>"#,
                    i + 1
                )
            })
            .collect();
        format!(
            r#"<div id="main"><h2 class="heading">{total} Works</h2>
            <dl class="series meta group"><dt>Creator:</dt>
            <dd><a rel="author" href="/users/Robin">Robin</a></dd>
            <dt>Series Begun:</dt><dd>2026-01-01</dd>
            <dt>Series Updated:</dt><dd>2026-11-01</dd>
            <dt>Stats:</dt><dd><dl class="stats"><dt>Words:</dt><dd>10</dd>
            <dt>Works:</dt><dd>{}</dd><dt>Complete:</dt><dd>No</dd></dl></dd></dl>
            <ul class="series work index group">{blurbs}</ul></div>"#,
            works.len()
        )
    }

    fn serve<'a>(
        server: &'a MockServer,
        target: &SubscriptionTarget,
        total: usize,
        works: &[(u64, &str)],
    ) -> Mock<'a> {
        let path = target.list_path().split('?').next().unwrap().to_string();
        let body = listing(total, works);
        server.mock(|when, then| {
            when.method(GET).path(path);
            then.status(200).body(body);
        })
    }

    fn given_any_work(server: &MockServer) -> Mock<'_> {
        let body = std::fs::read_to_string("tests/fixtures/ao3_fic_example1.html").unwrap();
        server.mock(|when, then| {
            when.method(GET).path_matches(r"^/works/\d+$");
            then.status(200).body(body);
        })
    }

    fn boot(server: &MockServer, seed: impl FnOnce(&Connection)) -> GuiHarness {
        let (conn, db_path, td) = fixtures::given_test_database();
        seed(&conn);
        let mut h = GuiHarness::with_db(vec![server.base_url()], conn, db_path, td);
        h.step();
        h
    }

    fn add_fic(conn: &Connection, id: u64) {
        let fic = fixtures::given_sample_fanfiction(id, &format!("Fic {id}"));
        fixtures::when_fanfiction_added_to_db(conn, &fic).unwrap();
    }

    fn add_deleted_fic(conn: &Connection, id: u64) {
        add_fic(conn, id);
        fixtures::when_fanfiction_deleted_from_db(conn, id).unwrap();
    }

    fn library(h: &GuiHarness) -> Vec<u64> {
        let fics = SqliteRepository::new(&h.conn).list_fanfictions().unwrap();
        let mut ids: Vec<u64> = fics.iter().map(|f| f.id).collect();
        ids.sort_unstable();
        ids
    }

    fn new_shelf(conn: &Connection, name: &str) -> u64 {
        SqliteRepository::new(conn)
            .create_shelf(name, None)
            .unwrap()
            .id
    }

    fn on_shelf(h: &GuiHarness, shelf_id: u64) -> Vec<u64> {
        let mut ids: Vec<u64> = SqliteRepository::new(&h.conn)
            .list_fics_in_shelf(shelf_id)
            .unwrap()
            .into_iter()
            .map(|f| f.id)
            .collect();
        ids.sort_unstable();
        ids
    }

    fn announced(h: &GuiHarness) -> Vec<u64> {
        h.app
            .inbox_messages()
            .iter()
            .filter_map(|m| match &m.content {
                MessageContent::NewFromSubscription { fic_id, .. } => Some(*fic_id),
                _ => None,
            })
            .collect()
    }

    fn finish_tasks(h: &mut GuiHarness) {
        assert!(h.wait_for_tasks(2000));
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(10));
            h.step();
        }
    }

    fn check_all(h: &mut GuiHarness) {
        let ids: Vec<u64> = h.app.subscriptions().iter().map(|s| s.id).collect();
        for id in ids {
            h.app.check_subscription_now(id);
        }
        finish_tasks(h);
    }

    fn follow(h: &mut GuiHarness, target: SubscriptionTarget, shelf_id: Option<u64>) -> u64 {
        h.app.subscribe_to(target.clone(), shelf_id, false);
        finish_tasks(h);
        h.app
            .subscriptions()
            .iter()
            .find(|s| s.target == target)
            .unwrap()
            .id
    }

    fn wait_for_question(h: &mut GuiHarness) -> TaskState {
        for _ in 0..400 {
            h.step();
            let waiting = h.app.task_states().into_iter().find(|t| {
                matches!(t.status, TaskStatus::NeedsConfirmation(_))
                    && matches!(
                        t.kind,
                        TaskKind::Import {
                            source: ImportSource::Subscription { .. }
                        }
                    )
            });
            if let Some(task) = waiting {
                return task;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!("the app never asked before a big import");
    }

    fn given_failing(server: &MockServer, path: &str) -> usize {
        let path = format!("^{path}$");
        server
            .mock(|when, then| {
                when.method(GET).path_matches(path);
                then.status(500);
            })
            .id
    }

    fn failed_task(h: &GuiHarness) -> u64 {
        h.app
            .task_states()
            .into_iter()
            .find(|t| matches!(t.status, TaskStatus::Failed(_)))
            .unwrap()
            .id
    }

    #[test]
    fn every_kind_of_subscription_shelves_new_fics_and_the_ones_you_already_had() {
        for target in every_kind() {
            let server = MockServer::start();
            let work = given_any_work(&server);
            let mut list = serve(
                &server,
                &target,
                3,
                &[
                    (12, "03 Nov 2026"),
                    (11, "02 Nov 2026"),
                    (10, "01 Nov 2026"),
                ],
            );
            let mut shelf = 0;
            let mut h = boot(&server, |conn| {
                for id in [11, 21, 30] {
                    add_fic(conn, id);
                }
                for id in [10, 22] {
                    add_deleted_fic(conn, id);
                }
                shelf = new_shelf(conn, "Followed");
            });
            h.app.open_view(View::Shelf(shelf));

            follow(&mut h, target.clone(), Some(shelf));

            assert_eq!(on_shelf(&h, shelf), [11, 12], "{target:?}");
            assert!(announced(&h).is_empty());
            work.assert_calls(1);

            list.delete();
            serve(
                &server,
                &target,
                6,
                &[
                    (20, "12 Nov 2026"),
                    (21, "11 Nov 2026"),
                    (22, "10 Nov 2026"),
                    (12, "03 Nov 2026"),
                    (11, "02 Nov 2026"),
                    (10, "01 Nov 2026"),
                ],
            );
            check_all(&mut h);

            assert_eq!(on_shelf(&h, shelf), [11, 12, 20, 21], "{target:?}");
            assert_eq!(announced(&h), [20]);
            work.assert_calls(2);
            assert_eq!(h.app.shelf_count(shelf), 4);
            assert_eq!(h.app.visible_ids().len(), 4);
            assert_eq!(h.app.fics().len(), 5);
        }
    }

    #[test]
    fn a_first_import_leaves_out_the_fics_you_deleted() {
        for target in every_kind() {
            let server = MockServer::start();
            let work = given_any_work(&server);
            serve(
                &server,
                &target,
                2,
                &[(11, "02 Nov 2026"), (10, "01 Nov 2026")],
            );
            let mut h = boot(&server, |conn| add_deleted_fic(conn, 10));

            follow(&mut h, target.clone(), None);

            assert_eq!(library(&h), [11], "{target:?}");
            work.assert_calls(1);
        }
    }

    #[test]
    fn the_open_shelf_and_its_count_refresh_when_nothing_had_to_be_downloaded() {
        let server = MockServer::start();
        serve(&server, &author(), 1, &[(11, "02 Nov 2026")]);
        let mut shelf = 0;
        let mut h = boot(&server, |conn| {
            add_fic(conn, 11);
            shelf = new_shelf(conn, "Followed");
        });
        h.app.open_view(View::Shelf(shelf));
        h.app.select_fic(11);

        h.app.subscribe_to(author(), Some(shelf), false);
        finish_tasks(&mut h);

        assert_eq!(h.app.shelf_count(shelf), 1);
        assert_eq!(h.app.visible_ids(), [11]);
        assert!(on_shelf(&h, shelf).contains(&11));
    }

    #[test]
    fn a_fic_taken_off_the_shelf_never_comes_back_even_after_updates_and_restarts() {
        let server = MockServer::start();
        given_any_work(&server);
        let works = [(12, "03 Nov 2026"), (11, "02 Nov 2026")];
        let lists = [
            serve(&server, &author(), 2, &works),
            serve(&server, &collection(), 0, &[(90, "01 Nov 2026")]),
        ];
        let mut shelf = 0;
        let mut h = boot(&server, |conn| {
            add_fic(conn, 11);
            shelf = new_shelf(conn, "Followed");
        });
        follow(&mut h, author(), Some(shelf));
        follow(&mut h, collection(), Some(shelf));
        assert_eq!(on_shelf(&h, shelf), [11, 12, 90]);

        h.app.remove_fic_from_shelf(11, shelf).unwrap();
        h.app.bulk_remove_from_shelf(&[12], shelf);
        for mut list in lists {
            list.delete();
        }
        let updated = [(11, "21 Nov 2026"), (12, "20 Nov 2026")];
        let lists = [
            serve(&server, &author(), 2, &updated),
            serve(&server, &collection(), 2, &updated),
        ];
        check_all(&mut h);
        assert_eq!(on_shelf(&h, shelf), [90]);

        for mut list in lists {
            list.assert_calls(1);
            list.delete();
        }
        let updated = [(12, "26 Nov 2026"), (11, "25 Nov 2026")];
        serve(&server, &author(), 2, &updated);
        serve(&server, &collection(), 2, &updated);
        h.restart(vec![server.base_url()]);
        check_all(&mut h);
        assert_eq!(on_shelf(&h, shelf), [90]);

        h.app.add_fic_to_shelf(11, shelf).unwrap();
        assert_eq!(on_shelf(&h, shelf), [11, 90]);
    }

    #[test]
    fn a_shelf_set_or_changed_later_only_gets_later_finds() {
        let server = MockServer::start();
        given_any_work(&server);
        let mut list = serve(
            &server,
            &author(),
            2,
            &[(12, "03 Nov 2026"), (11, "02 Nov 2026")],
        );
        let (mut first, mut second) = (0, 0);
        let mut h = boot(&server, |conn| {
            add_fic(conn, 11);
            first = new_shelf(conn, "First");
            second = new_shelf(conn, "Second");
        });
        let id = follow(&mut h, author(), None);

        h.app.set_subscription_shelf(id, Some(first));
        assert_eq!(h.app.subscriptions()[0].shelf_id, Some(first));
        list.delete();
        let mut list = serve(
            &server,
            &author(),
            3,
            &[
                (13, "12 Nov 2026"),
                (12, "11 Nov 2026"),
                (11, "10 Nov 2026"),
            ],
        );
        check_all(&mut h);
        assert_eq!(on_shelf(&h, first), [13]);
        list.assert_calls(1);

        h.app.set_subscription_shelf(id, Some(second));
        list.delete();
        let mut list = serve(
            &server,
            &author(),
            4,
            &[(14, "22 Nov 2026"), (13, "21 Nov 2026")],
        );
        check_all(&mut h);
        assert_eq!(on_shelf(&h, first), [13]);
        assert_eq!(on_shelf(&h, second), [14]);

        h.app.set_subscription_shelf(id, None);
        list.delete();
        serve(&server, &author(), 5, &[(15, "25 Nov 2026")]);
        check_all(&mut h);
        assert_eq!(on_shelf(&h, second), [14]);
        assert_eq!(announced(&h).len(), 3);
    }

    #[test]
    fn subscriptions_from_an_older_version_leave_their_earlier_finds_alone() {
        let server = MockServer::start();
        given_any_work(&server);
        let (conn, db_path, td) = fixtures::given_test_database();
        add_fic(&conn, 11);
        add_fic(&conn, 12);
        let shelf = new_shelf(&conn, "Followed");
        conn.execute_batch(
            "DROP TABLE subscription_find;
             DROP TABLE shelf_removal;
             ALTER TABLE subscription DROP COLUMN shelf_id;
             ALTER TABLE subscription DROP COLUMN restore_deleted;
             DROP TABLE own_columns;
             PRAGMA user_version = 12;",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO subscription (kind, target, created_at, last_checked_at, newest_seen, seen_ids)
             VALUES ('user', 'Robin', ?1, ?1, '2026-11-02T00:00:00+00:00', '[12]')",
            [Utc::now().to_rfc3339()],
        )
        .unwrap();
        drop(conn);
        let conn = open_configured_db(&db_path).unwrap();
        let mut newer = fixtures::given_sample_fanfiction(13, "Published later");
        newer.date_published = "2026-11-10T00:00:00Z".parse().unwrap();
        fixtures::when_fanfiction_added_to_db(&conn, &newer).unwrap();
        let mut h = GuiHarness::with_db(vec![server.base_url()], conn, db_path, td);
        let subscription = h.app.subscriptions()[0].clone();
        assert_eq!(subscription.shelf_id, None);

        h.app.set_subscription_shelf(subscription.id, Some(shelf));
        serve(
            &server,
            &author(),
            4,
            &[
                (14, "20 Nov 2026"),
                (13, "19 Nov 2026"),
                (12, "18 Nov 2026"),
                (11, "17 Nov 2026"),
            ],
        );
        check_all(&mut h);

        assert_eq!(on_shelf(&h, shelf), [13, 14]);
    }

    #[test]
    fn deleting_the_shelf_mid_import_still_adds_every_fic() {
        let server = MockServer::start();
        let body = std::fs::read_to_string("tests/fixtures/ao3_fic_example1.html").unwrap();
        server.mock(|when, then| {
            when.method(GET).path_matches(r"^/works/\d+$");
            then.status(200)
                .delay(Duration::from_millis(100))
                .body(body);
        });
        let mut list = serve(
            &server,
            &author(),
            3,
            &[
                (13, "03 Nov 2026"),
                (12, "02 Nov 2026"),
                (11, "01 Nov 2026"),
            ],
        );
        let mut shelf = 0;
        let mut h = boot(&server, |conn| shelf = new_shelf(conn, "Followed"));

        h.app.subscribe_to(author(), Some(shelf), false);
        for _ in 0..400 {
            h.step();
            if !h.app.fics().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        h.app.delete_shelf(shelf).unwrap();
        finish_tasks(&mut h);

        assert_eq!(h.app.fics().len(), 3);
        assert_eq!(h.app.failed_task_count(), 0);
        assert_eq!(h.app.subscriptions()[0].shelf_id, None);

        list.delete();
        serve(&server, &author(), 4, &[(14, "10 Nov 2026")]);
        check_all(&mut h);
        assert_eq!(h.app.fics().len(), 4);
        assert_eq!(announced(&h), [14]);
    }

    #[test]
    fn a_failed_download_lands_on_the_shelf_once_retried() {
        let server = MockServer::start();
        let mut broken = server.mock(|when, then| {
            when.method(GET).path_matches(r"^/works/\d+$");
            then.status(500);
        });
        serve(
            &server,
            &author(),
            2,
            &[(12, "02 Nov 2026"), (11, "01 Nov 2026")],
        );
        let mut shelf = 0;
        let mut h = boot(&server, |conn| shelf = new_shelf(conn, "Followed"));
        let id = follow(&mut h, author(), Some(shelf));
        assert_eq!(h.app.failed_task_count(), 2);
        assert!(on_shelf(&h, shelf).is_empty());

        broken.delete();
        given_any_work(&server);
        h.app.submit_add_fic("11");
        finish_tasks(&mut h);
        assert!(on_shelf(&h, shelf).is_empty());

        h.app.unsubscribe(id);
        for _ in 0..2 {
            h.app.retry_task(failed_task(&h));
            finish_tasks(&mut h);
        }

        assert_eq!(h.app.failed_task_count(), 0);
        assert_eq!(on_shelf(&h, shelf), [11, 12]);
        assert_eq!(h.app.shelf_count(shelf), 2);
    }

    #[test]
    fn a_fic_found_by_two_subscriptions_at_once_lands_on_both_shelves() {
        let server = MockServer::start();
        let work = given_any_work(&server);
        let works = [(12, "20 Nov 2026"), (11, "19 Nov 2026")];
        serve(&server, &author(), 2, &works);
        serve(&server, &collection(), 2, &works);
        let mut shelves = Vec::new();
        let h = &mut boot(&server, |conn| {
            let repo = SqliteRepository::new(conn);
            for (target, name) in [(author(), "Robin"), (collection(), "Yuletide")] {
                let shelf = new_shelf(conn, name);
                let subscription = repo.add_subscription(&target, false).unwrap();
                repo.set_subscription_shelf(subscription.id, Some(shelf))
                    .unwrap();
                shelves.push(shelf);
            }
        });
        finish_tasks(h);

        assert_eq!(on_shelf(h, shelves[0]), [11, 12]);
        assert_eq!(on_shelf(h, shelves[1]), [11, 12]);
        assert_eq!(h.app.failed_task_count(), 0);
        work.assert_calls(2);
    }

    #[test]
    fn a_big_import_shelves_nothing_until_you_choose_to_add_it_all() {
        let server = MockServer::start();
        given_any_work(&server);
        let works = [(12, "02 Nov 2026"), (11, "01 Nov 2026")];
        serve(&server, &author(), 150, &works);
        serve(&server, &collection(), 150, &works);
        let mut shelf = 0;
        let mut h = boot(&server, |conn| {
            add_fic(conn, 11);
            shelf = new_shelf(conn, "Followed");
        });

        h.app.subscribe_to(author(), Some(shelf), false);
        let question = wait_for_question(&mut h);
        h.app.only_new_from_now(question.id);
        finish_tasks(&mut h);
        assert!(on_shelf(&h, shelf).is_empty());

        h.app.subscribe_to(collection(), Some(shelf), false);
        let question = wait_for_question(&mut h);
        assert!(on_shelf(&h, shelf).is_empty());
        h.app.confirm_import(question.id);
        finish_tasks(&mut h);
        assert_eq!(on_shelf(&h, shelf), [11, 12]);
    }

    #[test]
    fn unsubscribing_leaves_the_fics_on_the_shelf() {
        let server = MockServer::start();
        given_any_work(&server);
        serve(&server, &author(), 1, &[(11, "02 Nov 2026")]);
        let mut shelf = 0;
        let mut h = boot(&server, |conn| shelf = new_shelf(conn, "Followed"));
        let id = follow(&mut h, author(), Some(shelf));

        h.app.unsubscribe(id);

        assert!(h.app.subscriptions().is_empty());
        assert_eq!(on_shelf(&h, shelf), [11]);
        assert_eq!(
            SqliteRepository::new(&h.conn)
                .list_fanfictions()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn the_shelf_is_picked_when_subscribing_and_changed_from_the_subscriptions_page() {
        let server = MockServer::start();
        given_any_work(&server);
        serve(&server, &author(), 1, &[(11, "02 Nov 2026")]);
        let (mut parent, mut child) = (0, 0);
        let mut h = boot(&server, |conn| {
            let repo = SqliteRepository::new(conn);
            parent = new_shelf(conn, "Favourites");
            child = repo.create_shelf("Long ones", Some(parent)).unwrap().id;
            repo.upsert_auto_shelf(
                None,
                "Automatic",
                None,
                AutoShelfCriteria {
                    logic: ClauseLogic::And,
                    clauses: vec![Clause::Author("Robin".to_string())],
                },
            )
            .unwrap();
        });
        h.app.open_view(View::Subscriptions);

        h.click_text("+ New subscription", Primary);
        h.step_with_input(egui::RawInput {
            events: vec![egui::Event::Text("Robin".to_string())],
            ..Default::default()
        });
        let before = h.click_text("No shelf", Primary);
        let count = |shown: &[String], text: &str| shown.iter().filter(|t| *t == text).count();
        assert_eq!(count(&before, "Favourites"), 2, "{before:?}");
        assert_eq!(count(&before, "Automatic"), 1, "{before:?}");
        h.click_text("Favourites \u{203A} Long ones", Primary);
        h.click_text("Subscribe", Primary);
        finish_tasks(&mut h);
        assert_eq!(h.app.subscriptions()[0].shelf_id, Some(child));
        assert_eq!(on_shelf(&h, child), [11]);

        h.click_text("Long ones", Primary);
        h.click_text("Favourites", Primary);
        assert_eq!(h.app.subscriptions()[0].shelf_id, Some(parent));

        h.click_text("Favourites", Primary);
        h.click_text("No shelf", Primary);
        assert_eq!(h.app.subscriptions()[0].shelf_id, None);
    }

    #[test]
    fn deleted_fics_come_back_once_when_asked_for_and_stay_deleted_afterwards() {
        for target in every_kind() {
            let server = MockServer::start();
            let work = given_any_work(&server);
            let mut list = serve(
                &server,
                &target,
                3,
                &[
                    (12, "03 Nov 2026"),
                    (11, "02 Nov 2026"),
                    (10, "01 Nov 2026"),
                ],
            );
            let (mut shelf, mut old_shelf) = (0, 0);
            let mut h = boot(&server, |conn| {
                let repo = SqliteRepository::new(conn);
                shelf = new_shelf(conn, "Followed");
                old_shelf = new_shelf(conn, "Before");
                for id in [10, 11, 22] {
                    add_fic(conn, id);
                    repo.add_fic_to_shelf(id, shelf).unwrap();
                    repo.add_fic_to_shelf(id, old_shelf).unwrap();
                    repo.remove_fic_from_shelf(id, shelf).unwrap();
                }
                for id in [10, 22] {
                    fixtures::when_fanfiction_deleted_from_db(conn, id).unwrap();
                }
            });

            h.app.subscribe_to(target.clone(), Some(shelf), true);
            finish_tasks(&mut h);

            assert_eq!(library(&h), [10, 11, 12], "{target:?}");
            assert_eq!(on_shelf(&h, shelf), [10, 12], "{target:?}");
            assert_eq!(on_shelf(&h, old_shelf), [11]);
            assert!(announced(&h).is_empty());
            work.assert_calls(2);

            for id in [10, 12] {
                fixtures::when_fanfiction_deleted_from_db(&h.conn, id).unwrap();
            }
            list.delete();
            serve(
                &server,
                &target,
                5,
                &[
                    (20, "12 Nov 2026"),
                    (22, "11 Nov 2026"),
                    (12, "10 Nov 2026"),
                    (11, "09 Nov 2026"),
                    (10, "08 Nov 2026"),
                ],
            );
            h.restart(vec![server.base_url()]);
            check_all(&mut h);

            assert_eq!(library(&h), [11, 20], "{target:?}");
            assert_eq!(announced(&h), [20]);
        }
    }

    #[test]
    fn a_restored_fic_starts_over_like_one_added_again_by_hand() {
        let server = MockServer::start();
        given_any_work(&server);
        serve(&server, &author(), 1, &[(10, "01 Nov 2026")]);
        let mut h = boot(&server, |conn| {
            for id in [10, 11] {
                let mut fic = fixtures::given_sample_fanfiction(id, "Read and rated");
                fic.personal_note = Some("Loved it".to_string());
                fic.user_rating = Some(UserRating::Five);
                fic.reading_status = ReadingStatus::Read;
                fic.read_count = 3;
                fic.last_chapter_read = Some(1);
                fixtures::when_fanfiction_added_to_db(conn, &fic).unwrap();
                fixtures::when_fanfiction_deleted_from_db(conn, id).unwrap();
            }
        });

        h.app.submit_add_fic("11");
        finish_tasks(&mut h);
        h.app.subscribe_to(author(), None, true);
        finish_tasks(&mut h);

        let yours = |id: u64| {
            let fic = SqliteRepository::new(&h.conn)
                .get_fanfiction_by_id(id)
                .unwrap();
            (
                fic.personal_note,
                fic.user_rating,
                fic.reading_status,
                fic.read_count,
                fic.last_chapter_read,
            )
        };
        assert_eq!(yours(10), yours(11));
        assert_eq!(yours(10), (None, None, ReadingStatus::PlanToRead, 0, None));
    }

    #[test]
    fn deleted_fics_count_in_the_question_and_only_import_all_brings_them_back() {
        let server = MockServer::start();
        given_any_work(&server);
        let series = SubscriptionTarget::Series { id: SERIES_ID };
        let parts: Vec<(u64, &str)> = (1000..1101).map(|id| (id, "01 Nov 2026")).collect();
        serve(&server, &series, 101, &parts);
        let works = [(12, "02 Nov 2026"), (10, "01 Nov 2026")];
        let mut list = serve(&server, &author(), 150, &works);
        let mut other = serve(&server, &collection(), 150, &works);
        let mut h = boot(&server, |conn| {
            for (id, _) in &parts {
                add_deleted_fic(conn, *id);
            }
            add_deleted_fic(conn, 10);
        });

        h.app.subscribe_to(series, None, true);
        let question = wait_for_question(&mut h);
        let TaskStatus::NeedsConfirmation(message) = &question.status else {
            unreachable!()
        };
        assert!(message.contains("has 101 fics"), "{message}");
        h.app.only_new_from_now(question.id);
        check_all(&mut h);
        assert!(library(&h).is_empty());

        h.app.subscribe_to(author(), None, true);
        let question = wait_for_question(&mut h);
        h.app.only_new_from_now(question.id);
        list.delete();
        serve(
            &server,
            &author(),
            150,
            &[(10, "20 Nov 2026"), (12, "02 Nov 2026")],
        );
        h.restart(vec![server.base_url()]);
        check_all(&mut h);
        assert!(library(&h).is_empty());

        h.app.subscribe_to(collection(), None, true);
        let question = wait_for_question(&mut h);
        other.delete();
        let broken = given_failing(&server, "/collections/Yuletide/works");
        h.app.confirm_import(question.id);
        finish_tasks(&mut h);
        assert_eq!(h.app.failed_task_count(), 1);
        Mock::new(broken, &server).delete();
        serve(&server, &collection(), 150, &works);
        h.app.retry_task(failed_task(&h));
        let question = wait_for_question(&mut h);
        assert!(library(&h).is_empty());
        h.app.confirm_import(question.id);
        finish_tasks(&mut h);
        assert_eq!(library(&h), [10, 12]);
    }

    #[test]
    fn deleted_fics_still_come_back_after_failures_and_a_restart() {
        let server = MockServer::start();
        let list = given_failing(&server, "/users/Robin/works");
        let mut shelf = 0;
        let mut h = boot(&server, |conn| {
            let repo = SqliteRepository::new(conn);
            shelf = new_shelf(conn, "Followed");
            add_fic(conn, 10);
            repo.add_fic_to_shelf(10, shelf).unwrap();
            repo.remove_fic_from_shelf(10, shelf).unwrap();
            repo.delete_fanfiction(10).unwrap();
        });
        h.app.subscribe_to(author(), Some(shelf), true);
        finish_tasks(&mut h);
        assert_eq!(h.app.failed_task_count(), 1);

        Mock::new(list, &server).delete();
        serve(&server, &author(), 1, &[(10, "01 Nov 2026")]);
        let work = given_failing(&server, r"/works/\d+");
        h.restart(vec![server.base_url()]);
        check_all(&mut h);
        assert_eq!(h.app.failed_task_count(), 1);
        assert!(library(&h).is_empty());

        Mock::new(work, &server).delete();
        given_any_work(&server);
        h.app.retry_task(failed_task(&h));
        finish_tasks(&mut h);
        assert_eq!(library(&h), [10]);
        assert_eq!(on_shelf(&h, shelf), [10]);
    }

    #[test]
    fn retrying_an_old_failed_import_does_not_bring_back_what_you_deleted_since() {
        let server = MockServer::start();
        given_any_work(&server);
        let list = given_failing(&server, "/users/Robin/works");
        let mut h = boot(&server, |conn| add_deleted_fic(conn, 10));
        h.app.subscribe_to(author(), None, true);
        finish_tasks(&mut h);
        let old = failed_task(&h);

        Mock::new(list, &server).delete();
        serve(&server, &author(), 1, &[(10, "01 Nov 2026")]);
        check_all(&mut h);
        assert_eq!(library(&h), [10]);

        fixtures::when_fanfiction_deleted_from_db(&h.conn, 10).unwrap();
        h.app.retry_task(old);
        finish_tasks(&mut h);
        assert!(library(&h).is_empty());
    }

    #[test]
    fn the_dialog_offers_to_bring_back_deleted_fics_for_every_kind_and_starts_unticked() {
        let server = MockServer::start();
        given_any_work(&server);
        let [author, collection, series, search] = every_kind();
        let kinds = [
            ("Author", "Robin".to_string(), author),
            ("Collection", "Yuletide".to_string(), collection),
            ("Series", SERIES_ID.to_string(), series),
            (
                "AO3 search",
                format!("https://archiveofourown.org{}", search.key()),
                search,
            ),
        ];
        let unticked = SubscriptionTarget::User {
            name: "Robin".to_string(),
            pseud: Some("Alt".to_string()),
        };
        serve(&server, &unticked, 1, &[(14, "01 Nov 2026")]);
        for (id, (_, _, target)) in (10..).zip(&kinds) {
            serve(&server, target, 1, &[(id, "01 Nov 2026")]);
        }
        let mut h = boot(&server, |conn| {
            for id in 10..15 {
                add_deleted_fic(conn, id);
            }
        });
        h.app.open_view(View::Subscriptions);

        let mut subscribe = |tick: bool, kind: &str, input: &str| {
            h.click_text("+ New subscription", Primary);
            h.click_text(kind, Primary);
            h.step_with_input(egui::RawInput {
                events: vec![egui::Event::Text(input.to_string())],
                ..Default::default()
            });
            if tick {
                h.click_text("Bring back fics I deleted", Primary);
            }
            h.click_text("Subscribe", Primary);
            finish_tasks(&mut h);
            library(&h)
        };

        for (count, (kind, input, _)) in (1..).zip(&kinds) {
            assert_eq!(subscribe(true, kind, input).len(), count, "{kind}");
        }
        let brought_back = subscribe(false, "Author", "Robin/Alt");
        assert_eq!(brought_back, [10, 11, 12, 13]);
    }
}
