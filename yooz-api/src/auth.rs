//! Local user authentication, password hashing, and RBAC.

use argon2::password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier};
use argon2::Argon2;
use rand::Rng;
use sha2::{Digest, Sha256};

use crate::error::ApiError;

/// Management roles from least to most privilege for display, not ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Full control, including user administration.
    SuperAdmin,
    /// Manage applications, deployments, and operators.
    Administrator,
    /// Deploy and configure applications.
    Developer,
    /// Start, stop, and inspect applications.
    Operator,
    /// Read-only access.
    Viewer,
}

impl Role {
    /// Parse a stored role name.
    pub fn parse(value: &str) -> Result<Self, ApiError> {
        match value {
            "SUPER_ADMIN" => Ok(Self::SuperAdmin),
            "ADMINISTRATOR" => Ok(Self::Administrator),
            "DEVELOPER" => Ok(Self::Developer),
            "OPERATOR" => Ok(Self::Operator),
            "VIEWER" => Ok(Self::Viewer),
            other => Err(ApiError::Validation {
                message: format!("unknown role '{other}'"),
                details: Vec::new(),
            }),
        }
    }

    /// Stable role name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SuperAdmin => "SUPER_ADMIN",
            Self::Administrator => "ADMINISTRATOR",
            Self::Developer => "DEVELOPER",
            Self::Operator => "OPERATOR",
            Self::Viewer => "VIEWER",
        }
    }

    /// Whether this role may perform a named action.
    pub fn allows(self, action: Action) -> bool {
        match action {
            Action::Read => true,
            Action::Operate => !matches!(self, Self::Viewer),
            Action::Deploy => matches!(
                self,
                Self::SuperAdmin | Self::Administrator | Self::Developer
            ),
            Action::Admin => matches!(self, Self::SuperAdmin | Self::Administrator),
        }
    }
}

/// Authorization categories enforced server-side.
#[derive(Debug, Clone, Copy)]
pub enum Action {
    /// Read-only endpoints.
    Read,
    /// Lifecycle operations.
    Operate,
    /// Artifact and configuration changes.
    Deploy,
    /// User administration.
    Admin,
}

/// Authenticated principal attached to a request.
#[derive(Debug, Clone)]
pub struct Principal {
    /// User identifier.
    pub user_id: String,
    /// Username.
    pub username: String,
    /// Assigned role.
    pub role: Role,
}

/// Hash a password with Argon2id.
pub fn hash_password(password: &str) -> Result<String, ApiError> {
    validate_password(password)?;
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|error| ApiError::Internal(error.to_string()))
}

/// Verify a password against a stored Argon2 hash.
pub fn verify_password(password: &str, password_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(password_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Create a random session token and its SHA-256 hash.
pub fn new_session_token() -> (String, String) {
    let token = hex(&random_bytes(32));
    let hash = hash_token(&token);
    (token, hash)
}

/// Hash a bearer token for storage.
pub fn hash_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

/// Reject short passwords.
pub fn validate_password(password: &str) -> Result<(), ApiError> {
    if password.len() < 12 {
        return Err(ApiError::Validation {
            message: "password must be at least 12 characters".to_owned(),
            details: Vec::new(),
        });
    }
    Ok(())
}

fn random_bytes(len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    rand::rng().fill_bytes(&mut bytes);
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::{hash_password, verify_password, Role};

    #[test]
    fn hashes_and_verifies_passwords() {
        let hash = hash_password("correct horse battery").expect("hash");
        assert!(verify_password("correct horse battery", &hash));
        assert!(!verify_password("wrong password!!", &hash));
        assert!(!hash.contains("correct horse battery"));
    }

    #[test]
    fn viewer_cannot_operate() {
        assert!(Role::Viewer.allows(super::Action::Read));
        assert!(!Role::Viewer.allows(super::Action::Operate));
        assert!(Role::Operator.allows(super::Action::Operate));
        assert!(!Role::Operator.allows(super::Action::Deploy));
    }
}
