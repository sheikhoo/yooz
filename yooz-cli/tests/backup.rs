//! CLI backup and restore tests.

use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn yooz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_yooz"))
}

fn temp_root() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("yooz-backup-{nanos}"));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn write_config(root: &std::path::Path) -> PathBuf {
    let data = root.join("data");
    std::fs::create_dir_all(data.join("artifacts")).expect("artifacts");
    std::fs::write(data.join("artifacts").join("keep.txt"), b"artifact").expect("artifact");
    let config = root.join("yooz.toml");
    let contents = format!(
        r#"
[server]
name = "yooz-backup-test"
http_bind = "127.0.0.1:0"
management_bind = "127.0.0.1:0"

[storage]
data_dir = "{data}"
database = "{database}"
logs_dir = "{data}"
artifacts_dir = "{artifacts}"
staging_dir = "{staging}"
"#,
        data = data.display().to_string().replace('\\', "/"),
        database = data
            .join("yooz.db")
            .display()
            .to_string()
            .replace('\\', "/"),
        artifacts = data
            .join("artifacts")
            .display()
            .to_string()
            .replace('\\', "/"),
        staging = data
            .join("staging")
            .display()
            .to_string()
            .replace('\\', "/"),
    );
    std::fs::write(&config, contents).expect("config");
    config
}

#[test]
fn backup_and_restore_round_trip_preserves_identity_and_artifacts() {
    let root = temp_root();
    let config = write_config(&root);
    let created = yooz()
        .env("YOOZ_PASSWORD", "correct-horse-battery")
        .args([
            "user",
            "create",
            "--config",
            config.to_str().expect("config path"),
            "--username",
            "admin",
        ])
        .output()
        .expect("create user");
    assert!(
        created.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&created.stderr)
    );

    let backup_dir = root.join("backup");
    let backup = yooz()
        .args([
            "backup",
            "--config",
            config.to_str().expect("config path"),
            "--output",
            backup_dir.to_str().expect("backup path"),
        ])
        .output()
        .expect("backup");
    assert!(
        backup.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&backup.stderr)
    );
    assert!(backup_dir.join("manifest.json").is_file());
    assert!(backup_dir.join("yooz.db").is_file());
    assert!(backup_dir.join("artifacts").join("keep.txt").is_file());

    std::fs::write(
        root.join("data").join("artifacts").join("keep.txt"),
        b"changed",
    )
    .expect("mutate artifact");
    std::fs::remove_file(root.join("data").join("yooz.db")).expect("remove db");

    let restore = yooz()
        .args([
            "restore",
            "--config",
            config.to_str().expect("config path"),
            "--input",
            backup_dir.to_str().expect("backup path"),
        ])
        .output()
        .expect("restore");
    assert!(
        restore.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&restore.stderr)
    );
    let restored = std::fs::read(root.join("data").join("artifacts").join("keep.txt"))
        .expect("restored artifact");
    assert_eq!(restored, b"artifact");
    assert!(root.join("data").join("yooz.db").is_file());
}

#[test]
fn backup_rejects_existing_output_directory() {
    let root = temp_root();
    let config = write_config(&root);
    let backup_dir = root.join("backup");
    std::fs::create_dir_all(&backup_dir).expect("existing backup");
    let backup = yooz()
        .args([
            "backup",
            "--config",
            config.to_str().expect("config path"),
            "--output",
            backup_dir.to_str().expect("backup path"),
        ])
        .output()
        .expect("backup");
    assert!(!backup.status.success());
}
