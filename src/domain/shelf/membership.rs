use std::collections::{HashMap, HashSet};

use super::auto_criteria::{AutoShelfCriteria, ShelfKind};
use super::entity::Shelf;
use crate::domain::fanfiction::Fanfiction;

pub type ShelfFicIds = HashMap<u64, HashSet<u64>>;

pub fn resolve_auto_shelves(
    fics: &[Fanfiction],
    shelves: &[Shelf],
    filed: &ShelfFicIds,
    mut resolved: ShelfFicIds,
) -> ShelfFicIds {
    for shelf in shelves {
        resolve(shelf, fics, shelves, filed, &mut resolved);
    }
    resolved
}

fn resolve(
    shelf: &Shelf,
    fics: &[Fanfiction],
    shelves: &[Shelf],
    filed: &ShelfFicIds,
    resolved: &mut ShelfFicIds,
) {
    let ShelfKind::Auto(criteria) = &shelf.kind else {
        return;
    };
    if resolved.contains_key(&shelf.id) {
        return;
    }
    let sources: Vec<&Shelf> = criteria
        .source_shelf_ids()
        .filter(|source| !is_based_on(shelves, *source, shelf.id))
        .filter_map(|source| find(shelves, source))
        .collect();
    for source in &sources {
        resolve(source, fics, shelves, filed, resolved);
    }
    let source_fic_ids: HashMap<u64, &HashSet<u64>> = sources
        .iter()
        .filter_map(|source| {
            let fic_ids = resolved.get(&source.id).or_else(|| filed.get(&source.id))?;
            Some((source.id, fic_ids))
        })
        .collect();
    let members = matching_ids(criteria, fics, &source_fic_ids);
    resolved.insert(shelf.id, members);
}

fn matching_ids(
    criteria: &AutoShelfCriteria,
    fics: &[Fanfiction],
    source_fic_ids: &HashMap<u64, &HashSet<u64>>,
) -> HashSet<u64> {
    fics.iter()
        .filter(|fic| criteria.matches(fic, source_fic_ids))
        .map(|fic| fic.id)
        .collect()
}

/// True when `shelf_id` is `target`, or reaches it through "Shelf" rules.
pub fn is_based_on(shelves: &[Shelf], shelf_id: u64, target: u64) -> bool {
    let mut seen = HashSet::new();
    let mut pending = vec![shelf_id];
    while let Some(id) = pending.pop() {
        if id == target {
            return true;
        }
        if seen.insert(id)
            && let Some(ShelfKind::Auto(criteria)) = find(shelves, id).map(|s| &s.kind)
        {
            pending.extend(criteria.source_shelf_ids());
        }
    }
    false
}

fn find(shelves: &[Shelf], id: u64) -> Option<&Shelf> {
    shelves.iter().find(|shelf| shelf.id == id)
}
