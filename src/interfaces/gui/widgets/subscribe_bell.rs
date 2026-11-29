use egui::Ui;

use crate::domain::subscription::{Subscription, SubscriptionTarget};
use crate::interfaces::utils::url_parser::author_subscription;

pub fn author_bell(
    ui: &mut Ui,
    author: &str,
    subscriptions: &[Subscription],
) -> Option<SubscriptionTarget> {
    let target = author_subscription(author)?;
    let hover = format!("Subscribe to {author}: their new works will be added");
    subscribe_bell(ui, target, subscriptions, author, &hover)
}

pub fn subscribe_bell(
    ui: &mut Ui,
    target: SubscriptionTarget,
    subscriptions: &[Subscription],
    name: &str,
    hover: &str,
) -> Option<SubscriptionTarget> {
    let subscribed = subscriptions.iter().any(|s| s.target == target);
    let bell = ui.add_enabled(!subscribed, egui::Button::new("\u{1F514}").small());
    let bell = if subscribed {
        bell.on_disabled_hover_text(format!("Subscribed to {name}"))
    } else {
        bell.on_hover_text(hover)
    };
    bell.clicked().then_some(target)
}
