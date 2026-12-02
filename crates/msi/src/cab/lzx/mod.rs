//! Microsoft LZX Data Compression format engine (`[MS-PATCH]` & Microsoft Cabinet SDK).
//!
//! Features:
//! - Sliding history window ($2^{15}$ = 32KB to $2^{21}$ = 2MB circular buffer).
//! - Intel 80x86 `0xE8` call-translation preprocessing and reversal with per-folder 33-bit filesize header.
//! - MSB-first 16-bit little-endian word-aligned bitstream reader and writer.
//! - Canonical prefix tree decoder and encoder with Kraft-McMillan validation.
//! - Separate 20-element 4-bit pre-trees for Main literals (`0..256`), Main matches (`256..`), and Length (`0..249`).
//! - Block Type 1 (Verbatim), Block Type 2 (Aligned Offset), and Block Type 3 (Uncompressed) support across multi-frame `CFDATA` streams.
//! - Repeated match offset maintenance (`R0`, `R1`, `R2`) across consecutive `CFDATA` frames.

pub mod decoder;
pub mod encoder;
pub mod huffman;

pub use self::decoder::LzxBitReader;
pub use self::encoder::LzxBitWriter;
pub use self::huffman::{compute_huffman_lengths, decode_tree_lengths, HuffmanTree};

use crate::error::{MsiError, Result};

/// Minimum LZX window bits (15 -> 32KB).
pub const LZX_MIN_WINDOW_BITS: u8 = 15;

/// Maximum LZX window bits (21 -> 2MB).
pub const LZX_MAX_WINDOW_BITS: u8 = 21;

/// Default E8 translation file size boundary (`12_000_000`, matching Microsoft `makecab.exe`).
pub const E8_DEFAULT_FILE_SIZE: i32 = 12_000_000;

/// Number of pre-tree symbols used to encode delta code lengths.
pub const LZX_PRE_TREE_NUM_SYMBOLS: usize = 20;

/// Number of aligned offset tree symbols used in Type 2 blocks.
pub const LZX_ALIGNED_TREE_NUM_SYMBOLS: usize = 8;

/// Number of secondary match length tree symbols.
pub const LZX_NUM_SECONDARY_LENGTHS: usize = 249;

/// Minimum match length supported in LZX.
pub const LZX_MIN_MATCH: usize = 2;

/// Maximum match length supported in LZX (`2 + 7 + 248 = 257`).
pub const LZX_MAX_MATCH: usize = 257;

/// Hash table size for 3-byte LZ match finder ($2^{15}$).
pub(crate) const LZX_HASH_SIZE: usize = 32_768;

/// Returns the number of position slots corresponding to the given window size in bits.
///
/// # Arguments
///
/// * `window_bits` - Window size exponent ($15..=21$).
///
/// # Returns
///
/// Position slot count (`30..=50`).
#[must_use]
pub const fn num_position_slots(window_bits: u8) -> usize {
    match window_bits {
        15 => 30,
        16 => 32,
        17 => 34,
        18 => 36,
        19 => 38,
        20 => 42,
        _ => 50,
    }
}

/// Returns the number of extra bits (`0..=17`) required for a given LZX position slot.
///
/// Per `[MS-PATCH]` Section 2.2.1, slots `0..4` use `0` extra bits, slots `4..36` use
/// `(slot / 2) - 1` extra bits (`1..=16`), and slots `>= 36` are capped at `17` extra bits.
///
/// # Arguments
///
/// * `slot` - Position slot index.
///
/// # Returns
///
/// Number of extra bits (`0..=17`).
#[must_use]
pub const fn slot_extra_bits(slot: usize) -> u8 {
    if slot < 4 {
        0
    } else if slot < 36 {
        let extra = (slot / 2).saturating_sub(1);
        extra.to_le_bytes()[0]
    } else {
        17
    }
}

