use std::collections::HashMap;

use super::entity::{ColumnSetup, LibraryTab};
use crate::error::FicflowError;

pub trait ColumnOps {
    fn list_own_columns(&self) -> Result<HashMap<LibraryTab, ColumnSetup>, FicflowError>;
    fn save_own_columns(&self, tab: LibraryTab, setup: &ColumnSetup) -> Result<(), FicflowError>;
    fn delete_own_columns(&self, tab: LibraryTab) -> Result<(), FicflowError>;
    fn delete_all_own_columns(&self) -> Result<(), FicflowError>;
}
