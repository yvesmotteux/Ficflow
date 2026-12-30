mod library_file;
mod modals;
mod paint;
mod shortcuts;
mod window;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Utc};
use egui_notify::Toasts;
use rusqlite::Connection;

use super::config::{
    self, AppConfig, ColumnKey, ColumnSetup, LibraryTab, SortDirection, SortPref, ThemeChoice,
};
use crate::application::background_refresh::RefreshSchedule;
use crate::application::check_subscription::mark_subscription_checked;
use crate::application::{
    add_to_shelf::add_to_shelf,
    clear_inbox::clear_inbox,
    create_shelf::create_shelf,
    delete_all_own_columns::delete_all_own_columns,
    delete_fic,
    delete_inbox_message::delete_inbox_message,
    delete_own_columns::delete_own_columns,
    delete_shelf,
    delete_subscription::delete_subscription,
    mark_inbox_read::{mark_all_read, mark_message_read},
    move_shelf,
    pin_shelf::pin_shelf,
    remove_from_shelf,
    rename_shelf::rename_shelf,
    save_own_columns::save_own_columns,
    set_series_hidden::set_series_hidden,
    set_subscription_shelf::set_subscription_shelf,
    subscribe::subscribe,
    unpin_shelf::unpin_shelf,
    update_chapters, update_note, update_rating, update_read_count, update_status,
    upsert_auto_shelf,
};
use crate::domain::fanfiction::{Fanfiction, ReadingStatus, UserRating};
use crate::domain::inbox::{InboxMessage, MessageContent};
use crate::domain::shelf::{AutoShelfCriteria, Shelf, ShelfKind};
use crate::domain::subscription::{Subscription, SubscriptionTarget};
use crate::error::FicflowError;
use crate::infrastructure::SqliteRepository;
use crate::infrastructure::config::resolve_epub_dir;
use crate::infrastructure::external::ao3::ao3_client::DEFAULT_MIN_REQUEST_GAP;
use crate::infrastructure::external::ao3::fetcher::{ao3_urls_from_env, session_site_from_env};
use crate::infrastructure::external::ao3::session::{KeychainSessionStore, SessionStore};
use crate::infrastructure::external::github::{LATEST_RELEASE_URL, Release};
use crate::infrastructure::login_start::{LoginStart, this_program};
use crate::infrastructure::persistence::database::connection::open_configured_db;
use crate::infrastructure::persistence::epub_folder::EpubFolder;

use super::ao3_account::Ao3Account;
use super::background::{self, Control, ControlHandle, Wake};
use super::chrome::FrameChrome;
use super::desktop_notifications::{
    DesktopNotification, DesktopNotifier, SystemNotifier, inbox_notification,
};
use super::library_cache::LibraryCache;
use super::restart;
use super::selection::{RowKey, Selection};
use super::selection_controller::SelectionController;
use super::tasks::{FetcherSetup, ImportNotice, ImportSource, TaskExecutor};
use super::theme;
use super::update_check::UpdateCheck;
use super::view::View;
use super::views::details_panel::DetailsState;
use super::views::modals::add_fic_dialog::{self, AddFicState, AddRequest};
use super::views::modals::shelf_modals::{self, RenameState, ShelfFormState};
use super::views::modals::subscription_modals::{self, NewSubscriptionState};
use super::views::modals::{
    bulk_modals, column_picker, inbox_modal, quit_modal, restart_modal, restore_modal,
};
use super::views::settings_view;
use super::views::tasks_view;
use super::views::{
    LibraryCounts, LibraryViewState, SelectionBarState, SidebarState, TableOutcome, TaskFilter,
    TasksViewState, details_panel, inbox_view, library_rows, library_view, selection_bar, sidebar,
    subscriptions_view,
};
use crate::interfaces::utils::url_parser::{marked_for_later_list, subscriptions_list};

use library_file::move_library_if_asked;

const SUBSCRIPTION_CHECK_EVERY: ChronoDuration = ChronoDuration::hours(6);

