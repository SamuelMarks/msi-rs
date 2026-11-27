//! Pure-Rust FIPS 180-4 `SHA-256`, `RSA` `PKCS#1 v1.5`, and `NIST P-256` `ECDSA` primitives.
//!
//! Provides memory-safe, dependency-free cryptographic digest calculation and signature
//! verification for Authenticode `PKCS#7` `SignedData` and X.509 certificates.

use crate::wim::types::FileHash;
use std::cmp::Ordering;

/// Supported Authenticode message and signature digest algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DigestAlgorithm {
    /// FIPS 180-4 160-bit `SHA-1` (`1.3.14.3.2.26`).
    Sha1,
    /// FIPS 180-4 256-bit `SHA-256` (`2.16.840.1.101.3.4.2.1`).
    Sha256,
}

impl DigestAlgorithm {
    /// Resolves a dotted ASN.1 `OBJECT IDENTIFIER` string into a [`DigestAlgorithm`].
    ///
    /// # Arguments
    ///
    /// * `oid` - Dotted decimal `OID` string (digest `OID` or combined signature+digest `OID`).
    ///
    /// # Returns
    ///
    /// `Some(DigestAlgorithm)` when `oid` identifies `SHA-1` or `SHA-256`, or `None` otherwise.
    #[must_use]
    pub fn from_oid(oid: &str) -> Option<Self> {
        match oid {
            "1.3.14.3.2.26" | "1.2.840.113549.1.1.5" => Some(Self::Sha1),
            "2.16.840.1.101.3.4.2.1" | "1.2.840.113549.1.1.11" | "1.2.840.10045.4.3.2" => {
                Some(Self::Sha256)
            }
            _ => None,
        }
    }

    /// Returns the canonical ASN.1 DER `OBJECT IDENTIFIER` value bytes (excluding tag/length) for this digest.
    ///
    /// # Returns
    ///
    /// Raw DER `OID` body bytes for `SHA-1` or `SHA-256`.
    #[must_use]
    pub const fn der_oid_bytes(self) -> &'static [u8] {
        match self {
            Self::Sha1 => &[0x2B, 0x0E, 0x03, 0x02, 0x1A],
            Self::Sha256 => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01],
        }
    }

    /// Returns the RFC 8017 Section 9.2 `EMSA-PKCS1-v1_5` DER `DigestInfo` prefix preceding the hash octets.
    ///
    /// # Returns
    ///
    /// Static DER `DigestInfo` header slice for this digest algorithm.
    #[must_use]
    pub const fn pkcs1_digest_info_prefix(self) -> &'static [u8] {
        match self {
            Self::Sha1 => &[
                0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2B, 0x0E, 0x03, 0x02, 0x1A, 0x05, 0x00, 0x04,
                0x14,
            ],
            Self::Sha256 => &[
                0x30, 0x31, 0x30, 0x0D, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
                0x01, 0x05, 0x00, 0x04, 0x20,
            ],
        }
    }

    /// Computes the cryptographic message digest of `data`.
    ///
    /// # Arguments
    ///
    /// * `data` - Input payload bytes to hash.
    ///
    /// # Returns
    ///
    /// 20-byte (`SHA-1`) or 32-byte (`SHA-256`) digest vector.
    #[must_use]
    pub fn compute(self, data: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha1 => FileHash::compute_sha1(data).0.to_vec(),
            Self::Sha256 => compute_sha256(data).to_vec(),
        }
    }
}

/// FIPS 180-4 `SHA-256` round constants (`K[0..64]`).
const SHA256_K: [u32; 64] = [
    0x428A_2F98,
    0x7137_4491,
    0xB5C0_FBCF,
    0xE9B5_DBA5,
    0x3956_C25B,
    0x59F1_11F1,
    0x923F_82A4,
    0xAB1C_5ED5,
    0xD807_AA98,
    0x1283_5B01,
    0x2431_85BE,
    0x550C_7DC3,
    0x72BE_5D74,
    0x80DE_B1FE,
    0x9BDC_06A7,
    0xC19B_F174,
    0xE49B_69C1,
    0xEFBE_4786,
    0x0FC1_9DC6,
    0x240C_A1CC,
    0x2DE9_2C6F,
    0x4A74_84AA,
    0x5CB0_A9DC,
    0x76F9_88DA,
    0x983E_5152,
    0xA831_C66D,
    0xB003_27C8,
    0xBF59_7FC7,
    0xC6E0_0BF3,
    0xD5A7_9147,
    0x06CA_6351,
    0x1429_2967,
    0x27B7_0A85,
    0x2E1B_2138,
    0x4D2C_6DFC,
    0x5338_0D13,
    0x650A_7354,
    0x766A_0ABB,
    0x81C2_C92E,
    0x9272_2C85,
    0xA2BF_E8A1,
    0xA81A_664B,
    0xC24B_8B70,
    0xC76C_51A3,
    0xD192_E819,
    0xD699_0624,
    0xF40E_3585,
    0x106A_A070,
    0x19A4_C116,
    0x1E37_6C08,
    0x2748_774C,
    0x34B0_BCB5,
    0x391C_0CB3,
    0x4ED8_AA4A,
    0x5B9C_CA4F,
    0x682E_6FF3,
    0x748F_82EE,
    0x78A5_636F,
    0x84C8_7814,
    0x8CC7_0208,
    0x90BE_FFFA,
    0xA450_6CEB,
    0xBEF9_A3F7,
    0xC671_78F2,
];

