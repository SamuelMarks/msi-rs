//! Native `MSPatchA` (`PA19`) and `MSDelta` (`PA30`) binary delta stream codec.
//!
//! Implements pure-Rust, memory-safe binary delta decoding and encoding with:
//! - 16-byte `PA19` / `PA30` headers carrying baseline `CRC-32`, target `CRC-32`, and target size.
//! - Piecewise-linear [`RiftTable`] source-to-target offset translation tables.
//! - Packed 2-bit opcode tag bitstreams (`Copy`, `Insert`, `Add`) with `LEB128` / `ZigZag` operands.
//! - Strict `source_checksum`, `target_size`, and `target_checksum` verification during application.

use crate::cab::csum::compute_crc32;
use crate::error::{MsiError, Result};
use std::fmt::{self, Display};
use std::path::Path;

/// Fixed byte length of a `PA19` or `PA30` patch header.
pub const PATCH_HEADER_SIZE: usize = 16;

/// Maximum permitted raw patch stream size (50 MiB) to prevent memory exhaustion.
pub const MAX_PATCH_STREAM_BYTES: usize = 50 * 1024 * 1024;

/// Maximum initial buffer pre-allocation cap (64 KiB) before verified growth.
const MAX_INITIAL_TARGET_CAPACITY: usize = 64 * 1024;

/// 2-bit opcode tag for [`DeltaInstruction::Copy`].
const OPCODE_COPY: u8 = 0b01;

/// 2-bit opcode tag for [`DeltaInstruction::Insert`].
const OPCODE_INSERT: u8 = 0b10;

/// 2-bit opcode tag for [`DeltaInstruction::Add`].
const OPCODE_ADD: u8 = 0b11;

/// Strongly-typed 32-bit `CRC-32` digest of a baseline source or reconstructed target payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SourceChecksum(u32);

impl SourceChecksum {
    /// Wraps a raw 32-bit `CRC-32` digest value.
    ///
    /// # Arguments
    ///
    /// * `checksum` - Raw 32-bit unsigned `CRC-32` digest.
    ///
    /// # Returns
    ///
    /// Strongly-typed [`SourceChecksum`] wrapper.
    #[must_use]
    pub const fn new(checksum: u32) -> Self {
        Self(checksum)
    }

    /// Computes the IEEE 802.3 `CRC-32` digest over `data`.
    ///
    /// # Arguments
    ///
    /// * `data` - Byte slice to hash.
    ///
    /// # Returns
    ///
    /// Computed [`SourceChecksum`] over `data`.
    #[must_use]
    pub const fn compute(data: &[u8]) -> Self {
        Self(compute_crc32(data))
    }

    /// Returns the underlying 32-bit `CRC-32` integer.
    ///
    /// # Returns
    ///
    /// Raw 32-bit unsigned `CRC-32` value.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

impl Display for SourceChecksum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08X}", self.0)
    }
}

/// Binary patch container format version (`PA19` legacy `MSPatchA` vs `PA30` `MSDelta`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PatchFormat {
    /// Legacy `MSPatchA` (`PA19`) binary delta stream.
    Pa19,
    /// Modern `MSDelta` (`PA30`) binary delta stream.
    Pa30,
}

impl PatchFormat {
    /// Parses a 4-byte ASCII magic signature into a [`PatchFormat`].
    ///
    /// # Arguments
    ///
    /// * `magic` - Four-byte header magic array from bytes `0..4` of the stream.
    ///
    /// # Returns
    ///
    /// Matching [`PatchFormat`] variant (`Pa19` or `Pa30`).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DeltaDecode`] if `magic` is neither `b"PA19"` nor `b"PA30"`.
    pub fn from_magic(magic: [u8; 4]) -> Result<Self> {
        match &magic {
            b"PA19" => Ok(Self::Pa19),
            b"PA30" => Ok(Self::Pa30),
            _ => Err(MsiError::DeltaDecode {
                offset: 0,
                reason: format!("Invalid patch magic signature: {magic:?}"),
            }),
        }
    }

    /// Returns the 4-byte ASCII magic signature for this [`PatchFormat`].
    ///
    /// # Returns
    ///
    /// `b"PA19"` for [`PatchFormat::Pa19`] or `b"PA30"` for [`PatchFormat::Pa30`].
    #[must_use]
    pub const fn as_magic(self) -> [u8; 4] {
        match self {
            Self::Pa19 => *b"PA19",
            Self::Pa30 => *b"PA30",
        }
    }
}

/// Parsed 16-byte header of a `PA19` or `PA30` binary patch stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchHeader {
    /// Validated patch format discriminator (`Pa19` or `Pa30`).
    pub format: PatchFormat,
    /// Raw 4-byte magic signature (`b"PA19"` or `b"PA30"`).
    pub magic: [u8; 4],
    /// Expected `CRC-32` digest of the baseline source file before patching.
    pub source_checksum: SourceChecksum,
    /// Expected `CRC-32` digest of the reconstructed target file after patching.
    pub target_checksum: SourceChecksum,
    /// Exact expected byte length of the reconstructed target file.
    pub target_size: u32,
}

impl PatchHeader {
    /// Parses a 16-byte [`PatchHeader`] from the start of a raw delta stream.
    ///
    /// # Arguments
    ///
    /// * `data` - Raw patch stream bytes (must be at least [`PATCH_HEADER_SIZE`] bytes).
    ///
    /// # Returns
    ///
    /// Parsed [`PatchHeader`] containing magic, checksums, and target size.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DeltaDecode`] if `data` is shorter than 16 bytes or has an invalid magic signature.
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.len() < PATCH_HEADER_SIZE {
            return Err(MsiError::DeltaDecode {
                offset: data.len(),
                reason: format!(
                    "Header too short: expected at least {PATCH_HEADER_SIZE} bytes, got {}",
                    data.len()
                ),
            });
        }

        let magic = [
            data.first().copied().unwrap_or_default(),
            data.get(1).copied().unwrap_or_default(),
            data.get(2).copied().unwrap_or_default(),
            data.get(3).copied().unwrap_or_default(),
        ];
        let format = PatchFormat::from_magic(magic)?;
        let src = crate::error::read_u32_le(data, 4);
        let tgt = crate::error::read_u32_le(data, 8);
        let size = crate::error::read_u32_le(data, 12);

