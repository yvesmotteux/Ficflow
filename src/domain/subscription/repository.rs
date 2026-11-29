use chrono::{DateTime, Utc};

use super::entity::{Subscription, SubscriptionTarget, Watermark};
use crate::error::FicflowError;

pub trait SubscriptionOps {
    fn add_subscription(&self, target: &SubscriptionTarget) -> Result<Subscription, FicflowError>;
    fn list_subscriptions(&self) -> Result<Vec<Subscription>, FicflowError>;
    fn get_subscription(&self, subscription_id: u64) -> Result<Subscription, FicflowError>;
    fn delete_subscription(&self, subscription_id: u64) -> Result<(), FicflowError>;
    fn mark_subscription_checked(
        &self,
        subscription_id: u64,
        at: DateTime<Utc>,
    ) -> Result<(), FicflowError>;
    fn set_subscription_title(&self, subscription_id: u64, title: &str)
    -> Result<(), FicflowError>;
    fn set_subscription_watermark(
        &self,
        subscription_id: u64,
        watermark: &Watermark,
    ) -> Result<(), FicflowError>;
}
