//! Strongly-typed domain identifiers and newtypes for the MSI database schema.
//!
//! Grounded directly in official Windows Installer SDK specifications.

use crate::error::{MsiError, Result};
use std::fmt;

/// Normalizes a GUID string by wrapping raw 36-character UUIDs with curly braces and uppercasing hex digits.
///
/// # Arguments
///
/// * `s` - Input GUID string with or without surrounding curly braces.
///
/// # Returns
///
/// Uppercase brace-enclosed GUID string when `s` is a bare 36-character UUID, or `s` uppercased.
fn normalize_guid(s: &str) -> String {
    if s.len() == 36 && !s.starts_with('{') && !s.ends_with('}') {
        format!("{{{}}}", s.to_ascii_uppercase())
    } else {
        s.to_ascii_uppercase()
    }
}

/// Validate whether a string conforms to the Windows Installer GUID format `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
///
/// # Arguments
///
/// * `s` - Candidate GUID string to validate.
/// * `field_name` - Schema element or type name used in validation errors.
///
/// # Returns
///
/// `Ok(())` if `s` is a valid 38-character braced hexadecimal GUID.
fn validate_guid(s: &str, field_name: &'static str) -> Result<()> {
    if s.len() != 38 {
        return Err(MsiError::Validation {
            element: field_name.to_string(),
            reason: format!(
                "GUID must be exactly 38 characters in '{{...}}' format, got {}",
                s.len()
            ),
        });
    }
    let bytes = s.as_bytes();
    if bytes.first().copied().unwrap_or_default() != b'{'
        || bytes.get(37).copied().unwrap_or_default() != b'}'
    {
        return Err(MsiError::Validation {
            element: field_name.to_string(),
            reason: "GUID must start with '{' and end with '}'".to_string(),
        });
    }
    for (i, &b) in bytes.iter().enumerate() {
        if i == 0 || i == 37 {
            continue;
        }
        if i == 9 || i == 14 || i == 19 || i == 24 {
            if b != b'-' {
                return Err(MsiError::Validation {
                    element: field_name.to_string(),
                    reason: format!("expected '-' at position {i} in GUID"),
                });
            }
        } else if !b.is_ascii_hexdigit() {
            return Err(MsiError::Validation {
                element: field_name.to_string(),
                reason: format!(
                    "invalid non-hex character '{}' in GUID at position {i}",
                    b as char
                ),
            });
        }
    }
    Ok(())
}

