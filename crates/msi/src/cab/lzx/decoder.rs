//! Microsoft LZX block decompression and MSB-first 16-bit word-aligned bitstream reader.

use super::huffman::{decode_tree_lengths, HuffmanTree};
use super::{
    e8_translate_with_size, num_position_slots, slot_base_offset, slot_extra_bits, LzxState,
    LZX_ALIGNED_TREE_NUM_SYMBOLS, LZX_MIN_WINDOW_BITS, LZX_NUM_SECONDARY_LENGTHS,
    LZX_PRE_TREE_NUM_SYMBOLS,
};
use crate::cab::folder::CompressionType;
use crate::error::{CodecDirection, MsiError, Result};

/// MSB-first 16-bit little-endian word-aligned bitstream reader for Microsoft LZX (`[MS-PATCH]`).
#[derive(Debug)]
pub struct LzxBitReader<'a> {
    /// Underlying compressed byte slice.
    bytes: &'a [u8],
    /// Current byte read cursor in `bytes`.
    cursor: usize,
    /// Left-justified 64-bit bit accumulator (valid bits occupy the highest `bits_count` bits).
    bit_buffer: u64,
    /// Number of valid bits currently held in `bit_buffer` (`0..=31`).
    bits_count: u8,
}

impl<'a> LzxBitReader<'a> {
    /// Creates a new [`LzxBitReader`].
    ///
    /// # Arguments
    ///
    /// * `bytes` - Compressed LZX bitstream slice.
    ///
    /// # Returns
    ///
    /// Initialized [`LzxBitReader`].
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            cursor: 0,
            bit_buffer: 0,
            bits_count: 0,
        }
    }

    /// Reads a single bit (`0` or `1`) MSB-first from the bitstream.
    ///
    /// # Returns
    ///
    /// `0` or `1` bit value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if the bitstream ends prematurely.
    pub fn read_bit(&mut self) -> Result<u8> {
        self.read_bits(1).map(|v| u8::try_from(v).unwrap_or(0))
    }

    /// Reads `n` bits (`0..=24`) MSB-first from the 16-bit little-endian word stream.
    ///
    /// # Arguments
    ///
    /// * `n` - Number of bits to extract (`0..=24`).
    ///
    /// # Returns
    ///
    /// Extracted unsigned integer value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if `bytes` ends before `n` bits are available.
    pub fn read_bits(&mut self, n: u8) -> Result<u32> {
        if n == 0 {
            return Ok(0);
        }

        while self.bits_count < n {
            if self.cursor.saturating_add(2) > self.bytes.len() {
                return Err(MsiError::CabinetCodec {
                    codec: CompressionType::Lzx {
                        window_bits: LZX_MIN_WINDOW_BITS,
                    },
                    direction: CodecDirection::Decompress,
                    reason: "unexpected end of LZX bitstream".to_string(),
                });
            }

            let word = u16::from_le_bytes([
                self.bytes.get(self.cursor).copied().unwrap_or_default(),
                self.bytes
                    .get(self.cursor.saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
            ]);
            self.cursor = self.cursor.saturating_add(2);
            let shift = 48_u8.saturating_sub(self.bits_count);
            self.bit_buffer |= u64::from(word) << shift;
            self.bits_count = self.bits_count.saturating_add(16);
        }

        let val = u32::try_from(self.bit_buffer >> (64_u8.saturating_sub(n))).unwrap_or(0);
        self.bit_buffer <<= n;
        self.bits_count = self.bits_count.saturating_sub(n);
        Ok(val)
    }

    /// Aligns the bit position to the next 16-bit word boundary by discarding remaining bits in the active 16-bit word.
    pub const fn align_to_16(&mut self) {
        self.bit_buffer = 0;
        self.bits_count = 0;
    }

    /// Reads a raw 32-bit little-endian integer directly from the byte-aligned stream.
    ///
    /// # Returns
    ///
    /// Parsed `u32` value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if fewer than 4 bytes remain.
    pub fn read_raw_u32_le(&mut self) -> Result<u32> {
        let end = self.cursor.saturating_add(4);
        let Some(slice) = self.bytes.get(self.cursor..end) else {
            return Err(MsiError::CabinetCodec {
                codec: CompressionType::Lzx {
                    window_bits: LZX_MIN_WINDOW_BITS,
                },
                direction: CodecDirection::Decompress,
                reason: "unexpected end of LZX uncompressed block header".to_string(),
            });
        };
        self.cursor = end;
        Ok(u32::from_le_bytes([
            slice.first().copied().unwrap_or_default(),
            slice.get(1).copied().unwrap_or_default(),
            slice.get(2).copied().unwrap_or_default(),
            slice.get(3).copied().unwrap_or_default(),
        ]))
    }

    /// Reads `len` literal bytes after aligning to a 16-bit word boundary, advancing past any trailing pad byte.
    ///
    /// # Arguments
    ///
    /// * `len` - Number of uncompressed literal bytes to read.
    ///
    /// # Returns
    ///
    /// Borrowed slice of `len` literal bytes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if the literal stream is truncated.
    pub fn read_bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        self.align_to_16();
        let start = self.cursor;
        let end = start.saturating_add(len);
        if end > self.bytes.len() {
            return Err(MsiError::CabinetCodec {
                codec: CompressionType::Lzx {
                    window_bits: LZX_MIN_WINDOW_BITS,
                },
                direction: CodecDirection::Decompress,
                reason: "unexpected end of LZX literal byte stream".to_string(),
            });
        }
        self.cursor = end;
        if len % 2 != 0 && self.cursor < self.bytes.len() {
            self.cursor = self.cursor.saturating_add(1);
        }
        Ok(self.bytes.get(start..end).unwrap_or_default())
    }
}

