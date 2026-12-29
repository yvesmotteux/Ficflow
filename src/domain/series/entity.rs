use chrono::{DateTime, Utc};

use crate::domain::fanfiction::{Fanfiction, ReadingStatus};

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub id: u64,
    pub title: String,
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub notes: Option<String>,
    pub date_begun: Option<DateTime<Utc>>,
    pub date_updated: Option<DateTime<Utc>>,
    pub words: u32,
    pub works_count: u32,
    pub complete: bool,
    pub bookmarks: u32,
    pub last_checked_date: DateTime<Utc>,
    pub hidden_by_user: bool,
    pub works: Vec<SeriesWork>,
}

impl Series {
    pub fn is_library_only(&self, fics: &[Fanfiction]) -> bool {
        let mut local = fics
            .iter()
            .filter(|fic| self.works.iter().any(|work| work.work_id == fic.id))
            .peekable();
        local.peek().is_some() && local.all(|fic| fic.reading_status == ReadingStatus::LibraryOnly)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeriesWork {
    pub work_id: u64,
    pub part: u32,
    pub title: String,
    pub authors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeriesRef {
    pub id: u64,
    pub title: String,
    pub part: u32,
}
