//! Microsoft LZX block compression and MSB-first 16-bit word-aligned bitstream writer.

use super::huffman::{compute_huffman_lengths, HuffmanTree};
use super::{
    e8_translate_with_size, num_position_slots, slot_base_offset, slot_extra_bits, LzxState,
    E8_DEFAULT_FILE_SIZE, LZX_HASH_SIZE, LZX_MAX_MATCH, LZX_MIN_MATCH, LZX_NUM_SECONDARY_LENGTHS,
    LZX_PRE_TREE_NUM_SYMBOLS,
};
use crate::cab::folder::CompressionType;
use crate::error::{CodecDirection, MsiError, Result};

/// Intermediate LZ token representing either a literal byte or an LZ backward match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LzToken {
    /// Literal uncompressed byte.
    Literal(u8),
    /// Backward match `(offset, length)`.
    Match {
        /// Lookback match offset (`1..=window_size`).
        offset: usize,
        /// Match length (`2..=257`).
        length: usize,
    },
}

/// Pre-tree run-length / mod-17 delta command used when serializing LZX Huffman length tables.
#[derive(Debug, Clone, Copy)]
enum PreTreeOp {
    /// Direct mod-17 delta symbol (`0..=16`).
    Delta(u8),
    /// Short zero run (`4..=19` zeros, symbol `17`).
    ZeroShort(u8),
    /// Long zero run (`20..=51` zeros, symbol `18`).
    ZeroLong(u8),
}

/// MSB-first 16-bit little-endian word-aligned bitstream writer for Microsoft LZX (`[MS-PATCH]`).
#[derive(Debug, Default)]
pub struct LzxBitWriter {
    /// Output buffer of emitted little-endian 16-bit words.
    bytes: Vec<u8>,
    /// Left-justified 64-bit bit accumulator.
    bit_buffer: u64,
    /// Number of valid bits currently queued in `bit_buffer` (`0..=15`).
    bits_count: u8,
}

impl LzxBitWriter {
    /// Creates a new [`LzxBitWriter`].
    ///
    /// # Returns
    ///
    /// Empty [`LzxBitWriter`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes `n` low-order bits (`0..=24`) of `val` MSB-first into the 16-bit LE word stream.
    ///
    /// # Arguments
    ///
    /// * `val` - Unsigned integer containing the `n` low-order bits to emit.
    /// * `n` - Number of bits to write (`0..=24`).
    pub fn write_bits(&mut self, val: u32, n: u8) {
        if n == 0 {
            return;
        }
        let mask = (1_u64 << n).saturating_sub(1);
        let shift = 64_u8.saturating_sub(self.bits_count.saturating_add(n));
        self.bit_buffer |= (u64::from(val) & mask) << shift;
        self.bits_count = self.bits_count.saturating_add(n);

        while self.bits_count >= 16 {
            let word = u16::try_from(self.bit_buffer >> 48).unwrap_or(0);
            self.bytes.extend_from_slice(&word.to_le_bytes());
            self.bit_buffer <<= 16;
            self.bits_count = self.bits_count.saturating_sub(16);
        }
    }

    /// Writes a canonical Huffman code word MSB-first into the bitstream.
    ///
    /// # Arguments
    ///
    /// * `val` - Canonical Huffman code word.
    /// * `n` - Bit length of the Huffman code word.
    pub fn write_bits_msb(&mut self, val: u16, n: u8) {
        self.write_bits(u32::from(val), n);
    }

    /// Flushes any remaining `1..=15` bits (zero-padded in low bits) to the next 16-bit word boundary.
    pub fn align_to_16(&mut self) {
        if self.bits_count > 0 {
            let word = u16::try_from(self.bit_buffer >> 48).unwrap_or(0);
            self.bytes.extend_from_slice(&word.to_le_bytes());
            self.bit_buffer = 0;
            self.bits_count = 0;
        }
    }

    /// Appends raw byte-aligned payload bytes (used for Type 3 uncompressed blocks).
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw byte slice to append after `align_to_16`.
    pub fn write_raw_bytes(&mut self, raw: &[u8]) {
        self.align_to_16();
        self.bytes.extend_from_slice(raw);
    }

