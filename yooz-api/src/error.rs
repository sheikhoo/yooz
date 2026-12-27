//! Management API errors and the public JSON envelope.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;

/// Failure while serving a management request.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// Request validation failed.
    #[error("{message}")]
    Validation {
        /// Safe error message.
        message: String,
        /// Field-level details.
        details: Vec<ErrorDetail>,
    },
    /// The requested resource does not exist.
    #[error("{0}")]
    NotFound(String),
    /// The request conflicts with current state.
    #[error("{0}")]
    Conflict(String),
    /// The operation is not implemented in this phase.
    #[error("{0}")]
    NotImplemented(String),
    /// The uploaded payload exceeds the configured limit.
    #[error("{0}")]
    PayloadTooLarge(String),
    /// Authentication is required or failed.
    #[error("{0}")]
    Unauthorized(String),
    /// The authenticated principal is not allowed to perform the action.
    #[error("{0}")]
    Forbidden(String),
    /// The client exceeded a rate limit.
    #[error("{0}")]
    TooManyRequests(String),
    /// An internal error occurred.
    #[error("internal error")]
    Internal(String),
}

/// Field-level validation detail.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDetail {
    /// Field name.
    pub field: String,
    /// Safe reason.
    pub reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorBody {
    code: &'static str,
    message: String,
    request_id: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    details: Vec<ErrorDetail>,
}

impl ApiError {
    /// Convert the error into an HTTP response with the given request ID.
    pub fn into_response_with_id(self, request_id: String) -> Response {
        let (status, code, message, details) = match self {
            Self::Validation { message, details } => (
                StatusCode::BAD_REQUEST,
                "VALIDATION_ERROR",
                message,
                details,
            ),
            Self::NotFound(message) => (StatusCode::NOT_FOUND, "NOT_FOUND", message, Vec::new()),
            Self::Conflict(message) => (StatusCode::CONFLICT, "CONFLICT", message, Vec::new()),
            Self::NotImplemented(message) => (
                StatusCode::NOT_IMPLEMENTED,
                "NOT_IMPLEMENTED",
                message,
                Vec::new(),
            ),
            Self::PayloadTooLarge(message) => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "PAYLOAD_TOO_LARGE",
                message,
                Vec::new(),
            ),
            Self::Unauthorized(message) => (
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                message,
                Vec::new(),
            ),
            Self::Forbidden(message) => (StatusCode::FORBIDDEN, "FORBIDDEN", message, Vec::new()),
            Self::TooManyRequests(message) => (
                StatusCode::TOO_MANY_REQUESTS,
                "RATE_LIMITED",
                message,
                Vec::new(),
            ),
            Self::Internal(message) => {
                tracing::error!(error = %message, "management api internal error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL_ERROR",
                    "internal error".to_owned(),
                    Vec::new(),
                )
            }
        };
        (
            status,
            Json(ErrorEnvelope {
                error: ErrorBody {
                    code,
                    message,
                    request_id,
                    details,
                },
            }),
        )
            .into_response()
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(error: serde_json::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<yooz_manager::ManagerError> for ApiError {
    fn from(error: yooz_manager::ManagerError) -> Self {
        match error {
            yooz_manager::ManagerError::UnknownApplication(id) => {
                Self::NotFound(format!("application '{id}' was not found"))
            }
            yooz_manager::ManagerError::AlreadyRegistered(id) => {
                Self::Conflict(format!("application '{id}' is already registered"))
            }
            yooz_manager::ManagerError::InvalidState { id, action, state } => {
                Self::Conflict(format!("application '{id}' cannot {action} while {state}"))
            }
            yooz_manager::ManagerError::JavaNotFound(message)
            | yooz_manager::ManagerError::InvalidArtifact { message, .. } => Self::Validation {
                message,
                details: Vec::new(),
            },
            yooz_manager::ManagerError::JavaVersion { found, minimum } => Self::Validation {
                message: format!("java version {found} is below required minimum {minimum}"),
                details: Vec::new(),
            },
            other => Self::Internal(other.to_string()),
        }
    }
}
