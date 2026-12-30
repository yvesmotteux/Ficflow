use crate::domain::columns::{ColumnOps, ColumnSetup, LibraryTab};
use crate::error::FicflowError;

pub fn save_own_columns(
    column_ops: &dyn ColumnOps,
    tab: LibraryTab,
    setup: &ColumnSetup,
) -> Result<(), FicflowError> {
    column_ops.save_own_columns(tab, setup)
}
