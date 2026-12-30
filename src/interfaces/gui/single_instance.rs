use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::thread;

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericNamespaced, Listener, ListenerOptions, Name, Stream};

use super::background::{Control, ControlHandle};

const SHOW: &str = "show";

pub enum Instance {
    First(Option<Listener>),
    AlreadyRunning,
}

pub fn claim(library: &Path, show: bool) -> Instance {
    let Ok(name) = socket_name(library) else {
        return Instance::First(None);
    };
    if let Ok(mut stream) = Stream::connect(name.clone()) {
        if show && let Err(err) = writeln!(stream, "{SHOW}") {
            log::warn!("couldn't ask the running Ficflow to show itself: {err}");
        }
        return Instance::AlreadyRunning;
    }
    match ListenerOptions::new().name(name).create_sync() {
        Ok(listener) => Instance::First(Some(listener)),
        Err(err) => {
            log::warn!("couldn't listen for other Ficflow launches: {err}");
            Instance::First(None)
        }
    }
}

pub fn is_running(library: &Path) -> bool {
    socket_name(library).is_ok_and(|name| Stream::connect(name).is_ok())
}

pub fn forward_launches(listener: Listener, control: ControlHandle) {
    let spawned = thread::Builder::new()
        .name("ficflow-instance".into())
        .spawn(move || {
            for stream in listener.incoming().filter_map(Result::ok) {
                let mut line = String::new();
                if BufReader::new(stream).read_line(&mut line).is_ok() && line.trim() == SHOW {
                    control.send(Control::Show);
                }
            }
        });
    if let Err(err) = spawned {
        log::warn!("couldn't listen for other Ficflow launches: {err}");
    }
}

fn socket_name(library: &Path) -> std::io::Result<Name<'static>> {
    let mut hasher = DefaultHasher::new();
    library.hash(&mut hasher);
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default();
    format!("ficflow-{user}-{:x}", hasher.finish()).to_ns_name::<GenericNamespaced>()
}
