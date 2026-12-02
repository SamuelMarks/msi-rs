//! MSI String Pool stream serialization and deserialization (`_StringPool` & `_StringData`).

use crate::error::{MsiError, Result};
use std::collections::HashMap;

/// Standard UTF-8 Windows Installer code page (`65001`).
pub const CODEPAGE_UTF8: u16 = 65001;

/// Standard Windows ANSI Latin-1 code page (`1252`).
pub const CODEPAGE_ANSI_1252: u16 = 1252;

/// A single entry in the MSI string pool.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StringEntry {
    /// String content.
    value: String,
    /// Reference count across table records.
    ref_count: u32,
}

/// Strongly-typed MSI database String Pool manager.
///
/// Implements the dual-stream `_StringPool` and `_StringData` physical storage model.
/// Strings use 1-based indexing; index 0 represents `NULL` / empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringPool {
    /// Windows code page identifier (e.g., 65001 or 1252).
    codepage: u16,
    /// Whether `_StringPool` uses 3-byte (`0x8000` header flag) string pool indices.
    long_string_refs: bool,
    /// Ordered list of strings (index 0 corresponds to ID 1).
    entries: Vec<StringEntry>,
    /// Lookup index mapping string content to 1-based ID.
    lookup: HashMap<String, u32>,
}

impl StringPool {
    /// Creates a new, empty [`StringPool`] with the specified code page.
    ///
    /// # Arguments
    ///
    /// * `codepage` - Code page identifier (e.g. [`CODEPAGE_UTF8`] or [`CODEPAGE_ANSI_1252`]).
    ///
    /// # Returns
    ///
    /// A new initialized [`StringPool`].
    #[must_use]
    pub fn new(codepage: u16) -> Self {
        Self {
            codepage,
            long_string_refs: false,
            entries: Vec::new(),
            lookup: HashMap::new(),
        }
    }

    /// Returns the byte width (`2` or `3`) used to encode string pool references in table streams.
    ///
    /// # Returns
    ///
    /// `3` when the `0x8000` long-reference header bit is set or pool length exceeds `65534`, else `2`.
    #[must_use]
    pub fn string_ref_size(&self) -> usize {
        if self.long_string_refs || self.entries.len() > 65_534 {
            3
        } else {
            2
        }
    }

    /// Returns the database code page.
    ///
    /// # Returns
    ///
    /// Code page identifier.
    #[must_use]
    pub const fn codepage(&self) -> u16 {
        self.codepage
    }

    /// Sets the database code page.
    ///
    /// # Arguments
    ///
    /// * `cp` - New code page identifier.
    pub const fn set_codepage(&mut self, cp: u16) {
        self.codepage = cp;
    }

    /// Returns the count of distinct strings in the pool (excluding NULL).
    ///
    /// # Returns
    ///
    /// Total number of pooled strings.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if the string pool contains zero strings.
    ///
    /// # Returns
    ///
    /// `true` if empty; `false` otherwise.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Adds a string to the pool, returning its 1-based index.
    ///
    /// If the string is empty, returns `0` (representing `NULL` / empty).
    /// If the string already exists, increments its reference count and returns its existing ID.
    ///
    /// # Arguments
    ///
    /// * `val` - The string to intern.
    ///
    /// # Returns
    ///
    /// 1-based string pool index (or 0 if empty).
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    pub fn add_string(&mut self, val: &str) -> u32 {
        if val.is_empty() {
            return 0;
        }

        if let Some(&existing_id) = self.lookup.get(val) {
            let idx = existing_id.saturating_sub(1) as usize;
            crate::error::slice_with_mut(&mut self.entries, idx, |entry| {
                entry.ref_count = entry.ref_count.saturating_add(1);
            });
            return existing_id;
        }

        let new_id = self.entries.len().saturating_add(1) as u32;
        let is_oversized = val.len() > usize::from(u16::MAX);
        self.entries.push(StringEntry {
            value: val.to_string(),
            ref_count: 1,
        });
        if is_oversized {
            self.entries.push(StringEntry {
                value: String::new(),
                ref_count: 0,
            });
        }
        self.lookup.insert(val.to_string(), new_id);
        new_id
    }

