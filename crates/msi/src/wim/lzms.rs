//! LZMS Decompression and Compression Engine (`[MS-XCA]` Section 2.3).
//!
//! Implements the solid `.esd` / `.wim` LZMS algorithm combining:
//! - Forward carryless 32-bit range coding with 64-bit sliding popcount probability contexts.
//! - Backward 16-bit little-endian bitstream carrying adaptive canonical Huffman symbols and extra bits.
//! - `LZ77` dictionary matches with a 3-entry `LRU` repeat-offset queue.
//! - Second-order power-of-two stride (`span = 2^power`) delta matches with a 3-entry `LRU` queue.
//! - Post-decompression Intel `x86` `0xE8` relative `CALL` target translation.

use crate::cab::lzx::e8_translate;
use crate::error::{MsiError, Result};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Maximum allowed LZMS sliding dictionary window size (256 MiB).
pub const LZMS_MAX_WINDOW_SIZE: usize = 256 * 1024 * 1024;

/// Maximum canonical Huffman code bit length (`12` bits => `4,096`-entry fast lookup table).
const LZMS_MAX_HUFF_BITS: usize = 12;

/// Fast canonical Huffman lookup table size (`1 << 12`).
const LZMS_HUFF_TABLE_SIZE: usize = 1 << LZMS_MAX_HUFF_BITS;

/// Subbotin carryless range coder upper normalization threshold (`1 << 24`).
const RANGE_TOP: u32 = 1 << 24;

/// Subbotin carryless range coder lower clamping threshold (`1 << 15`).
const RANGE_BOT: u32 = 1 << 15;

/// Number of slot symbols in the `LZ77` offset, delta offset, and match length alphabets.
const SLOT_ALPHABET_SIZE: usize = 32;

/// Adaptive binary probability estimator backed by a 64-bit sliding bit-history register (`[MS-XCA]` 2.3.5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LzmsProbEntry {
    /// Last 64 observed bits (`0` bits increase zero-bit probability; `1` bits decrease it).
    history: u64,
}

impl Default for LzmsProbEntry {
    /// Initializes a balanced `50%` (`32 / 64`) alternating bit-history state.
    fn default() -> Self {
        Self {
            history: 0x5555_5555_5555_5555,
        }
    }
}

impl LzmsProbEntry {
    /// Computes the current zero-bit probability scaled to `1..=63` (out of `64`).
    ///
    /// # Returns
    ///
    /// Clamped zero-bit count in `[1, 63]`.
    #[must_use]
    pub const fn zero_prob(self) -> u32 {
        let zeros = self.history.count_zeros();
        if zeros < 1 {
            1
        } else if zeros > 63 {
            63
        } else {
            zeros
        }
    }

    /// Shifts a newly decoded or encoded bit (`0` or `1`) into the 64-bit history register.
    ///
    /// # Arguments
    ///
    /// * `bit` - Observed binary symbol (`0` or `1`).
    pub fn record(&mut self, bit: u8) {
        self.history = (self.history << 1) | u64::from(bit & 1);
    }
}

/// Forward carryless 32-bit range decoder state for LZMS (`[MS-XCA]` Section 2.3.5.1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LzmsRangeCoder {
    /// Current interval lower bound.
    pub low: u32,
    /// Current interval width.
    pub range: u32,
    /// Current 32-bit code value read from the forward byte stream.
    pub code: u32,
    /// Next unread forward byte position in the input slice.
    front_pos: usize,
}

impl LzmsRangeCoder {
    /// Initializes the forward range decoder from the first 4 bytes of `input`.
    ///
    /// # Arguments
    ///
    /// * `input` - Compressed LZMS stream bytes (must contain at least 4 bytes).
    ///
    /// # Returns
    ///
    /// Initialized [`LzmsRangeCoder`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if `input.len() < 4`.
    pub fn new(input: &[u8]) -> Result<Self> {
        if input.len() < 4 {
            return Err(MsiError::WimDecompressionError {
                algorithm: "LZMS Range Coder".to_string(),
                reason: "Truncated stream for range coder initialization".to_string(),
            });
        }

        let code = crate::error::read_u32_be(input, 0);
        Ok(Self {
            low: 0,
            range: 0xFFFF_FFFF,
            code,
            front_pos: 4,
        })
    }

    /// Decodes a single context-modeled bit and renormalizes against `back_limit`.
    ///
    /// # Arguments
    ///
    /// * `prob_entry` - Mutable [`LzmsProbEntry`] updated with the decoded bit.
    /// * `input` - Full compressed LZMS slice.
    /// * `back_limit` - Current backward bitstream cursor (forward reads must not pass `back_limit`).
    ///
    /// # Returns
    ///
    /// Decoded bit (`0` or `1`).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if renormalization crosses `back_limit`.
    fn decode_bit(
        &mut self,
        prob_entry: &mut LzmsProbEntry,
        input: &[u8],
        back_limit: usize,
    ) -> Result<u8> {
        let bound = (self.range >> 6).saturating_mul(prob_entry.zero_prob());
        let diff = self.code.wrapping_sub(self.low);
        let bit = if diff < bound {
            self.range = bound;
            0
        } else {
            self.low = self.low.wrapping_add(bound);
            self.range = self.range.saturating_sub(bound);
            1
        };
        prob_entry.record(bit);

        loop {
            if (self.low ^ self.low.wrapping_add(self.range)) >= RANGE_TOP {
                if self.range >= RANGE_BOT {
                    break;
                }
                self.range = 0u32.wrapping_sub(self.low) & (RANGE_BOT - 1);
            }
            if self.front_pos >= back_limit {
                return Err(MsiError::WimDecompressionError {
                    algorithm: "LZMS".to_string(),
                    reason: "Forward range stream crossed backward Huffman stream".to_string(),
                });
            }
            self.code = (self.code << 8)
                | u32::from(input.get(self.front_pos).copied().unwrap_or_default());
            self.front_pos = self.front_pos.saturating_add(1);
            self.range <<= 8;
            self.low <<= 8;
        }

        Ok(bit)
    }
}

/// Backward 16-bit little-endian bitstream reader for LZMS Huffman and extra bits (`[MS-XCA]` 2.3.5.2).
struct LzmsBackReader {
    /// MSB-aligned shift register holding up to 64 unread bits.
    bits: u64,
    /// Number of valid unread bits in the top of `bits`.
    valid_bits: u32,
    /// Current backward byte boundary in `input` (decrements by 2 per 16-bit LE word).
    back_pos: usize,
}

