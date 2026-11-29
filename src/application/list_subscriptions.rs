use crate::domain::subscription::{Subscription, SubscriptionOps};
use crate::error::FicflowError;

pub fn list_subscriptions(
    subscription_ops: &dyn SubscriptionOps,
) -> Result<Vec<Subscription>, FicflowError> {
    subscription_ops.list_subscriptions()
}
