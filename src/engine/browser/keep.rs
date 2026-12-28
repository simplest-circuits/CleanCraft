//! Sites to keep (section 4.5).
//!
//! Implements B-50 (a cookie host is kept if, after removing one leading dot
//! and lower-casing, it equals a list entry or ends with `.` + entry), B-51
//! (validation of entries) and B-52 (no preset list: this module contains no
//! host names).

use serde::Serialize;

/// Why a typed keep-list entry was rejected (B-51).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum KeepEntryError {
    /// Nothing was typed.
    Empty,
    /// A character other than a letter, digit, hyphen or dot (this also
    /// rejects schemes and paths).
    InvalidCharacter,
    /// The host has no dot.
    NoDot,
    /// A label between dots is empty (leading, trailing or double dot).
    EmptyLabel,
}

impl std::fmt::Display for KeepEntryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            KeepEntryError::Empty => "Type a site name, for example example.com.",
            KeepEntryError::InvalidCharacter => {
                "Use only letters, digits, hyphens and dots, without http:// and without a path."
            }
            KeepEntryError::NoDot => "A site name needs at least one dot, for example example.com.",
            KeepEntryError::EmptyLabel => "The site name has a dot in the wrong place.",
        })
    }
}

/// Validates a keep-list entry and returns it lower-cased (B-51): ASCII
/// letters, digits, hyphens and dots only, at least one dot, no scheme, no
/// path.
pub fn validate_keep_entry(text: &str) -> Result<String, KeepEntryError> {
    let host = text.trim().to_ascii_lowercase();
    if host.is_empty() {
        return Err(KeepEntryError::Empty);
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err(KeepEntryError::InvalidCharacter);
    }
    if !host.contains('.') {
        return Err(KeepEntryError::NoDot);
    }
    if host.split('.').any(str::is_empty) {
        return Err(KeepEntryError::EmptyLabel);
    }
    Ok(host)
}

/// Rule B-50: is this cookie host kept by the list?
pub fn host_is_kept(cookie_host: &str, keep_list: &[String]) -> bool {
    let host = cookie_host
        .strip_prefix('.')
        .unwrap_or(cookie_host)
        .to_lowercase();
    keep_list.iter().any(|entry| {
        let entry = entry.to_lowercase();
        if entry.is_empty() {
            return false;
        }
        host == entry
            || host
                .strip_suffix(&entry)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b50_equal_or_dot_suffix() {
        let keep = vec![String::from("example.com")];
        assert!(host_is_kept("example.com", &keep));
        assert!(host_is_kept(".example.com", &keep));
        assert!(host_is_kept("Login.Example.COM", &keep));
        assert!(host_is_kept(".a.b.example.com", &keep));
        assert!(!host_is_kept("notexample.com", &keep));
        assert!(!host_is_kept("example.com.evil.test", &keep));
        assert!(!host_is_kept("example.org", &keep));
        assert!(!host_is_kept("example.com", &[]));
        assert!(!host_is_kept("example.com", &[String::new()]));
    }

    #[test]
    fn b51_validation() {
        assert_eq!(
            validate_keep_entry(" Example.COM "),
            Ok(String::from("example.com"))
        );
        assert_eq!(
            validate_keep_entry("a-b.example.co.uk"),
            Ok(String::from("a-b.example.co.uk"))
        );
        assert_eq!(validate_keep_entry(""), Err(KeepEntryError::Empty));
        assert_eq!(validate_keep_entry("localhost"), Err(KeepEntryError::NoDot));
        assert_eq!(
            validate_keep_entry("https://example.com"),
            Err(KeepEntryError::InvalidCharacter)
        );
        assert_eq!(
            validate_keep_entry("example.com/path"),
            Err(KeepEntryError::InvalidCharacter)
        );
        assert_eq!(
            validate_keep_entry("exa mple.com"),
            Err(KeepEntryError::InvalidCharacter)
        );
        assert_eq!(
            validate_keep_entry(".example.com"),
            Err(KeepEntryError::EmptyLabel)
        );
        assert_eq!(
            validate_keep_entry("example..com"),
            Err(KeepEntryError::EmptyLabel)
        );
        assert_eq!(
            validate_keep_entry("example.com."),
            Err(KeepEntryError::EmptyLabel)
        );
    }
}
