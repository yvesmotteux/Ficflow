use chrono::{DateTime, Utc};

use super::add_fic::add_fanfiction;
use super::import_fics::{ImportPlan, is_in_library};
use super::sync_series::sync_series;
use crate::domain::fanfiction::{Fanfiction, FanfictionFetcher, FanfictionOps, WorkList};
use crate::domain::inbox::{InboxMessage, InboxOps, MessageContent};
use crate::domain::series::SeriesOps;
use crate::domain::subscription::{
    FoundBy, Subscription, SubscriptionOps, SubscriptionTarget, Watermark,
};
use crate::error::FicflowError;

pub fn mark_subscription_checked(
    subscription_ops: &dyn SubscriptionOps,
    subscription_id: u64,
) -> Result<(), FicflowError> {
    subscription_ops.mark_subscription_checked(subscription_id, Utc::now())
}

pub fn announce_from_subscription(
    inbox_ops: &dyn InboxOps,
    fic: &Fanfiction,
    subscription: &str,
) -> Result<InboxMessage, FicflowError> {
    inbox_ops.post_message(&MessageContent::NewFromSubscription {
        fic_id: fic.id,
        title: fic.title.clone(),
        authors: fic.authors.clone(),
        fandoms: fic.fandoms.clone(),
        subscription: subscription.to_string(),
    })
}

pub enum AddedFind {
    New(Fanfiction),
    AlreadyInLibrary(Fanfiction),
}

pub fn add_find(
    fetcher: &dyn FanfictionFetcher,
    fanfiction_ops: &dyn FanfictionOps,
    series_ops: &dyn SeriesOps,
    subscription_ops: &dyn SubscriptionOps,
    found_by: FoundBy,
    fic_id: u64,
) -> Result<AddedFind, FicflowError> {
    let added = match add_fanfiction(fetcher, fanfiction_ops, series_ops, fic_id) {
        Ok(fic) => AddedFind::New(fic),
        Err(FicflowError::AlreadyExists { .. }) => {
            AddedFind::AlreadyInLibrary(fanfiction_ops.get_fanfiction_by_id(fic_id)?)
        }
        Err(err) => return Err(err),
    };
    record_find(subscription_ops, found_by, fic_id);
    Ok(added)
}

pub fn plan_subscription_check(
    fetcher: &dyn FanfictionFetcher,
    fanfiction_ops: &dyn FanfictionOps,
    subscription_ops: &dyn SubscriptionOps,
    series_ops: &dyn SeriesOps,
    subscription_id: u64,
    first: bool,
    limit: Option<usize>,
) -> Result<ImportPlan, FicflowError> {
    let subscription = subscription_ops.get_subscription(subscription_id)?;
    if let SubscriptionTarget::Series { id } = subscription.target {
        let seen = if first {
            None
        } else {
            subscription.watermark.as_ref()
        };
        return plan_series_check(
            fetcher,
            fanfiction_ops,
            subscription_ops,
            series_ops,
            &subscription,
            id,
            seen,
            limit,
        );
    }
    let path = subscription.target.list_path();
    let since = if first {
        None
    } else {
        subscription.watermark.as_ref()
    };
    let list = match since {
        None => fetcher.fetch_work_ids(&path, limit.unwrap_or(usize::MAX))?,
        Some(watermark) => fetcher.fetch_work_ids_since(&path, watermark.day)?,
    };
    remember_ticked_names(subscription_ops, &subscription, &list)?;
    let next = advance(subscription.watermark.as_ref(), &list);
    let save = |watermark: Option<Watermark>| match watermark {
        Some(watermark) => subscription_ops.set_subscription_watermark(subscription_id, &watermark),
        None => Ok(()),
    };

    if first
        && let Some(limit) = limit
        && list.total.unwrap_or(list.ids.len()) > limit
    {
        save(next)?;
        return Ok(ImportPlan::TooMany { count: list.total });
    }

    let candidates: Vec<u64> = list
        .ids
        .iter()
        .copied()
        .filter(|id| since.is_none_or(|watermark| is_newer(watermark, *id, &list)))
        .collect();
    let restore = first && subscription.restore_deleted;
    let (new_ids, in_library) = split_candidates(fanfiction_ops, &candidates, restore)?;
    if limit.is_some_and(|limit| new_ids.len() > limit) {
        if first {
            save(next)?;
        }
        return Ok(ImportPlan::TooMany {
            count: Some(new_ids.len()),
        });
    }
    shelve_known_fics(subscription_ops, subscription_id, &in_library);
    save(next)?;
    if restore {
        subscription_ops.begin_restore(subscription_id, &new_ids)?;
    }
    let already = candidates.len() - new_ids.len();
    Ok(ImportPlan::Add { new_ids, already })
}

