use super::*;
use crate::interfaces::gui::views::library_rows::series_fic_ids;
use crate::interfaces::gui::views::series_panel::{self, SeriesOutcome};

fn compute_library_counts(fics: &[Fanfiction]) -> LibraryCounts {
    let mut counts = LibraryCounts {
        all: fics.len(),
        ..LibraryCounts::default()
    };
    for f in fics {
        counts.by_status[f.reading_status as usize] += 1;
    }
    counts
}

impl FicflowApp {
    /// Headless-friendly entry point — eframe's `App::ui` is a thin
    /// delegate so tests can drive the app via `Context::run_ui`.
    ///
    /// The host `CentralPanel` exists because egui's top-level panels
    /// would otherwise claim from the full available rect and punch
    /// through the chrome. Nesting every panel inside a single
    /// `UiBuilder::max_rect(content_rect)` constrains them to the
    /// chrome's content area with a single anchor change.
    pub fn render(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.sync_window_state(&ctx);
        self.sync_text_zoom(&ctx);
        self.handle_close_request(&ctx);
        self.handle_shortcuts(&ctx);
        self.window_focused = ctx.input(|i| i.viewport().focused).unwrap_or(false);
        self.background_tick();
        self.handle_controls(&ctx);
        self.open_inbox_if_requested(&ctx);
        let on_settings = matches!(self.current_view, View::Settings);
        if on_settings && !self.was_on_settings {
            self.ao3_account.reload();
        }
        self.was_on_settings = on_settings;

        let screen = ctx.content_rect();
        self.chrome.paint_background(&ctx, screen);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let controls_rect = self.chrome.draw_window_controls(ui, screen);
                self.chrome.handle_interactions(ui, screen, controls_rect);

                let content_rect = self.chrome.content_rect(screen);
                ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |host| {
                    self.paint_header(host);
                    self.paint_sidebar(host);
                    self.paint_details_panel(host);
                    self.paint_selection_bar(host);
                    self.paint_central(host);
                });
            });
        self.paint_modals(&ctx);
        if self.task_executor.has_running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        self.draw_drag_preview(&ctx);
        self.toasts.show(&ctx);

        // A slow repaint heartbeat so hover state recovers after an
        // OS-managed move/resize — winit doesn't forward a pointer-enter
        // event back, so egui's hover bookkeeping otherwise goes stale
        // until the user wiggles the mouse. Input, animations and toasts
        // request their own repaints, so idle frames don't need to run
        // continuously.
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }

    pub(super) fn paint_header(&self, host: &mut egui::Ui) {
        egui::Panel::top("ficflow-header").show(host, |ui| {
            ui.add_space(4.0);
            ui.vertical_centered(|ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new("FICFLOW")
                            .family(egui::FontFamily::Name(theme::NEUE_FAMILY.into()))
                            .size(20.0)
                            .color(theme::accent(ui.visuals())),
                    )
                    .selectable(false),
                );
            });
            ui.add_space(4.0);
        });
    }

    /// Sidebar can mutate `current_view`; the prev/post diff at the
    /// end refreshes derived caches and prunes the selection.
    pub(super) fn paint_sidebar(&mut self, host: &mut egui::Ui) {
        let prev_view = self.current_view.clone();
        let library_counts = compute_library_counts(&self.cache.fics);
        let mut outcome = sidebar::Outcome::None;
        egui::Panel::left("ficflow-sidebar")
            .default_size(160.0)
            .size_range(140.0..=600.0)
            .resizable(true)
            .show(host, |ui| {
                outcome = sidebar::draw(
                    ui,
                    SidebarState {
                        current_view: &mut self.current_view,
                        shelves: &self.cache.shelves,
                        library_counts: &library_counts,
                        shelf_counts: &self.cache.shelf_counts,
                        unread_messages: self.cache.unread_inbox_count(),
                        running_tasks: self.task_executor.running_count(),
                        failed_tasks: self.task_executor.failed_count(),
                        waiting_tasks: self.task_executor.waiting_count(),
                    },
                );
            });
        match outcome {
            sidebar::Outcome::None => {}
            sidebar::Outcome::OpenCreateShelfModal => {
                self.active_modal = ActiveModal::ShelfForm(ShelfFormState::default());
            }
            sidebar::Outcome::OpenRenameShelfModal(id) => {
                if let Some(shelf) = self.cache.shelf(id) {
                    self.active_modal = ActiveModal::RenameShelf(RenameState::new(shelf));
                }
            }
            sidebar::Outcome::OpenEditAutoShelfModal(id) => {
                if let Some(state) = self.cache.shelf(id).and_then(ShelfFormState::from_shelf) {
                    self.active_modal = ActiveModal::ShelfForm(state);
                }
            }
            sidebar::Outcome::OpenDeleteShelfConfirm(id) => {
                self.active_modal = ActiveModal::DeleteShelf(id);
            }
            sidebar::Outcome::DropOnShelf { shelf_id, fic_ids } => {
                let (succeeded, failed) = self.bulk_add_to_shelf(&fic_ids, shelf_id);
                self.toast_bulk_result("Added to shelf", succeeded, failed);
            }
            sidebar::Outcome::MoveShelf {
                shelf_id,
                new_parent,
            } => {
                let _ = self.move_shelf(shelf_id, new_parent);
            }
            sidebar::Outcome::TogglePinShelf(shelf_id) => {
                let _ = self.toggle_pin_shelf(shelf_id);
            }
        }
        if self.current_view != prev_view {
            self.refresh_shelf_members();
            self.prune_selection_to_view();
            self.persist_current_view();
        }
    }

    /// Shelves a fic can be manually added to/removed from — excludes
    /// auto-shelves, whose membership is computed from criteria and
    /// would just reject the write (same rule the sidebar's
    /// drag-and-drop already enforces for these two UI surfaces).
    pub fn assignable_shelves(&self) -> Vec<Shelf> {
        self.cache
            .shelves
            .iter()
            .filter(|s| !matches!(s.kind, ShelfKind::Auto(_)))
            .cloned()
            .collect()
    }

    pub(super) fn paint_details_panel(&mut self, host: &mut egui::Ui) {
        let id = match *self.selection.current() {
            Selection::Single(id) => id,
            Selection::Series(id) => return self.paint_series_panel(host, id, SeriesFocus::Series),
            Selection::Missing { series_id, work_id } => {
                return self.paint_series_panel(host, series_id, SeriesFocus::Missing(work_id));
            }
            Selection::Hidden { series_id, part } => {
                return self.paint_series_panel(host, series_id, SeriesFocus::Hidden(part));
            }
            _ => return,
        };
        if !self.current_view.shows_library() {
            return;
        }
        // Clone so the immutable borrow on `cache.fics` releases before
        // dispatching outcomes through `&mut self`.
        let Some(fic) = self.cache.fic(id).cloned() else {
            return;
        };

        let assignable_shelves = self.assignable_shelves();
        let mut outcome = details_panel::Outcome::None;
        egui::Panel::right("ficflow-details-v2")
            .default_size(320.0)
            .size_range(280.0..=900.0)
            .resizable(true)
            .show(host, |ui| {
                outcome = details_panel::draw(
                    ui,
                    DetailsState {
                        fic: &fic,
                        all_shelves: &assignable_shelves,
                        selection_shelf_ids: &self.cache.selection_shelf_ids,
                        has_epub: self.epubs.has(fic.id),
                        subscriptions: &self.cache.subscriptions,
                    },
                );
            });

        self.dispatch_details_outcome(id, outcome);
    }

    fn paint_series_panel(&mut self, host: &mut egui::Ui, series_id: u64, focus: SeriesFocus) {
        if !self.current_view.shows_library() {
            return;
        }
        let Some(series) = self.cache.series(series_id).cloned() else {
            return;
        };
        let local = series_fic_ids(&series, &self.cache.fics);
        let missing: Vec<u64> = series
            .works
            .iter()
            .map(|w| w.work_id)
            .filter(|id| !local.contains(id))
            .collect();
        let logged_in = self.ao3_account.username().is_some();
        let mut outcome = SeriesOutcome::None;
        egui::Panel::right("ficflow-details-v2")
            .default_size(320.0)
            .size_range(280.0..=900.0)
            .resizable(true)
            .show(host, |ui| {
                outcome = match focus {
                    SeriesFocus::Series => {
                        series_panel::draw_series(ui, &series, &missing, &self.cache.subscriptions)
                    }
                    SeriesFocus::Missing(work_id) => series
                        .works
                        .iter()
                        .find(|w| w.work_id == work_id)
                        .map_or(SeriesOutcome::None, |work| {
                            series_panel::draw_missing(ui, &series, work, &self.cache.subscriptions)
                        }),
                    SeriesFocus::Hidden(part) => {
                        series_panel::draw_hidden(ui, &series, part, logged_in)
                    }
                };
            });
        match outcome {
            SeriesOutcome::None => {}
            SeriesOutcome::Refresh => self.refresh_series(series.id),
            SeriesOutcome::Add(ids) => self.add_series_parts(ids),
            SeriesOutcome::Subscribe(target) => self.subscribe_to(target, None, false),
        }
    }

    pub(super) fn paint_selection_bar(&mut self, host: &mut egui::Ui) {
        let selection_ids = self.selection.ids_vec();
        if selection_ids.is_empty() || !self.current_view.shows_library() {
            return;
        }
        let assignable_shelves = self.assignable_shelves();
        let mut outcome = selection_bar::Outcome::None;
        egui::Panel::bottom("ficflow-selection-bar")
            .resizable(false)
            .show(host, |ui| {
                outcome = selection_bar::draw(
                    ui,
                    SelectionBarState {
                        selection_ids: &selection_ids,
                        current_view: &self.current_view,
                        all_shelves: &assignable_shelves,
                    },
                );
            });
        match outcome {
            selection_bar::Outcome::None => {}
            selection_bar::Outcome::SetStatus(status) => {
                let (succeeded, failed) = self.bulk_set_status(&selection_ids, status);
                self.toast_bulk_result("Status updated", succeeded, failed);
            }
            selection_bar::Outcome::AddToShelf(shelf_id) => {
                let (succeeded, failed) = self.bulk_add_to_shelf(&selection_ids, shelf_id);
                self.toast_bulk_result("Added to shelf", succeeded, failed);
            }
            selection_bar::Outcome::RemoveFromShelf(shelf_id) => {
                let (succeeded, failed) = self.bulk_remove_from_shelf(&selection_ids, shelf_id);
                self.toast_bulk_result("Removed from shelf", succeeded, failed);
            }
            selection_bar::Outcome::RequestDelete => {
                self.active_modal = ActiveModal::DeleteFics(selection_ids);
            }
            selection_bar::Outcome::ClearSelection => {
                self.clear_selection();
            }
        }
    }

    pub(super) fn paint_central(&mut self, host: &mut egui::Ui) {
        let mut table_outcome = TableOutcome::default();
        let mut empty_area_clicked = false;
        let mut inbox_outcome = inbox_view::Outcome::None;
        let mut subscriptions_outcome = subscriptions_view::Outcome::None;
        let prev_selection = self.selection.current().clone();
        let view_title = self.current_view.header_title(&self.cache.shelves);
        let mut setup = self.column_setup();
        let columns_owner = match self.own_columns_tab() {
            Some(tab) => column_picker::this_place(tab),
            None => "shared columns",
        };
        egui::CentralPanel::default().show(host, |ui| {
            self.draw_central_header(ui, &view_title);
            ui.add_space(6.0);
            match self.current_view {
                View::AllFics | View::ByStatus(_) | View::Shelf(_) => {
                    table_outcome = library_view::draw(
                        ui,
                        LibraryViewState {
                            fics: &self.cache.fics,
                            series: &self.cache.series,
                            collapsed: &self.config.collapsed_series,
                            group_series: self.config.group_series,
                            generation: self.cache.generation,
                            sort: &mut setup.sort,
                            search_query: &self.search_query,
                            visible_columns: &setup.columns,
                            columns_owner,
                            selection: &mut self.selection,
                            view: &self.current_view,
                            shelf_members: &self.cache.shelf_members,
                            keyboard_nav: matches!(self.active_modal, ActiveModal::None),
                        },
                    );
                }
                View::Inbox => {
                    let fics = &self.cache.fics;
                    let epubs = &self.epubs;
                    inbox_outcome = inbox_view::draw(
                        ui,
                        &self.cache.inbox,
                        |id| fics.iter().any(|f| f.id == id),
                        |id| epubs.has(id),
                    );
                }
                View::Subscriptions => {
                    let executor = &self.task_executor;
                    subscriptions_outcome = subscriptions_view::draw(
                        ui,
                        &self.cache.subscriptions,
                        &self.cache.shelves,
                        |id| executor.is_checking_subscription(id),
                    );
                }
                View::Tasks => tasks_view::draw(
                    ui,
                    TasksViewState {
                        executor: &self.task_executor,
                        filter: &mut self.task_filter,
                    },
                ),
                View::Settings => {
                    self.update_check.start_once(ui.ctx());
                    let outcome = settings_view::draw(
                        ui,
                        &mut self.settings_tab,
                        &mut self.config,
                        settings_view::SettingsPaths {
                            library: &self.current_db_path,
                            epubs: self.epubs.dir(),
                        },
                        self.update_check.newer_release(),
                        &mut self.ao3_account,
                        settings_view::UpdatesState {
                            checks: &self.task_executor.background_status(),
                            starts_at_login: self
                                .login_start
                                .is_some()
                                .then_some(self.starts_at_login),
                        },
                    );
                    if let Some(enabled) = outcome.start_at_login_toggled {
                        self.set_start_at_login(enabled);
                    }
                    if let Some(enabled) = outcome.run_in_background_toggled {
                        self.set_run_in_background(enabled);
                    }
                    if outcome.config_changed {
                        self.task_executor
                            .set_background_enabled(self.config.background_checks);
                        self.task_executor
                            .set_epub_backups(self.config.backup_epubs);
                        self.save_config();
                    }
                    if let Some(enabled) = outcome.marked_for_later_toggled {
                        self.set_marked_for_later_sync(enabled);
                    }
                    if outcome.open_epub_folder {
                        let dir = self.epubs.dir().to_path_buf();
                        if let Err(err) = std::fs::create_dir_all(&dir) {
                            self.toasts
                                .error(format!("Couldn't create the EPUB folder: {err}"));
                        } else {
                            self.open_path(&dir);
                        }
                    }
                    if outcome.check_now {
                        self.task_executor.check_all_now();
                    }
                    if let Some(user) = outcome.import_subscriptions {
                        self.task_executor
                            .enqueue_import(ImportSource::List(subscriptions_list(&user)));
                        self.toasts
                            .info("Importing your subscriptions, follow along in Tasks");
                    }
                    // The native picker is opened later from `ui()`, which holds
                    // the window handle needed to parent the dialog above us.
                    if outcome.request.is_some() {
                        self.pending_library_request = outcome.request;
                    }
                }
            }
            // Empty-area click-sink. Table rows have their own click
            // sense, so the panel's outer response never fires below
            // the last row — allocate the leftover space here.
            let remaining = ui.available_size();
            if remaining.x > 0.0 && remaining.y > 0.0 {
                let resp = ui.allocate_response(remaining, egui::Sense::click());
                if resp.clicked() {
                    empty_area_clicked = true;
                }
            }
        });
        self.handle_inbox_outcome(host.ctx(), inbox_outcome);
        self.handle_subscriptions_outcome(subscriptions_outcome);
        if empty_area_clicked && self.current_view.shows_library() {
            self.clear_selection();
        }
        if *self.selection.current() != prev_selection {
            self.refresh_selection_shelf_ids();
        }
        // Selected fic got deleted this frame: drop the orphan selection.
        if let Selection::Missing { work_id, .. } = *self.selection.current()
            && self.cache.fic(work_id).is_some()
        {
            self.select_fic(work_id);
        }
        let orphaned = match *self.selection.current() {
            Selection::Single(id) => self.cache.fic(id).is_none(),
            Selection::Series(id)
            | Selection::Missing { series_id: id, .. }
            | Selection::Hidden { series_id: id, .. } => {
                self.cache.series(id).is_none_or(|series| {
                    series_fic_ids(series, &self.cache.fics).is_empty()
                        || matches!(*self.selection.current(), Selection::Hidden { part, .. }
                            if series.works.iter().any(|w| w.part == part))
                })
            }
            _ => false,
        };
        if orphaned {
            self.clear_selection();
        }
        if table_outcome.sort_changed {
            self.change_columns(|columns| columns.sort = setup.sort);
        }
        if let Some((col, target, after)) = table_outcome.column_reorder {
            self.change_columns(|columns| columns.move_column(col, target, after));
        }
        if let Some(col) = table_outcome.column_removed {
            self.change_columns(|columns| columns.set_visible(col, false));
        }
        if table_outcome.manage_columns {
            self.show_column_picker = true;
        }
        if let Some((series_id, collapsed)) = table_outcome.collapse {
            self.set_series_collapsed(series_id, collapsed);
        }
        if let Some((series_id, hidden)) = table_outcome.set_series_hidden {
            let _ = self.set_series_hidden(series_id, hidden);
        }
    }
    pub(super) fn drain_worker_events(&mut self) {
        let completions = self.task_executor.take_completions();
        if !completions.is_empty() {
            for title in &completions {
                self.toasts
                    .success(format!("Added \u{201C}{}\u{201D}", title));
            }
            self.cache.reload_fics(&self.connection);
            self.refresh_shelf_members();
            self.refresh_shelf_counts();
            self.refresh_selection_shelf_ids();
        }
        for notice in self.task_executor.take_import_notices() {
            match notice {
                ImportNotice::Finished(summary) => self.toasts.success(summary),
                ImportNotice::NeedsConfirmation(message) => self
                    .toasts
                    .warning(format!("{message}\nOpen Tasks to add them anyway."))
                    .duration(std::time::Duration::from_secs(15)),
            };
        }
        let new_messages = self.task_executor.take_new_messages();
        if !new_messages.is_empty() {
            for message in &new_messages {
                match &message.content {
                    MessageContent::NewChapters { title, .. } => self
                        .toasts
                        .info(format!("New chapter for \u{201C}{}\u{201D}", title)),
                    MessageContent::NewFromSubscription {
                        title,
                        subscription,
                        ..
                    } => self.toasts.info(format!(
                        "New work \u{201C}{}\u{201D} from {}",
                        title, subscription
                    )),
                    MessageContent::NewSeriesPart { series_title, .. } => self
                        .toasts
                        .info(format!("New part of \u{201C}{}\u{201D}", series_title)),
                    MessageContent::RemovedFromAo3 { title, .. } => self.toasts.warning(format!(
                        "\u{201C}{}\u{201D} seems to have been removed from AO3",
                        title
                    )),
                };
            }
            self.cache.reload_inbox(&self.connection);
            self.notify_inbox(&new_messages);
        }
        for found in self.task_executor.take_finished_manual_checks() {
            match found {
                0 => self.toasts.info("Update check done: no new chapters"),
                1 => self
                    .toasts
                    .info("Update check done: 1 fic has new chapters"),
                n => self
                    .toasts
                    .info(format!("Update check done: {n} fics have new chapters")),
            };
        }
        if self.task_executor.take_library_changed() {
            self.cache.reload_fics(&self.connection);
            self.cache.reload_subscriptions(&self.connection);
            self.refresh_shelf_members();
            self.refresh_shelf_counts();
            self.refresh_selection_shelf_ids();
        }
        let refreshes = self.task_executor.take_refreshes();
        if !refreshes.is_empty() {
            self.toasts
                .success(format!("Refreshed {} fanfiction(s)", refreshes.len()));
            self.cache.reload_fics(&self.connection);
            self.refresh_shelf_members();
        }
    }
}

