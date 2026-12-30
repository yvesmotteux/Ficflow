use crate::domain::columns::ColumnOps;
use crate::error::FicflowError;

pub fn delete_all_own_columns(column_ops: &dyn ColumnOps) -> Result<(), FicflowError> {
    column_ops.delete_all_own_columns()
}
