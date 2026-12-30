use serde::{Deserialize, Serialize};

use crate::domain::fanfiction::ReadingStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LibraryTab {
    AllFics,
    ByStatus(ReadingStatus),
    Shelf(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