impl FicflowApp {
    /// Search bar is overlaid via an `Area` anchored to the window's
    /// horizontal centre — so resizing the sidebar / details panel
    /// doesn't slide it around — but clamped to the central panel's
    /// rect so it never paints over the right panel.
    pub(super) fn draw_central_header(&mut self, ui: &mut egui::Ui, view_title: &str) {
        // Header buttons collapse to icons (`+`, `≡`) below this
        // width to leave room for the search-bar overlay.
        let compact = ui.available_width() < 520.0;
        // `ui.horizontal(...)` claims only its children's width; we
        // need the panel's full rect to clamp the search overlay.
        let panel_rect = ui.available_rect_before_wrap();

        const SEARCH_W_MAX: f32 = 300.0;
        const SEARCH_W_MIN: f32 = 120.0;
        const SEARCH_H: f32 = 22.0;
        const EDGE_GAP: f32 = 8.0;
        const TITLE_MIN: f32 = 200.0;
        const TITLE_MAX: f32 = 280.0;
        let title = egui::RichText::new(view_title)
            .family(egui::FontFamily::Name(theme::NEUE_FAMILY.into()))
            .size(20.0)
            .color(theme::accent(ui.visuals()));
        let shows_library = self.current_view.shows_library();
        let visible = library_view::visible_count(
            ui.ctx(),
            &self.cache.fics,
            self.cache.generation,
            &self.current_view,
            &self.cache.shelf_members,
            &self.search_query,
            self.sort(),
        );
        let suffix = if visible == 1 { "fic" } else { "fics" };
        let count = egui::RichText::new(format!("{visible} {suffix}")).weak();
        let width_of = |text: egui::RichText| {
            egui::WidgetText::from(text)
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Body,
                )
                .size()
                .x
        };
        let count_width = width_of(count.clone()) + 2.0 * EDGE_GAP;
        // The search bar fills whatever the title and count on the left
        // and the action buttons on the right leave.
        let buttons_reserve = if compact { 90.0 } else { 250.0 };
        let title_reserve = (width_of(title.clone()) + count_width).clamp(TITLE_MIN, TITLE_MAX);
        let avail_for_search =
            panel_rect.width() - buttons_reserve - title_reserve - 2.0 * EDGE_GAP;
        let search = (shows_library && avail_for_search >= SEARCH_W_MIN).then(|| {
            let width = avail_for_search.min(SEARCH_W_MAX);
            let desired_x = ui.ctx().content_rect().center().x - width / 2.0;
            let max_x = panel_rect.right() - buttons_reserve - EDGE_GAP - width;
            let min_x = panel_rect.left() + title_reserve + EDGE_GAP;
            (desired_x.clamp(min_x, max_x), width)
        });
        let title_end = search.map_or(panel_rect.right() - buttons_reserve, |(x, _)| x);
        let title_width = (title_end - panel_rect.left() - count_width).max(count_width);

