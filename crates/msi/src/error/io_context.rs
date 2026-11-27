//! Strongly typed [`std::io::Error`] wrapper with deterministic value equality.
//!
//! Standard [`std::io::Error`] deliberately omits [`PartialEq`] and [`Eq`]. [`IoContext`] wraps
//! genuine operating-system and stream I/O failures so [`crate::MsiError`] can implement
//! [`PartialEq`] and [`Eq`] for exact variant assertions in unit and integration tests without
//! permitting string-disguised format errors.

use derive_more::Display;

/// Strongly typed wrapper around [`std::io::Error`] implementing [`PartialEq`] and [`Eq`].
#[derive(Debug, Display)]
#[display("{_0}")]
pub struct IoContext(
    /// Underlying standard library I/O error.
    pub std::io::Error,
);

impl PartialEq for IoContext {
    fn eq(&self, other: &Self) -> bool {
        self.0.kind() == other.0.kind() && self.0.to_string() == other.0.to_string()
    }
}

impl Eq for IoContext {}

impl std::error::Error for IoContext {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl From<std::io::Error> for IoContext {
    fn from(err: std::io::Error) -> Self {
        Self(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;
    use std::io::ErrorKind;

    /// Verifies equality, inequality across kind and message, formatting, and error chaining.
    #[test]
    fn test_io_context_equality_and_source() {
        let a1 = IoContext::from(std::io::Error::new(ErrorKind::NotFound, "missing.cab"));
        let a2 = IoContext::from(std::io::Error::new(ErrorKind::NotFound, "missing.cab"));
        let b_msg = IoContext::from(std::io::Error::new(ErrorKind::NotFound, "other.cab"));
        let c_kind = IoContext::from(std::io::Error::new(
            ErrorKind::PermissionDenied,
            "missing.cab",
        ));

        assert_eq!(a1, a2);
        assert_ne!(a1, b_msg);
        assert_ne!(a1, c_kind);
        assert_eq!(a1.to_string(), "missing.cab");
        assert!(a1.source().is_some());
    }
}
