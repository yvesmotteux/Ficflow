#[cfg(test)]
mod tests {
    use std::time::Duration;

    use chrono::{NaiveDate, Utc};
    use httpmock::Method::GET;
    use httpmock::{Mock, MockServer};

    use ficflow::domain::fanfiction::FanfictionOps;
    use ficflow::domain::inbox::MessageContent;
    use ficflow::domain::subscription::{SubscriptionOps, SubscriptionTarget, Watermark};
    use ficflow::infrastructure::SqliteRepository;
    use ficflow::infrastructure::external::ao3::parser::parse_series_page;
    use ficflow::interfaces::gui::{ImportSource, TaskKind, TaskState, TaskStatus, View};

    use crate::common::fixtures;
    use crate::harness::GuiHarness;

    const AUTHOR: &str = "KayleySayer";
    const AUTHOR_PATH: &str = "/users/KayleySayer/works";
    const NEWEST: u64 = 96703796;
    const SECOND: u64 = 96172631;

    fn fixture(path: &str) -> String {
        std::fs::read_to_string(format!("tests/fixtures/{path}.html")).unwrap()
    }

    fn author() -> SubscriptionTarget {
        SubscriptionTarget::User {
            name: AUTHOR.to_string(),
            pseud: None,
        }
    }

    fn given_any_work(server: &MockServer) {
        server.mock(|when, then| {
            when.method(GET).path_matches(r"^/works/\d+$");
            then.status(200).body(fixture("ao3_fic_example1"));
        });
    }