    /// Consumes the writer and returns the output bytes aligned to 16 bits.
    ///
    /// # Returns
    ///
    /// Byte vector containing the 16-bit aligned bitstream output.
    #[must_use]
    pub fn into_bytes(mut self) -> Vec<u8> {
        self.align_to_16();
        self.bytes
    }
}

/// Emits the per-folder 33-bit E8 header on the first compressed block of a folder.
#[allow(
    clippy::cast_sign_loss,
    reason = "Positive E8_DEFAULT_FILE_SIZE i32 bit pattern serialized as two 16-bit words"
)]
fn ensure_folder_header_written(state: &mut LzxState, bit_writer: &mut LzxBitWriter) {
    if !state.header_written {
        state.intel_filesize = E8_DEFAULT_FILE_SIZE;
        let size_u32 = state.intel_filesize as u32;
        bit_writer.write_bits(1, 1);
        bit_writer.write_bits(size_u32 >> 16, 16);
        bit_writer.write_bits(size_u32 & 0xFFFF, 16);
        state.header_written = true;
    }
}

/// Compresses a block of data into an LZX uncompressed block (Block Type 3).
pub(super) fn compress_uncompressed_block_inner(
    state: &mut LzxState,
    input: &[u8],
) -> Result<Vec<u8>> {
    if input.len() > 32_768 {
        return Err(MsiError::CabinetCodec {
            codec: CompressionType::Lzx {
                window_bits: state.window_bits,
            },
            direction: CodecDirection::Compress,
            reason: "block length exceeds 32KB".to_string(),
        });
    }

    let mut bit_writer = LzxBitWriter::new();
    ensure_folder_header_written(state, &mut bit_writer);

    let mut transformed = input.to_vec();
    if state.intel_filesize != 0 && state.frames_processed < 32_768 && transformed.len() > 10 {
        e8_translate_with_size(
            &mut transformed,
            state.total_uncompressed_bytes,
            state.intel_filesize,
            false,
        );
    }

    let len = u32::try_from(transformed.len()).unwrap_or(0);
    bit_writer.write_bits(0b011, 3);
    bit_writer.write_bits(len, 24);
    bit_writer.align_to_16();

    bit_writer.write_raw_bytes(&state.r0.to_le_bytes());
    bit_writer.write_raw_bytes(&state.r1.to_le_bytes());
    bit_writer.write_raw_bytes(&state.r2.to_le_bytes());
    bit_writer.write_raw_bytes(&transformed);
    if transformed.len() % 2 != 0 {
        bit_writer.write_raw_bytes(&[0]);
    }

    for &b in &transformed {
        crate::error::slice_set(state.window.as_mut(), state.window_pos, b);
        state.window_pos = state
            .window_pos
            .saturating_add(1)
            .checked_rem(state.window_size)
            .unwrap_or(0);
    }
    state.total_uncompressed_bytes = state
        .total_uncompressed_bytes
        .saturating_add(transformed.len());
    state.frames_processed = state.frames_processed.saturating_add(1);

    Ok(bit_writer.into_bytes())
}

