//! CLI tests for management command wiring.

use std::process::Command;

fn yooz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_yooz"))
}

#[test]
fn help_lists_management_commands() {
    let output = yooz().arg("--help").output().expect("help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("login"), "{stdout}");
    assert!(stdout.contains("apps"), "{stdout}");
    assert!(stdout.contains("deploy"), "{stdout}");
}

#[test]
fn apps_list_requires_token() {
    let output = yooz()
        .args(["apps", "list"])
        .env_remove("YOOZ_TOKEN")
        .output()
        .expect("apps list");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("YOOZ_TOKEN"), "{stderr}");
}

#[test]
fn login_requires_password_environment() {
    let output = yooz()
        .args(["login", "--username", "admin"])
        .env_remove("YOOZ_PASSWORD")
        .output()
        .expect("login");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("YOOZ_PASSWORD"), "{stderr}");
}
