//! Headless GUI integration tests. These tests drive `FicflowApp`
//! frame-by-frame against a real (per-test, temp-file-backed) SQLite
//! database and an `httpmock`'d AO3 server, exercising the full
//! application stack — domain → application → infrastructure →
//! interfaces — through the same code paths a user clicks.
//!
//! The tests use a small custom harness on top of plain
//! `egui::Context::run` rather than `egui_kittest` — see
//! `tests/gui/harness.rs`.

#[path = "common/mod.rs"]
mod common;

#[path = "gui/harness.rs"]
mod harness;

#[path = "gui/smoke.rs"]
mod smoke;

#[path = "gui/library.rs"]
mod library;

#[path = "gui/field_updates.rs"]
mod field_updates;

#[path = "gui/shelves.rs"]
mod shelves;

#[path = "gui/auto_shelves.rs"]
mod auto_shelves;

#[path = "gui/shelf_form.rs"]
mod shelf_form;

#[path = "gui/bulk.rs"]
mod bulk;

#[path = "gui/soft_delete.rs"]
mod soft_delete;

#[path = "gui/view_state.rs"]
mod view_state;

#[path = "gui/quit_confirm.rs"]
mod quit_confirm;

#[path = "gui/columns.rs"]
mod columns;

#[path = "gui/last_view.rs"]
mod last_view;

#[path = "gui/theme.rs"]
mod theme;

#[path = "gui/shelf_delete_key.rs"]
mod shelf_delete_key;

#[path = "gui/new_version.rs"]
mod new_version;

#[path = "gui/shared_config.rs"]
mod shared_config;

#[path = "gui/ao3_login.rs"]
mod ao3_login;

#[path = "gui/inbox.rs"]
mod inbox;

#[path = "gui/background_refresh.rs"]
mod background_refresh;

#[path = "gui/keyboard_navigation.rs"]
mod keyboard_navigation;

#[path = "gui/import.rs"]
mod import;

#[path = "gui/series.rs"]
mod series;

#[path = "gui/library_title_colors.rs"]
mod library_title_colors;

#[path = "gui/marked_for_later.rs"]
mod marked_for_later;

#[path = "gui/epub_backup.rs"]
mod epub_backup;

#[path = "gui/removed_from_ao3.rs"]
mod removed_from_ao3;

#[path = "gui/subscriptions.rs"]
mod subscriptions;

#[path = "gui/background.rs"]
mod background;

#[path = "gui/library_file.rs"]
mod library_file;

#[path = "gui/subscription_shelf.rs"]
mod subscription_shelf;

#[path = "gui/delete_fics.rs"]
mod delete_fics;

#[path = "gui/column_widths.rs"]
mod column_widths;

#[path = "gui/own_columns.rs"]
mod own_columns;

#[path = "gui/restart.rs"]
mod restart;
