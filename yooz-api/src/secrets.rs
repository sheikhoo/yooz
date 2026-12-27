//! Authenticated encryption for application environment values at rest.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use rand::Rng;
use sha2::{Digest, Sha256};

use crate::error::ApiError;

const PREFIX: &str = "yooz$v1$";
const NONCE_LEN: usize = 12;

/// Loaded data-encryption keys. The current key encrypts; previous keys
/// decrypt during rotation.
#[derive(Clone)]
pub struct SecretKeyring {
    current: Option<SecretKey>,
    previous: Option<SecretKey>,
}

#[derive(Clone)]
struct SecretKey {
    id: String,
    bytes: [u8; 32],
}

impl SecretKeyring {
    /// Load keys from the environment and an optional configured key file.
    pub fn load(
        configured_key_file: Option<&str>,
        data_dir: Option<&str>,
    ) -> Result<Self, ApiError> {
        let current = load_current_key(configured_key_file, data_dir)?;
        let previous = match env::var("YOOZ_SECRETS_PREVIOUS_KEY") {
            Ok(value) if !value.trim().is_empty() => Some(parse_key_material(value.trim())?),
            _ => None,
        };
        Ok(Self { current, previous })
    }

    /// Empty keyring used when no key is configured.
    pub fn none() -> Self {
        Self {
            current: None,
            previous: None,
        }
    }

    /// Build a keyring from a 64-character hex key. Used by tests and rotation.
    pub fn from_hex(current: &str, previous: Option<&str>) -> Result<Self, ApiError> {
        Ok(Self {
            current: Some(parse_key_material(current)?),
            previous: previous.map(parse_key_material).transpose()?,
        })
    }

    /// Return whether a current encryption key is available.
    pub fn has_key(&self) -> bool {
        self.current.is_some()
    }

    /// Encrypt an environment map. Empty maps may stay `{}` when no key is set.
    pub fn seal_env(&self, env: &BTreeMap<String, String>) -> Result<String, ApiError> {
        if env.is_empty() && self.current.is_none() {
            return Ok("{}".to_owned());
        }
        let key = self.current.as_ref().ok_or_else(|| {
            secrets_error(
                "application environment values require YOOZ_SECRETS_KEY or storage.secrets_key_file",
            )
        })?;
        let plaintext =
            serde_json::to_vec(env).map_err(|error| ApiError::Internal(error.to_string()))?;
        encrypt(key, &plaintext)
    }

    /// Decrypt a stored environment payload. Never falls back to a guessed key.
    pub fn open_env(&self, stored: &str) -> Result<BTreeMap<String, String>, ApiError> {
        if is_sealed(stored) {
            let plaintext = decrypt_with_available_keys(self, stored)?;
            return serde_json::from_slice(&plaintext)
                .map_err(|_| secrets_error("stored environment payload is not valid JSON"));
        }
        let parsed: BTreeMap<String, String> = serde_json::from_str(stored)
            .map_err(|_| secrets_error("stored environment payload is not valid JSON"))?;
        if !parsed.is_empty() && self.current.is_none() {
            return Err(secrets_error(
                "plaintext application secrets require YOOZ_SECRETS_KEY or storage.secrets_key_file",
            ));
        }
        Ok(parsed)
    }

    /// Return whether a stored payload still needs encryption or re-encryption.
    pub fn needs_rewrite(&self, stored: &str) -> bool {
        if self.current.is_none() {
            return false;
        }
        if !is_sealed(stored) {
            return stored.trim() != "{}";
        }
        stored
            .split('$')
            .nth(2)
            .zip(self.current.as_ref())
            .is_some_and(|(kid, key)| kid != key.id)
    }
}

/// Return whether a stored payload is YOOZ ciphertext.
pub fn is_sealed(stored: &str) -> bool {
    stored.starts_with(PREFIX)
}