/// Reads a single 20-element 4-bit pre-tree and decodes `target` lengths relative to `prev`.
fn read_pre_tree_and_decode_slice(
    reader: &mut LzxBitReader<'_>,
    target: &mut [u8],
    prev: &[u8],
) -> Result<()> {
    let mut pre_lengths = [0u8; LZX_PRE_TREE_NUM_SYMBOLS];
    for l in &mut pre_lengths {
        *l = u8::try_from(reader.read_bits(4)?).unwrap_or(0);
    }
    let pre_tree = HuffmanTree::from_lengths(&pre_lengths)?;
    decode_tree_lengths(reader, &pre_tree, target, prev)
}

/// Parses the header of the next LZX block (`block_type`, `block_size`, and block trees/offsets).
fn begin_next_lzx_block(state: &mut LzxState, reader: &mut LzxBitReader<'_>) -> Result<()> {
    let block_type = u8::try_from(reader.read_bits(3)?).unwrap_or(0);
    let block_size = usize::try_from(reader.read_bits(24)?).unwrap_or(0);
    if block_size == 0 {
        return Err(MsiError::CabinetCodec {
            codec: CompressionType::Lzx {
                window_bits: state.window_bits,
            },
            direction: CodecDirection::Decompress,
            reason: "zero-length LZX block is invalid".to_string(),
        });
    }

    match block_type {
        1 | 2 => {
            let aligned = if block_type == 2 {
                let mut al_lengths = [0u8; LZX_ALIGNED_TREE_NUM_SYMBOLS];
                for l in &mut al_lengths {
                    *l = u8::try_from(reader.read_bits(3)?).unwrap_or(0);
                }
                Some(HuffmanTree::from_lengths(&al_lengths)?)
            } else {
                None
            };

            let slots = num_position_slots(state.window_bits);
            let main_size = slots.saturating_mul(8).saturating_add(256);
            let mut new_main = vec![0u8; main_size];
            read_pre_tree_and_decode_slice(
                reader,
                new_main.get_mut(..256).unwrap_or_default(),
                state.main_tree_lengths.get(..256).unwrap_or_default(),
            )?;
            read_pre_tree_and_decode_slice(
                reader,
                new_main.get_mut(256..).unwrap_or_default(),
                state.main_tree_lengths.get(256..).unwrap_or_default(),
            )?;
            let main_tree = HuffmanTree::from_lengths(&new_main)?;

            let mut new_sec = vec![0u8; LZX_NUM_SECONDARY_LENGTHS];
            read_pre_tree_and_decode_slice(reader, &mut new_sec, &state.secondary_tree_lengths)?;
            let sec_tree = HuffmanTree::from_lengths(&new_sec)?;

            state.main_tree_lengths = new_main;
            state.secondary_tree_lengths = new_sec;
            state.active_main_tree = Some(main_tree);
            state.active_sec_tree = Some(sec_tree);
            state.active_aligned_tree = aligned;
            state.block_type = block_type;
            state.block_remaining = block_size;
            Ok(())
        }
        3 => {
            reader.align_to_16();
            state.r0 = reader.read_raw_u32_le()?;
            state.r1 = reader.read_raw_u32_le()?;
            state.r2 = reader.read_raw_u32_le()?;
            if state.r0 == 0 || state.r1 == 0 || state.r2 == 0 {
                return Err(MsiError::CabinetCodec {
                    codec: CompressionType::Lzx {
                        window_bits: state.window_bits,
                    },
                    direction: CodecDirection::Decompress,
                    reason: "invalid zero repeat offset in uncompressed LZX block".to_string(),
                });
            }
            state.active_main_tree = None;
            state.active_sec_tree = None;
            state.active_aligned_tree = None;
            state.block_type = 3;
            state.block_remaining = block_size;
            Ok(())
        }
        _ => Err(MsiError::CabinetCodec {
            codec: CompressionType::Lzx {
                window_bits: state.window_bits,
            },
            direction: CodecDirection::Decompress,
            reason: format!("unsupported LZX block type {block_type}"),
        }),
    }
}