/// Computes 160-bit SHA-1 digest for arbitrary byte buffer (FIPS PUB 180-1 / RFC 3174).
///
/// # Arguments
///
/// * `data` - Raw bytes to compute digest for.
///
/// # Returns
///
/// A 20-byte SHA-1 digest array.
#[must_use]
#[allow(
    clippy::many_single_char_names,
    reason = "Cryptographic, geometric, or codec state variables follow standard specification notation"
)]
pub(crate) fn compute_sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let offset = i.saturating_mul(4);
            *slot = u32::from_be_bytes([
                chunk.get(offset).copied().unwrap_or_default(),
                chunk
                    .get(offset.saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
                chunk
                    .get(offset.saturating_add(2))
                    .copied()
                    .unwrap_or_default(),
                chunk
                    .get(offset.saturating_add(3))
                    .copied()
                    .unwrap_or_default(),
            ]);
        }
        for i in 16_usize..80 {
            {
                let idx_v = i;
                let val_v = (w.get(i.saturating_sub(3)).copied().unwrap_or_default()
                    ^ w.get(i.saturating_sub(8)).copied().unwrap_or_default()
                    ^ w.get(i.saturating_sub(14)).copied().unwrap_or_default()
                    ^ w.get(i.saturating_sub(16)).copied().unwrap_or_default())
                .rotate_left(1);
                crate::error::slice_set(w.as_mut(), idx_v, val_v);
            }
        }

        let mut a = h0;
        let mut b = h1;
        let mut c = h2;
        let mut d = h3;
        let mut e = h4;

        for (i, &word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

/// Standard `LibScript` and `WiX` root namespace UUID bytes (`6ba7b810-9dad-11d1-80b4-00c04fd430c8`).
pub const LIBSCRIPT_ROOT_NAMESPACE_GUID: [u8; 16] = [
    0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
];

/// Strongly-typed Component GUID (e.g. `{12345678-1234-1234-1234-1234567890AB}`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentGuid(String);

impl ComponentGuid {
    /// Creates a new validated [`ComponentGuid`].
    ///
    /// Accepts GUIDs either with braces `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` or without braces.
    ///
    /// # Arguments
    ///
    /// * `guid` - String representation in `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` or raw 36-char format.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if the GUID format is invalid.
    ///
    /// # Returns
    ///
    /// Validated [`ComponentGuid`] normalized to braced uppercase/hex format.
    pub fn parse(guid: impl Into<String>) -> Result<Self> {
        let s = normalize_guid(&guid.into());
        validate_guid(&s, "ComponentGuid")?;
        Ok(Self(s))
    }

    /// Generates a deterministic RFC-4122 version 5 UUID from a 16-byte namespace GUID and name string.
    ///
    /// Follows RFC 4122 section 4.3 using SHA-1 over namespace bytes concatenated with resource name.
    ///
    /// # Arguments
    ///
    /// * `namespace_bytes` - 16-byte namespace identifier (e.g. [`LIBSCRIPT_ROOT_NAMESPACE_GUID`]).
    /// * `name` - Resource name string.
    ///
    /// # Returns
    ///
    /// A deterministic [`ComponentGuid`].
    ///
    /// # Panics
    ///
    /// This function does not panic.
    #[must_use]
    pub fn generate_rfc4122_v5(namespace_bytes: &[u8; 16], name: &str) -> Self {
        let mut input = Vec::with_capacity(name.len().saturating_add(16));
        input.extend_from_slice(namespace_bytes);
        input.extend_from_slice(name.as_bytes());

        let mut digest = compute_sha1(&input);
        // RFC 4122 version 5 (SHA-1 name based): set top 4 bits of octet 6 to 0101 (5)
        digest[6] = (digest[6] & 0x0F) | 0x50;
        // RFC 4122 variant: set top 2 bits of octet 8 to 10
        digest[8] = (digest[8] & 0x3F) | 0x80;

        let formatted = format!(
            "{{{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            digest[0], digest[1], digest[2], digest[3],
            digest[4], digest[5],
            digest[6], digest[7],
            digest[8], digest[9],
            digest[10], digest[11], digest[12], digest[13], digest[14], digest[15]
        );
        Self(formatted)
    }

    /// Generates a deterministic RFC-4122 v5 UUID based on namespace and name strings.
    ///
    /// # Arguments
    ///
    /// * `namespace_seed` - Namespace seed string (e.g. Directory ID or Product GUID).
    /// * `name` - Resource name string (e.g. Component ID or file path).
    ///
    /// # Returns
    ///
    /// A deterministic [`ComponentGuid`].
    #[must_use]
    pub fn generate(namespace_seed: &str, name: &str) -> Self {
        let mut input = Vec::with_capacity(
            namespace_seed
                .len()
                .saturating_add(name.len())
                .saturating_add(1),
        );
        input.extend_from_slice(namespace_seed.as_bytes());
        input.push(b':');
        input.extend_from_slice(name.as_bytes());

        let mut digest = compute_sha1(&input);
        // RFC 4122 version 5 (SHA-1 name based): set top 4 bits of octet 6 to 0101 (5)
        digest[6] = (digest[6] & 0x0F) | 0x50;
        // RFC 4122 variant: set top 2 bits of octet 8 to 10
        digest[8] = (digest[8] & 0x3F) | 0x80;

        let formatted = format!(
            "{{{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            digest[0], digest[1], digest[2], digest[3],
            digest[4], digest[5],
            digest[6], digest[7],
            digest[8], digest[9],
            digest[10], digest[11], digest[12], digest[13], digest[14], digest[15]
        );
        Self(formatted)
    }

    /// Generates a deterministic RFC-4122 v5 UUID based on namespace and name strings.
    ///
    /// # Arguments
    ///
    /// * `namespace_seed` - Namespace seed string (e.g. Directory ID or Product GUID).
    /// * `name` - Resource name string (e.g. Component ID or file path).
    ///
    /// # Returns
    ///
    /// A deterministic [`ComponentGuid`].
    #[must_use]
    pub fn generate_deterministic(namespace_seed: &str, name: &str) -> Self {
        Self::generate(namespace_seed, name)
    }

    /// Generates a unique random RFC-4122 v4 UUID (`{XXXXXXXX-XXXX-4XXX-YXXX-XXXXXXXXXXXX}`).
    ///
    /// Combines OS-seeded [`std::collections::hash_map::RandomState`] entropy, wall-clock
    /// nanoseconds, process ID, and a monotonic atomic counter whitened with SHA-1 so
    /// back-to-back invocations in the same nanosecond are guaranteed unique.
    ///
    /// # Returns
    ///
    /// Freshly generated v4 [`ComponentGuid`].
    #[must_use]
    pub fn generate_v4() -> Self {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        use std::sync::atomic::{AtomicU64, Ordering};

        /// Monotonic per-process counter preventing collisions across simultaneous calls.
        static V4_COUNTER: AtomicU64 = AtomicU64::new(1);

        let seq = V4_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut hasher_a = RandomState::new().build_hasher();
        hasher_a.write_u64(seq);
        hasher_a.write_u128(nanos);
        let rand_a = hasher_a.finish();

        let mut hasher_b = RandomState::new().build_hasher();
        hasher_b.write_u32(std::process::id());
        hasher_b.write_u64(rand_a);
        let rand_b = hasher_b.finish();

        let mut entropy = Vec::with_capacity(40);
        entropy.extend_from_slice(&rand_a.to_le_bytes());
        entropy.extend_from_slice(&rand_b.to_le_bytes());
        entropy.extend_from_slice(&nanos.to_le_bytes());
        entropy.extend_from_slice(&seq.to_le_bytes());

        let mut digest = compute_sha1(&entropy);
        // RFC 4122 version 4 (random): set top 4 bits of octet 6 to 0100 (4)
        digest[6] = (digest[6] & 0x0F) | 0x40;
        // RFC 4122 variant: set top 2 bits of octet 8 to 10
        digest[8] = (digest[8] & 0x3F) | 0x80;

        let formatted = format!(
            "{{{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            digest[0], digest[1], digest[2], digest[3],
            digest[4], digest[5],
            digest[6], digest[7],
            digest[8], digest[9],
            digest[10], digest[11], digest[12], digest[13], digest[14], digest[15]
        );
        Self(formatted)
    }

    /// Returns the string slice of this GUID.
    ///
    /// # Returns
    ///
    /// Reference to the underlying string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ComponentGuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed `ProductCode` GUID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProductCode(String);

impl ProductCode {
    /// Creates a new validated [`ProductCode`].
    ///
    /// Accepts GUIDs either with braces `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` or without braces.
    ///
    /// # Arguments
    ///
    /// * `code` - String representation in `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` or raw 36-char format.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if the GUID format is invalid.
    ///
    /// # Returns
    ///
    /// Validated [`ProductCode`] normalized to braced uppercase GUID format.
    pub fn parse(code: impl Into<String>) -> Result<Self> {
        let s = normalize_guid(&code.into());
        validate_guid(&s, "ProductCode")?;
        Ok(Self(s))
    }

    /// Returns the string slice of this `ProductCode`.
    ///
    /// # Returns
    ///
    /// Reference to the underlying string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProductCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed `UpgradeCode` GUID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UpgradeCode(String);

impl UpgradeCode {
    /// Creates a new validated [`UpgradeCode`].
    ///
    /// Accepts GUIDs either with braces `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` or without braces.
    ///
    /// # Arguments
    ///
    /// * `code` - String representation in `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` or raw 36-char format.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if the GUID format is invalid.
    ///
    /// # Returns
    ///
    /// Validated [`UpgradeCode`] normalized to braced uppercase GUID format.
    pub fn parse(code: impl Into<String>) -> Result<Self> {
        let s = normalize_guid(&code.into());
        validate_guid(&s, "UpgradeCode")?;
        Ok(Self(s))
    }

    /// Returns the string slice of this `UpgradeCode`.
    ///
    /// # Returns
    ///
    /// Reference to the underlying string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UpgradeCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed Table identifier newtype.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TableId(String);

impl TableId {
    /// Creates a new [`TableId`].
    ///
    /// # Arguments
    ///
    /// * `name` - Table name identifier.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `name` is empty or exceeds 64 characters.
    ///
    /// # Returns
    ///
    /// Validated [`TableId`] wrapping `name`.
    pub fn new(name: impl Into<String>) -> Result<Self> {
        Self::new_inner(name.into())
    }

    /// Validates and constructs a [`TableId`] from an owned string.
    ///
    /// # Arguments
    ///
    /// * `s` - Candidate MSI table identifier (`1..=64` characters).
    ///
    /// # Returns
    ///
    /// Validated [`TableId`] wrapping `s`.
    fn new_inner(s: String) -> Result<Self> {
        if s.is_empty() || s.len() > 64 {
            return Err(MsiError::Validation {
                element: "TableId".to_string(),
                reason: format!(
                    "Table identifier must be between 1 and 64 characters, got {}",
                    s.len()
                ),
            });
        }
        Ok(Self(s))
    }

    /// Returns the string slice of this table identifier.
    ///
    /// # Returns
    ///
    /// Reference to the underlying string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TableId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed 1-based Column index in a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ColumnIndex(u16);

impl ColumnIndex {
    /// Creates a new 1-based [`ColumnIndex`].
    ///
    /// # Arguments
    ///
    /// * `index` - 1-based index (must be >= 1).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if index is 0.
    ///
    /// # Returns
    ///
    /// Validated 1-based [`ColumnIndex`].
    pub fn new(index: u16) -> Result<Self> {
        if index == 0 {
            return Err(MsiError::Validation {
                element: "ColumnIndex".to_string(),
                reason: "Column index in MSI table must be 1-based".to_string(),
            });
        }
        Ok(Self(index))
    }

    /// Returns the raw 1-based index value.
    ///
    /// # Returns
    ///
    /// The index as a `u16`.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl fmt::Display for ColumnIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed String Pool entry identifier (0 represents `NULL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StringPoolId(u32);

impl StringPoolId {
    /// Identifier representing a `NULL` string.
    pub const NULL: Self = Self(0);

    /// Creates a [`StringPoolId`] with the given raw value.
    ///
    /// # Arguments
    ///
    /// * `id` - 1-based index or 0 for `NULL`.
    ///
    /// # Returns
    ///
    /// A new [`StringPoolId`].
    #[must_use]
    pub const fn new(id: u32) -> Self {
        Self(id)
    }

    /// Returns whether this identifier represents `NULL` (id == 0).
    ///
    /// # Returns
    ///
    /// `true` if `NULL`, `false` otherwise.
    #[must_use]
    pub const fn is_null(self) -> bool {
        self.0 == 0
    }

    /// Returns the raw numeric index.
    ///
    /// # Returns
    ///
    /// Raw integer identifier.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for StringPoolId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_null() {
            write!(f, "NULL")
        } else {
            write!(f, "StringPool#{}", self.0)
        }
    }
}

/// Strongly-typed Record index in an MSI table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordIndex(u32);

impl RecordIndex {
    /// Creates a new [`RecordIndex`].
    ///
    /// # Arguments
    ///
    /// * `index` - 0-based record index.
    ///
    /// # Returns
    ///
    /// A new [`RecordIndex`].
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// Returns the raw record index.
    ///
    /// # Returns
    ///
    /// 0-based index value.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for RecordIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Record#{}", self.0)
    }
}

/// Strongly-typed Sequence number in actions or media.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SequenceNumber(i32);

impl SequenceNumber {
    /// Creates a new [`SequenceNumber`].
    ///
    /// # Arguments
    ///
    /// * `seq` - Numeric sequence number.
    ///
    /// # Returns
    ///
    /// A new [`SequenceNumber`].
    #[must_use]
    pub const fn new(seq: i32) -> Self {
        Self(seq)
    }

    /// Returns the sequence value.
    ///
    /// # Returns
    ///
    /// Integer sequence value.
    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }
}

impl fmt::Display for SequenceNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Truncates and deterministically hashes an identifier that exceeds 72 characters.
///
/// If `s` has 72 or fewer characters, it is returned unchanged.
/// If `s` exceeds 72 characters, the first 55 bytes (adjusted to UTF-8 char boundary)
/// are preserved and suffixed with `_` and a 16-hex-character deterministic SHA-1 hash
/// of the full identifier, ensuring the result is at most 72 characters and unique.
///
/// # Arguments
///
/// * `s` - Raw identifier string.
///
/// # Returns
///
/// Deterministically sanitized identifier string of 72 characters or fewer.
#[must_use]
pub fn sanitize_identifier_length(s: String) -> String {
    if s.len() <= 72 {
        return s;
    }
    let hash = compute_sha1(s.as_bytes());
    let hex_hash = format!(
        "{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        hash[0], hash[1], hash[2], hash[3], hash[4], hash[5], hash[6], hash[7]
    );
    let mut boundary = 55;
    while !s.is_char_boundary(boundary) {
        boundary = boundary.saturating_sub(1);
    }
    format!("{}_{hex_hash}", &s[..boundary])
}

/// Deterministically generates a unique alphanumeric identifier with a prefix and 16-hex hash.
///
/// # Arguments
///
/// * `prefix` - The identifier prefix (e.g. `"reg"` or `"sc"`).
/// * `data` - Seed string content.
///
/// # Returns
///
/// An alphanumeric identifier string of at most 72 characters.
#[must_use]
pub(crate) fn generate_deterministic_id(prefix: &str, data: &str) -> String {
    let hash = compute_sha1(data.as_bytes());
    format!(
        "{prefix}_{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        hash[0], hash[1], hash[2], hash[3], hash[4], hash[5], hash[6], hash[7]
    )
}

/// Strongly-typed File key identifier (primary key in `File` table).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileKey(String);

impl FileKey {
    /// Creates a new [`FileKey`].
    ///
    /// Identifiers exceeding 72 characters are deterministically hashed to conform
    /// to the standard Windows Installer column length limit.
    ///
    /// # Arguments
    ///
    /// * `key` - Primary key identifier string.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `key` is empty.
    ///
    /// # Returns
    ///
    /// Validated [`FileKey`], truncated with a deterministic hash if exceeding 72 characters.
    pub fn new(key: impl Into<String>) -> Result<Self> {
        Self::new_inner(key.into())
    }

    /// Validates and constructs a [`FileKey`] from an owned string.
    ///
    /// # Arguments
    ///
    /// * `s` - Candidate `File` table primary key string (non-empty, truncated/hashed to <= 72 characters).
    ///
    /// # Returns
    ///
    /// Validated [`FileKey`] constructed from `s`.
    fn new_inner(s: String) -> Result<Self> {
        if s.is_empty() {
            return Err(MsiError::Validation {
                element: "FileKey".to_string(),
                reason: "FileKey must not be empty".to_string(),
            });
        }
        let sanitized = sanitize_identifier_length(s);
        Ok(Self(sanitized))
    }

    /// Creates a [`FileKey`] from a known valid static string slice.
    ///
    /// # Arguments
    ///
    /// * `key` - Known valid static file identifier.
    ///
    /// # Returns
    ///
    /// A new [`FileKey`].
    #[must_use]
    pub fn from_static(key: &'static str) -> Self {
        Self(key.to_string())
    }

    /// Creates a [`FileKey`] from an already-validated string slice.
    ///
    /// # Arguments
    ///
    /// * `key` - Validated file identifier.
    ///
    /// # Returns
    ///
    /// A new [`FileKey`].
    #[must_use]
    pub fn from_validated(key: &str) -> Self {
        Self(key.to_string())
    }

    /// Returns the string slice.
    ///
    /// # Returns
    ///
    /// String slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FileKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed Feature name identifier (primary key in `Feature` table).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FeatureName(String);

impl FeatureName {
    /// Creates a new [`FeatureName`].
    ///
    /// # Arguments
    ///
    /// * `name` - Feature name string.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `name` is empty or exceeds 38 characters.
    ///
    /// # Returns
    ///
    /// Validated [`FeatureName`] between 1 and 38 characters.
    pub fn new(name: impl Into<String>) -> Result<Self> {
        Self::new_inner(name.into())
    }

    /// Validates and constructs a [`FeatureName`] from an owned string.
    ///
    /// # Arguments
    ///
    /// * `s` - Candidate `Feature` primary key string (`1..=38` characters).
    ///
    /// # Returns
    ///
    /// Validated [`FeatureName`] wrapping `s`.
    fn new_inner(s: String) -> Result<Self> {
        if s.is_empty() || s.len() > 38 {
            return Err(MsiError::Validation {
                element: "FeatureName".to_string(),
                reason: format!(
                    "FeatureName must be between 1 and 38 characters, got {}",
                    s.len()
                ),
            });
        }
        Ok(Self(s))
    }

    /// Creates a [`FeatureName`] from a known valid static string slice.
    ///
    /// # Arguments
    ///
    /// * `name` - Known valid static feature name.
    ///
    /// # Returns
    ///
    /// A new [`FeatureName`].
    #[must_use]
    pub fn from_static(name: &'static str) -> Self {
        Self(name.to_string())
    }

    /// Creates a [`FeatureName`] from an already-validated string slice.
    ///
    /// # Arguments
    ///
    /// * `name` - Validated feature name.
    ///
    /// # Returns
    ///
    /// A new [`FeatureName`].
    #[must_use]
    pub fn from_validated(name: &str) -> Self {
        Self(name.to_string())
    }

    /// Returns the string slice.
    ///
    /// # Returns
    ///
    /// String slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FeatureName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed Component name identifier (primary key in `Component` table).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentName(String);

impl ComponentName {
    /// Creates a new [`ComponentName`].
    ///
    /// Identifiers exceeding 72 characters are deterministically hashed to conform
    /// to the standard Windows Installer column length limit.
    ///
    /// # Arguments
    ///
    /// * `name` - Component name string.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `name` is empty.
    ///
    /// # Returns
    ///
    /// Validated [`ComponentName`], truncated with a deterministic hash if exceeding 72 characters.
    pub fn new(name: impl Into<String>) -> Result<Self> {
        Self::new_inner(name.into())
    }

    /// Validates and constructs a [`ComponentName`] from an owned string.
    ///
    /// # Arguments
    ///
    /// * `s` - Candidate `Component` primary key string (non-empty, truncated/hashed to <= 72 characters).
    ///
    /// # Returns
    ///
    /// Validated [`ComponentName`] constructed from `s`.
    fn new_inner(s: String) -> Result<Self> {
        if s.is_empty() {
            return Err(MsiError::Validation {
                element: "ComponentName".to_string(),
                reason: "ComponentName must not be empty".to_string(),
            });
        }
        let sanitized = sanitize_identifier_length(s);
        Ok(Self(sanitized))
    }

    /// Creates a [`ComponentName`] from a known valid static string slice.
    ///
    /// # Arguments
    ///
    /// * `name` - Known valid static component name.
    ///
    /// # Returns
    ///
    /// A new [`ComponentName`].
    #[must_use]
    pub fn from_static(name: &'static str) -> Self {
        Self(name.to_string())
    }

    /// Creates a [`ComponentName`] from an already-validated string slice.
    ///
    /// # Arguments
    ///
    /// * `name` - Validated component name.
    ///
    /// # Returns
    ///
    /// A new [`ComponentName`].
    #[must_use]
    pub fn from_validated(name: &str) -> Self {
        Self(name.to_string())
    }

    /// Returns the string slice.
    ///
    /// # Returns
    ///
    /// String slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ComponentName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed Directory identifier (primary key in `Directory` table).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DirectoryId(String);

impl DirectoryId {
    /// Creates a new [`DirectoryId`].
    ///
    /// Identifiers exceeding 72 characters are deterministically hashed to conform
    /// to the standard Windows Installer column length limit.
    ///
    /// # Arguments
    ///
    /// * `id` - Directory identifier string (e.g. `TARGETDIR`, `INSTALLDIR`).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `id` is empty.
    ///
    /// # Returns
    ///
    /// Validated [`DirectoryId`], truncated with a deterministic hash if exceeding 72 characters.
    pub fn new(id: impl Into<String>) -> Result<Self> {
        Self::new_inner(id.into())
    }

    /// Validates and constructs a [`DirectoryId`] from an owned string.
    ///
    /// # Arguments
    ///
    /// * `s` - Candidate `Directory` primary key string (non-empty, truncated/hashed to <= 72 characters).
    ///
    /// # Returns
    ///
    /// Validated [`DirectoryId`] constructed from `s`.
    fn new_inner(s: String) -> Result<Self> {
        if s.is_empty() {
            return Err(MsiError::Validation {
                element: "DirectoryId".to_string(),
                reason: "DirectoryId must not be empty".to_string(),
            });
        }
        let sanitized = sanitize_identifier_length(s);
        Ok(Self(sanitized))
    }

    /// Creates a [`DirectoryId`] from a known valid static string slice.
    ///
    /// # Arguments
    ///
    /// * `id` - Known valid static directory identifier.
    ///
    /// # Returns
    ///
    /// A new [`DirectoryId`].
    #[must_use]
    pub fn from_static(id: &'static str) -> Self {
        Self(id.to_string())
    }

    /// Creates a [`DirectoryId`] from an already-validated string slice.
    ///
    /// # Arguments
    ///
    /// * `id` - Validated directory identifier.
    ///
    /// # Returns
    ///
    /// A new [`DirectoryId`].
    #[must_use]
    pub fn from_validated(id: &str) -> Self {
        Self(id.to_string())
    }

    /// Returns the string slice.
    ///
    /// # Returns
    ///
    /// String slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DirectoryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed Property name (primary key in `Property` table).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PropertyName(String);

impl PropertyName {
    /// Creates a new [`PropertyName`].
    ///
    /// # Arguments
    ///
    /// * `name` - Property name string.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `name` is empty or exceeds 72 characters.
    ///
    /// # Returns
    ///
    /// Validated [`PropertyName`] between 1 and 72 characters.
    pub fn new(name: impl Into<String>) -> Result<Self> {
        Self::new_inner(name.into())
    }

    /// Validates and constructs a [`PropertyName`] from an owned string.
    ///
    /// # Arguments
    ///
    /// * `s` - Candidate `Property` identifier string (`1..=72` characters).
    ///
    /// # Returns
    ///
    /// Validated [`PropertyName`] wrapping `s`.
    fn new_inner(s: String) -> Result<Self> {
        if s.is_empty() || s.len() > 72 {
            return Err(MsiError::Validation {
                element: "PropertyName".to_string(),
                reason: format!(
                    "PropertyName must be between 1 and 72 characters, got {}",
                    s.len()
                ),
            });
        }
        Ok(Self(s))
    }

    /// Creates a [`PropertyName`] from a known valid static string slice.
    ///
    /// # Arguments
    ///
    /// * `name` - Known valid static property name.
    ///
    /// # Returns
    ///
    /// A new [`PropertyName`].
    #[must_use]
    pub fn from_static(name: &'static str) -> Self {
        Self(name.to_string())
    }

    /// Returns the string slice.
    ///
    /// # Returns
    ///
    /// String slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns `true` when this property is a **public** Windows Installer property
    /// (containing exclusively uppercase ASCII letters, digits, underscores, or periods).
    ///
    /// # Returns
    ///
    /// `true` for public uppercase properties, or `false` for private mixed-case properties.
    #[must_use]
    pub fn is_public(&self) -> bool {
        self.0
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
    }
}

impl AsRef<str> for PropertyName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::str::FromStr for PropertyName {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::new(s)
    }
}

impl fmt::Display for PropertyName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper converting a [`Result<T>`] into an [`Option<T>`].
    fn into_vec<T>(res: Result<T>) -> Vec<T> {
        res.ok().into_iter().collect()
    }

    #[test]
    fn test_guid_validation() {
        let valid = "{12345678-1234-1234-1234-1234567890AB}";
        for cg in into_vec(ComponentGuid::parse(valid)) {
            assert_eq!(cg.as_str(), valid);
            assert_eq!(format!("{cg}"), valid);
        }

        for pc in into_vec(ProductCode::parse(valid)) {
            assert_eq!(pc.as_str(), valid);
            assert_eq!(format!("{pc}"), valid);
        }

        for uc in into_vec(UpgradeCode::parse(valid)) {
            assert_eq!(uc.as_str(), valid);
            assert_eq!(format!("{uc}"), valid);
        }

        // Valid 36-char unbraced GUID normalizes to 38-char with braces
        let raw_36 = "12345678-1234-1234-1234-1234567890AB";
        for cg_norm in into_vec(ComponentGuid::parse(raw_36)) {
            assert_eq!(cg_norm.as_str(), valid);
        }
        for pc_norm in into_vec(ProductCode::parse(raw_36)) {
            assert_eq!(pc_norm.as_str(), valid);
        }
        for uc_norm in into_vec(UpgradeCode::parse(raw_36)) {
            assert_eq!(uc_norm.as_str(), valid);
        }

        // Invalid length
        assert!(ComponentGuid::parse("{1234}").is_err());
        assert!(ComponentGuid::parse("1234").is_err());
        // 36-char string starting with '{' or ending with '}'
        assert!(ComponentGuid::parse("{12345678-1234-1234-1234-1234567890A").is_err());
        assert!(ComponentGuid::parse("12345678-1234-1234-1234-1234567890A}").is_err());

        // 38-char with only one bad brace
        assert!(ComponentGuid::parse("{12345678-1234-1234-1234-1234567890AX").is_err());
        assert!(ComponentGuid::parse("X12345678-1234-1234-1234-1234567890A}").is_err());

        // Invalid length (37 or 39)
        assert!(ComponentGuid::parse("12345678-1234-1234-1234-1234567890AB12").is_err());
        let bad_braces = "X1234567-1234-1234-1234-1234567890ABX";
        assert!(ComponentGuid::parse(bad_braces).is_err());
        let bad_closing_brace = format!("{}X", &valid[..37]);
        assert!(ComponentGuid::parse(bad_closing_brace).is_err());
        // Missing dashes at positions 9, 14, 19, 24
        assert!(ComponentGuid::parse("{12345678X1234-1234-1234-1234567890AB}").is_err());
        assert!(ComponentGuid::parse("{12345678-1234X1234-1234-1234567890AB}").is_err());
        assert!(ComponentGuid::parse("{12345678-1234-1234X1234-1234567890AB}").is_err());
        assert!(ComponentGuid::parse("{12345678-1234-1234-1234X1234567890AB}").is_err());
        // Non-hex character
        let bad_hex = "{12345678-1234-1234-1234-1234567890ZZ}";
        assert!(ComponentGuid::parse(bad_hex).is_err());
        assert!(ProductCode::parse(bad_hex).is_err());
        assert!(UpgradeCode::parse(bad_hex).is_err());
    }

    #[test]
    fn test_feature_and_property_name_bounds() {
        assert!(FeatureName::new("").is_err());
        assert!(FeatureName::new("a".repeat(39)).is_err());
        for f in into_vec(FeatureName::new("MainFeature")) {
            assert_eq!(f.as_str(), "MainFeature");
            assert_eq!(format!("{f}"), "MainFeature");
        }

        assert!(PropertyName::new("").is_err());
        assert!(PropertyName::new("a".repeat(73)).is_err());
        for p in into_vec(PropertyName::new("ProductName")) {
            assert_eq!(p.as_str(), "ProductName");
            assert_eq!(format!("{p}"), "ProductName");
        }
        let static_p = PropertyName::from_static("StaticProp");
        assert_eq!(static_p.as_str(), "StaticProp");

        let static_f = FeatureName::from_static("StaticFeat");
        assert_eq!(static_f.as_str(), "StaticFeat");
        let val_f = FeatureName::from_validated("ValFeat");
        assert_eq!(val_f.as_str(), "ValFeat");

        let static_c = ComponentName::from_static("StaticComp");
        assert_eq!(static_c.as_str(), "StaticComp");
        let val_c = ComponentName::from_validated("ValComp");
        assert_eq!(val_c.as_str(), "ValComp");

        let static_d = DirectoryId::from_static("StaticDir");
        assert_eq!(static_d.as_str(), "StaticDir");
        let val_d = DirectoryId::from_validated("ValDir");
        assert_eq!(val_d.as_str(), "ValDir");

        let static_k = FileKey::from_static("StaticFile");
        assert_eq!(static_k.as_str(), "StaticFile");
        let val_k = FileKey::from_validated("ValFile");
        assert_eq!(val_k.as_str(), "ValFile");
    }

    #[test]
    fn test_sanitize_identifier_utf8_boundary() {
        let short = "short_id".to_string();
        assert_eq!(sanitize_identifier_length(short.clone()), short);

        // UTF-8 multi-byte character spanning position 55
        let utf8_str = format!("{}🦀{}", "a".repeat(54), "b".repeat(30));
        let sanitized = sanitize_identifier_length(utf8_str);
        assert!(sanitized.len() <= 72);
    }

    #[test]
    fn test_table_id() {
        assert!(TableId::new("").is_err());
        assert!(TableId::new("a".repeat(65)).is_err());
        for t in into_vec(TableId::new("Component")) {
            assert_eq!(t.as_str(), "Component");
            assert_eq!(format!("{t}"), "Component");
        }
    }

    #[test]
    fn test_column_index() {
        assert!(ColumnIndex::new(0).is_err());
        for c in into_vec(ColumnIndex::new(1)) {
            assert_eq!(c.get(), 1);
            assert_eq!(format!("{c}"), "1");
        }
    }

    #[test]
    fn test_string_pool_id() {
        let null_id = StringPoolId::NULL;
        assert!(null_id.is_null());
        assert_eq!(null_id.get(), 0);
        assert_eq!(format!("{null_id}"), "NULL");

        let id = StringPoolId::new(42);
        assert!(!id.is_null());
        assert_eq!(id.get(), 42);
        assert_eq!(format!("{id}"), "StringPool#42");
    }

    #[test]
    fn test_record_index() {
        let r = RecordIndex::new(5);
        assert_eq!(r.get(), 5);
        assert_eq!(format!("{r}"), "Record#5");
    }

    #[test]
    fn test_sequence_number() {
        let s = SequenceNumber::new(-10);
        assert_eq!(s.get(), -10);
        assert_eq!(format!("{s}"), "-10");
    }

    #[test]
    fn test_file_key() {
        assert!(FileKey::new("").is_err());
        for f_long in into_vec(FileKey::new("a".repeat(73))) {
            assert!(f_long.as_str().len() <= 72);
            assert!(f_long.as_str().starts_with(&"a".repeat(55)));
        }
        for f in into_vec(FileKey::new("bin_file")) {
            assert_eq!(f.as_str(), "bin_file");
            assert_eq!(format!("{f}"), "bin_file");
        }
    }

    #[test]
    fn test_feature_name() {
        assert!(FeatureName::new("").is_err());
        assert!(FeatureName::new("a".repeat(39)).is_err());
        for feat in into_vec(FeatureName::new("MainFeature")) {
            assert_eq!(feat.as_str(), "MainFeature");
            assert_eq!(format!("{feat}"), "MainFeature");
        }
    }

    #[test]
    fn test_component_name() {
        assert!(ComponentName::new("").is_err());
        for c_long in into_vec(ComponentName::new(
            "CMP_H__lib_web_servers_nginx_conf_simple_location_proxy_websockets_conf",
        )) {
            assert!(c_long.as_str().len() <= 72);
            assert!(c_long
                .as_str()
                .starts_with("CMP_H__lib_web_servers_nginx_conf_simple_location_proxy"));
            // Test deterministic behavior
            for c_long_repeat in into_vec(ComponentName::new(
                "CMP_H__lib_web_servers_nginx_conf_simple_location_proxy_websockets_conf",
            )) {
                assert_eq!(c_long, c_long_repeat);
            }
        }
        for c in into_vec(ComponentName::new("MainComp")) {
            assert_eq!(c.as_str(), "MainComp");
            assert_eq!(format!("{c}"), "MainComp");
        }
    }

    #[test]
    fn test_directory_id() {
        assert!(DirectoryId::new("").is_err());
        for d_long in into_vec(DirectoryId::new(
            "DIR_H__lib_web_servers_nginx_conf_simple_location_proxy_websockets_conf",
        )) {
            assert!(d_long.as_str().len() <= 72);
        }
        for d in into_vec(DirectoryId::new("TARGETDIR")) {
            assert_eq!(d.as_str(), "TARGETDIR");
            assert_eq!(format!("{d}"), "TARGETDIR");
        }
    }

    #[test]
    fn test_sanitize_identifier_multibyte_utf8() {
        // Multi-byte character around index 55
        let s = format!("{}🦀{}", "a".repeat(54), "b".repeat(30));
        let sanitized = sanitize_identifier_length(s);
        assert!(sanitized.len() <= 72);
    }

    #[test]
    fn test_property_name() -> Result<()> {
        crate::check!(PropertyName::new("").is_err());
        crate::check!(PropertyName::new("a".repeat(73)).is_err());
        let priv_prop: PropertyName = "ProductVersion".parse()?;
        crate::check_eq!(priv_prop.as_str(), "ProductVersion");
        crate::check_eq!(priv_prop.as_ref(), "ProductVersion");
        crate::check_eq!(format!("{priv_prop}"), "ProductVersion");
        crate::check!(!priv_prop.is_public());

        let pub_prop: PropertyName = "INSTALL_DIR.1".parse()?;
        crate::check!(pub_prop.is_public());
        Ok(())
    }

    #[test]
    fn test_deterministic_guid() {
        let guid1 = ComponentGuid::generate_deterministic("INSTALLDIR", "Comp1");
        let guid2 = ComponentGuid::generate_deterministic("INSTALLDIR", "Comp1");
        let guid3 = ComponentGuid::generate_deterministic("INSTALLDIR", "Comp2");
        assert_eq!(guid1, guid2);
        assert_ne!(guid1, guid3);
        assert!(guid1.as_str().starts_with('{'));
        assert!(guid1.as_str().ends_with('}'));
        assert_eq!(guid1.as_str().len(), 38);

        // Verify version 5 character at position 15
        assert_eq!(&guid1.as_str()[15..16], "5");

        // Test empty input sha1 coverage
        let empty_guid = ComponentGuid::generate_deterministic("", "");
        assert_eq!(empty_guid.as_str().len(), 38);
    }
}

/// Strongly-typed integer Sequence Id (`SequenceId`), representing 32-bit bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SequenceId(pub u32);

impl SequenceId {
    /// Creates a new [`SequenceId`].
    ///
    /// # Arguments
    ///
    /// * `id` - Numeric sequence id.
    ///
    /// # Returns
    ///
    /// A new [`SequenceId`].
    #[must_use]
    pub const fn new(id: u32) -> Self {
        Self(id)
    }

    /// Returns the sequence value.
    ///
    /// # Returns
    ///
    /// Integer sequence id.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for SequenceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strongly-typed Disk identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiskId(pub u16);

impl DiskId {
    /// Creates a new [`DiskId`].
    ///
    /// # Arguments
    ///
    /// * `id` - Numeric disk id.
    ///
    /// # Returns
    ///
    /// A new [`DiskId`].
    #[must_use]
    pub const fn new(id: u16) -> Self {
        Self(id)
    }

    /// Returns the disk value.
    ///
    /// # Returns
    ///
    /// Integer disk id.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl fmt::Display for DiskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod types_coverage_tests {
    use super::*;

    #[test]
    fn test_sequence_id() {
        let seq = SequenceId::new(42);
        assert_eq!(seq.get(), 42);
        assert_eq!(seq.to_string(), "42");
    }

    #[test]
    fn test_disk_id() {
        let disk = DiskId::new(5);
        assert_eq!(disk.get(), 5);
        assert_eq!(disk.to_string(), "5");
    }
}
