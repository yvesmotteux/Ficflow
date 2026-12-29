use std::collections::{HashMap, HashSet};

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use serde::{Deserialize, Serialize};

use crate::domain::fanfiction::{Fanfiction, ReadingStatus};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ShelfKind {
    Normal,
    Auto(AutoShelfCriteria),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AutoShelfCriteria {
    pub logic: ClauseLogic,
    pub clauses: Vec<Clause>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ClauseLogic {
    #[default]
    And,
    Or,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Clause {
    Tag(String),
    Fandom(String),
    FandomExact(String),
    Relationship(String),
    Character(String),
    CharacterExact(String),
    Author(String),
    Status(ReadingStatus),
    Shelf(u64),
}

impl AutoShelfCriteria {
    /// An empty clause list matches no fics, under either AND or OR, so an
    /// auto-shelf never accidentally includes the whole library before its
    /// first clause is added.
    pub fn matches(&self, fic: &Fanfiction, source_fic_ids: &HashMap<u64, &HashSet<u64>>) -> bool {
        if self.clauses.is_empty() {
            return false;
        }
        // Comparing names is by far the slowest check, so it goes last.
        let (quick, by_name) = (
            self.clauses.iter().filter(|c| !c.compares_names()),
            self.clauses.iter().filter(|c| c.compares_names()),
        );
        let mut clauses = quick.chain(by_name);
        match self.logic {
            ClauseLogic::And => clauses.all(|c| c.matches(fic, source_fic_ids)),
            ClauseLogic::Or => clauses.any(|c| c.matches(fic, source_fic_ids)),
        }
    }

    pub fn source_shelf_ids(&self) -> impl Iterator<Item = u64> {
        self.clauses.iter().filter_map(|clause| match clause {
            Clause::Shelf(id) => Some(*id),
            _ => None,
        })
    }
}

impl Clause {
    fn compares_names(&self) -> bool {
        !matches!(self, Clause::Status(_) | Clause::Shelf(_))
    }

    pub fn catches_name(&self, name: &str) -> bool {
        match self {
            Clause::Fandom(v) | Clause::Character(v) => {
                name.eq_ignore_ascii_case(v) || contains_words(name, v)
            }
            Clause::Tag(v)
            | Clause::FandomExact(v)
            | Clause::Relationship(v)
            | Clause::CharacterExact(v)
            | Clause::Author(v) => name.eq_ignore_ascii_case(v),
            Clause::Status(_) | Clause::Shelf(_) => false,
        }
    }

    fn matches(&self, fic: &Fanfiction, source_fic_ids: &HashMap<u64, &HashSet<u64>>) -> bool {
        let names = match self {
            Clause::Status(status) => return fic.reading_status == *status,
            Clause::Shelf(id) => {
                return source_fic_ids
                    .get(id)
                    .is_some_and(|fic_ids| fic_ids.contains(&fic.id));
            }
            Clause::Tag(_) => fic.tags.as_deref(),
            Clause::Fandom(_) | Clause::FandomExact(_) => Some(fic.fandoms.as_slice()),
            Clause::Relationship(_) => fic.relationships.as_deref(),
            Clause::Character(_) | Clause::CharacterExact(_) => fic.characters.as_deref(),
            Clause::Author(_) => Some(fic.authors.as_slice()),
        };
        names
            .unwrap_or_default()
            .iter()
            .any(|name| self.catches_name(name))
    }
}

fn contains_words(name: &str, wanted: &str) -> bool {
    let wanted = words(wanted);
    !wanted.is_empty() && words(name).windows(wanted.len()).any(|w| w == wanted)
}

fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for c in without_accents(text).chars() {
        if c.is_lowercase() || c.is_numeric() {
            current.push(c);
            continue;
        }
        if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        // Scripts without letter case, like Chinese, rarely put spaces
        // between words, so each character counts as a word.
        if c.is_alphabetic() {
            words.push(c.to_string());
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn without_accents(text: &str) -> String {
    let base_letters = DecomposingNormalizerBorrowed::new_nfd()
        .normalize_iter(text.to_lowercase().chars())
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect::<String>();
    ComposingNormalizerBorrowed::new_nfc()
        .normalize(&base_letters)
        .into_owned()
}