/// Returns the base offset associated with a given LZX position slot.
///
/// # Arguments
///
/// * `slot` - Position slot index (`0..=50`).
///
/// # Returns
///
/// Base offset integer.
#[must_use]
pub const fn slot_base_offset(slot: usize) -> u32 {
    if slot < 4 {
        let b = slot.to_le_bytes();
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else if slot < 36 {
        let half = (slot / 2).saturating_sub(1);
        let base_val = 2 | (slot & 1);
        let b = base_val.to_le_bytes();
        let base = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        base << half
    } else {
        let past_36 = slot.saturating_sub(36);
        let b = past_36.to_le_bytes();
        let idx = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        0x0004_0000_u32.saturating_add(idx.saturating_mul(0x0002_0000))
    }
}

/// Translates Intel 80x86 `0xE8` relative call addresses to/from absolute offsets using an explicit `file_size`.
///
/// Implements `[MS-PATCH]` Section 2.2.8 Intel 80x86 Call Translation.
///
/// # Arguments
///
/// * `data` - Frame byte buffer to transform in-place.
/// * `current_file_offset` - Starting uncompressed byte offset of this frame.
/// * `file_size` - Translation modulus from the LZX 33-bit header.
/// * `decode` - `true` for decoding/reversal, `false` for compression preprocessing.
pub fn e8_translate_with_size(
    data: &mut [u8],
    current_file_offset: usize,
    file_size: i32,
    decode: bool,
) {
    if data.len() <= 10 || file_size <= 0 {
        return;
    }

    let limit = data.len().saturating_sub(10);
    let mut i = 0;
    while i < limit {
        if data.get(i).copied().unwrap_or_default() == 0xE8 {
            let offset = i.saturating_add(1);
            let current_pointer = i32::try_from(current_file_offset.saturating_add(i)).unwrap_or(0);
            let raw = i32::from_le_bytes([
                data.get(offset).copied().unwrap_or_default(),
                data.get(offset.saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
                data.get(offset.saturating_add(2))
                    .copied()
                    .unwrap_or_default(),
                data.get(offset.saturating_add(3))
                    .copied()
                    .unwrap_or_default(),
            ]);

            if decode {
                if raw >= current_pointer.saturating_neg() && raw < file_size {
                    let rel = if raw >= 0 {
                        raw.saturating_sub(current_pointer)
                    } else {
                        raw.saturating_add(file_size)
                    };
                    crate::error::slice_copy(
                        data,
                        offset..offset.saturating_add(4),
                        &rel.to_le_bytes(),
                    );
                }
            } else if raw >= current_pointer.saturating_neg() && raw < file_size {
                let abs = if raw < file_size.saturating_sub(current_pointer) {
                    raw.saturating_add(current_pointer)
                } else {
                    raw.saturating_sub(file_size)
                };
                crate::error::slice_copy(
                    data,
                    offset..offset.saturating_add(4),
                    &abs.to_le_bytes(),
                );
            }
            i = i.saturating_add(5);
        } else {
            i = i.saturating_add(1);
        }
    }
}

/// Translates Intel 80x86 `0xE8` relative call addresses using [`E8_DEFAULT_FILE_SIZE`].
///
/// # Arguments
///
/// * `data` - Byte buffer to transform in-place.
/// * `current_file_offset` - Current position in uncompressed file stream.
/// * `decode` - `true` for decoding/reversal, `false` for compression preprocessing.
pub fn e8_translate(data: &mut [u8], current_file_offset: usize, decode: bool) {
    e8_translate_with_size(data, current_file_offset, E8_DEFAULT_FILE_SIZE, decode);
}

/// LZX decompressor and compressor state machine.
///
/// Tracks the circular sliding history window, active multi-frame block state, tree code lengths,
/// E8 header parameters, and the three repeated match offsets (`R0`, `R1`, `R2`).
#[derive(Debug, Clone)]
pub struct LzxState {
    /// Window size in bits (`15..=21`).
    pub window_bits: u8,
    /// Circular window size in bytes (`1 << window_bits`).
    pub window_size: usize,
    /// Sliding history circular buffer.
    pub window: Vec<u8>,
    /// Current write index in circular window.
    pub window_pos: usize,
    /// Repeat offset 0.
    pub r0: u32,
    /// Repeat offset 1.
    pub r1: u32,
    /// Repeat offset 2.
    pub r2: u32,
    /// Current uncompressed byte count processed so far.
    pub total_uncompressed_bytes: usize,
    /// Number of 32 KiB frames processed in the current folder.
    pub frames_processed: usize,
    /// Whether the per-folder E8 translation header has been read during decompression.
    pub header_read: bool,
    /// Whether the per-folder E8 translation header has been emitted during compression.
    pub header_written: bool,
    /// Per-folder E8 call-translation modulus (`0` disables E8 translation).
    pub intel_filesize: i32,
    /// Active LZX block type (`1` = Verbatim, `2` = Aligned Offset, `3` = Uncompressed).
    pub block_type: u8,
    /// Remaining uncompressed bytes in the active LZX block across `CFDATA` frames.
    pub block_remaining: usize,
    /// Active Main Huffman tree when a Type 1 or Type 2 block spans multiple `CFDATA` frames.
    pub active_main_tree: Option<HuffmanTree>,
    /// Active Length Huffman tree when a Type 1 or Type 2 block spans multiple `CFDATA` frames.
    pub active_sec_tree: Option<HuffmanTree>,
    /// Active Aligned Offset Huffman tree when a Type 2 block spans multiple `CFDATA` frames.
    pub active_aligned_tree: Option<HuffmanTree>,
    /// Main tree symbol code lengths persisted across blocks.
    pub main_tree_lengths: Vec<u8>,
    /// Secondary length tree symbol code lengths persisted across blocks.
    pub secondary_tree_lengths: Vec<u8>,
}

impl LzxState {
    /// Creates a new [`LzxState`] initialized for the specified window size.
    ///
    /// # Arguments
    ///
    /// * `window_bits` - Window size in bits (15 to 21).
    ///
    /// # Returns
    ///
    /// An initialized [`LzxState`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `window_bits` is not in `15..=21`.
    pub fn new(window_bits: u8) -> Result<Self> {
        if !(LZX_MIN_WINDOW_BITS..=LZX_MAX_WINDOW_BITS).contains(&window_bits) {
            return Err(MsiError::InvalidArgument {
                argument: "window_bits".to_string(),
                reason: format!("must be between {LZX_MIN_WINDOW_BITS} and {LZX_MAX_WINDOW_BITS}"),
            });
        }

        let window_size = 1usize << window_bits;
        let main_tree_size = num_position_slots(window_bits)
            .saturating_mul(8)
            .saturating_add(256);

        Ok(Self {
            window_bits,
            window_size,
            window: vec![0u8; window_size],
            window_pos: 0,
            r0: 1,
            r1: 1,
            r2: 1,
            total_uncompressed_bytes: 0,
            frames_processed: 0,
            header_read: false,
            header_written: false,
            intel_filesize: E8_DEFAULT_FILE_SIZE,
            block_type: 0,
            block_remaining: 0,
            active_main_tree: None,
            active_sec_tree: None,
            active_aligned_tree: None,
            main_tree_lengths: vec![0u8; main_tree_size],
            secondary_tree_lengths: vec![0u8; LZX_NUM_SECONDARY_LENGTHS],
        })
    }

    /// Resets the sliding window, active block state, tree code lengths, and repeat offsets.
    pub fn reset(&mut self) {
        self.window.fill(0);
        self.window_pos = 0;
        self.r0 = 1;
        self.r1 = 1;
        self.r2 = 1;
        self.total_uncompressed_bytes = 0;
        self.frames_processed = 0;
        self.header_read = false;
        self.header_written = false;
        self.intel_filesize = E8_DEFAULT_FILE_SIZE;
        self.block_type = 0;
        self.block_remaining = 0;
        self.active_main_tree = None;
        self.active_sec_tree = None;
        self.active_aligned_tree = None;
        self.main_tree_lengths.fill(0);
        self.secondary_tree_lengths.fill(0);
    }

    /// Compresses a block of data into an LZX uncompressed block (Block Type 3).
    ///
    /// # Arguments
    ///
    /// * `input` - Uncompressed data bytes (up to 32,768 bytes).
    ///
    /// # Returns
    ///
    /// Compressed LZX frame payload.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if `input` exceeds 32,768 bytes.
    pub fn compress_uncompressed_block(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        encoder::compress_uncompressed_block_inner(self, input)
    }

    /// Compresses a block of data into an LZX Block Type 1 (Verbatim) block.
    ///
    /// # Arguments
    ///
    /// * `input` - Uncompressed data bytes (up to 32,768 bytes).
    ///
    /// # Returns
    ///
    /// Compressed LZX frame payload.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if `input` exceeds 32,768 bytes.
    pub fn compress_verbatim_block(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        encoder::compress_verbatim_block_inner(self, input)
    }

    /// Compresses a block of data, automatically selecting between Verbatim (Type 1) and Uncompressed (Type 3).
    ///
    /// # Arguments
    ///
    /// * `input` - Uncompressed data bytes (up to 32,768 bytes).
    ///
    /// # Returns
    ///
    /// Compressed LZX frame payload.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if `input` exceeds 32,768 bytes.
    pub fn compress_block(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        encoder::compress_block_inner(self, input)
    }

    /// Decompresses an LZX `CFDATA` frame into uncompressed bytes.
    ///
    /// Supports Block Type 1 (Verbatim), Block Type 2 (Aligned), and Block Type 3 (Uncompressed),
    /// including single blocks spanning multiple 32 KiB `CFDATA` frames and multiple blocks per frame.
    ///
    /// # Arguments
    ///
    /// * `input` - Compressed LZX `CFDATA` bytes.
    /// * `expected_uncomp_len` - Uncompressed frame byte count from `CFDATA.cbUncomp`.
    ///
    /// # Returns
    ///
    /// Decompressed byte vector of length `expected_uncomp_len`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if the bitstream or block structure is invalid.
    pub fn decompress_block(
        &mut self,
        input: &[u8],
        expected_uncomp_len: usize,
    ) -> Result<Vec<u8>> {
        decoder::decompress_block_inner(self, input, expected_uncomp_len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests Intel 80x86 E8 call-translation forward and inverse roundtrip with both positive and negative jumps.
    #[test]
    fn test_e8_translation_roundtrip() {
        let mut original = vec![
            0x90, 0x90, // NOP, NOP
            0xE8, 0x10, 0x00, 0x00, 0x00, // CALL +0x10
            0x90, 0xE8, 0xF0, 0xFF, 0xFF, 0xFF, // CALL -0x10
            0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90,
        ];
        let original_copy = original.clone();

        e8_translate(&mut original, 1000, false);
        assert_ne!(original, original_copy);

        e8_translate(&mut original, 1000, true);
        assert_eq!(original, original_copy);

        let near_end_disp = E8_DEFAULT_FILE_SIZE - 10;
        let mut large_jump = Vec::new();
        large_jump.push(0xE8);
        large_jump.extend_from_slice(&near_end_disp.to_le_bytes());
        large_jump.extend_from_slice(&[0x90; 12]);
        let large_jump_copy = large_jump.clone();
        e8_translate(&mut large_jump, 500, false);
        assert_ne!(large_jump, large_jump_copy);
        e8_translate(&mut large_jump, 500, true);
        assert_eq!(large_jump, large_jump_copy);

        let mut short = vec![0xE8, 0x01];
        e8_translate(&mut short, 0, false);
        assert_eq!(short, vec![0xE8, 0x01]);

        let mut disabled = original_copy.clone();
        e8_translate_with_size(&mut disabled, 100, 0, false);
        assert_eq!(disabled, original_copy);
    }

    /// Tests [`LzxState`] creation, reset, and window bounds validation.
    #[test]
    fn test_lzx_state() -> Result<()> {
        crate::check!(LzxState::new(14).is_err());
        crate::check!(LzxState::new(22).is_err());

        let mut s = LzxState::new(16)?;
        crate::check_eq!(s.window_size, 65_536);
        crate::check_eq!(s.r0, 1);
        s.r0 = 100;
        s.reset();
        crate::check_eq!(s.r0, 1);
        Ok(())
    }

    /// Tests position slot extra bits and base offset tables across all window sizes (`15..=21`).
    #[test]
    fn test_position_slots() {
        assert_eq!(num_position_slots(15), 30);
        assert_eq!(num_position_slots(16), 32);
        assert_eq!(num_position_slots(17), 34);
        assert_eq!(num_position_slots(18), 36);
        assert_eq!(num_position_slots(19), 38);
        assert_eq!(num_position_slots(20), 42);
        assert_eq!(num_position_slots(21), 50);

        assert_eq!(slot_extra_bits(0), 0);
        assert_eq!(slot_extra_bits(3), 0);
        assert_eq!(slot_extra_bits(4), 1);
        assert_eq!(slot_extra_bits(5), 1);
        assert_eq!(slot_extra_bits(6), 2);
        assert_eq!(slot_extra_bits(35), 16);
        assert_eq!(slot_extra_bits(36), 17);
        assert_eq!(slot_extra_bits(49), 17);

        assert_eq!(slot_base_offset(0), 0);
        assert_eq!(slot_base_offset(1), 1);
        assert_eq!(slot_base_offset(4), 4);
        assert_eq!(slot_base_offset(5), 6);
        assert_eq!(slot_base_offset(6), 8);
        assert_eq!(slot_base_offset(36), 0x0004_0000);
        assert_eq!(slot_base_offset(49) + (1 << slot_extra_bits(49)), 1 << 21);
    }

    /// Tests canonical Huffman tree construction, single-symbol degenerate tree, and MSB-first decoding.
    #[test]
    fn test_huffman_tree_roundtrip() -> Result<()> {
        let lengths = [2, 1, 3, 3];
        let tree = HuffmanTree::from_lengths(&lengths)?;
        crate::check_eq!(tree.code_lengths(), &lengths);

        let codes = tree.canonical_codes();
        crate::check_eq!(codes.len(), 4);

        let mut writer = LzxBitWriter::new();
        writer.write_bits(0, 0);
        for &(c, l) in codes.iter().take(4) {
            writer.write_bits_msb(c, l);
        }
        let bytes = writer.into_bytes();

        let mut reader = LzxBitReader::new(&bytes);
        crate::check_eq!(reader.read_bits(0)?, 0);
        for expected in 0..4u16 {
            let dec = tree.decode_symbol(&mut reader)?;
            crate::check_eq!(dec, expected);
        }

        // Single-symbol LZX tree (length 1)
        let deg_tree = HuffmanTree::from_lengths(&[0, 0, 1, 0])?;
        let mut r_deg = LzxBitReader::new(&[0x00, 0x00]);
        crate::check_eq!(deg_tree.decode_symbol(&mut r_deg)?, 2);

        // compute_huffman_lengths edge cases: 0 symbols and 1 symbol
        crate::check_eq!(compute_huffman_lengths(&[0, 0, 0], 16), vec![0, 0, 0]);
        crate::check_eq!(compute_huffman_lengths(&[0, 5, 0], 16), vec![1, 1, 0]);
        crate::check_eq!(compute_huffman_lengths(&[7], 16), vec![1]);

        crate::check!(HuffmanTree::from_lengths(&[1, 1, 1]).is_err());
        crate::check!(HuffmanTree::from_lengths(&[17]).is_err());
        Ok(())
    }

    /// Tests LZX Type 1 (Verbatim) and Type 3 (Uncompressed) roundtrips including multi-frame windows.
    #[test]
    fn test_lzx_verbatim_and_uncompressed_roundtrip() -> Result<()> {
        let mut state = LzxState::new(21)?;
        let data = b"The quick brown fox jumps over the lazy dog. The quick brown fox jumps!";
        let comp = state.compress_verbatim_block(data)?;
        let mut decomp_state = LzxState::new(21)?;
        crate::check_eq!(decomp_state.decompress_block(&comp, data.len())?, data);
        crate::check_eq!(decomp_state.decompress_block(&[], 0)?, Vec::<u8>::new());

        // Even and odd length uncompressed blocks
        let mut u_state = LzxState::new(16)?;
        let even_data = b"Hello, Microsoft LZX uncompressed world!";
        let odd_data = b"Odd length LZX payload!";
        let comp_even = u_state.compress_uncompressed_block(even_data)?;
        let comp_odd = u_state.compress_uncompressed_block(odd_data)?;

        let mut u_dec = LzxState::new(16)?;
        crate::check_eq!(
            u_dec.decompress_block(&comp_even, even_data.len())?,
            even_data
        );
        crate::check_eq!(u_dec.decompress_block(&comp_odd, odd_data.len())?, odd_data);
        Ok(())
    }

    /// Tests LZX adaptive block compression, repeat offsets (`R0`, `R1`, `R2`), and long matches (`>= 9` and `257`).
    #[test]
    fn test_lzx_adaptive_repeat_and_max_match() -> Result<()> {
        let mut state = LzxState::new(15)?;
        let mut data = Vec::new();
        for chunk in [
            b"abcdefghij".as_slice(),
            b"0123456789",
            b"klmnopqrst",
            b"uvwxyz!@#$",
            b"uvwxyz!@#$",
            b"klmnopqrst",
            b"0123456789",
            b"abcdefghij",
            b"klmnopqrst",
        ] {
            data.extend_from_slice(chunk);
        }
        data.extend(vec![b'W'; 650]);

        let comp1 = state.compress_block(&data)?;
        let comp2 = state.compress_block(&data)?;
        let uncomp = (0..60u8)
            .map(|x| x.wrapping_mul(73).wrapping_add(19))
            .collect::<Vec<_>>();
        let comp3 = state.compress_block(&uncomp)?;

        let mut dec = LzxState::new(15)?;
        crate::check_eq!(dec.decompress_block(&comp1, data.len())?, data);
        crate::check_eq!(dec.decompress_block(&comp2, data.len())?, data);
        crate::check_eq!(dec.decompress_block(&comp3, uncomp.len())?, uncomp);
        Ok(())
    }

    /// Tests Type 2 (Aligned Offset) decoding and multi-frame single-block decoding.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on unexpected compression or decompression failure.
    #[test]
    fn test_lzx_type2_aligned_and_multiframe() -> Result<()> {
        let mut state = LzxState::new(15)?;
        crate::check!(state.compress_block(&vec![0u8; 33_000]).is_err());
        crate::check!(state.compress_verbatim_block(&vec![0u8; 33_000]).is_err());
        crate::check!(state
            .compress_uncompressed_block(&vec![0u8; 33_000])
            .is_err());

        let mut main_lens = vec![0u8; 496];
        for idx in [65_usize, 256, 288, 322] {
            crate::error::slice_set(main_lens.as_mut(), idx, 2);
        }
        let sec_lens = vec![0u8; 249];

        let write_raw_pre = |bw: &mut LzxBitWriter, slice: &[u8]| {
            let mut p_lens = [0u8; 20];
            crate::error::slice_set(&mut p_lens, 0, 1);
            crate::error::slice_set(&mut p_lens, 15, 1);
            for &pl in &p_lens {
                bw.write_bits(u32::from(pl), 4);
            }
            for &v in slice {
                bw.write_bits(u32::from(v != 0), 1);
            }
        };

        let mut w = LzxBitWriter::new();
        w.write_bits(0, 1);
        w.write_bits(2, 3);
        w.write_bits(16, 24);
        for _ in 0..8 {
            w.write_bits(3, 3);
        }
        write_raw_pre(&mut w, main_lens.get(..256).unwrap_or_default());
        write_raw_pre(&mut w, main_lens.get(256..).unwrap_or_default());
        write_raw_pre(&mut w, &sec_lens);
        for _ in 0..8 {
            w.write_bits(0b00, 2);
        }
        w.write_bits(0b01, 2);
        w.write_bits(0b10, 2);
        w.write_bits(0, 1);
        let frame1 = w.into_bytes();

        let mut w_full = LzxBitWriter::new();
        w_full.write_bits(0, 1);
        w_full.write_bits(2, 3);
        w_full.write_bits(20, 24);
        for _ in 0..8 {
            w_full.write_bits(3, 3);
        }
        write_raw_pre(&mut w_full, main_lens.get(..256).unwrap_or_default());
        write_raw_pre(&mut w_full, main_lens.get(256..).unwrap_or_default());
        write_raw_pre(&mut w_full, &sec_lens);
        for _ in 0..12 {
            w_full.write_bits(0b00, 2);
        }
        w_full.write_bits(0b01, 2);
        w_full.write_bits(0b10, 2);
        w_full.write_bits(0, 1);
        let f1 = w_full.into_bytes();

        let mut w_f2 = LzxBitWriter::new();
        w_f2.write_bits(0b11, 2);
        w_f2.write_bits(0b000, 3);
        let f2 = w_f2.into_bytes();

        let mut t2_dec = LzxState::new(15)?;
        let out1 = t2_dec.decompress_block(&f1, 16)?;
        let out2 = t2_dec.decompress_block(&f2, 4)?;
        crate::check_eq!(out1, vec![b'A'; 16]);
        crate::check_eq!(out2, vec![b'A'; 4]);

        let mut bad_hist = LzxState::new(15)?;
        drop(bad_hist.decompress_block(&frame1, 12));
        crate::check!(bad_hist.decompress_block(&f2, 4).is_err());

        let mut cross_state = LzxState::new(15)?;
        crate::check!(cross_state.decompress_block(&f1, 13).is_err());
        Ok(())
    }

    /// Tests invalid block headers, zero R0 in uncompressed blocks, and bitstream alignment edge cases.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid bit reader alignment operations unexpectedly fail.
    #[test]
    fn test_lzx_invalid_headers_and_bitstream_bounds() -> Result<()> {
        for bt in [0u32, 7] {
            let mut bw = LzxBitWriter::new();
            bw.write_bits(0, 1);
            bw.write_bits(bt, 3);
            bw.write_bits(4, 24);
            crate::check!(LzxState::new(15)?
                .decompress_block(&bw.into_bytes(), 4)
                .is_err());
        }
        let mut z_bw = LzxBitWriter::new();
        z_bw.write_bits(0, 1);
        z_bw.write_bits(1, 3);
        z_bw.write_bits(0, 24);
        crate::check!(LzxState::new(15)?
            .decompress_block(&z_bw.into_bytes(), 4)
            .is_err());

        let mut zero_r0 = LzxBitWriter::new();
        zero_r0.write_bits(0, 1);
        zero_r0.write_bits(3, 3);
        zero_r0.write_bits(4, 24);
        zero_r0.align_to_16();
        zero_r0.write_raw_bytes(&0_u32.to_le_bytes());
        zero_r0.write_raw_bytes(&1_u32.to_le_bytes());
        zero_r0.write_raw_bytes(&1_u32.to_le_bytes());
        crate::check!(LzxState::new(15)?
            .decompress_block(&zero_r0.into_bytes(), 4)
            .is_err());

        let mut r_align = LzxBitReader::new(&[0x34, 0x12, 0x78, 0x56, 0x9A, 0xBC]);
        std::hint::black_box(r_align.read_bits(20)?);
        let mut r_manual = LzxBitReader::new(&[1, 2, 3, 4]);
        std::hint::black_box(r_manual.read_bits(1)?);
        r_manual.align_to_16();
        crate::check_eq!(r_manual.read_bytes(2)?, &[3, 4]);

        crate::check!(LzxBitReader::new(&[1, 2]).read_raw_u32_le().is_err());
        crate::check!(LzxBitReader::new(&[1]).read_bits(4).is_err());
        crate::check!(LzxBitReader::new(&[1, 2]).read_bytes(5).is_err());
        Ok(())
    }

    /// Tests E8 translation boundary cases, Huffman decode error branches, RLE 17/18/19, and deep Huffman rescaling.
    #[test]
    fn test_e8_rle_and_huffman_edge_cases() -> Result<()> {
        let mut buf_dec_out = vec![0u8; 20];
        crate::error::slice_set(buf_dec_out.as_mut(), 5, 0xE8);
        crate::error::slice_copy(buf_dec_out.as_mut(), 6..10, &(-100_i32).to_le_bytes());
        e8_translate(&mut buf_dec_out, 0, true);
        crate::check_eq!(
            buf_dec_out.get(6..10).unwrap_or_default(),
            &(-100_i32).to_le_bytes()
        );

        let mut buf_enc_out = vec![0u8; 20];
        crate::error::slice_set(buf_enc_out.as_mut(), 5, 0xE8);
        crate::error::slice_copy(
            buf_enc_out.as_mut(),
            6..10,
            &(E8_DEFAULT_FILE_SIZE + 50).to_le_bytes(),
        );
        e8_translate(&mut buf_enc_out, 0, false);
        crate::check_eq!(
            buf_enc_out.get(6..10).unwrap_or_default(),
            &(E8_DEFAULT_FILE_SIZE + 50).to_le_bytes()
        );

        let empty_tree = HuffmanTree {
            nodes: Vec::new(),
            code_lengths: Vec::new(),
        };
        let mut r1 = LzxBitReader::new(&[0xFF; 4]);
        crate::check!(empty_tree.decode_symbol(&mut r1).is_err());

        let zero_next_tree = HuffmanTree {
            nodes: vec![[0, 0]],
            code_lengths: vec![0],
        };
        let mut r2 = LzxBitReader::new(&[0x00; 4]);
        crate::check!(zero_next_tree.decode_symbol(&mut r2).is_err());

        let bad_index_tree = HuffmanTree {
            nodes: vec![[9999, 9999]],
            code_lengths: vec![1],
        };
        let mut r3 = LzxBitReader::new(&[0x00; 4]);
        crate::check!(bad_index_tree.decode_symbol(&mut r3).is_err());

        // RLE 17, 18, 19 (both valid <=16 next_sym and invalid >16 next_sym)
        let mut pre_lengths = [0u8; LZX_PRE_TREE_NUM_SYMBOLS];
        pre_lengths[16] = 2;
        pre_lengths[17] = 2;
        pre_lengths[18] = 2;
        pre_lengths[19] = 2;
        let pre_tree = HuffmanTree::from_lengths(&pre_lengths)?;

        let mut w = LzxBitWriter::new();
        w.write_bits_msb(0b11, 2); // sym 19
        w.write_bits(1, 1); // count = 5
        w.write_bits_msb(0b00, 2); // next_sym = 16 (<= 16)

        w.write_bits_msb(0b01, 2); // sym 17
        w.write_bits(5, 4); // 9 zeros

        w.write_bits_msb(0b10, 2); // sym 18
        w.write_bits(3, 5); // 23 zeros

        w.write_bits_msb(0b11, 2); // sym 19
        w.write_bits(1, 1); // count = 5
        w.write_bits_msb(0b01, 2); // next_sym = 17 (> 16 fallback)

        for _ in 0..10 {
            w.write_bits_msb(0b00, 2); // sym 16
        }
        let bytes = w.into_bytes();
        let mut r_rle = LzxBitReader::new(&bytes);
        let mut out_lens = vec![0u8; 50];
        decode_tree_lengths(&mut r_rle, &pre_tree, &mut out_lens, &[1u8; 10])?;

        // Deep Fibonacci weights forcing compute_huffman_lengths rescaling loop
        let mut freqs = [0u32; LZX_PRE_TREE_NUM_SYMBOLS];
        let (mut a, mut b) = (1u32, 2u32);
        for f in &mut freqs {
            *f = a;
            let next = a.saturating_add(b);
            a = b;
            b = next;
        }
        let scaled = compute_huffman_lengths(&freqs, 7);
        for &l in &scaled {
            crate::check!(l <= 7);
        }

        // Single active symbol with code length > 1 exercises non-len1 single-symbol path
        crate::check!(HuffmanTree::from_lengths(&[0, 2, 0]).is_ok());

        // Odd-length read_bytes at exact end of buffer
        let mut r_odd = LzxBitReader::new(&[9, 8, 7]);
        crate::check_eq!(r_odd.read_bytes(3)?, &[9, 8, 7]);
        Ok(())
    }

    /// Tests Type 3 zero-repeat-offset errors, missing Huffman tree state errors, out-of-history match offset, and E8 boundaries.
    #[test]
    fn test_lzx_state_error_and_e8_frame_boundaries() -> Result<()> {
        // Type 3 uncompressed blocks with zero R1 and zero R2
        for (r1_val, r2_val) in [(0_u32, 1_u32), (1_u32, 0_u32)] {
            let mut w_bad = LzxBitWriter::new();
            w_bad.write_bits(0, 1); // E8 disabled
            w_bad.write_bits(3, 3); // Block Type 3
            w_bad.write_bits(2, 24);
            w_bad.align_to_16();
            w_bad.write_raw_bytes(&1_u32.to_le_bytes());
            w_bad.write_raw_bytes(&r1_val.to_le_bytes());
            w_bad.write_raw_bytes(&r2_val.to_le_bytes());
            w_bad.write_raw_bytes(&[0xAA, 0xBB]);
            let mut dec_bad = LzxState::new(15)?;
            crate::check!(dec_bad.decompress_block(&w_bad.into_bytes(), 2).is_err());
        }

        // Missing active_main_tree and active_sec_tree error paths in decode_lz_subchunk
        let mut st_no_main = LzxState::new(15)?;
        st_no_main.header_read = true;
        st_no_main.block_type = 1;
        st_no_main.block_remaining = 4;
        crate::check!(st_no_main.decompress_block(&[0, 0], 4).is_err());

        let mut st_no_sec = LzxState::new(15)?;
        st_no_sec.header_read = true;
        st_no_sec.block_type = 1;
        st_no_sec.block_remaining = 4;
        st_no_sec.active_main_tree = Some(HuffmanTree::from_lengths(&[1, 1])?);
        crate::check!(st_no_sec.decompress_block(&[0, 0], 4).is_err());

        // Out-of-history match offset (> available_history while != 0)
        let mut main_lens = vec![0_u8; 256 + 30 * 8];
        crate::error::slice_set(&mut main_lens, 256 + 3 * 8, 1); // slot 3 (offset = 2), match len = 2
        let mut st_oob = LzxState::new(15)?;
        st_oob.header_read = true;
        st_oob.block_type = 1;
        st_oob.block_remaining = 2;
        st_oob.active_main_tree = Some(HuffmanTree::from_lengths(&main_lens)?);
        st_oob.active_sec_tree = Some(HuffmanTree::from_lengths(&[1, 1])?);
        crate::check!(st_oob.decompress_block(&[0, 0, 0, 0], 2).is_err());

        // E8 boundary branches: intel_filesize == 0, frames_processed >= 32_768, len <= 10
        let mut enc0 = LzxState::new(15)?;
        enc0.header_written = true;
        enc0.intel_filesize = 0;
        let b0 = enc0.compress_verbatim_block(b"0123456789ABCDEF")?;
        let mut dec0 = LzxState::new(15)?;
        dec0.header_read = true;
        dec0.intel_filesize = 0;
        crate::check_eq!(dec0.decompress_block(&b0, 16)?, b"0123456789ABCDEF");

        let mut enc_u0 = LzxState::new(15)?;
        enc_u0.header_written = true;
        enc_u0.intel_filesize = 0;
        let bu0 = enc_u0.compress_uncompressed_block(b"0123456789ABCDEF")?;
        let mut dec_u0 = LzxState::new(15)?;
        dec_u0.header_read = true;
        dec_u0.intel_filesize = 0;
        crate::check_eq!(dec_u0.decompress_block(&bu0, 16)?, b"0123456789ABCDEF");

        // Alternating match distances (20, then 18, then 20 == R1) exercising R1 swap in both parse_lz_tokens and decode_match_offset
        let r1_payload = b"ABCD__EFGH__________ABCDEFGH____________ABCD";
        let mut r1_enc = LzxState::new(15)?;
        let r1_comp = r1_enc.compress_verbatim_block(r1_payload)?;
        let mut r1_dec = LzxState::new(15)?;
        crate::check_eq!(
            r1_dec.decompress_block(&r1_comp, r1_payload.len())?,
            r1_payload
        );

        let mut comp_high = LzxState::new(15)?;
        comp_high.frames_processed = 32_768;
        let high_blk = comp_high.compress_block(b"0123456789ABCDEF")?;
        let mut decomp_high = LzxState::new(15)?;
        decomp_high.frames_processed = 32_768;
        crate::check_eq!(
            decomp_high.decompress_block(&high_blk, 16)?,
            b"0123456789ABCDEF"
        );

        let mut raw_high = LzxState::new(15)?;
        raw_high.frames_processed = 32_768;
        let raw_high_blk = raw_high.compress_uncompressed_block(b"0123456789ABCDEF")?;
        let mut unraw_high = LzxState::new(15)?;
        unraw_high.frames_processed = 32_768;
        crate::check_eq!(
            unraw_high.decompress_block(&raw_high_blk, 16)?,
            b"0123456789ABCDEF"
        );

        let mut comp_short = LzxState::new(15)?;
        let short_blk = comp_short.compress_block(b"tiny")?;
        let mut decomp_short = LzxState::new(15)?;
        crate::check_eq!(decomp_short.decompress_block(&short_blk, 4)?, b"tiny");

        let mut raw_short = LzxState::new(15)?;
        let raw_short_blk = raw_short.compress_uncompressed_block(b"tiny")?;
        let mut unraw_short = LzxState::new(15)?;
        crate::check_eq!(unraw_short.decompress_block(&raw_short_blk, 4)?, b"tiny");
        Ok(())
    }

    /// Verifies extraction of a genuine Windows 11 `makecab.exe` `LZX:21` cabinet fixture.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if cabinet parsing or LZX decompression fails.
    #[test]
    fn test_lzx_win11_makecab_fixture() -> Result<()> {
        let win11_makecab_lzx21: [u8; 167] = [
            0x4D, 0x53, 0x43, 0x46, 0x00, 0x00, 0x00, 0x00, 0xA7, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00,
            0x01, 0x00, 0x00, 0x00, 0x52, 0x03, 0x00, 0x00, 0x45, 0x00, 0x00, 0x00, 0x01, 0x00,
            0x03, 0x15, 0x45, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7E, 0x5D,
            0x9D, 0xBD, 0x20, 0x00, 0x74, 0x69, 0x6E, 0x79, 0x2E, 0x74, 0x78, 0x74, 0x00, 0x79,
            0xCB, 0xCB, 0xD9, 0x5A, 0x00, 0x45, 0x00, 0x5B, 0x80, 0x80, 0x8D, 0x00, 0x30, 0x50,
            0x04, 0x23, 0x00, 0x00, 0x00, 0x0F, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x57,
            0x69, 0x6E, 0x64, 0x6F, 0x77, 0x73, 0x20, 0x31, 0x31, 0x20, 0x6D, 0x61, 0x6B, 0x65,
            0x63, 0x61, 0x62, 0x20, 0x4C, 0x5A, 0x58, 0x3A, 0x32, 0x31, 0x20, 0x66, 0x69, 0x78,
            0x74, 0x75, 0x72, 0x65, 0x21, 0x20, 0x57, 0x69, 0x6E, 0x64, 0x6F, 0x77, 0x73, 0x20,
            0x31, 0x31, 0x20, 0x6D, 0x61, 0x6B, 0x65, 0x63, 0x61, 0x62, 0x20, 0x4C, 0x5A, 0x58,
            0x3A, 0x32, 0x31, 0x20, 0x66, 0x69, 0x78, 0x74, 0x75, 0x72, 0x65, 0x21, 0x00,
        ];
        let cab_reader = crate::cab::CabinetReader::new(&win11_makecab_lzx21)?;
        let extracted = cab_reader.extract_file("tiny.txt")?;
        crate::check_eq!(
            extracted.as_slice(),
            b"Windows 11 makecab LZX:21 fixture! Windows 11 makecab LZX:21 fixture!"
        );
        Ok(())
    }
}
