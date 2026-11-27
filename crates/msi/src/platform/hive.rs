//! Windows Binary `regf` Offline Registry Hive Parser & Serializer.
//!
//! Grounded directly in the Windows NT Registry File Format specification:
//! - Base block (`regf`) header parsing and XOR-32 checksum calculation.
//! - Hive bins (`hbin`) allocation and traversal.
//! - Key nodes (`nk`), value nodes (`vk`), and subkey hash leaf structures (`lh`, `lf`).
//! - Full offline in-memory modification and serialization back to valid registry hives.

use crate::error::{MsiError, Result};
pub use crate::platform::registry::types::{RegistryValue, RegistryValueType};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Compatibility type alias mapping offline `regf` cell payloads to the canonical [`RegistryValue`].
pub type OfflineRegistryData = RegistryValue;

/// Intermediate tree node used to serialize flat `KeyPath` maps into hierarchical `nk`/`lh`/`vk` cells.
#[derive(Default)]
struct HiveTreeNode {
    /// Values attached directly to this key.
    values: BTreeMap<String, OfflineRegistryData>,
    /// Child subkeys keyed by single path segment.
    children: BTreeMap<String, Self>,
}

/// Binary cell arena accumulating 8-byte aligned allocated cells inside an `hbin` block.
#[derive(Default)]
struct HiveCellArena {
    /// Raw cell bytes starting immediately after the 32-byte `hbin` header.
    cells: Vec<u8>,
}

impl HiveCellArena {
    /// Allocates an 8-byte aligned cell prefixed with its negative 32-bit byte size and returns
    /// its relative offset from the start of the `hbin` region (`>= 32`).
    fn alloc_cell(&mut self, payload: &[u8]) -> u32 {
        let cell_offset = u32::try_from(self.cells.len())
            .unwrap_or(0)
            .saturating_add(32);
        let total_len = payload.len().saturating_add(4).saturating_add(7) & !7;
        let neg_len = (i32::try_from(total_len).unwrap_or(8)).saturating_neg();
        self.cells.extend_from_slice(&neg_len.to_le_bytes());
        self.cells.extend_from_slice(payload);
        let pad = total_len.saturating_sub(payload.len().saturating_add(4));
        self.cells.resize(self.cells.len().saturating_add(pad), 0);
        cell_offset
    }

    /// Encodes a key or value name into `(flags_mask, encoded_bytes)`, using compact ASCII when possible
    /// or UTF-16LE when non-ASCII code points are present.
    fn encode_name(name: &str, ascii_flag: u16) -> (u16, Vec<u8>) {
        if name.is_ascii() {
            (ascii_flag, name.as_bytes().to_vec())
        } else {
            let mut utf16 = Vec::with_capacity(name.len().saturating_mul(2));
            for unit in name.encode_utf16() {
                utf16.extend_from_slice(&unit.to_le_bytes());
            }
            (0, utf16)
        }
    }

    /// Computes the Windows NT `lh` subkey name hash for fast lookup leaf entries.
    fn compute_lh_hash(name: &str) -> u32 {
        let mut hash: u32 = 0;
        for ch in name.chars() {
            hash = hash
                .wrapping_mul(37)
                .wrapping_add(u32::from(ch.to_ascii_uppercase()));
        }
        hash
    }

    /// Serializes a single `vk` value cell (using inline 4-byte storage for `REG_DWORD`) and returns its offset.
    fn emit_vk(&mut self, name: &str, data: &OfflineRegistryData) -> u32 {
        let (flags, name_bytes) = Self::encode_name(name, 0x0001);
        let (data_size_field, data_offset_field) = match data {
            OfflineRegistryData::Dword(v) => (0x8000_0004u32, *v),
            other => {
                let raw = other.to_bytes();
                let len_u32 = u32::try_from(raw.len()).unwrap_or(0);
                let data_off = self.alloc_cell(&raw);
                (len_u32, data_off)
            }
        };

        let name_len = u16::try_from(name_bytes.len()).unwrap_or(0);
        let mut vk = Vec::with_capacity(name_bytes.len().saturating_add(20));
        vk.extend_from_slice(b"vk");
        vk.extend_from_slice(&name_len.to_le_bytes());
        vk.extend_from_slice(&data_size_field.to_le_bytes());
        vk.extend_from_slice(&data_offset_field.to_le_bytes());
        vk.extend_from_slice(&(data.value_type() as u32).to_le_bytes());
        vk.extend_from_slice(&flags.to_le_bytes());
        vk.extend_from_slice(&0u16.to_le_bytes());
        vk.extend_from_slice(&name_bytes);
        self.alloc_cell(&vk)
    }

    /// Recursively emits an `nk` key node, its `vk` value list, and its `lh` child subkey list.
    fn emit_nk_tree(
        &mut self,
        key_name: &str,
        is_root: bool,
        parent_off: u32,
        node: &HiveTreeNode,
    ) -> u32 {
        let (ascii_flag, name_bytes) = Self::encode_name(key_name, 0x0020);
        let flags: u16 = if is_root {
            0x000C | ascii_flag
        } else {
            ascii_flag
        };
        let name_len = u16::try_from(name_bytes.len()).unwrap_or(0);

        let mut nk = vec![0u8; name_bytes.len().saturating_add(76)];
        {
            let src_v = (b"nk").to_vec();
            crate::error::slice_copy(nk.as_mut(), 0..2, &src_v);
        }
        crate::error::slice_copy(nk.as_mut(), 2..4, &flags.to_le_bytes());
        crate::error::slice_copy(nk.as_mut(), 16..20, &parent_off.to_le_bytes());
        crate::error::slice_copy(nk.as_mut(), 28..32, &0xFFFF_FFFFu32.to_le_bytes());
        crate::error::slice_copy(nk.as_mut(), 32..36, &0xFFFF_FFFFu32.to_le_bytes());
        crate::error::slice_copy(nk.as_mut(), 40..44, &0xFFFF_FFFFu32.to_le_bytes());
        crate::error::slice_copy(nk.as_mut(), 44..48, &0xFFFF_FFFFu32.to_le_bytes());
        crate::error::slice_copy(nk.as_mut(), 48..52, &0xFFFF_FFFFu32.to_le_bytes());
        crate::error::slice_copy(nk.as_mut(), 72..74, &name_len.to_le_bytes());
        crate::error::slice_copy(
            nk.as_mut(),
            76..name_bytes.len().saturating_add(76),
            &name_bytes,
        );

        let my_off = self.alloc_cell(&nk);
        let payload_base = (my_off as usize).saturating_sub(32).saturating_add(4);

        if !node.values.is_empty() {
            let mut list_bytes = Vec::with_capacity(node.values.len().saturating_mul(4));
            for (v_name, v_data) in &node.values {
                let vk_off = self.emit_vk(v_name, v_data);
                list_bytes.extend_from_slice(&vk_off.to_le_bytes());
            }
            let val_list_off = self.alloc_cell(&list_bytes);
            let num_vals = u32::try_from(node.values.len()).unwrap_or(0);
            crate::error::slice_copy(
                self.cells.as_mut(),
                payload_base.saturating_add(36)..payload_base.saturating_add(40),
                &num_vals.to_le_bytes(),
            );
            crate::error::slice_copy(
                self.cells.as_mut(),
                payload_base.saturating_add(40)..payload_base.saturating_add(44),
                &val_list_off.to_le_bytes(),
            );
        }

        if !node.children.is_empty() {
            let child_count = u16::try_from(node.children.len()).unwrap_or(0);
            let mut lh_payload =
                Vec::with_capacity(node.children.len().saturating_mul(8).saturating_add(4));
            lh_payload.extend_from_slice(b"lh");
            lh_payload.extend_from_slice(&child_count.to_le_bytes());
            for (child_name, child_node) in &node.children {
                let child_off = self.emit_nk_tree(child_name, false, my_off, child_node);
                let hash = Self::compute_lh_hash(child_name);
                lh_payload.extend_from_slice(&child_off.to_le_bytes());
                lh_payload.extend_from_slice(&hash.to_le_bytes());
            }
            let lh_off = self.alloc_cell(&lh_payload);
            let num_subkeys = u32::from(child_count);
            crate::error::slice_copy(
                self.cells.as_mut(),
                payload_base.saturating_add(20)..payload_base.saturating_add(24),
                &num_subkeys.to_le_bytes(),
            );
            crate::error::slice_copy(
                self.cells.as_mut(),
                payload_base.saturating_add(28)..payload_base.saturating_add(32),
                &lh_off.to_le_bytes(),
            );
        }

        my_off
    }
}

