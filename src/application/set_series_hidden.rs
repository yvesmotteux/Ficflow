use crate::domain::series::SeriesOps;
use crate::error::FicflowError;

pub fn set_series_hidden(
    series_ops: &dyn SeriesOps,
    series_id: u64,
    hidden: bool,
) -> Result<(), FicflowError> {
    series_ops.set_series_hidden(series_id, hidden)
}
