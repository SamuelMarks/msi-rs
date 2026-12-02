//! Canonical Huffman prefix tree encoding and decoding for Microsoft LZX.

use super::decoder::LzxBitReader;
use super::LZX_MIN_WINDOW_BITS;
use crate::cab::folder::CompressionType;
use crate::error::{CodecDirection, MsiError, Result};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Canonical prefix Huffman decoding and encoding tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HuffmanTree {
    /// Binary tree nodes stored as `[left_child, right_child]`.
    ///
    /// If high bit `0x8000` is set, the node represents a leaf symbol (`val & 0x7FFF`).
    pub(crate) nodes: Vec<[u16; 2]>,
    /// Array of symbol code lengths (0 means symbol is unused).
    pub(crate) code_lengths: Vec<u8>,
}

impl HuffmanTree {
    /// Builds a canonical [`HuffmanTree`] from symbol code lengths.
    ///
    /// # Arguments
    ///
    /// * `lengths` - Slice of code lengths for each symbol in the alphabet.
    ///
    /// # Returns
    ///
    /// A constructed [`HuffmanTree`] on success.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if the code lengths represent an oversubscribed or invalid tree.
    pub fn from_lengths(lengths: &[u8]) -> Result<Self> {
        let mut count = [0u32; 17];
        let mut single_len1_sym: Option<u16> = None;
        let mut active_count = 0usize;

        for (sym, &len) in lengths.iter().enumerate() {
            if len > 16 {
                return Err(MsiError::CabinetCodec {
                    codec: CompressionType::Lzx {
                        window_bits: LZX_MIN_WINDOW_BITS,
                    },
                    direction: CodecDirection::Decompress,
                    reason: format!("Huffman code length {len} exceeds 16 bits"),
                });
            }
            if len > 0 {
                active_count = active_count.saturating_add(1);
                if len == 1 {
                    single_len1_sym = u16::try_from(sym).ok();
                }
                let idx_v = usize::from(len);
                let next_v = count
                    .get(idx_v)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                crate::error::slice_set(count.as_mut(), idx_v, next_v);
            }
        }

        let mut kraft = 0u64;
        for (bits, &cnt) in count.iter().enumerate().skip(1) {
            kraft = kraft.saturating_add(u64::from(cnt) << (16usize.saturating_sub(bits)));
        }
        if kraft > (1u64 << 16) {
            return Err(MsiError::CabinetCodec {
                codec: CompressionType::Lzx {
                    window_bits: LZX_MIN_WINDOW_BITS,
                },
                direction: CodecDirection::Decompress,
                reason: "oversubscribed LZX Huffman tree".to_string(),
            });
        }

        // Degenerate 1-symbol LZX tree (allowed by Microsoft LZX spec: both bit 0 and bit 1 map to the single symbol).
        if active_count == 1 {
            if let Some(sym) = single_len1_sym {
                let leaf = 0x8000 | sym;
                return Ok(Self {
                    nodes: vec![[leaf, leaf]],
                    code_lengths: lengths.to_vec(),
                });
            }
        }

        let mut next_code = [0u32; 17];
        let mut code = 0u32;
        for bits in 1usize..=16 {
            code = code.saturating_add(
                count
                    .get(bits.saturating_sub(1))
                    .copied()
                    .unwrap_or_default(),
            ) << 1;
            crate::error::slice_set(next_code.as_mut(), bits, code);
        }

        let mut nodes = vec![[0u16; 2]];
        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let len_usize = usize::from(len);
            let sym_code = next_code.get(len_usize).copied().unwrap_or_default();
            crate::error::slice_set(next_code.as_mut(), len_usize, sym_code.saturating_add(1));

            let mut curr = 0usize;
            for bit_pos in (0..len).rev() {
                let bit = usize::try_from((sym_code >> bit_pos) & 1).unwrap_or(0);
                let is_leaf = bit_pos == 0;
                if is_leaf {
                    let sym_u16 = u16::try_from(sym).unwrap_or(0);
                    let mut pair = nodes.get(curr).copied().unwrap_or_default();
                    crate::error::slice_set(pair.as_mut(), bit, 0x8000 | sym_u16);
                    crate::error::slice_set(nodes.as_mut(), curr, pair);
                } else {
                    let existing = nodes
                        .get(curr)
                        .and_then(|n| n.get(bit).copied())
                        .unwrap_or(0);
                    if existing == 0 {
                        let new_idx = u16::try_from(nodes.len()).unwrap_or(0);
                        nodes.push([0, 0]);
                        let mut pair = nodes.get(curr).copied().unwrap_or_default();
                        crate::error::slice_set(pair.as_mut(), bit, new_idx);
                        crate::error::slice_set(nodes.as_mut(), curr, pair);
                        curr = usize::from(new_idx);
                    } else {
                        curr = usize::from(existing);
                    }
                }
            }
        }