        Ok(Self {
            format,
            magic,
            source_checksum: SourceChecksum::new(src),
            target_checksum: SourceChecksum::new(tgt),
            target_size: size,
        })
    }

    /// Serializes this [`PatchHeader`] into its canonical 16-byte little-endian representation.
    ///
    /// # Returns
    ///
    /// Sixteen-byte array `[magic:4][source_crc:4][target_crc:4][target_size:4]`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; PATCH_HEADER_SIZE] {
        let mut out = [0u8; PATCH_HEADER_SIZE];
        let magic = self.format.as_magic();
        out[0..4].copy_from_slice(&magic);
        out[4..8].copy_from_slice(&self.source_checksum.as_u32().to_le_bytes());
        out[8..12].copy_from_slice(&self.target_checksum.as_u32().to_le_bytes());
        out[12..16].copy_from_slice(&self.target_size.to_le_bytes());
        out
    }
}

/// Single anchor point in a [`RiftTable`] mapping a baseline source offset to a shifted target offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RiftEntry {
    /// Byte offset in the baseline source file where the alignment region starts.
    pub source_offset: usize,
    /// Corresponding byte offset in the target file where the shifted region lands.
    pub target_offset: usize,
}

/// Piecewise-linear Rift offset translation table used by `PA19`/`PA30` delta streams.
///
/// Maps target output positions back to predicted baseline source positions so shifted
/// code/data blocks encode zero residual offsets in [`DeltaInstruction::Copy`] and [`DeltaInstruction::Add`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RiftTable {
    /// Ordered anchor entries sorted by ascending `target_offset`.
    entries: Vec<RiftEntry>,
}

impl RiftTable {
    /// Constructs a [`RiftTable`] sorted by ascending `target_offset`.
    ///
    /// # Arguments
    ///
    /// * `entries` - Anchor pairs mapping baseline `source_offset` to `target_offset`.
    ///
    /// # Returns
    ///
    /// Normalized [`RiftTable`] ready for encoding or decoding.
    #[must_use]
    pub fn new(mut entries: Vec<RiftEntry>) -> Self {
        entries.sort_by_key(|entry| entry.target_offset);
        Self { entries }
    }

    /// Returns the ordered slice of [`RiftEntry`] anchors in this table.
    ///
    /// # Returns
    ///
    /// Slice of [`RiftEntry`] items ordered by `target_offset`.
    #[must_use]
    pub fn entries(&self) -> &[RiftEntry] {
        &self.entries
    }

    /// Computes the Rift-predicted source offset corresponding to `target_pos`.
    ///
    /// # Arguments
    ///
    /// * `target_pos` - Current output cursor byte offset in the reconstructed target buffer.
    ///
    /// # Returns
    ///
    /// Predicted source byte offset derived from the latest anchor with `target_offset <= target_pos`.
    #[must_use]
    pub fn expected_source_offset(&self, target_pos: usize) -> usize {
        for entry in self.entries.iter().rev() {
            if entry.target_offset <= target_pos {
                return entry
                    .source_offset
                    .saturating_add(target_pos.saturating_sub(entry.target_offset));
            }
        }
        target_pos
    }
}

/// Decoded delta instruction operating on the baseline source window and target output buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeltaInstruction {
    /// Copies `length` verbatim bytes from `source_data[offset..offset + length]`.
    Copy {
        /// Starting byte offset in the baseline source file.
        offset: usize,
        /// Number of bytes to copy verbatim.
        length: usize,
    },
    /// Appends literal bytes directly from the patch stream into the target buffer.
    Insert {
        /// Literal byte run to emit into the target output.
        data: Vec<u8>,
    },
    /// Adds `deltas[i]` (wrapping modulo 256) to `source_data[offset + i]` for relocations/displacements.
    Add {
        /// Starting byte offset in the baseline source file.
        offset: usize,
        /// Per-byte modular additive deltas applied against `source_data[offset..]`.
        deltas: Vec<u8>,
    },
}

/// Encodes an unsigned 32-bit integer using unsigned `LEB128` variable-length encoding.
///
/// # Arguments
///
/// * `out` - Destination byte buffer receiving 1 to 5 `LEB128` bytes.
/// * `value` - Unsigned 32-bit integer to serialize.
fn write_u32_leb128(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
            out.push(byte);
        } else {
            out.push(byte);
            break;
        }
    }
}

/// Reads an unsigned 32-bit integer encoded as `LEB128` from `data[*cursor..]`.
///
/// # Arguments
///
/// * `data` - Full patch stream byte slice.
/// * `cursor` - Mutable byte offset into `data`, advanced past the decoded varint.
///
/// # Returns
///
/// Decoded `u32` integer value.
///
/// # Errors
///
/// Returns [`MsiError::DeltaDecode`] if `data` ends mid-varint or if the 5th byte overflows `u32`.
fn read_u32_leb128(data: &[u8], cursor: &mut usize) -> Result<u32> {
    let mut value = 0u32;
    let mut shift = 0u32;
    loop {
        let Some(&byte) = data.get(*cursor) else {
            return Err(MsiError::DeltaDecode {
                offset: *cursor,
                reason: "Truncated varint in delta stream".to_string(),
            });
        };
        *cursor = (*cursor).saturating_add(1);
        if shift == 28 && (byte & 0xF0) != 0 {
            return Err(MsiError::DeltaDecode {
                offset: (*cursor).saturating_sub(1),
                reason: "Varint overflows u32 in delta stream".to_string(),
            });
        }
        value |= u32::from(byte & 0x7F) << shift;
        if (byte & 0x80) == 0 {
            return Ok(value);
        }
        shift = shift.saturating_add(7);
    }
}

/// Maps a signed 32-bit residual delta to an unsigned 32-bit `ZigZag` integer.
///
/// # Arguments
///
/// * `value` - Signed 32-bit residual offset.
///
/// # Returns
///
/// Unsigned `ZigZag`-encoded representation (`0 -> 0`, `-1 -> 1`, `1 -> 2`, `-2 -> 3`).
const fn zigzag_encode(value: i32) -> u32 {
    u32::from_ne_bytes(((value << 1) ^ (value >> 31)).to_ne_bytes())
}

/// Maps an unsigned 32-bit `ZigZag` integer back to a signed 32-bit residual delta.
///
/// # Arguments
///
/// * `raw` - `ZigZag`-encoded unsigned integer.
///
/// # Returns
///
/// Signed 32-bit residual offset.
const fn zigzag_decode(raw: u32) -> i32 {
    let shifted = i32::from_ne_bytes((raw >> 1).to_ne_bytes());
    let sign_bit = i32::from_ne_bytes((raw & 1).to_ne_bytes());
    shifted ^ sign_bit.saturating_neg()
}

