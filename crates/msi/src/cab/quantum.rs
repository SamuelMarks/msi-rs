//! Microsoft Cabinet Quantum Compression and Decompression Engine (`[MS-CAB]`).
//!
//! Implements the Cinematronics / Microsoft Cabinet Quantum bitstream format:
//! - MSB-first 16-bit adaptive arithmetic range coder (`H`, `L`, `C`) with underflow renormalization.
//! - Nine persistent adaptive probability models (`m0`..`m3` literal quadrants, `m4` 3-byte match
//!   slots, `m5` 4-byte match slots, `m6len` + `m6pos` variable-length match slots, and `m7`
//!   7-way selector) with two-tier `shiftsleft` frequency decay and descending frequency sort.
//! - Exact deferred extra-bit stream splicing (`16 + arithmetic_shifts`) so compressed frames
//!   interoperate bit-identically with `cabextract` (`libmspack`), `7z`, and Windows `expand.exe`.
//! - Persistent sliding history window ($2^{10}$ to $2^{21}$ bytes) across `CFDATA` frames within a `CFFOLDER`.

use crate::error::{MsiError, Result};

/// Minimum allowed Quantum window size in bits ($2^{10} = 1024$ bytes).
pub const QUANTUM_MIN_WINDOW_BITS: u8 = 10;
/// Maximum allowed Quantum window size in bits ($2^{21} = 2097152$ bytes).
pub const QUANTUM_MAX_WINDOW_BITS: u8 = 21;
/// Default Quantum window size in bits ($2^{15} = 32768$ bytes).
pub const QUANTUM_DEFAULT_WINDOW_BITS: u8 = 15;

/// Cumulative frequency threshold triggering adaptive model rescaling (`> 3800`).
const MODEL_RESCALE_LIMIT: u16 = 3800;