/// Compresses a block of data into an LZX Block Type 1 (Verbatim) block.
pub(super) fn compress_verbatim_block_inner(state: &mut LzxState, input: &[u8]) -> Result<Vec<u8>> {
    if input.len() > 32_768 {
        return Err(MsiError::CabinetCodec {
            codec: CompressionType::Lzx {
                window_bits: state.window_bits,
            },
            direction: CodecDirection::Compress,
            reason: "block length exceeds 32KB".to_string(),
        });
    }

    let mut bit_writer = LzxBitWriter::new();
    ensure_folder_header_written(state, &mut bit_writer);

    let mut transformed = input.to_vec();
    if state.intel_filesize != 0 && state.frames_processed < 32_768 && transformed.len() > 10 {
        e8_translate_with_size(
            &mut transformed,
            state.total_uncompressed_bytes,
            state.intel_filesize,
            false,
        );
    }

    let tokens = parse_lz_tokens(state, &transformed);
    let slots = num_position_slots(state.window_bits);
    let (main_lengths, sec_lengths) = compute_token_tree_lengths(state, &tokens, slots);
    let main_tree = HuffmanTree::from_lengths(&main_lengths)?;
    let sec_tree = HuffmanTree::from_lengths(&sec_lengths)?;
    let main_codes = main_tree.canonical_codes();
    let sec_codes = sec_tree.canonical_codes();

    let len = u32::try_from(transformed.len()).unwrap_or(0);
    bit_writer.write_bits(0b001, 3);
    bit_writer.write_bits(len, 24);

    write_single_tree_deltas(
        &mut bit_writer,
        main_lengths.get(..256).unwrap_or_default(),
        state.main_tree_lengths.get(..256).unwrap_or_default(),
    )?;
    write_single_tree_deltas(
        &mut bit_writer,
        main_lengths.get(256..).unwrap_or_default(),
        state.main_tree_lengths.get(256..).unwrap_or_default(),
    )?;
    write_single_tree_deltas(&mut bit_writer, &sec_lengths, &state.secondary_tree_lengths)?;

    write_lz_tokens(
        state,
        &mut bit_writer,
        &tokens,
        slots,
        &main_codes,
        &sec_codes,
    );

    let output = bit_writer.into_bytes();

    state.main_tree_lengths = main_lengths;
    state.secondary_tree_lengths = sec_lengths;

    for &b in &transformed {
        crate::error::slice_set(state.window.as_mut(), state.window_pos, b);
        state.window_pos = state
            .window_pos
            .saturating_add(1)
            .checked_rem(state.window_size)
            .unwrap_or(0);
    }
    state.total_uncompressed_bytes = state
        .total_uncompressed_bytes
        .saturating_add(transformed.len());
    state.frames_processed = state.frames_processed.saturating_add(1);

    Ok(output)
}

/// Computes the 3-byte rolling hash index at `pos` inside `buf`.
fn lzx_hash3(buf: &[u8], pos: usize) -> usize {
    let b0 = usize::from(buf.get(pos).copied().unwrap_or_default());
    let b1 = usize::from(buf.get(pos.saturating_add(1)).copied().unwrap_or_default());
    let b2 = usize::from(buf.get(pos.saturating_add(2)).copied().unwrap_or_default());
    ((b0 << 5) ^ (b1 << 2) ^ b2) & (LZX_HASH_SIZE - 1)
}