/// In-memory representation of an offline Windows Registry Hive file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineRegistryHive {
    /// Associated filesystem file path on target sysroot.
    pub path: Option<PathBuf>,
    /// Hive name or root category (e.g. "SYSTEM", "SOFTWARE").
    pub hive_name: String,
    /// Hierarchical map of `KeyPath -> (ValueName -> OfflineRegistryData)`.
    pub entries: BTreeMap<String, BTreeMap<String, OfflineRegistryData>>,
}

impl OfflineRegistryHive {
    /// Creates a new, empty in-memory registry hive.
    ///
    /// # Arguments
    ///
    /// * `hive_name` - Root category identifier (e.g. `SYSTEM`, `SOFTWARE`, `DEFAULT`).
    ///
    /// # Returns
    ///
    /// A new [`OfflineRegistryHive`].
    #[must_use]
    pub fn new(hive_name: impl Into<String>) -> Self {
        let name = hive_name.into();
        let mut entries = BTreeMap::new();
        // Insert root key
        entries.insert(String::new(), BTreeMap::new());
        Self {
            path: None,
            hive_name: name,
            entries,
        }
    }

    /// Sets or creates a registry value at the specified key path.
    ///
    /// # Arguments
    ///
    /// * `key_path` - Backslash-separated key hierarchy (e.g. `ControlSet001\Services\Disk`).
    /// * `value_name` - Name of the value, or empty string for default value.
    /// * `data` - Value data payload.
    pub fn set_value(&mut self, key_path: &str, value_name: &str, data: OfflineRegistryData) {
        let normalized_path = key_path.trim_matches(&['\\', '/'][..]).to_ascii_uppercase();
        let key_map = self.entries.entry(normalized_path).or_default();
        key_map.insert(value_name.to_string(), data);
    }

    /// Retrieves a registry value at the specified key path.
    ///
    /// # Arguments
    ///
    /// * `key_path` - Subkey path.
    /// * `value_name` - Value name.
    ///
    /// # Returns
    ///
    /// Cloned [`OfflineRegistryData`] if present, or `None`.
    #[must_use]
    pub fn get_value(&self, key_path: &str, value_name: &str) -> Option<OfflineRegistryData> {
        let normalized_path = key_path.trim_matches(&['\\', '/'][..]).to_ascii_uppercase();
        self.entries
            .get(&normalized_path)
            .and_then(|vals| vals.get(value_name))
            .cloned()
    }

    /// Deletes a value from a registry key.
    ///
    /// # Arguments
    ///
    /// * `key_path` - Subkey path.
    /// * `value_name` - Value name to delete.
    ///
    /// # Returns
    ///
    /// True if value existed and was removed.
    pub fn delete_value(&mut self, key_path: &str, value_name: &str) -> bool {
        let normalized_path = key_path.trim_matches(&['\\', '/'][..]).to_ascii_uppercase();
        self.entries
            .get_mut(&normalized_path)
            .is_some_and(|vals| vals.remove(value_name).is_some())
    }

    /// Deletes a key and all of its descendant subkeys from the offline hive.
    ///
    /// # Arguments
    ///
    /// * `key_path` - Subkey prefix to remove.
    ///
    /// # Returns
    ///
    /// Number of removed key nodes.
    pub fn delete_key(&mut self, key_path: &str) -> usize {
        let norm = key_path.trim_matches(&['\\', '/'][..]).to_ascii_uppercase();
        let prefix = format!("{norm}\\");
        let before = self.entries.len();
        self.entries
            .retain(|k, _| k != &norm && !k.starts_with(&prefix));
        before.saturating_sub(self.entries.len())
    }

