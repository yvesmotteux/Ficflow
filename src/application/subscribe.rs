use crate::domain::subscription::{Subscription, SubscriptionOps, SubscriptionTarget};
use crate::error::FicflowError;

pub fn subscribe(
    subscription_ops: &dyn SubscriptionOps,
    target: &SubscriptionTarget,
    title: Option<&str>,
) -> Result<Subscription, FicflowError> {
    let mut subscription = subscription_ops.add_subscription(target)?;
    if let Some(title) = title {
        subscription_ops.set_subscription_title(subscription.id, title)?;
        subscription.title = Some(title.to_string());
    }
    Ok(subscription)
}
