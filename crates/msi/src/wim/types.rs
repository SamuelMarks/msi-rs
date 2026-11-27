//! Domain types and newtypes for the WIM engine.

use std::fmt;

/// A strongly-typed globally unique identifier (GUID) used within WIM files.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct WimGuid(pub [u8; 16]);

impl fmt::Debug for WimGuid {
    /// Formats this 16-byte little-endian mixed-endian `GUID` in uppercase `XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX` form.
    ///
    /// # Arguments
    ///
    /// * `f` - Standard formatter sink.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating formatting success or failure.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
            self.0[3], self.0[2], self.0[1], self.0[0],
            self.0[5], self.0[4],
            self.0[7], self.0[6],
            self.0[8], self.0[9],
            self.0[10], self.0[11], self.0[12], self.0[13], self.0[14], self.0[15]
        )
    }
}

/// The 1-based index of an image within a WIM file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ImageIndex(pub u32);

/// An offset into the metadata resource indicating a directory or file entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct DirectoryOffset(pub u64);

/// An index identifying a specific chunk within a compressed WIM resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ChunkIndex(pub u32);

/// A bitmask representing Windows file attributes (e.g., hidden, system, directory).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct FileAttributeMask(pub u32);

/// A SHA-1 file hash identifier used by the offset table for lookup.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct FileHash(pub [u8; 20]);

impl FileHash {
    /// Computes the 160-bit RFC 3174 / FIPS 180-4 SHA-1 digest of `data` as used by WIM stream lookup tables.
    ///
    /// # Arguments
    ///
    /// * `data` - Uncompressed file stream payload bytes.
    ///
    /// # Returns
    ///
    /// Computed 20-byte [`FileHash`] SHA-1 digest.
    #[must_use]
    pub fn compute_sha1(data: &[u8]) -> Self {
        let mut h0: u32 = 0x6745_2301;
        let mut h1: u32 = 0xEFCD_AB89;
        let mut h2: u32 = 0x98BA_DCFE;
        let mut h3: u32 = 0x1032_5476;
        let mut h4: u32 = 0xC3D2_E1F0;

        let bit_len = (data.len() as u64).wrapping_mul(8);
        let full_chunks = data.chunks_exact(64);
        let rem = full_chunks.remainder();

        let compress_block = |block: &[u8; 64], state_words: &mut [u32; 5]| {
            let mut schedule = [0u32; 80];
            for (idx, word) in schedule.iter_mut().take(16).enumerate() {
                *word = crate::error::read_u32_be(block, idx.saturating_mul(4));
            }
            for idx in 16_usize..80 {
                let w3 = schedule
                    .get(idx.saturating_sub(3))
                    .copied()
                    .unwrap_or_default();
                let w8 = schedule
                    .get(idx.saturating_sub(8))
                    .copied()
                    .unwrap_or_default();
                let w14 = schedule
                    .get(idx.saturating_sub(14))
                    .copied()
                    .unwrap_or_default();
                let w16 = schedule
                    .get(idx.saturating_sub(16))
                    .copied()
                    .unwrap_or_default();
                crate::error::slice_set(&mut schedule, idx, (w3 ^ w8 ^ w14 ^ w16).rotate_left(1));
            }

            let mut acc_a = state_words[0];
            let mut acc_b = state_words[1];
            let mut acc_c = state_words[2];
            let mut acc_d = state_words[3];
            let mut acc_e = state_words[4];
            for (idx, &sched_word) in schedule.iter().enumerate() {
                let (round_val, round_const) = if idx < 20 {
                    ((acc_b & acc_c) | ((!acc_b) & acc_d), 0x5A82_7999)
                } else if idx < 40 {
                    (acc_b ^ acc_c ^ acc_d, 0x6ED9_EBA1)
                } else if idx < 60 {
                    (
                        (acc_b & acc_c) | (acc_b & acc_d) | (acc_c & acc_d),
                        0x8F1B_BCDC,
                    )
                } else {
                    (acc_b ^ acc_c ^ acc_d, 0xCA62_C1D6)
                };
                let next_a = acc_a
                    .rotate_left(5)
                    .wrapping_add(round_val)
                    .wrapping_add(acc_e)
                    .wrapping_add(round_const)
                    .wrapping_add(sched_word);
                acc_e = acc_d;
                acc_d = acc_c;
                acc_c = acc_b.rotate_left(30);
                acc_b = acc_a;
                acc_a = next_a;
            }

            state_words[0] = state_words[0].wrapping_add(acc_a);
            state_words[1] = state_words[1].wrapping_add(acc_b);
            state_words[2] = state_words[2].wrapping_add(acc_c);
            state_words[3] = state_words[3].wrapping_add(acc_d);
            state_words[4] = state_words[4].wrapping_add(acc_e);
        };

        let mut state = [h0, h1, h2, h3, h4];
        for chunk in full_chunks {
            let mut block = [0u8; 64];
            block.copy_from_slice(chunk);
            compress_block(&block, &mut state);
        }

        let mut tail = [0u8; 128];
        crate::error::slice_copy(tail.as_mut(), ..rem.len(), rem);
        crate::error::slice_set(tail.as_mut(), rem.len(), 0x80);
        let pad_blocks: usize = if rem.len() < 56 { 1 } else { 2 };
        let len_offset = pad_blocks.saturating_mul(64).saturating_sub(8);
        crate::error::slice_copy(
            tail.as_mut(),
            len_offset..len_offset.saturating_add(8),
            &bit_len.to_be_bytes(),
        );

        let mut first_tail = [0u8; 64];
        first_tail.copy_from_slice(&tail[..64]);
        compress_block(&first_tail, &mut state);
        if pad_blocks == 2 {
            let mut second_tail = [0u8; 64];
            second_tail.copy_from_slice(&tail[64..128]);
            compress_block(&second_tail, &mut state);
        }

        [h0, h1, h2, h3, h4] = state;
        let mut out = [0u8; 20];
        out[0..4].copy_from_slice(&h0.to_be_bytes());
        out[4..8].copy_from_slice(&h1.to_be_bytes());
        out[8..12].copy_from_slice(&h2.to_be_bytes());
        out[12..16].copy_from_slice(&h3.to_be_bytes());
        out[16..20].copy_from_slice(&h4.to_be_bytes());
        Self(out)
    }
}

