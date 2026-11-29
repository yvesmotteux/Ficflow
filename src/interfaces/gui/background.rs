use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

pub const SUPPORTED: bool = cfg!(any(target_os = "linux", windows));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Show,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    Stay,
    OpenWindow,
    Quit,
}

#[derive(Clone)]
pub struct ControlHandle {
    tx: Sender<Control>,
    window: Arc<Mutex<Option<egui::Context>>>,
}

impl ControlHandle {
    pub(super) fn new(tx: Sender<Control>, window: Arc<Mutex<Option<egui::Context>>>) -> Self {
        Self { tx, window }
    }

    pub fn send(&self, control: Control) {
        let _ = self.tx.send(control);
        if let Some(ctx) = self
            .window
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            ctx.request_repaint();
        }
    }
}