/// Extra bits count for each of the 27 variable-length match slots (`selector == 6`).
const LENGTH_EXTRA_BITS: [u8; 27] = [
    0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

/// Base length offset above `5` for each of the 27 variable-length match slots (`selector == 6`).
const LENGTH_BASE_OFFSET: [usize; 27] = [
    0, 1, 2, 3, 4, 5, 6, 8, 10, 12, 14, 18, 22, 26, 30, 38, 46, 54, 62, 78, 94, 110, 126, 158, 190,
    222, 254,
];

/// Computes `(base_offset, extra_bits)` for a Quantum position slot (`0..42`).
///
/// # Arguments
///
/// * `slot` - Position slot index (`0..42`).
///
/// # Returns
///
/// Tuple `(base_offset, extra_bits)` where 1-based match distance is `base_offset + extra + 1`.
const fn position_slot_params(slot: u8) -> (usize, u8) {
    if slot < 2 {
        (slot as usize, 0)
    } else {
        let extra = (slot >> 1).saturating_sub(1);
        let base = (2_usize | ((slot & 1) as usize)) << extra;
        (base, extra)
    }
}

/// Finds `(slot, extra_val, extra_bits)` encoding zero-based `dist_minus_1` within `max_slots`.
///
/// # Arguments
///
/// * `dist_minus_1` - Zero-based lookback distance (`match_offset - 1`).
/// * `max_slots` - Number of position slots available in the target match model.
///
/// # Returns
///
/// Tuple `(slot, extra_val, extra_bits)` representing `dist_minus_1`.
const fn encode_position_slot(dist_minus_1: usize, max_slots: u8) -> (u8, usize, u8) {
    let mut slot = max_slots.saturating_sub(1);
    while slot > 0 {
        let (base, extra) = position_slot_params(slot);
        if dist_minus_1 >= base {
            return (slot, dist_minus_1.saturating_sub(base), extra);
        }
        slot = slot.saturating_sub(1);
    }
    (0, 0, 0)
}

/// Adaptive frequency model used by the Quantum arithmetic coder (`qtmd_model`).
#[derive(Debug, Clone)]
struct QuantumModel {
    /// Alphabet cardinality.
    entries: usize,
    /// Remaining fast-halving rescales before full frequency decay + sort.
    shifts_left: u8,
    /// Frequency-sorted symbol table (`0..=entries`).
    syms: Vec<u16>,
    /// Decreasing cumulative frequency table (`cumfreq[0] == total`, `cumfreq[entries] == 0`).
    cumfreq: Vec<u16>,
}

impl QuantumModel {
    /// Creates an initialized [`QuantumModel`] with uniform unit symbol frequencies.
    ///
    /// # Arguments
    ///
    /// * `entries` - Number of active symbols in the model.
    ///
    /// # Returns
    ///
    /// Initialized [`QuantumModel`].
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Quantum model alphabet sizes never exceed 64 symbols"
    )]
    fn new(entries: usize) -> Self {
        let mut syms = Vec::with_capacity(entries.saturating_add(1));
        let mut cumfreq = Vec::with_capacity(entries.saturating_add(1));
        for i in 0..=entries {
            syms.push(i as u16);
            cumfreq.push(entries.saturating_sub(i) as u16);
        }
        Self {
            entries,
            shifts_left: 4,
            syms,
            cumfreq,
        }
    }

    /// Resets the model to uniform initial frequencies and symbol order.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Quantum model alphabet sizes never exceed 64 symbols"
    )]
    fn reset(&mut self) {
        self.shifts_left = 4;
        for i in 0..=self.entries {
            crate::error::slice_set(&mut self.syms, i, i as u16);
            crate::error::slice_set(&mut self.cumfreq, i, self.entries.saturating_sub(i) as u16);
        }
    }

    /// Returns the total cumulative frequency (`cumfreq[0]`).
    ///
    /// # Returns
    ///
    /// Total cumulative weight across all symbols.
    fn total(&self) -> u32 {
        u32::from(self.cumfreq.first().copied().unwrap_or(1))
    }

    /// Locates the current table index for `sym` (`syms[idx] == sym`).
    ///
    /// # Arguments
    ///
    /// * `sym` - Raw symbol value to locate.
    ///
    /// # Returns
    ///
    /// Table index `idx` within `0..self.entries`.
    fn index_of(&self, sym: u16) -> usize {
        self.syms
            .get(..self.entries)
            .unwrap_or_default()
            .iter()
            .position(|&s| s == sym)
            .unwrap_or(0)
    }

    /// Looks up the symbol entry covering scaled cumulative count `symf`.
    ///
    /// # Arguments
    ///
    /// * `symf` - Target cumulative frequency value (`0..total`).
    ///
    /// # Returns
    ///
    /// Tuple `(table_idx, symbol, cum_high, cum_low)`.
    fn decode_lookup(&self, symf: u16) -> (usize, u16, u32, u32) {
        let mut idx = 0_usize;
        while idx.saturating_add(1) < self.entries {
            let next_cf = self
                .cumfreq
                .get(idx.saturating_add(1))
                .copied()
                .unwrap_or(0);
            if symf >= next_cf {
                break;
            }
            idx = idx.saturating_add(1);
        }
        let sym = self.syms.get(idx).copied().unwrap_or(0);
        let hi = u32::from(self.cumfreq.get(idx).copied().unwrap_or(1));
        let lo = u32::from(
            self.cumfreq
                .get(idx.saturating_add(1))
                .copied()
                .unwrap_or(0),
        );
        (idx, sym, hi, lo)
    }

    /// Increments cumulative weights for `idx` by `8` and performs Quantum two-tier rescaling when `cumfreq[0] > 3800`.
    ///
    /// # Arguments
    ///
    /// * `idx` - Model table index (`0..self.entries`) that was just coded.
    fn update(&mut self, idx: usize) {
        for j in 0..=idx {
            let cur = self.cumfreq.get(j).copied().unwrap_or(0);
            crate::error::slice_set(&mut self.cumfreq, j, cur.saturating_add(8));
        }

        if self.cumfreq.first().copied().unwrap_or(0) > MODEL_RESCALE_LIMIT {
            self.shifts_left = self.shifts_left.saturating_sub(1);
            if self.shifts_left > 0 {
                let mut j = self.entries;
                while j > 0 {
                    j = j.saturating_sub(1);
                    let halved = self.cumfreq.get(j).copied().unwrap_or(0) >> 1;
                    let floor = self
                        .cumfreq
                        .get(j.saturating_add(1))
                        .copied()
                        .unwrap_or(0)
                        .saturating_add(1);
                    crate::error::slice_set(&mut self.cumfreq, j, halved.max(floor));
                }
            } else {
                self.shifts_left = 50;
                for j in 0..self.entries {
                    let hi = self.cumfreq.get(j).copied().unwrap_or(0);
                    let lo = self.cumfreq.get(j.saturating_add(1)).copied().unwrap_or(0);
                    let decayed = hi.saturating_sub(lo).saturating_add(1) >> 1;
                    crate::error::slice_set(&mut self.cumfreq, j, decayed);
                }
                for j in 0..self.entries.saturating_sub(1) {
                    for k in j.saturating_add(1)..self.entries {
                        let fj = self.cumfreq.get(j).copied().unwrap_or(0);
                        let fk = self.cumfreq.get(k).copied().unwrap_or(0);
                        if fj < fk {
                            crate::error::slice_set(&mut self.cumfreq, j, fk);
                            crate::error::slice_set(&mut self.cumfreq, k, fj);
                            let sj = self.syms.get(j).copied().unwrap_or(0);
                            let sk = self.syms.get(k).copied().unwrap_or(0);
                            crate::error::slice_set(&mut self.syms, j, sk);
                            crate::error::slice_set(&mut self.syms, k, sj);
                        }
                    }
                }
                crate::error::slice_set(&mut self.cumfreq, self.entries, 0);
                let mut j = self.entries;
                while j > 0 {
                    j = j.saturating_sub(1);
                    let f = self.cumfreq.get(j).copied().unwrap_or(0);
                    let below = self.cumfreq.get(j.saturating_add(1)).copied().unwrap_or(0);
                    crate::error::slice_set(&mut self.cumfreq, j, f.saturating_add(below));
                }
            }
        }
    }
}

