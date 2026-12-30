//! Headless test harness for `FicflowApp`. Owns:
//!  - an `egui::Context` it ticks with empty `RawInput` (no real window)
//!  - the app under test (built via `FicflowApp::with_config`)
//!  - a `Connection` to the same temp DB the app uses, so test code can
//!    seed fixtures and assert against rows directly
//!  - the `TempDir` keeping the DB file alive for the lifetime of the
//!    harness (drops it at end-of-test, removing the file)
//!
//! Tests interact with the harness through three knobs:
//!  - `step()` / `step_n(N)` — advance the egui frame loop, no input
//!  - `wait_for_tasks(max_frames)` — poll until background fetches finish
//!  - `app` (public field) — direct access to FicflowApp for state
//!    inspection and for triggering UI flows by mutating modal state
//!    (e.g. open the Add-Fic modal then submit), since plain egui
//!    doesn't give us a clean event-injection API the way kittest does

#![allow(dead_code)] // Suppress warnings for harness helpers used by future test files

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::Connection;
use tempfile::TempDir;

use ficflow::application::background_refresh::RefreshSchedule;
use ficflow::error::FicflowError;
use ficflow::infrastructure::external::ao3::session::{Ao3Session, SessionStore};
use ficflow::infrastructure::login_start::LoginStart;
use ficflow::interfaces::gui::desktop_notifications::ClickHandler;
use ficflow::interfaces::gui::{DesktopNotification, DesktopNotifier, FicflowApp, FicflowConfig};

use crate::common::fixtures;

/// `AppConfig` reads `XDG_CONFIG_HOME` (via `dirs_next`, Linux-only — this
/// suite only runs on Linux, see `.github/workflows/test.yml`) to find
/// `config.toml`; overriding it per-harness keeps tests off the developer's
/// real `~/.config/ficflow/config.toml`. It's process-global state, so this
/// lock serializes every `GuiHarness` for the harness's whole lifetime
/// (held via the guard below) instead of gating just the `set_var` call.
static CONFIG_ENV_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub struct MemorySessionStore(Mutex<Option<Ao3Session>>);

impl MemorySessionStore {
    pub fn set(&self, session: Option<Ao3Session>) {
        *self.0.lock().unwrap() = session;
    }
}

impl SessionStore for MemorySessionStore {
    fn load(&self) -> Option<Ao3Session> {
        self.0.lock().unwrap().clone()
    }

    fn save(&self, session: &Ao3Session) -> Result<(), FicflowError> {
        self.set(Some(session.clone()));
        Ok(())
    }

    fn clear(&self) -> Result<(), FicflowError> {
        self.set(None);
        Ok(())
    }
}

#[derive(Default)]
pub struct RecordingNotifier(Mutex<Vec<(DesktopNotification, Option<ClickHandler>)>>);

impl RecordingNotifier {
    pub fn sent(&self) -> Vec<DesktopNotification> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|(n, _)| n.clone())
            .collect()
    }

    pub fn click(&self, index: usize) {
        let on_click = self.0.lock().unwrap()[index].1.take();
        on_click.expect("notification already clicked")(None);
    }
}

impl DesktopNotifier for RecordingNotifier {
    fn notify(&self, notification: DesktopNotification, on_click: ClickHandler) {
        self.0.lock().unwrap().push((notification, Some(on_click)));
    }
}

pub const TEST_PROGRAM: &str = "/opt/My Apps/Ficflow.AppImage";

fn epub_dir(dir: &std::path::Path) -> PathBuf {
    dir.join("app-data/epubs")
}

fn login_entry(dir: &std::path::Path) -> PathBuf {
    dir.join("autostart/ficflow.desktop")
}

fn program(dir: &std::path::Path) -> PathBuf {
    dir.join("program/ficflow")
}

fn test_login_start(dir: &std::path::Path) -> LoginStart {
    LoginStart::new(login_entry(dir), TEST_PROGRAM.into())
}

pub struct GuiHarness {
    pub app: FicflowApp,
    pub ctx: egui::Context,
    /// Independent connection to the same SQLite file the GUI uses.
    /// Lets tests seed fixtures and assert against the underlying DB.
    pub conn: Connection,
    pub db_path: PathBuf,
    pub session_store: Arc<MemorySessionStore>,
    pub notifier: Arc<RecordingNotifier>,
    background_refresh: Option<RefreshSchedule>,
    /// Held so the temp file doesn't get unlinked until the harness drops.
    _temp_dir: TempDir,
    /// Keeps `XDG_CONFIG_HOME` pinned to this harness's scratch dir for as
    /// long as the harness lives — released (and the lock freed for the
    /// next test) on drop.
    _config_env_guard: MutexGuard<'static, ()>,
}

impl GuiHarness {
    /// Builds a harness wired to a fresh temp DB and the supplied AO3
    /// base URLs (typically a single `httpmock` server URL). The mock
    /// must already be set up before calling — the worker thread starts
    /// inside `with_config` and may begin issuing requests immediately.
    pub fn new(ao3_urls: Vec<String>) -> Self {
        let (conn, db_path, _temp_dir) = fixtures::given_test_database();
        Self::with_db(ao3_urls, conn, db_path, _temp_dir)
    }

