use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

use crate::domain::fanfiction::ReadingStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LibraryTab {
    AllFics,
    ByStatus(ReadingStatus),
    Shelf(u64),
}

impl LibraryTab {
    pub fn key(self) -> String {
        match self {
            LibraryTab::AllFics => "all".to_string(),
            LibraryTab::ByStatus(status) => format!("status:{status}"),
            LibraryTab::Shelf(id) => format!("shelf:{id}"),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.split_once(':') {
            None if key == "all" => Some(LibraryTab::AllFics),
            Some(("status", status)) => status.parse().ok().map(LibraryTab::ByStatus),
            Some(("shelf", id)) => id.parse().ok().map(LibraryTab::Shelf),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Display, EnumString)]
pub enum ColumnKey {
    Title,
    Series,
    Author,
    Fandom,
    Pairing,
    AO3Rating,
    Warnings,
    Status,
    Complete,
    LastChapter,
    Words,
    Kudos,
    Hits,
    Rating,
    Reads,
    Language,
    DatePublished,
    Updated,
}

impl ColumnKey {
    pub const ALL: [ColumnKey; 18] = [
        ColumnKey::Title,
        ColumnKey::Series,
        ColumnKey::Author,
        ColumnKey::Fandom,
        ColumnKey::Pairing,
        ColumnKey::AO3Rating,
        ColumnKey::Warnings,
        ColumnKey::Status,
        ColumnKey::Complete,
        ColumnKey::LastChapter,
        ColumnKey::Words,
        ColumnKey::Kudos,
        ColumnKey::Hits,
        ColumnKey::Rating,
        ColumnKey::Reads,
        ColumnKey::Language,
        ColumnKey::DatePublished,
        ColumnKey::Updated,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColumnKey::Title => "Title",
            ColumnKey::Series => "Series",
            ColumnKey::Author => "Author",
            ColumnKey::Fandom => "Fandom",
            ColumnKey::Pairing => "Pairing",
            ColumnKey::AO3Rating => "AO3 Rating",
            ColumnKey::Warnings => "Warnings",
            ColumnKey::Status => "Status",
            ColumnKey::Complete => "Complete",
            ColumnKey::LastChapter => "Last Ch.",
            ColumnKey::Words => "Words",
            ColumnKey::Kudos => "Kudos",
            ColumnKey::Hits => "Hits",
            ColumnKey::Rating => "Rating",
            ColumnKey::Reads => "Reads",
            ColumnKey::Language => "Language",
            ColumnKey::DatePublished => "Published",
            ColumnKey::Updated => "Updated",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Display, EnumString)]
pub enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SortPref {
    pub column: ColumnKey,
    pub direction: SortDirection,
}

impl Default for SortPref {
    fn default() -> Self {
        Self {
            column: ColumnKey::Updated,
            direction: SortDirection::Descending,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnSetup {
    pub columns: Vec<ColumnKey>,
    pub sort: SortPref,
}

impl ColumnSetup {
    pub fn set_visible(&mut self, column: ColumnKey, visible: bool) {
        self.columns.retain(|c| *c != column);
        if visible {
            self.columns.push(column);
        }
    }

    pub fn move_column(&mut self, column: ColumnKey, target: ColumnKey, place_after: bool) {
        if column == target || !self.columns.contains(&column) {
            return;
        }
        let without: Vec<ColumnKey> = self
            .columns
            .iter()
            .copied()
            .filter(|c| *c != column)
            .collect();
        let Some(to) = without.iter().position(|c| *c == target) else {
            return;
        };
        self.columns = without;
        self.columns.insert(to + usize::from(place_after), column);
    }
}