/// Bundle of the nine persistent Quantum adaptive models shared across `CFDATA` frames in a `CFFOLDER`.
#[derive(Debug, Clone)]
struct QuantumModelSet {
    /// Literal quadrant models (`0x00..0x3F`, `0x40..0x7F`, `0x80..0xBF`, `0xC0..0xFF`).
    literals: [QuantumModel; 4],
    /// Position slot model for 3-byte matches (`selector == 4`).
    model4: QuantumModel,
    /// Position slot model for 4-byte matches (`selector == 5`).
    model5: QuantumModel,
    /// Position slot model for 5+-byte matches (`selector == 6`).
    model6_pos: QuantumModel,
    /// Length slot model for 5+-byte matches (`selector == 6`).
    model6_len: QuantumModel,
    /// Top-level 7-way selector model (`0..=3` literal quadrants, `4..=6` match classes).
    selector: QuantumModel,
}

impl QuantumModelSet {
    /// Creates a new [`QuantumModelSet`] sized for `window_bits`.
    ///
    /// # Arguments
    ///
    /// * `window_bits` - Sliding window exponent (`10..=21`).
    ///
    /// # Returns
    ///
    /// Initialized [`QuantumModelSet`].
    fn new(window_bits: u8) -> Self {
        let two_w = usize::from(window_bits).saturating_mul(2);
        Self {
            literals: [
                QuantumModel::new(64),
                QuantumModel::new(64),
                QuantumModel::new(64),
                QuantumModel::new(64),
            ],
            model4: QuantumModel::new(two_w.min(24)),
            model5: QuantumModel::new(two_w.min(36)),
            model6_pos: QuantumModel::new(two_w.min(42)),
            model6_len: QuantumModel::new(27),
            selector: QuantumModel::new(7),
        }
    }

    /// Resets all nine adaptive models to their initial folder-start state.
    fn reset(&mut self) {
        for lit in &mut self.literals {
            lit.reset();
        }
        self.model4.reset();
        self.model5.reset();
        self.model6_pos.reset();
        self.model6_len.reset();
        self.selector.reset();
    }
}

/// MSB-first bit reader with bounded trailing-zero lookahead for Quantum `CFDATA` frames.
struct QuantumBitReader<'a> {
    /// Compressed frame bytes.
    bytes: &'a [u8],
    /// Next byte index to load.
    byte_pos: usize,
    /// Current byte shift register.
    cur_byte: u8,
    /// Remaining unread bits in `cur_byte` (`0..=8`).
    bits_left: u8,
    /// Number of synthetic trailing zero bits consumed past `bytes.len()`.
    overread_bits: usize,
}

impl<'a> QuantumBitReader<'a> {
    /// Creates a new MSB-first [`QuantumBitReader`].
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw `CFDATA` payload slice.
    ///
    /// # Returns
    ///
    /// Initialized [`QuantumBitReader`].
    const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            byte_pos: 0,
            cur_byte: 0,
            bits_left: 0,
            overread_bits: 0,
        }
    }

    /// Reads `1` MSB-first bit, allowing up to 16 bits of arithmetic lookahead padding at end-of-frame.
    ///
    /// # Returns
    ///
    /// `0` or `1` bit value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] if more than 16 bits are read past `self.bytes`.
    fn read_bit(&mut self) -> Result<u32> {
        if self.bits_left == 0 {
            if let Some(&b) = self.bytes.get(self.byte_pos) {
                self.cur_byte = b;
                self.byte_pos = self.byte_pos.saturating_add(1);
                self.bits_left = 8;
            } else {
                self.overread_bits = self.overread_bits.saturating_add(1);
                if self.overread_bits > 16 {
                    return Err(MsiError::InvalidCabData {
                        reason: "Quantum bitstream truncated past lookahead window".to_string(),
                    });
                }
                return Ok(0);
            }
        }
        self.bits_left = self.bits_left.saturating_sub(1);
        Ok(u32::from((self.cur_byte >> self.bits_left) & 1))
    }

    /// Reads `count` MSB-first bits (`0..=20`) as an unsigned integer.
    ///
    /// # Arguments
    ///
    /// * `count` - Number of bits to read.
    ///
    /// # Returns
    ///
    /// Assembled unsigned integer value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] if the frame ends prematurely.
    fn read_bits(&mut self, count: u8) -> Result<usize> {
        let mut acc = 0_usize;
        for _ in 0..count {
            let bit = self.read_bit()? as usize;
            acc = (acc << 1) | bit;
        }
        Ok(acc)
    }
}

/// Per-frame Quantum 16-bit arithmetic decoder (`H`, `L`, `C`).
struct FrameRangeDecoder<'a> {
    /// Underlying MSB-first bit reader.
    reader: QuantumBitReader<'a>,
    /// Upper 16-bit interval bound.
    high: u32,
    /// Lower 16-bit interval bound.
    low: u32,
    /// Active 16-bit code register.
    code: u32,
}

impl<'a> FrameRangeDecoder<'a> {
    /// Initializes a [`FrameRangeDecoder`] by reading the initial 16-bit `C` value.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Compressed `CFDATA` payload.
    ///
    /// # Returns
    ///
    /// Initialized [`FrameRangeDecoder`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] if `bytes` is empty.
    fn new(bytes: &'a [u8]) -> Result<Self> {
        if bytes.is_empty() {
            return Err(MsiError::InvalidCabData {
                reason: "Empty Quantum bitstream".to_string(),
            });
        }
        let mut reader = QuantumBitReader::new(bytes);
        let code = u32::try_from(reader.read_bits(16)?).unwrap_or(0);
        Ok(Self {
            reader,
            high: 0xFFFF,
            low: 0,
            code,
        })
    }

