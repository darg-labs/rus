//! Secret redaction for log messages.

use once_cell::sync::Lazy;
use regex::Regex;
use std::borrow::Cow;

/// A pattern for detecting secrets in log messages.
#[derive(Debug)]
pub struct SecretPattern {
    /// Name of the secret type (for debugging).
    pub name: &'static str,
    /// Regex pattern to match.
    pub pattern: Regex,
    /// Replacement text.
    pub replacement: &'static str,
}

/// Built-in patterns for common secrets.
static SECRET_PATTERNS: Lazy<Vec<SecretPattern>> = Lazy::new(|| {
    vec![
        SecretPattern {
            name: "api_key",
            pattern: Regex::new(
                r#"(?i)(api[_-]?key|apikey|secret[_-]?key|access[_-]?key)\s*[=:]\s*["']?([a-zA-Z0-9_\-]{16,})["']?"#
            ).expect("Invalid regex"),
            replacement: "$1=[REDACTED]",
        },
        SecretPattern {
            name: "bearer_token",
            pattern: Regex::new(
                r#"(?i)(bearer)\s+([a-zA-Z0-9_\-\.]{20,})"#
            ).expect("Invalid regex"),
            replacement: "$1 [REDACTED]",
        },
        SecretPattern {
            name: "password",
            pattern: Regex::new(
                r#"(?i)(password|passwd|pwd)\s*[=:]\s*["']?([^\s"']{4,})["']?"#
            ).expect("Invalid regex"),
            replacement: "$1=[REDACTED]",
        },
        SecretPattern {
            name: "private_key",
            pattern: Regex::new(
                r#"(?i)(private[_-]?key|priv[_-]?key)\s*[=:]\s*["']?([^\s"']+)["']?"#
            ).expect("Invalid regex"),
            replacement: "$1=[REDACTED]",
        },
        SecretPattern {
            name: "auth_header",
            pattern: Regex::new(
                r#"(?i)(authorization)\s*[=:]\s*["']?([^\s"']{10,})["']?"#
            ).expect("Invalid regex"),
            replacement: "$1=[REDACTED]",
        },
        SecretPattern {
            name: "connection_string",
            pattern: Regex::new(
                r#"(?i)(mongodb|postgres|mysql|redis)://[^@]+@"#
            ).expect("Invalid regex"),
            replacement: "$1://[REDACTED]@",
        },
    ]
});

/// Redact sensitive information from a string.
///
/// This function scans the input for common secret patterns and replaces
/// them with `[REDACTED]` markers.
///
/// # Example
///
/// ```
/// use rus_logging::redact_secrets;
///
/// let input = "Connecting with api_key=sk-1234567890abcdef";
/// let redacted = redact_secrets(input);
/// assert!(redacted.contains("[REDACTED]"));
/// assert!(!redacted.contains("sk-1234567890abcdef"));
/// ```
#[must_use]
pub fn redact_secrets(input: &str) -> Cow<'_, str> {
    let mut result = Cow::Borrowed(input);

    for pattern in SECRET_PATTERNS.iter() {
        if pattern.pattern.is_match(&result) {
            result = Cow::Owned(
                pattern
                    .pattern
                    .replace_all(&result, pattern.replacement)
                    .to_string(),
            );
        }
    }

    result
}

/// Check if a string contains any detectable secrets.
#[must_use]
pub fn contains_secrets(input: &str) -> bool {
    SECRET_PATTERNS.iter().any(|p| p.pattern.is_match(input))
}

/// Get the names of patterns that match a string.
#[must_use]
pub fn matching_patterns(input: &str) -> Vec<&'static str> {
    SECRET_PATTERNS
        .iter()
        .filter(|p| p.pattern.is_match(input))
        .map(|p| p.name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_redact_api_key() {
        let input = "Using api_key=sk-1234567890abcdefghij";
        let result = redact_secrets(input);
        assert!(result.contains("[REDACTED]"));
        assert!(!result.contains("sk-1234567890"));
    }

    #[test]
    fn test_redact_bearer_token() {
        let input = "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9";
        let result = redact_secrets(input);
        assert!(result.contains("[REDACTED]"));
        assert!(!result.contains("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9"));
    }

    #[test]
    fn test_redact_password() {
        let input = "password=my_secret_password123";
        let result = redact_secrets(input);
        assert!(result.contains("[REDACTED]"));
        assert!(!result.contains("my_secret_password123"));
    }

    #[test]
    fn test_no_secrets() {
        let input = "This is a normal log message with no secrets";
        let result = redact_secrets(input);
        assert_eq!(result, input);
    }

    #[test]
    fn test_contains_secrets() {
        assert!(contains_secrets("api_key=secret123456789012"));
        assert!(!contains_secrets("This is safe"));
    }

    #[test]
    fn test_matching_patterns() {
        let patterns = matching_patterns("api_key=secret123456789012 and password=test1234");
        assert!(patterns.contains(&"api_key"));
        assert!(patterns.contains(&"password"));
    }

    #[test]
    fn test_connection_string() {
        let input = "Connecting to mongodb://user:password@localhost:27017/db";
        let result = redact_secrets(input);
        assert!(result.contains("[REDACTED]"));
        assert!(!result.contains("user:password"));
    }
}