/// Parses input bytes into LZ literal and match tokens using repeat offsets and hash chains.
fn parse_lz_tokens(state: &LzxState, transformed: &[u8]) -> Vec<LzToken> {
    let mut tokens: Vec<LzToken> = Vec::new();
    let mut pos = 0;
    let mut tok_r0 = state.r0;
    let mut tok_r1 = state.r1;
    let mut tok_r2 = state.r2;

    let mut head = vec![usize::MAX; LZX_HASH_SIZE];
    let mut chain_prev = vec![usize::MAX; transformed.len()];

    while pos < transformed.len() {
        let (mut best_len, mut best_offset) =
            find_repeat_match(state, transformed, pos, [tok_r0, tok_r1, tok_r2]);

        if pos.saturating_add(2) < transformed.len() {
            let h = lzx_hash3(transformed, pos);
            let mut cand = head.get(h).copied().unwrap_or_default();
            crate::error::slice_set(head.as_mut(), h, pos);
            crate::error::slice_set(chain_prev.as_mut(), pos, cand);

            let mut steps = 0_usize;
            while cand != usize::MAX && steps < 64 {
                let mut match_len = 0;
                while pos.saturating_add(match_len) < transformed.len()
                    && match_len < LZX_MAX_MATCH
                    && transformed
                        .get(pos.saturating_add(match_len))
                        .copied()
                        .unwrap_or_default()
                        == transformed
                            .get(cand.saturating_add(match_len))
                            .copied()
                            .unwrap_or_default()
                {
                    match_len = match_len.saturating_add(1);
                }
                if match_len >= LZX_MIN_MATCH && match_len > best_len {
                    best_len = match_len;
                    best_offset = pos.saturating_sub(cand);
                    if match_len >= 128 {
                        break;
                    }
                }
                cand = chain_prev.get(cand).copied().unwrap_or_default();
                steps = steps.saturating_add(1);
            }
        }

        if best_len >= LZX_MIN_MATCH {
            tokens.push(LzToken::Match {
                offset: best_offset,
                length: best_len,
            });
            for i in pos.saturating_add(1)..pos.saturating_add(best_len) {
                if i.saturating_add(2) < transformed.len() {
                    let h = lzx_hash3(transformed, i);
                    crate::error::slice_set(
                        chain_prev.as_mut(),
                        i,
                        head.get(h).copied().unwrap_or_default(),
                    );
                    crate::error::slice_set(head.as_mut(), h, i);
                }
            }
            pos = pos.saturating_add(best_len);

            let best_off_u32 = u32::try_from(best_offset).unwrap_or(0);
            if best_off_u32 == tok_r1 {
                std::mem::swap(&mut tok_r1, &mut tok_r0);
            } else if best_off_u32 == tok_r2 {
                std::mem::swap(&mut tok_r2, &mut tok_r0);
            } else if best_off_u32 != tok_r0 {
                tok_r2 = tok_r1;
                tok_r1 = tok_r0;
                tok_r0 = best_off_u32;
            }
        } else {
            tokens.push(LzToken::Literal(
                transformed.get(pos).copied().unwrap_or_default(),
            ));
            pos = pos.saturating_add(1);
        }
    }
    tokens
}

/// Checks `R0`, `R1`, `R2` repeat offsets for a valid match within available history at `pos`.
fn find_repeat_match(
    state: &LzxState,
    transformed: &[u8],
    pos: usize,
    reps: [u32; 3],
) -> (usize, usize) {
    let available_history = state
        .total_uncompressed_bytes
        .saturating_add(pos)
        .min(state.window_size);
    let mut best_len = 0;
    let mut best_offset = 0;
    for cand_offset in reps {
        let off = usize::try_from(cand_offset).unwrap_or(0);
        if off <= available_history {
            let mut match_len = 0;
            while pos.saturating_add(match_len) < transformed.len() && match_len < LZX_MAX_MATCH {
                let target_byte = transformed
                    .get(pos.saturating_add(match_len))
                    .copied()
                    .unwrap_or_default();
                let src_byte = if pos.saturating_add(match_len) >= off {
                    transformed
                        .get(pos.saturating_add(match_len).saturating_sub(off))
                        .copied()
                        .unwrap_or_default()
                } else {
                    let win_idx = state
                        .window_pos
                        .saturating_add(state.window_size)
                        .saturating_add(pos)
                        .saturating_add(match_len)
                        .saturating_sub(off)
                        .checked_rem(state.window_size)
                        .unwrap_or(0);
                    state.window.get(win_idx).copied().unwrap_or_default()
                };
                if target_byte == src_byte {
                    match_len = match_len.saturating_add(1);
                } else {
                    break;
                }
            }
            if match_len >= LZX_MIN_MATCH && match_len > best_len {
                best_len = match_len;
                best_offset = off;
            }
        }
    }
    (best_len, best_offset)
}

