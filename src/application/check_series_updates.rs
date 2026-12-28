use super::import_fics::is_in_library;
use super::sync_series::sync_series;
use crate::domain::fanfiction::{FanfictionFetcher, FanfictionOps};
use crate::domain::inbox::{InboxMessage, InboxOps, MessageContent};
use crate::domain::series::{Series, SeriesOps};
use crate::error::FicflowError;

pub fn check_series_updates(
    fetcher: &dyn FanfictionFetcher,
    series_ops: &dyn SeriesOps,
    fanfiction_ops: &dyn FanfictionOps,
    inbox_ops: &dyn InboxOps,
    series_id: u64,
    announce: bool,
) -> Result<(Series, Vec<InboxMessage>), FicflowError> {
    let known: Vec<u64> = match series_ops.get_series(series_id) {
        Ok(series) => series.works.iter().map(|work| work.work_id).collect(),
        Err(FicflowError::SeriesNotFound { .. }) => Vec::new(),
        Err(e) => return Err(e),
    };
    let series = sync_series(fetcher, series_ops, series_id)?;
    let mut messages = Vec::new();
    if !announce || known.is_empty() || series.is_library_only(&fanfiction_ops.list_fanfictions()?)
    {
        return Ok((series, messages));
    }
    for work in &series.works {
        if known.contains(&work.work_id)
            || is_in_library(fanfiction_ops, work.work_id)?
            || fanfiction_ops.was_deleted(work.work_id)?
        {
            continue;
        }
        messages.push(inbox_ops.post_message(&MessageContent::NewSeriesPart {
            fic_id: work.work_id,
            title: work.title.clone(),
            authors: work.authors.clone(),
            series_id: series.id,
            series_title: series.title.clone(),
            part: work.part,
        })?);
    }
    Ok((series, messages))
}
