//! Integration tests for the YOOZ CLI.

use std::process::Command;

fn yooz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_yooz"))
}

#[test]
fn version_flag_prints_package_version() {
    let output = yooz()
        .arg("--version")
        .output()
        .expect("failed to run yooz --version");

    assert!(output.status.success(), "status: {}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), format!("yooz {}", env!("CARGO_PKG_VERSION")));
}

#[test]
fn short_version_flag_matches_long_flag() {
    let long = yooz()
        .arg("--version")
        .output()
        .expect("failed to run yooz --version");
    let short = yooz().arg("-V").output().expect("failed to run yooz -V");

    assert!(long.status.success());
    assert!(short.status.success());
    assert_eq!(long.stdout, short.stdout);
}

#[test]
fn unknown_flag_exits_with_error() {
    let output = yooz()
        .arg("--serve")
        .output()
        .expect("failed to run yooz --serve");

    assert!(!output.status.success());
}

#[test]
fn java_detect_reports_runtime() {
    let output = yooz()
        .args(["java", "detect", "--config", "definitely-missing-yooz.toml"])
        .output()
        .expect("failed to run yooz java detect");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("major_version="), "stdout: {stdout}");
}

#[test]
fn run_rejects_missing_config_file() {
    let output = yooz()
        .args(["run", "--config", "definitely-missing-yooz.toml"])
        .output()
        .expect("failed to run yooz run");

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("failed to read configuration file"),
        "stderr: {stderr}"
    );
}
