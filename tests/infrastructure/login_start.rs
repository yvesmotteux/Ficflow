use std::path::PathBuf;

use ficflow::infrastructure::login_start::LoginStart;
use tempfile::TempDir;

fn given_login_start(program: &str) -> (LoginStart, PathBuf, TempDir) {
    let dir = TempDir::new().unwrap();
    let entry = dir.path().join("autostart/ficflow.desktop");
    (LoginStart::new(entry.clone(), program.into()), entry, dir)
}

#[test]
fn the_login_entry_starts_ficflow_in_the_background() {
    let (login_start, entry, _dir) = given_login_start("/usr/bin/ficflow");

    login_start.enable().unwrap();

    assert!(login_start.is_enabled());
    let content = std::fs::read_to_string(entry).unwrap();
    assert!(content.starts_with("[Desktop Entry]\n"));
    assert!(content.contains("Exec=\"/usr/bin/ficflow\" --background\n"));
    assert!(content.contains("Name=Ficflow\n"));
}

#[test]
fn unusual_characters_in_the_program_path_are_escaped() {
    let (login_start, entry, _dir) = given_login_start("/home/me/$apps/100% \"fics\"/ficflow");

    login_start.enable().unwrap();

    let content = std::fs::read_to_string(entry).unwrap();
    assert!(content.contains(r#"Exec="/home/me/\$apps/100%% \"fics\"/ficflow" --background"#));
}

#[test]
fn turning_off_a_login_entry_that_does_not_exist_is_fine() {
    let (login_start, entry, _dir) = given_login_start("/usr/bin/ficflow");

    login_start.disable().unwrap();

    assert!(!login_start.is_enabled());
    assert!(!entry.exists());
}