    /// Retrieves a string by its 1-based index.
    ///
    /// Index `0` returns an empty string `""` representing `NULL`.
    ///
    /// # Arguments
    ///
    /// * `id` - 1-based string pool index.
    ///
    /// # Returns
    ///
    /// String slice.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::StringPoolIndexOutOfBounds`] if `id` exceeds the pool size.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    pub fn get_string(&self, id: u32) -> Result<&str> {
        if id == 0 {
            return Ok("");
        }
        let idx = id.saturating_sub(1) as usize;
        if idx >= self.entries.len() {
            return Err(MsiError::StringPoolIndexOutOfBounds {
                index: id,
                max: self.entries.len() as u32,
            });
        }
        Ok(&crate::error::slice_get(&self.entries, idx)?.value)
    }

    /// Serializes the pool into the binary payloads of `_StringPool` and `_StringData`.
    ///
    /// # Returns
    ///
    /// A tuple containing `(string_pool_bytes, string_data_bytes)`.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    pub fn serialize(&self) -> (Vec<u8>, Vec<u8>) {
        let mut pool_bytes =
            Vec::with_capacity(self.entries.len().saturating_mul(4).saturating_add(4));
        pool_bytes.extend_from_slice(&self.codepage.to_le_bytes());
        let header_flags: u16 = if self.string_ref_size() == 3 {
            0x8000
        } else {
            0
        };
        pool_bytes.extend_from_slice(&header_flags.to_le_bytes());

        let mut data_bytes = Vec::new();
        let mut idx = 0_usize;

        while let Some(entry) = self.entries.get(idx) {
            let bytes = entry.value.as_bytes();
            let ref_count = (entry.ref_count.min(65_535)) as u16;
            if bytes.len() > usize::from(u16::MAX) {
                pool_bytes.extend_from_slice(&0_u16.to_le_bytes());
                pool_bytes.extend_from_slice(&ref_count.max(1).to_le_bytes());
                pool_bytes.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                data_bytes.extend_from_slice(bytes);
                idx = idx.saturating_add(2);
            } else {
                let len = bytes.len() as u16;
                pool_bytes.extend_from_slice(&len.to_le_bytes());
                pool_bytes.extend_from_slice(&ref_count.to_le_bytes());
                data_bytes.extend_from_slice(bytes);
                idx = idx.saturating_add(1);
            }
        }

        (pool_bytes, data_bytes)
    }

    /// Deserializes a [`StringPool`] from the `_StringPool` and `_StringData` streams.
    ///
    /// # Arguments
    ///
    /// * `pool_bytes` - Content of `_StringPool` stream.
    /// * `data_bytes` - Content of `_StringData` stream.
    ///
    /// # Returns
    ///
    /// A reconstructed [`StringPool`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidStringPool`] if header or string data is malformed.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    pub fn deserialize(pool_bytes: &[u8], data_bytes: &[u8]) -> Result<Self> {
        if pool_bytes.len() < 4 {
            return Err(MsiError::InvalidStringPool {
                reason: "string pool header truncated".to_string(),
            });
        }

        let codepage = crate::error::read_u16_le(pool_bytes, 0);
        let long_string_refs = (crate::error::read_u16_le(pool_bytes, 2) & 0x8000) != 0;
        let entries_data = pool_bytes.get(4..).unwrap_or_default();

        if entries_data.len() % 4 != 0 {
            return Err(MsiError::InvalidStringPool {
                reason: format!(
                    "string pool size {} is not a multiple of 4",
                    entries_data.len()
                ),
            });
        }

        let num_entries = entries_data.len() / 4;
        let mut entries = Vec::with_capacity(num_entries);
        let mut lookup = HashMap::with_capacity(num_entries);

        let mut data_cursor = 0_usize;
        let mut i = 0_usize;
        while i < num_entries {
            let off = i.saturating_mul(4);
            let raw_len = crate::error::read_u16_le(entries_data, off);
            let ref_count = u32::from(crate::error::read_u16_le(
                entries_data,
                off.saturating_add(2),
            ));

            let (str_len, slots_used) = if raw_len == 0 && ref_count != 0 {
                let next_idx = i.saturating_add(1);
                if next_idx >= num_entries {
                    return Err(MsiError::InvalidStringPool {
                        reason: "truncated 32-bit string length entry".to_string(),
                    });
                }
                let ext_len =
                    crate::error::read_u32_le(entries_data, next_idx.saturating_mul(4)) as usize;
                (ext_len, 2_usize)
            } else {
                (usize::from(raw_len), 1_usize)
            };

            let end = data_cursor.saturating_add(str_len);
            if end > data_bytes.len() {
                return Err(MsiError::InvalidStringPool {
                    reason: format!(
                        "string data overflow: entry {i} extends beyond data stream boundary"
                    ),
                });
            }

            let raw_str_bytes = data_bytes.get(data_cursor..end).unwrap_or_default();
            let value = String::from_utf8_lossy(raw_str_bytes).to_string();
            data_cursor = end;

            let id = i.saturating_add(1) as u32;
            if !value.is_empty() {
                lookup.insert(value.clone(), id);
            }
            entries.push(StringEntry { value, ref_count });
            if slots_used == 2 {
                entries.push(StringEntry {
                    value: String::new(),
                    ref_count: 0,
                });
            }
            i = i.saturating_add(slots_used);
        }

        Ok(Self {
            codepage,
            long_string_refs,
            entries,
            lookup,
        })
    }
}