    /// Variant that takes a pre-seeded connection + path. Useful when
    /// the test wants to insert fixtures *before* the GUI boots so the
    /// initial `load_fics` already sees them.
    pub fn with_db(
        ao3_urls: Vec<String>,
        conn: Connection,
        db_path: PathBuf,
        temp_dir: TempDir,
    ) -> Self {
        Self::build(
            ao3_urls,
            "http://127.0.0.1:1".into(),
            conn,
            db_path,
            temp_dir,
            None,
        )
    }

    pub fn with_background_refresh(
        ao3_urls: Vec<String>,
        conn: Connection,
        db_path: PathBuf,
        temp_dir: TempDir,
        schedule: RefreshSchedule,
    ) -> Self {
        Self::build(
            ao3_urls,
            "http://127.0.0.1:1".into(),
            conn,
            db_path,
            temp_dir,
            Some(schedule),
        )
    }

    pub fn with_latest_release_url(latest_release_url: String) -> Self {
        let (conn, db_path, temp_dir) = fixtures::given_test_database();
        Self::build(
            vec!["http://127.0.0.1:1".into()],
            latest_release_url,
            conn,
            db_path,
            temp_dir,
            None,
        )
    }

    fn build(
        ao3_urls: Vec<String>,
        latest_release_url: String,
        conn: Connection,
        db_path: PathBuf,
        temp_dir: TempDir,
        background_refresh: Option<RefreshSchedule>,
    ) -> Self {
        // A poisoned lock (previous test panicked while holding it) is
        // still safe to reuse here — we're about to overwrite the env var
        // ourselves regardless of what state it was left in.
        let config_env_guard = CONFIG_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // SAFETY: serialized by `CONFIG_ENV_LOCK`, held for this harness's
        // whole lifetime, so no other thread reads/writes the env at the
        // same time.
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", temp_dir.path());
        }

