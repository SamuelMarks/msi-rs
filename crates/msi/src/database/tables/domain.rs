//! Validated MSI `Identifier` domain type (`[A-Za-z_][A-Za-z0-9_.]*`, max 72 characters).

use crate::error::{MsiError, Result};
use std::fmt;
use std::str::FromStr;

/// Maximum byte/character length of a standard Windows Installer `Identifier` column.
pub const MAX_IDENTIFIER_LEN: usize = 72;

/// Validates whether `input` satisfies MSI schema identifier syntax (`[A-Za-z_][A-Za-z0-9_.]*`)
/// within `1..=max_len` ASCII characters.
///
/// # Arguments
///
/// * `input` - Candidate identifier string slice.
/// * `max_len` - Maximum permitted ASCII length (e.g. `72` for `Identifier`, `64` for table/column names).
/// * `element` - Schema element label reported in [`MsiError::Validation`].
///
/// # Returns
///
/// `Ok(())` when `input` is a valid MSI identifier.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] if `input` is empty, exceeds `max_len`, begins with a digit
/// or dot, or contains any character outside `[A-Za-z0-9_.]`.
pub(crate) fn validate_msi_identifier(
    input: &str,
    max_len: usize,
    element: &'static str,
) -> Result<()> {
    if input.is_empty() || input.len() > max_len {
        return Err(MsiError::Validation {
            element: element.to_string(),
            reason: format!(
                "{element} length must be between 1 and {max_len} characters, got {}",
                input.len()
            ),
        });
    }
    let bytes = input.as_bytes();
    let first = bytes.first().copied().unwrap_or_default();
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return Err(MsiError::Validation {
            element: element.to_string(),
            reason: format!(
                "{element} '{input}' must start with an ASCII letter or underscore ('_')"
            ),
        });
    }
    for &b in bytes.get(1..).unwrap_or_default() {
        if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
            return Err(MsiError::Validation {
                element: element.to_string(),
                reason: format!(
                    "{element} '{input}' contains invalid character '{}'; expected [A-Za-z0-9_.]",
                    char::from(b)
                ),
            });
        }
    }
    Ok(())
}

/// Validated Windows Installer `Identifier` column value (`[A-Za-z_][A-Za-z0-9_.]*`, `1..=72` chars).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Identifier(String);

impl Identifier {
    /// Parses and validates an MSI [`Identifier`] string.
    ///
    /// # Arguments
    ///
    /// * `value` - Candidate identifier string.
    ///
    /// # Returns
    ///
    /// Validated [`Identifier`] instance.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `value` violates `[A-Za-z_][A-Za-z0-9_.]*` or `1..=72` bounds.
    pub fn parse(value: &str) -> Result<Self> {
        validate_msi_identifier(value, MAX_IDENTIFIER_LEN, "Identifier")?;
        Ok(Self(value.to_string()))
    }

    /// Returns the validated identifier as a string slice.
    ///
    /// # Returns
    ///
    /// Validated `&str` slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Identifier {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Identifier {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `Identifier::parse`, `FromStr`, `Display`, `AsRef`, and rejection of invalid inputs.
    #[test]
    fn test_identifier_validation_and_traits() -> Result<()> {
        let id = Identifier::parse("_Valid.Id_01")?;
        crate::check_eq!(id.as_str(), "_Valid.Id_01");
        crate::check_eq!(id.as_ref(), "_Valid.Id_01");
        crate::check_eq!(id.to_string(), "_Valid.Id_01");
        let parsed: Identifier = "MainComponent".parse()?;
        crate::check_eq!(parsed.as_str(), "MainComponent");

        let max_id = "A".repeat(MAX_IDENTIFIER_LEN);
        crate::check_eq!(
            Identifier::parse(&max_id)?.as_str().len(),
            MAX_IDENTIFIER_LEN
        );

        // Reject empty, >72 chars, leading digit/dot, and invalid characters.
        crate::check!(matches!(
            Identifier::parse(""),
            Err(MsiError::Validation { .. })
        ));
        crate::check!(matches!(
            Identifier::parse(&"A".repeat(MAX_IDENTIFIER_LEN + 1)),
            Err(MsiError::Validation { .. })
        ));
        crate::check!(matches!(
            Identifier::parse("1StartsWithDigit"),
            Err(MsiError::Validation { .. })
        ));
        crate::check!(matches!(
            Identifier::parse(".StartsWithDot"),
            Err(MsiError::Validation { .. })
        ));
        crate::check!(matches!(
            Identifier::parse("Bad-Hyphen"),
            Err(MsiError::Validation { .. })
        ));
        crate::check!(matches!(
            Identifier::parse("Bad Space"),
            Err(MsiError::Validation { .. })
        ));
        Ok(())
    }
}
