use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use super::search::{search_criteria, search_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SubscriptionKind {
    User,
    Collection,
    Series,
    Search,
}

impl SubscriptionKind {
    pub const ALL: [SubscriptionKind; 4] = [
        SubscriptionKind::User,
        SubscriptionKind::Collection,
        SubscriptionKind::Series,
        SubscriptionKind::Search,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SubscriptionKind::User => "user",
            SubscriptionKind::Collection => "collection",
            SubscriptionKind::Series => "series",
            SubscriptionKind::Search => "search",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SubscriptionTarget {
    User { name: String, pseud: Option<String> },
    Collection { name: String },
    Series { id: u64 },
    Search { path: String },
}

impl SubscriptionTarget {
    pub fn kind(&self) -> SubscriptionKind {
        match self {
            SubscriptionTarget::User { .. } => SubscriptionKind::User,
            SubscriptionTarget::Collection { .. } => SubscriptionKind::Collection,
            SubscriptionTarget::Series { .. } => SubscriptionKind::Series,
            SubscriptionTarget::Search { .. } => SubscriptionKind::Search,
        }
    }

    pub fn key(&self) -> String {
        match self {
            SubscriptionTarget::User { name, pseud: None } => name.clone(),
            SubscriptionTarget::User {
                name,
                pseud: Some(pseud),
            } => format!("{name}/{pseud}"),
            SubscriptionTarget::Collection { name } => name.clone(),
            SubscriptionTarget::Series { id } => id.to_string(),
            SubscriptionTarget::Search { path } => path.clone(),
        }
    }

    pub fn from_parts(kind: &str, key: &str) -> Option<Self> {
        match kind {
            "user" => Some(match key.split_once('/') {
                Some((name, pseud)) => SubscriptionTarget::User {
                    name: name.to_string(),
                    pseud: Some(pseud.to_string()),
                },
                None => SubscriptionTarget::User {
                    name: key.to_string(),
                    pseud: None,
                },
            }),
            "collection" => Some(SubscriptionTarget::Collection {
                name: key.to_string(),
            }),
            "series" => key.parse().ok().map(|id| SubscriptionTarget::Series { id }),
            "search" => Some(SubscriptionTarget::Search {
                path: key.to_string(),
            }),
            _ => None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            SubscriptionTarget::User { name, pseud: None } => format!("Works by {name}"),
            SubscriptionTarget::User {
                name,
                pseud: Some(pseud),
            } => format!("Works by {pseud} ({name})"),
            SubscriptionTarget::Collection { name } => format!("Collection {name}"),
            SubscriptionTarget::Series { id } => format!("Series {id}"),
            SubscriptionTarget::Search { path } => search_name(path, &BTreeMap::new()),
        }
    }

    pub fn list_path(&self) -> String {
        match self {
            SubscriptionTarget::User { name, pseud: None } => format!("/users/{name}/works"),
            SubscriptionTarget::User {
                name,
                pseud: Some(pseud),
            } => format!("/users/{name}/pseuds/{pseud}/works"),
            SubscriptionTarget::Collection { name } => format!("/collections/{name}/works"),
            SubscriptionTarget::Series { id } => format!("/series/{id}"),
            SubscriptionTarget::Search { path } => sorted_by_update(path),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watermark {
    pub day: DateTime<Utc>,
    pub ids: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subscription {
    pub id: u64,
    pub target: SubscriptionTarget,
    pub created_at: DateTime<Utc>,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub watermark: Option<Watermark>,
    pub title: Option<String>,
    pub shelf_id: Option<u64>,
    pub restore_deleted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoundBy {
    pub subscription_id: u64,
    pub shelf_id: Option<u64>,
}

impl Subscription {
    pub fn found_by(&self) -> FoundBy {
        FoundBy {
            subscription_id: self.id,
            shelf_id: self.shelf_id,
        }
    }

    pub fn label(&self) -> String {
        match (&self.target, &self.title) {
            (SubscriptionTarget::Series { .. }, Some(title)) => format!("Series {title}"),
            (SubscriptionTarget::Search { path }, _) => search_name(path, &self.ticked_names()),
            _ => self.target.label(),
        }
    }

    pub fn criteria(&self) -> Vec<String> {
        match &self.target {
            SubscriptionTarget::Search { path } => search_criteria(path, &self.ticked_names()),
            _ => Vec::new(),
        }
    }

    pub fn ticked_names(&self) -> BTreeMap<u64, String> {
        self.title
            .as_deref()
            .and_then(|title| serde_json::from_str(title).ok())
            .unwrap_or_default()
    }
}

const SORT_KEYS: [&str; 2] = ["work_search[sort_column]", "work_search%5Bsort_column%5D"];

fn sorted_by_update(path: &str) -> String {
    let (base, query) = path.split_once('?').unwrap_or((path, ""));
    let mut params: Vec<&str> = query
        .split('&')
        .filter(|param| !param.is_empty())
        .filter(|param| {
            let key = param.split_once('=').map_or(*param, |(key, _)| key);
            !SORT_KEYS.contains(&key) && key != "page"
        })
        .collect();
    params.push("work_search[sort_column]=revised_at");
    format!("{base}?{}", params.join("&"))
}