        let ctx = egui::Context::default();
        let session_store = Arc::new(MemorySessionStore::default());
        let notifier = Arc::new(RecordingNotifier::default());
        let config = FicflowConfig {
            db_path: Some(db_path.clone()),
            epub_dir: Some(epub_dir(temp_dir.path())),
            session_store: session_store.clone(),
            session_site: ao3_urls[0].clone(),
            ao3_urls,
            // Fail-fast: tests should never sit through the production
            // 2- or 3-cycle retry storm.
            max_retry_cycles: 1,
            latest_release_url,
            background_refresh,
            notifier: notifier.clone(),
            request_gap: Duration::ZERO,
            system_tray: false,
            login_start: Some(test_login_start(temp_dir.path())),
            program: Some(program(temp_dir.path())),
        };
        let app = FicflowApp::with_config(&ctx, config)
            .expect("FicflowApp::with_config failed in test harness");
        Self {
            app,
            ctx,
            conn,
            db_path,
            session_store,
            notifier,
            background_refresh,
            _temp_dir: temp_dir,
            _config_env_guard: config_env_guard,
        }
    }

    /// Rebuilds `self.app` against the same DB and config file, simulating
    /// an app restart. `self.conn`, `self.ctx`, and the `XDG_CONFIG_HOME`
    /// override are unaffected.
    pub fn restart(&mut self, ao3_urls: Vec<String>) {
        let config = FicflowConfig {
            db_path: Some(self.db_path.clone()),
            epub_dir: Some(epub_dir(self._temp_dir.path())),
            session_store: self.session_store.clone(),
            session_site: ao3_urls[0].clone(),
            ao3_urls,
            max_retry_cycles: 1,
            latest_release_url: "http://127.0.0.1:1".into(),
            background_refresh: self.background_refresh,
            notifier: self.notifier.clone(),
            request_gap: Duration::ZERO,
            system_tray: false,
            login_start: Some(test_login_start(self._temp_dir.path())),
            program: Some(program(self._temp_dir.path())),
        };
        self.app = FicflowApp::with_config(&self.ctx, config)
            .expect("FicflowApp::with_config failed on restart");
    }

    pub fn epub_dir(&self) -> PathBuf {
        epub_dir(self._temp_dir.path())
    }

    pub fn program(&self) -> PathBuf {
        program(self._temp_dir.path())
    }

    pub fn login_entry(&self) -> PathBuf {
        login_entry(self._temp_dir.path())
    }

    /// Run one frame with no input. Discards `FullOutput`.
    pub fn step(&mut self) {
        // The window chrome rasterises its SVG atlas to a 4096x5462
        // texture; egui's `RawInput::default().max_texture_side` is
        // 2048, which would panic the upload. Production gets a much
        // larger limit from the wgpu adapter; mirror that in tests.
        let raw_input = egui::RawInput {
            max_texture_side: Some(8192),
            ..Default::default()
        };
        let _ = self.run(raw_input);
    }

    pub fn step_output(&mut self) -> egui::FullOutput {
        self.run(egui::RawInput {
            max_texture_side: Some(8192),
            ..Default::default()
        })
    }

    pub fn step_with_input(&mut self, mut raw_input: egui::RawInput) -> egui::FullOutput {
        raw_input.max_texture_side = Some(8192);
        self.run(raw_input)
    }

    pub fn step_with_close_request(&mut self) -> egui::FullOutput {
        let mut raw_input = egui::RawInput {
            max_texture_side: Some(8192),
            ..Default::default()
        };
        raw_input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        self.run(raw_input)
    }

    fn run(&mut self, raw_input: egui::RawInput) -> egui::FullOutput {
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(raw_input, |ui| {
            app.render(ui);
        });
        out.textures_delta.clear();
        out
    }

    /// Run one frame with a single key press injected, so shortcut
    /// handlers (`handle_shortcuts`) see `key_pressed(key)` this frame.
    pub fn step_with_key(&mut self, key: egui::Key) {
        let mut raw_input = egui::RawInput {
            max_texture_side: Some(8192),
            ..Default::default()
        };
        raw_input.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        });
        let _ = self.run(raw_input);
    }

    pub fn find_text(&mut self, text: &str) -> Option<egui::Pos2> {
        fn find(shape: &egui::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.visual_bounding_rect().center())
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        let output = self.step_output();
        output.shapes.iter().find_map(|s| find(&s.shape, text))
    }

    pub fn click_text(&mut self, text: &str, button: egui::PointerButton) -> Vec<String> {
        let texts = self.step_until_settled();
        let pos = texts
            .iter()
            .rev()
            .find(|(shown, _)| shown == text)
            .unwrap_or_else(|| panic!("{text:?} is not on screen: {texts:?}"))
            .1
            .center();
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        for event in [egui::Event::PointerMoved(pos), press(true), press(false)] {
            let _ = self.run(egui::RawInput {
                max_texture_side: Some(8192),
                events: vec![event],
                ..Default::default()
            });
        }
        self.settled_texts()
    }

    pub fn type_text(&mut self, text: &str) -> Vec<String> {
        self.step_with_input(egui::RawInput {
            events: vec![egui::Event::Text(text.to_string())],
            ..Default::default()
        });
        self.settled_texts()
    }

    pub fn press_key(&mut self, key: egui::Key) -> Vec<String> {
        self.step_with_key(key);
        self.settled_texts()
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.step_with_input(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..Default::default()
        });
    }

    fn settled_texts(&mut self) -> Vec<String> {
        self.step_until_settled()
            .into_iter()
            .map(|(shown, _)| shown)
            .collect()
    }

    pub fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        self.step_until_settled();
        for event in [
            egui::Event::PointerMoved(from),
            press(from, true),
            egui::Event::PointerMoved(from.lerp(to, 0.5)),
            egui::Event::PointerMoved(to),
            press(to, false),
        ] {
            let _ = self.run(egui::RawInput {
                max_texture_side: Some(8192),
                events: vec![event],
                ..Default::default()
            });
        }
        self.step_until_settled();
    }

    fn step_until_settled(&mut self) -> Vec<(String, egui::Rect)> {
        const MAX_FRAMES: usize = 60;
        let mut texts = Vec::new();
        for _ in 0..MAX_FRAMES {
            let out = self.step_output();
            texts.clear();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, clipped.clip_rect, &mut texts);
            }
            let root = &out.viewport_output[&egui::ViewportId::ROOT];
            if !root.repaint_delay.is_zero() {
                break;
            }
        }
        texts
    }

    pub fn step_n(&mut self, n: usize) {
        for _ in 0..n {
            self.step();
        }
    }

    /// Tick frames until the worker thread reports no in-flight tasks
    /// or `max_frames` is exhausted. Returns whether we observed idle
    /// (false ⇒ test should panic / fail with timeout).
    ///
    /// Sleeps briefly between frames so the worker thread (which the
    /// GUI just woke up via `enqueue_*`) has a chance to make progress
    /// — without the sleep we'd burn through `max_frames` before the
    /// worker even picks up the channel message.
    pub fn wait_for_tasks(&mut self, max_frames: usize) -> bool {
        for _ in 0..max_frames {
            if !self.app.has_running_tasks() {
                // One more tick to drain `recent_completions` /
                // `recent_refreshes` queues into the GUI state.
                self.step();
                return true;
            }
            self.step();
            std::thread::sleep(Duration::from_millis(15));
        }
        false
    }
}

fn collect_texts(shape: &egui::Shape, clip: egui::Rect, texts: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_texts(shape, clip, texts);
            }
        }
        egui::Shape::Text(text) => {
            let rect = text.visual_bounding_rect();
            if clip.contains(rect.center()) {
                texts.push((text.galley.text().to_string(), rect));
            }
        }
        _ => {}
    }
}
