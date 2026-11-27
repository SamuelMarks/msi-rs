//! LZX Compression Algorithm for WIM files.
//!
//! Provides decompression for the maximum-compression LZX algorithm
//! commonly used in WIM resource chunks.

use crate::cab::lzx::{e8_translate, LzxState};
use crate::error::{MsiError, Result};

/// Performs WIM-specific Intel 80x86 `0xE8` (CALL) instruction translation.
///
/// WIM files require translation over uncompressed chunks.
///
/// # Arguments
///
/// * `data` - The uncompressed buffer to translate.
/// * `file_offset` - The absolute offset of this chunk in the extracted file.
pub fn translate_e8_instructions(data: &mut [u8], file_offset: usize) {
    // True indicates "decode" (reverse the E8 translation during decompression)
    e8_translate(data, file_offset, true);
}

/// Decompresses a 32 KiB-window LZX chunk extracted from a WIM archive.
///
/// # Arguments
///
/// * `input` - Compressed LZX bitstream chunk bytes.
/// * `output_size` - Exact uncompressed byte length expected for this chunk.
///
/// # Returns
///
/// Decompressed chunk byte vector of length `output_size`.
///
/// # Errors
///
/// Returns [`MsiError::WimDecompressionError`] if `input` is empty when `output_size > 0`
/// or if LZX block decoding fails.
pub fn decompress_lzx(input: &[u8], output_size: usize) -> Result<Vec<u8>> {
    decompress_lzx_internal(input, output_size, 15)
}

/// Decompresses a WIM LZX chunk with an explicit sliding window exponent (`15..=21`).
///
/// # Arguments
///
/// * `input` - Compressed LZX bitstream chunk bytes.
/// * `output_size` - Exact uncompressed byte length expected for this chunk.
/// * `window_bits` - Base-2 logarithm of the LZX sliding dictionary window size (`15` for 32 KiB).
///
/// # Returns
///
/// Decompressed chunk byte vector of length `output_size`.
///
/// # Errors
///
/// Returns [`MsiError::WimDecompressionError`] if `window_bits` is outside `15..=21`,
/// `input` is empty for non-empty output, or the LZX bitstream is malformed.
fn decompress_lzx_internal(input: &[u8], output_size: usize, window_bits: u8) -> Result<Vec<u8>> {
    if input.is_empty() && output_size > 0 {
        return Err(MsiError::WimDecompressionError {
            algorithm: "LZX".to_string(),
            reason: "Empty input buffer".to_string(),
        });
    }

    if output_size == 0 {
        return Ok(Vec::new());
    }

    // WIM LZX uses a standard 32KB window context (15 bits)
    let mut state = LzxState::new(window_bits).map_err(|e| MsiError::WimDecompressionError {
        algorithm: "LZX".to_string(),
        reason: format!("Failed to initialize LZX state: {e}"),
    })?;

    state
        .decompress_block(input, output_size)
        .map_err(|e| MsiError::WimDecompressionError {
            algorithm: "LZX".to_string(),
            reason: format!("LZX decoding failed: {e}"),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `decompress_lzx` rejects empty input for non-zero output and returns empty `Vec` for `output_size == 0`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if zero-length output decompression fails.
    #[test]
    fn test_lzx_decompress_empty() -> Result<()> {
        let err = decompress_lzx(&[], 100).err().unwrap_or_default();
        crate::check!(matches!(err, MsiError::WimDecompressionError { .. }));

        let empty = decompress_lzx(&[], 0)?;
        crate::check_eq!(empty.len(), 0);
        Ok(())
    }

    /// Verifies `decompress_lzx` returns `MsiError::WimDecompressionError` on corrupt bitstreams.
    #[test]
    fn test_lzx_decompress_invalid() {
        let err = decompress_lzx(&[0xFF, 0xFF, 0xFF], 100)
            .err()
            .unwrap_or_default();
        assert!(matches!(err, MsiError::WimDecompressionError { .. }));
    }

    /// Verifies `translate_e8_instructions` reverses `0xE8` relative `CALL` displacement encoding on `>= 16`-byte buffers.
    #[test]
    fn test_translate_e8() {
        let original = [
            0xE8, 0x20, 0x00, 0x00, 0x00, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90,
            0x90, 0x90,
        ];
        let mut buf = original;
        e8_translate(&mut buf, 0x100, false);
        assert_eq!(&buf[1..5], &0x0000_0120i32.to_le_bytes());

        translate_e8_instructions(&mut buf, 0x100);
        assert_eq!(buf, original);
    }

    /// Verifies `decompress_lzx_internal` rejects out-of-range `window_bits`.
    #[test]
    fn test_lzx_invalid_window_bits() {
        let result = decompress_lzx_internal(&[0x00], 10, 99);
        assert!(matches!(
            result,
            Err(MsiError::WimDecompressionError { .. })
        ));
    }
}
