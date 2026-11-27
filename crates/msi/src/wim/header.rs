//! WIM and ESD master header parsing and validation.

use crate::error::{MsiError, Result};
use crate::wim::types::WimGuid;
use std::io::Read;

/// WIM Magic Signature: `MSWIM\0\0\0`.
pub const WIM_MAGIC: [u8; 8] = [0x4D, 0x53, 0x57, 0x49, 0x4D, 0x00, 0x00, 0x00];

/// ESD Magic Signature: `WLPWM\0\0\0`.
pub const ESD_MAGIC: [u8; 8] = [0x57, 0x4C, 0x50, 0x57, 0x4D, 0x00, 0x00, 0x00];

/// Flags specifying WIM features and compression formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct WimFlags(pub u32);

impl WimFlags {
    /// The WIM file contains a reserved field.
    pub const RESERVED_1: Self = Self(0x0000_0001);
    /// The WIM file uses XPRESS or LZX compression.
    pub const COMPRESSION: Self = Self(0x0000_0002);
    /// The WIM file is read-only.
    pub const READONLY: Self = Self(0x0000_0004);
    /// The WIM file spans multiple parts.
    pub const SPANNED: Self = Self(0x0000_0008);
    /// The WIM file contains resource chunk boundaries.
    pub const RESOURCE_ONLY: Self = Self(0x0000_0010);
    /// The WIM file contains extended metadata.
    pub const METADATA_ONLY: Self = Self(0x0000_0020);
    /// The WIM file requires write protection in memory.
    pub const WRITE_IN_PROGRESS: Self = Self(0x0000_0040);
    /// The WIM file uses repositioning for quick booting.
    pub const REPARSE_POINT_FIXUP: Self = Self(0x0000_0080);
    /// The WIM file uses XPRESS compression.
    pub const COMPRESS_XPRESS: Self = Self(0x0002_0000);
    /// The WIM file uses LZX compression.
    pub const COMPRESS_LZX: Self = Self(0x0004_0000);
    /// The WIM file uses LZMS compression (typically ESD).
    pub const COMPRESS_LZMS: Self = Self(0x0008_0000);

    /// Constructs [`WimFlags`] from a raw 32-bit header flags field.
    ///
    /// # Arguments
    ///
    /// * `val` - Raw little-endian `u32` flags bitmask from the WIM header.
    ///
    /// # Returns
    ///
    /// Wrapped [`WimFlags`] bitmask value.
    #[must_use]
    pub const fn from_bits_truncate(val: u32) -> Self {
        Self(val)
    }

    /// Returns the raw 32-bit bitmask underlying these [`WimFlags`].
    ///
    /// # Returns
    ///
    /// Raw `u32` WIM header flags bitmask.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Checks whether all flag bits in `other` are set in `self`.
    ///
    /// # Arguments
    ///
    /// * `other` - Flag mask to test against `self`.
    ///
    /// # Returns
    ///
    /// `true` if every bit in `other` is present in `self`, otherwise `false`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl std::ops::BitOr for WimFlags {
    type Output = Self;

    /// Combines two [`WimFlags`] bitmasks with bitwise OR.
    ///
    /// # Arguments
    ///
    /// * `rhs` - Right-hand [`WimFlags`] bitmask to merge with `self`.
    ///
    /// # Returns
    ///
    /// Combined [`WimFlags`] bitmask.
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// Flags indicating the state of a resource (compressed, free, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ResourceFlags(pub u8);

impl ResourceFlags {
    /// The resource is free and can be overwritten.
    pub const FREE: Self = Self(0x01);
    /// The resource contains metadata.
    pub const METADATA: Self = Self(0x02);
    /// The resource is compressed.
    pub const COMPRESSED: Self = Self(0x04);
    /// The resource is spanned across multiple parts.
    pub const SPANNED: Self = Self(0x08);

    /// Constructs [`ResourceFlags`] from the top 8-bit `bFlags` byte of a `RESHDR`.
    ///
    /// # Arguments
    ///
    /// * `val` - Raw `u8` resource flags byte.
    ///
    /// # Returns
    ///
    /// Wrapped [`ResourceFlags`] bitmask value.
    #[must_use]
    pub const fn from_bits_truncate(val: u8) -> Self {
        Self(val)
    }

