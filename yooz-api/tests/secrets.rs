//! Secret storage, migration, and redaction tests.

use std::collections::BTreeMap;
use std::path::PathBuf;

use yooz_api::Store;
use yooz_core::ApplicationConfig;

fn temp_db() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "yooz-secrets-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("dir");
    dir.join("yooz.db")
}

fn keyring(hex_byte: &str) -> yooz_api::SecretKeyring {
    yooz_api::SecretKeyring::from_hex(&hex_byte.repeat(32), None).expect("key")
}

fn sample_config(env: BTreeMap<String, String>) -> ApplicationConfig {
    ApplicationConfig {
        id: "sample".to_owned(),
        name: Some("Sample".to_owned()),
        artifact_type: "EXECUTABLE_JAR".to_owned(),
        jar: "app.jar".to_owned(),
        context_path: "/".to_owned(),
        backend_address: None,
        java_home: None,
        jvm_args: Vec::new(),
        args: Vec::new(),
        working_directory: None,
        env,
        auto_start: false,
        startup_timeout_seconds: 30,
        shutdown_timeout_seconds: 5,
        health: Default::default(),
        restart: Default::default(),
    }
}

#[test]
fn encrypted_env_is_not_plaintext_in_sqlite_and_round_trips() {
    let path = temp_db();
    let secrets = keyring("11");
    let store = Store::open_with_secrets(&path, secrets.clone()).expect("open");
    let env = BTreeMap::from([("TOKEN".to_owned(), "super-secret-value".to_owned())]);
    store
        .create_application(&sample_config(env.clone()), None, None)
        .expect("create");
    drop(store);

    let raw = rusqlite::Connection::open(&path).expect("sqlite");
    let stored: String = raw
        .query_row(
            "SELECT env_json FROM applications WHERE id = 'sample'",
            [],
            |row| row.get(0),
        )
        .expect("env");
    assert!(stored.starts_with("yooz$v1$"), "{stored}");
    assert!(!stored.contains("super-secret-value"), "{stored}");

    let reopened = Store::open_with_secrets(&path, secrets).expect("reopen");
    let loaded = reopened
        .get_application("sample")
        .expect("get")
        .expect("present");
    assert_eq!(loaded.config.env, env);
}

#[test]
fn missing_key_fails_closed_for_stored_secrets() {
    let path = temp_db();
    let secrets = keyring("22");
    let store = Store::open_with_secrets(&path, secrets).expect("open");
    store
        .create_application(
            &sample_config(BTreeMap::from([(
                "TOKEN".to_owned(),
                "super-secret-value".to_owned(),
            )])),
            None,
            None,
        )
        .expect("create");
    drop(store);

    let error = match Store::open_with_secrets(&path, yooz_api::SecretKeyring::none()) {
        Ok(_) => panic!("missing key"),
        Err(error) => error,
    };
    let message = error.to_string();
    assert!(
        message.contains("could not be decrypted") || message.contains("require"),
        "{message}"
    );
    assert!(!message.contains("super-secret-value"), "{message}");
}

#[test]
fn plaintext_rows_are_encrypted_when_a_key_is_present() {
    let path = temp_db();
    {
        let store = Store::open_with_secrets(&path, yooz_api::SecretKeyring::none()).expect("open");
        drop(store);
        let raw = rusqlite::Connection::open(&path).expect("sqlite");
        raw.execute(
            "INSERT INTO applications (
                id, name, artifact_type, version, status, java_home, jvm_args, application_args,
                working_directory, env_json, jar_path, backend_address, health_json, restart_json,
                auto_start, startup_timeout_seconds, shutdown_timeout_seconds, deployment_id,
                created_at, updated_at, revision, context_path
            ) VALUES (
                'legacy', 'Legacy', 'EXECUTABLE_JAR', NULL, 'REGISTERED', NULL, '[]', '[]',
                NULL, '{\"TOKEN\":\"legacy-secret\"}', 'app.jar', NULL, '{}', '{}',
                0, 30, 5, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1, '/'
            )",
            [],
        )
        .expect("insert legacy");
    }
    let secrets = keyring("33");
    let store = Store::open_with_secrets(&path, secrets).expect("migrate");
    let loaded = store
        .get_application("legacy")
        .expect("get")
        .expect("present");
    assert_eq!(
        loaded.config.env.get("TOKEN").map(String::as_str),
        Some("legacy-secret")
    );
    let raw = rusqlite::Connection::open(&path).expect("sqlite");
    let stored: String = raw
        .query_row(
            "SELECT env_json FROM applications WHERE id = 'legacy'",
            [],
            |row| row.get(0),
        )
        .expect("env");
    assert!(stored.starts_with("yooz$v1$"), "{stored}");
    assert!(!stored.contains("legacy-secret"), "{stored}");
}

#[test]
fn rotation_reencrypts_with_the_current_key() {
    let path = temp_db();
    let old = keyring("44");
    let store = Store::open_with_secrets(&path, old).expect("open");
    store
        .create_application(
            &sample_config(BTreeMap::from([(
                "TOKEN".to_owned(),
                "rotate-secret".to_owned(),
            )])),
            None,
            None,
        )
        .expect("create");
    drop(store);

    let rotated = yooz_api::SecretKeyring::from_hex(&"55".repeat(32), Some(&"44".repeat(32)))
        .expect("rotate");
    let store = Store::open_with_secrets(&path, rotated.clone()).expect("reopen");
    let loaded = store
        .get_application("sample")
        .expect("get")
        .expect("present");
    assert_eq!(
        loaded.config.env.get("TOKEN").map(String::as_str),
        Some("rotate-secret")
    );
    drop(store);

    let raw = rusqlite::Connection::open(&path).expect("sqlite");
    let stored: String = raw
        .query_row(
            "SELECT env_json FROM applications WHERE id = 'sample'",
            [],
            |row| row.get(0),
        )
        .expect("env");
    assert!(!stored.contains("rotate-secret"), "{stored}");
    let reopened = Store::open_with_secrets(&path, keyring("55")).expect("current only");
    let loaded = reopened
        .get_application("sample")
        .expect("get")
        .expect("present");
    assert_eq!(
        loaded.config.env.get("TOKEN").map(String::as_str),
        Some("rotate-secret")
    );
}

#[test]
fn backup_copies_ciphertext_without_plaintext() {
    let path = temp_db();
    let secrets = keyring("66");
    let store = Store::open_with_secrets(&path, secrets).expect("open");
    store
        .create_application(
            &sample_config(BTreeMap::from([(
                "TOKEN".to_owned(),
                "backup-secret".to_owned(),
            )])),
            None,
            None,
        )
        .expect("create");
    let backup = path.with_extension("backup.db");
    store.backup_to(&backup).expect("backup");
    let raw = rusqlite::Connection::open(&backup).expect("sqlite");
    let stored: String = raw
        .query_row(
            "SELECT env_json FROM applications WHERE id = 'sample'",
            [],
            |row| row.get(0),
        )
        .expect("env");
    assert!(stored.starts_with("yooz$v1$"), "{stored}");
    assert!(!stored.contains("backup-secret"), "{stored}");
}