    /// Decodes one symbol from `model`, renormalizes `[low, high]`, and updates `model`.
    ///
    /// # Arguments
    ///
    /// * `model` - Mutable [`QuantumModel`] to query and update.
    ///
    /// # Returns
    ///
    /// Decoded symbol value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] if bitstream reading overflows the frame.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Scaled cumulative count is bounded strictly below model.total() <= 3808"
    )]
    fn decode_symbol(&mut self, model: &mut QuantumModel) -> Result<u16> {
        let range = self.high.saturating_sub(self.low).saturating_add(1);
        let total = model.total();
        let symf = (self
            .code
            .saturating_sub(self.low)
            .saturating_add(1)
            .saturating_mul(total)
            .saturating_sub(1)
            .checked_div(range)
            .unwrap_or(0)) as u16;
        let (idx, sym, cum_hi, cum_lo) = model.decode_lookup(symf);

        self.high = self.low.saturating_add(
            cum_hi
                .saturating_mul(range)
                .checked_div(total)
                .unwrap_or(1)
                .saturating_sub(1),
        ) & 0xFFFF;
        self.low = self
            .low
            .saturating_add(cum_lo.saturating_mul(range).checked_div(total).unwrap_or(0))
            & 0xFFFF;

        loop {
            if (self.low & 0x8000) != (self.high & 0x8000) {
                if (self.low & 0x4000) != 0 && (self.high & 0x4000) == 0 {
                    self.code ^= 0x4000;
                    self.low &= 0x3FFF;
                    self.high |= 0x4000;
                } else {
                    break;
                }
            }
            self.low = (self.low << 1) & 0xFFFF;
            self.high = ((self.high << 1) | 1) & 0xFFFF;
            let bit = self.reader.read_bit()?;
            self.code = ((self.code << 1) | bit) & 0xFFFF;
        }

        model.update(idx);
        Ok(sym)
    }
}

/// Per-frame Quantum 16-bit arithmetic encoder with deferred raw extra-bit splicing.
struct FrameRangeEncoder {
    /// Upper 16-bit interval bound.
    high: u32,
    /// Lower 16-bit interval bound.
    low: u32,
    /// Pending opposite-polarity underflow bits.
    underflow: usize,
    /// Emitted arithmetic renormalization bits (`0` or `1`).
    arith_bits: Vec<u8>,
    /// Queued `(arith_shift_offset, extra_bits)` splices for match length/offset extra bits.
    extra_splices: Vec<(usize, Vec<u8>)>,
}

impl FrameRangeEncoder {
    /// Creates an initialized [`FrameRangeEncoder`] for a 32 KiB `CFDATA` frame.
    ///
    /// # Returns
    ///
    /// Fresh [`FrameRangeEncoder`].
    const fn new() -> Self {
        Self {
            high: 0xFFFF,
            low: 0,
            underflow: 0,
            arith_bits: Vec::new(),
            extra_splices: Vec::new(),
        }
    }

    /// Emits a primary bit followed by any queued opposite-polarity underflow bits.
    ///
    /// # Arguments
    ///
    /// * `bit` - Leading bit (`0` or `1`).
    fn emit_bit(&mut self, bit: u8) {
        self.arith_bits.push(bit);
        while self.underflow > 0 {
            self.arith_bits.push(bit ^ 1);
            self.underflow = self.underflow.saturating_sub(1);
        }
    }

    /// Encodes `sym` using `model`, renormalizes `[low, high]`, and updates `model`.
    ///
    /// # Arguments
    ///
    /// * `model` - Mutable [`QuantumModel`] to query and update.
    /// * `sym` - Symbol value (`0..model.entries`).
    fn encode_symbol(&mut self, model: &mut QuantumModel, sym: u16) {
        let idx = model.index_of(sym);
        let range = self.high.saturating_sub(self.low).saturating_add(1);
        let total = model.total();
        let cum_hi = u32::from(model.cumfreq.get(idx).copied().unwrap_or(1));
        let cum_lo = u32::from(
            model
                .cumfreq
                .get(idx.saturating_add(1))
                .copied()
                .unwrap_or(0),
        );

        self.high = self.low.saturating_add(
            cum_hi
                .saturating_mul(range)
                .checked_div(total)
                .unwrap_or(1)
                .saturating_sub(1),
        ) & 0xFFFF;
        self.low = self
            .low
            .saturating_add(cum_lo.saturating_mul(range).checked_div(total).unwrap_or(0))
            & 0xFFFF;

        loop {
            if (self.low & 0x8000) == (self.high & 0x8000) {
                let lead = u8::from((self.low & 0x8000) != 0);
                self.emit_bit(lead);
                self.low = (self.low << 1) & 0xFFFF;
                self.high = ((self.high << 1) | 1) & 0xFFFF;
            } else if (self.low & 0x4000) != 0 && (self.high & 0x4000) == 0 {
                self.underflow = self.underflow.saturating_add(1);
                self.low = ((self.low & 0x3FFF) << 1) & 0xFFFF;
                self.high = (((self.high | 0x4000) << 1) | 1) & 0xFFFF;
            } else {
                break;
            }
        }

        model.update(idx);
    }

