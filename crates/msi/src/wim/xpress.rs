//! XPRESS LZ77 and XPRESS Huffman Decompression (`[MS-XCA]` Sections 2.1 - 2.2, 2.4).
//!
//! Implements both plain XPRESS (`LZ77` with 32-bit flag words) and XPRESS Huffman
//! (`256`-byte nibble-packed canonical prefix table + interleaved 16-bit LE bitstream + `LZ77`
//! matches) used by standard `/compress:fast` Windows Imaging (`.wim`) resources.

use crate::error::{MsiError, Result};

/// Uncompressed output block boundary (64 KiB) at which XPRESS Huffman reloads a new 256-byte prefix table.
const XPRESS_HUFF_BLOCK_SIZE: usize = 65_536;

/// Lookup table size for 15-bit canonical Huffman prefix decoding (`1 << 15`).
const HUFF_TABLE_SIZE: usize = 1 << 15;

/// Total alphabet cardinality in XPRESS Huffman (`256` literals + `256` match headers).
const XPRESS_HUFF_SYMBOLS: usize = 512;

/// Decompresses a plain XPRESS (`LZ77` 32-bit flag-word) chunk (`[MS-XCA]` Section 2.4).
///
/// # Arguments
///
/// * `input` - Compressed plain XPRESS byte slice.
/// * `output_size` - Exact uncompressed byte count expected for this chunk.
///
/// # Returns
///
/// Decompressed byte vector of length `output_size`.
///
/// # Errors
///
/// Returns [`MsiError::WimDecompressionError`] if a flag word, match header, or extended
/// length is truncated, a match offset exceeds already-decoded output, or total output
/// length does not equal `output_size`.
pub fn decompress_xpress(input: &[u8], output_size: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(output_size);
    let mut in_pos = 0;

    while in_pos < input.len() && out.len() < output_size {
        if in_pos.saturating_add(4) > input.len() {
            return Err(MsiError::WimDecompressionError {
                algorithm: "XPRESS".to_string(),
                reason: "Truncated 32-bit flag block".to_string(),
            });
        }

        let mut tag = u32::from_le_bytes([
            input.get(in_pos).copied().unwrap_or_default(),
            input
                .get(in_pos.saturating_add(1))
                .copied()
                .unwrap_or_default(),
            input
                .get(in_pos.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            input
                .get(in_pos.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);
        in_pos = in_pos.saturating_add(4);

        for _ in 0..32 {
            if in_pos >= input.len() || out.len() >= output_size {
                break;
            }

            if (tag & 1) == 0 {
                out.push(input.get(in_pos).copied().unwrap_or_default());
                in_pos = in_pos.saturating_add(1);
            } else {
                let (offset, length) = parse_plain_xpress_match(input, &mut in_pos, out.len())?;
                let start = out.len().saturating_sub(offset);
                let copy_len = length.min(output_size.saturating_sub(out.len()));
                for i in 0..copy_len {
                    let b = out
                        .get(start.saturating_add(i))
                        .copied()
                        .unwrap_or_default();
                    out.push(b);
                }
            }
            tag >>= 1;
        }
    }

    if out.len() != output_size {
        return Err(MsiError::WimDecompressionError {
            algorithm: "XPRESS".to_string(),
            reason: format!(
                "Output size mismatch: expected {output_size}, got {}",
                out.len()
            ),
        });
    }

    Ok(out)
}

/// Parses a single `LZ77` `(offset, length)` match token from a plain XPRESS stream.
///
/// # Arguments
///
/// * `input` - Compressed plain XPRESS byte slice.
/// * `in_pos` - Mutable byte cursor advanced past the match descriptor.
/// * `current_out_len` - Number of bytes already emitted into the output buffer.
///
/// # Returns
///
/// Decoded `(match_offset, match_length)` pair.
///
/// # Errors
///
/// Returns [`MsiError::WimDecompressionError`] on truncated match fields or invalid `match_offset`.
fn parse_plain_xpress_match(
    input: &[u8],
    in_pos: &mut usize,
    current_out_len: usize,
) -> Result<(usize, usize)> {
    if (*in_pos).saturating_add(2) > input.len() {
        return Err(MsiError::WimDecompressionError {
            algorithm: "XPRESS".to_string(),
            reason: "Truncated match info".to_string(),
        });
    }

    let match_info = u16::from_le_bytes([
        input.get(*in_pos).copied().unwrap_or_default(),
        input
            .get((*in_pos).saturating_add(1))
            .copied()
            .unwrap_or_default(),
    ]);
    *in_pos = (*in_pos).saturating_add(2);

    let offset = usize::from(match_info >> 3) + 1;
    let mut length = usize::from(match_info & 7) + 3;

    if length == 10 {
        if *in_pos >= input.len() {
            return Err(MsiError::WimDecompressionError {
                algorithm: "XPRESS".to_string(),
                reason: "Truncated match length".to_string(),
            });
        }
        let extra = usize::from(input.get(*in_pos).copied().unwrap_or_default());
        *in_pos = (*in_pos).saturating_add(1);
        length = length.saturating_add(extra);

        if extra == 255 {
            if (*in_pos).saturating_add(2) > input.len() {
                return Err(MsiError::WimDecompressionError {
                    algorithm: "XPRESS".to_string(),
                    reason: "Truncated extended match length".to_string(),
                });
            }
            let extra2 = usize::from(u16::from_le_bytes([
                input.get(*in_pos).copied().unwrap_or_default(),
                input
                    .get((*in_pos).saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
            ]));
            *in_pos = (*in_pos).saturating_add(2);
            length = length.saturating_add(extra2);
        }
    }

    if offset > current_out_len {
        return Err(MsiError::WimDecompressionError {
            algorithm: "XPRESS".to_string(),
            reason: format!("Match offset {offset} exceeds output size {current_out_len}"),
        });
    }

    Ok((offset, length))
}

/// 16-bit little-endian word-refilling MSB bitstream reader per `[MS-XCA]` Section 2.2.4.
struct XpressHuffBitReader {
    /// MSB-aligned shift register holding up to 32 buffered bits.
    bits: u32,
    /// Number of valid unread bits currently in the upper positions of `bits` (`0..=32`).
    valid_bits: u32,
    /// Next unread byte position in the input buffer.
    in_pos: usize,
}

impl XpressHuffBitReader {
    /// Initializes the bitstream from two 16-bit little-endian words starting at `in_pos`.
    ///
    /// # Arguments
    ///
    /// * `input` - Compressed XPRESS Huffman input slice.
    /// * `in_pos` - Byte offset immediately following the 256-byte Huffman length table.
    ///
    /// # Returns
    ///
    /// Initialized [`XpressHuffBitReader`] with 32 buffered bits.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if fewer than 4 bytes follow `in_pos`.
    fn new(input: &[u8], in_pos: usize) -> Result<Self> {
        if in_pos.saturating_add(4) > input.len() {
            return Err(MsiError::WimDecompressionError {
                algorithm: "XPRESS Huffman".to_string(),
                reason: "Truncated initial 32-bit Huffman bitstream header".to_string(),
            });
        }
        let w0 = u16::from_le_bytes([
            input.get(in_pos).copied().unwrap_or_default(),
            input
                .get(in_pos.saturating_add(1))
                .copied()
                .unwrap_or_default(),
        ]);
        let w1 = u16::from_le_bytes([
            input
                .get(in_pos.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            input
                .get(in_pos.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);
        Ok(Self {
            bits: (u32::from(w0) << 16) | u32::from(w1),
            valid_bits: 32,
            in_pos: in_pos.saturating_add(4),
        })
    }

    /// Peeks the top 15 bits of the shift register for `O(1)` canonical table lookup.
    ///
    /// # Returns
    ///
    /// 15-bit MSB prefix index (`0..32768`).
    const fn peek_15(&self) -> usize {
        (self.bits >> 17) as usize
    }

    /// Consumes `count` bits (`1..=15`) and refills a 16-bit LE word when `valid_bits < 16`.
    ///
    /// # Arguments
    ///
    /// * `count` - Number of bits to advance (`1..=15`).
    /// * `input` - Underlying XPRESS Huffman input byte slice.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if `count` exceeds `self.valid_bits`.
    fn consume(&mut self, count: u32, input: &[u8]) -> Result<()> {
        if count > self.valid_bits {
            return Err(MsiError::WimDecompressionError {
                algorithm: "XPRESS Huffman".to_string(),
                reason: "Unexpected end of XPRESS Huffman bitstream".to_string(),
            });
        }
        self.bits <<= count;
        self.valid_bits = self.valid_bits.saturating_sub(count);
        if self.valid_bits < 16 && self.in_pos.saturating_add(2) <= input.len() {
            let word = u16::from_le_bytes([
                input.get(self.in_pos).copied().unwrap_or_default(),
                input
                    .get(self.in_pos.saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
            ]);
            self.in_pos = self.in_pos.saturating_add(2);
            self.bits |= u32::from(word) << 16_u32.saturating_sub(self.valid_bits);
            self.valid_bits = self.valid_bits.saturating_add(16);
        }
        Ok(())
    }

    /// Reads an exact `count`-bit (`1..=15`) integer from the MSB of the shift register.
    ///
    /// # Arguments
    ///
    /// * `count` - Number of offset bits to read (`1..=15`).
    /// * `input` - Underlying XPRESS Huffman input byte slice.
    ///
    /// # Returns
    ///
    /// Unsigned integer value of the `count` consumed bits.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if fewer than `count` bits remain.
    fn read_bits(&mut self, count: u32, input: &[u8]) -> Result<usize> {
        let val = (self.bits >> 32_u32.saturating_sub(count)) as usize;
        self.consume(count, input)?;
        Ok(val)
    }

    /// Reads one raw byte directly from `input[self.in_pos]` (interleaved before next word refill).
    ///
    /// # Arguments
    ///
    /// * `input` - Underlying XPRESS Huffman input byte slice.
    ///
    /// # Returns
    ///
    /// Raw byte read from `self.in_pos`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if `self.in_pos >= input.len()`.
    fn read_raw_u8(&mut self, input: &[u8]) -> Result<u8> {
        let Some(&b) = input.get(self.in_pos) else {
            return Err(MsiError::WimDecompressionError {
                algorithm: "XPRESS Huffman".to_string(),
                reason: "Truncated extended match length byte".to_string(),
            });
        };
        self.in_pos = self.in_pos.saturating_add(1);
        Ok(b)
    }

    /// Reads a raw 16-bit little-endian integer directly from `input[self.in_pos..self.in_pos + 2]`.
    ///
    /// # Arguments
    ///
    /// * `input` - Underlying XPRESS Huffman input byte slice.
    ///
    /// # Returns
    ///
    /// Raw `u16` decoded in little-endian order.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if fewer than 2 bytes remain at `self.in_pos`.
    fn read_raw_u16(&mut self, input: &[u8]) -> Result<u16> {
        if self.in_pos.saturating_add(2) > input.len() {
            return Err(MsiError::WimDecompressionError {
                algorithm: "XPRESS Huffman".to_string(),
                reason: "Truncated 16-bit extended match length".to_string(),
            });
        }
        let val = u16::from_le_bytes([
            input.get(self.in_pos).copied().unwrap_or_default(),
            input
                .get(self.in_pos.saturating_add(1))
                .copied()
                .unwrap_or_default(),
        ]);
        self.in_pos = self.in_pos.saturating_add(2);
        Ok(val)
    }

    /// Reads a raw 32-bit little-endian integer directly from `input[self.in_pos..self.in_pos + 4]`.
    ///
    /// # Arguments
    ///
    /// * `input` - Underlying XPRESS Huffman input byte slice.
    ///
    /// # Returns
    ///
    /// Raw `u32` decoded in little-endian order.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if fewer than 4 bytes remain at `self.in_pos`.
    fn read_raw_u32(&mut self, input: &[u8]) -> Result<u32> {
        if self.in_pos.saturating_add(4) > input.len() {
            return Err(MsiError::WimDecompressionError {
                algorithm: "XPRESS Huffman".to_string(),
                reason: "Truncated 32-bit extended match length".to_string(),
            });
        }
        let val = u32::from_le_bytes([
            input.get(self.in_pos).copied().unwrap_or_default(),
            input
                .get(self.in_pos.saturating_add(1))
                .copied()
                .unwrap_or_default(),
            input
                .get(self.in_pos.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            input
                .get(self.in_pos.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);
        self.in_pos = self.in_pos.saturating_add(4);
        Ok(val)
    }
}

/// Builds a 32,768-entry canonical 15-bit decode table from a 256-byte nibble-packed length array.
///
/// Each `u16` entry packs `(code_bit_length << 9) | symbol_index`.
///
/// # Arguments
///
/// * `packed_lengths` - 256-byte nibble-packed bit lengths for the 512 XPRESS Huffman symbols.
///
/// # Returns
///
/// Populated `32,768`-entry canonical lookup table.
///
/// # Errors
///
/// Returns [`MsiError::WimDecompressionError`] if the symbol bit lengths do not form a complete
/// canonical prefix code (`Kraft` sum `!= 32768`).
fn build_xpress_huffman_table(packed_lengths: &[u8; 256]) -> Result<Vec<u16>> {
    let mut lengths = [0u8; XPRESS_HUFF_SYMBOLS];
    let mut bl_count = [0usize; 16];

    for (idx, &byte) in packed_lengths.iter().enumerate() {
        let low = byte & 0x0F;
        let high = byte >> 4;
        crate::error::slice_set(lengths.as_mut(), idx.saturating_mul(2), low);
        crate::error::slice_set(
            lengths.as_mut(),
            idx.saturating_mul(2).saturating_add(1),
            high,
        );
        if low > 0 {
            {
                let idx_v = usize::from(low);
                let next_v = bl_count
                    .get(idx_v)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                crate::error::slice_set(bl_count.as_mut(), idx_v, next_v);
            }
        }
        if high > 0 {
            {
                let idx_v = usize::from(high);
                let next_v = bl_count
                    .get(idx_v)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                crate::error::slice_set(bl_count.as_mut(), idx_v, next_v);
            }
        }
    }

    let mut kraft_sum = 0usize;
    for (bits, &cnt) in bl_count.iter().enumerate().skip(1) {
        kraft_sum = kraft_sum.saturating_add(cnt << 15_usize.saturating_sub(bits));
    }
    if kraft_sum != HUFF_TABLE_SIZE {
        return Err(MsiError::WimDecompressionError {
            algorithm: "XPRESS Huffman".to_string(),
            reason: format!(
                "Invalid canonical Huffman prefix table (Kraft sum {kraft_sum}, expected {HUFF_TABLE_SIZE})"
            ),
        });
    }

    let mut next_code = [0usize; 16];
    let mut code = 0usize;
    for bits in 1_usize..=15 {
        code = code.saturating_add(
            bl_count
                .get(bits.saturating_sub(1))
                .copied()
                .unwrap_or_default(),
        ) << 1;
        crate::error::slice_set(next_code.as_mut(), bits, code);
    }

    let mut table = vec![0u16; HUFF_TABLE_SIZE];
    for (sym, &len_u8) in lengths.iter().enumerate() {
        if len_u8 == 0 {
            continue;
        }
        let len = usize::from(len_u8);
        let sym_code = next_code.get(len).copied().unwrap_or_default();
        {
            let idx_v = len;
            let val_v = crate::error::slice_get(&next_code, len)?.saturating_add(1);
            crate::error::slice_set(next_code.as_mut(), idx_v, val_v);
        }
        let shift = 15_usize.saturating_sub(len);
        let start = sym_code << shift;
        let span = 1usize << shift;
        let packed = (u16::from(len_u8) << 9) | u16::try_from(sym).unwrap_or(0);
        crate::error::slice_fill(table.as_mut(), start..start.saturating_add(span), packed);
    }

    Ok(table)
}

/// Decodes a single `LZ77` `(offset, length)` match from `match_sym` (`0..256`) and `reader`.
///
/// # Arguments
///
/// * `match_sym` - Match symbol index (`symbol - 256`).
/// * `reader` - Active [`XpressHuffBitReader`].
/// * `input` - Compressed XPRESS Huffman byte slice.
///
/// # Returns
///
/// Decoded `(match_offset, match_length)` pair.
///
/// # Errors
///
/// Returns [`MsiError::WimDecompressionError`] on truncated or out-of-spec extended lengths or offset bits.
fn decode_xpress_huffman_match(
    match_sym: usize,
    reader: &mut XpressHuffBitReader,
    input: &[u8],
) -> Result<(usize, usize)> {
    let offset_bits = u32::try_from((match_sym >> 4) & 0x0F).unwrap_or(0);
    let mut length_base = match_sym & 0x0F;

    if length_base == 15 {
        let extra1 = usize::from(reader.read_raw_u8(input)?);
        if extra1 < 255 {
            length_base = 15 + extra1;
        } else {
            let extra2 = usize::from(reader.read_raw_u16(input)?);
            if extra2 > 0 {
                if extra2 < 15 {
                    return Err(MsiError::WimDecompressionError {
                        algorithm: "XPRESS Huffman".to_string(),
                        reason: format!("Invalid 16-bit extended match length {extra2} (< 15)"),
                    });
                }
                length_base = extra2;
            } else {
                let extra3 = usize::try_from(reader.read_raw_u32(input)?).unwrap_or(usize::MAX);
                if extra3 < 15 {
                    return Err(MsiError::WimDecompressionError {
                        algorithm: "XPRESS Huffman".to_string(),
                        reason: format!("Invalid 32-bit extended match length {extra3} (< 15)"),
                    });
                }
                length_base = extra3;
            }
        }
    }

    let match_length = length_base.saturating_add(3);
    let match_offset = if offset_bits == 0 {
        1usize
    } else {
        let low_bits = reader.read_bits(offset_bits, input)?;
        (1usize << offset_bits).saturating_add(low_bits)
    };

    Ok((match_offset, match_length))
}

/// Decompresses an XPRESS Huffman chunk (`[MS-XCA]` Sections 2.1.4 and 2.2.4).
///
/// # Arguments
///
/// * `input` - Compressed XPRESS Huffman chunk bytes (beginning with the 256-byte nibble length table).
/// * `output_size` - Exact uncompressed byte count expected for this chunk.
///
/// # Returns
///
/// Decompressed byte vector of length `output_size`.
///
/// # Errors
///
/// Returns [`MsiError::WimDecompressionError`] if the 256-byte Huffman prefix table is truncated or
/// fails Kraft completeness, if the bitstream or extended lengths are truncated, or if an `LZ77`
/// match offset or length exceeds valid bounds.
pub fn decompress_xpress_huffman(input: &[u8], output_size: usize) -> Result<Vec<u8>> {
    if output_size == 0 {
        return Ok(Vec::new());
    }

    let mut out = Vec::with_capacity(output_size);
    let mut in_pos = 0usize;

    while out.len() < output_size {
        if in_pos.saturating_add(256) > input.len() {
            return Err(MsiError::WimDecompressionError {
                algorithm: "XPRESS Huffman".to_string(),
                reason: "Truncated 256-byte Huffman prefix table".to_string(),
            });
        }
        let mut table_bytes = [0u8; 256];
        table_bytes.copy_from_slice(
            input
                .get(in_pos..in_pos.saturating_add(256))
                .unwrap_or_default(),
        );
        let table = build_xpress_huffman_table(&table_bytes)?;
        let mut reader = XpressHuffBitReader::new(input, in_pos.saturating_add(256))?;

        let block_end = out
            .len()
            .saturating_add(XPRESS_HUFF_BLOCK_SIZE)
            .min(output_size);
        while out.len() < block_end {
            let packed = table.get(reader.peek_15()).copied().unwrap_or_default();
            let sym = usize::from(packed & 0x01FF);
            let sym_len = u32::from(packed >> 9);
            reader.consume(sym_len, input)?;

            if sym < 256 {
                out.push(u8::try_from(sym).unwrap_or(0));
            } else {
                let (offset, length) =
                    decode_xpress_huffman_match(sym.saturating_sub(256), &mut reader, input)?;
                if offset > out.len() || out.len().saturating_add(length) > output_size {
                    return Err(MsiError::WimDecompressionError {
                        algorithm: "XPRESS Huffman".to_string(),
                        reason: format!(
                            "Invalid LZ77 match (offset={offset}, length={length}, pos={}, target={output_size})",
                            out.len()
                        ),
                    });
                }
                let start = out.len().saturating_sub(offset);
                for i in 0..length {
                    let b = out
                        .get(start.saturating_add(i))
                        .copied()
                        .unwrap_or_default();
                    out.push(b);
                }
            }
        }

        // Consume optional symbol 256 EOF marker when finishing a 64 KiB block with more output remaining
        in_pos = reader.in_pos;
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper token for synthesizing valid `[MS-XCA]` XPRESS Huffman test bitstreams.
    enum HuffToken {
        /// Literal byte `0..=255`.
        Lit(u8),
        /// `LZ77` match `(offset >= 1, length >= 3)`.
        Match {
            /// Backward match distance (`>= 1`).
            offset: usize,
            /// Match byte count (`>= 3`).
            length: usize,
            /// Force 32-bit `extra2 == 0` encoding when `length >= 18`.
            force_u32_len: bool,
        },
    }

    /// Test bitstream writer matching `[MS-XCA]` Section 2.1.4.3 16-bit word-slotted interleaving.
    struct TestBitWriter {
        /// Output byte buffer beginning with the 256-byte prefix table.
        out: Vec<u8>,
        /// Byte offset of the currently filling 16-bit LE word slot.
        active_slot: usize,
        /// Byte offset of the pre-reserved next 16-bit LE word slot.
        next_slot: usize,
        /// Accumulator for the active 16-bit word.
        word_acc: u16,
        /// Remaining bit capacity (`1..=16`) in `word_acc`.
        bits_free: u32,
    }

    impl TestBitWriter {
        /// Creates a new [`TestBitWriter`] seeded with `packed_table` and initial `w0`/`w1` 16-bit slots.
        fn new(packed_table: &[u8; 256]) -> Self {
            let mut out = packed_table.to_vec();
            let active_slot = out.len();
            out.extend_from_slice(&[0, 0]);
            let next_slot = out.len();
            out.extend_from_slice(&[0, 0]);
            Self {
                out,
                active_slot,
                next_slot,
                word_acc: 0,
                bits_free: 16,
            }
        }

        /// Appends the `nbits` MSB-first bits of `val` into the slotted 16-bit bitstream.
        fn push_bits(&mut self, val: usize, nbits: u32) {
            for shift in (0..nbits).rev() {
                if self.bits_free == 16 && self.active_slot >= 258 {
                    self.next_slot = self.out.len();
                    self.out.extend_from_slice(&[0, 0]);
                }
                let bit = u16::try_from((val >> shift) & 1).unwrap_or(0);
                self.word_acc = (self.word_acc << 1) | bit;
                self.bits_free = self.bits_free.saturating_sub(1);
                if self.bits_free == 0 {
                    crate::error::slice_copy(
                        self.out.as_mut(),
                        self.active_slot..self.active_slot.saturating_add(2),
                        &self.word_acc.to_le_bytes(),
                    );
                    self.active_slot = self.next_slot;
                    self.word_acc = 0;
                    self.bits_free = 16;
                }
            }
        }

        /// Flushes any partial 16-bit word into `active_slot` and returns the encoded buffer.
        fn finish(mut self) -> Vec<u8> {
            if self.bits_free < 16 {
                self.word_acc <<= self.bits_free;
                {
                    let src_v = self.word_acc.to_le_bytes().to_vec();
                    crate::error::slice_copy(
                        self.out.as_mut(),
                        self.active_slot..self.active_slot.saturating_add(2),
                        &src_v,
                    );
                }
            }
            self.out
        }
    }

    /// Builds a uniform power-of-two symbol table (`Kraft == 32768`) covering all symbols in `tokens`.
    fn build_uniform_test_table(tokens: &[HuffToken]) -> (Vec<usize>, u8, [u8; 256]) {
        let mut sym_set = std::collections::BTreeSet::new();
        for tok in tokens {
            let sym = match *tok {
                HuffToken::Lit(b) => usize::from(b),
                HuffToken::Match { offset, length, .. } => {
                    let off_bits = (usize::BITS as usize)
                        .saturating_sub(1)
                        .saturating_sub(offset.leading_zeros() as usize);
                    (off_bits << 4)
                        .saturating_add(256)
                        .saturating_add(length.saturating_sub(3).min(15))
                }
            };
            sym_set.insert(sym);
        }
        let target_count = sym_set.len().max(2).next_power_of_two();
        let mut pad_sym = 0usize;
        while sym_set.len() < target_count {
            sym_set.insert(pad_sym);
            pad_sym = pad_sym.saturating_add(1);
        }
        let unique_syms: Vec<usize> = sym_set.into_iter().collect();
        let bit_len = u8::try_from(target_count.trailing_zeros()).unwrap_or(1);
        let mut lengths = [0u8; XPRESS_HUFF_SYMBOLS];
        for &sym in &unique_syms {
            crate::error::slice_set(lengths.as_mut(), sym, bit_len);
        }
        let mut packed_table = [0u8; 256];
        for i in 0..256 {
            crate::error::slice_set(
                packed_table.as_mut(),
                i,
                (lengths
                    .get(i.saturating_mul(2))
                    .copied()
                    .unwrap_or_default()
                    & 0x0F)
                    | (lengths
                        .get(i.saturating_mul(2).saturating_add(1))
                        .copied()
                        .unwrap_or_default()
                        << 4),
            );
        }
        (unique_syms, bit_len, packed_table)
    }

    /// Encodes a sequence of [`HuffToken`] items into a spec-compliant `[MS-XCA]` XPRESS Huffman block.
    fn encode_xpress_huffman_block(tokens: &[HuffToken]) -> Vec<u8> {
        let (unique_syms, bit_len, packed_table) = build_uniform_test_table(tokens);
        let mut writer = TestBitWriter::new(&packed_table);
        for tok in tokens {
            match *tok {
                HuffToken::Lit(b) => {
                    let code = unique_syms.binary_search(&usize::from(b)).unwrap_or(0);
                    writer.push_bits(code, u32::from(bit_len));
                }
                HuffToken::Match {
                    offset,
                    length,
                    force_u32_len,
                } => {
                    let off_bits = (usize::BITS - 1).saturating_sub(offset.leading_zeros());
                    let rem_len = length.saturating_sub(3);
                    let len_hdr = rem_len.min(15);
                    let sym = ((off_bits as usize) << 4)
                        .saturating_add(256)
                        .saturating_add(len_hdr);
                    let code = unique_syms.binary_search(&sym).unwrap_or(0);
                    writer.push_bits(code, u32::from(bit_len));
                    if len_hdr == 15 {
                        if !force_u32_len && rem_len.saturating_sub(15) < 255 {
                            writer
                                .out
                                .push(u8::try_from(rem_len.saturating_sub(15)).unwrap_or(0));
                        } else if !force_u32_len {
                            let rem_u16 = u16::try_from(rem_len).unwrap_or(0);
                            writer.out.push(255);
                            writer.out.extend_from_slice(&rem_u16.to_le_bytes());
                        } else {
                            writer.out.push(255);
                            writer.out.extend_from_slice(&0u16.to_le_bytes());
                            writer.out.extend_from_slice(
                                &u32::try_from(rem_len).unwrap_or(0).to_le_bytes(),
                            );
                        }
                    }
                    if off_bits > 0 {
                        writer.push_bits(offset.saturating_sub(1usize << off_bits), off_bits);
                    }
                }
            }
        }
        writer.finish()
    }

    /// Verifies plain XPRESS literal-only and empty-target chunks.
    #[test]
    fn test_xpress_decompress_literal_and_bounds() -> Result<()> {
        crate::check_eq!(decompress_xpress(&[], 0)?.len(), 0);
        crate::check_eq!(decompress_xpress(&[0, 0, 0, 0], 0)?.len(), 0);

        let mut input = vec![0x00, 0x00, 0x00, 0x00];
        input.extend_from_slice(b"HELLO");
        crate::check_eq!(decompress_xpress(&input, 5)?, b"HELLO");
        // Early stop when output_size < available literals
        crate::check_eq!(decompress_xpress(&input, 3)?, b"HEL");
        Ok(())
    }

    /// Verifies plain XPRESS standard, extended (`u8`), max (`u16`), and output-clamped matches.
    #[test]
    fn test_xpress_decompress_matches() -> Result<()> {
        let mut input = vec![0x20, 0x00, 0x00, 0x00];
        input.extend_from_slice(b"HELLO");
        input.extend_from_slice(&32u16.to_le_bytes());
        crate::check_eq!(decompress_xpress(&input, 8)?, b"HELLOHEL");

        let mut ext1 = vec![0x02, 0x00, 0x00, 0x00, b'A'];
        ext1.extend_from_slice(&7u16.to_le_bytes());
        ext1.push(5);
        crate::check_eq!(decompress_xpress(&ext1, 16)?, b"AAAAAAAAAAAAAAAA");

        let mut ext2 = vec![0x02, 0x00, 0x00, 0x00, b'A'];
        ext2.extend_from_slice(&7u16.to_le_bytes());
        ext2.push(255);
        ext2.extend_from_slice(&10u16.to_le_bytes());
        crate::check_eq!(decompress_xpress(&ext2, 276)?.len(), 276);

        let mut clamped = vec![0x02, 0x00, 0x00, 0x00, b'X'];
        clamped.extend_from_slice(&2u16.to_le_bytes());
        crate::check_eq!(decompress_xpress(&clamped, 3)?, b"XXX");
        Ok(())
    }

    /// Verifies all plain XPRESS corruption and truncation error paths.
    #[test]
    fn test_xpress_errors() {
        assert!(matches!(
            decompress_xpress(&[0x00], 5),
            Err(MsiError::WimDecompressionError { .. })
        ));
        assert!(matches!(
            decompress_xpress(&[0x02, 0x00, 0x00, 0x00, b'A', 0x00], 5),
            Err(MsiError::WimDecompressionError { .. })
        ));
        let mut trunc_len = vec![0x02, 0x00, 0x00, 0x00, b'A'];
        trunc_len.extend_from_slice(&7u16.to_le_bytes());
        assert!(matches!(
            decompress_xpress(&trunc_len, 15),
            Err(MsiError::WimDecompressionError { .. })
        ));

        let mut trunc_ext = trunc_len;
        trunc_ext.push(255);
        trunc_ext.push(0x00);
        assert!(matches!(
            decompress_xpress(&trunc_ext, 300),
            Err(MsiError::WimDecompressionError { .. })
        ));

        let mut bad_off = vec![0x02, 0x00, 0x00, 0x00, b'A'];
        bad_off.extend_from_slice(&(100u16 << 3).to_le_bytes());
        assert!(matches!(
            decompress_xpress(&bad_off, 5),
            Err(MsiError::WimDecompressionError { .. })
        ));

        assert!(matches!(
            decompress_xpress(&[0x00, 0x00, 0x00, 0x00, b'A'], 5),
            Err(MsiError::WimDecompressionError { .. })
        ));
    }

    /// Verifies `[MS-XCA]` XPRESS Huffman decompression across literals, matches, extended lengths, and multi-64KiB blocks.
    #[test]
    fn test_xpress_huffman_vectors_and_multi_block() -> Result<()> {
        crate::check_eq!(decompress_xpress_huffman(&[], 0)?.len(), 0);

        // 1. [MS-XCA] 3.2 alphabet vector "abcdefghijklmnopqrstuvwxyz" + LZ77 repeat match
        let mut tokens = Vec::new();
        for &b in b"abcdefghijklmnopqrstuvwxyz" {
            tokens.push(HuffToken::Lit(b));
        }
        // Repeat offset=26, length=26 (extra1 = 26 - 3 - 15 = 8 < 255)
        tokens.push(HuffToken::Match {
            offset: 26,
            length: 26,
            force_u32_len: false,
        });
        // RLE offset=1 (offset_bits == 0), length=3 (symbol 256!)
        tokens.push(HuffToken::Match {
            offset: 1,
            length: 3,
            force_u32_len: false,
        });
        let encoded = encode_xpress_huffman_block(&tokens);
        let decoded = decompress_xpress_huffman(&encoded, 55)?;
        crate::check_eq!(
            decoded,
            b"abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzzzz"
        );

        // 2. 16-bit extended match length (>= 273) and 32-bit extended match length (`extra2 == 0`)
        let big_tokens = [
            HuffToken::Lit(b'Q'),
            HuffToken::Match {
                offset: 1,
                length: 300,
                force_u32_len: false,
            },
            HuffToken::Match {
                offset: 5,
                length: 40,
                force_u32_len: true,
            },
        ];
        let big_enc = encode_xpress_huffman_block(&big_tokens);
        let big_dec = decompress_xpress_huffman(&big_enc, 341)?;
        crate::check_eq!(big_dec, vec![b'Q'; 341]);

        // 3. Multi-block (> 65,536 bytes): two concatenated 64 KiB + tail blocks
        let blk1 = encode_xpress_huffman_block(&[
            HuffToken::Lit(b'M'),
            HuffToken::Match {
                offset: 1,
                length: 65_535,
                force_u32_len: false,
            },
        ]);
        let blk2 = encode_xpress_huffman_block(&[HuffToken::Lit(b'Z'), HuffToken::Lit(b'!')]);
        let mut multi = blk1;
        multi.extend_from_slice(&blk2);
        let multi_dec = decompress_xpress_huffman(&multi, 65_538)?;
        crate::check_eq!(multi_dec.len(), 65_538);
        crate::check_eq!(multi_dec.get(65_535..).unwrap_or_default(), b"MZ!");
        Ok(())
    }

    /// Verifies all XPRESS Huffman error paths (truncated headers, bad Kraft sum, truncated bitstream/lengths, invalid offsets).
    #[test]
    fn test_xpress_huffman_error_branches() {
        // Truncated 256-byte table
        assert!(decompress_xpress_huffman(&[0u8; 100], 4).is_err());
        // Invalid Kraft sum (all zero lengths)
        assert!(decompress_xpress_huffman(&[0u8; 260], 4).is_err());

        // Valid 2-symbol table (sym 271 = match off_bits=0, len_hdr=15; sym 287 = match off_bits=1, len_hdr=15)
        let mut valid_tbl = [0u8; 256];
        // sym 271 is index 135 high nibble = 1; sym 287 is index 143 high nibble = 1 -> Kraft = 16384 + 16384 = 32768!
        valid_tbl[135] = 1 << 4;
        valid_tbl[143] = 1 << 4;

        // Truncated initial 4-byte bitstream after 256-byte table
        let mut short_hdr = valid_tbl.to_vec();
        short_hdr.extend_from_slice(&[0, 0]);
        assert!(decompress_xpress_huffman(&short_hdr, 10).is_err());

        // Truncated raw u8 extended length (`in_pos == input.len()`)
        let mut trunc_u8 = valid_tbl.to_vec();
        trunc_u8.extend_from_slice(&[0, 0, 0, 0]); // bit 0 => sym 271 (len_hdr = 15), no extra1 byte!
        assert!(decompress_xpress_huffman(&trunc_u8, 20).is_err());

        // Truncated raw u16 extended length (`extra1 == 255`, only 1 byte follows)
        let mut trunc_u16 = trunc_u8.clone();
        trunc_u16.push(255);
        trunc_u16.push(0);
        assert!(decompress_xpress_huffman(&trunc_u16, 300).is_err());

        // Invalid 16-bit extended length (`0 < extra2 < 15`)
        let mut bad_u16 = trunc_u8.clone();
        bad_u16.extend_from_slice(&[255, 5, 0]);
        assert!(decompress_xpress_huffman(&bad_u16, 300).is_err());

        // Truncated raw u32 extended length (`extra2 == 0`, only 2 bytes follow)
        let mut trunc_u32 = trunc_u8.clone();
        trunc_u32.extend_from_slice(&[255, 0, 0, 1, 2]);
        assert!(decompress_xpress_huffman(&trunc_u32, 300).is_err());

        // Invalid 32-bit extended length (`extra3 < 15`)
        let mut bad_u32 = trunc_u8;
        bad_u32.extend_from_slice(&[255, 0, 0, 10, 0, 0, 0]);
        assert!(decompress_xpress_huffman(&bad_u32, 300).is_err());

        // Match offset > out.len() and match overrun > output_size
        let bad_off_enc = encode_xpress_huffman_block(&[HuffToken::Match {
            offset: 2,
            length: 3,
            force_u32_len: false,
        }]);
        assert!(decompress_xpress_huffman(&bad_off_enc, 3).is_err());

        let overrun_enc = encode_xpress_huffman_block(&[
            HuffToken::Lit(b'A'),
            HuffToken::Match {
                offset: 1,
                length: 5,
                force_u32_len: false,
            },
        ]);
        assert!(decompress_xpress_huffman(&overrun_enc, 3).is_err());

        // Exhausted bitstream (`count > valid_bits`): 34 literal symbols with 1-bit codes but only 4 bytes (32 bits) in stream!
        let mut bit_exhaust = [0u8; 260];
        bit_exhaust[0] = 0x11; // sym 0 len=1, sym 1 len=1
        assert!(decompress_xpress_huffman(&bit_exhaust, 34).is_err());
    }
}