/// Resolves a Rift-predicted source offset plus a signed residual delta into a non-negative `usize`.
///
/// # Arguments
///
/// * `expected_src` - Rift-predicted baseline source byte offset.
/// * `residual` - Signed residual offset decoded from the instruction stream.
/// * `stream_offset` - Current patch stream byte offset for error reporting.
///
/// # Returns
///
/// Resolved non-negative source offset.
///
/// # Errors
///
/// Returns [`MsiError::DeltaDecode`] if `expected_src + residual` underflows below zero or overflows `usize`.
fn resolve_shifted_offset(
    expected_src: usize,
    residual: isize,
    stream_offset: usize,
) -> Result<usize> {
    expected_src
        .checked_add_signed(residual)
        .ok_or_else(|| MsiError::DeltaDecode {
            offset: stream_offset,
            reason: "Negative or overflowing Rift-adjusted source offset".to_string(),
        })
}

/// Converts a `usize` count or offset to `u32`, returning [`MsiError::DeltaDecode`] on overflow.
///
/// # Arguments
///
/// * `value` - Unsigned count, offset, or byte length to fit in `u32`.
/// * `stream_offset` - Current patch stream byte offset for error context.
/// * `field` - Static description of the field being encoded.
///
/// # Returns
///
/// Validated 32-bit unsigned value.
///
/// # Errors
///
/// Returns [`MsiError::DeltaDecode`] if `value` exceeds `u32::MAX`.
fn checked_u32(value: usize, stream_offset: usize, field: &'static str) -> Result<u32> {
    u32::try_from(value).map_err(|_| MsiError::DeltaDecode {
        offset: stream_offset,
        reason: format!("{field} overflows u32"),
    })
}

/// Encoder for `PA19` and `PA30` binary delta streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PatchEncoder;

impl PatchEncoder {
    /// Encodes a complete `PA19` or `PA30` binary delta patch stream from `rift_table` and `instructions`.
    ///
    /// Computes `source_checksum`, `target_checksum`, and `target_size` directly from `source_data`
    /// and `target_data`, then packs the Rift table, 2-bit opcode tag bytes, and `LEB128` operands.
    ///
    /// # Arguments
    ///
    /// * `format` - Target patch container magic (`Pa19` or `Pa30`).
    /// * `source_data` - Baseline source file bytes.
    /// * `target_data` - Expected reconstructed target file bytes.
    /// * `rift_table` - Piecewise-linear [`RiftTable`] used to compress source offsets.
    /// * `instructions` - Sequence of [`DeltaInstruction`] items reconstructing `target_data`.
    ///
    /// # Returns
    ///
    /// Serialized `PA19`/`PA30` binary patch payload.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DeltaDecode`] if an offset residual or length exceeds 32-bit bounds.
    pub fn encode(
        format: PatchFormat,
        source_data: &[u8],
        target_data: &[u8],
        rift_table: &RiftTable,
        instructions: &[DeltaInstruction],
    ) -> Result<Vec<u8>> {
        let target_size = checked_u32(target_data.len(), 0, "target_size")?;
        let header = PatchHeader {
            format,
            magic: format.as_magic(),
            source_checksum: SourceChecksum::compute(source_data),
            target_checksum: SourceChecksum::compute(target_data),
            target_size,
        };
        Self::encode_with_header(&header, rift_table, instructions)
    }

    /// Serializes a [`PatchHeader`], [`RiftTable`], and [`DeltaInstruction`] slice into a raw patch stream.
    ///
    /// # Arguments
    ///
    /// * `header` - Pre-constructed [`PatchHeader`] written to bytes `0..16`.
    /// * `rift_table` - [`RiftTable`] anchors written immediately after the header.
    /// * `instructions` - Delta instructions encoded into packed 2-bit opcode tags and operands.
    ///
    /// # Returns
    ///
    /// Serialized binary patch stream bytes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DeltaDecode`] if any offset residual or instruction length overflows `i32`/`u32`.
    pub fn encode_with_header(
        header: &PatchHeader,
        rift_table: &RiftTable,
        instructions: &[DeltaInstruction],
    ) -> Result<Vec<u8>> {
        let mut out = Vec::from(header.to_bytes());
        if instructions.is_empty() && rift_table.entries().is_empty() && header.target_size == 0 {
            return Ok(out);
        }

        let rift_count = checked_u32(rift_table.entries().len(), out.len(), "rift_count")?;
        write_u32_leb128(&mut out, rift_count);
        for entry in rift_table.entries() {
            let src_u32 = checked_u32(entry.source_offset, out.len(), "source_offset")?;
            let tgt_u32 = checked_u32(entry.target_offset, out.len(), "target_offset")?;
            write_u32_leb128(&mut out, src_u32);
            write_u32_leb128(&mut out, tgt_u32);
        }

        let inst_count = checked_u32(instructions.len(), out.len(), "instruction_count")?;
        write_u32_leb128(&mut out, inst_count);

        let mut tag_bytes = vec![0u8; instructions.len().div_ceil(4)];
        for (idx, inst) in instructions.iter().enumerate() {
            let code = match inst {
                DeltaInstruction::Copy { .. } => OPCODE_COPY,
                DeltaInstruction::Insert { .. } => OPCODE_INSERT,
                DeltaInstruction::Add { .. } => OPCODE_ADD,
            };
            *crate::error::slice_get_mut(&mut tag_bytes, idx / 4)? |=
                code << (idx % 4).saturating_mul(2);
        }
        out.extend_from_slice(&tag_bytes);

        let mut running_target_pos = 0usize;
        for inst in instructions {
            match inst {
                DeltaInstruction::Copy { offset, length } => {
                    let expected = rift_table.expected_source_offset(running_target_pos);
                    let residual = encode_residual(*offset, expected, out.len())?;
                    let len_u32 = checked_u32(*length, out.len(), "copy_length")?;
                    write_u32_leb128(&mut out, zigzag_encode(residual));
                    write_u32_leb128(&mut out, len_u32);
                    running_target_pos = running_target_pos.saturating_add(*length);
                }
                DeltaInstruction::Insert { data } => {
                    let len_u32 = checked_u32(data.len(), out.len(), "insert_length")?;
                    write_u32_leb128(&mut out, len_u32);
                    out.extend_from_slice(data);
                    running_target_pos = running_target_pos.saturating_add(data.len());
                }
                DeltaInstruction::Add { offset, deltas } => {
                    let expected = rift_table.expected_source_offset(running_target_pos);
                    let residual = encode_residual(*offset, expected, out.len())?;
                    let len_u32 = checked_u32(deltas.len(), out.len(), "add_length")?;
                    write_u32_leb128(&mut out, zigzag_encode(residual));
                    write_u32_leb128(&mut out, len_u32);
                    out.extend_from_slice(deltas);
                    running_target_pos = running_target_pos.saturating_add(deltas.len());
                }
            }
        }

        Ok(out)
    }
}