    /// Schedules `count` MSB-first raw extra bits (`value`) at the exact decoder read point (`16 + shifts`).
    ///
    /// # Arguments
    ///
    /// * `value` - Unsigned extra-bits integer.
    /// * `count` - Number of raw bits (`0..=20`).
    fn queue_extra_bits(&mut self, value: usize, count: u8) {
        if count == 0 {
            return;
        }
        let splice_pos = 16_usize
            .saturating_add(self.arith_bits.len())
            .saturating_add(self.underflow);
        let mut bits = Vec::with_capacity(usize::from(count));
        let mut shift = count;
        while shift > 0 {
            shift = shift.saturating_sub(1);
            bits.push(u8::from(((value >> shift) & 1) != 0));
        }
        self.extra_splices.push((splice_pos, bits));
    }

    /// Flushes the final range disambiguation bits, splices queued raw extra bits, and packs MSB-first bytes.
    ///
    /// # Returns
    ///
    /// Serialized `CFDATA` Quantum bitstream bytes.
    fn finish(mut self) -> Vec<u8> {
        self.underflow = self.underflow.saturating_add(1);
        let final_bit = u8::from((self.low & 0x4000) != 0);
        self.emit_bit(final_bit);
        self.arith_bits
            .resize(self.arith_bits.len().saturating_add(16), 0);

        let mut merged = Vec::with_capacity(self.arith_bits.len().saturating_add(64));
        let mut cursor = 0_usize;
        for (ins_pos, ebits) in self.extra_splices {
            while cursor < ins_pos {
                merged.push(self.arith_bits.get(cursor).copied().unwrap_or(0));
                cursor = cursor.saturating_add(1);
            }
            merged.extend_from_slice(&ebits);
        }
        if let Some(tail) = self.arith_bits.get(cursor..) {
            merged.extend_from_slice(tail);
        }
        while merged.len() % 8 != 0 {
            merged.push(0);
        }

        let mut out = Vec::with_capacity(merged.len() / 8);
        let mut bit_idx = 0_usize;
        while bit_idx < merged.len() {
            let mut byte = 0_u8;
            for k in 0..8_usize {
                let b = merged.get(bit_idx.saturating_add(k)).copied().unwrap_or(0);
                byte = (byte << 1) | b;
            }
            out.push(byte);
            bit_idx = bit_idx.saturating_add(8);
        }
        out
    }
}

/// Stateful Cabinet Quantum decompressor maintaining history window and adaptive models across `CFDATA` blocks.
#[derive(Debug, Clone)]
pub struct QuantumDecompressor {
    /// Circular history window of length `1 << window_bits`.
    window: Vec<u8>,
    /// Current write cursor inside `window`.
    window_pos: usize,
    /// Cumulative uncompressed bytes decoded in the active `CFFOLDER`.
    total_written: usize,
    /// Nine persistent Quantum adaptive models.
    models: QuantumModelSet,
}

impl Default for QuantumDecompressor {
    /// Creates a [`QuantumDecompressor`] with the default 32 KiB (`window_bits = 15`) window.
    ///
    /// # Returns
    ///
    /// Default [`QuantumDecompressor`].
    fn default() -> Self {
        Self {
            window: vec![0; 1 << QUANTUM_DEFAULT_WINDOW_BITS],
            window_pos: 0,
            total_written: 0,
            models: QuantumModelSet::new(QUANTUM_DEFAULT_WINDOW_BITS),
        }
    }
}

impl QuantumDecompressor {
    /// Creates a new [`QuantumDecompressor`] for the specified window exponent (`10..=21`).
    ///
    /// # Arguments
    ///
    /// * `window_bits` - Sliding window size exponent (`10..=21`, representing `1 << window_bits` bytes).
    ///
    /// # Returns
    ///
    /// Initialized [`QuantumDecompressor`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] if `window_bits` is outside `10..=21`.
    pub fn new(window_bits: u8) -> Result<Self> {
        if !(QUANTUM_MIN_WINDOW_BITS..=QUANTUM_MAX_WINDOW_BITS).contains(&window_bits) {
            return Err(MsiError::InvalidCabData {
                reason: format!(
                    "Quantum window_bits {window_bits} out of valid range [{QUANTUM_MIN_WINDOW_BITS}, {QUANTUM_MAX_WINDOW_BITS}]"
                ),
            });
        }
        Ok(Self {
            window: vec![0; 1 << window_bits],
            window_pos: 0,
            total_written: 0,
            models: QuantumModelSet::new(window_bits),
        })
    }

    /// Resets sliding window history and all nine adaptive models at a `CFFOLDER` boundary.
    pub fn reset(&mut self) {
        self.window.fill(0);
        self.window_pos = 0;
        self.total_written = 0;
        self.models.reset();
    }