/// Computes Huffman symbol code lengths for the main and secondary length alphabets.
fn compute_token_tree_lengths(
    state: &LzxState,
    tokens: &[LzToken],
    slots: usize,
) -> (Vec<u8>, Vec<u8>) {
    let main_alphabet_size = slots.saturating_mul(8).saturating_add(256);
    let mut main_freqs = vec![0u32; main_alphabet_size];
    let mut sec_freqs = vec![0u32; LZX_NUM_SECONDARY_LENGTHS];

    let mut sim_r0 = state.r0;
    let mut sim_r1 = state.r1;
    let mut sim_r2 = state.r2;

    for tok in tokens {
        match tok {
            LzToken::Literal(b) => {
                let idx_v = usize::from(*b);
                let next_v = main_freqs
                    .get(idx_v)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                crate::error::slice_set(main_freqs.as_mut(), idx_v, next_v);
            }
            LzToken::Match { offset, length } => {
                let off_u32 = u32::try_from(*offset).unwrap_or(0);
                let slot = if off_u32 == sim_r0 {
                    0
                } else if off_u32 == sim_r1 {
                    1
                } else if off_u32 == sim_r2 {
                    2
                } else {
                    let raw = off_u32.saturating_add(2);
                    ((4..slots)
                        .take_while(|&cand| slot_base_offset(cand) <= raw)
                        .count())
                    .saturating_add(3)
                };
                let len_hdr = length.saturating_sub(2).min(7);
                let sym = slot
                    .saturating_mul(8)
                    .saturating_add(256)
                    .saturating_add(len_hdr);
                let next_main = main_freqs
                    .get(sym)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                crate::error::slice_set(main_freqs.as_mut(), sym, next_main);

                if *length >= 9 {
                    let sec_sym = length.saturating_sub(9).min(LZX_NUM_SECONDARY_LENGTHS - 1);
                    let next_sec = sec_freqs
                        .get(sec_sym)
                        .copied()
                        .unwrap_or_default()
                        .saturating_add(1);
                    crate::error::slice_set(sec_freqs.as_mut(), sec_sym, next_sec);
                }

                if slot == 1 {
                    std::mem::swap(&mut sim_r1, &mut sim_r0);
                } else if slot == 2 {
                    std::mem::swap(&mut sim_r2, &mut sim_r0);
                } else if slot >= 3 {
                    sim_r2 = sim_r1;
                    sim_r1 = sim_r0;
                    sim_r0 = off_u32;
                }
            }
        }
    }

    (
        compute_huffman_lengths(&main_freqs, 16),
        compute_huffman_lengths(&sec_freqs, 16),
    )
}

/// Encodes a single tree-length slice using a 20-symbol 4-bit LZX pre-tree with zero RLE (`17`, `18`).
fn write_single_tree_deltas(
    bit_writer: &mut LzxBitWriter,
    curr_lengths: &[u8],
    prev_lengths: &[u8],
) -> Result<()> {
    let mut ops: Vec<PreTreeOp> = Vec::new();
    let mut pre_freqs = [0u32; LZX_PRE_TREE_NUM_SYMBOLS];

    let mut i = 0;
    while i < curr_lengths.len() {
        let cur = curr_lengths.get(i).copied().unwrap_or_default();
        if cur == 0 {
            let mut run = 1usize;
            while i.saturating_add(run) < curr_lengths.len()
                && run < 51
                && curr_lengths
                    .get(i.saturating_add(run))
                    .copied()
                    .unwrap_or(1)
                    == 0
            {
                run = run.saturating_add(1);
            }
            if run >= 20 {
                let extra = u8::try_from(run.saturating_sub(20)).unwrap_or(0);
                ops.push(PreTreeOp::ZeroLong(extra));
                pre_freqs[18] = pre_freqs[18].saturating_add(1);
                i = i.saturating_add(run);
                continue;
            } else if run >= 4 {
                let extra = u8::try_from(run.saturating_sub(4)).unwrap_or(0);
                ops.push(PreTreeOp::ZeroShort(extra));
                pre_freqs[17] = pre_freqs[17].saturating_add(1);
                i = i.saturating_add(run);
                continue;
            }
        }

        let prev = prev_lengths.get(i).copied().unwrap_or_default();
        let delta = prev.saturating_add(17).saturating_sub(cur) % 17;
        ops.push(PreTreeOp::Delta(delta));
        let idx_v = usize::from(delta);
        let next_v = pre_freqs
            .get(idx_v)
            .copied()
            .unwrap_or_default()
            .saturating_add(1);
        crate::error::slice_set(pre_freqs.as_mut(), idx_v, next_v);
        i = i.saturating_add(1);
    }

    let pretree_lens = compute_huffman_lengths(&pre_freqs, 15);
    let pre_tree = HuffmanTree::from_lengths(&pretree_lens)?;
    let pre_codes = pre_tree.canonical_codes();

    for &pl in &pretree_lens {
        bit_writer.write_bits(u32::from(pl), 4);
    }

    for op in ops {
        match op {
            PreTreeOp::Delta(d) => {
                let (c, l) = pre_codes.get(usize::from(d)).copied().unwrap_or_default();
                bit_writer.write_bits_msb(c, l);
            }
            PreTreeOp::ZeroShort(extra) => {
                let (c, l) = pre_codes.get(17).copied().unwrap_or_default();
                bit_writer.write_bits_msb(c, l);
                bit_writer.write_bits(u32::from(extra), 4);
            }
            PreTreeOp::ZeroLong(extra) => {
                let (c, l) = pre_codes.get(18).copied().unwrap_or_default();
                bit_writer.write_bits_msb(c, l);
                bit_writer.write_bits(u32::from(extra), 5);
            }
        }
    }

    Ok(())
}

