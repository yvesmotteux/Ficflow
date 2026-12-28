use super::sync_series::sync_fic_series;
use crate::domain::fanfiction::{Fanfiction, FanfictionFetcher, FanfictionOps, ReadingStatus};
use crate::domain::inbox::{InboxMessage, InboxOps, MessageContent};
use crate::domain::series::SeriesOps;
use crate::error::FicflowError;
use chrono::Utc;

pub fn check_fic_updates(
    fetcher: &dyn FanfictionFetcher,
    fanfiction_ops: &dyn FanfictionOps,
    inbox_ops: &dyn InboxOps,
    series_ops: &dyn SeriesOps,
    fic_id: u64,
) -> Result<(Fanfiction, Option<InboxMessage>), FicflowError> {
    let current = fanfiction_ops.get_fanfiction_by_id(fic_id)?;
    let fetched = match fetcher.fetch_fanfiction(fic_id) {
        Ok(fetched) => fetched,
        Err(err) if err.is_not_found() => {
            return flag_removed(fanfiction_ops, inbox_ops, current);
        }
        Err(err) => return Err(err),
    };

    // AO3 metadata comes from the fresh fetch; the user's own fields are kept.
    let updated = Fanfiction {
        last_chapter_read: current.last_chapter_read,
        reading_status: current.reading_status,
        read_count: current.read_count,
        user_rating: current.user_rating,
        personal_note: current.personal_note,
        last_checked_date: Utc::now(),
        ..fetched
    };
    fanfiction_ops.save_fanfiction(&updated)?;
    sync_fic_series(fetcher, series_ops, &updated)?;

    let message = if updated.chapters_published > current.chapters_published
        && updated.reading_status != ReadingStatus::LibraryOnly
    {
        Some(
            inbox_ops.post_message(&MessageContent::NewChapters {
                fic_id,
                title: updated.title.clone(),
                authors: updated.authors.clone(),
                fandoms: updated.fandoms.clone(),
                previous_count: current.chapters_published,
                new_count: updated.chapters_published,
                first_new_chapter_id: updated
                    .chapter_ids
                    .get(current.chapters_published as usize)
                    .copied(),
            })?,
        )
    } else {
        None
    };

    Ok((updated, message))
}

fn flag_removed(
    fanfiction_ops: &dyn FanfictionOps,
    inbox_ops: &dyn InboxOps,
    current: Fanfiction,
) -> Result<(Fanfiction, Option<InboxMessage>), FicflowError> {
    let newly_removed = !current.removed_from_ao3;
    let updated = Fanfiction {
        removed_from_ao3: true,
        last_checked_date: Utc::now(),
        ..current
    };
    fanfiction_ops.save_fanfiction(&updated)?;

    let message = if newly_removed {
        Some(inbox_ops.post_message(&MessageContent::RemovedFromAo3 {
            fic_id: updated.id,
            title: updated.title.clone(),
            authors: updated.authors.clone(),
            fandoms: updated.fandoms.clone(),
        })?)
    } else {
        None
    };

    Ok((updated, message))
}