    /// Returns the raw `u8` flags byte of this [`ResourceFlags`] value.
    ///
    /// # Returns
    ///
    /// Raw `u8` `RESHDR` flags bitmask.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Checks whether all resource flag bits in `other` are set in `self`.
    ///
    /// # Arguments
    ///
    /// * `other` - Resource flag mask to test against `self`.
    ///
    /// # Returns
    ///
    /// `true` if every bit in `other` is set in `self`, otherwise `false`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

/// A Resource Header (`RESHDR`) locating data within the WIM file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourceHeader {
    /// Flags indicating the state of the resource.
    pub flags: ResourceFlags,
    /// The compressed size of the resource in the file.
    pub size: u64,
    /// The physical byte offset of the resource from the start of the WIM file.
    pub offset: u64,
    /// The original, uncompressed size of the resource.
    pub original_size: u64,
}

impl ResourceHeader {
    /// Reads a 24-byte `RESHDR_DISK` descriptor from `reader`.
    ///
    /// # Arguments
    ///
    /// * `reader` - Input byte stream positioned at a 24-byte `RESHDR_DISK`.
    ///
    /// # Returns
    ///
    /// Decoded [`ResourceHeader`] with separated 8-bit flags and 56-bit compressed size.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if fewer than 24 bytes can be read from `reader`.
    pub fn read<R: Read>(mut reader: R) -> Result<Self> {
        let mut buf = [0u8; 24];
        reader.read_exact(&mut buf)?;

        let size_and_flags = u64::from_le_bytes([
            buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
        ]);
        let offset = u64::from_le_bytes([
            buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
        ]);
        let original_size = u64::from_le_bytes([
            buf[16], buf[17], buf[18], buf[19], buf[20], buf[21], buf[22], buf[23],
        ]);

        let flags_byte = (size_and_flags >> 56) as u8;
        let size = size_and_flags & 0x00FF_FFFF_FFFF_FFFF;

        Ok(Self {
            flags: ResourceFlags::from_bits_truncate(flags_byte),
            size,
            offset,
            original_size,
        })
    }
}

/// The master header of a Windows Imaging Format (WIM) file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WimHeader {
    /// The magic signature byte array (either WIM or ESD).
    pub magic: [u8; 8],
    /// The size of this header in bytes.
    pub header_size: u32,
    /// The WIM format version.
    pub version: u32,
    /// Archival and compression flags.
    pub flags: WimFlags,
    /// The uncompressed chunk size for resource data (e.g., 32768).
    pub chunk_size: u32,
    /// A globally unique identifier for this WIM file.
    pub guid: WimGuid,
    /// The part number in a spanned set (1-based).
    pub part_number: u16,
    /// The total number of parts in a spanned set.
    pub total_parts: u16,
    /// The number of images contained within this WIM file.
    pub image_count: u32,
    /// The resource header locating the Offset Table (Lookup Table).
    pub offset_table: ResourceHeader,
    /// The resource header locating the XML data manifest.
    pub xml_data: ResourceHeader,
    /// The resource header locating the boot metadata.
    pub boot_metadata: ResourceHeader,
    /// The resource header locating the integrity table (optional).
    pub integrity_table: ResourceHeader,
}

