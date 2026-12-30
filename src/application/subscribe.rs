use crate::domain::subscription::{Subscription, SubscriptionOps, SubscriptionTarget};
use crate::error::FicflowError;

pub fn subscribe(
    subscription_ops: &dyn SubscriptionOps,
    target: &SubscriptionTarget,
    title: Option<&str>,
    shelf_id: Option<u64>,
    restore_deleted: bool,
) -> Result<Subscription, FicflowError> {
    let mut subscription = subscription_ops.add_subscription(target, restore_deleted)?;
    if let Some(title) = title {
        subscription_ops.set_subscription_title(subscription.id, title)?;
        subscription.title = Some(title.to_string());
    }
    if shelf_id.is_some() {
        match subscription_ops.set_subscription_shelf(subscription.id, shelf_id) {
            Ok(()) => subscription.shelf_id = shelf_id,
            Err(err) => log::warn!("couldn't set the shelf of a new subscription: {err}"),
        }
    }
    Ok(subscription)
}
