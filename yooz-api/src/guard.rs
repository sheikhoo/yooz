//! Authentication, authorization, rate limiting, and audit helpers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;

use crate::auth::{hash_token, Action, Principal};
use crate::error::ApiError;
use crate::routes::ApiState;
use crate::server::current_request_id;

tokio::task_local! {
    static PRINCIPAL: Principal;
}

/// Return the authenticated principal for the current request.
pub fn current_principal() -> Option<Principal> {
    PRINCIPAL.try_with(Clone::clone).ok()
}

/// Require the current principal to allow `action`.
pub fn require_action(action: Action) -> Result<Principal, ApiError> {
    let principal = current_principal()
        .ok_or_else(|| ApiError::Unauthorized("authentication required".to_owned()))?;
    if principal.role.allows(action) {
        Ok(principal)
    } else {
        Err(ApiError::Forbidden(
            "the current role cannot perform this action".to_owned(),
        ))
    }
}

/// Record an audit event for the current actor.
pub async fn audit(
    state: &ApiState,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    result: &str,
) {
    let actor = current_principal()
        .map(|principal| principal.username)
        .unwrap_or_else(|| "anonymous".to_owned());
    let store = state.store.clone();
    let request_id = current_request_id();
    let action = action.to_owned();
    let target_type = target_type.map(ToOwned::to_owned);
    let target_id = target_id.map(ToOwned::to_owned);
    let result = result.to_owned();
    let _ = tokio::task::spawn_blocking(move || {
        store.insert_audit(crate::store::AuditWrite {
            actor: &actor,
            action: &action,
            target_type: target_type.as_deref(),
            target_id: target_id.as_deref(),
            request_id: &request_id,
            result: &result,
            metadata: &serde_json::json!({}),
        })
    })
    .await;
}

/// In-memory login rate limiter keyed by username.
#[derive(Clone, Default)]
pub struct LoginLimiter {
    inner: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

impl LoginLimiter {
    /// Return false when the username exceeded the configured window.
    pub fn check(&self, username: &str, max_attempts: u32, window: Duration) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        let attempts = inner.entry(username.to_owned()).or_default();
        attempts.retain(|instant| now.duration_since(*instant) <= window);
        if attempts.len() as u32 >= max_attempts {
            return false;
        }
        attempts.push(now);
        if inner.len() > 1024 {
            inner.retain(|_, stamps| {
                stamps
                    .iter()
                    .any(|instant| now.duration_since(*instant) <= window)
            });
        }
        true
    }
}

/// Authenticate `/api/v1` requests except public auth endpoints.
pub async fn auth_middleware(
    axum::extract::State(state): axum::extract::State<ApiState>,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_owned();
    if !path.starts_with("/api/v1")
        || path == "/api/v1/auth/login"
        || path == "/api/v1/auth/bootstrap"
        || path == "/api/v1/auth/status"
        || request.method() == axum::http::Method::OPTIONS
    {
        return next.run(request).await;
    }

    let bearer = bearer_token(&request);
    let cookie = cookie_token(&request);
    let used_cookie = bearer.is_none() && cookie.is_some();
    if used_cookie
        && request.method() != axum::http::Method::GET
        && request.method() != axum::http::Method::HEAD
        && request
            .headers()
            .get("x-yooz-csrf")
            .and_then(|value| value.to_str().ok())
            != Some("1")
    {
        return ApiError::Forbidden(
            "cookie-authenticated mutations require CSRF confirmation".to_owned(),
        )
        .into_response_with_id(current_request_id());
    }
    let token = bearer.or(cookie);
    let Some(token) = token else {
        return ApiError::Unauthorized("authentication required".to_owned())
            .into_response_with_id(current_request_id());
    };
    let store = state.store.clone();
    let token_hash = hash_token(&token);
    let principal =
        match tokio::task::spawn_blocking(move || store.principal_for_token(&token_hash)).await {
            Ok(Ok(Some(principal))) => principal,
            _ => {
                return ApiError::Unauthorized("invalid or expired session".to_owned())
                    .into_response_with_id(current_request_id());
            }
        };
    request.extensions_mut().insert(principal.clone());
    PRINCIPAL.scope(principal, next.run(request)).await
}

fn bearer_token(request: &Request) -> Option<String> {
    request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn cookie_token(request: &Request) -> Option<String> {
    request
        .headers()
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|part| {
                part.trim()
                    .strip_prefix("yooz_session=")
                    .map(ToOwned::to_owned)
            })
        })
}
