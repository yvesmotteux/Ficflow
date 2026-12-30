use std::collections::HashMap;

use crate::domain::columns::{ColumnOps, ColumnSetup, LibraryTab};
use crate::error::FicflowError;

pub fn list_own_columns(
    column_ops: &dyn ColumnOps,
) -> Result<HashMap<LibraryTab, ColumnSetup>, FicflowError> {
    column_ops.list_own_columns()
}
