//! UTC timestamp helpers.

/// Return the current UTC timestamp in RFC 3339 form.
pub fn now_utc() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

/// Return a UTC timestamp `seconds` in the future.
pub fn expires_at(seconds: u64) -> String {
    (time::OffsetDateTime::now_utc() + time::Duration::seconds(seconds as i64))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| now_utc())
}
