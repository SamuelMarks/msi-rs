//! Bidirectional SQUID (Small GUID) encoder/decoder and strongly-typed [`Guid`] / [`Squid`] domain types.
//!
//! SQUIDs are 32-character packed uppercase ASCII hexadecimal strings representing 128-bit GUIDs
//! inside Windows Installer registry hives (`Installer\Products`, `Installer\Components`, `UpgradeCodes`).

use crate::error::{MsiError, Result};
use std::fmt;
use std::str::FromStr;

/// Strongly-typed 128-bit Windows Installer GUID stored in canonical big-endian text-field order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Guid([u8; 16]);

/// Strongly-typed 32-character packed Windows Installer SQUID (uppercase ASCII hexadecimal).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Squid([u8; 32]);

impl Default for Squid {
    fn default() -> Self {
        Self([b'0'; 32])
    }
}

impl fmt::Debug for Squid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Squid({})", self.as_str())
    }
}

impl fmt::Display for Squid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Decodes a validated uppercase ASCII hexadecimal byte (`'0'..='9'` or `'A'..='F'`) into `0..=15`.
const fn decode_upper_hex_nibble(byte: u8) -> u8 {
    if byte <= b'9' {
        byte.saturating_sub(b'0')
    } else {
        byte.saturating_sub(b'A').saturating_add(10)
    }
}

/// Encodes a 4-bit nibble (`0..=15`) as an uppercase ASCII hexadecimal byte.
const fn encode_hex_upper(nibble: u8) -> u8 {
    let masked = nibble & 0x0F;
    if masked < 10 {
        b'0'.saturating_add(masked)
    } else {
        b'A'.saturating_add(masked.saturating_sub(10))
    }
}

impl Guid {
    /// Constructs a [`Guid`] from raw 16-byte canonical fields.
    ///
    /// # Arguments
    ///
    /// * `bytes` - 16-byte GUID value.
    ///
    /// # Returns
    ///
    /// Newly constructed [`Guid`].
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// Returns the underlying 16-byte canonical array.
    ///
    /// # Returns
    ///
    /// Reference to the 16-byte GUID buffer.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Parses a GUID from braced (`{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`), hyphenated
    /// (`XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX`), or contiguous 32-hex-digit notation.
    ///
    /// # Arguments
    ///
    /// * `input` - Candidate GUID string.
    ///
    /// # Returns
    ///
    /// Validated [`Guid`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if braces are unbalanced, hyphens are misplaced,
    /// length is invalid, or any character is outside ASCII hexadecimal.
    pub fn parse(input: &str) -> Result<Self> {
        let trimmed = input.trim();
        let inner = match (trimmed.starts_with('{'), trimmed.ends_with('}')) {
            (true, true) => &trimmed[1..trimmed.len().saturating_sub(1)],
            (false, false) => trimmed,
            _ => {
                return Err(MsiError::Validation {
                    element: "SQUID".to_string(),
                    reason: "Unbalanced braces in GUID string".to_string(),
                });
            }
        };

        let hex32: [u8; 32] = if inner.len() == 36 {
            let raw = inner.as_bytes();
            if raw.get(8).copied().unwrap_or_default() != b'-'
                || raw.get(13).copied().unwrap_or_default() != b'-'
                || raw.get(18).copied().unwrap_or_default() != b'-'
                || raw.get(23).copied().unwrap_or_default() != b'-'
            {
                return Err(MsiError::Validation {
                    element: "SQUID".to_string(),
                    reason: "Invalid GUID hyphen positions".to_string(),
                });
            }
            let mut buf = [0u8; 32];
            let mut out_idx = 0;
            for (idx, &b) in raw.iter().enumerate() {
                if idx == 8 || idx == 13 || idx == 18 || idx == 23 {
                    continue;
                }
                if !b.is_ascii_hexdigit() {
                    return Err(MsiError::Validation {
                        element: "SQUID".to_string(),
                        reason: "GUID contains non-hexadecimal character".to_string(),
                    });
                }
                crate::error::slice_set(buf.as_mut(), out_idx, b.to_ascii_uppercase());
                out_idx = out_idx.saturating_add(1);
            }
            buf
        } else if inner.len() == 32 && inner.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mut buf = [0u8; 32];
            for (dst, src) in buf.iter_mut().zip(inner.bytes()) {
                *dst = src.to_ascii_uppercase();
            }
            buf
        } else {
            return Err(MsiError::Validation {
                element: "SQUID".to_string(),
                reason: format!("Invalid GUID format or length ({})", inner.len()),
            });
        };