/// Appends a decoded byte `b` to `decomp_bytes` and advances `state`'s sliding window.
fn push_window_byte(state: &mut LzxState, decomp_bytes: &mut Vec<u8>, b: u8) {
    decomp_bytes.push(b);
    crate::error::slice_set(&mut state.window, state.window_pos, b);
    state.window_pos = state
        .window_pos
        .saturating_add(1)
        .checked_rem(state.window_size)
        .unwrap_or(0);
}

/// Decompresses a single `CFDATA` frame (`expected_uncomp_len` <= 32,768 bytes) from `input`.
#[allow(
    clippy::cast_possible_wrap,
    reason = "32-bit E8 file size header bit pattern intentionally reinterpreted as signed i32 per [MS-PATCH]"
)]
pub(super) fn decompress_block_inner(
    state: &mut LzxState,
    input: &[u8],
    expected_uncomp_len: usize,
) -> Result<Vec<u8>> {
    if expected_uncomp_len == 0 {
        return Ok(Vec::new());
    }
    let mut reader = LzxBitReader::new(input);

    if !state.header_read {
        let has_e8 = reader.read_bit()?;
        if has_e8 != 0 {
            let hi = reader.read_bits(16)?;
            let lo = reader.read_bits(16)?;
            state.intel_filesize = ((hi << 16) | lo) as i32;
        } else {
            state.intel_filesize = 0;
        }
        state.header_read = true;
    }

    let mut output = Vec::with_capacity(expected_uncomp_len);

    while output.len() < expected_uncomp_len {
        if state.block_remaining == 0 {
            begin_next_lzx_block(state, &mut reader)?;
        }

        let chunk_target = expected_uncomp_len
            .saturating_sub(output.len())
            .min(state.block_remaining);

        if state.block_type == 3 {
            let raw = reader.read_bytes(chunk_target)?;
            for &b in raw {
                push_window_byte(state, &mut output, b);
            }
            state.block_remaining = state.block_remaining.saturating_sub(chunk_target);
        } else {
            decode_lz_subchunk(state, &mut reader, &mut output, chunk_target)?;
        }
    }

    if state.intel_filesize != 0 && state.frames_processed < 32_768 && output.len() > 10 {
        e8_translate_with_size(
            &mut output,
            state.total_uncompressed_bytes,
            state.intel_filesize,
            true,
        );
    }

    state.total_uncompressed_bytes = state.total_uncompressed_bytes.saturating_add(output.len());
    state.frames_processed = state.frames_processed.saturating_add(1);
    Ok(output)
}