/// Computes `actual_offset - expected_offset` as a checked `i32` residual for `ZigZag` encoding.
///
/// # Arguments
///
/// * `actual_offset` - Actual baseline source offset of the instruction.
/// * `expected_offset` - Rift-predicted source offset at the current target cursor.
/// * `stream_offset` - Current output byte offset for error reporting.
///
/// # Returns
///
/// Signed 32-bit residual difference `actual_offset - expected_offset`.
///
/// # Errors
///
/// Returns [`MsiError::DeltaDecode`] if the difference cannot be represented in `i32`.
fn encode_residual(
    actual_offset: usize,
    expected_offset: usize,
    stream_offset: usize,
) -> Result<i32> {
    let actual_i64 = i64::try_from(actual_offset).map_err(|_| MsiError::DeltaDecode {
        offset: stream_offset,
        reason: "Instruction source offset overflows i64".to_string(),
    })?;
    let expected_i64 = i64::try_from(expected_offset).map_err(|_| MsiError::DeltaDecode {
        offset: stream_offset,
        reason: "Rift expected source offset overflows i64".to_string(),
    })?;
    let diff = actual_i64
        .checked_sub(expected_i64)
        .and_then(|d| i32::try_from(d).ok())
        .ok_or_else(|| MsiError::DeltaDecode {
            offset: stream_offset,
            reason: "Instruction residual offset overflows i32".to_string(),
        })?;
    Ok(diff)
}

/// Pure-Rust `MSDelta` (`PA30`) and `MSPatchA` (`PA19`) bitstream decoder and applicator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchDecoder {
    /// Parsed 16-byte `PA19`/`PA30` header.
    header: PatchHeader,
    /// Decoded piecewise-linear [`RiftTable`].
    rift_table: RiftTable,
    /// Decoded sequence of [`DeltaInstruction`] operations.
    instructions: Vec<DeltaInstruction>,
}

impl PatchDecoder {
    /// Parses a raw `PA19` or `PA30` binary patch stream including its [`RiftTable`] and opcode bitstream.
    ///
    /// # Arguments
    ///
    /// * `patch_data` - Complete `PA19` or `PA30` binary delta payload bytes.
    ///
    /// # Returns
    ///
    /// Initialized [`PatchDecoder`] ready to reconstruct and verify the target payload.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DeltaDecode`] if `patch_data` exceeds [`MAX_PATCH_STREAM_BYTES`], has a
    /// truncated or invalid header, contains malformed varints/opcodes, or has trailing bytes.
    pub fn new(patch_data: &[u8]) -> Result<Self> {
        if patch_data.len() > MAX_PATCH_STREAM_BYTES {
            return Err(MsiError::DeltaDecode {
                offset: patch_data.len(),
                reason: "Patch exceeds safety limit".to_string(),
            });
        }

        let header = PatchHeader::parse(patch_data)?;
        if patch_data.len() == PATCH_HEADER_SIZE {
            if header.target_size == 0 {
                return Ok(Self {
                    header,
                    rift_table: RiftTable::default(),
                    instructions: Vec::new(),
                });
            }
            return Err(MsiError::DeltaDecode {
                offset: PATCH_HEADER_SIZE,
                reason: "Truncated delta bitstream after header".to_string(),
            });
        }

        let mut cursor = PATCH_HEADER_SIZE;
        let rift_table = parse_rift_table(patch_data, &mut cursor)?;
        let instructions = parse_instructions(patch_data, &mut cursor, &rift_table)?;

        if cursor != patch_data.len() {
            return Err(MsiError::DeltaDecode {
                offset: cursor,
                reason: "Unexpected trailing bytes after delta instruction stream".to_string(),
            });
        }

        Ok(Self {
            header,
            rift_table,
            instructions,
        })
    }

    /// Returns a reference to the parsed [`PatchHeader`].
    ///
    /// # Returns
    ///
    /// Reference to the 16-byte [`PatchHeader`].
    #[must_use]
    pub const fn header(&self) -> &PatchHeader {
        &self.header
    }

    /// Returns a reference to the decoded [`RiftTable`].
    ///
    /// # Returns
    ///
    /// Reference to the [`RiftTable`] decoded from the stream.
    #[must_use]
    pub const fn rift_table(&self) -> &RiftTable {
        &self.rift_table
    }

    /// Returns the decoded slice of [`DeltaInstruction`] operations.
    ///
    /// # Returns
    ///
    /// Slice of decoded [`DeltaInstruction`] items.
    #[must_use]
    pub fn instructions(&self) -> &[DeltaInstruction] {
        &self.instructions
    }

    /// Applies the decoded delta instructions to `source_data` and verifies all size and `CRC-32` invariants.
    ///
    /// Enforces:
    /// 1. `CRC-32(source_data) == header.source_checksum`
    /// 2. In-bounds baseline window access for all `Copy` and `Add` instructions
    /// 3. `target.len() == header.target_size`
    /// 4. `CRC-32(target) == header.target_checksum`
    ///
    /// # Arguments
    ///
    /// * `source_data` - Baseline source file bytes prior to patching.
    ///
    /// # Returns
    ///
    /// Verified reconstructed target file bytes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::PatchApplication`] if `source_checksum`, instruction bounds,
    /// `target_size`, or `target_checksum` validation fails.
    pub fn apply(&self, source_data: &[u8]) -> Result<Vec<u8>> {
        let actual_src_checksum = SourceChecksum::compute(source_data);
        if actual_src_checksum != self.header.source_checksum {
            return Err(MsiError::PatchApplication {
                stage: "source_checksum",
                reason: format!(
                    "Source checksum mismatch: expected {}, got {}",
                    self.header.source_checksum, actual_src_checksum
                ),
            });
        }

        let expected_size = self.header.target_size as usize;
        let mut target = Vec::with_capacity(expected_size.min(MAX_INITIAL_TARGET_CAPACITY));

        for inst in &self.instructions {
            match inst {
                DeltaInstruction::Copy { offset, length } => {
                    let end = offset.saturating_add(*length);
                    let Some(src_slice) = source_data.get(*offset..end) else {
                        return Err(MsiError::PatchApplication {
                            stage: "copy_instruction",
                            reason: format!(
                                "Copy instruction [{offset}..{end}) out of source bounds ({})",
                                source_data.len()
                            ),
                        });
                    };
                    target.extend_from_slice(src_slice);
                }
                DeltaInstruction::Insert { data } => {
                    target.extend_from_slice(data);
                }
                DeltaInstruction::Add { offset, deltas } => {
                    let end = offset.saturating_add(deltas.len());
                    let Some(src_slice) = source_data.get(*offset..end) else {
                        return Err(MsiError::PatchApplication {
                            stage: "add_instruction",
                            reason: format!(
                                "Add instruction [{offset}..{end}) out of source bounds ({})",
                                source_data.len()
                            ),
                        });
                    };
                    for (&src_byte, &delta_byte) in src_slice.iter().zip(deltas.iter()) {
                        target.push(src_byte.wrapping_add(delta_byte));
                    }
                }
            }
        }

        if target.len() != expected_size {
            return Err(MsiError::PatchApplication {
                stage: "target_size",
                reason: format!(
                    "Reconstructed target size {} does not match expected {}",
                    target.len(),
                    expected_size
                ),
            });
        }

        let actual_tgt_checksum = SourceChecksum::compute(&target);
        if actual_tgt_checksum != self.header.target_checksum {
            return Err(MsiError::PatchApplication {
                stage: "target_checksum",
                reason: format!(
                    "Target checksum mismatch: expected {}, got {}",
                    self.header.target_checksum, actual_tgt_checksum
                ),
            });
        }

        Ok(target)
    }