fn load_current_key(
    configured_key_file: Option<&str>,
    data_dir: Option<&str>,
) -> Result<Option<SecretKey>, ApiError> {
    if let Ok(value) = env::var("YOOZ_SECRETS_KEY") {
        if !value.trim().is_empty() {
            return parse_key_material(value.trim()).map(Some);
        }
    }
    let path = env::var("YOOZ_SECRETS_KEY_FILE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            configured_key_file
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
        });
    let Some(path) = path else {
        return Ok(None);
    };
    reject_key_beside_data(&path, data_dir)?;
    let contents = fs::read_to_string(&path).map_err(|error| {
        secrets_error(&format!("cannot read secrets key file '{path}': {error}"))
    })?;
    parse_key_material(contents.trim()).map(Some)
}

fn reject_key_beside_data(key_path: &str, data_dir: Option<&str>) -> Result<(), ApiError> {
    let Some(data_dir) = data_dir else {
        return Ok(());
    };
    let key = PathBuf::from(key_path);
    let data = PathBuf::from(data_dir);
    let key_abs = absolutize(&key);
    let data_abs = absolutize(&data);
    if key_abs.starts_with(&data_abs) {
        return Err(secrets_error(
            "secrets key file must not be stored inside storage.data_dir",
        ));
    }
    Ok(())
}

fn absolutize(path: &Path) -> PathBuf {
    path.canonicalize()
        .or_else(|_| {
            std::env::current_dir().map(|cwd| {
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    cwd.join(path)
                }
            })
        })
        .unwrap_or_else(|_| path.to_path_buf())
}

fn parse_key_material(value: &str) -> Result<SecretKey, ApiError> {
    let bytes = if value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        decode_hex(value)?
    } else {
        return Err(secrets_error(
            "secrets key must be 64 hexadecimal characters",
        ));
    };
    if bytes.len() != 32 {
        return Err(secrets_error("secrets key must decode to 32 bytes"));
    }
    let mut key = [0_u8; 32];
    key.copy_from_slice(&bytes);
    Ok(SecretKey {
        id: key_id(&key),
        bytes: key,
    })
}

