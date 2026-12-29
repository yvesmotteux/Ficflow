use crate::domain::fanfiction::Fanfiction;
use crate::domain::repository::Repository;
use crate::domain::shelf::{ShelfFicIds, ShelfKind, resolve_auto_shelves};
use crate::error::FicflowError;

pub fn list_shelf_fics(
    repository: &dyn Repository,
    shelf_id: u64,
) -> Result<Vec<Fanfiction>, FicflowError> {
    match repository.get_shelf_by_id(shelf_id)?.kind {
        ShelfKind::Auto(_) => {
            let mut fics = repository.list_fanfictions()?;
            let members = resolve_auto_shelves(
                &fics,
                &repository.list_shelves()?,
                &repository.list_fic_ids_per_shelf()?,
                ShelfFicIds::new(),
            );
            fics.retain(|fic| members[&shelf_id].contains(&fic.id));
            Ok(fics)
        }
        ShelfKind::Normal => repository.list_fics_in_shelf(shelf_id),
    }
}
