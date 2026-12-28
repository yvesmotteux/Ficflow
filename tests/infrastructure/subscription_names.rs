#[cfg(test)]
mod search_names {
    use ficflow::domain::subscription::SubscriptionKind;
    use ficflow::interfaces::utils::url_parser::parse_subscription;

    fn name(link: &str) -> String {
        let link = format!("https://archiveofourown.org{link}");
        parse_subscription(&link, SubscriptionKind::Search)
            .unwrap_or_else(|| panic!("not a subscription: {link}"))
            .label()
            .replace(" \u{00B7} ", " | ")
    }

    fn assert_names(cases: &[(&str, &str)]) {
        for (link, expected) in cases {
            assert_eq!(name(link), *expected, "{link}");
        }
    }

    #[test]
    fn a_filtered_page_is_named_after_every_criterion() {
        assert_names(&[
            (
                "/works?work_search%5Bsort_column%5D=revised_at\
                 &include_work_search%5Brating_ids%5D%5B%5D=10\
                 &work_search%5Bother_tag_names%5D=\
                 &exclude_work_search%5Barchive_warning_ids%5D%5B%5D=19\
                 &work_search%5Bcomplete%5D=T&work_search%5Bwords_to%5D=10000\
                 &commit=Sort+and+Filter&tag_id=Alhaitham*s*Kaveh+%28Genshin+Impact%29",
                "Search: Alhaitham/Kaveh (Genshin Impact) | General | Complete \
                 | up to 10,000 words | no\u{2026}",
            ),
            (
                "/works?include_work_search%5Bfandom_ids%5D%5B%5D=136512\
                 &work_search%5Bwords_from%5D=50000&tag_id=Wingfic",
                "Search: Wingfic | 1 ticked tag | 50,000+ words",
            ),
            (
                "/works/search?work_search%5Brating_ids%5D=13\
                 &work_search%5Bcategory_ids%5D%5B%5D=116&work_search%5Bcomplete%5D=T\
                 &work_search%5Bword_count%5D=%3E100000&work_search%5Blanguage_id%5D=fr",
                "Search: Explicit | F/F | Complete | over 100,000 words | language: fr",
            ),
            (
                "/works?work_search%5Bcrossover%5D=F&work_search%5Bdate_from%5D=2026-01-01\
                 &commit=Sort+and+Filter&user_id=astolat",
                "Search: astolat | No crossovers | updated since 2026-01-01",
            ),
            (
                "/works/search?work_search%5Bfandom_names%5D=Hazbin+Hotel\
                 &work_search%5Bcharacter_names%5D=Alastor&work_search%5Brating_ids%5D=11\
                 &work_search%5Bcomplete%5D=T",
                "Search: Hazbin Hotel | Alastor | Teen | Complete",
            ),
        ]);
    }

    #[test]
    fn every_kind_of_filter_shows_up() {
        assert_names(&[
            (
                "/works/search?work_search%5Bquery%5D=angel+wings&work_search%5Btitle%5D=Fall\
                 &work_search%5Bcreators%5D=astolat&work_search%5Bsingle_chapter%5D=1\
                 &work_search%5Bsingle_chapter%5D=0",
                "Search: angel wings | title: Fall | by astolat | Single chapter",
            ),
            (
                "/works/search?work_search%5Brevised_at%5D=%3C+1+week+ago\
                 &work_search%5Bkudos_count%5D=%3E1000&work_search%5Bhits%5D=10-2000",
                "Search: over 1,000 kudos | 10\u{2013}2,000 hits | updated: < 1 week ago",
            ),
            (
                "/collections/Yule/works?tag_id=Fluff&collection_id=12\
                 &work_search%5Bcrossover%5D=T&work_search%5Bcomplete%5D=F",
                "Search: Yule | Fluff | Incomplete | Only crossovers",
            ),
            (
                "/users/writer/pseuds/Pen%20Name/works?work_search%5Bother_tag_names%5D=Angst%2CFluff\
                 &work_search%5Bexcluded_tag_names%5D=Smut",
                "Search: Pen Name (writer) | Angst | Fluff | not Smut",
            ),
            (
                "/works?tag_id=Wingfic&exclude_work_search%5Bcharacter_ids%5D%5B%5D=1\
                 &exclude_work_search%5Bcharacter_ids%5D%5B%5D=2&fandom_id=7",
                "Search: Wingfic | 2 excluded tags | 1 other filter",
            ),
        ]);
    }

    #[test]
    fn a_long_name_is_cut_and_a_bare_search_stays_generic() {
        let long = name(&format!(
            "/works?tag_id=Wingfic&work_search%5Bquery%5D={}",
            "feathers+".repeat(20)
        ));
        assert_eq!(long.chars().count(), "Search: ".len() + 80);
        assert!(long.ends_with('\u{2026}'), "{long}");

        assert_names(&[(
            "/works?work_search%5Bsort_column%5D=hits&work_search%5Bquery%5D=&commit=Sort",
            "AO3 search",
        )]);
    }
}
