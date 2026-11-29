use ficflow::interfaces::utils::url_parser::extract_ao3_id;

#[test]
fn test_extract_numeric_id() {
    assert_eq!(extract_ao3_id("62072974").unwrap(), 62072974);
}

#[test]
fn test_extract_from_full_url() {
    assert_eq!(
        extract_ao3_id("https://archiveofourown.org/works/62072974").unwrap(),
        62072974
    );
}

#[test]
fn test_extract_from_headless_url() {
    assert_eq!(
        extract_ao3_id("archiveofourown.org/works/62072974").unwrap(),
        62072974
    );
}

#[test]
fn test_extract_from_chapter_url() {
    assert_eq!(
        extract_ao3_id("https://archiveofourown.org/works/62072974/chapters/12345").unwrap(),
        62072974
    );
}

#[test]
fn test_extract_from_comment_url() {
    assert_eq!(
        extract_ao3_id("https://archiveofourown.org/works/62072974/comments/915048250").unwrap(),
        62072974
    );
}

#[test]
fn test_invalid_input() {
    assert!(extract_ao3_id("not-a-valid-input").is_err());
    assert!(extract_ao3_id("https://example.com").is_err());
}

mod import_input {
    use ficflow::interfaces::utils::url_parser::{
        Ao3List, ImportInput, parse_import_input, profile_list,
    };

    fn list(path: &str, label: &str) -> ImportInput {
        ImportInput::List(Ao3List {
            path: path.to_string(),
            label: label.to_string(),
        })
    }

    #[test]
    fn single_id_or_work_link_is_a_single_fic() {
        assert_eq!(
            parse_import_input(" 62072974 "),
            ImportInput::Single(62072974)
        );
        assert_eq!(
            parse_import_input("https://archiveofourown.org/works/62072974/chapters/1"),
            ImportInput::Single(62072974)
        );
    }

    #[test]
    fn several_ids_are_deduplicated() {
        assert_eq!(
            parse_import_input("1, 2,3 \n 2 https://archiveofourown.org/works/4"),
            ImportInput::Ids(vec![1, 2, 3, 4])
        );
    }

    #[test]
    fn list_links_map_to_their_listing_page() {
        let cases = [
            (
                "https://archiveofourown.org/collections/test_fest",
                list("/collections/test_fest/works", "Collection test_fest"),
            ),
            (
                "archiveofourown.org/series/123/",
                list("/series/123", "Series 123"),
            ),
            (
                "https://archiveofourown.org/users/writer/works",
                list("/users/writer/works", "Works by writer"),
            ),
            (
                "https://archiveofourown.org/users/writer/pseuds/Pen%20Name/works",
                list("/users/writer/pseuds/Pen%20Name/works", "Works by Pen Name"),
            ),
            (
                "https://archiveofourown.org/users/reader/bookmarks?page=2",
                list("/users/reader/bookmarks?page=2", "Bookmarks of reader"),
            ),
            (
                "https://archiveofourown.org/tags/Fluff%20*a*%20Angst/works",
                list("/tags/Fluff%20*a*%20Angst/works", "Tag Fluff & Angst"),
            ),
            (
                "https://archiveofourown.org/works?work_search%5Bcomplete%5D=T&tag_id=Fluff",
                list(
                    "/works?work_search%5Bcomplete%5D=T&tag_id=Fluff",
                    "Search results",
                ),
            ),
            (
                "https://archiveofourown.org/users/reader/subscriptions",
                list(
                    "/users/reader/subscriptions?type=works",
                    "Your subscriptions",
                ),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_import_input(input), expected, "{input}");
        }
    }

    #[test]
    fn profile_and_pen_name_pages_need_a_choice() {
        let profile = ImportInput::Profile {
            user: "writer".to_string(),
            pseud: None,
        };
        assert_eq!(
            parse_import_input("https://archiveofourown.org/users/writer"),
            profile
        );
        assert_eq!(
            parse_import_input("https://archiveofourown.org/users/writer/profile"),
            profile
        );
        assert_eq!(
            parse_import_input("https://archiveofourown.org/users/KayleySayer/pseuds/KayleySayer"),
            ImportInput::Profile {
                user: "KayleySayer".to_string(),
                pseud: Some("KayleySayer".to_string()),
            }
        );
        assert_eq!(
            profile_list("writer", None, true),
            Ao3List {
                path: "/users/writer/bookmarks".to_string(),
                label: "Bookmarks of writer".to_string(),
            }
        );
        assert_eq!(
            profile_list("writer", Some("Pen%20Name"), false),
            Ao3List {
                path: "/users/writer/pseuds/Pen%20Name/works".to_string(),
                label: "Works by Pen Name".to_string(),
            }
        );
    }

    #[test]
    fn anything_else_is_invalid() {
        for input in [
            "",
            "hello",
            "https://example.com/series/1",
            "https://archiveofourown.org/works",
            "https://archiveofourown.org/series/abc",
            "1, https://archiveofourown.org/series/2",
        ] {
            assert_eq!(parse_import_input(input), ImportInput::Invalid, "{input}");
        }
    }
}

mod subscriptions {
    use ficflow::domain::subscription::{SubscriptionKind, SubscriptionTarget};
    use ficflow::interfaces::utils::url_parser::{
        author_subscription, parse_subscription, search_label,
    };

