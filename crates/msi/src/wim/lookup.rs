//! WIM Offset Table (Lookup Table) parsing.

use crate::error::{MsiError, Result};
use crate::wim::header::ResourceHeader;
use crate::wim::types::FileHash;
use std::io::Read;

/// An entry in the WIM Offset Table (Lookup Table) mapping a file to its physical data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LookupEntry {
    /// The physical location and size of the resource within the WIM.
    pub resource: ResourceHeader,
    /// The 1-based part number of the spanned WIM where this resource is located.
    pub part_number: u16,
    /// The number of times this resource is referenced within the WIM.
    pub ref_count: u32,
    /// The SHA-1 hash of the uncompressed file data.
    pub hash: FileHash,
}

impl LookupEntry {
    /// Reads a 50-byte [`LookupEntry`] from `reader`.
    ///
    /// # Arguments
    ///
    /// * `reader` - Byte stream positioned at the start of a 50-byte `LOOKUP_ENTRY`.
    ///
    /// # Returns
    ///
    /// Parsed [`LookupEntry`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if fewer than 50 bytes remain in `reader`.
    pub fn read<R: Read>(mut reader: R) -> Result<Self> {
        let resource = ResourceHeader::read(&mut reader)?;

        let mut buf_u16 = [0u8; 2];
        reader.read_exact(&mut buf_u16)?;
        let part_number = u16::from_le_bytes(buf_u16);

        let mut buf_u32 = [0u8; 4];
        reader.read_exact(&mut buf_u32)?;
        let ref_count = u32::from_le_bytes(buf_u32);

        let mut hash_bytes = [0u8; 20];
        reader.read_exact(&mut hash_bytes)?;
        let hash = FileHash(hash_bytes);

        Ok(Self {
            resource,
            part_number,
            ref_count,
            hash,
        })
    }

    /// Computes the checked end byte offset (`offset + size`) of this physical resource.
    ///
    /// # Returns
    ///
    /// Exclusive end byte offset within the WIM archive.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `offset + size` overflows `u64`.
    pub fn end_offset(&self) -> Result<u64> {
        self.resource
            .offset
            .checked_add(self.resource.size)
            .ok_or_else(|| MsiError::InvalidArgument {
                argument: "resource.offset".to_string(),
                reason: "resource length exceeds u64 bounds".to_string(),
            })
    }
}

/// The decoded Offset Table (Lookup Table) for a WIM archive.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LookupTable {
    /// The parsed resource entries mapped to file hashes.
    pub entries: Vec<LookupEntry>,
}

impl LookupTable {
    /// Parses all 50-byte [`LookupEntry`] records from a WIM offset-table resource buffer,
    /// stopping at a zero-filled sentinel entry (`size == 0 && offset == 0 && original_size == 0`).
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw uncompressed WIM offset-table resource bytes.
    ///
    /// # Returns
    ///
    /// Parsed [`LookupTable`] containing all active resource lookup records.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if reading an entry header fails.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut entries = Vec::new();
        let mut cursor = bytes;

        while cursor.len() >= 50 {
            let entry = LookupEntry::read(&mut cursor)?;

            // WIM lookup tables are often null-terminated or zero-padded
            if entry.resource.size == 0
                && entry.resource.offset == 0
                && entry.resource.original_size == 0
            {
                break;
            }

            entries.push(entry);
        }

        Ok(Self { entries })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wim::header::ResourceFlags;

    /// Verifies 50-byte `LookupEntry::read` binary decoding and `end_offset` calculation.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if entry parsing or offset addition fails.
    #[test]
    fn test_lookup_entry_read() -> Result<()> {
        let mut data = vec![];
        let flags_size: u64 = (u64::from(ResourceFlags::COMPRESSED.bits()) << 56) | 0x03E8;
        data.extend_from_slice(&flags_size.to_le_bytes());
        data.extend_from_slice(&2000u64.to_le_bytes());
        data.extend_from_slice(&4000u64.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&2u32.to_le_bytes());
        let hash = [0x55; 20];
        data.extend_from_slice(&hash);

        crate::check_eq!(data.len(), 50);

        let entry = LookupEntry::read(&*data)?;
        crate::check_eq!(entry.resource.flags, ResourceFlags::COMPRESSED);
        crate::check_eq!(entry.resource.size, 1000);
        crate::check_eq!(entry.resource.offset, 2000);
        crate::check_eq!(entry.resource.original_size, 4000);
        crate::check_eq!(entry.part_number, 1);
        crate::check_eq!(entry.ref_count, 2);
        crate::check_eq!(entry.hash, FileHash(hash));
        crate::check_eq!(entry.end_offset()?, 3000);
        crate::check!(LookupEntry::read(&[0u8; 10][..]).is_err());
        Ok(())
    }

    /// Verifies `LookupTable::parse` across non-zero entries, zero-size entries with non-zero offsets/original sizes, and zero terminators.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if table parsing fails.
    #[test]
    fn test_lookup_table_parse() -> Result<()> {
        let mut data = vec![];
        // Entry 1: compressed non-zero size
        let flags_size: u64 = (u64::from(ResourceFlags::COMPRESSED.bits()) << 56) | 0x03E8;
        data.extend_from_slice(&flags_size.to_le_bytes());
        data.extend_from_slice(&2000u64.to_le_bytes());
        data.extend_from_slice(&4000u64.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&[0x11; 20]);

        // Entry 2: size == 0, offset != 0 (not a terminator)
        data.extend_from_slice(&0u64.to_le_bytes());
        data.extend_from_slice(&2500u64.to_le_bytes());
        data.extend_from_slice(&0u64.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&[0x12; 20]);

        // Entry 3: size == 0, offset == 0, original_size != 0 (not a terminator)
        data.extend_from_slice(&0u64.to_le_bytes());
        data.extend_from_slice(&0u64.to_le_bytes());
        data.extend_from_slice(&128u64.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&[0x13; 20]);

        // Entry 4: all-zero terminator
        data.extend_from_slice(&[0u8; 50]);

        // Entry 5: ignored after terminator
        data.extend_from_slice(&flags_size.to_le_bytes());
        data.extend_from_slice(&3000u64.to_le_bytes());
        data.extend_from_slice(&4000u64.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&[0x22; 20]);

        let table = LookupTable::parse(&data)?;
        crate::check_eq!(table.entries.len(), 3);
        crate::check_eq!(
            crate::error::slice_get(&table.entries, 0)?.resource.offset,
            2000
        );
        crate::check_eq!(
            crate::error::slice_get(&table.entries, 1)?.resource.offset,
            2500
        );
        crate::check_eq!(
            crate::error::slice_get(&table.entries, 2)?
                .resource
                .original_size,
            128
        );
        Ok(())
    }

    /// Verifies `LookupEntry::end_offset` rejects `u64` addition overflow with `MsiError::InvalidArgument`.
    #[test]
    fn test_end_offset_overflow() {
        let mut entry = LookupEntry::default();
        entry.resource.offset = u64::MAX;
        entry.resource.size = 1;
        let err = entry.end_offset().err().unwrap_or_default();
        assert!(matches!(err, MsiError::InvalidArgument { .. }));
    }

    /// Verifies `Default`, `Clone`, `Debug`, and `PartialEq` traits on `LookupTable` and `LookupEntry`.
    #[test]
    fn test_lookup_traits() {
        let mut t1 = LookupTable::default();
        t1.entries.push(LookupEntry::default());
        let t2 = t1.clone();
        assert_eq!(t1, t2);
        assert_ne!(format!("{t1:?}").len(), 0);
    }
}