    /// Parses a raw binary `regf` hive file buffer.
    ///
    /// # Arguments
    ///
    /// * `bytes` - File content slice.
    ///
    /// # Returns
    ///
    /// Parsed [`OfflineRegistryHive`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RegistryHiveError`] if header magic or checksum is invalid.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 4096 {
            return Err(MsiError::RegistryHiveError {
                hive: "unknown".to_string(),
                reason: "file smaller than standard 4096-byte regf header block".to_string(),
            });
        }

        // Verify "regf" signature (0x66676572)
        if bytes.get(0..4).unwrap_or_default() != b"regf" {
            return Err(MsiError::RegistryHiveError {
                hive: "unknown".to_string(),
                reason: "invalid hive signature, expected 'regf'".to_string(),
            });
        }

        // Verify XOR-32 checksum of first 508 bytes matches bytes[508..512]
        let expected_checksum = crate::error::read_u32_le(bytes, 508);
        let mut calculated_checksum: u32 = 0;
        for chunk in bytes.get(0..508).unwrap_or_default().chunks_exact(4) {
            calculated_checksum ^= crate::error::read_u32_le(chunk, 0);
        }
        if calculated_checksum != expected_checksum {
            return Err(MsiError::RegistryHiveError {
                hive: "unknown".to_string(),
                reason: format!("regf header checksum mismatch: expected 0x{expected_checksum:08X}, calculated 0x{calculated_checksum:08X}"),
            });
        }

        // Read hive name from offset 48..112 (UTF-16LE 32 units)
        let mut name_units = Vec::new();
        for chunk in bytes.get(48..112).unwrap_or_default().chunks_exact(2) {
            let u = crate::error::read_u16_le(chunk, 0);
            if u == 0 {
                break;
            }
            name_units.push(u);
        }
        let hive_name = String::from_utf16(&name_units).unwrap_or_else(|_| "HIVE".to_string());

        let mut hive = Self::new(hive_name);

        // Validate contiguous hive bins starting at offset 4096
        let mut bins_end = 4096usize;
        while bins_end.saturating_add(32) <= bytes.len() {
            if bytes
                .get(bins_end..bins_end.saturating_add(4))
                .unwrap_or_default()
                == b"hbin"
            {
                let bin_size = u32::from_le_bytes([
                    bytes
                        .get(bins_end.saturating_add(8))
                        .copied()
                        .unwrap_or_default(),
                    bytes
                        .get(bins_end.saturating_add(9))
                        .copied()
                        .unwrap_or_default(),
                    bytes
                        .get(bins_end.saturating_add(10))
                        .copied()
                        .unwrap_or_default(),
                    bytes
                        .get(bins_end.saturating_add(11))
                        .copied()
                        .unwrap_or_default(),
                ]) as usize;
                if bin_size < 32 || bins_end.saturating_add(bin_size) > bytes.len() {
                    break;
                }
                bins_end = bins_end.saturating_add(bin_size);
            } else {
                break;
            }
        }

        if bins_end > 4096 {
            let bins_slice = bytes.get(4096..bins_end).unwrap_or_default();
            let root_off = crate::error::read_u32_le(bytes, 36) as usize;
            Self::parse_nk_node(bins_slice, root_off, "", true, 0, &mut hive);
        }

        Ok(hive)
    }

    /// Reads an allocated cell payload (excluding the 4-byte negative size prefix) at `cell_off`
    /// relative to the start of the `hbin` region.
    fn read_allocated_cell(bins: &[u8], cell_off: usize) -> Option<&[u8]> {
        let size_bytes = bins.get(cell_off..cell_off.checked_add(4)?)?;
        let raw_size = crate::error::read_i32_le(size_bytes, 0);
        if raw_size >= 0 {
            return None;
        }
        let cell_size = raw_size.unsigned_abs() as usize;
        if cell_size < 4 {
            return None;
        }
        bins.get(cell_off.saturating_add(4)..cell_off.checked_add(cell_size)?)
    }

    /// Decodes an `nk` or `vk` name stored as compact ASCII (`is_ascii == true`) or UTF-16LE.
    fn decode_cell_name(raw_name: &[u8], is_ascii: bool) -> String {
        if is_ascii {
            String::from_utf8_lossy(raw_name).into_owned()
        } else {
            let units: Vec<u16> = raw_name
                .chunks_exact(2)
                .map(|c| crate::error::read_u16_le(c, 0))
                .collect();
            String::from_utf16_lossy(&units)
        }
    }

    /// Parses a single `vk` cell at `vk_off` into `(value_name, OfflineRegistryData)`.
    fn parse_vk_cell(bins: &[u8], vk_off: usize) -> Option<(String, OfflineRegistryData)> {
        let payload = Self::read_allocated_cell(bins, vk_off)?;
        if payload.len() < 20 || payload.get(0..2).unwrap_or_default() != b"vk" {
            return None;
        }
        let name_len = crate::error::read_u16_le(payload, 2) as usize;
        let data_size_raw = crate::error::read_u32_le(payload, 4);
        let data_off_raw = crate::error::read_u32_le(payload, 8);
        let type_raw = crate::error::read_u32_le(payload, 12);
        let flags = crate::error::read_u16_le(payload, 16);

        if 20 + name_len > payload.len() {
            return None;
        }
        let val_name = if name_len == 0 {
            String::new()
        } else {
            Self::decode_cell_name(
                payload.get(20..20 + name_len).unwrap_or_default(),
                (flags & 0x0001) != 0,
            )
        };

        let val_type = RegistryValueType::from_u32(type_raw);
        let inline = (data_size_raw & 0x8000_0000) != 0;
        let actual_len = (data_size_raw & 0x7FFF_FFFF) as usize;
        if inline {
            let inline_bytes = data_off_raw.to_le_bytes();
            let slice = inline_bytes.get(..actual_len.min(4)).unwrap_or_default();
            Some((val_name, OfflineRegistryData::from_raw(val_type, slice)))
        } else if actual_len == 0 {
            Some((val_name, OfflineRegistryData::from_raw(val_type, &[])))
        } else {
            let data_cell = Self::read_allocated_cell(bins, data_off_raw as usize)?;
            let slice = data_cell
                .get(..actual_len.min(data_cell.len()))
                .unwrap_or_default();
            Some((val_name, OfflineRegistryData::from_raw(val_type, slice)))
        }
    }

    /// Collects child `nk` offsets from `lh`, `lf`, `li`, or `ri` subkey index lists.
    fn collect_subkey_offsets(bins: &[u8], list_off: usize, depth: usize, out: &mut Vec<usize>) {
        if depth > 8 {
            return;
        }
        let Some(payload) = Self::read_allocated_cell(bins, list_off) else {
            return;
        };
        if payload.len() < 4 {
            return;
        }
        let sig = payload.get(0..2).unwrap_or_default();
        let count = crate::error::read_u16_le(payload, 2) as usize;
        if sig == b"lh" || sig == b"lf" {
            for idx in 0..count {
                let base = idx.saturating_mul(8).saturating_add(4);
                if let Some(entry) = payload.get(base..base.saturating_add(4)) {
                    out.push(crate::error::read_u32_le(entry, 0) as usize);
                }
            }
        } else if sig == b"li" {
            for idx in 0..count {
                let base = idx.saturating_mul(4).saturating_add(4);
                if let Some(entry) = payload.get(base..base.saturating_add(4)) {
                    out.push(crate::error::read_u32_le(entry, 0) as usize);
                }
            }
        } else if sig == b"ri" {
            for idx in 0..count {
                let base = idx.saturating_mul(4).saturating_add(4);
                if let Some(entry) = payload.get(base..base.saturating_add(4)) {
                    let sub_list = crate::error::read_u32_le(entry, 0) as usize;
                    Self::collect_subkey_offsets(bins, sub_list, depth.saturating_add(1), out);
                }
            }
        }
    }

    /// Recursively traverses an `nk` key hierarchy, populating `hive.entries` with keys and `vk` values.
    fn parse_nk_node(
        bins: &[u8],
        nk_off: usize,
        parent_path: &str,
        is_root: bool,
        depth: usize,
        hive: &mut Self,
    ) {
        if depth > 64 {
            return;
        }
        let Some(payload) = Self::read_allocated_cell(bins, nk_off) else {
            return;
        };
        if payload.len() < 76 || payload.get(0..2).unwrap_or_default() != b"nk" {
            return;
        }

        let flags = crate::error::read_u16_le(payload, 2);
        let num_subkeys = crate::error::read_u32_le(payload, 20) as usize;
        let subkeys_off = crate::error::read_u32_le(payload, 28);
        let num_values = crate::error::read_u32_le(payload, 36) as usize;
        let val_list_off = crate::error::read_u32_le(payload, 40);
        let name_len = crate::error::read_u16_le(payload, 72) as usize;

        if 76 + name_len > payload.len() {
            return;
        }
        let key_name = Self::decode_cell_name(
            payload.get(76..76 + name_len).unwrap_or_default(),
            (flags & 0x0020) != 0,
        );
        let full_path = if is_root {
            String::new()
        } else if parent_path.is_empty() {
            key_name.to_ascii_uppercase()
        } else {
            format!("{parent_path}\\{}", key_name.to_ascii_uppercase())
        };

        let values_map = hive.entries.entry(full_path.clone()).or_default();
        if num_values > 0 && val_list_off != 0xFFFF_FFFF {
            if let Some(list_cell) = Self::read_allocated_cell(bins, val_list_off as usize) {
                for idx in 0..num_values {
                    let base = idx.saturating_mul(4);
                    let Some(slot) = list_cell.get(base..base.saturating_add(4)) else {
                        break;
                    };
                    let vk_off = crate::error::read_u32_le(slot, 0) as usize;
                    if let Some((v_name, v_data)) = Self::parse_vk_cell(bins, vk_off) {
                        values_map.insert(v_name, v_data);
                    }
                }
            }
        }

        if num_subkeys > 0 && subkeys_off != 0xFFFF_FFFF {
            let mut child_offsets = Vec::with_capacity(num_subkeys.min(1024));
            Self::collect_subkey_offsets(bins, subkeys_off as usize, 0, &mut child_offsets);
            for child_off in child_offsets {
                Self::parse_nk_node(
                    bins,
                    child_off,
                    &full_path,
                    false,
                    depth.saturating_add(1),
                    hive,
                );
            }
        }
    }

    /// Serializes this hive to a fully valid Windows binary `regf` byte buffer preserving
    /// all key hierarchies and [`OfflineRegistryData`] values.
    ///
    /// # Returns
    ///
    /// Valid binary hive byte buffer including 4096-byte `regf` header and 4096-aligned `hbin`.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut root_tree = HiveTreeNode::default();
        for (path, values) in &self.entries {
            let trimmed = path.trim_matches(&['\\', '/'][..]);
            let mut cursor = &mut root_tree;
            if !trimmed.is_empty() {
                for seg in trimmed.split('\\').filter(|s| !s.is_empty()) {
                    cursor = cursor.children.entry(seg.to_ascii_uppercase()).or_default();
                }
            }
            for (v_name, v_data) in values {
                cursor.values.insert(v_name.clone(), v_data.clone());
            }
        }

        let mut arena = HiveCellArena::default();
        let root_off = arena.emit_nk_tree(&self.hive_name, true, 0xFFFF_FFFF, &root_tree);

        let used_in_bin = arena.cells.len().saturating_add(32);
        let bin_size = (used_in_bin.saturating_add(4095) & !4095).max(4096);
        let bin_size_u32 = u32::try_from(bin_size).unwrap_or(4096);

        let mut out = vec![0u8; 4096];
        crate::error::slice_copy(out.as_mut(), 0..4, b"regf");
        crate::error::slice_copy(out.as_mut(), 4..8, &1u32.to_le_bytes());
        crate::error::slice_copy(out.as_mut(), 8..12, &1u32.to_le_bytes());
        crate::error::slice_copy(out.as_mut(), 20..24, &1u32.to_le_bytes());
        crate::error::slice_copy(out.as_mut(), 24..28, &3u32.to_le_bytes());
        crate::error::slice_copy(out.as_mut(), 28..32, &0u32.to_le_bytes());
        crate::error::slice_copy(out.as_mut(), 32..36, &1u32.to_le_bytes());
        crate::error::slice_copy(out.as_mut(), 36..40, &root_off.to_le_bytes());
        crate::error::slice_copy(out.as_mut(), 40..44, &bin_size_u32.to_le_bytes());

        let utf16: Vec<u16> = self.hive_name.encode_utf16().take(31).collect();
        for (i, unit) in utf16.iter().enumerate() {
            let off = i.saturating_mul(2).saturating_add(48);
            let b = unit.to_le_bytes();
            crate::error::slice_set(out.as_mut(), off, b[0]);
            crate::error::slice_set(out.as_mut(), off.saturating_add(1), b[1]);
        }

        let mut checksum: u32 = 0;
        for chunk in out.get(0..508).unwrap_or_default().chunks_exact(4) {
            checksum ^= crate::error::read_u32_le(chunk, 0);
        }
        crate::error::slice_copy(out.as_mut(), 508..512, &checksum.to_le_bytes());

        let mut bin = vec![0u8; bin_size];
        crate::error::slice_copy(bin.as_mut(), 0..4, b"hbin");
        crate::error::slice_copy(bin.as_mut(), 4..8, &0u32.to_le_bytes());
        crate::error::slice_copy(bin.as_mut(), 8..12, &bin_size_u32.to_le_bytes());
        crate::error::slice_copy(bin.as_mut(), 32..used_in_bin, &arena.cells);

        if used_in_bin.saturating_add(4) <= bin_size {
            let free_size = i32::try_from(bin_size.saturating_sub(used_in_bin)).unwrap_or(0);
            crate::error::slice_copy(
                bin.as_mut(),
                used_in_bin..used_in_bin.saturating_add(4),
                &free_size.to_le_bytes(),
            );
        }

        out.extend_from_slice(&bin);
        out
    }

    /// Saves the registry hive file directly to disk on the sysroot.
    ///
    /// # Arguments
    ///
    /// * `destination` - Filesystem file path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RegistryHiveError`] if writing fails.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    pub fn save_to_file(&self, destination: &Path) -> Result<()> {
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|e| MsiError::RegistryHiveError {
                hive: self.hive_name.clone(),
                reason: format!("failed to create hive parent directories: {e}"),
            })?;
        }

        let bytes = self.to_bytes();
        std::fs::write(destination, bytes).map_err(|e| MsiError::RegistryHiveError {
            hive: self.hive_name.clone(),
            reason: format!("failed to write registry hive file: {e}"),
        })?;

        Ok(())
    }
}