fn key_id(bytes: &[u8; 32]) -> String {
    let digest = Sha256::digest(bytes);
    digest
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn encrypt(key: &SecretKey, plaintext: &[u8]) -> Result<String, ApiError> {
    let cipher = Aes256Gcm::new_from_slice(&key.bytes)
        .map_err(|_| ApiError::Internal("invalid secrets key".to_owned()))?;
    let mut nonce_bytes = [0_u8; NONCE_LEN];
    rand::rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::try_from(nonce_bytes.as_slice())
        .map_err(|_| ApiError::Internal("invalid encryption nonce".to_owned()))?;
    let ciphertext = cipher
        .encrypt(&nonce, plaintext)
        .map_err(|_| ApiError::Internal("failed to encrypt environment values".to_owned()))?;
    Ok(format!(
        "{PREFIX}{}${}${}",
        key.id,
        hex(&nonce_bytes),
        hex(&ciphertext)
    ))
}

fn decrypt_with_available_keys(keyring: &SecretKeyring, stored: &str) -> Result<Vec<u8>, ApiError> {
    let mut parts = stored.split('$');
    let _ = parts.next();
    let _ = parts.next();
    let kid = parts.next().unwrap_or_default();
    let nonce_hex = parts.next().unwrap_or_default();
    let cipher_hex = parts.next().unwrap_or_default();
    if kid.is_empty() || nonce_hex.is_empty() || cipher_hex.is_empty() || parts.next().is_some() {
        return Err(secrets_error("stored environment ciphertext is malformed"));
    }
    let nonce_bytes = decode_hex(nonce_hex)?;
    if nonce_bytes.len() != NONCE_LEN {
        return Err(secrets_error(
            "stored environment ciphertext has an invalid nonce",
        ));
    }
    let ciphertext = decode_hex(cipher_hex)?;
    let _ = kid;
    let candidates = [keyring.current.as_ref(), keyring.previous.as_ref()];
    for key in candidates.into_iter().flatten() {
        if let Ok(plaintext) = decrypt(key, &nonce_bytes, &ciphertext) {
            return Ok(plaintext);
        }
    }
    Err(secrets_error(
        "environment ciphertext could not be decrypted with the configured key",
    ))
}

fn decrypt(key: &SecretKey, nonce_bytes: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, ApiError> {
    let cipher = Aes256Gcm::new_from_slice(&key.bytes)
        .map_err(|_| ApiError::Internal("invalid secrets key".to_owned()))?;
    cipher
        .decrypt(
            &Nonce::try_from(nonce_bytes)
                .map_err(|_| ApiError::Internal("invalid encryption nonce".to_owned()))?,
            ciphertext,
        )
        .map_err(|_| secrets_error("environment ciphertext authentication failed"))
}

fn secrets_error(message: &str) -> ApiError {
    ApiError::Validation {
        message: message.to_owned(),
        details: Vec::new(),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn decode_hex(value: &str) -> Result<Vec<u8>, ApiError> {
    if !value.len().is_multiple_of(2) || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(secrets_error("environment ciphertext is not valid hex"));
    }
    (0..value.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&value[index..index + 2], 16)
                .map_err(|_| secrets_error("environment ciphertext is not valid hex"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyring(byte: u8) -> SecretKeyring {
        let mut bytes = [0_u8; 32];
        bytes[0] = byte;
        SecretKeyring {
            current: Some(SecretKey {
                id: key_id(&bytes),
                bytes,
            }),
            previous: None,
        }
    }

    #[test]
    fn round_trip_and_rejects_tamper_and_wrong_key() {
        let env = BTreeMap::from([("TOKEN".to_owned(), "s3cret".to_owned())]);
        let sealed = keyring(1).seal_env(&env).expect("seal");
        assert!(is_sealed(&sealed));
        assert!(!sealed.contains("s3cret"));
        let opened = keyring(1).open_env(&sealed).expect("open");
        assert_eq!(opened, env);

        let mut tampered = sealed.clone();
        tampered.push('0');
        assert!(keyring(1).open_env(&tampered).is_err());
        assert!(keyring(2).open_env(&sealed).is_err());
    }

    #[test]
    fn missing_key_does_not_read_or_write_plaintext_secrets() {
        let env = BTreeMap::from([("TOKEN".to_owned(), "s3cret".to_owned())]);
        assert!(SecretKeyring::none().seal_env(&env).is_err());
        assert!(SecretKeyring::none()
            .open_env(r#"{"TOKEN":"s3cret"}"#)
            .is_err());
        assert_eq!(
            SecretKeyring::none().open_env("{}").expect("empty"),
            BTreeMap::new()
        );
    }

    #[test]
    fn invalid_key_material_is_rejected() {
        assert!(SecretKeyring::from_hex("not-a-key", None).is_err());
        assert!(SecretKeyring::from_hex(&"zz".repeat(32), None).is_err());
    }

    #[test]
    fn key_file_inside_data_dir_is_rejected() {
        if std::env::var("YOOZ_SECRETS_KEY")
            .ok()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return;
        }
        let dir = std::env::temp_dir().join(format!("yooz-secrets-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let key_path = dir.join("secrets.key");
        std::fs::write(&key_path, "11".repeat(32)).expect("key");
        let error = match SecretKeyring::load(Some(key_path.to_str().expect("path")), dir.to_str())
        {
            Ok(_) => panic!("key beside data"),
            Err(error) => error,
        };
        let message = error.to_string();
        assert!(message.contains("must not be stored inside"), "{message}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn previous_key_can_rotate_ciphertext() {
        let env = BTreeMap::from([("TOKEN".to_owned(), "s3cret".to_owned())]);
        let old = keyring(3);
        let sealed = old.seal_env(&env).expect("seal");
        let mut rotated = keyring(4);
        rotated.previous = old.current.clone();
        assert!(rotated.needs_rewrite(&sealed));
        let opened = rotated.open_env(&sealed).expect("open previous");
        let resealed = rotated.seal_env(&opened).expect("reseal");
        assert_eq!(rotated.open_env(&resealed).expect("open current"), env);
        assert!(!rotated.needs_rewrite(&resealed));
    }
}