/// Decodes `chunk_target` uncompressed bytes from the active Type 1 or Type 2 LZX block.
fn decode_lz_subchunk(
    state: &mut LzxState,
    reader: &mut LzxBitReader<'_>,
    output: &mut Vec<u8>,
    chunk_target: usize,
) -> Result<()> {
    let main_tree = state
        .active_main_tree
        .clone()
        .ok_or_else(|| MsiError::CabinetCodec {
            codec: CompressionType::Lzx {
                window_bits: state.window_bits,
            },
            direction: CodecDirection::Decompress,
            reason: "missing active LZX main tree".to_string(),
        })?;
    let sec_tree = state
        .active_sec_tree
        .clone()
        .ok_or_else(|| MsiError::CabinetCodec {
            codec: CompressionType::Lzx {
                window_bits: state.window_bits,
            },
            direction: CodecDirection::Decompress,
            reason: "missing active LZX length tree".to_string(),
        })?;
    let aligned_tree = state.active_aligned_tree.clone();

    let goal_len = output.len().saturating_add(chunk_target);
    let mut produced = 0usize;

    while output.len() < goal_len {
        let sym = usize::from(main_tree.decode_symbol(reader)?);
        if sym < 256 {
            push_window_byte(state, output, u8::try_from(sym).unwrap_or(0));
            produced = produced.saturating_add(1);
        } else {
            let match_hdr = sym.saturating_sub(256);
            let len_hdr = match_hdr & 7;
            let slot = match_hdr >> 3;

            let match_len = if len_hdr < 7 {
                len_hdr.saturating_add(2)
            } else {
                usize::from(sec_tree.decode_symbol(reader)?).saturating_add(9)
            };

            if output.len().saturating_add(match_len) > goal_len {
                return Err(MsiError::CabinetCodec {
                    codec: CompressionType::Lzx {
                        window_bits: state.window_bits,
                    },
                    direction: CodecDirection::Decompress,
                    reason: "LZX match crosses frame or block boundary".to_string(),
                });
            }

            let offset = decode_match_offset(state, reader, slot, aligned_tree.as_ref())?;
            let available_history = state
                .total_uncompressed_bytes
                .saturating_add(output.len())
                .min(state.window_size);
            if offset > available_history {
                return Err(MsiError::CabinetCodec {
                    codec: CompressionType::Lzx {
                        window_bits: state.window_bits,
                    },
                    direction: CodecDirection::Decompress,
                    reason: format!(
                        "invalid LZX match offset {offset} (history {available_history})"
                    ),
                });
            }

            for _ in 0..match_len {
                let src_idx = state
                    .window_pos
                    .saturating_add(state.window_size)
                    .saturating_sub(offset)
                    .checked_rem(state.window_size)
                    .unwrap_or(0);
                let b = state.window.get(src_idx).copied().unwrap_or_default();
                push_window_byte(state, output, b);
            }
            produced = produced.saturating_add(match_len);
        }
    }

    state.block_remaining = state.block_remaining.saturating_sub(produced);
    Ok(())
}

/// Decodes a match lookback offset and updates repeated offsets `R0`, `R1`, `R2`.
fn decode_match_offset(
    state: &mut LzxState,
    reader: &mut LzxBitReader<'_>,
    slot: usize,
    aligned_tree: Option<&HuffmanTree>,
) -> Result<usize> {
    let offset = if slot == 0 {
        usize::try_from(state.r0).unwrap_or(0)
    } else if slot == 1 {
        let off = usize::try_from(state.r1).unwrap_or(0);
        state.r1 = state.r0;
        state.r0 = u32::try_from(off).unwrap_or(0);
        off
    } else if slot == 2 {
        let off = usize::try_from(state.r2).unwrap_or(0);
        state.r2 = state.r0;
        state.r0 = u32::try_from(off).unwrap_or(0);
        off
    } else {
        let extra_bits = slot_extra_bits(slot);
        let base = slot_base_offset(slot);
        let raw_off = if let (Some(t), true) = (aligned_tree, extra_bits >= 3) {
            let high = reader.read_bits(extra_bits.saturating_sub(3))? << 3;
            let low = u32::from(t.decode_symbol(reader)?);
            base.saturating_add(high).saturating_add(low)
        } else if extra_bits > 0 {
            let extra = reader.read_bits(extra_bits)?;
            base.saturating_add(extra)
        } else {
            base
        };

        let off = usize::try_from(raw_off.saturating_sub(2)).unwrap_or(0);
        state.r2 = state.r1;
        state.r1 = state.r0;
        state.r0 = u32::try_from(off).unwrap_or(0);
        off
    };
    Ok(offset)
}