/// Offline Sysroot Windows Registry Store manager.
///
/// Binds standard registry roots directly to target files:
/// - `HKEY_LOCAL_MACHINE\SYSTEM` -> `<sysroot>/Windows/System32/config/SYSTEM`
/// - `HKEY_LOCAL_MACHINE\SOFTWARE` -> `<sysroot>/Windows/System32/config/SOFTWARE`
/// - `HKEY_USERS\.DEFAULT` -> `<sysroot>/Windows/System32/config/DEFAULT`
#[derive(Debug)]
pub struct OfflineHiveStore {
    /// `SYSTEM` hive.
    pub system_hive: OfflineRegistryHive,
    /// `SOFTWARE` hive.
    pub software_hive: OfflineRegistryHive,
    /// `DEFAULT` user hive.
    pub default_hive: OfflineRegistryHive,
}

impl OfflineHiveStore {
    /// Creates or loads the essential offline registry hives for an offline Windows sysroot.
    ///
    /// # Arguments
    ///
    /// * `sysroot` - Root directory of target Windows installation.
    ///
    /// # Returns
    ///
    /// Initialized [`OfflineHiveStore`].
    #[must_use]
    pub fn new_for_sysroot(sysroot: &Path) -> Self {
        let config_dir = sysroot.join("Windows/System32/config");
        let mut system = OfflineRegistryHive::new("SYSTEM");
        system.path = Some(config_dir.join("SYSTEM"));

        let mut software = OfflineRegistryHive::new("SOFTWARE");
        software.path = Some(config_dir.join("SOFTWARE"));

        let mut default_hive = OfflineRegistryHive::new("DEFAULT");
        default_hive.path = Some(config_dir.join("DEFAULT"));

        Self {
            system_hive: system,
            software_hive: software,
            default_hive,
        }
    }