        let mut bytes = [0u8; 16];
        for (i, slot) in bytes.iter_mut().enumerate() {
            let hi = decode_upper_hex_nibble(
                hex32.get(i.saturating_mul(2)).copied().unwrap_or_default(),
            );
            let lo = decode_upper_hex_nibble(
                hex32
                    .get(i.saturating_mul(2).saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
            );
            *slot = (hi << 4) | lo;
        }
        Ok(Self(bytes))
    }

    /// Converts this [`Guid`] into its packed 32-character [`Squid`] representation.
    ///
    /// # Returns
    ///
    /// Packed [`Squid`] value.
    #[must_use]
    pub const fn to_squid(self) -> Squid {
        let b = self.0;
        let order = [
            b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13],
            b[14], b[15],
        ];
        Squid([
            encode_hex_upper(order[0] & 0x0F),
            encode_hex_upper(order[0] >> 4),
            encode_hex_upper(order[1] & 0x0F),
            encode_hex_upper(order[1] >> 4),
            encode_hex_upper(order[2] & 0x0F),
            encode_hex_upper(order[2] >> 4),
            encode_hex_upper(order[3] & 0x0F),
            encode_hex_upper(order[3] >> 4),
            encode_hex_upper(order[4] & 0x0F),
            encode_hex_upper(order[4] >> 4),
            encode_hex_upper(order[5] & 0x0F),
            encode_hex_upper(order[5] >> 4),
            encode_hex_upper(order[6] & 0x0F),
            encode_hex_upper(order[6] >> 4),
            encode_hex_upper(order[7] & 0x0F),
            encode_hex_upper(order[7] >> 4),
            encode_hex_upper(order[8] & 0x0F),
            encode_hex_upper(order[8] >> 4),
            encode_hex_upper(order[9] & 0x0F),
            encode_hex_upper(order[9] >> 4),
            encode_hex_upper(order[10] & 0x0F),
            encode_hex_upper(order[10] >> 4),
            encode_hex_upper(order[11] & 0x0F),
            encode_hex_upper(order[11] >> 4),
            encode_hex_upper(order[12] & 0x0F),
            encode_hex_upper(order[12] >> 4),
            encode_hex_upper(order[13] & 0x0F),
            encode_hex_upper(order[13] >> 4),
            encode_hex_upper(order[14] & 0x0F),
            encode_hex_upper(order[14] >> 4),
            encode_hex_upper(order[15] & 0x0F),
            encode_hex_upper(order[15] >> 4),
        ])
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{{{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            self.0[0],
            self.0[1],
            self.0[2],
            self.0[3],
            self.0[4],
            self.0[5],
            self.0[6],
            self.0[7],
            self.0[8],
            self.0[9],
            self.0[10],
            self.0[11],
            self.0[12],
            self.0[13],
            self.0[14],
            self.0[15],
        )
    }
}

impl FromStr for Guid {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

impl Squid {
    /// Parses and validates a 32-character ASCII hexadecimal SQUID string.
    ///
    /// # Arguments
    ///
    /// * `input` - Candidate 32-character SQUID string.
    ///
    /// # Returns
    ///
    /// Canonical uppercase [`Squid`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `input` is not exactly 32 ASCII hexadecimal characters.
    pub fn parse(input: &str) -> Result<Self> {
        if input.len() != 32 || !input.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(MsiError::Validation {
                element: "SQUID".to_string(),
                reason: format!(
                    "Invalid SQUID (expected 32 ASCII hex characters, got length {})",
                    input.chars().count()
                ),
            });
        }
        let mut out = [0u8; 32];
        for (dst, src) in out.iter_mut().zip(input.bytes()) {
            *dst = src.to_ascii_uppercase();
        }
        Ok(Self(out))
    }

    /// Returns the 32-character uppercase ASCII SQUID string slice.
    ///
    /// # Returns
    ///
    /// 32-byte ASCII hex `&str`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // Invariant: `self.0` only ever holds uppercase ASCII hexadecimal bytes (`0-9`, `A-F`).
        std::str::from_utf8(&self.0).unwrap_or("")
    }