pub struct FicflowApp {
    connection: Connection,
    current_db_path: PathBuf,
    epubs: EpubFolder,
    cache: LibraryCache,
    chrome: FrameChrome,
    config: AppConfig,
    /// Gate so the persisted maximized / fullscreen state is applied
    /// once at first frame and not re-fired every paint.
    initial_window_state_applied: bool,
    search_query: String,
    show_column_picker: bool,
    selection: SelectionController,
    current_view: View,
    active_modal: ActiveModal,
    /// A Library button was clicked this frame; the native picker is opened
    /// from `ui()` next, where the window handle is available to parent it.
    pending_library_request: Option<settings_view::LibraryRequest>,
    task_executor: TaskExecutor,
    fetcher_setup: FetcherSetup,
    refresh_schedule: Option<RefreshSchedule>,
    move_error: Option<String>,
    quit_confirmed: bool,
    task_filter: TaskFilter,
    settings_tab: settings_view::SettingsTab,
    /// Set by Ctrl+F; consumed by `draw_search_field` on next paint.
    focus_search_pending: bool,
    toasts: Toasts,
    update_check: UpdateCheck,
    ao3_account: Ao3Account,
    was_on_settings: bool,
    notifier: Arc<dyn DesktopNotifier>,
    inbox_requested: Arc<Mutex<Option<Option<String>>>>,
    pending_activation_token: Option<String>,
    window: Arc<Mutex<Option<egui::Context>>>,
    window_focused: bool,
    control: ControlHandle,
    controls: Receiver<Control>,
    system_tray: bool,
    #[cfg(any(target_os = "linux", windows))]
    tray: Option<super::tray::Tray>,
    login_start: Option<LoginStart>,
    starts_at_login: bool,
    program: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum InitError {
    #[error("database init failed: {0}")]
    Database(FicflowError),
    #[error("chrome SVG init failed: {0}")]
    Chrome(resvg::usvg::Error),
}

/// Mutually-exclusive set of modal windows: only one can be open at a time.
pub enum ActiveModal {
    None,
    ShelfForm(ShelfFormState),
    RenameShelf(RenameState),
    DeleteShelf(u64),
    DeleteFics(Vec<u64>),
    RemoveOrDeleteFics { ids: Vec<u64>, shelf_id: u64 },
    AddFic(AddFicState),
    ConfirmQuit,
    ConfirmRestore(PathBuf),
    ConfirmRestart { folder: PathBuf, has_library: bool },
    ConfirmClearInbox,
    NewSubscription(NewSubscriptionState),
    DeleteSubscription(u64),
    ConfirmColumnsEverywhere(LibraryTab),
}

/// Explicit wiring so embedders and integration tests can inject a
/// chosen SQLite file and AO3 endpoint without process-global env vars.
#[derive(Clone)]
pub struct FicflowConfig {
    pub db_path: Option<PathBuf>,
    pub epub_dir: Option<PathBuf>,
    pub ao3_urls: Vec<String>,
    pub max_retry_cycles: u32,
    pub latest_release_url: String,
    pub session_store: Arc<dyn SessionStore>,
    pub session_site: String,
    pub background_refresh: Option<RefreshSchedule>,
    pub notifier: Arc<dyn DesktopNotifier>,
    pub request_gap: Duration,
    pub system_tray: bool,
    pub login_start: Option<LoginStart>,
    pub program: Option<PathBuf>,
}

impl Default for FicflowConfig {
    fn default() -> Self {
        let (ao3_urls, max_retry_cycles) = ao3_urls_from_env();
        Self {
            db_path: None,
            epub_dir: None,
            ao3_urls,
            max_retry_cycles,
            latest_release_url: LATEST_RELEASE_URL.to_string(),
            session_store: Arc::new(KeychainSessionStore),
            session_site: session_site_from_env(),
            background_refresh: Some(RefreshSchedule::default()),
            notifier: Arc::new(SystemNotifier),
            request_gap: DEFAULT_MIN_REQUEST_GAP,
            system_tray: true,
            login_start: if background::SUPPORTED {
                LoginStart::for_this_user()
            } else {
                None
            },
            program: this_program(),
        }
    }
}

impl FicflowApp {
    /// `&egui::Context` (not `&CreationContext`) so headless tests can
    /// build the app without an eframe runtime. The worker thread
    /// opens its own connection to the same `db_path` since
    /// `Connection: !Send`.
    pub fn with_config(ctx: &egui::Context, config: FicflowConfig) -> Result<Self, InitError> {
        let mut app = Self::without_window(config)?;
        app.attach_window(ctx);
        Ok(app)
    }

    pub fn without_window(config: FicflowConfig) -> Result<Self, InitError> {
        let mut app_config = AppConfig::load();
        let db_path = match &config.db_path {
            Some(path) => path.clone(),
            None => app_config
                .shared
                .resolved_db_path()
                .map_err(InitError::Database)?,
        };
        let (db_path, move_error) = move_library_if_asked(&mut app_config, db_path);
        let epubs = EpubFolder::new(match config.epub_dir {
            Some(dir) => dir,
            None => resolve_epub_dir().map_err(InitError::Database)?,
        });
        let connection = open_configured_db(&db_path).map_err(InitError::Database)?;
        let cache = LibraryCache::load(&connection);
        let chrome = FrameChrome::new().map_err(InitError::Chrome)?;
        let current_view = app_config
            .last_view
            .and_then(|tab| View::from_tab(tab, &cache.shelves))
            .unwrap_or_default();
        let fetcher_setup = FetcherSetup {
            urls: config.ao3_urls,
            max_cycles: config.max_retry_cycles,
            session_store: Arc::clone(&config.session_store),
            session_site: config.session_site.clone(),
            min_gap: config.request_gap,
        };
        let task_executor = TaskExecutor::spawn(
            fetcher_setup.clone(),
            db_path.clone(),
            epubs.clone(),
            config.background_refresh,
            app_config.background_checks,
            app_config.backup_epubs,
        );
        let window = Arc::new(Mutex::new(None));
        let (control_tx, controls) = mpsc::channel();
        let mut app = Self {
            control: ControlHandle::new(control_tx, Arc::clone(&window)),
            controls,
            connection,
            epubs,
            current_db_path: db_path,
            cache,
            chrome,
            config: app_config,
            initial_window_state_applied: false,
            search_query: String::new(),
            show_column_picker: false,
            selection: SelectionController::new(),
            current_view,
            active_modal: ActiveModal::None,
            pending_library_request: None,
            task_executor,
            fetcher_setup,
            refresh_schedule: config.background_refresh,
            move_error,
            quit_confirmed: false,
            task_filter: TaskFilter::default(),
            settings_tab: settings_view::SettingsTab::default(),
            focus_search_pending: false,
            toasts: Toasts::default(),
            update_check: UpdateCheck::new(config.latest_release_url),
            ao3_account: Ao3Account::new(config.session_store, config.session_site),
            was_on_settings: false,
            notifier: config.notifier,
            inbox_requested: Arc::new(Mutex::new(None)),
            pending_activation_token: None,
            window,
            window_focused: false,
            system_tray: config.system_tray,
            #[cfg(any(target_os = "linux", windows))]
            tray: None,
            login_start: config.login_start,
            starts_at_login: false,
            program: config.program,
        };
        app.update_tray();
        app.refresh_login_start();
        // Restoring straight into a shelf view skips the sidebar's
        // prev/post diff (see `paint_sidebar`) that normally populates
        // `shelf_members` on a view change, so do it explicitly here.
        app.refresh_shelf_members();
        Ok(app)
    }

    pub fn attach_window(&mut self, ctx: &egui::Context) {
        theme::install_fonts(ctx);
        self.config.text_zoom = config::set_zoom(ctx, self.config.text_zoom);
        config::set_theme(ctx, self.config.theme);
        self.chrome.forget_textures();
        self.initial_window_state_applied = false;
        self.toasts.dismiss_all_toasts();
        if let Some(error) = self.move_error.take() {
            self.toasts.error(error).duration(None);
        }
        *self.window.lock().unwrap_or_else(|e| e.into_inner()) = Some(ctx.clone());
    }