        let row_resp = ui.horizontal(|ui| {
            ui.scope(|ui| {
                if shows_library {
                    ui.set_max_width(title_width);
                }
                ui.add(egui::Label::new(title).selectable(false).truncate());
            });
            if !shows_library {
                return;
            }
            ui.label(count);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let own_columns = self.own_columns_tab();
                let mut cols_label = egui::text::LayoutJob::single_section(
                    if compact {
                        "\u{2261}"
                    } else {
                        "Manage Columns"
                    }
                    .to_string(),
                    egui::TextFormat::simple(
                        egui::TextStyle::Button.resolve(ui.style()),
                        egui::Color32::PLACEHOLDER,
                    ),
                );
                if own_columns.is_some() {
                    cols_label.append(
                        " \u{25CF}",
                        0.0,
                        egui::TextFormat {
                            font_id: egui::FontId::proportional(9.0),
                            color: theme::accent(ui.visuals()),
                            valign: egui::Align::Center,
                            ..Default::default()
                        },
                    );
                }
                let cols_hint = own_columns.map_or("Manage Columns".to_string(), |tab| {
                    format!(
                        "Manage Columns ({} has its own)",
                        column_picker::this_place(tab)
                    )
                });
                if ui.button(cols_label).on_hover_text(cols_hint).clicked() {
                    self.show_column_picker = !self.show_column_picker;
                }
                let add_label = if compact { "+" } else { "+ Add Fic(s)" };
                if ui.button(add_label).on_hover_text("Add Fic(s)").clicked() {
                    self.active_modal = ActiveModal::AddFic(AddFicState::default());
                }
            });
        });

        if let Some((x, width)) = search {
            let y = row_resp.response.rect.center().y - SEARCH_H / 2.0;
            egui::Area::new(egui::Id::unique("ficflow-search-overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(x, y))
                .show(ui.ctx(), |area_ui| {
                    self.draw_search_field(area_ui, width);
                });
        }
    }

    /// Magnifying-glass glyph + borderless TextEdit inside a Frame so
    /// the icon sits *inside* the apparent input boundary (a hint
    /// text would disappear once the user starts typing).
    pub(super) fn draw_search_field(&mut self, ui: &mut egui::Ui, width: f32) {
        let stroke = ui.visuals().widgets.inactive.bg_stroke;
        let fill = ui.visuals().extreme_bg_color;
        let weak = ui.visuals().weak_text_color();

        ui.allocate_ui(egui::vec2(width, 22.0), |ui| {
            egui::Frame::default()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(2)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(egui::RichText::new("\u{1F50D}").color(weak));
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.search_query)
                                .hint_text("Search title, author, fandom, tags…")
                                .frame(egui::Frame::NONE)
                                .align(egui::Align2::LEFT_CENTER)
                                .desired_width(f32::INFINITY),
                        );
                        if self.focus_search_pending {
                            resp.request_focus();
                            self.focus_search_pending = false;
                        }
                    });
                });
        });
    }
}

