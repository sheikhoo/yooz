//! Static Console asset serving for the management listener.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

const MAX_CONSOLE_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Serve a Console asset or fall back to `index.html` for client routes.
pub async fn serve(console_dir: &str, request_path: &str) -> Response {
    if console_dir.trim().is_empty() {
        return console_missing();
    }
    let decoded = match percent_decode(request_path) {
        Ok(path) => path,
        Err(()) => return forbidden(),
    };
    if decoded.contains('\0') || decoded.contains('\\') {
        return forbidden();
    }

    let root = PathBuf::from(console_dir);
    let root = match tokio::fs::canonicalize(&root).await {
        Ok(path) => path,
        Err(_) => return console_missing(),
    };

    let relative = decoded.trim_start_matches('/');
    let candidate = match safe_join(&root, relative) {
        Ok(path) => path,
        Err(()) => return forbidden(),
    };

    if let Some(response) = try_file(&root, &candidate).await {
        return response;
    }

    if candidate.extension().is_none() {
        let index_in_dir = candidate.join("index.html");
        if let Some(response) = try_file(&root, &index_in_dir).await {
            return response;
        }
        let spa = root.join("index.html");
        if let Some(response) = try_file(&root, &spa).await {
            return response;
        }
    }

    not_found_asset()
}

async fn try_file(root: &Path, candidate: &Path) -> Option<Response> {
    let metadata = tokio::fs::metadata(candidate).await.ok()?;
    if !metadata.is_file() {
        return None;
    }
    if metadata.len() > MAX_CONSOLE_FILE_BYTES {
        return Some(
            (
                StatusCode::PAYLOAD_TOO_LARGE,
                "console asset exceeds the size limit",
            )
                .into_response(),
        );
    }
    let canonical = tokio::fs::canonicalize(candidate).await.ok()?;
    if !canonical.starts_with(root) {
        return Some(forbidden());
    }
    let bytes = tokio::fs::read(&canonical).await.ok()?;
    let mime = content_type(&canonical);
    let cache = if canonical
        .components()
        .any(|component| component.as_os_str() == "_next")
    {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    if let Ok(value) = HeaderValue::from_str(mime) {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = HeaderValue::from_str(cache) {
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    Some(response)
}

fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, ()> {
    let mut path = root.to_path_buf();
    if relative.is_empty() {
        return Ok(path);
    }
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err(()),
        }
    }
    Ok(path)
}

fn percent_decode(input: &str) -> Result<String, ()> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(());
                }
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).map_err(|_| ())?;
                let value = u8::from_str_radix(hex, 16).map_err(|_| ())?;
                out.push(value);
                index += 3;
            }
            other => {
                out.push(other);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn forbidden() -> Response {
    (StatusCode::FORBIDDEN, "console path is not allowed").into_response()
}

fn not_found_asset() -> Response {
    (StatusCode::NOT_FOUND, "console asset was not found").into_response()
}

fn console_missing() -> Response {
    (
        StatusCode::NOT_FOUND,
        "console assets are not installed; build yooz-console to enable Embedded mode",
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::{percent_decode, safe_join};
    use std::path::Path;

    #[test]
    fn rejects_parent_components() {
        let root = Path::new("/console");
        assert!(safe_join(root, "../secret").is_err());
        assert!(safe_join(root, "assets/../../etc/passwd").is_err());
        assert!(safe_join(root, "servers/index.html").is_ok());
    }

    #[test]
    fn decodes_percent_paths() {
        assert_eq!(percent_decode("/servers/").unwrap(), "/servers/");
        assert_eq!(percent_decode("/%2e%2e/secret").unwrap(), "/../secret");
        assert!(percent_decode("/%zz").is_err());
    }
}