        Ok(Self {
            nodes,
            code_lengths: lengths.to_vec(),
        })
    }

    /// Decodes a single symbol from the MSB-first LZX bitstream.
    ///
    /// # Arguments
    ///
    /// * `reader` - Active [`LzxBitReader`] positioned at the next prefix code.
    ///
    /// # Returns
    ///
    /// Decoded symbol index.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if the tree is empty/corrupt or the bitstream ends.
    pub fn decode_symbol(&self, reader: &mut LzxBitReader<'_>) -> Result<u16> {
        if self.nodes.is_empty() {
            return Err(MsiError::CabinetCodec {
                codec: CompressionType::Lzx {
                    window_bits: LZX_MIN_WINDOW_BITS,
                },
                direction: CodecDirection::Decompress,
                reason: "empty Huffman tree".to_string(),
            });
        }

        let mut curr = 0usize;
        loop {
            let bit = usize::from(reader.read_bit()?);
            let node = self.nodes.get(curr).copied().unwrap_or_default();
            let next = node.get(bit).copied().unwrap_or(0);
            if next == 0 {
                return Err(MsiError::CabinetCodec {
                    codec: CompressionType::Lzx {
                        window_bits: LZX_MIN_WINDOW_BITS,
                    },
                    direction: CodecDirection::Decompress,
                    reason: "invalid Huffman code encountered".to_string(),
                });
            }
            if (next & 0x8000) != 0 {
                return Ok(next & 0x7FFF);
            }
            curr = usize::from(next);
            if curr >= self.nodes.len() {
                return Err(MsiError::CabinetCodec {
                    codec: CompressionType::Lzx {
                        window_bits: LZX_MIN_WINDOW_BITS,
                    },
                    direction: CodecDirection::Decompress,
                    reason: "corrupted Huffman tree index".to_string(),
                });
            }
        }
    }

    /// Returns the symbol code lengths.
    ///
    /// # Returns
    ///
    /// Slice of code bit-lengths indexed by symbol number.
    #[must_use]
    pub fn code_lengths(&self) -> &[u8] {
        &self.code_lengths
    }

    /// Computes canonical `(code, length)` tuples for each symbol.
    ///
    /// # Returns
    ///
    /// Vector of `(canonical_code, bit_length)` pairs for every symbol in the alphabet.
    #[must_use]
    pub fn canonical_codes(&self) -> Vec<(u16, u8)> {
        let mut count = [0u32; 17];
        for &len in &self.code_lengths {
            if len > 0 {
                let idx_v = usize::from(len);
                let next_v = count
                    .get(idx_v)
                    .copied()
                    .unwrap_or_default()
                    .saturating_add(1);
                crate::error::slice_set(count.as_mut(), idx_v, next_v);
            }
        }

        let mut next_code = [0u32; 17];
        let mut code = 0u32;
        for l in 1_usize..=16 {
            code = code.saturating_add(count.get(l.saturating_sub(1)).copied().unwrap_or_default())
                << 1;
            crate::error::slice_set(next_code.as_mut(), l, code);
        }

        let mut codes = Vec::with_capacity(self.code_lengths.len());
        for &len in &self.code_lengths {
            if len == 0 {
                codes.push((0, 0));
            } else {
                let idx_v = usize::from(len);
                let cur_code = next_code.get(idx_v).copied().unwrap_or_default();
                let c = u16::try_from(cur_code).unwrap_or(0);
                crate::error::slice_set(next_code.as_mut(), idx_v, cur_code.saturating_add(1));
                codes.push((c, len));
            }
        }
        codes
    }
}