    /// Commits all modified in-memory hives to their respective disk files.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RegistryHiveError`] if saving any hive fails.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    pub fn flush_all(&self) -> Result<()> {
        if let Some(ref path) = self.system_hive.path {
            self.system_hive.save_to_file(path)?;
        }
        if let Some(ref path) = self.software_hive.path {
            self.software_hive.save_to_file(path)?;
        }
        if let Some(ref path) = self.default_hive.path {
            self.default_hive.save_to_file(path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests `OfflineRegistryHive` creation, value setting, and retrieval.
    #[test]
    fn test_offline_registry_hive_crud() {
        let mut hive = OfflineRegistryHive::new("SYSTEM");
        hive.set_value(
            r"ControlSet001\Services\Disk",
            "Start",
            OfflineRegistryData::Dword(0),
        );
        hive.set_value(
            r"ControlSet001\Services\Disk",
            "DisplayName",
            OfflineRegistryData::Sz("Disk Driver".to_string()),
        );

        let dword_val = hive.get_value(r"ControlSet001\Services\Disk", "Start");
        assert_eq!(dword_val, Some(OfflineRegistryData::Dword(0)));

        let str_val = hive.get_value(r"ControlSet001\Services\Disk", "DisplayName");
        assert_eq!(
            str_val,
            Some(OfflineRegistryData::Sz("Disk Driver".to_string()))
        );

        assert!(hive.delete_value(r"ControlSet001\Services\Disk", "Start"));
        assert_eq!(
            hive.get_value(r"ControlSet001\Services\Disk", "Start"),
            None
        );

        // Nonexistent key and value lookups and deletions
        assert!(!hive.delete_value(r"Nonexistent\Key", "Val"));
        assert!(!hive.delete_value(r"ControlSet001\Services\Disk", "NonexistentVal"));
        assert_eq!(hive.get_value(r"Nonexistent\Key", "Val"), None);

        // Path trimmed with forward slashes to exercise second operand of trim_matches
        hive.set_value("/SlashPath/SubKey/", "Val", OfflineRegistryData::Dword(1));
        assert_eq!(
            hive.get_value("/SlashPath/SubKey/", "Val"),
            Some(OfflineRegistryData::Dword(1))
        );
        assert!(hive.delete_value("/SlashPath/SubKey/", "Val"));
    }

    /// Tests `RegistryValueType` conversions and `OfflineRegistryData` serialization.
    #[test]
    fn test_registry_types_and_payload_serialization() {
        assert_eq!(RegistryValueType::from_u32(1), RegistryValueType::Sz);
        assert_eq!(RegistryValueType::from_u32(2), RegistryValueType::ExpandSz);
        assert_eq!(RegistryValueType::from_u32(3), RegistryValueType::Binary);
        assert_eq!(RegistryValueType::from_u32(4), RegistryValueType::Dword);
        assert_eq!(
            RegistryValueType::from_u32(5),
            RegistryValueType::DwordBigEndian
        );
        assert_eq!(RegistryValueType::from_u32(7), RegistryValueType::MultiSz);
        assert_eq!(RegistryValueType::from_u32(11), RegistryValueType::Qword);
        assert_eq!(RegistryValueType::from_u32(0), RegistryValueType::None);
        assert_eq!(RegistryValueType::from_u32(999), RegistryValueType::None);

        let s = OfflineRegistryData::Sz("test".to_string());
        assert_eq!(s.value_type(), RegistryValueType::Sz);
        assert_ne!(s.to_bytes(), Vec::<u8>::new());

        let dw = OfflineRegistryData::Dword(42);
        assert_eq!(dw.value_type(), RegistryValueType::Dword);
        assert_eq!(dw.to_bytes(), 42u32.to_le_bytes().to_vec());

        let qw = OfflineRegistryData::Qword(100);
        assert_eq!(qw.value_type(), RegistryValueType::Qword);
        assert_eq!(qw.to_bytes(), 100u64.to_le_bytes().to_vec());

        let ms = OfflineRegistryData::MultiSz(vec!["A".to_string(), "B".to_string()]);
        assert_eq!(ms.value_type(), RegistryValueType::MultiSz);
        assert_ne!(ms.to_bytes(), Vec::<u8>::new());

        let bin = OfflineRegistryData::Binary(vec![1, 2, 3]);
        assert_eq!(bin.value_type(), RegistryValueType::Binary);
        assert_eq!(bin.to_bytes(), vec![1, 2, 3]);
    }

    /// Tests lossless `regf` serialization and parsing roundtrip across nested subkeys and all 6 value types.
    #[test]
    fn test_regf_serialization_roundtrip() -> Result<()> {
        let mut hive = OfflineRegistryHive::new("SOFTWARE");
        hive.set_value("", "", OfflineRegistryData::Sz("RootDefault".to_string()));
        hive.set_value(
            r"Microsoft\Windows\CurrentVersion",
            "ProgramFilesDir",
            OfflineRegistryData::Sz(r"C:\Program Files".to_string()),
        );
        hive.set_value(
            r"Microsoft\Windows\CurrentVersion",
            "SystemRootPath",
            OfflineRegistryData::ExpandSz(r"%SystemRoot%\System32".to_string()),
        );
        hive.set_value(
            r"ControlSet001\Services\Disk",
            "Start",
            OfflineRegistryData::Dword(0),
        );
        hive.set_value(
            r"ControlSet001\Services\Disk",
            "Timestamp",
            OfflineRegistryData::Qword(0x0102_0304_0506_0708),
        );
        hive.set_value(
            r"ControlSet001\Services\Disk",
            "DependOnService",
            OfflineRegistryData::MultiSz(vec!["acpi".to_string(), "pci".to_string()]),
        );
        hive.set_value(
            r"ControlSet001\Services\Disk",
            "SecurityBlob",
            OfflineRegistryData::Binary(vec![0xDE, 0xAD, 0xBE, 0xEF, 0xAA]),
        );
        hive.set_value(
            r"ControlSet001\Services\Disk",
            "EmptyBlob",
            OfflineRegistryData::Binary(Vec::new()),
        );
        hive.set_value(
            "Unicode_\u{00E9}",
            "Val_\u{03A9}",
            OfflineRegistryData::Dword(99),
        );

        let bytes = hive.to_bytes();
        crate::check!(bytes.len() >= 8192);
        crate::check_eq!(bytes.get(0..4).unwrap_or_default(), b"regf");

        let parsed = OfflineRegistryHive::from_bytes(&bytes)?;
        crate::check_eq!(parsed.hive_name, "SOFTWARE");
        crate::check_eq!(
            parsed.get_value("", ""),
            Some(OfflineRegistryData::Sz("RootDefault".to_string()))
        );
        crate::check_eq!(
            parsed.get_value(r"Microsoft\Windows\CurrentVersion", "ProgramFilesDir"),
            Some(OfflineRegistryData::Sz(r"C:\Program Files".to_string()))
        );
        crate::check_eq!(
            parsed.get_value(r"Microsoft\Windows\CurrentVersion", "SystemRootPath"),
            Some(OfflineRegistryData::ExpandSz(
                r"%SystemRoot%\System32".to_string()
            ))
        );
        crate::check_eq!(
            parsed.get_value(r"ControlSet001\Services\Disk", "Start"),
            Some(OfflineRegistryData::Dword(0))
        );
        crate::check_eq!(
            parsed.get_value(r"ControlSet001\Services\Disk", "Timestamp"),
            Some(OfflineRegistryData::Qword(0x0102_0304_0506_0708))
        );
        crate::check_eq!(
            parsed.get_value(r"ControlSet001\Services\Disk", "DependOnService"),
            Some(OfflineRegistryData::MultiSz(vec![
                "acpi".to_string(),
                "pci".to_string()
            ]))
        );
        crate::check_eq!(
            parsed.get_value(r"ControlSet001\Services\Disk", "SecurityBlob"),
            Some(OfflineRegistryData::Binary(vec![
                0xDE, 0xAD, 0xBE, 0xEF, 0xAA
            ]))
        );
        crate::check_eq!(
            parsed.get_value(r"ControlSet001\Services\Disk", "EmptyBlob"),
            Some(OfflineRegistryData::Binary(Vec::new()))
        );
        crate::check_eq!(
            parsed.get_value("Unicode_\u{00E9}", "Val_\u{03A9}"),
            Some(OfflineRegistryData::Dword(99))
        );
        Ok(())
    }

    /// Tests `regf` corrupt header/cell rejection and `ri` -> `li` indirect subkey lists.
    #[test]
    fn test_regf_corrupt_and_indirect_cells() -> Result<()> {
        let bytes = OfflineRegistryHive::new("SOFTWARE").to_bytes();
        crate::check_eq!(
            OfflineRegistryData::from_raw(RegistryValueType::DwordBigEndian, &[0, 0, 0, 7]),
            OfflineRegistryData::Dword(7)
        );
        crate::check_eq!(
            OfflineRegistryData::ExpandSz("%TEMP%".to_string()).value_type(),
            RegistryValueType::ExpandSz
        );

        let mut bad_bytes = bytes.clone();
        crate::error::slice_set(bad_bytes.as_mut(), 0, 0x00);
        crate::check!(OfflineRegistryHive::from_bytes(&bad_bytes).is_err());

        let mut bad_csum = bytes.clone();
        *crate::error::slice_get_mut(&mut bad_csum, 508)? ^= 0xFF;
        crate::check!(OfflineRegistryHive::from_bytes(&bad_csum).is_err());
        crate::check!(OfflineRegistryHive::from_bytes(&[0u8; 100]).is_err());

        let mut non_hbin = bytes.clone();
        crate::error::slice_copy(non_hbin.as_mut(), 4096..4100, b"xxxx");
        crate::check_eq!(
            OfflineRegistryHive::from_bytes(&non_hbin)?.hive_name,
            "SOFTWARE"
        );

        let mut zero_bin = bytes.clone();
        crate::error::slice_copy(zero_bin.as_mut(), 4096 + 8..4096 + 12, &0u32.to_le_bytes());
        crate::check_eq!(
            OfflineRegistryHive::from_bytes(&zero_bin)?.hive_name,
            "SOFTWARE"
        );

        let mut bad_utf16 = bytes;
        crate::error::slice_copy(bad_utf16.as_mut(), 48..50, &[0x00, 0xD8]);
        let mut csum = 0u32;
        for chunk in bad_utf16.get(0..508).unwrap_or_default().chunks_exact(4) {
            csum ^= crate::error::read_u32_le(chunk, 0);
        }
        crate::error::slice_copy(bad_utf16.as_mut(), 508..512, &csum.to_le_bytes());
        crate::check_eq!(
            OfflineRegistryHive::from_bytes(&bad_utf16)?.hive_name,
            "HIVE"
        );

        let mut arena = HiveCellArena::default();
        let child_nk = arena.emit_nk_tree("ChildViaRi", false, 32, &HiveTreeNode::default());
        let mut li_payload = Vec::new();
        li_payload.extend_from_slice(b"li");
        li_payload.extend_from_slice(&1u16.to_le_bytes());
        li_payload.extend_from_slice(&child_nk.to_le_bytes());
        let li_off = arena.alloc_cell(&li_payload);
        let mut ri_payload = Vec::new();
        ri_payload.extend_from_slice(b"ri");
        ri_payload.extend_from_slice(&1u16.to_le_bytes());
        ri_payload.extend_from_slice(&li_off.to_le_bytes());
        let ri_off = arena.alloc_cell(&ri_payload);
        let mut bins_buf = vec![0u8; 32];
        bins_buf.extend_from_slice(&arena.cells);
        let mut collected = Vec::new();
        OfflineRegistryHive::collect_subkey_offsets(&bins_buf, ri_off as usize, 0, &mut collected);
        crate::check_eq!(collected, vec![child_nk as usize]);
        OfflineRegistryHive::collect_subkey_offsets(&bins_buf, ri_off as usize, 9, &mut collected);
        crate::check_eq!(
            OfflineRegistryHive::read_allocated_cell(&[0, 0, 0, 0], 0),
            None
        );
        crate::check_eq!(
            OfflineRegistryHive::read_allocated_cell(&(-2i32).to_le_bytes(), 0),
            None
        );
        crate::check_eq!(
            OfflineRegistryHive::parse_vk_cell(&bins_buf, child_nk as usize),
            None
        );
        Ok(())
    }

    /// Tests `OfflineHiveStore` sysroot integration and disk flushing.
    #[test]
    fn test_offline_hive_store_flush() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_test_hivestore_{}", std::process::id()));
        let store = OfflineHiveStore::new_for_sysroot(&temp_dir);

        assert!(store.flush_all().is_ok());
        assert!(temp_dir.join("Windows/System32/config/SYSTEM").exists());
        assert!(temp_dir.join("Windows/System32/config/SOFTWARE").exists());
        assert!(temp_dir.join("Windows/System32/config/DEFAULT").exists());

        // Error on save_to_file: parent directory blocked by file
        let blocked_parent = temp_dir.join("blocked_parent");
        drop(std::fs::write(&blocked_parent, b"file"));
        let hive = OfflineRegistryHive::new("TEST");
        assert!(hive.save_to_file(&blocked_parent.join("sub/hive")).is_err());

        // Error on save_to_file: destination blocked by directory
        let blocked_dest = temp_dir.join("blocked_dest");
        drop(std::fs::create_dir_all(&blocked_dest));
        assert!(hive.save_to_file(&blocked_dest).is_err());

        // Error on save_to_file: destination.parent() is None
        assert!(hive.save_to_file(Path::new("")).is_err());

        // Test flush_all with None paths
        let store_none = OfflineHiveStore {
            system_hive: OfflineRegistryHive::new("SYSTEM"),
            software_hive: OfflineRegistryHive::new("SOFTWARE"),
            default_hive: OfflineRegistryHive::new("DEFAULT"),
        };
        assert!(store_none.flush_all().is_ok());

        // Error on flush_all for system_hive
        let store_err_sys = OfflineHiveStore {
            system_hive: OfflineRegistryHive {
                path: Some(blocked_parent.join("sub/SYSTEM")),
                ..OfflineRegistryHive::new("SYSTEM")
            },
            software_hive: OfflineRegistryHive::new("SOFTWARE"),
            default_hive: OfflineRegistryHive::new("DEFAULT"),
        };
        assert!(store_err_sys.flush_all().is_err());

        // Error on flush_all for software_hive
        let store_err_soft = OfflineHiveStore {
            system_hive: OfflineRegistryHive::new("SYSTEM"),
            software_hive: OfflineRegistryHive {
                path: Some(blocked_parent.join("sub/SOFTWARE")),
                ..OfflineRegistryHive::new("SOFTWARE")
            },
            default_hive: OfflineRegistryHive::new("DEFAULT"),
        };
        assert!(store_err_soft.flush_all().is_err());

        // Error on flush_all for default_hive
        let mut store_err_def = OfflineHiveStore {
            system_hive: OfflineRegistryHive::new("SYSTEM"),
            software_hive: OfflineRegistryHive::new("SOFTWARE"),
            default_hive: OfflineRegistryHive::new("DEFAULT"),
        };
        store_err_def.default_hive.path = Some(blocked_parent.join("sub/DEFAULT"));
        assert!(store_err_def.flush_all().is_err());

        drop(std::fs::remove_dir_all(&temp_dir));
    }

    /// Verifies type identity between `OfflineRegistryData` and the canonical `RegistryValue`.
    #[test]
    fn test_registry_value_canonical_identity() {
        let samples: [OfflineRegistryData; 6] = [
            RegistryValue::Sz("Alpha".to_string()),
            RegistryValue::ExpandSz("%SystemRoot%".to_string()),
            RegistryValue::Binary(vec![1, 2, 3]),
            RegistryValue::Dword(42),
            RegistryValue::MultiSz(vec!["A".to_string(), "B".to_string()]),
            RegistryValue::Qword(9000),
        ];
        assert_eq!(samples.len(), 6);
    }

    /// Appends a raw Negative-Size allocated cell to `buf` and returns its offset.
    ///
    /// # Arguments
    ///
    /// * `buf` - Mutable `hbin` payload buffer (after the 32-byte `hbin` header, or starting at 32).
    /// * `payload` - Cell body bytes.
    ///
    /// # Returns
    ///
    /// Relative cell offset from the start of `buf`.
    fn push_raw_cell(buf: &mut Vec<u8>, payload: &[u8]) -> u32 {
        let off = u32::try_from(buf.len()).unwrap_or(0);
        let total = i32::try_from(payload.len().saturating_add(4)).unwrap_or(4);
        buf.extend_from_slice(&total.saturating_neg().to_le_bytes());
        buf.extend_from_slice(payload);
        off
    }

    /// Verifies binary `regf`/`hbin` parser resilience against malformed/corrupt cells and `lf`/`li`/`ri` subkey lists.
    #[test]
    fn test_hive_corrupt_cells_index_lists_and_bin_boundaries() -> Result<()> {
        let mut empty_hbin = OfflineRegistryHive::new("SYS").to_bytes();
        crate::error::slice_copy(
            empty_hbin.as_mut(),
            4096 + 8..4096 + 12,
            &16u32.to_le_bytes(),
        );
        crate::check_eq!(
            OfflineRegistryHive::from_bytes(&empty_hbin)?.hive_name,
            "SYS"
        );

        let mut oversize_hbin = OfflineRegistryHive::new("SYS").to_bytes();
        crate::error::slice_copy(
            oversize_hbin.as_mut(),
            4096 + 8..4096 + 12,
            &999_999u32.to_le_bytes(),
        );
        crate::check_eq!(
            OfflineRegistryHive::from_bytes(&oversize_hbin)?.hive_name,
            "SYS"
        );

        let mut bins = vec![0u8; 32];
        crate::error::slice_copy(bins.as_mut(), 0..4, b"hbin");

        // Tiny cell (< 4 bytes total: raw_size = -2)
        let tiny_off = u32::try_from(bins.len()).unwrap_or(0);
        bins.extend_from_slice(&(-2i32).to_le_bytes());
        crate::check!(OfflineRegistryHive::read_allocated_cell(&bins, tiny_off as usize).is_none());

        // Malformed vk cells: short, non-"vk", oversized name_len, zero-len out-of-line, bad data_off
        let vk_short = push_raw_cell(&mut bins, b"vk_short");
        crate::check!(OfflineRegistryHive::parse_vk_cell(&bins, vk_short as usize).is_none());
        let vk_bad_sig = push_raw_cell(&mut bins, &[b'x'; 24]);
        crate::check!(OfflineRegistryHive::parse_vk_cell(&bins, vk_bad_sig as usize).is_none());

        let mut vk_long_name = vec![0u8; 20];
        crate::error::slice_copy(vk_long_name.as_mut(), 0..2, b"vk");
        crate::error::slice_copy(vk_long_name.as_mut(), 2..4, &50u16.to_le_bytes());
        let vk_ln_off = push_raw_cell(&mut bins, &vk_long_name);
        crate::check!(OfflineRegistryHive::parse_vk_cell(&bins, vk_ln_off as usize).is_none());

        let mut vk_zero_ool = vec![0u8; 20];
        crate::error::slice_copy(vk_zero_ool.as_mut(), 0..2, b"vk");
        crate::error::slice_copy(vk_zero_ool.as_mut(), 12..16, &3u32.to_le_bytes());
        let vk_zero_off = push_raw_cell(&mut bins, &vk_zero_ool);
        crate::check_eq!(
            OfflineRegistryHive::parse_vk_cell(&bins, vk_zero_off as usize),
            Some((String::new(), OfflineRegistryData::Binary(Vec::new())))
        );

        let mut vk_bad_data = vec![0u8; 20];
        crate::error::slice_copy(vk_bad_data.as_mut(), 0..2, b"vk");
        crate::error::slice_copy(vk_bad_data.as_mut(), 4..8, &8u32.to_le_bytes());
        crate::error::slice_copy(vk_bad_data.as_mut(), 8..12, &999_999u32.to_le_bytes());
        let vk_bd_off = push_raw_cell(&mut bins, &vk_bad_data);
        crate::check!(OfflineRegistryHive::parse_vk_cell(&bins, vk_bd_off as usize).is_none());

        verify_subkey_lists_nk_guards_and_boundaries(&mut bins);
        Ok(())
    }

    /// Exercises `collect_subkey_offsets` (`lf`, `li`, `ri`, depth/bounds) and `parse_nk_node` + `to_bytes` 4096-byte boundaries.
    ///
    /// # Arguments
    ///
    /// * `bins` - Mutable `hbin` buffer used to lay out synthetic index/key cells.
    fn verify_subkey_lists_nk_guards_and_boundaries(bins: &mut Vec<u8>) {
        let mut out = Vec::new();
        OfflineRegistryHive::collect_subkey_offsets(bins, 999_999, 0, &mut out);
        let short_list = push_raw_cell(bins, b"lh");
        OfflineRegistryHive::collect_subkey_offsets(bins, short_list as usize, 0, &mut out);
        let unk_list = push_raw_cell(bins, b"xx\x01\x00");
        OfflineRegistryHive::collect_subkey_offsets(bins, unk_list as usize, 0, &mut out);

        let fast_leaf_cell = push_raw_cell(bins, b"lf\x02\x00\x20\x00\x00\x00ABCD");
        let index_leaf_cell = push_raw_cell(bins, b"li\x02\x00\x20\x00\x00\x00");
        OfflineRegistryHive::collect_subkey_offsets(bins, fast_leaf_cell as usize, 0, &mut out);
        OfflineRegistryHive::collect_subkey_offsets(bins, index_leaf_cell as usize, 0, &mut out);
        assert_eq!(out, vec![0x20, 0x20]);

        // Self-referential ri list exercises depth > 8 and truncated second entry
        let ri_pos = u32::try_from(bins.len()).unwrap_or(0);
        let mut ri_body = Vec::from(&b"ri\x02\x00"[..]);
        ri_body.extend_from_slice(&ri_pos.to_le_bytes());
        push_raw_cell(bins, &ri_body);
        OfflineRegistryHive::collect_subkey_offsets(bins, ri_pos as usize, 0, &mut out);

        let mut dummy_hive = OfflineRegistryHive::new("SYS");
        OfflineRegistryHive::parse_nk_node(bins, 999_999, "", false, 0, &mut dummy_hive);
        OfflineRegistryHive::parse_nk_node(
            bins,
            short_list as usize,
            "",
            false,
            0,
            &mut dummy_hive,
        );
        let bad_nk = push_raw_cell(bins, &[b'z'; 80]);
        OfflineRegistryHive::parse_nk_node(bins, bad_nk as usize, "", false, 0, &mut dummy_hive);

        let mut nk_long = vec![0u8; 76];
        crate::error::slice_copy(nk_long.as_mut(), 0..2, b"nk");
        crate::error::slice_copy(nk_long.as_mut(), 72..74, &20u16.to_le_bytes());
        let nk_long_off = push_raw_cell(bins, &nk_long);
        OfflineRegistryHive::parse_nk_node(
            bins,
            nk_long_off as usize,
            "",
            false,
            0,
            &mut dummy_hive,
        );
        verify_nk_cycles_and_bin_boundaries(bins, &mut dummy_hive);
    }

    /// Exercises `parse_nk_node` cycle/sentinel value-list guards and `to_bytes` 4096-byte alignment boundaries.
    ///
    /// # Arguments
    ///
    /// * `bins` - Mutable `hbin` buffer.
    /// * `dummy_hive` - Scratch [`OfflineRegistryHive`] receiving parsed entries.
    fn verify_nk_cycles_and_bin_boundaries(
        bins: &mut Vec<u8>,
        dummy_hive: &mut OfflineRegistryHive,
    ) {
        // nk with truncated val_list, bad vk entry, unallocated val_list, and self-cyclic subkey (depth > 64)
        let bad_vk_list = push_raw_cell(bins, &999_999u32.to_le_bytes());
        let cyc_nk_pos = u32::try_from(bins.len()).unwrap_or(0);
        let mut li_cyc = Vec::from(&b"li\x01\x00"[..]);
        li_cyc.extend_from_slice(&cyc_nk_pos.to_le_bytes());
        let mut cyc_nk = vec![0u8; 77];
        crate::error::slice_copy(cyc_nk.as_mut(), 0..2, b"nk");
        crate::error::slice_copy(cyc_nk.as_mut(), 2..4, &0x0020u16.to_le_bytes());
        crate::error::slice_copy(cyc_nk.as_mut(), 20..24, &1u32.to_le_bytes());
        crate::error::slice_copy(cyc_nk.as_mut(), 36..40, &2u32.to_le_bytes());
        crate::error::slice_copy(cyc_nk.as_mut(), 40..44, &bad_vk_list.to_le_bytes());
        crate::error::slice_copy(cyc_nk.as_mut(), 72..74, &1u16.to_le_bytes());
        crate::error::slice_set(cyc_nk.as_mut(), 76, b'A');
        let actual_nk = push_raw_cell(bins, &cyc_nk);
        crate::error::slice_copy(li_cyc.as_mut(), 4..8, &actual_nk.to_le_bytes());
        let li_cyc_off = push_raw_cell(bins, &li_cyc);
        let nk_sub_pos = (actual_nk as usize + 4).saturating_add(28);
        crate::error::slice_copy(
            bins.as_mut(),
            nk_sub_pos..nk_sub_pos.saturating_add(4),
            &li_cyc_off.to_le_bytes(),
        );
        OfflineRegistryHive::parse_nk_node(bins, actual_nk as usize, "", false, 0, dummy_hive);

        // nk with 0xFFFF_FFFF val_list_off / subkeys_off despite non-zero counts, plus unallocated val_list_off
        let mut nk_inv = vec![0u8; 77];
        crate::error::slice_copy(nk_inv.as_mut(), 0..2, b"nk");
        crate::error::slice_copy(nk_inv.as_mut(), 20..24, &1u32.to_le_bytes());
        crate::error::slice_copy(nk_inv.as_mut(), 28..32, &0xFFFF_FFFFu32.to_le_bytes());
        crate::error::slice_copy(nk_inv.as_mut(), 36..40, &1u32.to_le_bytes());
        crate::error::slice_copy(nk_inv.as_mut(), 40..44, &0xFFFF_FFFFu32.to_le_bytes());
        crate::error::slice_copy(nk_inv.as_mut(), 72..74, &1u16.to_le_bytes());
        crate::error::slice_set(nk_inv.as_mut(), 76, b'B');
        let nk_inv_off = push_raw_cell(bins, &nk_inv);
        OfflineRegistryHive::parse_nk_node(bins, nk_inv_off as usize, "", false, 0, dummy_hive);

        crate::error::slice_copy(nk_inv.as_mut(), 40..44, &999_999u32.to_le_bytes());
        let nk_unalloc_vl = push_raw_cell(bins, &nk_inv);
        OfflineRegistryHive::parse_nk_node(bins, nk_unalloc_vl as usize, "", false, 0, dummy_hive);

        // Exercise to_bytes exact 4096-byte and (4096 - 2)-byte hbin fill boundaries
        let base_hive = OfflineRegistryHive::new("S");
        let base_used = {
            let mut a = HiveCellArena::default();
            a.emit_nk_tree("S", true, 0xFFFF_FFFF, &HiveTreeNode::default());
            a.cells.len().saturating_add(32)
        };
        for target_rem in [0usize, 4094usize] {
            let mut h = base_hive.clone();
            // Probe exact payload length that hits used_in_bin % 4096 == target_rem
            for pad in (3900usize..4060usize).step_by(2) {
                h.set_value("", "P", OfflineRegistryData::Binary(vec![0xAB; pad]));
                let mut root = HiveTreeNode::default();
                root.values.insert(
                    "P".to_string(),
                    OfflineRegistryData::Binary(vec![0xAB; pad]),
                );
                let mut a = HiveCellArena::default();
                a.emit_nk_tree("S", true, 0xFFFF_FFFF, &root);
                if a.cells.len().saturating_add(32) % 4096 == target_rem {
                    let bytes = h.to_bytes();
                    assert!(bytes.len() >= 8192);
                    break;
                }
            }
        }
        std::hint::black_box(base_used);
    }
}