    /// Decodes this [`Squid`] back into its canonical [`Guid`].
    ///
    /// # Returns
    ///
    /// Decoded [`Guid`].
    #[must_use]
    pub const fn to_guid(self) -> Guid {
        /// Decodes a nibble-swapped ASCII uppercase hex pair `(lo_char, hi_char)` into a byte.
        ///
        /// # Arguments
        ///
        /// * `lo` - ASCII uppercase hex byte encoding the low nibble.
        /// * `hi` - ASCII uppercase hex byte encoding the high nibble.
        ///
        /// # Returns
        ///
        /// Decoded `u8` byte `(hi << 4) | lo`.
        const fn pair(lo: u8, hi: u8) -> u8 {
            (decode_upper_hex_nibble(hi) << 4) | decode_upper_hex_nibble(lo)
        }
        let s = self.0;
        Guid([
            pair(s[6], s[7]),
            pair(s[4], s[5]),
            pair(s[2], s[3]),
            pair(s[0], s[1]),
            pair(s[10], s[11]),
            pair(s[8], s[9]),
            pair(s[14], s[15]),
            pair(s[12], s[13]),
            pair(s[16], s[17]),
            pair(s[18], s[19]),
            pair(s[20], s[21]),
            pair(s[22], s[23]),
            pair(s[24], s[25]),
            pair(s[26], s[27]),
            pair(s[28], s[29]),
            pair(s[30], s[31]),
        ])
    }
}

impl FromStr for Squid {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

impl From<Guid> for Squid {
    fn from(guid: Guid) -> Self {
        guid.to_squid()
    }
}

impl From<Squid> for Guid {
    fn from(squid: Squid) -> Self {
        squid.to_guid()
    }
}

/// Encodes a standard GUID string into a 32-character SQUID (Small GUID).
///
/// # Arguments
///
/// * `guid` - The standard GUID string, e.g., `{01234567-89AB-CDEF-0123-456789ABCDEF}` or without braces.
///
/// # Returns
///
/// The 32-character SQUID string.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] if `guid` is not a valid canonical GUID representation.
pub fn encode_squid(guid: &str) -> Result<String> {
    Ok(Guid::parse(guid)?.to_squid().to_string())
}

/// Decodes a 32-character SQUID back into a standard braced GUID string.
///
/// # Arguments
///
/// * `squid` - The 32-character ASCII hexadecimal SQUID string.
///
/// # Returns
///
/// The standard formatted GUID string with braces (`{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`).
///
/// # Errors
///
/// Returns [`MsiError::Validation`] if `squid` is not exactly 32 ASCII hexadecimal characters.
pub fn decode_squid(squid: &str) -> Result<String> {
    Ok(Squid::parse(squid)?.to_guid().to_string())
}

/// Returns the registry key path for a product under the `UserData` hive.
///
/// # Arguments
///
/// * `sid` - The user SID (e.g., `S-1-5-18` or user sid). Use `S-1-5-18` for per-machine.
/// * `squid` - The encoded product SQUID.
///
/// # Returns
///
/// The registry key path.
#[must_use]
pub fn get_product_user_data_key(sid: &str, squid: &str) -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\{sid}\\Products\\{squid}")
}

/// Returns the registry key path for a component under the `UserData` hive.
///
/// # Arguments
///
/// * `sid` - The user SID.
/// * `squid` - The encoded component SQUID.
///
/// # Returns
///
/// The registry key path.
#[must_use]
pub fn get_component_user_data_key(sid: &str, squid: &str) -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\{sid}\\Components\\{squid}")
}

/// Returns the registry key path for an upgrade code.
///
/// # Arguments
///
/// * `squid` - The encoded upgrade code SQUID.
///
/// # Returns
///
/// The registry key path.
#[must_use]
pub fn get_upgrade_code_key(squid: &str) -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UpgradeCodes\\{squid}")
}

/// Returns the registry key path for product uninstallation.
///
/// # Arguments
///
/// * `product_code` - The standard product code GUID.
///
/// # Returns
///
/// The registry key path.
#[must_use]
pub fn get_uninstall_key(product_code: &str) -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{product_code}")
}

