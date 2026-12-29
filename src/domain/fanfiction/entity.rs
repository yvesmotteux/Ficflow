use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::rating::{ArchiveWarnings, Categories, Rating, UserRating};
use super::status::ReadingStatus;
use crate::domain::series::{Series, SeriesRef};
use crate::error::FicflowError;

pub trait FanfictionFetcher {
    fn fetch_fanfiction(&self, fic_id: u64) -> Result<Fanfiction, FicflowError>;
    fn fetch_work_ids(&self, list_path: &str, limit: usize) -> Result<WorkList, FicflowError>;
    fn fetch_work_ids_since(
        &self,
        list_path: &str,
        since: DateTime<Utc>,
    ) -> Result<WorkList, FicflowError>;
    fn fetch_series(&self, series_id: u64) -> Result<Series, FicflowError>;
    fn download_epub(&self, path: &str) -> Result<Vec<u8>, FicflowError>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkList {
    pub ids: Vec<u64>,
    pub total: Option<usize>,
    pub updated: HashMap<u64, DateTime<Utc>>,
    pub ticked_names: BTreeMap<u64, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fanfiction {
    pub id: u64, // AO3 ID
    pub title: String,
    pub authors: Vec<String>,
    pub categories: Option<Vec<Categories>>,
    pub chapters_total: Option<u32>, // None if the fic is unfinished and the author didn't specify the total number of chapters
    pub chapters_published: u32,
    pub characters: Option<Vec<String>>,
    pub complete: bool,
    pub fandoms: Vec<String>,
    pub hits: u32,
    pub kudos: u32,
    pub language: String,
    pub rating: Rating,
    pub relationships: Option<Vec<String>>,
    pub restricted: bool,
    pub summary: String,
    pub tags: Option<Vec<String>>,
    pub warnings: Vec<ArchiveWarnings>,
    pub words: u32,
    pub date_published: DateTime<Utc>,
    pub date_updated: DateTime<Utc>,
    pub last_chapter_read: Option<u32>,   // Custom field
    pub reading_status: ReadingStatus,    // Custom field
    pub read_count: u32,                  // Custom field
    pub user_rating: Option<UserRating>,  // Custom field
    pub personal_note: Option<String>,    // Custom field
    pub last_checked_date: DateTime<Utc>, // Custom field (last update check)
    #[serde(skip)]
    pub removed_from_ao3: bool,
    #[serde(skip)]
    pub chapter_ids: Vec<u64>,
    #[serde(skip)]
    pub series: Vec<SeriesRef>,
    #[serde(skip)]
    pub epub_path: Option<String>,
}