/// Compresses a single 64-byte `SHA-256` message block into `state`.
///
/// # Arguments
///
/// * `block` - 64-byte message block.
/// * `state` - Mutable 8-word `SHA-256` chaining state.
fn sha256_compress_block(block: &[u8; 64], state: &mut [u32; 8]) {
    let mut schedule = [0u32; 64];
    for (idx, word) in schedule.iter_mut().take(16).enumerate() {
        let base = idx.saturating_mul(4);
        *word = u32::from_be_bytes([
            block.get(base).copied().unwrap_or_default(),
            block
                .get(base.saturating_add(1))
                .copied()
                .unwrap_or_default(),
            block
                .get(base.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            block
                .get(base.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);
    }
    for idx in 16_usize..64 {
        let s0 = schedule
            .get(idx.saturating_sub(15))
            .copied()
            .unwrap_or_default()
            .rotate_right(7)
            ^ schedule
                .get(idx.saturating_sub(15))
                .copied()
                .unwrap_or_default()
                .rotate_right(18)
            ^ (schedule
                .get(idx.saturating_sub(15))
                .copied()
                .unwrap_or_default()
                >> 3);
        let s1 = schedule
            .get(idx.saturating_sub(2))
            .copied()
            .unwrap_or_default()
            .rotate_right(17)
            ^ schedule
                .get(idx.saturating_sub(2))
                .copied()
                .unwrap_or_default()
                .rotate_right(19)
            ^ (schedule
                .get(idx.saturating_sub(2))
                .copied()
                .unwrap_or_default()
                >> 10);
        {
            let idx_v = idx;
            let val_v = schedule
                .get(idx.saturating_sub(16))
                .copied()
                .unwrap_or_default()
                .wrapping_add(s0)
                .wrapping_add(
                    schedule
                        .get(idx.saturating_sub(7))
                        .copied()
                        .unwrap_or_default(),
                )
                .wrapping_add(s1);
            crate::error::slice_set(schedule.as_mut(), idx_v, val_v);
        }
    }

    let mut working = *state;
    for idx in 0..64 {
        let sigma1 =
            working[4].rotate_right(6) ^ working[4].rotate_right(11) ^ working[4].rotate_right(25);
        let choose = (working[4] & working[5]) ^ ((!working[4]) & working[6]);
        let temp1 = working[7]
            .wrapping_add(sigma1)
            .wrapping_add(choose)
            .wrapping_add(SHA256_K.get(idx).copied().unwrap_or_default())
            .wrapping_add(schedule.get(idx).copied().unwrap_or_default());
        let sigma0 =
            working[0].rotate_right(2) ^ working[0].rotate_right(13) ^ working[0].rotate_right(22);
        let majority =
            (working[0] & working[1]) ^ (working[0] & working[2]) ^ (working[1] & working[2]);
        let temp2 = sigma0.wrapping_add(majority);

        working[7] = working[6];
        working[6] = working[5];
        working[5] = working[4];
        working[4] = working[3].wrapping_add(temp1);
        working[3] = working[2];
        working[2] = working[1];
        working[1] = working[0];
        working[0] = temp1.wrapping_add(temp2);
    }

    for (st, wk) in state.iter_mut().zip(working.iter()) {
        *st = st.wrapping_add(*wk);
    }
}

/// Computes the 256-bit FIPS 180-4 `SHA-256` digest of `data`.
///
/// # Arguments
///
/// * `data` - Arbitrary input byte slice to hash.
///
/// # Returns
///
/// 32-byte big-endian `SHA-256` digest array.
#[must_use]
pub fn compute_sha256(data: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6A09_E667,
        0xBB67_AE85,
        0x3C6E_F372,
        0xA54F_F53A,
        0x510E_527F,
        0x9B05_688C,
        0x1F83_D9AB,
        0x5BE0_CD19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let chunks = data.chunks_exact(64);
    let rem = chunks.remainder();
    for chunk in chunks {
        let mut block = [0u8; 64];
        block.copy_from_slice(chunk);
        sha256_compress_block(&block, &mut state);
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
    sha256_compress_block(&first_tail, &mut state);
    if pad_blocks == 2 {
        let mut second_tail = [0u8; 64];
        second_tail.copy_from_slice(&tail[64..128]);
        sha256_compress_block(&second_tail, &mut state);
    }

    let mut out = [0u8; 32];
    for (idx, word) in state.iter().enumerate() {
        crate::error::slice_copy(
            out.as_mut(),
            idx.saturating_mul(4)..idx.saturating_add(1).saturating_mul(4),
            &word.to_be_bytes(),
        );
    }
    out
}

/// Formats a byte slice as an uppercase hexadecimal string without separators.
///
/// # Arguments
///
/// * `bytes` - Raw bytes to format (e.g. certificate serial number or `SHA-1` thumbprint).
///
/// # Returns
///
/// Uppercase ASCII hexadecimal string of length `2 * bytes.len()`.
#[must_use]
pub fn format_upper_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &byte in bytes {
        out.push(HEX.get((byte >> 4) as usize).copied().unwrap_or_default() as char);
        out.push(HEX.get((byte & 0x0F) as usize).copied().unwrap_or_default() as char);
    }
    out
}

/// Arbitrary-precision unsigned integer represented as normalized little-endian `u32` limbs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BigUint(pub(crate) Vec<u32>);

impl BigUint {
    /// Decodes a big-endian unsigned integer byte slice into normalized little-endian `u32` limbs.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Big-endian unsigned integer octets.
    ///
    /// # Returns
    ///
    /// Normalized [`BigUint`] with leading zero limbs stripped.
    pub(crate) fn from_be_bytes(bytes: &[u8]) -> Self {
        let mut limbs = Vec::with_capacity(bytes.len().div_ceil(4));
        let mut idx = bytes.len();
        while idx > 0 {
            let start = idx.saturating_sub(4);
            let mut word_bytes = [0u8; 4];
            let chunk = bytes.get(start..idx).unwrap_or_default();
            crate::error::slice_copy(
                word_bytes.as_mut(),
                4_usize.saturating_sub(chunk.len())..,
                chunk,
            );
            limbs.push(u32::from_be_bytes(word_bytes));
            idx = start;
        }
        let mut res = Self(limbs);
        res.normalize();
        res
    }

    /// Encodes this [`BigUint`] into a fixed-width big-endian byte vector of length `width`.
    ///
    /// # Arguments
    ///
    /// * `width` - Exact target byte length (left-padded with zeroes).
    ///
    /// # Returns
    ///
    /// Big-endian byte representation of length `width`.
    pub(crate) fn to_be_bytes_padded(&self, width: usize) -> Vec<u8> {
        let mut out = vec![0u8; width];
        for (limb_idx, &limb) in self.0.iter().enumerate() {
            let le = limb.to_le_bytes();
            for (b_idx, &byte) in le.iter().enumerate() {
                let pos_from_end = limb_idx.saturating_mul(4).saturating_add(b_idx);
                if pos_from_end < width {
                    crate::error::slice_set(
                        out.as_mut(),
                        width.saturating_sub(1).saturating_sub(pos_from_end),
                        byte,
                    );
                }
            }
        }
        out
    }

    /// Removes trailing zero high-order limbs.
    fn normalize(&mut self) {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }

    /// Returns `true` if this integer equals zero.
    ///
    /// # Returns
    ///
    /// `true` when normalized limb storage is empty.
    pub(crate) fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    /// Compares two normalized [`BigUint`] values numerically.
    ///
    /// # Arguments
    ///
    /// * `other` - Right-hand operand to compare against.
    ///
    /// # Returns
    ///
    /// [`Ordering`] between `self` and `other`.
    pub(crate) fn cmp_val(&self, other: &Self) -> Ordering {
        match self.0.len().cmp(&other.0.len()) {
            Ordering::Equal => {
                for (&lhs, &rhs) in self.0.iter().rev().zip(other.0.iter().rev()) {
                    if lhs != rhs {
                        return lhs.cmp(&rhs);
                    }
                }
                Ordering::Equal
            }
            ord => ord,
        }
    }

    /// Returns the minimum number of bits required to represent `self` (`0` for zero).
    ///
    /// # Returns
    ///
    /// Bit length of `self`.
    pub(crate) fn bit_len(&self) -> usize {
        let Some(&top) = self.0.last() else {
            return 0;
        };
        self.0
            .len()
            .saturating_sub(1)
            .saturating_mul(32)
            .saturating_add(32_usize.saturating_sub(top.leading_zeros() as usize))
    }

    /// Tests whether bit `bit_idx` (`0` = LSB) is `1`.
    ///
    /// # Arguments
    ///
    /// * `bit_idx` - Zero-based bit index from least-significant bit.
    ///
    /// # Returns
    ///
    /// `true` if bit `bit_idx` is set.
    fn bit(&self, bit_idx: usize) -> bool {
        let limb = self.0.get(bit_idx / 32).copied().unwrap_or(0);
        ((limb >> (bit_idx % 32)) & 1) == 1
    }

    /// Adds `rhs` to `self`, returning `self + rhs`.
    ///
    /// # Arguments
    ///
    /// * `rhs` - Addend.
    ///
    /// # Returns
    ///
    /// Sum `self + rhs`.
    fn add_raw(&self, rhs: &Self) -> Self {
        let max_len = self.0.len().max(rhs.0.len());
        let mut out = Vec::with_capacity(max_len.saturating_add(1));
        let mut carry = 0u32;
        for idx in 0..max_len {
            let lhs_w = self.0.get(idx).copied().unwrap_or(0);
            let rhs_w = rhs.0.get(idx).copied().unwrap_or(0);
            let (s1, c1) = lhs_w.overflowing_add(rhs_w);
            let (s2, c2) = s1.overflowing_add(carry);
            out.push(s2);
            carry = u32::from(c1).saturating_add(u32::from(c2));
        }
        if carry != 0 {
            out.push(carry);
        }
        let mut res = Self(out);
        res.normalize();
        res
    }

    /// Subtracts `rhs` from `self` assuming `self >= rhs`.
    ///
    /// # Arguments
    ///
    /// * `rhs` - Subtrahend (`<= self`).
    ///
    /// # Returns
    ///
    /// Difference `self - rhs`.
    pub(crate) fn sub_raw(&self, rhs: &Self) -> Self {
        let mut res = self.clone();
        res.sub_assign_raw(rhs);
        res
    }

    /// Shifts `self` left by 1 bit in place and sets LSB to `lsb`.
    ///
    /// # Arguments
    ///
    /// * `lsb` - Boolean least-significant bit shifted into bit 0.
    fn shl1_in_place(&mut self, lsb: bool) {
        let mut carry = u32::from(lsb);
        for limb in &mut self.0 {
            let next_carry = *limb >> 31;
            *limb = (*limb << 1) | carry;
            carry = next_carry;
        }
        if carry != 0 {
            self.0.push(carry);
        }
    }

    /// Subtracts `rhs` from `self` in place assuming `self >= rhs`.
    ///
    /// # Arguments
    ///
    /// * `rhs` - Subtrahend (`<= self`).
    fn sub_assign_raw(&mut self, rhs: &Self) {
        let mut borrow = 0u32;
        for (idx, lhs_limb) in self.0.iter_mut().enumerate() {
            let rhs_w = rhs.0.get(idx).copied().unwrap_or(0);
            let (d1, b1) = lhs_limb.overflowing_sub(rhs_w);
            let (d2, b2) = d1.overflowing_sub(borrow);
            *lhs_limb = d2;
            borrow = u32::from(b1 || b2);
        }
        self.normalize();
    }

    /// Multiplies `self * rhs` using base-`2^32` schoolbook limb multiplication.
    ///
    /// # Arguments
    ///
    /// * `rhs` - Multiplier.
    ///
    /// # Returns
    ///
    /// Full-width product `self * rhs`.
    fn mul_raw(&self, rhs: &Self) -> Self {
        let mut out = vec![0u32; self.0.len().saturating_add(rhs.0.len())];
        for (i, &lhs_w) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &rhs_w) in rhs.0.iter().enumerate() {
                let prod = u64::from(lhs_w)
                    .saturating_mul(u64::from(rhs_w))
                    .saturating_add(u64::from(
                        out.get(i.saturating_add(j)).copied().unwrap_or_default(),
                    ))
                    .saturating_add(carry);
                let bytes = prod.to_le_bytes();
                crate::error::slice_set(
                    out.as_mut(),
                    i.saturating_add(j),
                    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                );
                carry = prod >> 32;
            }
            let hi_bytes = carry.to_le_bytes();
            crate::error::slice_set(
                out.as_mut(),
                i.saturating_add(rhs.0.len()),
                u32::from_le_bytes([hi_bytes[0], hi_bytes[1], hi_bytes[2], hi_bytes[3]]),
            );
        }
        let mut res = Self(out);
        res.normalize();
        res
    }

    /// Reduces `self` modulo non-zero `modulus` using in-place bitwise shift-and-subtract.
    ///
    /// # Arguments
    ///
    /// * `modulus` - Positive modulus `m > 0`.
    ///
    /// # Returns
    ///
    /// Remainder `self mod modulus`.
    pub(crate) fn rem_mod(&self, modulus: &Self) -> Self {
        if self.cmp_val(modulus) == Ordering::Less {
            return self.clone();
        }
        let mut rem = Self(Vec::with_capacity(modulus.0.len().saturating_add(1)));
        for idx in (0..self.bit_len()).rev() {
            rem.shl1_in_place(self.bit(idx));
            if rem.cmp_val(modulus) != Ordering::Less {
                rem.sub_assign_raw(modulus);
            }
        }
        rem
    }

    /// Computes `(self + rhs) mod modulus` assuming `0 <= self, rhs < modulus`.
    ///
    /// # Arguments
    ///
    /// * `rhs` - Reduced right-hand addend `< modulus`.
    /// * `modulus` - Positive modulus.
    ///
    /// # Returns
    ///
    /// Reduced sum `(self + rhs) mod modulus`.
    pub(crate) fn add_mod(&self, rhs: &Self, modulus: &Self) -> Self {
        let sum = self.add_raw(rhs);
        if sum.cmp_val(modulus) == Ordering::Less {
            sum
        } else {
            sum.sub_raw(modulus)
        }
    }

    /// Computes `(self - rhs) mod modulus` assuming `0 <= self, rhs < modulus`.
    ///
    /// # Arguments
    ///
    /// * `rhs` - Reduced subtrahend `< modulus`.
    /// * `modulus` - Positive modulus.
    ///
    /// # Returns
    ///
    /// Reduced difference `(self - rhs) mod modulus`.
    pub(crate) fn sub_mod(&self, rhs: &Self, modulus: &Self) -> Self {
        if self.cmp_val(rhs) == Ordering::Less {
            self.add_raw(modulus).sub_raw(rhs)
        } else {
            self.sub_raw(rhs)
        }
    }

    /// Computes `(self * rhs) mod modulus` via schoolbook limb product and in-place reduction.
    ///
    /// # Arguments
    ///
    /// * `rhs` - Multiplier.
    /// * `modulus` - Positive modulus.
    ///
    /// # Returns
    ///
    /// Reduced product `(self * rhs) mod modulus`.
    pub(crate) fn mul_mod(&self, rhs: &Self, modulus: &Self) -> Self {
        self.mul_raw(rhs).rem_mod(modulus)
    }

    /// Computes `self^exp mod modulus` via left-to-right binary modular exponentiation.
    ///
    /// # Arguments
    ///
    /// * `exp` - Exponent.
    /// * `modulus` - Positive modulus `> 1`.
    ///
    /// # Returns
    ///
    /// Modular power `self^exp mod modulus`.
    pub(crate) fn pow_mod(&self, exp: &Self, modulus: &Self) -> Self {
        let base = self.rem_mod(modulus);
        let mut acc = Self(vec![1]);
        for idx in (0..exp.bit_len()).rev() {
            acc = acc.mul_mod(&acc, modulus);
            if exp.bit(idx) {
                acc = acc.mul_mod(&base, modulus);
            }
        }
        acc
    }
}

/// Strips optional ASN.1 DER positive-integer leading `0x00` sign bytes.
///
/// # Arguments
///
/// * `bytes` - Raw ASN.1 `INTEGER` value octets.
///
/// # Returns
///
/// Unsigned magnitude byte slice with leading zero padding removed.
pub(crate) fn trim_asn1_uint(mut bytes: &[u8]) -> &[u8] {
    while bytes.len() > 1 && bytes.first().copied().unwrap_or_default() == 0 {
        bytes = bytes.get(1..).unwrap_or_default();
    }
    bytes
}

/// Builds an RFC 8017 Section 9.2 `EMSA-PKCS1-v1_5` encoded message block of length `modulus_len`.
///
/// # Arguments
///
/// * `modulus_len` - RSA modulus byte length `k` (must be `>= 64`).
/// * `alg` - [`DigestAlgorithm`] selecting the `DigestInfo` ASN.1 prefix.
/// * `digest` - Raw computed message digest bytes.
///
/// # Returns
///
/// `Some(em)` when `modulus_len >= 64`, else `None`.
pub(crate) fn encode_pkcs1_v15_block(
    modulus_len: usize,
    alg: DigestAlgorithm,
    digest: &[u8],
) -> Option<Vec<u8>> {
    if modulus_len < 64 {
        return None;
    }
    let prefix = alg.pkcs1_digest_info_prefix();
    let t_len = prefix.len().saturating_add(digest.len());
    let ps_len = modulus_len.saturating_sub(t_len).saturating_sub(3);
    let mut em = Vec::with_capacity(modulus_len);
    em.push(0x00);
    em.push(0x01);
    em.resize(ps_len.saturating_add(2), 0xFF);
    em.push(0x00);
    em.extend_from_slice(prefix);
    em.extend_from_slice(digest);
    Some(em)
}

/// Verifies an `RSA` `RSASSA-PKCS1-v1_5` signature over `message`.
///
/// # Arguments
///
/// * `modulus` - RSA public modulus `n` octets from `RSAPublicKey`.
/// * `exponent` - RSA public exponent `e` octets from `RSAPublicKey`.
/// * `signature` - Raw `encryptedDigest` / `signatureValue` octets.
/// * `alg` - [`DigestAlgorithm`] used to hash `message`.
/// * `message` - Signed payload bytes (`SpcIndirectDataContent` body, `authenticatedAttributes` SET, or `TBSCertificate`).
///
/// # Returns
///
/// `true` if `signature^exponent mod modulus` matches the exact RFC 8017 `EMSA-PKCS1-v1_5` block for `message`.
#[must_use]
pub fn verify_rsa_pkcs1_v15(
    modulus: &[u8],
    exponent: &[u8],
    signature: &[u8],
    alg: DigestAlgorithm,
    message: &[u8],
) -> bool {
    let mod_trimmed = trim_asn1_uint(modulus);
    let exp_trimmed = trim_asn1_uint(exponent);
    let k = mod_trimmed.len();
    let digest = alg.compute(message);
    let Some(expected_em) = encode_pkcs1_v15_block(k, alg, &digest) else {
        return false;
    };
    if signature.len() != k
        || (mod_trimmed
            .get(k.saturating_sub(1))
            .copied()
            .unwrap_or_default()
            & 1)
            == 0
    {
        return false;
    }
    let mod_big = BigUint::from_be_bytes(mod_trimmed);
    let exp_big = BigUint::from_be_bytes(exp_trimmed);
    let sig_big = BigUint::from_be_bytes(signature);
    if exp_big.is_zero() || sig_big.cmp_val(&mod_big) != Ordering::Less {
        return false;
    }

    let actual_em = sig_big.pow_mod(&exp_big, &mod_big).to_be_bytes_padded(k);
    actual_em == expected_em
}

/// Signs `message` with an `RSA` private exponent `private_exp` using `RSASSA-PKCS1-v1_5`.
///
/// # Arguments
///
/// * `modulus` - RSA modulus `n` big-endian octets (must be at least 64 bytes).
/// * `private_exp` - RSA private exponent `d` big-endian octets.
/// * `alg` - [`DigestAlgorithm`] used to hash `message`.
/// * `message` - Payload bytes to sign.
///
/// # Returns
///
/// `Some(signature)` of length `k`, or `None` if `modulus` is shorter than 64 bytes.
#[must_use]
pub fn sign_rsa_pkcs1_v15(
    modulus: &[u8],
    private_exp: &[u8],
    alg: DigestAlgorithm,
    message: &[u8],
) -> Option<Vec<u8>> {
    let mod_trimmed = trim_asn1_uint(modulus);
    let k = mod_trimmed.len();
    let digest = alg.compute(message);
    let em = encode_pkcs1_v15_block(k, alg, &digest)?;
    let mod_big = BigUint::from_be_bytes(mod_trimmed);
    let d_big = BigUint::from_be_bytes(trim_asn1_uint(private_exp));
    let m_big = BigUint::from_be_bytes(&em);
    Some(m_big.pow_mod(&d_big, &mod_big).to_be_bytes_padded(k))
}

/// `NIST P-256` (`secp256r1`) prime field modulus `p`.
pub(crate) const P256_P: [u8; 32] = [
    0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
];

/// `NIST P-256` (`secp256r1`) curve parameter `b`.
const P256_B: [u8; 32] = [
    0x5A, 0xC6, 0x35, 0xD8, 0xAA, 0x3A, 0x93, 0xE7, 0xB3, 0xEB, 0xBD, 0x55, 0x76, 0x98, 0x86, 0xBC,
    0x65, 0x1D, 0x06, 0xB0, 0xCC, 0x53, 0xB0, 0xF6, 0x3B, 0xCE, 0x3C, 0x3E, 0x27, 0xD2, 0x60, 0x4B,
];

/// `NIST P-256` (`secp256r1`) subgroup order `n`.
pub(crate) const P256_N: [u8; 32] = [
    0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    0xBC, 0xE6, 0xFA, 0xAD, 0xA7, 0x17, 0x9E, 0x84, 0xF3, 0xB9, 0xCA, 0xC2, 0xFC, 0x63, 0x25, 0x51,
];

/// `NIST P-256` generator point `G.x`.
pub(crate) const P256_GX: [u8; 32] = [
    0x6B, 0x17, 0xD1, 0xF2, 0xE1, 0x2C, 0x42, 0x47, 0xF8, 0xBC, 0xE6, 0xE5, 0x63, 0xA4, 0x40, 0xF2,
    0x77, 0x03, 0x7D, 0x81, 0x2D, 0xEB, 0x33, 0xA0, 0xF4, 0xA1, 0x39, 0x45, 0xD8, 0x98, 0xC2, 0x96,
];

/// `NIST P-256` generator point `G.y`.
pub(crate) const P256_GY: [u8; 32] = [
    0x4F, 0xE3, 0x42, 0xE2, 0xFE, 0x1A, 0x7F, 0x9B, 0x8E, 0xE7, 0xEB, 0x4A, 0x7C, 0x0F, 0x9E, 0x16,
    0x2B, 0xCE, 0x33, 0x57, 0x6B, 0x31, 0x5E, 0xCE, 0xCB, 0xB6, 0x40, 0x68, 0x37, 0xBF, 0x51, 0xF5,
];

/// Affine point `(x, y)` or point-at-infinity (`None`) on `secp256r1`.
type AffinePoint = Option<(BigUint, BigUint)>;

/// Jacobian projective point `(X, Y, Z)` representing affine `(X / Z^2, Y / Z^3)` on `secp256r1`.
#[derive(Debug, Clone)]
pub(crate) struct JacobianPoint {
    /// Projective `X` coordinate.
    pub(crate) x: BigUint,
    /// Projective `Y` coordinate.
    pub(crate) y: BigUint,
    /// Projective `Z` coordinate (`0` denotes point at infinity).
    pub(crate) z: BigUint,
}

impl JacobianPoint {
    /// Constructs the Jacobian point at infinity `(0, 0, 0)`.
    ///
    /// # Returns
    ///
    /// Point at infinity.
    pub(crate) const fn infinity() -> Self {
        Self {
            x: BigUint(Vec::new()),
            y: BigUint(Vec::new()),
            z: BigUint(Vec::new()),
        }
    }
}

/// Doubles a Jacobian projective point `pt` on `secp256r1` (`a = -3`) without modular inversions.
///
/// # Arguments
///
/// * `pt` - Jacobian point to double.
/// * `field_p` - Prime modulus `P256_P`.
///
/// # Returns
///
/// Doubled Jacobian point `2 * pt`.
pub(crate) fn p256_jacobian_double(pt: &JacobianPoint, field_p: &BigUint) -> JacobianPoint {
    if pt.z.is_zero() || pt.y.is_zero() {
        return JacobianPoint::infinity();
    }
    let zz = pt.z.mul_mod(&pt.z, field_p);
    let yy = pt.y.mul_mod(&pt.y, field_p);
    let yyyy = yy.mul_mod(&yy, field_p);
    let x_plus_zz = pt.x.add_mod(&zz, field_p);
    let x_minus_zz = pt.x.sub_mod(&zz, field_p);
    let three = BigUint::from_be_bytes(&[3]);
    let m_slope = three.mul_mod(&x_plus_zz.mul_mod(&x_minus_zz, field_p), field_p);
    let s_term = BigUint::from_be_bytes(&[4]).mul_mod(&pt.x.mul_mod(&yy, field_p), field_p);
    let two_s = s_term.add_mod(&s_term, field_p);
    let x3 = m_slope.mul_mod(&m_slope, field_p).sub_mod(&two_s, field_p);
    let eight_yyyy = BigUint::from_be_bytes(&[8]).mul_mod(&yyyy, field_p);
    let y3 = m_slope
        .mul_mod(&s_term.sub_mod(&x3, field_p), field_p)
        .sub_mod(&eight_yyyy, field_p);
    let two_y = pt.y.add_mod(&pt.y, field_p);
    let z3 = two_y.mul_mod(&pt.z, field_p);
    JacobianPoint {
        x: x3,
        y: y3,
        z: z3,
    }
}

/// Adds a Jacobian point `pt_p` and an affine point `(qx, qy)` on `secp256r1` without modular inversions.
///
/// # Arguments
///
/// * `pt_p` - Jacobian accumulator point.
/// * `qx` - Affine `X` coordinate of the second point.
/// * `qy` - Affine `Y` coordinate of the second point.
/// * `field_p` - Prime modulus `P256_P`.
///
/// # Returns
///
/// Sum `pt_p + (qx, qy)` in Jacobian coordinates.
pub(crate) fn p256_jacobian_add_affine(
    pt_p: &JacobianPoint,
    qx: &BigUint,
    qy: &BigUint,
    field_p: &BigUint,
) -> JacobianPoint {
    if pt_p.z.is_zero() {
        return JacobianPoint {
            x: qx.clone(),
            y: qy.clone(),
            z: BigUint::from_be_bytes(&[1]),
        };
    }
    let z1z1 = pt_p.z.mul_mod(&pt_p.z, field_p);
    let u2 = qx.mul_mod(&z1z1, field_p);
    let s2 = qy.mul_mod(&pt_p.z.mul_mod(&z1z1, field_p), field_p);
    if pt_p.x == u2 {
        if pt_p.y == s2 {
            return p256_jacobian_double(pt_p, field_p);
        }
        return JacobianPoint::infinity();
    }
    let h_diff = u2.sub_mod(&pt_p.x, field_p);
    let hh = h_diff.mul_mod(&h_diff, field_p);
    let hhh = h_diff.mul_mod(&hh, field_p);
    let r_diff = s2.sub_mod(&pt_p.y, field_p);
    let v_term = pt_p.x.mul_mod(&hh, field_p);
    let x3 = r_diff
        .mul_mod(&r_diff, field_p)
        .sub_mod(&hhh, field_p)
        .sub_mod(&v_term.add_mod(&v_term, field_p), field_p);
    let y3 = r_diff
        .mul_mod(&v_term.sub_mod(&x3, field_p), field_p)
        .sub_mod(&pt_p.y.mul_mod(&hhh, field_p), field_p);
    let z3 = pt_p.z.mul_mod(&h_diff, field_p);
    JacobianPoint {
        x: x3,
        y: y3,
        z: z3,
    }
}

/// Converts a Jacobian point `pt` back to affine `(x, y)` using a single Fermat inversion.
///
/// # Arguments
///
/// * `pt` - Jacobian point to normalize.
/// * `field_p` - Prime modulus `P256_P`.
/// * `p_minus_2` - Exponent `p - 2`.
///
/// # Returns
///
/// `Some((x, y))` or `None` if `pt` is at infinity.
pub(crate) fn p256_jacobian_to_affine(
    pt: &JacobianPoint,
    field_p: &BigUint,
    p_minus_2: &BigUint,
) -> AffinePoint {
    if pt.z.is_zero() {
        return None;
    }
    let z_inv = pt.z.pow_mod(p_minus_2, field_p);
    let z_inv2 = z_inv.mul_mod(&z_inv, field_p);
    let z_inv3 = z_inv2.mul_mod(&z_inv, field_p);
    Some((
        pt.x.mul_mod(&z_inv2, field_p),
        pt.y.mul_mod(&z_inv3, field_p),
    ))
}

/// Computes scalar multiple `scalar * base_pt` on `secp256r1` in Jacobian coordinates.
///
/// # Arguments
///
/// * `scalar` - Non-negative scalar multiplier.
/// * `base_pt` - Affine curve point `(x, y)` to multiply.
/// * `field_p` - Prime modulus `P256_P`.
///
/// # Returns
///
/// Resulting [`JacobianPoint`] `scalar * base_pt`.
fn p256_scalar_mul_jacobian(
    scalar: &BigUint,
    base_pt: &(BigUint, BigUint),
    field_p: &BigUint,
) -> JacobianPoint {
    let mut acc = JacobianPoint::infinity();
    for idx in (0..scalar.bit_len()).rev() {
        acc = p256_jacobian_double(&acc, field_p);
        if scalar.bit(idx) {
            acc = p256_jacobian_add_affine(&acc, &base_pt.0, &base_pt.1, field_p);
        }
    }
    acc
}

/// Verifies that `val` satisfies `1 <= val < bound`.
///
/// # Arguments
///
/// * `val` - Candidate scalar value.
/// * `bound` - Exclusive upper bound `n`.
///
/// # Returns
///
/// `true` when `1 <= val < bound`.
fn is_in_scalar_range(val: &BigUint, bound: &BigUint) -> bool {
    !val.is_zero() && val.cmp_val(bound) == Ordering::Less
}

/// Verifies a `NIST P-256` (`secp256r1`) `ECDSA` signature `(r, s)` over `message`.
///
/// # Arguments
///
/// * `uncompressed_pub_key` - 65-byte uncompressed SEC1 point `0x04 || Qx:32 || Qy:32`.
/// * `sig_r` - `ECDSA-Sig-Value.r` integer octets.
/// * `sig_s` - `ECDSA-Sig-Value.s` integer octets.
/// * `alg` - [`DigestAlgorithm`] used to hash `message`.
/// * `message` - Signed payload bytes.
///
/// # Returns
///
/// `true` if `uncompressed_pub_key` lies on `secp256r1` and `(sig_r, sig_s)` is a valid `ECDSA` signature.
#[must_use]
pub fn verify_ecdsa_p256(
    uncompressed_pub_key: &[u8],
    sig_r: &[u8],
    sig_s: &[u8],
    alg: DigestAlgorithm,
    message: &[u8],
) -> bool {
    if uncompressed_pub_key.len() != 65
        || uncompressed_pub_key.first().copied().unwrap_or_default() != 0x04
    {
        return false;
    }
    let field_p = BigUint::from_be_bytes(&P256_P);
    let order_n = BigUint::from_be_bytes(&P256_N);
    let coeff_b = BigUint::from_be_bytes(&P256_B);
    let coeff_a = field_p.sub_raw(&BigUint::from_be_bytes(&[3]));
    let p_minus_2 = field_p.sub_raw(&BigUint::from_be_bytes(&[2]));
    let n_minus_2 = order_n.sub_raw(&BigUint::from_be_bytes(&[2]));

    let qx = BigUint::from_be_bytes(uncompressed_pub_key.get(1..33).unwrap_or_default());
    let qy = BigUint::from_be_bytes(uncompressed_pub_key.get(33..65).unwrap_or_default());
    if qx.cmp_val(&field_p) != Ordering::Less || qy.cmp_val(&field_p) != Ordering::Less {
        return false;
    }

    let lhs = qy.mul_mod(&qy, &field_p);
    let qx3 = qx.mul_mod(&qx, &field_p).mul_mod(&qx, &field_p);
    let rhs = qx3
        .add_mod(&coeff_a.mul_mod(&qx, &field_p), &field_p)
        .add_mod(&coeff_b, &field_p);
    if lhs != rhs {
        return false;
    }

    let r_val = BigUint::from_be_bytes(trim_asn1_uint(sig_r));
    let s_val = BigUint::from_be_bytes(trim_asn1_uint(sig_s));
    if !is_in_scalar_range(&r_val, &order_n) || !is_in_scalar_range(&s_val, &order_n) {
        return false;
    }

    let digest = alg.compute(message);
    let z_val = BigUint::from_be_bytes(&digest).rem_mod(&order_n);
    let w_inv = s_val.pow_mod(&n_minus_2, &order_n);
    let u1 = z_val.mul_mod(&w_inv, &order_n);
    let u2 = r_val.mul_mod(&w_inv, &order_n);

    let gx = BigUint::from_be_bytes(&P256_GX);
    let gy = BigUint::from_be_bytes(&P256_GY);
    let max_bits = u1.bit_len().max(u2.bit_len());
    let mut sum_jac = JacobianPoint::infinity();
    for idx in (0..max_bits).rev() {
        sum_jac = p256_jacobian_double(&sum_jac, &field_p);
        if u1.bit(idx) {
            sum_jac = p256_jacobian_add_affine(&sum_jac, &gx, &gy, &field_p);
        }
        if u2.bit(idx) {
            sum_jac = p256_jacobian_add_affine(&sum_jac, &qx, &qy, &field_p);
        }
    }
    let Some((rx, _ry)) = p256_jacobian_to_affine(&sum_jac, &field_p, &p_minus_2) else {
        return false;
    };
    rx.rem_mod(&order_n) == r_val
}

/// Derives the 65-byte uncompressed `NIST P-256` public key `0x04 || Qx || Qy` and deterministic `(r, s)` signature.
///
/// # Arguments
///
/// * `priv_scalar` - 32-byte non-zero private key scalar `1 <= d < n`.
/// * `nonce_k` - 32-byte non-zero signing nonce `1 <= k < n`.
/// * `alg` - [`DigestAlgorithm`] used to hash `message`.
/// * `message` - Payload bytes to sign.
///
/// # Returns
///
/// `Some((pub_key_65, r_32, s_32))` on valid parameters, or `None` if scalars or `(r, s)` are out of range.
#[must_use]
pub fn sign_ecdsa_p256_with_nonce(
    priv_scalar: &[u8; 32],
    nonce_k: &[u8; 32],
    alg: DigestAlgorithm,
    message: &[u8],
) -> Option<([u8; 65], Vec<u8>, Vec<u8>)> {
    let field_p = BigUint::from_be_bytes(&P256_P);
    let order_n = BigUint::from_be_bytes(&P256_N);
    let p_minus_2 = field_p.sub_raw(&BigUint::from_be_bytes(&[2]));
    let n_minus_2 = order_n.sub_raw(&BigUint::from_be_bytes(&[2]));
    let gen_pt = (
        BigUint::from_be_bytes(&P256_GX),
        BigUint::from_be_bytes(&P256_GY),
    );

    let d_val = BigUint::from_be_bytes(priv_scalar);
    let k_val = BigUint::from_be_bytes(nonce_k);
    if !is_in_scalar_range(&d_val, &order_n) || !is_in_scalar_range(&k_val, &order_n) {
        return None;
    }
    let q_jac = p256_scalar_mul_jacobian(&d_val, &gen_pt, &field_p);
    let k_jac = p256_scalar_mul_jacobian(&k_val, &gen_pt, &field_p);
    let (qx, qy) = p256_jacobian_to_affine(&q_jac, &field_p, &p_minus_2)?;
    let (kx, _ky) = p256_jacobian_to_affine(&k_jac, &field_p, &p_minus_2)?;
    let r_val = kx.rem_mod(&order_n);

    let z_val = BigUint::from_be_bytes(&alg.compute(message)).rem_mod(&order_n);
    let k_inv = k_val.pow_mod(&n_minus_2, &order_n);
    let s_val = k_inv.mul_mod(
        &z_val.add_mod(&r_val.mul_mod(&d_val, &order_n), &order_n),
        &order_n,
    );
    if s_val.is_zero() {
        return None;
    }

    let mut pub_key = [0u8; 65];
    pub_key[0] = 0x04;
    pub_key[1..33].copy_from_slice(&qx.to_be_bytes_padded(32));
    pub_key[33..65].copy_from_slice(&qy.to_be_bytes_padded(32));
    Some((
        pub_key,
        r_val.to_be_bytes_padded(32),
        s_val.to_be_bytes_padded(32),
    ))
}
