//! Secret redaction helpers for process logs.

/// Return argument text safe for logs.
pub fn redact_argument(argument: &str) -> String {
    let lowered = argument.to_ascii_lowercase();
    if lowered.contains("password")
        || lowered.contains("secret")
        || lowered.contains("token")
        || lowered.contains("credential")
    {
        "***".to_owned()
    } else {
        argument.to_owned()
    }
}

/// Replace known secret values in a log line.
pub fn redact_secrets(line: &str, secrets: &[String]) -> String {
    let mut redacted = line.to_owned();
    for secret in secrets {
        if secret.len() >= 4 {
            redacted = redacted.replace(secret, "***");
        }
    }
    redacted
}

#[cfg(test)]
mod tests {
    use super::{redact_argument, redact_secrets};

    #[test]
    fn hides_secret_arguments_and_values() {
        assert_eq!(redact_argument("--password=hunter2"), "***");
        assert_eq!(
            redact_secrets("token=abcd1234", &["abcd1234".to_owned()]),
            "token=***"
        );
    }
}
