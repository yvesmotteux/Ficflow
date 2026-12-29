use crate::domain::subscription::SubscriptionOps;
use crate::error::FicflowError;

pub fn set_subscription_shelf(
    subscription_ops: &dyn SubscriptionOps,
    subscription_id: u64,
    shelf_id: Option<u64>,
) -> Result<(), FicflowError> {
    subscription_ops.set_subscription_shelf(subscription_id, shelf_id)
}