    /// Reads `source_path`, applies the verified delta stream, and writes the reconstructed bytes to `target_path`.
    ///
    /// # Arguments
    ///
    /// * `source_path` - Filesystem path to the baseline source file.
    /// * `target_path` - Filesystem path where the verified patched output will be written.
    ///
    /// # Returns
    ///
    /// `Ok(())` once `target_path` has been written and verified.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if reading `source_path` or writing `target_path` fails, or
    /// [`MsiError::PatchApplication`] if checksum, bounds, or size verification fails.
    pub fn apply_to_file(&self, source_path: &Path, target_path: &Path) -> Result<()> {
        let source_data = std::fs::read(source_path)?;
        let target_data = self.apply(&source_data)?;
        std::fs::write(target_path, target_data)?;
        Ok(())
    }
}

/// Parses the `LEB128`-encoded [`RiftTable`] section from `patch_data[*cursor..]`.
///
/// # Arguments
///
/// * `patch_data` - Full patch stream byte slice.
/// * `cursor` - Mutable byte offset into `patch_data`, advanced past the Rift table.
///
/// # Returns
///
/// Decoded [`RiftTable`].
///
/// # Errors
///
/// Returns [`MsiError::DeltaDecode`] if `rift_count` exceeds remaining stream capacity or a varint is truncated.
fn parse_rift_table(patch_data: &[u8], cursor: &mut usize) -> Result<RiftTable> {
    let rift_count = read_u32_leb128(patch_data, cursor)? as usize;
    let remaining = patch_data.len().saturating_sub(*cursor);
    if rift_count.saturating_mul(2) > remaining {
        return Err(MsiError::DeltaDecode {
            offset: *cursor,
            reason: format!(
                "Rift table count {rift_count} exceeds remaining stream bytes ({remaining})"
            ),
        });
    }

    let mut entries = Vec::with_capacity(rift_count);
    for _ in 0..rift_count {
        let source_offset = read_u32_leb128(patch_data, cursor)? as usize;
        let target_offset = read_u32_leb128(patch_data, cursor)? as usize;
        entries.push(RiftEntry {
            source_offset,
            target_offset,
        });
    }
    Ok(RiftTable::new(entries))
}

