use std::collections::{BTreeSet, HashMap};

use crate::domain::fanfiction::Fanfiction;
use crate::domain::shelf::{Shelf, ShelfKind, is_based_on};

#[derive(Debug, Clone, Default)]
pub struct DistinctValues {
    pub tags: Vec<String>,
    pub fandoms: Vec<String>,
    pub relationships: Vec<String>,
    pub characters: Vec<String>,
    pub authors: Vec<String>,
}

pub fn build_distinct_values(fics: &[Fanfiction]) -> DistinctValues {
    let mut tags = BTreeSet::new();
    let mut fandoms = BTreeSet::new();
    let mut relationships = BTreeSet::new();
    let mut characters = BTreeSet::new();
    let mut authors = BTreeSet::new();

    for fic in fics {
        tags.extend(fic.tags.iter().flatten().cloned());
        fandoms.extend(fic.fandoms.iter().cloned());
        relationships.extend(fic.relationships.iter().flatten().cloned());
        characters.extend(fic.characters.iter().flatten().cloned());
        authors.extend(fic.authors.iter().cloned());
    }

    DistinctValues {
        tags: tags.into_iter().collect(),
        fandoms: fandoms.into_iter().collect(),
        relationships: relationships.into_iter().collect(),
        characters: characters.into_iter().collect(),
        authors: authors.into_iter().collect(),
    }
}

pub struct ShelfOption {
    pub id: u64,
    pub label: String,
    pub fic_count: usize,
    pub would_loop: bool,
}

pub fn build_shelf_options(
    shelves: &[Shelf],
    shelf_counts: &HashMap<u64, usize>,
    edited_shelf_id: Option<u64>,
) -> Vec<ShelfOption> {
    let mut options = Vec::new();
    push_shelf_options(&mut options, shelves, None, "", &|shelf, label| {
        ShelfOption {
            id: shelf.id,
            label,
            fic_count: shelf_counts.get(&shelf.id).copied().unwrap_or(0),
            would_loop: edited_shelf_id.is_some_and(|id| is_based_on(shelves, shelf.id, id)),
        }
    });
    options
}

fn push_shelf_options(
    options: &mut Vec<ShelfOption>,
    shelves: &[Shelf],
    parent: Option<u64>,
    prefix: &str,
    make: &dyn Fn(&Shelf, String) -> ShelfOption,
) {
    for shelf in shelves.iter().filter(|s| s.parent_shelf_id == parent) {
        let icon = match shelf.kind {
            ShelfKind::Auto(_) => "\u{2699} ",
            ShelfKind::Normal => "",
        };
        options.push(make(shelf, format!("{icon}{prefix}{}", shelf.name)));
        let prefix = format!("{prefix}{} \u{203A} ", shelf.name);
        push_shelf_options(options, shelves, Some(shelf.id), &prefix, make);
    }
}