/// Decodes an array of code lengths using the pre-tree and delta encoding relative to previous lengths.
///
/// Implements Section 2.2.4 of `[MS-PATCH]` (Microsoft LZX Specification).
///
/// # Arguments
///
/// * `reader` - Bitstream reader.
/// * `pre_tree` - Constructed 20-symbol pre-tree.
/// * `lengths` - Target slice to populate with decoded lengths.
/// * `prev_lengths` - Previous block's code lengths for mod-17 delta calculation.
///
/// # Errors
///
/// Returns [`MsiError::CabinetCodec`] on invalid bitstream symbols.
///
/// # Returns
///
/// `Ok(())` when the Huffman code lengths are decoded.
pub fn decode_tree_lengths(
    reader: &mut LzxBitReader<'_>,
    pre_tree: &HuffmanTree,
    lengths: &mut [u8],
    prev_lengths: &[u8],
) -> Result<()> {
    let mut i = 0;
    while i < lengths.len() {
        let sym = pre_tree.decode_symbol(reader)?;
        if sym <= 16 {
            let prev = if i < prev_lengths.len() {
                prev_lengths.get(i).copied().unwrap_or_default()
            } else {
                0
            };
            let sym_u8 = u8::try_from(sym).unwrap_or(0);
            let val = prev.saturating_add(17).saturating_sub(sym_u8) % 17;
            crate::error::slice_set(lengths, i, val);
            i = i.saturating_add(1);
        } else if sym == 17 {
            let count = usize::try_from(reader.read_bits(4)?)
                .unwrap_or(0)
                .saturating_add(4);
            let end = i.saturating_add(count).min(lengths.len());
            for item in lengths.iter_mut().take(end).skip(i) {
                *item = 0;
            }
            i = end;
        } else if sym == 18 {
            let count = usize::try_from(reader.read_bits(5)?)
                .unwrap_or(0)
                .saturating_add(20);
            let end = i.saturating_add(count).min(lengths.len());
            for item in lengths.iter_mut().take(end).skip(i) {
                *item = 0;
            }
            i = end;
        } else {
            let count = usize::try_from(reader.read_bits(1)?)
                .unwrap_or(0)
                .saturating_add(4);
            let next_sym = pre_tree.decode_symbol(reader)?;
            let prev = if i < prev_lengths.len() {
                prev_lengths.get(i).copied().unwrap_or_default()
            } else {
                0
            };
            let val = if next_sym <= 16 {
                let next_u8 = u8::try_from(next_sym).unwrap_or(0);
                prev.saturating_add(17).saturating_sub(next_u8) % 17
            } else {
                0
            };
            let end = i.saturating_add(count).min(lengths.len());
            for item in lengths.iter_mut().take(end).skip(i) {
                *item = val;
            }
            i = end;
        }
    }
    Ok(())
}

/// Generates complete canonical Huffman code lengths from an alphabet frequency distribution.
///
/// Ensures complete Kraft-McMillan trees ($\sum 2^{-L_i} = 1$) whenever at least one symbol is
/// active so strict decoders (`fdi.dll`, `expand.exe`, `libmspack`, `libarchive`) accept the tree.
///
/// # Arguments
///
/// * `freqs` - Frequency counts for each symbol.
/// * `max_bits` - Maximum allowed code length (`16` for main/length, `15` for pre-tree, `7` for aligned).
///
/// # Returns
///
/// Vector of code lengths for each symbol.
#[must_use]
pub fn compute_huffman_lengths(freqs: &[u32], max_bits: u8) -> Vec<u8> {
    let active_symbols: Vec<(usize, u32)> = freqs
        .iter()
        .enumerate()
        .filter(|(_, &f)| f > 0)
        .map(|(i, &f)| (i, f))
        .collect();

    let mut lengths = vec![0u8; freqs.len()];
    if active_symbols.is_empty() {
        return lengths;
    }
    if active_symbols.len() == 1 {
        let sym_idx = active_symbols.first().copied().unwrap_or_default().0;
        crate::error::slice_set(&mut lengths, sym_idx, 1);
        if freqs.len() >= 2 {
            let companion = usize::from(sym_idx == 0);
            crate::error::slice_set(&mut lengths, companion, 1);
        }
        return lengths;
    }

    let mut current_weights: Vec<u64> = active_symbols.iter().map(|&(_, f)| u64::from(f)).collect();

    loop {
        let mut heap = BinaryHeap::new();
        let mut tree_nodes: Vec<(Option<usize>, Option<usize>)> = Vec::new();

        for (idx, &w) in current_weights.iter().enumerate() {
            let node_id = tree_nodes.len();
            tree_nodes.push((None, None));
            heap.push(Reverse((w, node_id, Some(idx))));
        }

        while let (Some(Reverse((w1, n1, _))), Some(Reverse((w2, n2, _)))) =
            (heap.pop(), heap.pop())
        {
            let parent_id = tree_nodes.len();
            tree_nodes.push((Some(n1), Some(n2)));
            heap.push(Reverse((w1.saturating_add(w2), parent_id, None)));
        }

        let root = tree_nodes.len().saturating_sub(1);
        let mut depths = vec![0u8; tree_nodes.len()];
        let mut stack = vec![(root, 0u8)];

        while let Some((node_idx, d)) = stack.pop() {
            crate::error::slice_set(depths.as_mut(), node_idx, d);
            let (left, right) = tree_nodes.get(node_idx).copied().unwrap_or_default();
            if let Some(l) = left {
                stack.push((l, d.saturating_add(1)));
            }
            if let Some(r) = right {
                stack.push((r, d.saturating_add(1)));
            }
        }

        let max_depth = active_symbols
            .iter()
            .enumerate()
            .map(|(idx, _)| depths.get(idx).copied().unwrap_or_default())
            .max()
            .unwrap_or(0);

        if max_depth <= max_bits {
            for (idx, &(sym, _)) in active_symbols.iter().enumerate() {
                crate::error::slice_set(
                    lengths.as_mut(),
                    sym,
                    depths.get(idx).copied().unwrap_or_default().max(1),
                );
            }
            break;
        }

        for w in &mut current_weights {
            *w = (*w).div_ceil(2);
        }
    }

    lengths
}