    fn serve_pages<'a>(server: &'a MockServer, path: &str, pages: &[&str]) -> Vec<Mock<'a>> {
        let mut mocks = vec![{
            let first = fixture(&format!("lists/{}", pages[0]));
            server.mock(|when, then| {
                when.method(GET).path(path).query_param_missing("page");
                then.status(200).body(first);
            })
        }];
        for (i, name) in pages.iter().enumerate().skip(1) {
            let body = fixture(&format!("lists/{name}"));
            let page = (i + 1).to_string();
            mocks.push(server.mock(|when, then| {
                when.method(GET).path(path).query_param("page", page);
                then.status(200).body(body);
            }));
        }
        mocks
    }

    fn serve_author(server: &MockServer) -> Vec<Mock<'_>> {
        serve_pages(
            server,
            AUTHOR_PATH,
            &["user_works_p1", "user_works_p2", "user_works_p3"],
        )
    }

    struct Seed<'a> {
        library: &'a [u64],
        deleted: &'a [u64],
        watermark: Option<Watermark>,
        checked_hours_ago: i64,
    }

    fn boot(server: &MockServer, seed: Seed<'_>) -> GuiHarness {
        let (conn, db_path, td) = fixtures::given_test_database();
        for id in seed.library.iter().chain(seed.deleted) {
            let fic = fixtures::given_sample_fanfiction(*id, &format!("Fic {id}"));
            fixtures::when_fanfiction_added_to_db(&conn, &fic).unwrap();
        }
        for id in seed.deleted {
            fixtures::when_fanfiction_deleted_from_db(&conn, *id).unwrap();
        }
        let repo = SqliteRepository::new(&conn);
        let subscription = repo.add_subscription(&author(), false).unwrap();
        repo.mark_subscription_checked(
            subscription.id,
            Utc::now() - chrono::Duration::hours(seed.checked_hours_ago),
        )
        .unwrap();
        if let Some(watermark) = &seed.watermark {
            repo.set_subscription_watermark(subscription.id, watermark)
                .unwrap();
        }
        let mut h = GuiHarness::with_db(vec![server.base_url()], conn, db_path, td);
        h.step();
        h
    }

    fn fresh_harness(server: &MockServer) -> GuiHarness {
        let mut h = GuiHarness::new(vec![server.base_url()]);
        h.step();
        h
    }

    fn day(y: i32, m: u32, d: u32) -> chrono::DateTime<Utc> {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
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

    fn settle(h: &mut GuiHarness) {
        wait_until(h, 40, |_| false);
    }

    fn subscription_task(h: &GuiHarness) -> Option<TaskState> {
        h.app.task_states().into_iter().find(|t| {
            matches!(
                t.kind,
                TaskKind::Import {
                    source: ImportSource::Subscription { .. }
                }
            )
        })
    }

    fn checking(h: &GuiHarness) -> bool {
        h.app.task_states().into_iter().any(|t| {
            matches!(
                t.kind,
                TaskKind::Import {
                    source: ImportSource::Subscription { .. }
                }
            ) && matches!(
                t.status,
                TaskStatus::Running | TaskStatus::NeedsConfirmation(_)
            )
        })
    }

    fn new_work_messages(h: &GuiHarness) -> Vec<(u64, String)> {
        h.app
            .inbox_messages()
            .iter()
            .filter_map(|m| match &m.content {
                MessageContent::NewFromSubscription {
                    fic_id,
                    subscription,
                    ..
                } => Some((*fic_id, subscription.clone())),
                _ => None,
            })
            .collect()
    }

    fn stored_watermark(h: &GuiHarness) -> Option<Watermark> {
        let repo = SqliteRepository::new(&h.conn);
        repo.list_subscriptions().unwrap()[0].watermark.clone()
    }

    fn in_library(h: &GuiHarness, id: u64) -> bool {
        h.app.fics().iter().any(|f| f.id == id)
    }

    #[test]
    fn subscribing_to_an_author_adds_their_works_without_inbox_messages() {
        let server = MockServer::start();
        given_any_work(&server);
        serve_author(&server);
        let mut h = fresh_harness(&server);

        h.app.subscribe_to(author(), None, false);
        assert!(h.wait_for_tasks(2000));

        assert_eq!(h.app.fics().len(), 42);
        assert_eq!(
            subscription_task(&h).unwrap().display,
            "Works by KayleySayer: 42 fics added"
        );
        assert!(h.app.inbox_messages().is_empty());
        let subscriptions = h.app.subscriptions();
        assert_eq!(subscriptions.len(), 1);
        assert!(subscriptions[0].last_checked_at.is_some());
        assert_eq!(
            stored_watermark(&h),
            Some(Watermark {
                day: day(2026, 11, 25),
                ids: vec![NEWEST],
            })
        );
        assert!(h.app.is_subscribed(&author()));
    }

    #[test]
    fn subscribing_twice_to_the_same_author_is_refused() {
        let server = MockServer::start();
        given_any_work(&server);
        serve_author(&server);
        let mut h = fresh_harness(&server);
        h.app.subscribe_to(author(), None, false);
        assert!(h.wait_for_tasks(2000));

        h.app.subscribe_to(author(), None, false);
        settle(&mut h);

        assert_eq!(h.app.subscriptions().len(), 1);
    }

    #[test]
    fn a_due_check_reads_only_the_first_page_and_announces_each_new_work() {
        let server = MockServer::start();
        given_any_work(&server);
        let pages = serve_author(&server);
        let mut h = boot(
            &server,
            Seed {
                library: &[],
                deleted: &[],
                watermark: Some(Watermark {
                    day: day(2026, 10, 31),
                    ids: vec![SECOND],
                }),
                checked_hours_ago: 7,
            },
        );

        assert!(wait_until(&mut h, 400, |h| new_work_messages(h).len() == 1));
        settle(&mut h);

        assert_eq!(
            new_work_messages(&h),
            vec![(NEWEST, "Works by KayleySayer".to_string())]
        );
        assert!(in_library(&h, NEWEST));
        assert!(!in_library(&h, SECOND));
        assert_eq!(h.app.fics().len(), 1);
        pages[0].assert_calls(1);
        pages[1].assert_calls(0);
        assert_eq!(
            stored_watermark(&h),
            Some(Watermark {
                day: day(2026, 11, 25),
                ids: vec![NEWEST],
            })
        );
    }

    #[test]
    fn a_recently_checked_subscription_waits_for_its_turn() {
        let server = MockServer::start();
        given_any_work(&server);
        let pages = serve_author(&server);
        let mut h = boot(
            &server,
            Seed {
                library: &[],
                deleted: &[],
                watermark: Some(Watermark {
                    day: day(2026, 10, 31),
                    ids: vec![SECOND],
                }),
                checked_hours_ago: 1,
            },
        );

        settle(&mut h);
        pages[0].assert_calls(0);

        let id = h.app.subscriptions()[0].id;
        h.app.check_subscription_now(id);
        assert!(wait_until(&mut h, 400, |h| in_library(h, NEWEST)));
        pages[0].assert_calls(1);
    }

    #[test]
    fn nothing_new_leaves_no_trace_in_tasks() {
        let server = MockServer::start();
        given_any_work(&server);
        let pages = serve_author(&server);
        let mut h = boot(
            &server,
            Seed {
                library: &[NEWEST],
                deleted: &[],
                watermark: Some(Watermark {
                    day: day(2026, 10, 31),
                    ids: vec![SECOND],
                }),
                checked_hours_ago: 7,
            },
        );

        assert!(wait_until(&mut h, 400, |h| pages[0].calls() == 1 && !checking(h)));
        settle(&mut h);
        assert!(subscription_task(&h).is_none());

        assert!(new_work_messages(&h).is_empty());
        assert_eq!(h.app.fics().len(), 1);
    }

    #[test]
    fn a_fic_you_deleted_is_not_added_back_by_a_subscription() {
        let server = MockServer::start();
        given_any_work(&server);
        let pages = serve_author(&server);
        let mut h = boot(
            &server,
            Seed {
                library: &[],
                deleted: &[NEWEST],
                watermark: Some(Watermark {
                    day: day(2026, 10, 31),
                    ids: vec![SECOND],
                }),
                checked_hours_ago: 7,
            },
        );

        assert!(wait_until(&mut h, 400, |h| pages[0].calls() == 1 && !checking(h)));
        settle(&mut h);
        assert!(subscription_task(&h).is_none());

        assert!(!in_library(&h, NEWEST));
        assert!(new_work_messages(&h).is_empty());
    }

    #[test]
    fn a_big_author_can_be_followed_for_new_works_only() {
        let server = MockServer::start();
        given_any_work(&server);
        let path = "/users/Prolific/works";
        server.mock(|when, then| {
            when.method(GET).path(path).query_param("page", "2");
            then.status(200).body(r#"<div id="main"></div>"#);
        });
        let page = serve_pages(&server, path, &["collection_big"]);
        let mut h = fresh_harness(&server);
        let prolific = SubscriptionTarget::User {
            name: "Prolific".to_string(),
            pseud: None,
        };

        h.app.subscribe_to(prolific, None, false);
        assert!(wait_until(&mut h, 400, |h| subscription_task(h)
            .is_some_and(|t| matches!(
                t.status,
                TaskStatus::NeedsConfirmation(_)
            ))));
        match subscription_task(&h).unwrap().status {
            TaskStatus::NeedsConfirmation(message) => assert_eq!(
                message,
                "Works by Prolific has 112 fics.\nAdding them all would take about 8 min."
            ),
            other => panic!("expected a confirmation request, got {other:?}"),
        }

        h.app.only_new_from_now(subscription_task(&h).unwrap().id);
        h.step();

        let task = subscription_task(&h).unwrap();
        assert!(matches!(task.status, TaskStatus::Done));
        assert_eq!(
            task.display,
            "Works by Prolific: only new works from now on"
        );
        assert!(h.app.fics().is_empty());

        let id = h.app.subscriptions()[0].id;
        h.app.check_subscription_now(id);
        assert!(wait_until(&mut h, 400, |h| page[0].calls() == 2 && !checking(h)));
        settle(&mut h);

        assert!(h.app.fics().is_empty());
        assert!(new_work_messages(&h).is_empty());
        page[0].assert_calls(2);
    }

    #[test]
    fn unsubscribing_keeps_the_fics_it_added() {
        let server = MockServer::start();
        given_any_work(&server);
        serve_author(&server);
        let mut h = fresh_harness(&server);
        h.app.subscribe_to(author(), None, false);
        assert!(h.wait_for_tasks(2000));

        let id = h.app.subscriptions()[0].id;
        h.app.unsubscribe(id);
        h.step();

        assert!(h.app.subscriptions().is_empty());
        assert!(!h.app.is_subscribed(&author()));
        assert_eq!(h.app.fics().len(), 42);
        let repo = SqliteRepository::new(&h.conn);
        assert_eq!(repo.list_fanfictions().unwrap().len(), 42);
    }

    #[test]
    fn a_collection_subscription_asks_before_importing_a_big_collection() {
        let server = MockServer::start();
        given_any_work(&server);
        let path = "/collections/HP_Yule_Bliss_Parent_Collection/works";
        server.mock(|when, then| {
            when.method(GET).path(path).query_param("page", "2");
            then.status(200).body(r#"<div id="main"></div>"#);
        });
        let page = serve_pages(&server, path, &["collection_big"]);
        let mut h = fresh_harness(&server);
        let collection = SubscriptionTarget::Collection {
            name: "HP_Yule_Bliss_Parent_Collection".to_string(),
        };

        h.app.subscribe_to(collection.clone(), None, false);
        assert!(wait_until(&mut h, 400, |h| subscription_task(h)
            .is_some_and(|t| matches!(
                t.status,
                TaskStatus::NeedsConfirmation(_)
            ))));
        match subscription_task(&h).unwrap().status {
            TaskStatus::NeedsConfirmation(message) => assert_eq!(
                message,
                "Collection HP_Yule_Bliss_Parent_Collection has 112 fics.\n\
                 Adding them all would take about 8 min."
            ),
            other => panic!("expected a confirmation request, got {other:?}"),
        }

        h.app.confirm_import(subscription_task(&h).unwrap().id);
        assert!(h.wait_for_tasks(2000));

        assert_eq!(h.app.fics().len(), 20);
        assert!(h.app.inbox_messages().is_empty());
        assert!(h.app.is_subscribed(&collection));
        assert_eq!(stored_watermark(&h).map(|w| w.day), Some(day(2026, 9, 21)));

        let id = h.app.subscriptions()[0].id;
        h.app.check_subscription_now(id);
        assert!(wait_until(&mut h, 400, |h| page[0].calls() == 3 && !checking(h)));
        settle(&mut h);

        assert_eq!(h.app.fics().len(), 20);
        assert!(new_work_messages(&h).is_empty());
    }

    const SERIES_ID: u64 = 6653231;
    const SERIES_PATH: &str = "/series/6653231";
    const LAST_PART: u64 = 96172631;

    fn series_target() -> SubscriptionTarget {
        SubscriptionTarget::Series { id: SERIES_ID }
    }

    fn series_parts() -> Vec<u64> {
        ["series_p1", "series_p2"]
            .iter()
            .flat_map(|page| {
                parse_series_page(SERIES_ID, &fixture(&format!("lists/{page}")))
                    .unwrap()
                    .series
                    .works
            })
            .map(|work| work.work_id)
            .collect()
    }

    #[test]
    fn subscribing_to_a_series_adds_its_parts_and_shows_its_title() {
        let server = MockServer::start();
        given_any_work(&server);
        serve_pages(&server, SERIES_PATH, &["series_p1", "series_p2"]);
        let mut h = fresh_harness(&server);

        h.app.subscribe_to(series_target(), None, false);
        assert!(h.wait_for_tasks(2000));
        settle(&mut h);

        assert_eq!(h.app.fics().len(), 31);
        assert!(h.app.inbox_messages().is_empty());
        assert_eq!(
            h.app.subscriptions()[0].label(),
            "Series Arslan-tober 2026: Tiny Tales"
        );
        assert!(h.app.is_subscribed(&series_target()));
    }

    #[test]
    fn a_series_check_adds_only_the_parts_it_has_not_seen() {
        let server = MockServer::start();
        given_any_work(&server);
        serve_pages(&server, SERIES_PATH, &["series_p1", "series_p2"]);
        let seen: Vec<u64> = series_parts()
            .into_iter()
            .filter(|id| *id != LAST_PART)
            .collect();
        let (conn, db_path, td) = fixtures::given_test_database();
        let repo = SqliteRepository::new(&conn);
        let subscription = repo.add_subscription(&series_target(), false).unwrap();
        repo.mark_subscription_checked(subscription.id, Utc::now() - chrono::Duration::hours(7))
            .unwrap();
        repo.set_subscription_watermark(
            subscription.id,
            &Watermark {
                day: day(2026, 11, 1),
                ids: seen,
            },
        )
        .unwrap();
        let mut h = GuiHarness::with_db(vec![server.base_url()], conn, db_path, td);

        assert!(wait_until(&mut h, 400, |h| new_work_messages(h).len() == 1));
        settle(&mut h);

        assert_eq!(
            new_work_messages(&h),
            vec![(
                LAST_PART,
                "Series Arslan-tober 2026: Tiny Tales".to_string()
            )]
        );
        assert_eq!(h.app.fics().len(), 1);
        assert!(in_library(&h, LAST_PART));
    }

    #[test]
    fn a_search_subscription_reads_results_newest_updated_first() {
        let server = MockServer::start();
        given_any_work(&server);
        serve_author(&server);
        let results = server.mock(|when, then| {
            when.method(GET)
                .path("/works/search")
                .query_param("work_search[query]", "Arslan")
                .query_param("work_search[sort_column]", "revised_at");
            then.status(200).body(fixture("lists/user_works_p1"));
        });
        let mut h = fresh_harness(&server);
        let search = SubscriptionTarget::Search {
            path: "/works/search?work_search%5Bquery%5D=Arslan&work_search%5Bsort_column%5D=hits"
                .to_string(),
        };

        h.app.subscribe_to(search.clone(), None, false);
        assert!(h.wait_for_tasks(2000));
        settle(&mut h);

        results.assert_calls(1);
        assert_eq!(h.app.fics().len(), 42);
        assert_eq!(h.app.subscriptions()[0].label(), "Search: Arslan");
        assert!(h.app.inbox_messages().is_empty());
        assert_eq!(stored_watermark(&h).map(|w| w.day), Some(day(2026, 11, 25)));
    }

    const FILTERED_SEARCH: &str = "/works?include_work_search%5Brating_ids%5D%5B%5D=10\
         &include_work_search%5Bfandom_ids%5D%5B%5D=136512\
         &exclude_work_search%5Bfreeform_ids%5D%5B%5D=176&tag_id=Wingfic";
    const NAMED_FROM_LINK: &str =
        "Search: Wingfic \u{00B7} 1 ticked tag \u{00B7} General \u{00B7} 1 excluded tag";
    const NAMED_FROM_PAGE: &str = "Search: Wingfic \u{00B7} Hazbin Hotel (Cartoon) \u{00B7} \
         General \u{00B7} not Angst & Caf\u{00E9}s";

    fn boot_with_saved_search(server: &MockServer, path: &str, title: &str) -> GuiHarness {
        let (conn, db_path, td) = fixtures::given_test_database();
        let repo = SqliteRepository::new(&conn);
        let subscription = repo
            .add_subscription(
                &SubscriptionTarget::Search {
                    path: path.to_string(),
                },
                false,
            )
            .unwrap();
        repo.set_subscription_title(subscription.id, title).unwrap();
        repo.mark_subscription_checked(subscription.id, Utc::now())
            .unwrap();
        repo.set_subscription_watermark(
            subscription.id,
            &Watermark {
                day: day(2026, 12, 19),
                ids: vec![96000002],
            },
        )
        .unwrap();
        let mut h = GuiHarness::with_db(vec![server.base_url()], conn, db_path, td);
        h.step();
        h
    }

    fn check_now(h: &mut GuiHarness) {
        let id = h.app.subscriptions()[0].id;
        h.app.check_subscription_now(id);
        assert!(h.wait_for_tasks(2000));
        settle(h);
    }

    #[test]
    fn a_saved_search_is_renamed_from_its_link_then_learns_the_ticked_names() {
        let server = MockServer::start();
        given_any_work(&server);
        let mut page = server.mock(|when, then| {
            when.method(GET)
                .path("/works")
                .query_param("tag_id", "Wingfic");
            then.status(200).body(fixture("lists/filtered_tag_works"));
        });
        let mut h = boot_with_saved_search(&server, FILTERED_SEARCH, "AO3 search");

        assert_eq!(h.app.subscriptions()[0].label(), NAMED_FROM_LINK);
        page.assert_calls(0);

        check_now(&mut h);

        page.assert_calls(1);
        assert_eq!(h.app.subscriptions()[0].label(), NAMED_FROM_PAGE);
        assert_eq!(
            new_work_messages(&h),
            vec![(96000001, NAMED_FROM_PAGE.to_string())]
        );

        page.delete();
        server.mock(|when, then| {
            when.method(GET).path("/works");
            then.status(200).body("<div id=\"main\"></div>");
        });
        h.restart(vec![server.base_url()]);
        h.step();
        check_now(&mut h);

        assert_eq!(h.app.subscriptions()[0].label(), NAMED_FROM_PAGE);
    }

    const WIDTH: f32 = 640.0;

    fn narrow_frame(
        h: &mut GuiHarness,
        time: f64,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        fn collect(shape: &egui::Shape, found: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(text) => found.push((
                    text.galley
                        .rows
                        .iter()
                        .map(|row| row.text())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    text.visual_bounding_rect(),
                )),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, found)),
                _ => {}
            }
        }
        let output = h.step_with_input(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(WIDTH, 600.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        });
        let mut found = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut found);
        }
        found
    }

    #[test]
    fn a_long_search_name_leaves_the_buttons_on_screen_and_hovers_in_full() {
        let server = MockServer::start();
        let path = format!(
            "/works?tag_id=Wingfic&work_search%5Bquery%5D={}",
            "feathers+".repeat(20)
        );
        let mut h = boot_with_saved_search(&server, &path, "AO3 search");
        h.app.open_view(View::Subscriptions);
        for frame in 0..3 {
            narrow_frame(&mut h, f64::from(frame), Vec::new());
        }

        let shown = narrow_frame(&mut h, 3.0, Vec::new());
        let drawn = |start: &str| {
            let (_, rect) = shown
                .iter()
                .find(|(text, _)| text.starts_with(start))
                .unwrap_or_else(|| panic!("{start} not drawn: {shown:?}"));
            *rect
        };
        let name = drawn("Search: Wingfic");
        let check_now = drawn("Check now");
        let unsubscribe = drawn("\u{2715}");
        assert!(unsubscribe.max.x <= WIDTH, "off screen: {unsubscribe:?}");
        assert!(
            name.max.x <= check_now.min.x,
            "{name:?} under {check_now:?}"
        );
        let pointer = name.center();

        narrow_frame(&mut h, 4.0, vec![egui::Event::PointerMoved(pointer)]);
        let full = format!("Wingfic\n{}", "feathers ".repeat(20).trim_end());
        let squash = |text: &str| text.replace([' ', '\n'], "");
        let hovered = (5..12).any(|time| {
            narrow_frame(&mut h, f64::from(time), Vec::new())
                .iter()
                .any(|(text, _)| squash(text) == squash(&full))
        });

        assert!(hovered, "the full criteria weren't shown on hover");
    }

    #[test]
    fn a_long_search_name_stays_clear_of_the_inbox_and_task_buttons() {
        let server = MockServer::start();
        given_any_work(&server);
        server.mock(|when, then| {
            when.method(GET).path("/works");
            then.status(200).body(fixture("lists/filtered_tag_works"));
        });
        let mut h = boot_with_saved_search(&server, FILTERED_SEARCH, "AO3 search");
        check_now(&mut h);
        let mut shown = |view: View| {
            h.app.open_view(view);
            for frame in 0..3 {
                narrow_frame(&mut h, f64::from(frame), Vec::new());
            }
            narrow_frame(&mut h, 3.0, Vec::new())
        };
        let drawn = |shapes: &[(String, egui::Rect)], start: &str| {
            let (_, rect) = shapes
                .iter()
                .find(|(text, _)| text.starts_with(start))
                .unwrap_or_else(|| panic!("{start} not drawn: {shapes:?}"));
            *rect
        };

        let inbox = shown(View::Inbox);
        let summary = drawn(&inbox, "New work from");
        for button in ["Read on AO3", "Show in library"] {
            let button = drawn(&inbox, button);
            assert!(!summary.intersects(button), "{summary:?} under {button:?}");
        }

        let tasks = shown(View::Tasks);
        let name = drawn(&tasks, "Search: Wingfic");
        let status = drawn(&tasks, "Done");
        assert!(name.max.x <= status.min.x, "{name:?} under {status:?}");
    }
}