/// Returns the registry key path for a user's product features.
///
/// # Arguments
///
/// * `squid` - The encoded product SQUID.
///
/// # Returns
///
/// The registry key path.
#[must_use]
pub fn get_user_product_key(squid: &str) -> String {
    format!("Software\\Microsoft\\Installer\\Products\\{squid}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_key_generators() {
        assert_eq!(get_product_user_data_key("S-1-5-18", "SQUID"), "Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18\\Products\\SQUID");
        assert_eq!(get_component_user_data_key("S-1-5-18", "SQUID"), "Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18\\Components\\SQUID");
        assert_eq!(
            get_upgrade_code_key("SQUID"),
            "Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UpgradeCodes\\SQUID"
        );
        assert_eq!(
            get_uninstall_key("{GUID}"),
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{GUID}"
        );
        assert_eq!(
            get_user_product_key("SQUID"),
            "Software\\Microsoft\\Installer\\Products\\SQUID"
        );
    }

    /// Verifies lossless [`Guid`] <-> [`Squid`] conversions and strict rejection of malformed inputs.
    #[test]
    fn test_encode_decode_squid() -> Result<()> {
        let original_guid = "{01234567-89ab-cdef-0123-456789abcdef}";
        let canonical_guid = "{01234567-89AB-CDEF-0123-456789ABCDEF}";
        let expected_squid = "76543210BA98FEDC1032547698BADCFE";

        let encoded = encode_squid(original_guid)?;
        crate::check_eq!(encoded, expected_squid);
        crate::check_eq!(
            encode_squid("01234567-89AB-CDEF-0123-456789ABCDEF")?,
            expected_squid
        );
        crate::check_eq!(
            encode_squid("0123456789abcdef0123456789ABCDEF")?,
            expected_squid
        );

        let decoded = decode_squid(&encoded.to_ascii_lowercase())?;
        crate::check_eq!(decoded, canonical_guid);

        // Strong Guid & Squid round-trip via FromStr / From / Display / Debug / Default
        let parsed_guid: Guid = original_guid.parse()?;
        crate::check_eq!(Guid::from_bytes(*parsed_guid.as_bytes()), parsed_guid);
        let squid_val = Squid::from(parsed_guid);
        crate::check_eq!(squid_val.as_str(), expected_squid);
        crate::check_eq!(format!("{squid_val:?}"), format!("Squid({expected_squid})"));
        let roundtrip_guid = Guid::from(squid_val);
        crate::check_eq!(roundtrip_guid, parsed_guid);
        let parsed_squid: Squid = expected_squid.parse()?;
        crate::check_eq!(parsed_squid, squid_val);
        crate::check_eq!(
            Squid::default().as_str(),
            "00000000000000000000000000000000"
        );
        crate::check_eq!(decode_upper_hex_nibble(b'F'), 15);

        // Strict validation errors (short, unbalanced braces, bad hyphens, non-hex, scattered hex, UTF-8)
        for bad_guid in [
            "123",
            "{01234567-89AB-CDEF-0123-456789ABCDEF",
            "01234567-89AB-CDEF-0123-456789ABCDEF}",
            "0123456-789AB-CDEF-0123-456789ABCDEF",
            "01234567-89A-BCDEF-0123-456789ABCDEF",
            "01234567-89AB-CDE-F0123-456789ABCDEF",
            "01234567-89AB-CDEF-012-3456789ABCDEF",
            "01234567-89AB-CDEF-0123-456789ABCDEG",
            "0123456789abcdef0123456789abcdeg",
            "hello 0123456789abcdef0123456789abcdef world",
        ] {
            crate::check!(
                matches!(encode_squid(bad_guid), Err(MsiError::Validation { .. })),
                "expected rejection for '{bad_guid}'"
            );
        }

        // 32-byte multi-byte UTF-8 string (16 two-byte characters = 32 bytes!) and non-hex 32-char ASCII
        let multibyte_32_bytes = "\u{00E9}".repeat(16);
        crate::check_eq!(multibyte_32_bytes.len(), 32);
        crate::check!(matches!(
            decode_squid(&multibyte_32_bytes),
            Err(MsiError::Validation { .. })
        ));
        crate::check!(matches!(
            decode_squid("ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ"),
            Err(MsiError::Validation { .. })
        ));
        crate::check!(matches!(
            decode_squid("123"),
            Err(MsiError::Validation { .. })
        ));

        Ok(())
    }
}