impl fmt::Debug for FileHash {
    /// Formats this 20-byte SHA-1 digest as a 40-character lowercase hexadecimal string.
    ///
    /// # Arguments
    ///
    /// * `f` - Standard formatter sink.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating formatting success or failure.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in &self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests the debug formatting of `WimGuid`.
    #[test]
    fn test_wim_guid_debug() {
        let guid = WimGuid([
            0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66,
            0x77, 0x88,
        ]);
        assert_eq!(format!("{guid:?}"), "78563412-BC9A-F0DE-1122-334455667788");
    }

    /// Tests the debug formatting and FIPS 180-4 SHA-1 calculation of `FileHash`.
    #[test]
    fn test_file_hash_debug() {
        let hash = FileHash([
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab,
            0xcd, 0xef, 0x01, 0x23, 0x45, 0x67,
        ]);
        assert_eq!(
            format!("{hash:?}"),
            "0123456789abcdef0123456789abcdef01234567"
        );

        assert_eq!(
            format!("{:?}", FileHash::compute_sha1(b"")),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        assert_eq!(
            format!("{:?}", FileHash::compute_sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            format!(
                "{:?}",
                FileHash::compute_sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")
            ),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        let full_64 = [b'x'; 64];
        assert_eq!(format!("{:?}", FileHash::compute_sha1(&full_64)).len(), 40);
    }

    /// Tests trait derivation functions for WIM types.
    #[test]
    fn test_types_traits() {
        let g1 = WimGuid::default();
        let g2 = WimGuid([1u8; 16]);
        assert_ne!(g1, g2);
        assert!(g2 > g1);

        let i1 = ImageIndex::default();
        let i2 = ImageIndex(2);
        assert_ne!(i1, i2);
        assert!(i2 > i1);

        let d1 = DirectoryOffset::default();
        let d2 = DirectoryOffset(64);
        assert_ne!(d1, d2);
        assert!(d2 > d1);

        let c1 = ChunkIndex::default();
        let c2 = ChunkIndex(1);
        assert_ne!(c1, c2);
        assert!(c2 > c1);

        let m1 = FileAttributeMask::default();
        let m2 = FileAttributeMask(0x10);
        assert_ne!(m1, m2);
        assert!(m2 > m1);

        let h1 = FileHash::default();
        let h2 = FileHash([0xAB; 20]);
        assert_ne!(h1, h2);
        assert!(h2 > h1);
    }
}