    /// Appends a decoded byte into both `output` and the circular history `window`.
    ///
    /// # Arguments
    ///
    /// * `output` - Current block output buffer.
    /// * `byte` - Decoded uncompressed byte.
    fn push_byte(&mut self, output: &mut Vec<u8>, byte: u8) {
        let mask = self.window.len().saturating_sub(1);
        output.push(byte);
        crate::error::slice_set(&mut self.window, self.window_pos, byte);
        self.window_pos = self.window_pos.saturating_add(1) & mask;
        self.total_written = self.total_written.saturating_add(1);
    }

    /// Decompresses a single `CFDATA` Quantum block into `uncompressed_len` bytes.
    ///
    /// # Arguments
    ///
    /// * `compressed` - Raw `CFDATA` compressed payload slice.
    /// * `uncompressed_len` - Expected uncompressed byte length for this block.
    ///
    /// # Returns
    ///
    /// Decompressed byte vector of length `uncompressed_len`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] if the bitstream is empty, truncated, or contains an out-of-history match offset.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Decoded literal quadrant symbols fit in u8"
    )]
    pub fn decompress_block(
        &mut self,
        compressed: &[u8],
        uncompressed_len: usize,
    ) -> Result<Vec<u8>> {
        if uncompressed_len == 0 {
            return Ok(Vec::new());
        }

        let mut dec = FrameRangeDecoder::new(compressed)?;
        let mut output = Vec::with_capacity(uncompressed_len);
        let window_size = self.window.len();
        let mask = window_size.saturating_sub(1);

        while output.len() < uncompressed_len {
            let sel = usize::from(dec.decode_symbol(&mut self.models.selector)?);
            if sel < 4 {
                let sub = crate::error::slice_get_mut(&mut self.models.literals, sel)?;
                let low6 = dec.decode_symbol(sub)? as u8;
                let byte = ((sel as u8) << 6) | (low6 & 0x3F);
                self.push_byte(&mut output, byte);
            } else {
                let (match_len, slot) = match sel {
                    4 => (3_usize, dec.decode_symbol(&mut self.models.model4)? as u8),
                    5 => (4_usize, dec.decode_symbol(&mut self.models.model5)? as u8),
                    _ => {
                        let lslot = usize::from(dec.decode_symbol(&mut self.models.model6_len)?);
                        let lbase = LENGTH_BASE_OFFSET.get(lslot).copied().unwrap_or(0);
                        let lextra_bits = LENGTH_EXTRA_BITS.get(lslot).copied().unwrap_or(0);
                        let lextra = dec.reader.read_bits(lextra_bits)?;
                        let pslot = dec.decode_symbol(&mut self.models.model6_pos)? as u8;
                        (5_usize.saturating_add(lbase).saturating_add(lextra), pslot)
                    }
                };

                let (pbase, pextra_bits) = position_slot_params(slot);
                let pextra = dec.reader.read_bits(pextra_bits)?;
                let match_offset = pbase.saturating_add(pextra).saturating_add(1);
                let avail = self.total_written.min(window_size);
                if match_offset > avail {
                    return Err(MsiError::InvalidCabData {
                        reason: format!(
                            "Invalid Quantum match offset {match_offset} exceeds available history {avail}"
                        ),
                    });
                }

                for _ in 0..match_len {
                    if output.len() >= uncompressed_len {
                        break;
                    }
                    let src_idx = self
                        .window_pos
                        .wrapping_add(window_size)
                        .wrapping_sub(match_offset)
                        & mask;
                    let b = self.window.get(src_idx).copied().unwrap_or(0);
                    self.push_byte(&mut output, b);
                }
            }
        }

        Ok(output)
    }
}

/// Stateful Cabinet Quantum compressor maintaining sliding history and adaptive models across `CFDATA` frames.
#[derive(Debug, Clone)]
pub struct QuantumCompressor {
    /// Sliding window exponent (`10..=21`).
    window_bits: u8,
    /// Accumulated folder history (capped to `2 * window_size` with sliding compaction).
    history: Vec<u8>,
    /// Nine persistent Quantum adaptive models.
    models: QuantumModelSet,
}

impl Default for QuantumCompressor {
    /// Creates a [`QuantumCompressor`] with the default 32 KiB (`window_bits = 15`) window.
    ///
    /// # Returns
    ///
    /// Default [`QuantumCompressor`].
    fn default() -> Self {
        Self {
            window_bits: QUANTUM_DEFAULT_WINDOW_BITS,
            history: Vec::new(),
            models: QuantumModelSet::new(QUANTUM_DEFAULT_WINDOW_BITS),
        }
    }
}

impl QuantumCompressor {
    /// Creates a new [`QuantumCompressor`] for the specified window exponent (`10..=21`).
    ///
    /// # Arguments
    ///
    /// * `window_bits` - Sliding window size exponent (`10..=21`, representing `1 << window_bits` bytes).
    ///
    /// # Returns
    ///
    /// Initialized [`QuantumCompressor`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] if `window_bits` is outside `10..=21`.
    pub fn new(window_bits: u8) -> Result<Self> {
        if !(QUANTUM_MIN_WINDOW_BITS..=QUANTUM_MAX_WINDOW_BITS).contains(&window_bits) {
            return Err(MsiError::InvalidCabData {
                reason: format!(
                    "Quantum window_bits {window_bits} out of valid range [{QUANTUM_MIN_WINDOW_BITS}, {QUANTUM_MAX_WINDOW_BITS}]"
                ),
            });
        }
        Ok(Self {
            window_bits,
            history: Vec::new(),
            models: QuantumModelSet::new(window_bits),
        })
    }