impl FicflowApp {
    /// egui's built-in dnd doesn't ship a drag-preview, so we paint a
    /// label near the cursor whenever there's an active payload.
    pub(super) fn draw_drag_preview(&self, ctx: &egui::Context) {
        let label = if let Some(payload) = egui::DragAndDrop::payload::<Vec<u64>>(ctx) {
            match payload.as_slice() {
                [single] => self
                    .cache
                    .fic(*single)
                    .map(|f| f.title.clone())
                    .unwrap_or_else(|| "(unknown)".to_string()),
                ids => format!("{} fanfictions", ids.len()),
            }
        } else if let Some(column) = egui::DragAndDrop::payload::<ColumnKey>(ctx) {
            column.label().to_string()
        } else if let Some(dragged) = egui::DragAndDrop::payload::<sidebar::ShelfDrag>(ctx) {
            self.cache
                .shelf(dragged.0)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "(unknown)".to_string())
        } else {
            return;
        };
        let Some(pointer) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        egui::Area::new(egui::Id::unique("ficflow-drag-preview"))
            .fixed_pos(pointer + egui::Vec2::new(14.0, 14.0))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(260.0);
                    ui.add(egui::Label::new(label).truncate());
                });
            });
    }
}

#[derive(Clone, Copy)]
enum SeriesFocus {
    Series,
    Missing(u64),
    Hidden(u32),
}
