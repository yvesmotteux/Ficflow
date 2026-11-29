use crate::domain::subscription::SubscriptionOps;
use crate::error::FicflowError;

pub fn delete_subscription(
    subscription_ops: &dyn SubscriptionOps,
    subscription_id: u64,
) -> Result<(), FicflowError> {
    subscription_ops.delete_subscription(subscription_id)
}