    /// Searches the sliding window (up to 2048 bytes back within `1 << window_bits`) for the longest match (`3..=259`).
    ///
    /// # Arguments
    ///
    /// * `pos` - Current global index inside `self.history`.
    /// * `end` - Exclusive end index of the current `CFDATA` frame inside `self.history`.
    ///
    /// # Returns
    ///
    /// Tuple `(best_length, best_distance)` (`best_length < 3` when no match exists).
    fn find_match(&self, pos: usize, end: usize) -> (usize, usize) {
        let max_len = end.saturating_sub(pos).min(259);
        if max_len < 3 || pos == 0 {
            return (0, 1);
        }
        let window_limit = (1_usize << self.window_bits).min(2048);
        let search_start = pos.saturating_sub(window_limit);
        let b0 = self.history.get(pos).copied().unwrap_or(0);
        let b1 = self
            .history
            .get(pos.saturating_add(1))
            .copied()
            .unwrap_or(0);
        let b2 = self
            .history
            .get(pos.saturating_add(2))
            .copied()
            .unwrap_or(0);

        let mut best_len = 0_usize;
        let mut best_dist = 1_usize;
        let mut cand = pos;
        while cand > search_start {
            cand = cand.saturating_sub(1);
            if self.history.get(cand).copied() == Some(b0)
                && self.history.get(cand.saturating_add(1)).copied() == Some(b1)
                && self.history.get(cand.saturating_add(2)).copied() == Some(b2)
            {
                let mut ml = 3_usize;
                while ml < max_len
                    && self.history.get(cand.saturating_add(ml))
                        == self.history.get(pos.saturating_add(ml))
                {
                    ml = ml.saturating_add(1);
                }
                if ml > best_len {
                    best_len = ml;
                    best_dist = pos.saturating_sub(cand);
                    if best_len == max_len {
                        break;
                    }
                }
            }
        }
        (best_len, best_dist)
    }