/// Parses the packed 2-bit opcode tags and operands from `patch_data[*cursor..]`.
///
/// # Arguments
///
/// * `patch_data` - Full patch stream byte slice.
/// * `cursor` - Mutable byte offset into `patch_data`, advanced past all decoded instructions.
/// * `rift_table` - Decoded [`RiftTable`] used to resolve relative `Copy` and `Add` source offsets.
///
/// # Returns
///
/// Ordered vector of decoded [`DeltaInstruction`] operations.
///
/// # Errors
///
/// Returns [`MsiError::DeltaDecode`] if tag bytes, varints, literal slices, or opcodes are truncated or invalid.
fn parse_instructions(
    patch_data: &[u8],
    cursor: &mut usize,
    rift_table: &RiftTable,
) -> Result<Vec<DeltaInstruction>> {
    let inst_count = read_u32_leb128(patch_data, cursor)? as usize;
    let tag_byte_count = inst_count.div_ceil(4);
    let tag_end = cursor.saturating_add(tag_byte_count);
    let Some(tag_bytes) = patch_data.get(*cursor..tag_end) else {
        return Err(MsiError::DeltaDecode {
            offset: *cursor,
            reason: "Truncated opcode tag bitstream".to_string(),
        });
    };
    *cursor = tag_end;

    let remaining = patch_data.len().saturating_sub(*cursor);
    if inst_count > remaining {
        return Err(MsiError::DeltaDecode {
            offset: *cursor,
            reason: format!(
                "Instruction count {inst_count} exceeds remaining stream bytes ({remaining})"
            ),
        });
    }

    let mut instructions = Vec::with_capacity(inst_count);
    let mut running_target_pos = 0usize;

    for idx in 0..inst_count {
        let opcode = (tag_bytes.get(idx / 4).copied().unwrap_or_default()
            >> (idx % 4).saturating_mul(2))
            & 0b11;
        match opcode {
            OPCODE_COPY => {
                let residual = zigzag_decode(read_u32_leb128(patch_data, cursor)?) as isize;
                let length = read_u32_leb128(patch_data, cursor)? as usize;
                let expected = rift_table.expected_source_offset(running_target_pos);
                let offset = resolve_shifted_offset(expected, residual, *cursor)?;
                running_target_pos = running_target_pos.saturating_add(length);
                instructions.push(DeltaInstruction::Copy { offset, length });
            }
            OPCODE_INSERT => {
                let length = read_u32_leb128(patch_data, cursor)? as usize;
                let slice_end = cursor.saturating_add(length);
                let Some(slice) = patch_data.get(*cursor..slice_end) else {
                    return Err(MsiError::DeltaDecode {
                        offset: *cursor,
                        reason: "Truncated Insert literal run".to_string(),
                    });
                };
                *cursor = slice_end;
                running_target_pos = running_target_pos.saturating_add(length);
                instructions.push(DeltaInstruction::Insert {
                    data: slice.to_vec(),
                });
            }
            OPCODE_ADD => {
                let residual = zigzag_decode(read_u32_leb128(patch_data, cursor)?) as isize;
                let length = read_u32_leb128(patch_data, cursor)? as usize;
                let expected = rift_table.expected_source_offset(running_target_pos);
                let offset = resolve_shifted_offset(expected, residual, *cursor)?;
                let slice_end = cursor.saturating_add(length);
                let Some(deltas) = patch_data.get(*cursor..slice_end) else {
                    return Err(MsiError::DeltaDecode {
                        offset: *cursor,
                        reason: "Truncated Add delta byte run".to_string(),
                    });
                };
                *cursor = slice_end;
                running_target_pos = running_target_pos.saturating_add(length);
                instructions.push(DeltaInstruction::Add {
                    offset,
                    deltas: deltas.to_vec(),
                });
            }
            _ => {
                return Err(MsiError::DeltaDecode {
                    offset: *cursor,
                    reason: format!("Invalid reserved delta opcode 0 at instruction {idx}"),
                });
            }
        }
    }

    Ok(instructions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    /// Verifies `SourceChecksum` wrapping, `CRC-32` calculation, `Display`, and `Hash` traits.
    #[test]
    fn test_source_checksum_and_format_traits() -> Result<()> {
        let sc = SourceChecksum::new(0xDEAD_BEEF);
        crate::check_eq!(sc.as_u32(), 0xDEAD_BEEF);
        crate::check_eq!(format!("{sc}"), "DEADBEEF");
        crate::check_eq!(SourceChecksum::default().as_u32(), 0);

        let computed = SourceChecksum::compute(b"123456789");
        crate::check_eq!(computed.as_u32(), 0xCBF4_3926);

        let mut hasher = DefaultHasher::new();
        sc.hash(&mut hasher);
        PatchFormat::Pa19.hash(&mut hasher);
        RiftEntry {
            source_offset: 4,
            target_offset: 8,
        }
        .hash(&mut hasher);
        crate::check_ne!(hasher.finish(), 0);

        crate::check_eq!(PatchFormat::from_magic(*b"PA19")?, PatchFormat::Pa19);
        crate::check_eq!(PatchFormat::from_magic(*b"PA30")?, PatchFormat::Pa30);
        crate::check_eq!(PatchFormat::Pa19.as_magic(), *b"PA19");
        crate::check_eq!(PatchFormat::Pa30.as_magic(), *b"PA30");
        crate::check!(matches!(
            PatchFormat::from_magic(*b"XXXX"),
            Err(MsiError::DeltaDecode { offset: 0, .. })
        ));
        Ok(())
    }

    /// Verifies `PatchHeader::parse`, `to_bytes`, and safety size limits on `PatchDecoder::new`.
    #[test]
    fn test_patch_header_and_safety_limits() -> Result<()> {
        let short = PatchHeader::parse(b"PA3");
        crate::check!(matches!(
            short,
            Err(MsiError::DeltaDecode { offset: 3, .. })
        ));

        let bad_magic = PatchHeader::parse(b"BAD!000011112222");
        crate::check!(matches!(
            bad_magic,
            Err(MsiError::DeltaDecode { offset: 0, .. })
        ));

        let orig = PatchHeader {
            format: PatchFormat::Pa19,
            magic: *b"PA19",
            source_checksum: SourceChecksum::new(0x1122_3344),
            target_checksum: SourceChecksum::new(0x5566_7788),
            target_size: 256,
        };
        let bytes = orig.to_bytes();
        let parsed = PatchHeader::parse(&bytes)?;
        crate::check_eq!(parsed, orig);

        let oversized = vec![0u8; MAX_PATCH_STREAM_BYTES + 1];
        crate::check!(matches!(
            PatchDecoder::new(&oversized),
            Err(MsiError::DeltaDecode {
                offset: 52_428_801,
                ..
            })
        ));

        // 16-byte header with non-zero target_size but missing bitstream must fail
        crate::check!(matches!(
            PatchDecoder::new(&bytes),
            Err(MsiError::DeltaDecode { offset: 16, .. })
        ));

        // 16-byte header for empty 0-byte source -> 0-byte target round-trips cleanly
        let empty_patch =
            PatchEncoder::encode(PatchFormat::Pa30, b"", b"", &RiftTable::default(), &[])?;
        crate::check_eq!(empty_patch.len(), PATCH_HEADER_SIZE);
        let empty_dec = PatchDecoder::new(&empty_patch)?;
        crate::check_eq!(empty_dec.instructions().len(), 0);
        crate::check_eq!(empty_dec.rift_table().entries().len(), 0);
        crate::check_eq!(empty_dec.apply(b"")?, b"");
        Ok(())
    }

    /// Verifies end-to-end `PA19` and `PA30` Rift-assisted `Copy` + `Insert` + `Add` binary reconstruction.
    #[test]
    fn test_pa19_pa30_rift_copy_insert_add_roundtrip() -> Result<()> {
        // Baseline image: [HEADER_V1][CODE_CALL_rel32: E8 10 00 00 00][FOOTER_DATA_BLOCK_128B...]
        let mut source = Vec::new();
        source.extend_from_slice(b"HDR_V1::");
        source.extend_from_slice(&[0xE8, 0x10, 0x00, 0x00, 0x00]); // offset 8..13
        for idx in 0u8..140 {
            source.push(idx.wrapping_mul(3));
        }

        // Target inserts a 6-byte banner after HDR_V1::, shifting offset 8 -> target offset 14,
        // adjusts the rel32 displacement by +6 via `Add`, copies 135 bytes via Rift (0 residual!),
        // and copies a non-Rift-aligned slice with negative residual (-10).
        let mut target = Vec::new();
        target.extend_from_slice(b"HDR_V1::"); // Copy 0..8
        target.extend_from_slice(b"NEW20!"); // Insert 6 bytes -> target cursor is now 14
        target.extend_from_slice(&[0xE8, 0x16, 0x00, 0x00, 0x00]); // Add [0, 6, 0, 0, 0] at src 8..13 -> target 14..19
        target.extend_from_slice(source.get(13..148).unwrap_or_default()); // Copy 135 bytes (multi-byte LEB128 >= 128!) at src 13..148 -> target 19..154
        target.extend_from_slice(source.get(138..143).unwrap_or_default()); // Copy 5 bytes with negative residual (-10 from expected 148)

        let rift = RiftTable::new(vec![
            RiftEntry {
                source_offset: 13,
                target_offset: 19,
            },
            RiftEntry {
                source_offset: 8,
                target_offset: 14,
            },
        ]);
        // Verify RiftTable sorted order: (8 -> 14) comes before (13 -> 19)
        crate::check_eq!(
            crate::error::slice_get(rift.entries(), 0)?.target_offset,
            14
        );
        crate::check_eq!(rift.expected_source_offset(4), 4);
        crate::check_eq!(rift.expected_source_offset(14), 8);
        crate::check_eq!(rift.expected_source_offset(25), 19);

        let instructions = vec![
            DeltaInstruction::Copy {
                offset: 0,
                length: 8,
            },
            DeltaInstruction::Insert {
                data: b"NEW20!".to_vec(),
            },
            DeltaInstruction::Add {
                offset: 8,
                deltas: vec![0, 6, 0, 0, 0],
            },
            DeltaInstruction::Copy {
                offset: 13,
                length: 135,
            },
            DeltaInstruction::Copy {
                offset: 138,
                length: 5,
            },
        ];

        for fmt in [PatchFormat::Pa19, PatchFormat::Pa30] {
            let patch_bytes = PatchEncoder::encode(fmt, &source, &target, &rift, &instructions)?;
            let decoder = PatchDecoder::new(&patch_bytes)?;
            crate::check_eq!(decoder.header().format, fmt);
            crate::check_eq!(decoder.rift_table(), &rift);
            crate::check_eq!(decoder.instructions(), instructions.as_slice());

            let reconstructed = decoder.apply(&source)?;
            crate::check_eq!(reconstructed, target);
        }
        Ok(())
    }

    /// Verifies `source_checksum`, `target_checksum`, `target_size`, and `Copy`/`Add` bounds enforcement.
    #[test]
    fn test_apply_checksum_size_and_bounds_verification() -> Result<()> {
        let source = b"BASELINE_PAYLOAD";
        let target = b"BASELINE_UPDATED";
        let instructions = vec![
            DeltaInstruction::Copy {
                offset: 0,
                length: 9,
            },
            DeltaInstruction::Insert {
                data: b"UPDATED".to_vec(),
            },
        ];
        let valid_patch = PatchEncoder::encode(
            PatchFormat::Pa30,
            source,
            target,
            &RiftTable::default(),
            &instructions,
        )?;
        let decoder = PatchDecoder::new(&valid_patch)?;

        // 1. Source checksum mismatch (even if source CRC in header were tampered)
        let src_err = decoder.apply(b"TAMPERED_PAYLOAD");
        crate::check!(matches!(
            src_err,
            Err(MsiError::PatchApplication {
                stage: "source_checksum",
                ..
            })
        ));

        // 2. Target checksum mismatch (tampered target_checksum in header)
        let mut bad_tgt_crc_hdr = decoder.header().clone();
        bad_tgt_crc_hdr.target_checksum = SourceChecksum::new(0xCAFE_BABE);
        let bad_crc_bytes = PatchEncoder::encode_with_header(
            &bad_tgt_crc_hdr,
            &RiftTable::default(),
            &instructions,
        )?;
        let bad_crc_dec = PatchDecoder::new(&bad_crc_bytes)?;
        crate::check!(matches!(
            bad_crc_dec.apply(source),
            Err(MsiError::PatchApplication {
                stage: "target_checksum",
                ..
            })
        ));

        // 3. Target size mismatch (header declares 99 bytes while instructions emit 16 bytes)
        let mut bad_size_hdr = decoder.header().clone();
        bad_size_hdr.target_size = 99;
        let bad_size_bytes =
            PatchEncoder::encode_with_header(&bad_size_hdr, &RiftTable::default(), &instructions)?;
        let bad_size_dec = PatchDecoder::new(&bad_size_bytes)?;
        crate::check!(matches!(
            bad_size_dec.apply(source),
            Err(MsiError::PatchApplication {
                stage: "target_size",
                ..
            })
        ));

        // 4. Out-of-bounds Copy instruction
        let oob_copy_bytes = PatchEncoder::encode_with_header(
            decoder.header(),
            &RiftTable::default(),
            &[DeltaInstruction::Copy {
                offset: 12,
                length: 10,
            }],
        )?;
        let oob_copy_dec = PatchDecoder::new(&oob_copy_bytes)?;
        crate::check!(matches!(
            oob_copy_dec.apply(source),
            Err(MsiError::PatchApplication {
                stage: "copy_instruction",
                ..
            })
        ));

        // 5. Out-of-bounds Add instruction
        let oob_add_bytes = PatchEncoder::encode_with_header(
            decoder.header(),
            &RiftTable::default(),
            &[DeltaInstruction::Add {
                offset: 14,
                deltas: vec![1, 2, 3, 4],
            }],
        )?;
        let oob_add_dec = PatchDecoder::new(&oob_add_bytes)?;
        crate::check!(matches!(
            oob_add_dec.apply(source),
            Err(MsiError::PatchApplication {
                stage: "add_instruction",
                ..
            })
        ));
        Ok(())
    }

    /// Verifies `LEB128` varint bounds, Rift table truncation, and opcode tag header validation.
    #[test]
    fn test_corrupt_varint_rift_and_tag_headers() -> Result<()> {
        let mut max_varint = Vec::new();
        write_u32_leb128(&mut max_varint, u32::MAX);
        crate::check_eq!(max_varint.len(), 5);
        let mut cur = 0usize;
        crate::check_eq!(read_u32_leb128(&max_varint, &mut cur)?, u32::MAX);
        crate::check_eq!(cur, 5);

        let mut trunc_cur = 0usize;
        crate::check!(matches!(
            read_u32_leb128(&[0x80], &mut trunc_cur),
            Err(MsiError::DeltaDecode { offset: 1, .. })
        ));

        let mut over_cur = 0usize;
        crate::check!(matches!(
            read_u32_leb128(&[0xFF, 0xFF, 0xFF, 0xFF, 0x10], &mut over_cur),
            Err(MsiError::DeltaDecode { offset: 4, .. })
        ));

        let hdr = PatchHeader {
            format: PatchFormat::Pa30,
            magic: *b"PA30",
            source_checksum: SourceChecksum::compute(b"abc"),
            target_checksum: SourceChecksum::compute(b"abc"),
            target_size: 3,
        };
        let base = hdr.to_bytes();

        for suffix in [
            &[10u8][..],
            &[1, 0, 0x80],
            &[1, 0x80],
            &[0, 0x80],
            &[0, 5, OPCODE_COPY],
            &[0, 4, 0b0101_0101, 0],
            &[0, 1, 0b00, 0],
        ] {
            let mut buf = Vec::from(base);
            buf.extend_from_slice(suffix);
            crate::check!(matches!(
                PatchDecoder::new(&buf),
                Err(MsiError::DeltaDecode { .. })
            ));
        }
        Ok(())
    }

    /// Verifies corrupt `Copy`, `Insert`, and `Add` operand rejection and trailing byte detection.
    #[test]
    fn test_corrupt_instruction_operands_and_trailing_bytes() -> Result<()> {
        let hdr = PatchHeader {
            format: PatchFormat::Pa30,
            magic: *b"PA30",
            source_checksum: SourceChecksum::compute(b"abc"),
            target_checksum: SourceChecksum::compute(b"abc"),
            target_size: 3,
        };
        let base = hdr.to_bytes();

        for suffix in [
            &[0u8, 1, OPCODE_COPY, 1, 3][..],
            &[0, 1, OPCODE_COPY, 0x80],
            &[0, 1, OPCODE_COPY, 0, 0x80],
            &[0, 1, OPCODE_INSERT, 0x80],
            &[0, 1, OPCODE_INSERT, 5, b'a', b'b'],
            &[0, 1, OPCODE_ADD, 0x80],
            &[0, 1, OPCODE_ADD, 0, 0x80],
            &[0, 1, OPCODE_ADD, 1, 1, 0],
            &[0, 1, OPCODE_ADD, 0, 4, 1],
        ] {
            let mut buf = Vec::from(base);
            buf.extend_from_slice(suffix);
            crate::check!(matches!(
                PatchDecoder::new(&buf),
                Err(MsiError::DeltaDecode { .. })
            ));
        }

        let mut trailing = PatchEncoder::encode(
            PatchFormat::Pa30,
            b"abc",
            b"abc",
            &RiftTable::default(),
            &[DeltaInstruction::Copy {
                offset: 0,
                length: 3,
            }],
        )?;
        trailing.push(0xFF);
        crate::check!(matches!(
            PatchDecoder::new(&trailing),
            Err(MsiError::DeltaDecode { .. })
        ));
        Ok(())
    }

    /// Verifies `apply_to_file` filesystem round-trip and missing/corrupt source file errors.
    #[test]
    fn test_apply_to_file_roundtrip_and_io_errors() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src_path = dir.path().join("old.bin");
        let tgt_path = dir.path().join("new.bin");
        let source = b"Original v1.0 binary";
        let target = b"Original v2.0 binary!";
        std::fs::write(&src_path, source)?;

        let patch_bytes = PatchEncoder::encode(
            PatchFormat::Pa19,
            source,
            target,
            &RiftTable::default(),
            &[
                DeltaInstruction::Copy {
                    offset: 0,
                    length: 10,
                },
                DeltaInstruction::Add {
                    offset: 10,
                    deltas: vec![1],
                },
                DeltaInstruction::Copy {
                    offset: 11,
                    length: 9,
                },
                DeltaInstruction::Insert { data: vec![b'!'] },
            ],
        )?;
        let decoder = PatchDecoder::new(&patch_bytes)?;
        decoder.apply_to_file(&src_path, &tgt_path)?;
        crate::check_eq!(std::fs::read(&tgt_path)?, target);

        crate::check!(matches!(
            decoder.apply_to_file(&dir.path().join("nonexistent.bin"), &tgt_path),
            Err(MsiError::Io(_))
        ));
        crate::check!(matches!(
            decoder.apply_to_file(&src_path, dir.path()),
            Err(MsiError::Io(_))
        ));
        std::fs::write(&src_path, b"corrupted source")?;
        crate::check!(matches!(
            decoder.apply_to_file(&src_path, &tgt_path),
            Err(MsiError::PatchApplication {
                stage: "source_checksum",
                ..
            })
        ));
        crate::check_ne!(format!("{decoder:?}").len(), 0);
        crate::check_eq!(format!("{PatchEncoder:?}"), "PatchEncoder");
        Ok(())
    }

    /// Verifies 32-bit overflow guards in `PatchEncoder` and `encode_residual` on 64-bit targets.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn test_encoder_32bit_overflow_guards() -> Result<()> {
        let hdr = PatchHeader {
            format: PatchFormat::Pa30,
            magic: *b"PA30",
            source_checksum: SourceChecksum::new(0),
            target_checksum: SourceChecksum::new(0),
            target_size: 1,
        };
        let empty_non_zero = PatchEncoder::encode_with_header(&hdr, &RiftTable::default(), &[])?;
        crate::check_eq!(empty_non_zero.len(), PATCH_HEADER_SIZE + 2);

        let big_offset = (u32::MAX as usize) + 10;
        crate::check!(matches!(
            PatchEncoder::encode_with_header(
                &hdr,
                &RiftTable::new(vec![RiftEntry {
                    source_offset: big_offset,
                    target_offset: 0,
                }]),
                &[],
            ),
            Err(MsiError::DeltaDecode { .. })
        ));
        crate::check!(matches!(
            PatchEncoder::encode_with_header(
                &hdr,
                &RiftTable::new(vec![RiftEntry {
                    source_offset: 0,
                    target_offset: big_offset,
                }]),
                &[],
            ),
            Err(MsiError::DeltaDecode { .. })
        ));
        crate::check!(matches!(
            PatchEncoder::encode_with_header(
                &hdr,
                &RiftTable::default(),
                &[DeltaInstruction::Copy {
                    offset: 0,
                    length: big_offset,
                }],
            ),
            Err(MsiError::DeltaDecode { .. })
        ));
        crate::check!(matches!(
            PatchEncoder::encode_with_header(
                &hdr,
                &RiftTable::default(),
                &[DeltaInstruction::Copy {
                    offset: big_offset,
                    length: 1,
                }],
            ),
            Err(MsiError::DeltaDecode { .. })
        ));
        crate::check!(matches!(
            PatchEncoder::encode_with_header(
                &hdr,
                &RiftTable::default(),
                &[DeltaInstruction::Add {
                    offset: big_offset,
                    deltas: vec![1],
                }],
            ),
            Err(MsiError::DeltaDecode { .. })
        ));
        crate::check!(matches!(
            encode_residual(usize::MAX, 0, 0),
            Err(MsiError::DeltaDecode { .. })
        ));
        crate::check!(matches!(
            encode_residual(0, usize::MAX, 0),
            Err(MsiError::DeltaDecode { .. })
        ));
        Ok(())
    }
}