impl Default for StringPool {
    fn default() -> Self {
        Self::new(CODEPAGE_UTF8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests adding strings, interning, ref counting, and lookups.
    #[test]
    fn test_string_pool_basic() {
        let mut pool = StringPool::new(CODEPAGE_UTF8);
        assert_eq!(pool.codepage(), CODEPAGE_UTF8);
        assert!(pool.is_empty());
        assert_eq!(pool.len(), 0);

        pool.set_codepage(CODEPAGE_ANSI_1252);
        assert_eq!(pool.codepage(), CODEPAGE_ANSI_1252);

        // Empty string returns 0 (NULL)
        assert_eq!(pool.add_string(""), 0);
        assert_eq!(pool.get_string(0), Ok(""));

        // Add first string
        let id1 = pool.add_string("Component");
        assert_eq!(id1, 1);
        assert_eq!(pool.len(), 1);
        assert!(!pool.is_empty());
        assert_eq!(pool.get_string(1), Ok("Component"));

        // Add duplicate string (interns and increments ref count)
        let id1_dup = pool.add_string("Component");
        assert_eq!(id1_dup, 1);
        assert_eq!(pool.len(), 1);

        // Add second string
        let id2 = pool.add_string("Directory");
        assert_eq!(id2, 2);
        assert_eq!(pool.len(), 2);
        assert_eq!(pool.get_string(2), Ok("Directory"));

        // Index out of bounds
        assert!(pool.get_string(99).is_err());
    }

    /// Tests serialization and deserialization roundtrip.
    #[test]
    fn test_string_pool_roundtrip() {
        let mut pool = StringPool::new(CODEPAGE_UTF8);
        pool.add_string("First");
        pool.add_string("Second");
        pool.add_string("First"); // Ref count 2

        let (pool_bytes, data_bytes) = pool.serialize();
        assert_eq!(pool_bytes.len(), 4 + 2 * 4); // 4 bytes header + 2 entries * 4 bytes

        let parsed_res = StringPool::deserialize(&pool_bytes, &data_bytes);
        assert_eq!(
            parsed_res.as_ref().map(|parsed| (
                parsed.codepage(),
                parsed.len(),
                parsed.get_string(1),
                parsed.get_string(2)
            )),
            Ok((CODEPAGE_UTF8, 2, Ok("First"), Ok("Second")))
        );
    }

    /// Tests string pool deserialization error handling.
    #[test]
    fn test_string_pool_errors() {
        // Truncated header (< 4 bytes)
        assert!(StringPool::deserialize(&[0, 0, 0], &[]).is_err());

        // Pool entries not a multiple of 4
        assert!(StringPool::deserialize(&[0, 0, 0, 0, 1, 2, 3], &[]).is_err());

        // String data overflow
        let pool_bytes = [
            0x00, 0x00, 0x00, 0x00, // Codepage 0 + Flags
            0x0A, 0x00, 0x01, 0x00, // Length = 10, RefCount = 1
        ];
        let data_bytes = [0x41, 0x42]; // Only 2 bytes provided
        assert!(StringPool::deserialize(&pool_bytes, &data_bytes).is_err());

        // Truncated 32-bit string length slot (raw_len == 0 && ref_count == 1 with no following slot)
        let truncated_ext = [
            0xE4, 0x04, 0x00, 0x00, // Codepage 1252
            0x00, 0x00, 0x01, 0x00, // Oversized marker without 32-bit length slot
        ];
        assert!(StringPool::deserialize(&truncated_ext, &[]).is_err());
    }

    /// Tests >64KiB string entries, free slots, and 3-byte string pool reference sizing.
    #[test]
    fn test_string_pool_oversized_and_long_refs() -> Result<()> {
        let mut pool = StringPool::new(CODEPAGE_ANSI_1252);
        crate::check_eq!(pool.string_ref_size(), 2);
        let big = "R".repeat(65_540);
        let id_big = pool.add_string(&big);
        let id_after = pool.add_string("AfterBig");
        crate::check_eq!(id_big, 1);
        crate::check_eq!(id_after, 3);
        let (p_bytes, d_bytes) = pool.serialize();
        let parsed = StringPool::deserialize(&p_bytes, &d_bytes)?;
        crate::check_eq!(parsed.get_string(1)?, big);
        crate::check_eq!(parsed.get_string(2)?, "");
        crate::check_eq!(parsed.get_string(3)?, "AfterBig");

        // Explicit 0x8000 header flag + free slot (len 0, ref 0)
        let long_hdr = [
            0xE4, 0x04, 0x00, 0x80, // Codepage 1252 + 0x8000 long ref flag
            0x00, 0x00, 0x00, 0x00, // Free slot 1
            0x02, 0x00, 0x01, 0x00, // Slot 2: "Hi"
        ];
        let parsed_long = StringPool::deserialize(&long_hdr, b"Hi")?;
        crate::check_eq!(parsed_long.string_ref_size(), 3);
        crate::check_eq!(parsed_long.get_string(1)?, "");
        crate::check_eq!(parsed_long.get_string(2)?, "Hi");
        let (ser_long, _) = parsed_long.serialize();
        crate::check_eq!(crate::error::read_u16_le(&ser_long, 2), 0x8000);

        let mut many_pool = StringPool::new(CODEPAGE_ANSI_1252);
        for n in 0..65_535_u32 {
            many_pool.entries.push(StringEntry {
                value: format!("s{n}"),
                ref_count: 1,
            });
        }
        crate::check_eq!(many_pool.string_ref_size(), 3);
        Ok(())
    }

    /// Tests [`StringPool::default`] constructor.
    #[test]
    fn test_string_pool_default() {
        let def = StringPool::default();
        assert_eq!(def.codepage(), CODEPAGE_UTF8);
        assert!(def.is_empty());
    }
}
