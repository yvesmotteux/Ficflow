use chrono::{DateTime, Utc};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SubscriptionTarget {
    User { name: String, pseud: Option<String> },
}

impl SubscriptionTarget {
    pub fn kind(&self) -> &'static str {
        match self {
            SubscriptionTarget::User { .. } => "user",
        }
    }

    pub fn key(&self) -> String {
        match self {
            SubscriptionTarget::User { name, pseud: None } => name.clone(),
            SubscriptionTarget::User {
                name,
                pseud: Some(pseud),
            } => format!("{name}/{pseud}"),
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
        }
    }

    pub fn list_path(&self) -> String {
        match self {
            SubscriptionTarget::User { name, pseud: None } => format!("/users/{name}/works"),
            SubscriptionTarget::User {
                name,
                pseud: Some(pseud),
            } => format!("/users/{name}/pseuds/{pseud}/works"),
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
}

impl Subscription {
    pub fn label(&self) -> String {
        self.target.label()
    }
}