fn split_candidates(
    fanfiction_ops: &dyn FanfictionOps,
    candidates: &[u64],
    restore_deleted: bool,
) -> Result<(Vec<u64>, Vec<u64>), FicflowError> {
    let mut new_ids = Vec::new();
    let mut in_library = Vec::new();
    for id in candidates {
        if is_in_library(fanfiction_ops, *id)? {
            in_library.push(*id);
        } else if restore_deleted || !fanfiction_ops.was_deleted(*id)? {
            new_ids.push(*id);
        }
    }
    Ok((new_ids, in_library))
}

fn shelve_known_fics(
    subscription_ops: &dyn SubscriptionOps,
    subscription_id: u64,
    fic_ids: &[u64],
) {
    let Ok(subscription) = subscription_ops.get_subscription(subscription_id) else {
        return;
    };
    for fic_id in fic_ids {
        match subscription_ops.has_found(subscription_id, *fic_id) {
            Ok(true) => {}
            Ok(false) => record_find(subscription_ops, subscription.found_by(), *fic_id),
            Err(err) => log::warn!("couldn't look up a subscription's earlier finds: {err}"),
        }
    }
}

fn record_find(subscription_ops: &dyn SubscriptionOps, found_by: FoundBy, fic_id: u64) {
    if let Err(err) = subscription_ops.record_find(found_by, fic_id) {
        log::warn!("couldn't shelve fic {fic_id} for its subscription: {err}");
    }
}

fn remember_ticked_names(
    subscription_ops: &dyn SubscriptionOps,
    subscription: &Subscription,
    list: &WorkList,
) -> Result<(), FicflowError> {
    if !matches!(subscription.target, SubscriptionTarget::Search { .. })
        || list.ticked_names.is_empty()
    {
        return Ok(());
    }
    let mut names = subscription.ticked_names();
    names.extend(list.ticked_names.clone());
    let names = serde_json::to_string(&names).expect("a map of names serializes");
    subscription_ops.set_subscription_title(subscription.id, &names)
}

#[allow(clippy::too_many_arguments)]
fn plan_series_check(
    fetcher: &dyn FanfictionFetcher,
    fanfiction_ops: &dyn FanfictionOps,
    subscription_ops: &dyn SubscriptionOps,
    series_ops: &dyn SeriesOps,
    subscription: &Subscription,
    series_id: u64,
    seen: Option<&Watermark>,
    limit: Option<usize>,
) -> Result<ImportPlan, FicflowError> {
    let series = sync_series(fetcher, series_ops, series_id)?;
    subscription_ops.set_subscription_title(subscription.id, &series.title)?;
    let parts: Vec<u64> = series.works.iter().map(|work| work.work_id).collect();
    let candidates: Vec<u64> = parts
        .iter()
        .copied()
        .filter(|id| seen.is_none_or(|watermark| !watermark.ids.contains(id)))
        .collect();
    let restore = seen.is_none() && subscription.restore_deleted;
    let (new_ids, in_library) = split_candidates(fanfiction_ops, &candidates, restore)?;
    let watermark = Watermark {
        day: today(),
        ids: parts,
    };
    if limit.is_some_and(|limit| new_ids.len() > limit) {
        if seen.is_none() {
            subscription_ops.set_subscription_watermark(subscription.id, &watermark)?;
        }
        return Ok(ImportPlan::TooMany {
            count: Some(new_ids.len()),
        });
    }
    shelve_known_fics(subscription_ops, subscription.id, &in_library);
    subscription_ops.set_subscription_watermark(subscription.id, &watermark)?;
    if restore {
        subscription_ops.begin_restore(subscription.id, &new_ids)?;
    }
    let already = candidates.len() - new_ids.len();
    Ok(ImportPlan::Add { new_ids, already })
}

fn is_newer(watermark: &Watermark, id: u64, list: &WorkList) -> bool {
    match list.updated.get(&id) {
        Some(day) => {
            *day > watermark.day || (*day == watermark.day && !watermark.ids.contains(&id))
        }
        None => !watermark.ids.contains(&id),
    }
}

fn advance(previous: Option<&Watermark>, list: &WorkList) -> Option<Watermark> {
    let Some(newest) = list.updated.values().max().copied() else {
        return match previous {
            Some(_) => None,
            None => Some(Watermark {
                day: today(),
                ids: list.ids.clone(),
            }),
        };
    };
    let on_newest_day = list
        .updated
        .iter()
        .filter(|(_, day)| **day == newest)
        .map(|(id, _)| *id);
    match previous {
        Some(previous) if previous.day > newest => None,
        Some(previous) if previous.day == newest => {
            let mut ids = previous.ids.clone();
            for id in on_newest_day {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            Some(Watermark { day: newest, ids })
        }
        _ => Some(Watermark {
            day: newest,
            ids: on_newest_day.collect(),
        }),
    }
}

fn today() -> DateTime<Utc> {
    Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .expect("midnight exists")
        .and_utc()
}