impl WimHeader {
    /// Reads and validates a WIM or ESD master header (`WIMHEADER_V1_PACKED`) from `reader`.
    ///
    /// # Arguments
    ///
    /// * `reader` - Input byte stream positioned at byte offset `0` of a `.wim` or `.esd` file.
    ///
    /// # Returns
    ///
    /// Parsed [`WimHeader`] containing magic, compression flags, chunk size, GUID, and table descriptors.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if `reader` ends before the header completes, or
    /// [`MsiError::WimInvalidMagic`] if the 8-byte signature matches neither [`WIM_MAGIC`] nor [`ESD_MAGIC`].
    pub fn read<R: Read>(mut reader: R) -> Result<Self> {
        let mut magic = [0u8; 8];
        reader.read_exact(&mut magic)?;

        if magic != WIM_MAGIC && magic != ESD_MAGIC {
            return Err(MsiError::WimInvalidMagic { magic });
        }

        let mut buf_u32 = [0u8; 4];
        reader.read_exact(&mut buf_u32)?;
        let header_size = u32::from_le_bytes(buf_u32);

        reader.read_exact(&mut buf_u32)?;
        let version = u32::from_le_bytes(buf_u32);

        reader.read_exact(&mut buf_u32)?;
        let flags_raw = u32::from_le_bytes(buf_u32);
        let flags = WimFlags::from_bits_truncate(flags_raw);

        reader.read_exact(&mut buf_u32)?;
        let chunk_size = u32::from_le_bytes(buf_u32);

        let mut guid_bytes = [0u8; 16];
        reader.read_exact(&mut guid_bytes)?;
        let guid = WimGuid(guid_bytes);

        let mut buf_u16 = [0u8; 2];
        reader.read_exact(&mut buf_u16)?;
        let part_number = u16::from_le_bytes(buf_u16);

        reader.read_exact(&mut buf_u16)?;
        let total_parts = u16::from_le_bytes(buf_u16);

        reader.read_exact(&mut buf_u32)?;
        let image_count = u32::from_le_bytes(buf_u32);

        let offset_table = ResourceHeader::read(&mut reader)?;
        let xml_data = ResourceHeader::read(&mut reader)?;
        let boot_metadata = ResourceHeader::read(&mut reader)?;
        let integrity_table = ResourceHeader::read(&mut reader)?;

        // WIM headers are at least 152 bytes (up to integrity_table + padding).
        // If header_size > 144, we consume the remaining bytes to advance the stream.
        if header_size > 144 {
            let padding_len = header_size.saturating_sub(144) as usize;
            // Prevent absurd allocations or reads if header_size is malformed
            if padding_len <= 1024 {
                let mut padding = vec![0u8; padding_len];
                reader.read_exact(&mut padding)?;
            }
        }

        Ok(Self {
            magic,
            header_size,
            version,
            flags,
            chunk_size,
            guid,
            part_number,
            total_parts,
            image_count,
            offset_table,
            xml_data,
            boot_metadata,
            integrity_table,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Verifies `WimHeader::read` parses all master header fields and 208-byte padding.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid WIM header parsing fails.
    #[test]
    fn test_wim_header_read_success() -> Result<()> {
        let mut data = vec![];
        data.extend_from_slice(&WIM_MAGIC);
        data.extend_from_slice(&208u32.to_le_bytes());
        data.extend_from_slice(&0x0001_0D00u32.to_le_bytes());
        let flags = WimFlags::COMPRESSION | WimFlags::COMPRESS_LZX;
        data.extend_from_slice(&flags.bits().to_le_bytes());
        data.extend_from_slice(&32768u32.to_le_bytes());
        let guid = [0xAA; 16];
        data.extend_from_slice(&guid);
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&2u32.to_le_bytes());

        let flags_size: u64 = (u64::from(ResourceFlags::COMPRESSED.bits()) << 56) | 0x0400;
        data.extend_from_slice(&flags_size.to_le_bytes());
        data.extend_from_slice(&2048u64.to_le_bytes());
        data.extend_from_slice(&4096u64.to_le_bytes());

        let xml_flags_size: u64 = (u64::from(ResourceFlags::FREE.bits()) << 56) | 0x0200;
        data.extend_from_slice(&xml_flags_size.to_le_bytes());
        data.extend_from_slice(&5000u64.to_le_bytes());
        data.extend_from_slice(&512u64.to_le_bytes());

        data.extend_from_slice(&[0u8; 48]);
        data.extend_from_slice(&[0u8; 64]);

        let header = WimHeader::read(Cursor::new(data))?;
        crate::check_eq!(header.magic, WIM_MAGIC);
        crate::check_eq!(header.header_size, 208);
        crate::check_eq!(header.version, 0x0001_0D00);
        crate::check!(header.flags.contains(WimFlags::COMPRESS_LZX));
        crate::check_eq!(header.chunk_size, 32768);
        crate::check_eq!(header.guid, WimGuid(guid));
        crate::check_eq!(header.part_number, 1);
        crate::check_eq!(header.total_parts, 1);
        crate::check_eq!(header.image_count, 2);
        crate::check_eq!(header.offset_table.flags, ResourceFlags::COMPRESSED);
        crate::check_eq!(header.offset_table.size, 1024);
        crate::check_eq!(header.offset_table.offset, 2048);
        crate::check_eq!(header.offset_table.original_size, 4096);
        Ok(())
    }

    /// Verifies `WimHeader::read` skips absurd `header_size > 144 + 1024` padding allocations without over-reading, and fails on truncated fields.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if the bounded-padding header fails to parse.
    #[test]
    fn test_wim_header_absurd_padding() -> Result<()> {
        let mut data = vec![];
        data.extend_from_slice(&WIM_MAGIC);
        data.extend_from_slice(&2000u32.to_le_bytes());
        data.extend_from_slice(&[0u8; 200]);

        let header = WimHeader::read(Cursor::new(data))?;
        crate::check_eq!(header.header_size, 2000);

        for cut in [
            4usize, 10, 14, 18, 22, 30, 45, 47, 50, 70, 95, 118, 140, 148,
        ] {
            let mut short = Vec::from(WIM_MAGIC);
            short.extend_from_slice(&208u32.to_le_bytes());
            short.resize(cut, 0);
            crate::check!(WimHeader::read(Cursor::new(short)).is_err());
        }
        Ok(())
    }

    /// Verifies `ResourceFlags::contains` bitmask inclusion checks.
    #[test]
    fn test_resource_flags_contains() {
        let flags1 = ResourceFlags::from_bits_truncate(
            ResourceFlags::COMPRESSED.bits() | ResourceFlags::METADATA.bits(),
        );
        let flags2 = ResourceFlags::from_bits_truncate(ResourceFlags::COMPRESSED.bits());

        assert!(flags1.contains(flags2));
        assert!(!flags2.contains(flags1));
    }

    /// Verifies `WimHeader::read` returns `MsiError::WimInvalidMagic` on non-WIM/ESD signatures.
    #[test]
    fn test_wim_header_invalid_magic() {
        let mut data = vec![];
        data.extend_from_slice(b"BADWIM\0\0");
        data.extend_from_slice(&[0u8; 200]);

        let result = WimHeader::read(Cursor::new(data));
        assert_eq!(
            result,
            Err(MsiError::WimInvalidMagic {
                magic: *b"BADWIM\0\0"
            })
        );
    }

    /// Verifies `WimHeader::read` accepts `ESD_MAGIC` (`WLPWM\0\0\0`) when `header_size <= 144`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid ESD header parsing fails.
    #[test]
    fn test_esd_header_magic() -> Result<()> {
        let mut data = vec![];
        data.extend_from_slice(&ESD_MAGIC);
        data.extend_from_slice(&[0u8; 200]);

        let header = WimHeader::read(Cursor::new(data))?;
        crate::check_eq!(header.magic, ESD_MAGIC);
        Ok(())
    }

    /// Verifies `Default`, `Clone`, `PartialEq`, `PartialOrd`, and `Debug` traits on header types.
    #[test]
    fn test_header_traits() {
        let r1 = ResourceHeader {
            offset: 123,
            ..ResourceHeader::default()
        };
        let r2 = r1.clone();
        assert_eq!(r1, r2);
        assert_ne!(format!("{r1:?}").len(), 0);

        let f1 = WimFlags::COMPRESSION;
        let f2 = WimFlags::READONLY;
        assert_ne!(f1, f2);
        assert!(f2 > f1);
        assert!(!f1.contains(f2));

        let rf1 = ResourceFlags::FREE;
        let rf2 = ResourceFlags::COMPRESSED;
        assert_ne!(rf1, rf2);
        assert!(rf2 > rf1);
    }
}
