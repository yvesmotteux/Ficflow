use crate::domain::subscription::{Subscription, SubscriptionOps, SubscriptionTarget};
use crate::error::FicflowError;

pub fn subscribe(
    subscription_ops: &dyn SubscriptionOps,
    target: &SubscriptionTarget,
) -> Result<Subscription, FicflowError> {
    subscription_ops.add_subscription(target)
}
