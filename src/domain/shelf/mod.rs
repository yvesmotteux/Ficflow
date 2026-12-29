pub mod auto_criteria;
pub mod entity;
pub mod membership;
pub mod repository;

pub use auto_criteria::{AutoShelfCriteria, Clause, ClauseLogic, ShelfKind};
pub use entity::{MAX_SHELF_DEPTH, Shelf};
pub use membership::{ShelfFicIds, is_based_on, resolve_auto_shelves};
pub use repository::ShelfOps;