    /// Compresses a single `CFDATA` chunk (up to 32 KiB) into a spec-compliant Quantum bitstream.
    ///
    /// Updates internal adaptive models and sliding history so consecutive `CFDATA` blocks in the
    /// same `CFFOLDER` maintain continuous dictionary and entropy state.
    ///
    /// # Arguments
    ///
    /// * `input` - Raw uncompressed frame slice.
    ///
    /// # Returns
    ///
    /// Compressed Quantum frame bytes.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Quantum selector and slot indices never exceed 64"
    )]
    pub fn compress(&mut self, input: &[u8]) -> Vec<u8> {
        if input.is_empty() {
            return Vec::new();
        }

        let window_size = 1_usize << self.window_bits;
        if self.history.len() > window_size.saturating_mul(2) {
            let keep_from = self.history.len().saturating_sub(window_size);
            self.history.drain(..keep_from);
        }

        let frame_start = self.history.len();
        self.history.extend_from_slice(input);
        let frame_end = self.history.len();

        let m4_slots = u8::try_from(self.models.model4.entries).unwrap_or(24);
        let m5_slots = u8::try_from(self.models.model5.entries).unwrap_or(36);
        let m6p_slots = u8::try_from(self.models.model6_pos.entries).unwrap_or(42);
        let mut enc = FrameRangeEncoder::new();
        let mut pos = frame_start;

        while pos < frame_end {
            let (ml, dist) = self.find_match(pos, frame_end);
            let dm1 = dist.saturating_sub(1);

            if ml == 3 {
                enc.encode_symbol(&mut self.models.selector, 4);
                let (slot, ex, eb) = encode_position_slot(dm1, m4_slots);
                enc.encode_symbol(&mut self.models.model4, u16::from(slot));
                enc.queue_extra_bits(ex, eb);
                pos = pos.saturating_add(3);
            } else if ml == 4 {
                enc.encode_symbol(&mut self.models.selector, 5);
                let (slot, ex, eb) = encode_position_slot(dm1, m5_slots);
                enc.encode_symbol(&mut self.models.model5, u16::from(slot));
                enc.queue_extra_bits(ex, eb);
                pos = pos.saturating_add(4);
            } else if ml >= 5 {
                enc.encode_symbol(&mut self.models.selector, 6);
                let lrem = ml.saturating_sub(5);
                let mut lslot = 26_usize;
                if lrem < 254 {
                    let mut s = 25_usize;
                    loop {
                        if lrem >= LENGTH_BASE_OFFSET.get(s).copied().unwrap_or(0) {
                            lslot = s;
                            break;
                        }
                        s = s.saturating_sub(1);
                    }
                }
                enc.encode_symbol(&mut self.models.model6_len, lslot as u16);
                let lbase = LENGTH_BASE_OFFSET.get(lslot).copied().unwrap_or(0);
                let leb = LENGTH_EXTRA_BITS.get(lslot).copied().unwrap_or(0);
                enc.queue_extra_bits(lrem.saturating_sub(lbase), leb);

                let (pslot, pex, peb) = encode_position_slot(dm1, m6p_slots);
                enc.encode_symbol(&mut self.models.model6_pos, u16::from(pslot));
                enc.queue_extra_bits(pex, peb);
                pos = pos.saturating_add(ml);
            } else {
                let byte = self.history.get(pos).copied().unwrap_or(0);
                let sel = u16::from(byte >> 6);
                enc.encode_symbol(&mut self.models.selector, sel);
                let [lit0, lit1, lit2, lit3] = &mut self.models.literals;
                let sub = match sel {
                    0 => lit0,
                    1 => lit1,
                    2 => lit2,
                    _ => lit3,
                };
                enc.encode_symbol(sub, u16::from(byte & 0x3F));
                pos = pos.saturating_add(1);
            }
        }

        enc.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies window-bit bounds validation (`10..=21`) and `Default` constructors.
    #[test]
    fn test_quantum_window_bounds_and_defaults() -> Result<()> {
        crate::check!(QuantumCompressor::new(9).is_err());
        crate::check!(QuantumCompressor::new(22).is_err());
        crate::check!(QuantumDecompressor::new(9).is_err());
        crate::check!(QuantumDecompressor::new(22).is_err());

        let mut comp = QuantumCompressor::default();
        let mut decomp = QuantumDecompressor::default();
        crate::check!(comp.compress(b"").is_empty());
        crate::check!(decomp.decompress_block(b"", 0)?.is_empty());
        crate::check!(decomp.decompress_block(b"", 8).is_err());
        crate::check!(decomp.decompress_block(&[0x00], 8).is_err());
        Ok(())
    }

    /// Verifies single-frame and multi-frame (>64 KiB) round-trip across all 4 literal quadrants,
    /// 3-byte / 4-byte / 5..=259-byte matches, history compaction, and both model rescale tiers.
    #[test]
    fn test_quantum_multiframe_matches_and_rescaling() -> Result<()> {
        let mut payload = Vec::with_capacity(80_000);
        // Exercise all 4 literal quadrants (0x00..0xFF) + two-tier model rescaling (> 3800 * 4 symbols)
        for i in 0..70_000_usize {
            let b = if i % 19 == 0 {
                0xAA
            } else {
                u8::try_from((i.wrapping_mul(37).wrapping_add(i >> 4)) & 0xFF).unwrap_or(0)
            };
            payload.push(b);
        }
        // Exercise exact 3-byte, 4-byte, 5-byte, medium, and maximum 259-byte matches + slot 0 distance 1
        payload.extend_from_slice(b"XYZ_ABC_1_ABC_2_ABCD_3_ABCD_4_ABCDE_5_ABCDE_");
        payload.extend_from_slice(&[0x5A; 600]);

        let mut comp = QuantumCompressor::new(10)?;
        let mut decomp = QuantumDecompressor::new(10)?;
        let mut restored = Vec::with_capacity(payload.len());

        let mut off = 0_usize;
        while off < payload.len() {
            let end = off.saturating_add(32_768).min(payload.len());
            let chunk = payload.get(off..end).unwrap_or_default();
            let cblock = comp.compress(chunk);
            let ublock = decomp.decompress_block(&cblock, chunk.len())?;
            restored.extend_from_slice(&ublock);
            off = end;
        }
        crate::check_eq!(restored, payload);

        // Exercise partial match truncation at block end + reset()
        decomp.reset();
        let mut comp2 = QuantumCompressor::new(15)?;
        let sample = b"123456789012345678901234567890";
        let csample = comp2.compress(sample);
        let mut decomp15 = QuantumDecompressor::new(15)?;
        let partial = decomp15.decompress_block(&csample, 15)?;
        crate::check_eq!(partial.as_slice(), &sample[..15]);
        Ok(())
    }

    /// Verifies error reporting on truncated extra-bit streams and out-of-history match offsets.
    #[test]
    fn test_quantum_corrupt_bitstream_and_oob_offset() -> Result<()> {
        // Construct a frame whose first symbol is selector 4 (3-byte match at history=0 -> OOB offset!)
        let mut mset = QuantumModelSet::new(10);
        let mut fenc = FrameRangeEncoder::new();
        fenc.encode_symbol(&mut mset.selector, 4);
        fenc.encode_symbol(&mut mset.model4, 2);
        fenc.queue_extra_bits(0, 0);
        let oob_frame = fenc.finish();

        let mut dec = QuantumDecompressor::new(10)?;
        crate::check!(dec.decompress_block(&oob_frame, 3).is_err());

        // Construct a truncated 2-byte frame asked to decode 500 symbols (exhausts 16-bit lookahead)
        let mut dec2 = QuantumDecompressor::new(10)?;
        crate::check!(dec2.decompress_block(&[0xFF, 0xFF], 500).is_err());

        // Exercise finish() when an extra-bit splice lands past initial arith_bits length
        let mut fenc_far = FrameRangeEncoder::new();
        fenc_far.extra_splices.push((40, vec![1, 0, 1]));
        let far_bytes = fenc_far.finish();
        crate::check!(!far_bytes.is_empty());

        // Exercise encode_position_slot distance 0 (slot 0)
        crate::check_eq!(encode_position_slot(0, 20), (0, 0, 0));
        Ok(())
    }
}
