use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::config::AppConfig;
use super::single_instance;

pub const RESTARTED_FLAG: &str = "--restarted";
pub const READY: &str = "ready";

const TIME_TO_GET_READY: Duration = Duration::from_secs(10);
const TIME_TO_LET_GO: Duration = Duration::from_secs(10);

pub fn start_next(program: &Path) -> io::Result<()> {
    let mut next = Command::new(program)
        .arg(RESTARTED_FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let (stdin, stdout) = (next.stdin.take(), next.stdout.take());
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        if let Some(stdout) = stdout {
            let _ = BufReader::new(stdout).read_line(&mut line);
        }
        let _ = tx.send(line);
    });
    if rx
        .recv_timeout(TIME_TO_GET_READY)
        .is_ok_and(|line| line.trim() == READY)
    {
        // Left open so that it only closes, and lets the next Ficflow go on, when this one is gone.
        std::mem::forget(stdin);
        return Ok(());
    }
    let _ = next.kill();
    let _ = next.wait();
    Err(io::Error::other("the new Ficflow didn't answer"))
}

pub fn wait_for_previous() {
    let _ = writeln!(io::stdout(), "{READY}");
    let _ = io::copy(&mut io::stdin(), &mut io::sink());
    let Ok(library) = AppConfig::load().shared.resolved_db_path() else {
        return;
    };
    let deadline = Instant::now() + TIME_TO_LET_GO;
    while single_instance::is_running(&library) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
}
