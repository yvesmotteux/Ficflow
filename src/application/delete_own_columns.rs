use crate::domain::columns::{ColumnOps, LibraryTab};
use crate::error::FicflowError;

pub fn delete_own_columns(column_ops: &dyn ColumnOps, tab: LibraryTab) -> Result<(), FicflowError> {
    column_ops.delete_own_columns(tab)
}