    fn user(name: &str, pseud: Option<&str>) -> Option<SubscriptionTarget> {
        Some(SubscriptionTarget::User {
            name: name.to_string(),
            pseud: pseud.map(str::to_string),
        })
    }

    #[test]
    fn an_author_can_be_given_by_name_or_any_profile_link() {
        for input in [
            "KayleySayer",
            "  KayleySayer ",
            "https://archiveofourown.org/users/KayleySayer",
            "https://archiveofourown.org/users/KayleySayer/profile",
            "archiveofourown.org/users/KayleySayer/works",
        ] {
            assert_eq!(
                parse_subscription(input, SubscriptionKind::User),
                user("KayleySayer", None),
                "{input}"
            );
        }
        assert_eq!(
            parse_subscription(
                "https://archiveofourown.org/users/writer/pseuds/Pen/works",
                SubscriptionKind::User
            ),
            user("writer", Some("Pen"))
        );
    }

    #[test]
    fn a_collection_can_be_given_by_name_or_link() {
        let collection = Some(SubscriptionTarget::Collection {
            name: "HP_Yule_Bliss".to_string(),
        });
        assert_eq!(
            parse_subscription("HP_Yule_Bliss", SubscriptionKind::Collection),
            collection
        );
        for input in [
            "https://archiveofourown.org/collections/HP_Yule_Bliss",
            "archiveofourown.org/collections/HP_Yule_Bliss/works",
        ] {
            assert_eq!(
                parse_subscription(input, SubscriptionKind::User),
                collection,
                "{input}"
            );
        }
    }

    #[test]
    fn a_series_can_be_given_by_number_or_link() {
        let series = Some(SubscriptionTarget::Series { id: 6653231 });
        assert_eq!(
            parse_subscription("6653231", SubscriptionKind::Series),
            series
        );
        assert_eq!(
            parse_subscription(
                "https://archiveofourown.org/series/6653231",
                SubscriptionKind::User
            ),
            series
        );
        assert_eq!(
            parse_subscription("Tiny_Tales", SubscriptionKind::Series),
            None
        );
    }

    fn search(path: &str) -> Option<SubscriptionTarget> {
        Some(SubscriptionTarget::Search {
            path: path.to_string(),
        })
    }

    #[test]
    fn searches_and_filtered_lists_are_search_subscriptions() {
        for (input, path) in [
            (
                "https://archiveofourown.org/works/search?work_search%5Bquery%5D=wings",
                "/works/search?work_search%5Bquery%5D=wings",
            ),
            (
                "https://archiveofourown.org/tags/Wingfic/works",
                "/tags/Wingfic/works",
            ),
            (
                "https://archiveofourown.org/works?tag_id=Wingfic&work_search%5Bcomplete%5D=T",
                "/works?tag_id=Wingfic&work_search%5Bcomplete%5D=T",
            ),
            (
                "https://archiveofourown.org/collections/Yule/works?tag_id=Fluff",
                "/collections/Yule/works?tag_id=Fluff",
            ),
        ] {
            assert_eq!(
                parse_subscription(input, SubscriptionKind::User),
                search(path),
                "{input}"
            );
        }
        assert_eq!(parse_subscription("wings", SubscriptionKind::Search), None);
    }

    #[test]
    fn a_search_is_named_after_what_it_looks_for() {
        assert_eq!(
            search_label(
                "/works/search?work_search%5Bquery%5D=angel+wings&work_search%5Bfandom_names%5D=Hazbin+Hotel"
            ),
            "angel wings \u{00B7} Hazbin Hotel"
        );
        assert_eq!(search_label("/tags/Wingfic/works"), "Wingfic");
        assert_eq!(
            search_label("/works?work_search%5Bcomplete%5D=T"),
            "AO3 search"
        );
    }

    #[test]
    fn searches_are_always_read_newest_updated_first() {
        let target = SubscriptionTarget::Search {
            path: "/works/search?work_search%5Bquery%5D=wings&work_search%5Bsort_column%5D=hits&page=3"
                .to_string(),
        };
        assert_eq!(
            target.list_path(),
            "/works/search?work_search%5Bquery%5D=wings&work_search[sort_column]=revised_at"
        );
        let tag = SubscriptionTarget::Search {
            path: "/tags/Wingfic/works".to_string(),
        };
        assert_eq!(
            tag.list_path(),
            "/tags/Wingfic/works?work_search[sort_column]=revised_at"
        );
    }

    #[test]
    fn other_inputs_are_not_authors() {
        for input in [
            "",
            "12345",
            "two words",
            "https://archiveofourown.org/works/12345",
            "https://archiveofourown.org/users/writer/bookmarks",
            "https://example.com/users/writer",
        ] {
            assert_eq!(
                parse_subscription(input, SubscriptionKind::User),
                None,
                "{input}"
            );
        }
    }

    #[test]
    fn fic_authors_map_to_their_account() {
        assert_eq!(author_subscription("Gummy_bean"), user("Gummy_bean", None));
        assert_eq!(
            author_subscription("Pen Name (writer)"),
            user("writer", None)
        );
        assert_eq!(author_subscription("Anonymous"), None);
        assert_eq!(author_subscription("orphan_account"), None);
        assert_eq!(author_subscription("Old Name (orphan_account)"), None);
    }
}
