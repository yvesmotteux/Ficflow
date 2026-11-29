use std::error::Error as _;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum FicflowError {
    #[error("network error: {}", with_causes(.0))]
    Network(#[from] reqwest::Error),

    #[error(
        "AO3's Cloudflare protection wants to check you're human: open \
         https://archiveofourown.org in your browser, then try again"
    )]
    CloudflareChallenge,

    #[error("fanfiction with ID {fic_id} not found")]
    NotFound { fic_id: u64 },

    #[error("series with ID {series_id} not found")]
    SeriesNotFound { series_id: u64 },

    #[error("fanfiction with ID {fic_id} is only visible to logged-in AO3 users")]
    RestrictedWork { fic_id: u64 },

    #[error("this AO3 list is only visible to logged-in AO3 users")]
    LoginRequired,

    #[error("found no works on that AO3 page")]
    EmptyList,

    #[error("your AO3 login has expired, please log in again")]
    SessionExpired,

    #[error("AO3 didn't accept that user name and password")]
    LoginRejected,

    #[error("couldn't use the system keychain: {0}")]
    Keychain(String),

    #[error("fanfiction with ID {fic_id} already exists in your library")]
    AlreadyExists { fic_id: u64 },

    #[error("subscription with ID {subscription_id} not found")]
    SubscriptionNotFound { subscription_id: u64 },

    #[error("you're already subscribed to {label}")]
    AlreadySubscribed { label: String },

    #[error("shelf with ID {shelf_id} not found")]
    ShelfNotFound { shelf_id: u64 },

    #[error("shelf nesting cannot exceed {max} levels")]
    ShelfDepthExceeded { max: u8 },

    #[error("cannot move a shelf into itself or one of its descendants")]
    ShelfCycle,

    #[error("failed to parse {field}: {reason}")]
    Parse { field: String, reason: String },

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("database migration error: {0}")]
    Migration(#[from] rusqlite_migration::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("{0}")]
    Other(String),
}

impl FicflowError {
    pub fn is_not_found(&self) -> bool {
        matches!(self, FicflowError::Network(e) if e.status() == Some(reqwest::StatusCode::NOT_FOUND))
    }
}

fn with_causes(err: &reqwest::Error) -> String {
    let mut message = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}
