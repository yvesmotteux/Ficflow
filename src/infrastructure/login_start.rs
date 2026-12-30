use std::io;
use std::path::PathBuf;

pub const BACKGROUND_FLAG: &str = "--background";

pub fn this_program() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
}

#[derive(Clone, Debug)]
pub struct LoginStart {
    #[cfg(not(windows))]
    entry: PathBuf,
    program: PathBuf,
}

impl LoginStart {
    pub fn for_this_user() -> Option<Self> {
        let program = this_program()?;
        #[cfg(not(windows))]
        {
            let entry = dirs_next::config_dir()?.join("autostart/ficflow.desktop");
            Some(Self { entry, program })
        }
        #[cfg(windows)]
        Some(Self { program })
    }

    #[cfg(not(windows))]
    pub fn new(entry: PathBuf, program: PathBuf) -> Self {
        Self { entry, program }
    }

    #[cfg(not(windows))]
    pub fn is_enabled(&self) -> bool {
        self.entry.exists()
    }

    #[cfg(not(windows))]
    pub fn enable(&self) -> io::Result<()> {
        if let Some(dir) = self.entry.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(
            &self.entry,
            format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Name=Ficflow\n\
                 Comment=Keeps your AO3 library up to date\n\
                 Exec={} {BACKGROUND_FLAG}\n\
                 Icon=ficflow\n\
                 Terminal=false\n\
                 X-GNOME-Autostart-enabled=true\n",
                quote_exec(&self.program.to_string_lossy())
            ),
        )
    }

    #[cfg(not(windows))]
    pub fn disable(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.entry) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    #[cfg(windows)]
    pub fn is_enabled(&self) -> bool {
        run_key()
            .and_then(|key| key.get_value::<String, _>(RUN_VALUE))
            .is_ok()
    }

    #[cfg(windows)]
    pub fn enable(&self) -> io::Result<()> {
        let command = format!("\"{}\" {BACKGROUND_FLAG}", self.program.display());
        run_key()?.set_value(RUN_VALUE, &command)
    }

    #[cfg(windows)]
    pub fn disable(&self) -> io::Result<()> {
        match run_key()?.delete_value(RUN_VALUE) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

#[cfg(not(windows))]
fn quote_exec(program: &str) -> String {
    let mut quoted = String::from("\"");
    for c in program.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        if c == '%' {
            quoted.push('%');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

#[cfg(windows)]
const RUN_VALUE: &str = "Ficflow";

#[cfg(windows)]
fn run_key() -> io::Result<winreg::RegKey> {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map(|(key, _)| key)
}