    pub fn detach_window(&mut self) {
        *self.window.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.window_focused = false;
    }

    pub fn has_window(&self) -> bool {
        self.window
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn control(&self) -> ControlHandle {
        self.control.clone()
    }

    pub fn keeps_running_in_background(&self) -> bool {
        background::SUPPORTED
            && self.config.run_in_background
            && !self.quit_confirmed
            && self.can_be_reopened()
    }

    pub fn set_run_in_background(&mut self, enabled: bool) {
        self.config.run_in_background = enabled;
        self.update_tray();
        if !enabled {
            self.set_start_at_login(false);
        }
        self.save_config();
    }

    pub fn starts_at_login(&self) -> bool {
        self.starts_at_login
    }

    pub fn can_start_at_login(&self) -> bool {
        self.login_start.is_some()
    }

    pub fn set_start_at_login(&mut self, enabled: bool) {
        let Some(login_start) = &self.login_start else {
            return;
        };
        let enabled = enabled && self.config.run_in_background;
        let result = if enabled {
            login_start.enable()
        } else {
            login_start.disable()
        };
        match result {
            Ok(()) => self.starts_at_login = enabled,
            Err(err) => {
                self.toasts
                    .error(format!("Couldn't change the start at login: {err}"));
            }
        }
    }

    fn refresh_login_start(&mut self) {
        let enabled = self
            .login_start
            .as_ref()
            .is_some_and(LoginStart::is_enabled);
        if enabled {
            self.set_start_at_login(true);
        }
    }

    pub fn starts_without_window(&self, requested: bool) -> bool {
        requested && self.keeps_running_in_background()
    }

    #[cfg(any(target_os = "linux", windows))]
    fn update_tray(&mut self) {
        let wanted = self.system_tray && self.config.run_in_background;
        if wanted && self.tray.is_none() {
            self.tray = super::tray::Tray::spawn(self.control());
        } else if !wanted {
            self.tray = None;
        }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn update_tray(&mut self) {}

    #[cfg(any(target_os = "linux", windows))]
    fn can_be_reopened(&self) -> bool {
        !self.system_tray || self.tray.is_some()
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn can_be_reopened(&self) -> bool {
        false
    }

    pub fn went_to_background(&mut self) {
        if self.config.background_hint_shown {
            return;
        }
        self.config.background_hint_shown = true;
        self.save_config();
        let control = self.control();
        self.notifier.notify(
            DesktopNotification {
                summary: "Ficflow is still running".into(),
                body: "It keeps checking for updates in the background. Use its tray icon \
                    to open it again or to quit."
                    .into(),
            },
            Box::new(move |_| control.send(Control::Show)),
        );
    }

    pub fn wait_without_window(&mut self, timeout: Duration) -> Wake {
        match self.controls.recv_timeout(timeout) {
            Ok(Control::Show) => Wake::OpenWindow,
            Ok(Control::Quit) if self.task_executor.has_running() => {
                self.active_modal = ActiveModal::ConfirmQuit;
                Wake::OpenWindow
            }
            Ok(Control::Quit) | Err(RecvTimeoutError::Disconnected) => {
                self.quit_confirmed = true;
                Wake::Quit
            }
            Err(RecvTimeoutError::Timeout) => {
                self.background_tick();
                Wake::Stay
            }
        }
    }

    fn handle_controls(&mut self, ctx: &egui::Context) {
        while let Ok(control) = self.controls.try_recv() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if control == Control::Quit {
                if self.task_executor.has_running() {
                    self.active_modal = ActiveModal::ConfirmQuit;
                } else {
                    self.quit_confirmed = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    pub fn before_exit(&self) {
        self.checkpoint_wal();
    }

    pub fn background_tick(&mut self) {
        self.ao3_account.poll();
        self.maybe_sync_marked_for_later();
        self.maybe_check_subscriptions();
        self.drain_worker_events();
    }

    // ---- Read-only accessors ----
    // Kept narrow on purpose: tests should drive behaviour via the same
    // public methods the GUI uses, not by mutating internal fields.

    pub fn library_path(&self) -> &std::path::Path {
        &self.current_db_path
    }

    pub fn fics(&self) -> &[Fanfiction] {
        &self.cache.fics
    }

    pub fn shelves(&self) -> &[Shelf] {
        &self.cache.shelves
    }

    /// Sidebar count for a shelf; 0 for a missing or empty shelf. For
    /// auto-shelves this comes from the live-computed cache, not
    /// `fic_shelf` rows.
    pub fn shelf_count(&self, shelf_id: u64) -> usize {
        self.cache.shelf_counts.get(&shelf_id).copied().unwrap_or(0)
    }

    pub fn selection(&self) -> &Selection {
        self.selection.current()
    }

    pub fn selection_shelves(&self) -> &std::collections::HashSet<u64> {
        &self.cache.selection_shelf_ids
    }

    pub fn current_view(&self) -> &View {
        &self.current_view
    }

    pub fn newer_release(&self) -> Option<&Release> {
        self.update_check.newer_release()
    }

    pub fn ao3_username(&self) -> Option<&str> {
        self.ao3_account.username()
    }

    pub fn ao3_login_error(&self) -> Option<&str> {
        self.ao3_account.error()
    }

    pub fn ao3_logging_in(&self) -> bool {
        self.ao3_account.logging_in()
    }

    pub fn search_query(&self) -> &str {
        &self.search_query
    }

    pub fn sort(&self) -> SortPref {
        self.column_setup().sort
    }

    pub fn set_sort(&mut self, column: ColumnKey, direction: SortDirection) {
        self.change_columns(|setup| setup.sort = SortPref { column, direction });
    }

    pub fn column_setup(&self) -> ColumnSetup {
        self.current_view
            .tab()
            .map_or_else(|| self.config.shared_columns(), |tab| self.columns_of(tab))
    }

    fn columns_of(&self, tab: LibraryTab) -> ColumnSetup {
        self.cache
            .own_columns
            .get(&tab)
            .cloned()
            .unwrap_or_else(|| self.config.shared_columns())
    }

    pub fn has_own_columns(&self) -> bool {
        self.own_columns_tab().is_some()
    }

    fn own_columns_tab(&self) -> Option<LibraryTab> {
        self.current_view
            .tab()
            .filter(|tab| self.cache.own_columns.contains_key(tab))
    }

    pub fn change_columns(&mut self, change: impl FnOnce(&mut ColumnSetup)) {
        let mut setup = self.column_setup();
        change(&mut setup);
        if let Some(tab) = self.own_columns_tab() {
            self.store_own_columns(|repo| save_own_columns(repo, tab, &setup));
        } else {
            self.config.set_shared_columns(setup);
            self.save_config();
        }
    }

    pub fn set_own_columns(&mut self, own: bool) {
        let Some(tab) = self.current_view.tab() else {
            return;
        };
        if own {
            let setup = self.columns_of(tab);
            self.store_own_columns(|repo| save_own_columns(repo, tab, &setup));
        } else {
            self.store_own_columns(|repo| delete_own_columns(repo, tab));
        }
    }

    fn use_columns_everywhere(&mut self, tab: LibraryTab) {
        let setup = self.columns_of(tab);
        if self.store_own_columns(|repo| delete_all_own_columns(repo)) {
            self.config.set_shared_columns(setup);
            self.save_config();
        }
    }

    fn store_own_columns(
        &mut self,
        op: impl FnOnce(&SqliteRepository<'_>) -> Result<(), FicflowError>,
    ) -> bool {
        let result = op(&self.repo());
        if let Err(err) = &result {
            self.toasts
                .error(format!("Couldn't save the columns: {err}"));
        }
        self.cache.reload_own_columns(&self.connection);
        result.is_ok()
    }

    pub fn theme_choice(&self) -> ThemeChoice {
        self.config.theme
    }

    pub fn set_theme(&mut self, ctx: &egui::Context, choice: ThemeChoice) {
        self.config.theme = choice;
        config::set_theme(ctx, choice);
        self.save_config();
    }

    pub fn visible_ids(&self) -> Vec<u64> {
        library_view::visible_ids(
            &self.cache.fics,
            &self.cache.series,
            &self.current_view,
            &self.cache.shelf_members,
            &self.search_query,
            self.sort(),
            self.config.group_series,
        )
    }

    pub fn set_series_collapsed(&mut self, series_id: u64, collapsed: bool) {
        self.config.collapsed_series.retain(|id| *id != series_id);
        if collapsed {
            self.config.collapsed_series.push(series_id);
        }
        self.save_config();
    }

    pub fn set_series_hidden(&mut self, series_id: u64, hidden: bool) -> Result<(), FicflowError> {
        let repo = SqliteRepository::new(&self.connection);
        if let Err(err) = set_series_hidden(&repo, series_id, hidden) {
            self.toasts
                .error(format!("Couldn't update the series: {err}"));
            return Err(err);
        }
        self.cache.reload_fics(&self.connection);
        let row_disappeared = hidden
            && matches!(*self.selection.current(),
                Selection::Series(id)
                | Selection::Missing { series_id: id, .. }
                | Selection::Hidden { series_id: id, .. } if id == series_id);
        if row_disappeared {
            self.clear_selection();
        }
        Ok(())
    }

    pub fn library_rows(&self) -> Vec<RowKey> {
        library_rows::build_rows(&library_rows::RowInputs {
            fics: &self.cache.fics,
            series: &self.cache.series,
            view: &self.current_view,
            query: &self.search_query,
            sort: self.sort(),
            collapsed: &self.config.collapsed_series,
            group_series: self.config.group_series,
            shelf_members: &self.cache.shelf_members,
        })
        .iter()
        .map(|row| row.key(&self.cache.fics, &self.cache.series))
        .collect()
    }

    pub fn select_row(&mut self, key: RowKey) {
        self.selection.select_row(key);
        self.refresh_selection_shelf_ids();
    }

    pub fn set_group_series(&mut self, enabled: bool) {
        self.config.group_series = enabled;
        self.save_config();
    }

    pub fn collapsed_series(&self) -> &[u64] {
        &self.config.collapsed_series
    }

    pub fn refresh_series(&self, series_id: u64) {
        if let Some(series) = self.cache.series(series_id) {
            self.task_executor
                .enqueue_series_refresh(series_id, series.title.clone());
        }
    }

    pub fn add_series_parts(&self, mut work_ids: Vec<u64>) {
        match work_ids.len() {
            0 => {}
            1 => self
                .task_executor
                .enqueue_add(work_ids.remove(0).to_string()),
            _ => self
                .task_executor
                .enqueue_import(ImportSource::Ids(work_ids)),
        }
    }

    pub(super) fn selected_fic_ids(&self) -> Vec<u64> {
        match self.selection.current() {
            Selection::Series(id) => self
                .cache
                .series(*id)
                .map(|series| library_rows::series_fic_ids(series, &self.cache.fics))
                .unwrap_or_default(),
            _ => self.selection.ids_vec(),
        }
    }

    pub fn details_panel_visible(&self) -> bool {
        matches!(
            self.selection.current(),
            Selection::Single(_)
                | Selection::Series(_)
                | Selection::Missing { .. }
                | Selection::Hidden { .. }
        ) && self.current_view.shows_library()
    }

    pub fn has_running_tasks(&self) -> bool {
        self.task_executor.has_running()
    }

    pub fn confirm_quit_open(&self) -> bool {
        matches!(self.active_modal, ActiveModal::ConfirmQuit)
    }

    pub fn delete_fics_open(&self) -> bool {
        matches!(self.active_modal, ActiveModal::DeleteFics(_))
    }

    /// `Some(shelf_id)` when the "remove from shelf vs delete" chooser is
    /// the open modal.
    pub fn remove_or_delete_shelf(&self) -> Option<u64> {
        match self.active_modal {
            ActiveModal::RemoveOrDeleteFics { shelf_id, .. } => Some(shelf_id),
            _ => None,
        }
    }

    pub fn task_states(&self) -> Vec<crate::interfaces::gui::tasks::TaskState> {
        self.task_executor.snapshot()
    }

    pub fn subscriptions(&self) -> &[Subscription] {
        &self.cache.subscriptions
    }

    pub fn subscribe_to(
        &mut self,
        target: SubscriptionTarget,
        shelf_id: Option<u64>,
        restore_deleted: bool,
    ) {
        let title = match &target {
            SubscriptionTarget::Series { id } => self
                .cache
                .series
                .iter()
                .find(|s| s.id == *id)
                .map(|s| s.title.clone()),
            _ => None,
        };
        match subscribe(
            &self.repo(),
            &target,
            title.as_deref(),
            shelf_id,
            restore_deleted,
        ) {
            Ok(subscription) => {
                self.toasts
                    .success(format!("Subscribed to {}", subscription.label()));
                self.cache.reload_subscriptions(&self.connection);
                self.start_subscription_check(&subscription);
            }
            Err(err) => {
                self.toasts.error(err.to_string());
            }
        }
    }

    pub fn is_subscribed(&self, target: &SubscriptionTarget) -> bool {
        self.cache.subscriptions.iter().any(|s| &s.target == target)
    }

    pub fn check_subscription_now(&mut self, subscription_id: u64) {
        self.cache.reload_subscriptions(&self.connection);
        if let Some(subscription) = self
            .cache
            .subscriptions
            .iter()
            .find(|s| s.id == subscription_id)
            .cloned()
        {
            self.start_subscription_check(&subscription);
        }
    }

    pub fn unsubscribe(&mut self, subscription_id: u64) {
        if let Err(err) = delete_subscription(&self.repo(), subscription_id) {
            self.toasts.error(err.to_string());
        }
        self.cache.reload_subscriptions(&self.connection);
    }

    pub fn set_subscription_shelf(&mut self, subscription_id: u64, shelf_id: Option<u64>) {
        if let Err(err) = set_subscription_shelf(&self.repo(), subscription_id, shelf_id) {
            self.toasts
                .error(format!("Couldn't change the shelf: {err}"));
        }
        self.cache.reload_subscriptions(&self.connection);
    }

    fn start_subscription_check(&mut self, subscription: &Subscription) {
        if self.task_executor.is_checking_subscription(subscription.id) {
            return;
        }
        self.task_executor
            .enqueue_import(ImportSource::Subscription {
                id: subscription.id,
                label: subscription.label(),
                first: subscription.watermark.is_none(),
            });
        if let Err(err) = mark_subscription_checked(&self.repo(), subscription.id) {
            log::warn!("couldn't save the subscription check time: {err}");
        }
        self.cache.reload_subscriptions(&self.connection);
    }

    fn maybe_check_subscriptions(&mut self) {
        if !self.config.background_checks {
            return;
        }
        let now = Utc::now();
        let is_due = |s: &Subscription| {
            s.last_checked_at
                .is_none_or(|last| now - last >= SUBSCRIPTION_CHECK_EVERY)
        };
        if !self.cache.subscriptions.iter().any(is_due) {
            return;
        }
        self.cache.reload_subscriptions(&self.connection);
        let due: Vec<Subscription> = self
            .cache
            .subscriptions
            .iter()
            .filter(|s| is_due(s))
            .cloned()
            .collect();
        for subscription in &due {
            self.start_subscription_check(subscription);
        }
    }

    fn handle_subscriptions_outcome(&mut self, outcome: subscriptions_view::Outcome) {
        match outcome {
            subscriptions_view::Outcome::None => {}
            subscriptions_view::Outcome::New => {
                self.active_modal = ActiveModal::NewSubscription(NewSubscriptionState::default());
            }
            subscriptions_view::Outcome::CheckNow(id) => self.check_subscription_now(id),
            subscriptions_view::Outcome::Delete(id) => {
                self.active_modal = ActiveModal::DeleteSubscription(id);
            }
            subscriptions_view::Outcome::SetShelf {
                subscription_id,
                shelf_id,
            } => self.set_subscription_shelf(subscription_id, shelf_id),
        }
    }

    pub fn inbox_messages(&self) -> &[InboxMessage] {
        &self.cache.inbox
    }

    pub fn clear_inbox_open(&self) -> bool {
        matches!(self.active_modal, ActiveModal::ConfirmClearInbox)
    }

    pub fn failed_task_count(&self) -> usize {
        self.task_executor.failed_count()
    }

    // ---- Control surface ----
    // The `set_*` / `bulk_*` methods bypass widget glue (combo box,
    // DragValue, star widget). A test calling `set_status(id, Read)`
    // proves `update_reading_status` lands in the DB; it does not
    // prove the status combo emits `Read` for its "Read" entry.
    // Closing that gap needs an event-injection harness such as
    // egui_kittest.

    pub fn log_in_to_ao3(&mut self, ctx: &egui::Context, username: &str, password: &str) {
        self.ao3_account.username_input = username.to_string();
        self.ao3_account.password_input = password.to_string();
        self.ao3_account.log_in(ctx);
    }

    pub fn log_out_of_ao3(&mut self) {
        self.ao3_account.log_out();
    }

    pub fn clear_finished_tasks(&self) {
        self.task_executor.clear_completed();
    }

    pub fn set_desktop_notifications(&mut self, enabled: bool) {
        self.config.desktop_notifications = enabled;
        self.save_config();
    }

    fn notify_inbox(&self, messages: &[InboxMessage]) {
        if !self.config.desktop_notifications || self.window_focused {
            return;
        }
        let Some(notification) = inbox_notification(messages) else {
            return;
        };
        let requested = Arc::clone(&self.inbox_requested);
        let control = self.control();
        self.notifier.notify(
            notification,
            Box::new(move |token| {
                *requested.lock().unwrap_or_else(|e| e.into_inner()) = Some(token);
                control.send(Control::Show);
            }),
        );
    }

    fn open_inbox_if_requested(&mut self, ctx: &egui::Context) {
        let request = self
            .inbox_requested
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(token) = request {
            self.open_view(View::Inbox);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.pending_activation_token = token;
        }
    }

    pub fn check_for_updates_now(&self) {
        self.task_executor.check_all_now();
    }

    pub fn set_background_checks(&mut self, enabled: bool) {
        self.config.background_checks = enabled;
        self.task_executor.set_background_enabled(enabled);
        self.save_config();
    }

    pub fn set_epub_backups(&mut self, enabled: bool) {
        self.config.backup_epubs = enabled;
        self.task_executor.set_epub_backups(enabled);
        self.save_config();
    }

    pub fn epub_path(&self, fic_id: u64) -> Option<PathBuf> {
        self.epubs.has(fic_id).then(|| self.epubs.path(fic_id))
    }

    fn open_path(&mut self, path: &std::path::Path) {
        if let Err(err) = open::that_detached(path) {
            self.toasts
                .error(format!("Couldn't open {}: {err}", path.display()));
        }
    }

    pub fn set_marked_for_later_sync(&mut self, enabled: bool) {
        self.config.sync_marked_for_later = enabled;
        if enabled {
            self.config.marked_for_later_synced_at = None;
        }
        self.save_config();
    }

    fn maybe_sync_marked_for_later(&mut self) {
        if !self.config.sync_marked_for_later || self.task_executor.is_syncing() {
            return;
        }
        let Some(user) = self.ao3_account.username() else {
            return;
        };
        let now = Utc::now();
        let due = self
            .config
            .marked_for_later_synced_at
            .is_none_or(|last| now - last >= ChronoDuration::days(1));
        if !due {
            return;
        }
        self.task_executor.enqueue_sync(marked_for_later_list(user));
        self.config.marked_for_later_synced_at = Some(now);
        self.save_config();
    }

    pub fn submit_add_fic(&self, input: impl Into<String>) {
        self.task_executor.enqueue_add(input.into());
    }

    pub fn submit_import(&self, source: ImportSource) {
        self.task_executor.enqueue_import(source);
    }

    pub fn retry_task(&self, task_id: u64) {
        self.task_executor.retry(task_id);
    }

    pub fn confirm_import(&self, task_id: u64) {
        self.task_executor.confirm_import(task_id);
    }

    pub fn cancel_import(&self, task_id: u64) {
        self.task_executor.cancel_import(task_id);
    }

    pub fn only_new_from_now(&self, task_id: u64) {
        self.task_executor.only_new_from_now(task_id);
    }

    pub fn confirm_quit(&mut self) {
        self.quit_confirmed = true;
        self.active_modal = ActiveModal::None;
    }

    pub fn select_fic(&mut self, fic_id: u64) {
        self.selection.select_single(fic_id);
        self.refresh_selection_shelf_ids();
    }

    pub fn select_fics(&mut self, ids: &[u64]) {
        self.selection.select_many(ids);
        self.refresh_selection_shelf_ids();
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.cache.selection_shelf_ids.clear();
    }

    pub fn open_view(&mut self, view: View) {
        self.current_view = view;
        self.refresh_shelf_members();
        self.persist_current_view();
    }

    /// Saves `current_view` into `AppConfig` if it's a restorable
    /// (library-facing) view. Called from both `open_view` and the
    /// sidebar's direct `current_view` mutation (`paint_sidebar`).
    fn persist_current_view(&mut self) {
        if let Some(tab) = self.current_view.tab() {
            self.config.last_view = Some(tab);
            self.save_config();
        }
    }

    pub fn delete_inbox_message(&mut self, message_id: u64) -> Result<(), FicflowError> {
        let result = delete_inbox_message(&self.repo(), message_id);
        self.cache.reload_inbox(&self.connection);
        result
    }

    pub fn clear_inbox(&mut self) -> Result<(), FicflowError> {
        let result = clear_inbox(&self.repo());
        self.cache.reload_inbox(&self.connection);
        result
    }

    pub fn mark_inbox_message_read(&mut self, message_id: u64) -> Result<(), FicflowError> {
        let result = mark_message_read(&self.repo(), message_id);
        self.cache.reload_inbox(&self.connection);
        result
    }

    pub fn mark_all_inbox_read(&mut self) -> Result<(), FicflowError> {
        let result = mark_all_read(&self.repo());
        self.cache.reload_inbox(&self.connection);
        result
    }

    fn handle_inbox_outcome(&mut self, ctx: &egui::Context, outcome: inbox_view::Outcome) {
        let result = match outcome {
            inbox_view::Outcome::None => Ok(()),
            inbox_view::Outcome::Open { message_id, url } => {
                ctx.open_url(egui::OpenUrl::new_tab(url));
                self.mark_inbox_message_read(message_id)
            }
            inbox_view::Outcome::ShowInLibrary { message_id, fic_id } => {
                self.open_view(View::AllFics);
                self.select_fic(fic_id);
                self.mark_inbox_message_read(message_id)
            }
            inbox_view::Outcome::OpenEpub { message_id, fic_id } => {
                self.open_path(&self.epubs.path(fic_id));
                self.mark_inbox_message_read(message_id)
            }
            inbox_view::Outcome::AddToLibrary { message_id, fic_id } => {
                self.submit_add_fic(fic_id.to_string());
                self.mark_inbox_message_read(message_id)
            }
            inbox_view::Outcome::Delete(message_id) => self.delete_inbox_message(message_id),
            inbox_view::Outcome::MarkAllRead => self.mark_all_inbox_read(),
            inbox_view::Outcome::ClearAll => {
                self.active_modal = ActiveModal::ConfirmClearInbox;
                Ok(())
            }
        };
        if let Err(err) = result {
            self.toasts.error(err.to_string());
        }
    }

    pub fn refresh_selected(&self) {
        if let Selection::Single(id) = *self.selection.current()
            && let Some(fic) = self.cache.fic(id)
        {
            self.task_executor.enqueue_refresh(id, fic.title.clone());
        }
    }

    pub fn delete_selected(&mut self) {
        let ids = self.selected_fic_ids();
        if !ids.is_empty() {
            self.handle_bulk_delete(&ids);
        }
    }

    pub fn create_shelf(&mut self, name: impl AsRef<str>) -> Result<(), FicflowError> {
        self.shelf_op(
            "create shelf",
            |repo| create_shelf(repo, name.as_ref(), None),
            |shelf| format!("Created shelf \u{201C}{}\u{201D}", shelf.name),
        )
        .map(drop)
    }

    /// Creates a new auto-shelf (`shelf_id: None`) or updates an
    /// existing one's name + criteria (`shelf_id: Some`).
    pub fn upsert_auto_shelf(
        &mut self,
        shelf_id: Option<u64>,
        name: impl AsRef<str>,
        criteria: AutoShelfCriteria,
    ) -> Result<(), FicflowError> {
        let verb = if shelf_id.is_some() {
            "Updated"
        } else {
            "Created"
        };
        self.shelf_op(
            "save auto-shelf",
            |repo| {
                upsert_auto_shelf::upsert_auto_shelf(repo, shelf_id, name.as_ref(), None, criteria)
            },
            |shelf| format!("{} auto-shelf \u{201C}{}\u{201D}", verb, shelf.name),
        )?;
        self.refresh_shelf_members();
        Ok(())
    }

    pub fn delete_shelf(&mut self, shelf_id: u64) -> Result<(), FicflowError> {
        self.shelf_op(
            "delete shelf",
            |repo| delete_shelf::delete_shelf(repo, shelf_id),
            |()| "Shelf deleted".to_string(),
        )?;
        self.cache.reload_subscriptions(&self.connection);
        self.cache.reload_own_columns(&self.connection);
        if self.current_view == View::Shelf(shelf_id) {
            self.open_view(View::AllFics);
        } else {
            self.refresh_shelf_members();
        }
        Ok(())
    }

    pub fn move_shelf(
        &mut self,
        shelf_id: u64,
        new_parent: Option<u64>,
    ) -> Result<(), FicflowError> {
        self.shelf_op(
            "move shelf",
            |repo| move_shelf::move_shelf(repo, shelf_id, new_parent),
            |shelf| format!("Moved shelf \u{201C}{}\u{201D}", shelf.name),
        )?;
        self.refresh_shelf_members();
        Ok(())
    }

    pub fn toggle_pin_shelf(&mut self, shelf_id: u64) -> Result<(), FicflowError> {
        let pinned = self
            .cache
            .shelf(shelf_id)
            .ok_or(FicflowError::ShelfNotFound { shelf_id })?
            .pinned;
        self.shelf_op(
            "update shelf",
            |repo| {
                if pinned {
                    unpin_shelf(repo, shelf_id)
                } else {
                    pin_shelf(repo, shelf_id)
                }
            },
            |shelf| {
                let verb = if shelf.pinned { "Pinned" } else { "Unpinned" };
                format!("{} shelf \u{201C}{}\u{201D}", verb, shelf.name)
            },
        )
        .map(drop)
    }

    pub fn rename_shelf(
        &mut self,
        shelf_id: u64,
        new_name: impl AsRef<str>,
    ) -> Result<(), FicflowError> {
        self.shelf_op(
            "rename shelf",
            |repo| rename_shelf(repo, shelf_id, new_name.as_ref()),
            |shelf| format!("Renamed shelf to \u{201C}{}\u{201D}", shelf.name),
        )
        .map(drop)
    }

    fn shelf_op<T>(
        &mut self,
        action: &str,
        op: impl FnOnce(&SqliteRepository<'_>) -> Result<T, FicflowError>,
        success_message: impl FnOnce(&T) -> String,
    ) -> Result<T, FicflowError> {
        let result = op(&self.repo());
        match &result {
            Ok(value) => {
                self.toasts.success(success_message(value));
                self.cache.reload_shelves(&self.connection);
                self.refresh_shelf_counts();
            }
            Err(err) => {
                self.toasts.error(format!("Couldn't {}: {}", action, err));
            }
        }
        result
    }

    pub fn add_fic_to_shelf(&mut self, fic_id: u64, shelf_id: u64) -> Result<(), FicflowError> {
        self.mutate(|repo| add_to_shelf(repo, fic_id, shelf_id))
    }

    pub fn remove_fic_from_shelf(
        &mut self,
        fic_id: u64,
        shelf_id: u64,
    ) -> Result<(), FicflowError> {
        self.mutate(|repo| remove_from_shelf::remove_from_shelf(repo, fic_id, shelf_id))
    }

    /// Status changes can't affect shelf membership, so this skips the
    /// `mutate()` funnel that the other bulk ops use.
    pub fn bulk_set_status(&mut self, ids: &[u64], status: ReadingStatus) -> (usize, usize) {
        let mut errors = 0usize;
        let mut updated_fics: Vec<Fanfiction> = Vec::with_capacity(ids.len());
        let repo = self.repo();
        for id in ids {
            match update_status::update_reading_status(&repo, *id, status) {
                Ok(updated) => updated_fics.push(updated),
                Err(_) => errors += 1,
            }
        }
        self.cache.replace_fics(updated_fics);
        (ids.len() - errors, errors)
    }

    pub fn bulk_add_to_shelf(&mut self, ids: &[u64], shelf_id: u64) -> (usize, usize) {
        let errors = self.mutate(|repo| {
            ids.iter()
                .filter(|id| add_to_shelf(repo, **id, shelf_id).is_err())
                .count()
        });
        (ids.len() - errors, errors)
    }

    pub fn bulk_remove_from_shelf(&mut self, ids: &[u64], shelf_id: u64) -> (usize, usize) {
        let errors = self.mutate(|repo| {
            ids.iter()
                .filter(|id| remove_from_shelf::remove_from_shelf(repo, **id, shelf_id).is_err())
                .count()
        });
        (ids.len() - errors, errors)
    }

    fn is_normal_shelf(&self, shelf_id: u64) -> bool {
        self.cache
            .shelves
            .iter()
            .any(|s| s.id == shelf_id && matches!(s.kind, ShelfKind::Normal))
    }

    pub fn set_search(&mut self, query: impl Into<String>) {
        self.search_query = query.into();
    }

    pub fn set_status(&mut self, fic_id: u64, status: ReadingStatus) -> Result<(), FicflowError> {
        self.update_fic(|repo| update_status::update_reading_status(repo, fic_id, status))
    }

    pub fn set_last_chapter(&mut self, fic_id: u64, chapter: u32) -> Result<(), FicflowError> {
        self.update_fic(|repo| update_chapters::update_last_chapter_read(repo, fic_id, chapter))
    }

    pub fn set_read_count(&mut self, fic_id: u64, count: u32) -> Result<(), FicflowError> {
        self.update_fic(|repo| update_read_count::update_read_count(repo, fic_id, count))
    }

    pub fn set_user_rating(
        &mut self,
        fic_id: u64,
        rating: Option<UserRating>,
    ) -> Result<(), FicflowError> {
        self.update_fic(|repo| update_rating::update_user_rating(repo, fic_id, rating))
    }

    pub fn set_note(&mut self, fic_id: u64, note: Option<&str>) -> Result<(), FicflowError> {
        self.update_fic(|repo| update_note::update_personal_note(repo, fic_id, note))
    }

    fn update_fic(
        &mut self,
        op: impl FnOnce(&SqliteRepository<'_>) -> Result<Fanfiction, FicflowError>,
    ) -> Result<(), FicflowError> {
        let updated = op(&self.repo())?;
        self.cache.replace_fic(updated);
        Ok(())
    }

    fn save_config(&self) {
        if let Err(err) = self.config.save() {
            log::warn!("Failed to save config: {}", err);
        }
    }

    fn dispatch_details_outcome(&mut self, fic_id: u64, outcome: details_panel::Outcome) {
        use details_panel::Outcome;
        let (action, result) = match outcome {
            Outcome::None => return,
            Outcome::SetStatus(status) => ("update status", self.set_status(fic_id, status)),
            Outcome::SetLastChapter(n) => ("update chapter", self.set_last_chapter(fic_id, n)),
            Outcome::SetReadCount(n) => ("update read count", self.set_read_count(fic_id, n)),
            Outcome::SetUserRating(rating) => {
                ("update rating", self.set_user_rating(fic_id, rating))
            }
            Outcome::SetNote(value) => ("update note", self.set_note(fic_id, value.as_deref())),
            Outcome::AddToShelf(shelf_id) => {
                ("add to shelf", self.add_fic_to_shelf(fic_id, shelf_id))
            }
            Outcome::RemoveFromShelf(shelf_id) => (
                "remove from shelf",
                self.remove_fic_from_shelf(fic_id, shelf_id),
            ),
            Outcome::RequestDelete => return self.delete_selected(),
            Outcome::RequestRefresh => return self.refresh_selected(),
            Outcome::OpenEpub => return self.open_path(&self.epubs.path(fic_id)),
            Outcome::CreateAutoShelfFromTag(field, value) => {
                self.active_modal = ActiveModal::ShelfForm(ShelfFormState::prefilled(field, value));
                return;
            }
            Outcome::Subscribe(target) => return self.subscribe_to(target, None, false),
        };
        if let Err(err) = result {
            self.toasts.error(format!("Couldn't {}: {}", action, err));
        }
    }

    fn toast_bulk_result(&mut self, action: &str, succeeded: usize, failed: usize) {
        if failed == 0 {
            self.toasts
                .success(format!("{}: {} fanfictions", action, succeeded));
        } else if succeeded == 0 {
            self.toasts.error(format!("All {} updates failed", failed));
        } else {
            self.toasts
                .error(format!("{}/{} updates failed", failed, succeeded + failed));
        }
    }

    fn repo(&self) -> SqliteRepository<'_> {
        SqliteRepository::new(&self.connection)
    }

    /// Surfaces refresh failures as toasts; the op's own result is
    /// forwarded.
    fn mutate<R>(&mut self, op: impl FnOnce(&SqliteRepository<'_>) -> R) -> R {
        let (result, refresh_errors) = self.cache.mutate(
            &self.connection,
            &self.current_view,
            self.selection.current(),
            op,
        );
        for err in refresh_errors {
            self.toasts
                .error(format!("Couldn't refresh after change: {}", err));
        }
        result
    }

    fn refresh_shelf_members(&mut self) {
        if let Err(err) = self
            .cache
            .refresh_shelf_members(&self.connection, &self.current_view)
        {
            self.toasts
                .error(format!("Couldn't load shelf contents: {}", err));
        }
    }

    fn prune_selection_to_view(&mut self) {
        let changed = self.selection.prune_to_view(
            &self.cache.fics,
            &self.current_view,
            &self.cache.shelf_members,
        );
        // The post-render diff in `paint_central` captures `prev_selection`
        // *after* this prune, so it won't catch the change — refresh here.
        if changed {
            self.refresh_selection_shelf_ids();
        }
    }

    fn refresh_shelf_counts(&mut self) {
        self.cache.refresh_shelf_counts(&self.connection);
    }

    fn refresh_selection_shelf_ids(&mut self) {
        if let Err(err) = self
            .cache
            .refresh_selection_shelf_ids(&self.connection, self.selection.current())
        {
            self.toasts
                .error(format!("Couldn't load shelves for fic: {}", err));
        }
    }

    fn handle_bulk_delete(&mut self, ids: &[u64]) {
        let total = ids.len();
        let epubs = self.epubs.clone();
        self.clear_selection();
        let deleted: Vec<u64> = self.mutate(|repo| {
            ids.iter()
                .filter(|id| delete_fic::delete_fic(repo, &epubs, **id).is_ok())
                .copied()
                .collect()
        });
        let errors = total - deleted.len();
        self.cache.remove_fics(&deleted);
        if errors == 0 && total == 1 {
            self.toasts.success("Fanfiction deleted");
        } else if errors == 0 {
            self.toasts
                .success(format!("Deleted {} fanfictions", total));
        } else if total == 1 {
            self.toasts.error("Couldn't delete the fanfiction");
        } else {
            self.toasts
                .error(format!("{}/{} deletions failed", errors, total));
        }
    }
}