/// Emits Huffman-encoded literal and match tokens to the bitstream and updates `R0`, `R1`, `R2`.
fn write_lz_tokens(
    state: &mut LzxState,
    bit_writer: &mut LzxBitWriter,
    tokens: &[LzToken],
    slots: usize,
    main_codes: &[(u16, u8)],
    sec_codes: &[(u16, u8)],
) {
    for tok in tokens {
        match tok {
            LzToken::Literal(b) => {
                let (c, l) = main_codes.get(usize::from(*b)).copied().unwrap_or_default();
                bit_writer.write_bits_msb(c, l);
            }
            LzToken::Match { offset, length } => {
                let off_u32 = u32::try_from(*offset).unwrap_or(0);
                let (slot, is_rep) = if off_u32 == state.r0 {
                    (0, true)
                } else if off_u32 == state.r1 {
                    (1, true)
                } else if off_u32 == state.r2 {
                    (2, true)
                } else {
                    let raw = off_u32.saturating_add(2);
                    let s = ((4..slots)
                        .take_while(|&cand| slot_base_offset(cand) <= raw)
                        .count())
                    .saturating_add(3);
                    (s, false)
                };
                let len_hdr = length.saturating_sub(2).min(7);
                let sym = slot
                    .saturating_mul(8)
                    .saturating_add(256)
                    .saturating_add(len_hdr);
                let (c, l) = main_codes.get(sym).copied().unwrap_or_default();
                bit_writer.write_bits_msb(c, l);

                if *length >= 9 {
                    let sec_sym = length.saturating_sub(9).min(LZX_NUM_SECONDARY_LENGTHS - 1);
                    let (sc, sl) = sec_codes.get(sec_sym).copied().unwrap_or_default();
                    bit_writer.write_bits_msb(sc, sl);
                }

                if !is_rep {
                    let extra_bits = slot_extra_bits(slot);
                    if extra_bits > 0 {
                        let base = slot_base_offset(slot);
                        let raw = off_u32.saturating_add(2);
                        let extra = raw.saturating_sub(base);
                        bit_writer.write_bits(extra, extra_bits);
                    }
                }

                if slot == 1 {
                    std::mem::swap(&mut state.r1, &mut state.r0);
                } else if slot == 2 {
                    std::mem::swap(&mut state.r2, &mut state.r0);
                } else if slot >= 3 {
                    state.r2 = state.r1;
                    state.r1 = state.r0;
                    state.r0 = off_u32;
                }
            }
        }
    }
}

/// Compresses a block of data, automatically selecting between Verbatim (Type 1) and Uncompressed (Type 3).
pub(super) fn compress_block_inner(state: &mut LzxState, input: &[u8]) -> Result<Vec<u8>> {
    let mut test_state = state.clone();
    if let Ok(comp_v) = compress_verbatim_block_inner(&mut test_state, input) {
        if comp_v.len() < input.len().saturating_add(10) {
            *state = test_state;
            return Ok(comp_v);
        }
    }
    compress_uncompressed_block_inner(state, input)
}