impl LzmsBackReader {
    /// Initializes the backward reader from the end of `input`, stripping the trailing `1` sentinel bit.
    ///
    /// # Arguments
    ///
    /// * `input` - Compressed LZMS chunk slice.
    /// * `front_pos` - Initial forward range coder offset (`4`).
    ///
    /// # Returns
    ///
    /// Initialized [`LzmsBackReader`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if no sentinel `1` bit is found before `front_pos`.
    fn new(input: &[u8], front_pos: usize) -> Result<Self> {
        let mut back_pos = input.len();
        if back_pos < front_pos.saturating_add(2) {
            return Err(MsiError::WimDecompressionError {
                algorithm: "LZMS".to_string(),
                reason: "Missing backward Huffman stream".to_string(),
            });
        }
        if back_pos.saturating_sub(front_pos) % 2 != 0 {
            back_pos = back_pos.saturating_sub(1);
        }

        while back_pos >= front_pos.saturating_add(2) {
            back_pos = back_pos.saturating_sub(2);
            let word = u16::from_le_bytes([
                input.get(back_pos).copied().unwrap_or_default(),
                input
                    .get(back_pos.saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
            ]);
            if word != 0 {
                let lead = word.leading_zeros();
                let rem_bits = 15_u32.saturating_sub(lead);
                let shifted = if rem_bits == 0 {
                    0u64
                } else {
                    u64::from(word) << 64_u32.saturating_sub(rem_bits)
                };
                let mut reader = Self {
                    bits: shifted,
                    valid_bits: rem_bits,
                    back_pos,
                };
                reader.refill(input, front_pos);
                return Ok(reader);
            }
        }

        Err(MsiError::WimDecompressionError {
            algorithm: "LZMS".to_string(),
            reason: "Backward bitstream contains all zeroes without sentinel bit".to_string(),
        })
    }

    /// Refills a 16-bit little-endian word backward when `valid_bits < 16` and `back_pos >= front_pos + 2`.
    fn refill(&mut self, input: &[u8], front_pos: usize) {
        while self.valid_bits < 16 && self.back_pos >= front_pos.saturating_add(2) {
            self.back_pos = self.back_pos.saturating_sub(2);
            let word = u16::from_le_bytes([
                input.get(self.back_pos).copied().unwrap_or_default(),
                input
                    .get(self.back_pos.saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
            ]);
            self.bits |= u64::from(word) << 48_u32.saturating_sub(self.valid_bits);
            self.valid_bits = self.valid_bits.saturating_add(16);
        }
    }

    /// Peeks the top `LZMS_MAX_HUFF_BITS` (`12`) bits for fast canonical Huffman lookup.
    const fn peek_huff(&self) -> usize {
        (self.bits >> (64 - LZMS_MAX_HUFF_BITS)) as usize
    }

    /// Consumes `count` bits from the top of `self.bits` and refills from `input`.
    fn consume(&mut self, count: u32, input: &[u8], front_pos: usize) -> Result<()> {
        if count > self.valid_bits {
            return Err(MsiError::WimDecompressionError {
                algorithm: "LZMS".to_string(),
                reason: "Backward Huffman bitstream exhausted".to_string(),
            });
        }
        self.bits <<= count;
        self.valid_bits = self.valid_bits.saturating_sub(count);
        self.refill(input, front_pos);
        Ok(())
    }

    /// Reads `count` verbatim integer bits (`0..=28`) from the backward bitstream.
    fn read_bits(&mut self, mut count: u32, input: &[u8], front_pos: usize) -> Result<usize> {
        let mut acc = 0usize;
        while count > 0 {
            let step = count.min(16);
            let part = usize::try_from(self.bits >> 64_u32.saturating_sub(step)).unwrap_or(0);
            self.consume(step, input, front_pos)?;
            acc = (acc << step) | part;
            count = count.saturating_sub(step);
        }
        Ok(acc)
    }
}

/// Adaptive canonical Huffman model (`[MS-XCA]` Section 2.3.5.3) shared by LZMS encoder and decoder.
struct AdaptiveHuff {
    /// Symbol frequency counters since last rebuild.
    freqs: Vec<u32>,
    /// Current canonical bit lengths (`1..=12`) per symbol.
    lengths: Vec<u8>,
    /// Canonical MSB-first codewords per symbol.
    codes: Vec<u16>,
    /// Fast `4,096`-entry decode table packing `(bit_len << 9) | symbol`.
    decode_table: Vec<u16>,
    /// Symbols remaining before the next adaptive tree rebuild.
    countdown: u32,
    /// Rebuild period in symbols.
    rebuild_interval: u32,
}

impl AdaptiveHuff {
    /// Creates an initially uniform adaptive Huffman model over `alphabet_size` (`2^k`) symbols.
    fn new(alphabet_size: usize, rebuild_interval: u32) -> Self {
        let init_len = u8::try_from(alphabet_size.trailing_zeros()).unwrap_or(1);
        let mut model = Self {
            freqs: vec![1; alphabet_size],
            lengths: vec![init_len; alphabet_size],
            codes: vec![0; alphabet_size],
            decode_table: vec![0; LZMS_HUFF_TABLE_SIZE],
            countdown: rebuild_interval,
            rebuild_interval,
        };
        model.build_canonical_tables();
        model
    }

    /// Populates `codes` and `decode_table` from `self.lengths`.
    fn build_canonical_tables(&mut self) {
        let mut bl_count = [0usize; LZMS_MAX_HUFF_BITS + 1];
        for &len in &self.lengths {
            {
                let idx_v = usize::from(len);
                let next_v = bl_count
                    .get(idx_v)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                crate::error::slice_set(bl_count.as_mut(), idx_v, next_v);
            }
        }
        let mut next_code = [0u16; LZMS_MAX_HUFF_BITS + 1];
        let mut code = 0u16;
        for bits in 1..=LZMS_MAX_HUFF_BITS {
            let prev_cnt = u16::try_from(
                bl_count
                    .get(bits.saturating_sub(1))
                    .copied()
                    .unwrap_or_default(),
            )
            .unwrap_or(0);
            code = code.saturating_add(prev_cnt) << 1;
            crate::error::slice_set(next_code.as_mut(), bits, code);
        }
        for (sym, &len_u8) in self.lengths.iter().enumerate() {
            let len = usize::from(len_u8);
            let sym_code = next_code.get(len).copied().unwrap_or_default();
            {
                let idx_v = len;
                let val_v = next_code
                    .get(len)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                crate::error::slice_set(next_code.as_mut(), idx_v, val_v);
            }
            crate::error::slice_set(self.codes.as_mut(), sym, sym_code);
            let shift = LZMS_MAX_HUFF_BITS.saturating_sub(len);
            let start = usize::from(sym_code) << shift;
            let span = 1usize << shift;
            let packed = (u16::from(len_u8) << 9) | u16::try_from(sym).unwrap_or(0);
            crate::error::slice_fill(
                self.decode_table.as_mut(),
                start..start.saturating_add(span),
                packed,
            );
        }
    }

    /// Recomputes length-limited (`<= 12` bits) canonical Huffman lengths from `self.freqs` and halves frequencies.
    fn rebuild(&mut self) {
        let n = self.freqs.len();
        let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
        let mut parent = vec![0usize; n.saturating_mul(2)];
        for (sym, &f) in self.freqs.iter().enumerate() {
            heap.push(Reverse((u64::from(f.max(1)), sym)));
        }
        let root = n.saturating_mul(2).saturating_sub(2);
        let mut next_node = n;
        while let Some(Reverse((f1, a))) = heap.pop() {
            if let Some(Reverse((f2, b))) = heap.pop() {
                crate::error::slice_set(parent.as_mut(), a, next_node);
                crate::error::slice_set(parent.as_mut(), b, next_node);
                heap.push(Reverse((f1.saturating_add(f2), next_node)));
                next_node = next_node.saturating_add(1);
            }
        }
        let mut bl_count = [0usize; LZMS_MAX_HUFF_BITS + 1];
        let mut overflow = 0usize;
        let mut sym_order: Vec<(u32, usize)> = self
            .freqs
            .iter()
            .copied()
            .enumerate()
            .map(|(s, f)| (f, s))
            .collect();
        sym_order.sort_by_key(|&(f, s)| (Reverse(f), s));

        for sym in 0..n {
            let mut d = 0usize;
            let mut cur = sym;
            while cur != root {
                cur = parent.get(cur).copied().unwrap_or_default();
                d = d.saturating_add(1);
            }
            if d > LZMS_MAX_HUFF_BITS {
                bl_count[LZMS_MAX_HUFF_BITS] = bl_count[LZMS_MAX_HUFF_BITS].saturating_add(1);
                overflow = overflow.saturating_add(1);
            } else {
                {
                    let idx_v = d;
                    let val_v = bl_count
                        .get(d)
                        .copied()
                        .unwrap_or_default()
                        .saturating_add(1);
                    crate::error::slice_set(bl_count.as_mut(), idx_v, val_v);
                }
            }
        }

        while overflow > 0 {
            let mut bits = LZMS_MAX_HUFF_BITS - 1;
            while bl_count.get(bits).copied().unwrap_or_default() == 0 {
                bits = bits.saturating_sub(1);
            }
            {
                let idx_v = bits;
                let val_v = bl_count
                    .get(bits)
                    .copied()
                    .unwrap_or_default()
                    .saturating_sub(1);
                crate::error::slice_set(bl_count.as_mut(), idx_v, val_v);
            }
            {
                let idx_v = bits.saturating_add(1);
                let val_v = bl_count
                    .get(bits.saturating_add(1))
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(2);
                crate::error::slice_set(bl_count.as_mut(), idx_v, val_v);
            }
            bl_count[LZMS_MAX_HUFF_BITS] = bl_count[LZMS_MAX_HUFF_BITS].saturating_sub(1);
            overflow = overflow.saturating_sub(1);
        }

        let mut rank_idx = 0usize;
        for (bits, &count) in bl_count.iter().enumerate().skip(1) {
            for _ in 0..count {
                let sym = sym_order.get(rank_idx).copied().unwrap_or_default().1;
                crate::error::slice_set(
                    self.lengths.as_mut(),
                    sym,
                    u8::try_from(bits).unwrap_or(1),
                );
                rank_idx = rank_idx.saturating_add(1);
            }
        }

        for f in &mut self.freqs {
            *f = (*f >> 1).saturating_add(1);
        }
        self.build_canonical_tables();
    }

    /// Records one observed symbol and triggers an adaptive rebuild when `countdown` reaches zero.
    fn observe(&mut self, sym: usize) {
        {
            let idx_v = sym;
            let val_v = self
                .freqs
                .get(sym)
                .copied()
                .unwrap_or_default()
                .saturating_add(1);
            crate::error::slice_set(self.freqs.as_mut(), idx_v, val_v);
        }
        self.countdown = self.countdown.saturating_sub(1);
        if self.countdown == 0 {
            self.countdown = self.rebuild_interval;
            self.rebuild();
        }
    }

    /// Decodes a symbol from `back_reader` and updates the adaptive model.
    fn decode_symbol(
        &mut self,
        back_reader: &mut LzmsBackReader,
        input: &[u8],
        front_pos: usize,
    ) -> Result<usize> {
        let packed = self
            .decode_table
            .get(back_reader.peek_huff())
            .copied()
            .unwrap_or_default();
        let sym = usize::from(packed & 0x01FF);
        let len = u32::from(packed >> 9);
        back_reader.consume(len, input, front_pos)?;
        self.observe(sym);
        Ok(sym)
    }
}

/// Decodes a slot index (`0..31`) plus backward extra bits into an unsigned integer value.
fn decode_slot_value(
    slot: usize,
    back_reader: &mut LzmsBackReader,
    input: &[u8],
    front_pos: usize,
) -> Result<usize> {
    if slot == 0 {
        return Ok(0);
    }
    let extra_bits = u32::try_from(slot.saturating_sub(1)).unwrap_or(0);
    if extra_bits >= 29 {
        return Err(MsiError::WimDecompressionError {
            algorithm: "LZMS".to_string(),
            reason: format!("Invalid LZMS offset/length slot {slot}"),
        });
    }
    let low = back_reader.read_bits(extra_bits, input, front_pos)?;
    Ok((1usize << extra_bits).saturating_add(low))
}

/// Encodes an unsigned integer (`0 .. (1 << 29)`) into `(slot, extra_bit_count, extra_bits_value)`.
const fn encode_slot_value(val: usize) -> (usize, u32, usize) {
    if val == 0 {
        return (0, 0, 0);
    }
    let bit_pos = (usize::BITS - 1).saturating_sub(val.leading_zeros());
    let base = 1usize << bit_pos;
    ((bit_pos as usize) + 1, bit_pos, val.saturating_sub(base))
}

/// Adaptive probability & Huffman context tables used during an LZMS block decode/encode pass.
struct LzmsContexts {
    /// Post-filter flag probability (`1` = `x86` `0xE8` translation active).
    x86_prob: LzmsProbEntry,
    /// Main symbol (`0` = literal, `1` = match) 4-bit state probabilities.
    main_probs: [LzmsProbEntry; 16],
    /// Match kind (`0` = `LZ77`, `1` = delta) 4-bit state probabilities.
    match_probs: [LzmsProbEntry; 16],
    /// `LZ77` repeat-offset flag (`0` = explicit, `1` = `LRU` queue) probabilities.
    lz_rep_probs: [LzmsProbEntry; 8],
    /// `LZ77` `LRU` index (`0` => `rep0`, `1,0` => `rep1`, `1,1` => `rep2`) probabilities.
    lz_rep_idx: [LzmsProbEntry; 2],
    /// Delta repeat-offset flag (`0` = explicit, `1` = `LRU` queue) probabilities.
    delta_rep_probs: [LzmsProbEntry; 8],
    /// Delta `LRU` index probabilities.
    delta_rep_idx: [LzmsProbEntry; 2],
    /// Adaptive 256-symbol literal Huffman tree.
    lit_huff: AdaptiveHuff,
    /// Adaptive 32-slot `LZ77` offset Huffman tree.
    lz_off_huff: AdaptiveHuff,
    /// Adaptive 32-slot match length Huffman tree.
    len_huff: AdaptiveHuff,
    /// Adaptive 8-symbol delta stride power (`0..8`) Huffman tree.
    delta_pow_huff: AdaptiveHuff,
    /// Adaptive 32-slot delta raw-offset Huffman tree.
    delta_off_huff: AdaptiveHuff,
    /// 3-entry `LRU` `LZ77` offset queue (`[1, 2, 3]` initial distances).
    lz_reps: [usize; 3],
    /// 3-entry `LRU` delta `(power, raw_offset)` queue.
    delta_reps: [(usize, usize); 3],
}

impl LzmsContexts {
    /// Creates freshly initialized `[MS-XCA]` Section 2.3 adaptive contexts for a block.
    fn new(rebuild_interval: u32) -> Self {
        Self {
            x86_prob: LzmsProbEntry::default(),
            main_probs: [LzmsProbEntry::default(); 16],
            match_probs: [LzmsProbEntry::default(); 16],
            lz_rep_probs: [LzmsProbEntry::default(); 8],
            lz_rep_idx: [LzmsProbEntry::default(); 2],
            delta_rep_probs: [LzmsProbEntry::default(); 8],
            delta_rep_idx: [LzmsProbEntry::default(); 2],
            lit_huff: AdaptiveHuff::new(256, rebuild_interval),
            lz_off_huff: AdaptiveHuff::new(SLOT_ALPHABET_SIZE, rebuild_interval),
            len_huff: AdaptiveHuff::new(SLOT_ALPHABET_SIZE, rebuild_interval),
            delta_pow_huff: AdaptiveHuff::new(8, rebuild_interval),
            delta_off_huff: AdaptiveHuff::new(SLOT_ALPHABET_SIZE, rebuild_interval),
            lz_reps: [1, 2, 3],
            delta_reps: [(0, 1), (0, 2), (1, 1)],
        }
    }
}

/// State tracking for an active LZMS decompression stream (`[MS-XCA]` Section 2.3).
#[derive(Debug, Clone)]
pub struct LzmsState {
    /// Sliding dictionary buffer bounded by [`LZMS_MAX_WINDOW_SIZE`].
    pub window: Vec<u8>,
    /// Forward carryless range decoder state.
    pub coder: LzmsRangeCoder,
    /// Adaptive Huffman rebuild interval (`1024` standard).
    rebuild_interval: u32,
}

impl LzmsState {
    /// Initializes a new LZMS decompression state with a validated bounded dictionary window.
    ///
    /// # Arguments
    ///
    /// * `window_size` - Requested dictionary window capacity in bytes (`1..=LZMS_MAX_WINDOW_SIZE`).
    /// * `input` - Compressed LZMS bitstream bytes.
    ///
    /// # Returns
    ///
    /// Initialized [`LzmsState`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if `window_size == 0`,
    /// `window_size > LZMS_MAX_WINDOW_SIZE`, or `input` has fewer than 4 bytes.
    pub fn new(window_size: usize, input: &[u8]) -> Result<Self> {
        if window_size == 0 || window_size > LZMS_MAX_WINDOW_SIZE {
            return Err(MsiError::WimDecompressionError {
                algorithm: "LZMS".to_string(),
                reason: format!("Invalid LZMS window size: {window_size}"),
            });
        }

        let coder = LzmsRangeCoder::new(input)?;
        Ok(Self {
            window: vec![0u8; window_size.min(65_536)],
            coder,
            rebuild_interval: 1024,
        })
    }

    /// Decodes an `LZ77` match and appends the matched bytes onto `out`.
    fn decode_lz_match(
        &mut self,
        ctx: &mut LzmsContexts,
        rep_state: usize,
        back: &mut LzmsBackReader,
        input: &[u8],
        out: &mut Vec<u8>,
        output_size: usize,
    ) -> Result<()> {
        let rep_prob = crate::error::slice_get_mut(&mut ctx.lz_rep_probs, rep_state)?;
        let is_rep = self.coder.decode_bit(rep_prob, input, back.back_pos)?;
        let offset = if is_rep == 1 {
            let b0 = self
                .coder
                .decode_bit(&mut ctx.lz_rep_idx[0], input, back.back_pos)?;
            if b0 == 0 {
                ctx.lz_reps[0]
            } else {
                let b1 = self
                    .coder
                    .decode_bit(&mut ctx.lz_rep_idx[1], input, back.back_pos)?;
                if b1 == 0 {
                    ctx.lz_reps.swap(0, 1);
                    ctx.lz_reps[0]
                } else {
                    let chosen = ctx.lz_reps[2];
                    ctx.lz_reps[2] = ctx.lz_reps[1];
                    ctx.lz_reps[1] = ctx.lz_reps[0];
                    ctx.lz_reps[0] = chosen;
                    chosen
                }
            }
        } else {
            let off_slot = ctx
                .lz_off_huff
                .decode_symbol(back, input, self.coder.front_pos)?;
            let val = decode_slot_value(off_slot, back, input, self.coder.front_pos)?;
            let explicit = val.saturating_add(1);
            ctx.lz_reps[2] = ctx.lz_reps[1];
            ctx.lz_reps[1] = ctx.lz_reps[0];
            ctx.lz_reps[0] = explicit;
            explicit
        };

        let len_slot = ctx
            .len_huff
            .decode_symbol(back, input, self.coder.front_pos)?;
        let length =
            decode_slot_value(len_slot, back, input, self.coder.front_pos)?.saturating_add(2);

        if offset > out.len() || out.len().saturating_add(length) > output_size {
            return Err(MsiError::WimDecompressionError {
                algorithm: "LZMS".to_string(),
                reason: format!(
                    "LZ77 match out of bounds (offset={offset}, length={length}, pos={}, max={output_size})",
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
        Ok(())
    }

    /// Decodes a second-order power-stride delta match and appends reconstructed bytes onto `out`.
    fn decode_delta_match(
        &mut self,
        ctx: &mut LzmsContexts,
        rep_state: usize,
        back: &mut LzmsBackReader,
        input: &[u8],
        out: &mut Vec<u8>,
        output_size: usize,
    ) -> Result<()> {
        let delta_prob = crate::error::slice_get_mut(&mut ctx.delta_rep_probs, rep_state)?;
        let is_rep = self.coder.decode_bit(delta_prob, input, back.back_pos)?;
        let (power, raw_off) = if is_rep == 1 {
            let b0 = self
                .coder
                .decode_bit(&mut ctx.delta_rep_idx[0], input, back.back_pos)?;
            if b0 == 0 {
                ctx.delta_reps[0]
            } else {
                let b1 = self
                    .coder
                    .decode_bit(&mut ctx.delta_rep_idx[1], input, back.back_pos)?;
                if b1 == 0 {
                    ctx.delta_reps.swap(0, 1);
                    ctx.delta_reps[0]
                } else {
                    let chosen = ctx.delta_reps[2];
                    ctx.delta_reps[2] = ctx.delta_reps[1];
                    ctx.delta_reps[1] = ctx.delta_reps[0];
                    ctx.delta_reps[0] = chosen;
                    chosen
                }
            }
        } else {
            let pow = ctx
                .delta_pow_huff
                .decode_symbol(back, input, self.coder.front_pos)?;
            let off_slot = ctx
                .delta_off_huff
                .decode_symbol(back, input, self.coder.front_pos)?;
            let off_val =
                decode_slot_value(off_slot, back, input, self.coder.front_pos)?.saturating_add(1);
            let pair = (pow, off_val);
            ctx.delta_reps[2] = ctx.delta_reps[1];
            ctx.delta_reps[1] = ctx.delta_reps[0];
            ctx.delta_reps[0] = pair;
            pair
        };

        let len_slot = ctx
            .len_huff
            .decode_symbol(back, input, self.coder.front_pos)?;
        let length =
            decode_slot_value(len_slot, back, input, self.coder.front_pos)?.saturating_add(2);

        let span = 1usize << power;
        let byte_offset = raw_off
            .checked_shl(u32::try_from(power).unwrap_or(0))
            .unwrap_or(usize::MAX);
        let min_hist = byte_offset.saturating_add(span);
        if min_hist > out.len() || out.len().saturating_add(length) > output_size {
            return Err(MsiError::WimDecompressionError {
                algorithm: "LZMS".to_string(),
                reason: format!(
                    "Delta match out of bounds (span={span}, offset={byte_offset}, len={length}, pos={})",
                    out.len()
                ),
            });
        }

        for _ in 0..length {
            let p = out.len();
            let pred = crate::error::slice_get(out, p.saturating_sub(span))?
                .wrapping_add(
                    out.get(p.saturating_sub(byte_offset))
                        .copied()
                        .unwrap_or_default(),
                )
                .wrapping_sub(
                    out.get(p.saturating_sub(byte_offset).saturating_sub(span))
                        .copied()
                        .unwrap_or_default(),
                );
            out.push(pred);
        }
        Ok(())
    }

    /// Decompresses an `[MS-XCA]` Section 2.3 LZMS block of `output_size` bytes from `input`.
    ///
    /// # Arguments
    ///
    /// * `input` - Compressed LZMS stream bytes (dual forward range + backward Huffman bitstreams).
    /// * `output_size` - Exact uncompressed output length in bytes.
    ///
    /// # Returns
    ///
    /// Decompressed byte vector of length `output_size`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if the dual bitstreams cross, truncate, or
    /// encode out-of-bounds `LZ77` or delta matches.
    pub fn decompress(&mut self, input: &[u8], output_size: usize) -> Result<Vec<u8>> {
        if output_size == 0 {
            return Ok(Vec::new());
        }
        self.coder = LzmsRangeCoder::new(input)?;
        let mut back = LzmsBackReader::new(input, self.coder.front_pos)?;
        let mut ctx = LzmsContexts::new(self.rebuild_interval);

        let x86_filtered = self
            .coder
            .decode_bit(&mut ctx.x86_prob, input, back.back_pos)?
            == 1;

        let mut out = Vec::with_capacity(output_size);
        let mut main_state = 0usize;
        let mut match_state = 0usize;

        while out.len() < output_size {
            let main_prob = crate::error::slice_get_mut(&mut ctx.main_probs, main_state)?;
            let main_bit = self.coder.decode_bit(main_prob, input, back.back_pos)?;
            main_state = ((main_state << 1) | usize::from(main_bit)) & 0x0F;

            if main_bit == 0 {
                let sym = ctx
                    .lit_huff
                    .decode_symbol(&mut back, input, self.coder.front_pos)?;
                out.push(u8::try_from(sym).unwrap_or(0));
            } else {
                let match_prob = crate::error::slice_get_mut(&mut ctx.match_probs, match_state)?;
                let kind = self.coder.decode_bit(match_prob, input, back.back_pos)?;
                let rep_state = match_state & 0x07;
                match_state = ((match_state << 1) | usize::from(kind)) & 0x0F;

                if kind == 0 {
                    self.decode_lz_match(
                        &mut ctx,
                        rep_state,
                        &mut back,
                        input,
                        &mut out,
                        output_size,
                    )?;
                } else {
                    self.decode_delta_match(
                        &mut ctx,
                        rep_state,
                        &mut back,
                        input,
                        &mut out,
                        output_size,
                    )?;
                }
            }
        }

        let copy_tail = out.len().min(self.window.len());
        crate::error::slice_copy(
            &mut self.window,
            ..copy_tail,
            out.get(out.len().saturating_sub(copy_tail)..)
                .unwrap_or_default(),
        );

        if x86_filtered {
            e8_translate(&mut out, 0, true);
        }

        Ok(out)
    }
}

/// Decompresses a standalone LZMS chunk using the specified sliding dictionary `window_size`.
///
/// # Arguments
///
/// * `input` - Compressed LZMS chunk bytes.
/// * `output_size` - Expected uncompressed byte length.
/// * `window_size` - Sliding dictionary window size in bytes (`1..=LZMS_MAX_WINDOW_SIZE`).
///
/// # Returns
///
/// Decompressed byte vector of length `output_size`.
///
/// # Errors
///
/// Returns [`MsiError::WimDecompressionError`] if `window_size` is invalid or `input` is truncated/corrupted.
pub fn decompress_lzms(input: &[u8], output_size: usize, window_size: usize) -> Result<Vec<u8>> {
    if output_size == 0 {
        return Ok(Vec::new());
    }
    let mut state = LzmsState::new(window_size, input)?;
    state.decompress(input, output_size)
}

/// Forward carryless range encoder paired with backward 16-bit LE Huffman writer for LZMS compression.
struct LzmsBlockEncoder {
    /// Forward range lower bound.
    low: u32,
    /// Forward range width.
    range: u32,
    /// Emitted forward range bytes.
    front_bytes: Vec<u8>,
    /// Emitted backward 16-bit LE words (in emission order, reversed onto stream tail on finish).
    back_words: Vec<u16>,
    /// Accumulator for the active backward 16-bit word (MSB-first).
    back_acc: u16,
    /// Remaining bit capacity (`1..=16`) in `back_acc`.
    back_free: u32,
}

impl LzmsBlockEncoder {
    /// Creates a new [`LzmsBlockEncoder`].
    const fn new() -> Self {
        Self {
            low: 0,
            range: 0xFFFF_FFFF,
            front_bytes: Vec::new(),
            back_words: Vec::new(),
            back_acc: 0,
            back_free: 16,
        }
    }

    /// Encodes a single binary decision using `prob_entry` and renormalizes `front_bytes`.
    fn encode_bit(&mut self, prob_entry: &mut LzmsProbEntry, bit: u8) {
        let bound = (self.range >> 6).saturating_mul(prob_entry.zero_prob());
        if bit == 0 {
            self.range = bound;
        } else {
            self.low = self.low.wrapping_add(bound);
            self.range = self.range.saturating_sub(bound);
        }
        prob_entry.record(bit);

        loop {
            if (self.low ^ self.low.wrapping_add(self.range)) >= RANGE_TOP {
                if self.range >= RANGE_BOT {
                    break;
                }
                self.range = 0u32.wrapping_sub(self.low) & (RANGE_BOT - 1);
            }
            self.front_bytes
                .push(u8::try_from(self.low >> 24).unwrap_or(0));
            self.range <<= 8;
            self.low <<= 8;
        }
    }

    /// Appends `nbits` MSB-first bits of `val` into the backward bitstream.
    fn push_back_bits(&mut self, val: usize, nbits: u32) {
        for shift in (0..nbits).rev() {
            let b = u16::try_from((val >> shift) & 1).unwrap_or(0);
            self.back_acc = (self.back_acc << 1) | b;
            self.back_free = self.back_free.saturating_sub(1);
            if self.back_free == 0 {
                self.back_words.push(self.back_acc);
                self.back_acc = 0;
                self.back_free = 16;
            }
        }
    }

    /// Encodes `sym` using `model` onto the backward bitstream and updates `model`.
    fn encode_huff(&mut self, model: &mut AdaptiveHuff, sym: usize) {
        let code = usize::from(model.codes.get(sym).copied().unwrap_or_default());
        let len = u32::from(model.lengths.get(sym).copied().unwrap_or_default());
        self.push_back_bits(code, len);
        model.observe(sym);
    }

    /// Encodes an unsigned slot value onto `model` + backward extra bits.
    fn encode_slot(&mut self, model: &mut AdaptiveHuff, val: usize) {
        let (slot, extra_bits, extra_val) = encode_slot_value(val);
        self.encode_huff(model, slot);
        if extra_bits > 0 {
            self.push_back_bits(extra_val, extra_bits);
        }
    }

    /// Flushes the 4 trailing range bytes, aligns to 16-bit boundary, and appends reversed backward words + sentinel `1` bit.
    fn finish(mut self) -> Vec<u8> {
        let final_code = self.low.wrapping_add(self.range >> 1);
        self.front_bytes
            .extend_from_slice(&final_code.to_be_bytes());
        if self.front_bytes.len().saturating_sub(4) % 2 != 0 {
            self.front_bytes.push(0);
        }
        // Two-byte separator ensures the backward 16-bit pre-fetch never overlaps the final range word
        self.front_bytes.extend_from_slice(&[0, 0]);

        let mut out = self.front_bytes;
        if self.back_words.is_empty() && self.back_free < 16 {
            let used = 16_u32.saturating_sub(self.back_free);
            let single_sentinel = (1u16 << used) | self.back_acc;
            out.extend_from_slice(&single_sentinel.to_le_bytes());
        } else {
            if self.back_free < 16 {
                self.back_words.push(self.back_acc << self.back_free);
            }
            for &w in self.back_words.iter().rev() {
                out.extend_from_slice(&w.to_le_bytes());
            }
            out.extend_from_slice(&1u16.to_le_bytes());
        }
        out
    }
}

/// Finds the longest LZ77 backward match `(offset, length)` at `pos` within 4096 bytes of `work`.
///
/// # Arguments
///
/// * `work` - Preprocessed input buffer.
/// * `pos` - Current read offset inside `work`.
///
/// # Returns
///
/// `(offset, length)` pair (`(0, 0)` if no match of length `>= 3` exists).
fn find_longest_lz_match(work: &[u8], pos: usize) -> (usize, usize) {
    let mut best_lz = (0usize, 0usize);
    let max_back = pos.min(4096);
    for off in 1..=max_back {
        let mut len = 0usize;
        while pos.saturating_add(len) < work.len()
            && len < 512
            && work
                .get(pos.saturating_add(len))
                .copied()
                .unwrap_or_default()
                == work
                    .get(pos.saturating_sub(off).saturating_add(len))
                    .copied()
                    .unwrap_or_default()
        {
            len = len.saturating_add(1);
        }
        if len >= 3 && len > best_lz.1 {
            best_lz = (off, len);
        }
    }
    best_lz
}

/// Compresses a raw byte buffer into a valid `[MS-XCA]` Section 2.3 LZMS chunk.
///
/// Automatically detects `0xE8` x86 call targets, greedy `LZ77` matches (including `LRU` repeats),
/// and stride-1/stride-2 second-order delta runs.
///
/// # Arguments
///
/// * `data` - Uncompressed payload bytes.
///
/// # Returns
///
/// Compressed LZMS chunk byte vector.
#[must_use]
pub fn compress_lzms(data: &[u8]) -> Vec<u8> {
    if data.is_empty() {
        return Vec::new();
    }
    let use_x86 = data.len() >= 16 && data.contains(&0xE8);
    let mut work = data.to_vec();
    if use_x86 {
        e8_translate(&mut work, 0, false);
    }

    let mut enc = LzmsBlockEncoder::new();
    let mut ctx = LzmsContexts::new(1024);
    enc.encode_bit(&mut ctx.x86_prob, u8::from(use_x86));

    let mut main_state = 0usize;
    let mut match_state = 0usize;
    let mut pos = 0usize;

    while pos < work.len() {
        let best_lz = find_longest_lz_match(&work, pos);

        if best_lz.1 >= 3 {
            let (off, len) = best_lz;
            crate::error::slice_with_mut(&mut ctx.main_probs, main_state, |p| enc.encode_bit(p, 1));
            main_state = ((main_state << 1) | 1) & 0x0F;
            crate::error::slice_with_mut(&mut ctx.match_probs, match_state, |p| {
                enc.encode_bit(p, 0);
            });
            let rep_state = match_state & 0x07;
            match_state = (match_state << 1) & 0x0F;

            if let Some(rep_pos) = ctx.lz_reps.iter().position(|&r| r == off) {
                crate::error::slice_with_mut(&mut ctx.lz_rep_probs, rep_state, |p| {
                    enc.encode_bit(p, 1);
                });
                if rep_pos == 0 {
                    enc.encode_bit(&mut ctx.lz_rep_idx[0], 0);
                } else if rep_pos == 1 {
                    enc.encode_bit(&mut ctx.lz_rep_idx[0], 1);
                    enc.encode_bit(&mut ctx.lz_rep_idx[1], 0);
                    ctx.lz_reps.swap(0, 1);
                } else {
                    enc.encode_bit(&mut ctx.lz_rep_idx[0], 1);
                    enc.encode_bit(&mut ctx.lz_rep_idx[1], 1);
                    let chosen = ctx.lz_reps[2];
                    ctx.lz_reps[2] = ctx.lz_reps[1];
                    ctx.lz_reps[1] = ctx.lz_reps[0];
                    ctx.lz_reps[0] = chosen;
                }
            } else {
                crate::error::slice_with_mut(&mut ctx.lz_rep_probs, rep_state, |p| {
                    enc.encode_bit(p, 0);
                });
                enc.encode_slot(&mut ctx.lz_off_huff, off.saturating_sub(1));
                ctx.lz_reps[2] = ctx.lz_reps[1];
                ctx.lz_reps[1] = ctx.lz_reps[0];
                ctx.lz_reps[0] = off;
            }
            enc.encode_slot(&mut ctx.len_huff, len.saturating_sub(2));
            pos = pos.saturating_add(len);
            continue;
        }

        // 2. Check stride-1 (`power = 0`) delta match (`work[p] == work[p-1] + work[p-off] - work[p-off-1]`)
        if pos >= 2 {
            let mut delta_len = 0usize;
            while pos.saturating_add(delta_len) < work.len() && delta_len < 128 {
                let p = pos.saturating_add(delta_len);
                let pred = work
                    .get(p.saturating_sub(1))
                    .copied()
                    .unwrap_or_default()
                    .wrapping_add(work.get(p.saturating_sub(1)).copied().unwrap_or_default())
                    .wrapping_sub(work.get(p.saturating_sub(2)).copied().unwrap_or_default());
                if work.get(p).copied().unwrap_or_default() != pred {
                    break;
                }
                delta_len = delta_len.saturating_add(1);
            }
            if delta_len >= 4 {
                crate::error::slice_with_mut(&mut ctx.main_probs, main_state, |p| {
                    enc.encode_bit(p, 1);
                });
                main_state = ((main_state << 1) | 1) & 0x0F;
                crate::error::slice_with_mut(&mut ctx.match_probs, match_state, |p| {
                    enc.encode_bit(p, 1);
                });
                let rep_state = match_state & 0x07;
                match_state = ((match_state << 1) | 1) & 0x0F;
                // `(0, 1)` is in `ctx.delta_reps[0]`
                crate::error::slice_with_mut(&mut ctx.delta_rep_probs, rep_state, |p| {
                    enc.encode_bit(p, 1);
                });
                enc.encode_bit(&mut ctx.delta_rep_idx[0], 0);
                enc.encode_slot(&mut ctx.len_huff, delta_len.saturating_sub(2));
                pos = pos.saturating_add(delta_len);
                continue;
            }
        }

        // 3. Emit literal
        crate::error::slice_with_mut(&mut ctx.main_probs, main_state, |p| enc.encode_bit(p, 0));
        main_state = (main_state << 1) & 0x0F;
        enc.encode_huff(
            &mut ctx.lit_huff,
            usize::from(work.get(pos).copied().unwrap_or_default()),
        );
        pos = pos.saturating_add(1);
    }

    enc.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `LzmsRangeCoder::new`, `LzmsState::new`, and `LzmsProbEntry` clamping bounds.
    #[test]
    fn test_lzms_range_coder_and_prob_bounds() -> Result<()> {
        let mut p_all_ones = LzmsProbEntry { history: u64::MAX };
        crate::check_eq!(p_all_ones.zero_prob(), 1);
        p_all_ones.record(0);
        crate::check_eq!(p_all_ones.zero_prob(), 1);

        let p_all_zeros = LzmsProbEntry { history: 0 };
        crate::check_eq!(p_all_zeros.zero_prob(), 63);

        crate::check!(LzmsRangeCoder::new(&[0x01, 0x02]).is_err());
        let mut rc = LzmsRangeCoder::new(&[0x00, 0xFF, 0xF8, 0x00, 0xAA, 0xBB])?;
        crate::check_eq!(rc.code, 0x00FF_F800);
        crate::check_eq!(rc.range, 0xFFFF_FFFF);

        // Exercise Subbotin carryless boundary clamp: `(low ^ (low + range)) >= RANGE_TOP` while `range < RANGE_BOT`
        rc.low = 0x00FF_F000;
        rc.range = 0x0000_2000;
        let mut mid_prob = LzmsProbEntry::default();
        let decoded_bit = rc.decode_bit(&mut mid_prob, &[0x00, 0xFF, 0xF8, 0x00, 0xAA, 0xBB], 6)?;
        crate::check_eq!(decoded_bit, 0);
        crate::check_eq!(rc.front_pos, 5);

        rc.range = 0x0000_2000;
        crate::check!(matches!(
            rc.decode_bit(&mut mid_prob, &[0x00, 0xFF, 0xF8, 0x00, 0xAA, 0xBB], 5),
            Err(MsiError::WimDecompressionError { .. })
        ));

        crate::check!(LzmsState::new(0, &[0; 8]).is_err());
        crate::check!(LzmsState::new(LZMS_MAX_WINDOW_SIZE + 1, &[0; 8]).is_err());
        Ok(())
    }

    /// Verifies `compress_lzms` and `decompress_lzms` round-trip across literals, `LZ77` `LRU` queues, delta runs, `x86` `0xE8` filters, and adaptive Huffman rebuilds.
    #[test]
    fn test_lzms_roundtrip_vectors_and_adaptive_rebuild() -> Result<()> {
        crate::check_eq!(compress_lzms(&[]).len(), 0);
        crate::check_eq!(decompress_lzms(&[], 0, 65_536)?.len(), 0);
        let mut empty_state = LzmsState::new(1024, &[0, 0, 0, 0, 1, 0])?;
        crate::check_eq!(empty_state.decompress(&[0, 0, 0, 0, 1, 0], 0)?.len(), 0);

        // Short 1-byte (`back_words.is_empty() && back_free < 16`) and 2-byte (`back_free == 16`) inputs
        for short in [&b"A"[..], &b"AB"[..], &b"ABC"[..]] {
            let c = compress_lzms(short);
            crate::check_eq!(decompress_lzms(&c, short.len(), 4096)?, short);
        }

        // Exact `lz_reps[2]` hit (`32, 28, 24` pushed, then `"XXXX"` matches at distance `32 == lz_reps[2]`)
        let mut payload = Vec::new();
        payload.extend_from_slice(b"AAAA1234BBBBXXXXCCCC5678DDDD9012");
        payload.extend_from_slice(b"AAAABBBBCCCCXXXX");
        // `rep1` (`24`) and `rep0` (`32`)
        let r1 = payload.len() - 24..payload.len() - 20;
        payload.extend_from_within(r1);
        let r0 = payload.len() - 32..payload.len() - 28;
        payload.extend_from_within(r0);
        // 530 identical `'Z'` bytes exercises `len == 512` cap
        payload.extend(std::iter::repeat_n(b'Z', 530));
        // 135-byte arithmetic ramp exercises `delta_len == 128` cap + exact EOF delta finish
        for step in 0u8..135u8 {
            payload.push(step.wrapping_mul(5).wrapping_add(7));
        }
        // x86 0xE8 relative CALL displacement instructions
        payload.extend_from_slice(&[0x55, 0x89, 0xE5, 0xE8, 0x20, 0x00, 0x00, 0x00, 0x90, 0xC3]);

        let compressed = compress_lzms(&payload);
        let decompressed = decompress_lzms(&compressed, payload.len(), 65_536)?;
        crate::check_eq!(decompressed, payload);

        // Delta ramp reaching exact end of buffer (`pos + delta_len == work.len()`)
        let mut tail_ramp = vec![10u8, 17, 24, 31, 38, 45];
        let comp_ramp = compress_lzms(&tail_ramp);
        crate::check_eq!(
            decompress_lzms(&comp_ramp, tail_ramp.len(), 4096)?,
            tail_ramp
        );
        tail_ramp.push(99);

        // Non-x86 >= 16-byte payload
        let plain = b"No E8 byte here! Just pure ASCII text repeated: pure ASCII text repeated!";
        let comp_plain = compress_lzms(plain);
        crate::check_eq!(decompress_lzms(&comp_plain, plain.len(), 65_536)?, plain);
        Ok(())
    }

    /// Exercises explicit delta matches, `delta_reps[1]`/`delta_reps[2]` `LRU` promotions, `RANGE_BOT` clamping, and all error paths.
    #[test]
    fn test_lzms_explicit_delta_lru_and_error_branches() -> Result<()> {
        // Synthesize stream exercising explicit delta match + delta_reps[1] + delta_reps[2] + fast rebuild_interval = 4
        let mut enc = LzmsBlockEncoder::new();
        let mut ctx = LzmsContexts::new(4);
        enc.encode_bit(&mut ctx.x86_prob, 0);
        let mut main_state = 0usize;
        let mut match_state = 0usize;

        // Emit 8 seed literals: [10, 20, 30, 40, 50, 60, 70, 80]
        for lit in [10u8, 20, 30, 40, 50, 60, 70, 80] {
            enc.encode_bit(
                crate::error::slice_get_mut(&mut ctx.main_probs, main_state)?,
                0,
            );
            main_state = (main_state << 1) & 0x0F;
            enc.encode_huff(&mut ctx.lit_huff, usize::from(lit));
        }

        // 1) Explicit delta match: power=1 (span=2), raw_off=2 (byte_offset=4), length=4
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.main_probs, main_state)?,
            1,
        );
        main_state = ((main_state << 1) | 1) & 0x0F;
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.match_probs, match_state)?,
            1,
        );
        let rep0 = match_state & 0x07;
        match_state = ((match_state << 1) | 1) & 0x0F;
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.delta_rep_probs, rep0)?,
            0,
        );
        enc.encode_huff(&mut ctx.delta_pow_huff, 1);
        enc.encode_slot(&mut ctx.delta_off_huff, 1); // raw_off = 1 + 1 = 2
        enc.encode_slot(&mut ctx.len_huff, 2); // length = 4

        // 2) Delta LRU rep1 (`(0, 1)` shifted to index 1), length=2
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.main_probs, main_state)?,
            1,
        );
        main_state = ((main_state << 1) | 1) & 0x0F;
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.match_probs, match_state)?,
            1,
        );
        let rep1 = match_state & 0x07;
        match_state = ((match_state << 1) | 1) & 0x0F;
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.delta_rep_probs, rep1)?,
            1,
        );
        enc.encode_bit(&mut ctx.delta_rep_idx[0], 1);
        enc.encode_bit(&mut ctx.delta_rep_idx[1], 0);
        ctx.delta_reps.swap(0, 1);
        enc.encode_slot(&mut ctx.len_huff, 0);

        // 3) Delta LRU rep2 (`(0, 2)` at index 2), length=2
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.main_probs, main_state)?,
            1,
        );
        let rep2 = match_state & 0x07;
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.match_probs, match_state)?,
            1,
        );
        enc.encode_bit(
            crate::error::slice_get_mut(&mut ctx.delta_rep_probs, rep2)?,
            1,
        );
        enc.encode_bit(&mut ctx.delta_rep_idx[0], 1);
        enc.encode_bit(&mut ctx.delta_rep_idx[1], 1);
        enc.encode_slot(&mut ctx.len_huff, 0);

        let stream = enc.finish();
        let mut dec_state = LzmsState::new(4096, &stream)?;
        dec_state.rebuild_interval = 4;
        let out = dec_state.decompress(&stream, 16)?;
        crate::check_eq!(
            out,
            vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160]
        );
        Ok(())
    }

    /// Verifies corrupted/truncated LZMS bitstreams return `MsiError::WimDecompressionError`.
    #[test]
    fn test_lzms_corrupt_bitstream_errors() -> Result<()> {
        // Missing backward stream (< 6 bytes)
        crate::check!(decompress_lzms(&[0, 0, 0, 0, 1], 4, 65_536).is_err());
        // Odd length >= 7 bytes with all-zero backward words (no sentinel bit)
        crate::check!(decompress_lzms(&[0, 0, 0, 0, 0, 0, 0], 4, 65_536).is_err());
        // Sentinel at top bit (`0x8000` => `rem_bits == 0`) with exhausted backward bits
        crate::check!(decompress_lzms(&[0, 0, 0, 0, 0x00, 0x80], 4, 65_536).is_err());
        // Forward range stream crosses backward stream on tiny buffer
        crate::check!(decompress_lzms(&[0xFF, 0xFF, 0xFF, 0xFF, 0x01, 0x00], 64, 65_536).is_err());

        // Out-of-bounds LZ77 match at pos=0, out-of-bounds delta match at pos=0, and invalid slot >= 30
        for kind in [0u8, 1u8, 2u8] {
            let mut enc = LzmsBlockEncoder::new();
            let mut ctx = LzmsContexts::new(1024);
            enc.encode_bit(&mut ctx.x86_prob, 0);
            enc.encode_bit(&mut ctx.main_probs[0], 1);
            if kind == 0 {
                enc.encode_bit(&mut ctx.match_probs[0], 0);
                enc.encode_bit(&mut ctx.lz_rep_probs[0], 1);
                enc.encode_bit(&mut ctx.lz_rep_idx[0], 0);
                enc.encode_slot(&mut ctx.len_huff, 0);
            } else if kind == 1 {
                enc.encode_bit(&mut ctx.match_probs[0], 1);
                enc.encode_bit(&mut ctx.delta_rep_probs[0], 1);
                enc.encode_bit(&mut ctx.delta_rep_idx[0], 0);
                enc.encode_slot(&mut ctx.len_huff, 0);
            } else {
                // Slot 30 (`extra_bits == 29` invalid slot!)
                enc.encode_bit(&mut ctx.match_probs[0], 0);
                enc.encode_bit(&mut ctx.lz_rep_probs[0], 0);
                enc.encode_huff(&mut ctx.lz_off_huff, 30);
            }
            let bad = enc.finish();
            let mut st = LzmsState::new(1024, &bad)?;
            crate::check!(st.decompress(&bad, 8).is_err());
        }

        // Truncated backward extra bits (slot 10 needs 9 extra bits, push 0 extra bits)
        let mut trunc_extra = LzmsBlockEncoder::new();
        let mut ctx = LzmsContexts::new(1024);
        trunc_extra.encode_bit(&mut ctx.x86_prob, 0);
        trunc_extra.encode_bit(&mut ctx.main_probs[0], 1);
        trunc_extra.encode_bit(&mut ctx.match_probs[0], 0);
        trunc_extra.encode_bit(&mut ctx.lz_rep_probs[0], 0);
        trunc_extra.encode_huff(&mut ctx.lz_off_huff, 10);
        let bad_extra = trunc_extra.finish();
        crate::check!(decompress_lzms(&bad_extra, 8, 65_536).is_err());

        // Overrun > output_size for valid LZ77 match (`offset <= out.len()`) and valid delta match (`min_hist <= out.len()`)
        let lz_overrun = compress_lzms(b"AAAA");
        crate::check!(decompress_lzms(&lz_overrun, 2, 4096).is_err());
        let delta_overrun = compress_lzms(&[10, 20, 30, 40, 50, 60]);
        crate::check!(decompress_lzms(&delta_overrun, 3, 4096).is_err());

        // Direct Subbotin `RANGE_BOT` straddle (`low = 0x00FF_FF00`, `range = 0x0000_7000`, `low ^ (low + range) >= RANGE_TOP`)
        let mut enc_bot = LzmsBlockEncoder::new();
        enc_bot.low = 0x00FF_FE00;
        enc_bot.range = 0x0000_7000;
        let mut p_enc = LzmsProbEntry::default();
        enc_bot.encode_bit(&mut p_enc, 0);
        let bot_stream = enc_bot.finish();
        let mut dec_bot = LzmsRangeCoder::new(&bot_stream)?;
        dec_bot.low = 0x00FF_FE00;
        dec_bot.range = 0x0000_7000;
        let mut p_dec = LzmsProbEntry::default();
        crate::check_eq!(
            dec_bot.decode_bit(&mut p_dec, &bot_stream, bot_stream.len())?,
            0
        );

        // Exponential Fibonacci frequencies trigger `d > LZMS_MAX_HUFF_BITS` (`> 12`) and `bl_count[bits] == 0` in `AdaptiveHuff::rebuild`
        let mut huff = AdaptiveHuff::new(32, 8);
        let mut fib_a = 1u32;
        let mut fib_b = 2u32;
        for freq in huff.freqs.iter_mut().take(18) {
            *freq = fib_a;
            let next = fib_a.saturating_add(fib_b);
            fib_a = fib_b;
            fib_b = next;
        }
        crate::error::slice_set(huff.freqs.as_mut(), 18, 1_000_000);
        crate::error::slice_set(huff.freqs.as_mut(), 19, 1_000_000);
        huff.rebuild();
        crate::check!(huff.lengths.iter().all(|&l| (1..=12).contains(&l)));
        Ok(())
    }
}
