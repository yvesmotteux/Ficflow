use crate::domain::shelf::{ShelfFicIds, ShelfOps};
use crate::error::FicflowError;

pub fn list_fic_ids_per_shelf(shelf_ops: &dyn ShelfOps) -> Result<ShelfFicIds, FicflowError> {
    shelf_ops.list_fic_ids_per_shelf()
}
