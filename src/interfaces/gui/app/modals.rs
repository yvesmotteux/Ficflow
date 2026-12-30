use super::*;
use crate::interfaces::gui::auto_shelf::build_shelf_options;
use crate::interfaces::gui::views::modals::ModalOutcome;
use crate::interfaces::gui::views::modals::bulk_modals::RemoveOrDelete;
use crate::interfaces::gui::views::modals::shelf_modals::ShelfFormSubmit;

// Outcomes are extracted into a `ModalAction` before dispatch so the
// action handler (which takes `&mut self`) doesn't fight the modal
// borrow over `self.active_modal`.
enum ModalAction {
    None,
    Close,
    SaveShelf(ShelfFormSubmit),
    RenameShelf {
        shelf_id: u64,
        new_name: String,
    },
    DeleteShelf(u64),
    DeleteFics(Vec<u64>),
    RemoveFicsFromShelf {
        ids: Vec<u64>,
        shelf_id: u64,
    },
    AddFic(AddRequest),
    RestoreBackup(PathBuf),
    ClearInbox,
    Subscribe {
        target: SubscriptionTarget,
        shelf_id: Option<u64>,
        restore_deleted: bool,
    },
    Unsubscribe(u64),
    Quit,
}

fn on_submit<T>(outcome: ModalOutcome<T>, action: impl FnOnce(T) -> ModalAction) -> ModalAction {
    match outcome {
        ModalOutcome::None => ModalAction::None,
        ModalOutcome::Submit(value) => action(value),
        ModalOutcome::Cancel => ModalAction::Close,
    }
}

impl FicflowApp {
    pub(super) fn paint_modals(&mut self, ctx: &egui::Context) {
        let columns_changed = column_picker::show(
            ctx,
            &mut self.show_column_picker,
            &mut self.config.visible_columns,
        );
        let action = match &mut self.active_modal {
            ActiveModal::None => ModalAction::None,
            ActiveModal::RenameShelf(state) => {
                let shelf_id = state.shelf_id;
                on_submit(shelf_modals::draw_rename(ctx, state), |new_name| {
                    ModalAction::RenameShelf { shelf_id, new_name }
                })
            }
            ActiveModal::ShelfForm(state) => {
                let shelf_options = build_shelf_options(
                    &self.cache.shelves,
                    &self.cache.shelf_counts,
                    state.shelf_id,
                );
                on_submit(
                    shelf_modals::draw_shelf_form(
                        ctx,
                        state,
                        self.cache.distinct_values(),
                        &shelf_options,
                    ),
                    ModalAction::SaveShelf,
                )
            }
            ActiveModal::DeleteShelf(id) => {
                let id = *id;
                on_submit(
                    shelf_modals::draw_delete_confirm(ctx, id, &self.cache.shelves),
                    |()| ModalAction::DeleteShelf(id),
                )
            }
            ActiveModal::DeleteFics(ids) => on_submit(
                bulk_modals::draw_delete_confirm(
                    ctx,
                    ids,
                    &self.cache.fics,
                    ids.iter().any(|id| self.epubs.has(*id)),
                ),
                |()| ModalAction::DeleteFics(ids.clone()),
            ),
            ActiveModal::RemoveOrDeleteFics { ids, shelf_id } => {
                let shelf_id = *shelf_id;
                let shelf_name = self.cache.shelf(shelf_id).map_or("shelf", |s| &s.name);
                on_submit(
                    bulk_modals::draw_remove_or_delete(
                        ctx,
                        ids,
                        shelf_name,
                        &self.cache.fics,
                        ids.iter().any(|id| self.epubs.has(*id)),
                    ),
                    |choice| match choice {
                        RemoveOrDelete::RemoveFromShelf => ModalAction::RemoveFicsFromShelf {
                            ids: ids.clone(),
                            shelf_id,
                        },
                        RemoveOrDelete::DeleteEverywhere => ModalAction::DeleteFics(ids.clone()),
                    },
                )
            }
            ActiveModal::AddFic(state) => {
                on_submit(add_fic_dialog::draw(ctx, state), ModalAction::AddFic)
            }
            ActiveModal::ConfirmQuit => on_submit(
                quit_modal::draw_confirm(ctx, self.task_executor.running_count()),
                |()| ModalAction::Quit,
            ),
            ActiveModal::ConfirmRestore(backup) => {
                let running = self.task_executor.running_count();
                on_submit(restore_modal::draw_confirm(ctx, backup, running), |()| {
                    ModalAction::RestoreBackup(backup.clone())
                })
            }
            ActiveModal::ConfirmClearInbox => on_submit(
                inbox_modal::draw_clear_confirm(ctx, self.cache.inbox.len()),
                |()| ModalAction::ClearInbox,
            ),
            ActiveModal::NewSubscription(state) => on_submit(
                subscription_modals::draw_new(ctx, state, &self.cache.shelves),
                |(target, shelf_id, restore_deleted)| ModalAction::Subscribe {
                    target,
                    shelf_id,
                    restore_deleted,
                },
            ),
            ActiveModal::DeleteSubscription(id) => {
                let id = *id;
                let label = self
                    .cache
                    .subscriptions
                    .iter()
                    .find(|s| s.id == id)
                    .map_or_else(|| "this subscription".to_string(), Subscription::label);
                on_submit(
                    subscription_modals::draw_delete_confirm(ctx, &label),
                    |()| ModalAction::Unsubscribe(id),
                )
            }
        };
        if !matches!(action, ModalAction::None) {
            self.active_modal = ActiveModal::None;
        }
        match action {
            ModalAction::None | ModalAction::Close => {}
            ModalAction::SaveShelf(shelf) => {
                let _ = match shelf.kind {
                    ShelfKind::Normal => self.create_shelf(shelf.name),
                    ShelfKind::Auto(criteria) => {
                        self.upsert_auto_shelf(shelf.shelf_id, shelf.name, criteria)
                    }
                };
            }
            ModalAction::RenameShelf { shelf_id, new_name } => {
                let _ = self.rename_shelf(shelf_id, new_name);
            }
            ModalAction::DeleteShelf(id) => {
                let _ = self.delete_shelf(id);
            }
            ModalAction::DeleteFics(ids) => self.handle_bulk_delete(&ids),
            ModalAction::RemoveFicsFromShelf { ids, shelf_id } => {
                let (succeeded, failed) = self.bulk_remove_from_shelf(&ids, shelf_id);
                self.toast_bulk_result("Removed from shelf", succeeded, failed);
            }
            ModalAction::AddFic(AddRequest::Single(input)) => self.task_executor.enqueue_add(input),
            ModalAction::AddFic(AddRequest::Import(source)) => {
                self.task_executor.enqueue_import(source)
            }
            ModalAction::RestoreBackup(backup) => self.restore_library_backup(ctx, &backup),
            ModalAction::ClearInbox => {
                if let Err(err) = self.clear_inbox() {
                    self.toasts.error(err.to_string());
                }
            }
            ModalAction::Subscribe {
                target,
                shelf_id,
                restore_deleted,
            } => self.subscribe_to(target, shelf_id, restore_deleted),
            ModalAction::Unsubscribe(id) => self.unsubscribe(id),
            ModalAction::Quit => {
                self.confirm_quit();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if columns_changed {
            self.save_config();
        }
    }
}
