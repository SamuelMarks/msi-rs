//! Compound File Binary Format Reader ([MS-CFB] 2.3 - 2.6).

use crate::cfb::directory::{
    compare_cfb_names, DirectoryEntry, ObjectType, StorageClsid, StreamId, DIRECTORY_ENTRY_SIZE,
};
use crate::cfb::header::{CfbHeader, CfbVersion};
use crate::cfb::sector::{MiniSectorId, SectorId};
use crate::error::{MsiError, Result};
use std::cmp::Ordering;
use std::collections::HashSet;

/// Reader for inspecting and extracting streams from a Compound File Binary Format container.
#[derive(Debug, Clone)]
pub struct CfbReader {
    /// Parsed container header.
    header: CfbHeader,
    /// Raw underlying container byte buffer.
    data: Vec<u8>,
    /// Flattened FAT table mapping sector index to next sector ID.
    fat: Vec<SectorId>,
    /// Flattened `MiniFAT` table mapping mini-sector index to next mini-sector ID.
    minifat: Vec<MiniSectorId>,
    /// Directory entries array starting with the Root Storage entry at index 0.
    directory_entries: Vec<DirectoryEntry>,
    /// Fully assembled mini-stream buffer.
    mini_stream: Vec<u8>,
}

impl Default for CfbReader {
    /// Creates an empty, default [`CfbReader`].
    ///
    /// # Returns
    ///
    /// An empty [`CfbReader`] with default header and empty data.
    fn default() -> Self {
        Self {
            header: CfbHeader::new(CfbVersion::V3),
            data: Vec::new(),
            fat: Vec::new(),
            minifat: Vec::new(),
            directory_entries: Vec::new(),
            mini_stream: Vec::new(),
        }
    }
}

impl CfbReader {
    /// Collects all `FAT` sector locations from the header `DIFAT` array and chained `DIFAT` sectors.
    ///
    /// # Arguments
    ///
    /// * `header` - Parsed [`CfbHeader`].
    /// * `data` - Full `CFB` container byte slice.
    ///
    /// # Returns
    ///
    /// Ordered list of regular [`SectorId`] values housing `FAT` sectors.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::SectorChainCycle`] on `DIFAT` loops or [`MsiError::CfbCorrupted`] if a
    /// `DIFAT` sector starts past the end of `data`.
    fn collect_difat_sectors(header: &CfbHeader, data: &[u8]) -> Result<Vec<SectorId>> {
        let mut difat_sectors = Vec::new();
        for &sec in header.difat_table() {
            if sec.is_regular() {
                difat_sectors.push(sec);
            }
        }

        if header.num_difat_sectors() > 0 {
            let mut current_difat = header.first_difat_sector();
            let mut visited_difat = HashSet::new();
            let sector_size = header.sector_size();

            for _ in 0..header.num_difat_sectors() {
                if !current_difat.is_regular() {
                    break;
                }
                if !visited_difat.insert(current_difat) {
                    return Err(MsiError::SectorChainCycle {
                        sector: current_difat.as_u32(),
                    });
                }

                let raw_offset = current_difat
                    .file_offset(header.sector_shift())
                    .unwrap_or(0);
                let offset = usize::try_from(raw_offset).unwrap_or(usize::MAX);
                if offset >= data.len() {
                    return Err(MsiError::CfbCorrupted {
                        offset: raw_offset,
                        reason: "DIFAT sector start offset is beyond file boundary".to_string(),
                    });
                }

                let end = offset.saturating_add(sector_size).min(data.len());
                let mut sector_bytes = data.get(offset..end).unwrap_or_default().to_vec();
                if sector_bytes.len() < sector_size {
                    sector_bytes.resize(sector_size, 0);
                }
                let entries_per_sector = sector_size.saturating_sub(4) / 4;
                for i in 0..entries_per_sector {
                    let ent_offset = i.saturating_mul(4);
                    let sec_val = u32::from_le_bytes([
                        sector_bytes.get(ent_offset).copied().unwrap_or_default(),
                        sector_bytes
                            .get(ent_offset.saturating_add(1))
                            .copied()
                            .unwrap_or_default(),
                        sector_bytes
                            .get(ent_offset.saturating_add(2))
                            .copied()
                            .unwrap_or_default(),
                        sector_bytes
                            .get(ent_offset.saturating_add(3))
                            .copied()
                            .unwrap_or_default(),
                    ]);
                    let sec = SectorId::new(sec_val);
                    if sec.is_regular() {
                        difat_sectors.push(sec);
                    }
                }

                let next_difat_offset = sector_size.saturating_sub(4);
                let next_val = u32::from_le_bytes([
                    sector_bytes
                        .get(next_difat_offset)
                        .copied()
                        .unwrap_or_default(),
                    sector_bytes
                        .get(next_difat_offset.saturating_add(1))
                        .copied()
                        .unwrap_or_default(),
                    sector_bytes
                        .get(next_difat_offset.saturating_add(2))
                        .copied()
                        .unwrap_or_default(),
                    sector_bytes
                        .get(next_difat_offset.saturating_add(3))
                        .copied()
                        .unwrap_or_default(),
                ]);
                current_difat = SectorId::new(next_val);
            }
        }

        Ok(difat_sectors)
    }

    /// Concatenates all `FAT` sectors listed in `difat_sectors` into a flat [`SectorId`] table.
    ///
    /// # Arguments
    ///
    /// * `header` - Parsed [`CfbHeader`].
    /// * `data` - Full `CFB` container byte slice.
    /// * `difat_sectors` - Ordered `FAT` sector locations collected via [`Self::collect_difat_sectors`].
    ///
    /// # Returns
    ///
    /// Flattened `FAT` allocation table indexed by regular sector number.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CfbCorrupted`] if any `FAT` sector offset starts past `data.len()`.
    fn build_fat_table(
        header: &CfbHeader,
        data: &[u8],
        difat_sectors: &[SectorId],
    ) -> Result<Vec<SectorId>> {
        let sector_size = header.sector_size();
        let entries_per_fat_sector = sector_size / 4;
        let mut fat =
            Vec::with_capacity(difat_sectors.len().saturating_mul(entries_per_fat_sector));

        for &fat_sec in difat_sectors {
            let raw_offset = fat_sec.file_offset(header.sector_shift()).unwrap_or(0);
            let offset = usize::try_from(raw_offset).unwrap_or(usize::MAX);
            if offset >= data.len() {
                return Err(MsiError::CfbCorrupted {
                    offset: raw_offset,
                    reason: "FAT sector start offset is beyond file boundary".to_string(),
                });
            }

            let end = offset.saturating_add(sector_size).min(data.len());
            let mut sector_bytes = data.get(offset..end).unwrap_or_default().to_vec();
            if sector_bytes.len() < sector_size {
                sector_bytes.resize(sector_size, 0);
            }
            for i in 0..entries_per_fat_sector {
                let ent_offset = i.saturating_mul(4);
                let next_sec_val = u32::from_le_bytes([
                    sector_bytes.get(ent_offset).copied().unwrap_or_default(),
                    sector_bytes
                        .get(ent_offset.saturating_add(1))
                        .copied()
                        .unwrap_or_default(),
                    sector_bytes
                        .get(ent_offset.saturating_add(2))
                        .copied()
                        .unwrap_or_default(),
                    sector_bytes
                        .get(ent_offset.saturating_add(3))
                        .copied()
                        .unwrap_or_default(),
                ]);
                fat.push(SectorId::new(next_sec_val));
            }
        }

        Ok(fat)
    }

    /// Creates and parses a new [`CfbReader`] from raw container bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Complete CFB container byte slice.
    ///
    /// # Returns
    ///
    /// A parsed and validated [`CfbReader`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if header validation, FAT traversal, directory parsing,
    /// or Mini-Stream extraction encounters corruption or cycles.
    pub fn new(bytes: &[u8]) -> Result<Self> {
        let header = CfbHeader::parse(bytes)?;
        let data = bytes.to_vec();

        let difat_sectors = Self::collect_difat_sectors(&header, &data)?;
        let fat = Self::build_fat_table(&header, &data, &difat_sectors)?;

        let dir_bytes = Self::read_sector_chain_bytes(
            &data,
            &fat,
            header.first_dir_sector(),
            header.sector_shift(),
        )?;

        let num_entries = dir_bytes.len() / DIRECTORY_ENTRY_SIZE;
        let mut directory_entries = Vec::with_capacity(num_entries);
        for i in 0..num_entries {
            let offset = i.saturating_mul(DIRECTORY_ENTRY_SIZE);
            let entry_slice = dir_bytes
                .get(offset..offset.saturating_add(DIRECTORY_ENTRY_SIZE))
                .unwrap_or_default();
            let entry_id = u32::try_from(i).unwrap_or(u32::MAX);
            let entry = DirectoryEntry::parse(entry_slice, entry_id)?;
            directory_entries.push(entry);
        }

        if directory_entries.is_empty() {
            return Err(MsiError::CfbCorrupted {
                offset: 0,
                reason: "Directory table contains zero entries; root entry missing".to_string(),
            });
        }

        Self::validate_directory_tree(&directory_entries)?;

        let root_entry = crate::error::slice_get(&directory_entries, 0)?;
        let mini_stream_len = usize::try_from(root_entry.stream_size()).unwrap_or(usize::MAX);
        let mini_stream = if mini_stream_len > 0 && root_entry.start_sector().is_regular() {
            let raw_mini = Self::read_sector_chain_bytes(
                &data,
                &fat,
                root_entry.start_sector(),
                header.sector_shift(),
            )?;
            if raw_mini.len() < mini_stream_len {
                return Err(MsiError::StreamSizeMismatch {
                    expected: root_entry.stream_size(),
                    actual: raw_mini.len() as u64,
                });
            }
            raw_mini
                .get(0..mini_stream_len)
                .unwrap_or_default()
                .to_vec()
        } else {
            Vec::new()
        };

        let mut minifat = Vec::new();
        if header.num_minifat_sectors() > 0 && header.first_minifat_sector().is_regular() {
            let minifat_bytes = Self::read_sector_chain_bytes(
                &data,
                &fat,
                header.first_minifat_sector(),
                header.sector_shift(),
            )?;
            let total_minifat_entries = minifat_bytes.len() / 4;
            minifat.reserve(total_minifat_entries);
            for i in 0..total_minifat_entries {
                let offset = i.saturating_mul(4);
                let val = u32::from_le_bytes([
                    minifat_bytes.get(offset).copied().unwrap_or_default(),
                    minifat_bytes
                        .get(offset.saturating_add(1))
                        .copied()
                        .unwrap_or_default(),
                    minifat_bytes
                        .get(offset.saturating_add(2))
                        .copied()
                        .unwrap_or_default(),
                    minifat_bytes
                        .get(offset.saturating_add(3))
                        .copied()
                        .unwrap_or_default(),
                ]);
                minifat.push(MiniSectorId::new(val));
            }
        }

        Ok(Self {
            header,
            data,
            fat,
            minifat,
            directory_entries,
            mini_stream,
        })
    }

    /// Reads all contiguous bytes from a sector chain in the FAT.
    ///
    /// # Arguments
    ///
    /// * `data` - Full CFB container byte slice.
    /// * `fat` - Parsed File Allocation Table (`FAT`) sector array.
    /// * `start_sector` - First [`SectorId`] in the chain.
    /// * `sector_shift` - Log2 sector size shift (`9` for 512B, `12` for 4096B).
    ///
    /// # Returns
    ///
    /// Concatenated byte vector from all sectors in the chain.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::SectorChainCycle`] if a `FAT` cycle is encountered or
    /// [`MsiError::CfbCorrupted`] if a sector offset lies outside `data`.
    fn read_sector_chain_bytes(
        data: &[u8],
        fat: &[SectorId],
        start_sector: SectorId,
        sector_shift: u16,
    ) -> Result<Vec<u8>> {
        if !start_sector.is_regular() {
            return Ok(Vec::new());
        }

        let sector_size = 1usize << sector_shift;
        let mut result = Vec::new();
        let mut current = start_sector;
        let mut visited = HashSet::new();

        while current.is_regular() {
            if !visited.insert(current) {
                return Err(MsiError::SectorChainCycle {
                    sector: current.as_u32(),
                });
            }

            let raw_offset = current.file_offset(sector_shift).unwrap_or(0);
            let offset = usize::try_from(raw_offset).unwrap_or(usize::MAX);
            if offset >= data.len() {
                return Err(MsiError::CfbCorrupted {
                    offset: raw_offset,
                    reason: "Sector start offset is beyond file boundary".to_string(),
                });
            }

            let end = offset.saturating_add(sector_size).min(data.len());
            result.extend_from_slice(data.get(offset..end).unwrap_or_default());
            if end.saturating_sub(offset) < sector_size {
                result.resize(
                    result
                        .len()
                        .saturating_add(sector_size.saturating_sub(end.saturating_sub(offset))),
                    0,
                );
            }

            let idx = current.as_u32() as usize;
            if idx >= fat.len() {
                break;
            }
            current = fat.get(idx).copied().unwrap_or(SectorId::END_OF_CHAIN);
        }

        Ok(result)
    }

    /// Returns a reference to the parsed CFB header.
    ///
    /// # Returns
    ///
    /// Reference to the [`CfbHeader`].
    #[must_use]
    pub const fn header(&self) -> &CfbHeader {
        &self.header
    }

    /// Validates that the CFB directory tree rooted at entry `0` contains no cycles or shared nodes.
    ///
    /// # Arguments
    ///
    /// * `directory_entries` - Parsed CFB directory entries.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the directory hierarchy is acyclic.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CfbCorrupted`] if any sibling or child link revisits an already-visited entry.
    fn validate_directory_tree(directory_entries: &[DirectoryEntry]) -> Result<()> {
        let mut visited = HashSet::with_capacity(directory_entries.len());
        visited.insert(0_u32);
        let root = crate::error::slice_get(directory_entries, 0)?;
        let mut stack = vec![root.left_sibling(), root.right_sibling(), root.child()];
        while let Some(stream_id) = stack.pop() {
            if !stream_id.is_valid() {
                continue;
            }
            let raw_id = stream_id.as_u32();
            if !visited.insert(raw_id) {
                return Err(MsiError::CfbCorrupted {
                    offset: 0,
                    reason: format!(
                        "Cycle or shared node detected in CFB directory tree at entry {raw_id}"
                    ),
                });
            }
            if let Some(entry) = directory_entries.get(raw_id as usize) {
                stack.push(entry.left_sibling());
                stack.push(entry.right_sibling());
                stack.push(entry.child());
            }
        }
        Ok(())
    }

    /// Extracts a named root sub-storage into a standalone serialized `CFB` container.
    ///
    /// # Arguments
    ///
    /// * `name` - Root-level `ObjectType::Storage` directory entry name (e.g. an embedded transform).
    ///
    /// # Returns
    ///
    /// Serialized `CFB` v3 container bytes containing the sub-storage's child streams and `CLSID`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::StreamNotFound`] if `name` is absent, [`MsiError::InvalidArgument`] if
    /// `name` is not an `ObjectType::Storage`, or [`MsiError::CfbCorrupted`] if a child index, cycle, or stream is corrupt.
    pub fn extract_sub_storage(&self, name: &str) -> Result<Vec<u8>> {
        use crate::cfb::header::CfbVersion;
        use crate::cfb::writer::CfbWriter;
        let entry = self.find_entry(name)?;
        if entry.object_type() != ObjectType::Storage {
            return Err(MsiError::InvalidArgument {
                argument: "name".to_string(),
                reason: format!("entry '{name}' is not a storage"),
            });
        }

        let mut writer = CfbWriter::new(CfbVersion::V3).with_root_clsid(entry.storage_clsid());

        let mut visited = HashSet::new();
        let mut queue = vec![entry.child()];
        while let Some(current_id) = queue.pop() {
            if current_id == StreamId::NO_STREAM {
                continue;
            }
            if !visited.insert(current_id.as_u32()) {
                return Err(MsiError::CfbCorrupted {
                    offset: 0,
                    reason: "Cycle detected in CFB sub-storage directory tree".into(),
                });
            }
            let idx = current_id.as_u32() as usize;
            if idx >= self.directory_entries.len() {
                return Err(MsiError::CfbCorrupted {
                    offset: 0,
                    reason: "Invalid directory index".into(),
                });
            }
            let child_entry = crate::error::slice_get(&self.directory_entries, idx)?;

            queue.push(child_entry.left_sibling());
            queue.push(child_entry.right_sibling());

            if child_entry.object_type() == ObjectType::Stream {
                let stream_bytes = self.read_stream_from_entry(child_entry)?;
                writer.add_stream(child_entry.name(), &stream_bytes)?;
            }
        }

        Ok(writer.build())
    }

    /// Returns the parsed array of CFB directory entries.
    ///
    /// # Returns
    ///
    /// A slice of [`DirectoryEntry`].
    #[must_use]
    pub fn entries(&self) -> &[DirectoryEntry] {
        &self.directory_entries
    }

    /// Returns the root storage class identifier (CLSID).
    ///
    /// # Returns
    ///
    /// The root [`StorageClsid`].
    #[must_use]
    pub fn root_clsid(&self) -> StorageClsid {
        self.directory_entries
            .first()
            .map_or(StorageClsid::Empty, |e| {
                StorageClsid::from_bytes(*e.clsid())
            })
    }

    /// Recursively searches a storage's Red-Black tree for a child with the specified name.
    ///
    /// # Arguments
    ///
    /// * `root_id` - Root [`StreamId`] of the sibling Red-Black tree to search.
    /// * `target_name` - Target stream or storage name compared under `[MS-CFB]` 2.6.4 rules.
    ///
    /// # Returns
    ///
    /// `Ok(Some(StreamId))` if found, or `Ok(None)` if absent.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CfbCorrupted`] if a cycle is encountered in the sibling links.
    fn find_in_tree(&self, root_id: StreamId, target_name: &str) -> Result<Option<StreamId>> {
        let mut visited = HashSet::new();
        let mut current_id = root_id;
        while current_id.is_valid() {
            if !visited.insert(current_id.as_u32()) {
                return Err(MsiError::CfbCorrupted {
                    offset: 0,
                    reason: "Cycle detected in CFB directory Red-Black tree".into(),
                });
            }
            let idx = current_id.as_u32() as usize;
            let Some(entry) = self.directory_entries.get(idx) else {
                break;
            };

            match compare_cfb_names(target_name, entry.name()) {
                Ordering::Less => {
                    current_id = entry.left_sibling();
                }
                Ordering::Greater => {
                    current_id = entry.right_sibling();
                }
                Ordering::Equal => {
                    return Ok(Some(current_id));
                }
            }
        }
        Ok(None)
    }

    /// Finds a directory entry by its stream name under the root storage.
    ///
    /// # Arguments
    ///
    /// * `name` - The stream or storage name to locate.
    ///
    /// # Returns
    ///
    /// A reference to the [`DirectoryEntry`], or an error if not found.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::StreamNotFound`] if no entry with this name exists, or
    /// [`MsiError::CfbCorrupted`] if the directory Red-Black tree contains a cycle.
    pub fn find_entry(&self, name: &str) -> Result<&DirectoryEntry> {
        let root_child = crate::error::slice_get(&self.directory_entries, 0)?.child();
        let Some(stream_id) = self.find_in_tree(root_child, name)? else {
            return Err(MsiError::StreamNotFound {
                name: name.to_string(),
            });
        };
        let idx = stream_id.as_u32() as usize;
        crate::error::slice_get(&self.directory_entries, idx)
    }

    /// Reads and extracts the complete payload bytes of a stream by name.
    ///
    /// Automatically determines whether the stream is housed in regular sectors
    /// or inside the Mini-Stream, and truncates to the exact stream size.
    ///
    /// # Arguments
    ///
    /// * `name` - The name of the stream to read.
    ///
    /// # Returns
    ///
    /// A [`Vec<u8>`] containing the stream payload.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::StreamNotFound`], [`MsiError::InvalidSector`], or [`MsiError::CfbCorrupted`].
    pub fn read_stream(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self.find_entry(name)?;
        self.read_stream_from_entry(entry)
    }

    /// Reads the binary payload of a stream directly from its parsed [`DirectoryEntry`].
    ///
    /// # Arguments
    ///
    /// * `entry` - Parsed [`DirectoryEntry`] of type [`ObjectType::Stream`].
    ///
    /// # Returns
    ///
    /// Extracted byte payload truncated to `entry.stream_size()`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `entry` is not a stream,
    /// [`MsiError::SectorChainCycle`] on `FAT`/`MiniFAT` loops, [`MsiError::CfbCorrupted`] on
    /// out-of-bounds sectors, or [`MsiError::StreamSizeMismatch`] on truncated chains.
    pub(crate) fn read_stream_from_entry(&self, entry: &DirectoryEntry) -> Result<Vec<u8>> {
        if entry.object_type() != ObjectType::Stream {
            return Err(MsiError::InvalidArgument {
                argument: "entry".to_string(),
                reason: format!("entry '{}' is not a stream", entry.name()),
            });
        }

        let stream_len = usize::try_from(entry.stream_size()).unwrap_or(usize::MAX);
        if stream_len == 0 {
            return Ok(Vec::new());
        }

        if stream_len < self.header.mini_stream_cutoff() as usize {
            // Stream is stored in the Mini-Stream
            let mini_shift = self.header.mini_sector_shift();
            let mini_size = 1 << mini_shift;
            let mut result = Vec::with_capacity(stream_len);
            let mut current = MiniSectorId::new(entry.start_sector().as_u32());
            let mut visited = HashSet::new();

            while current.is_regular() {
                if !visited.insert(current) {
                    return Err(MsiError::SectorChainCycle {
                        sector: current.as_u32(),
                    });
                }

                let offset = usize::try_from(current.mini_stream_offset(mini_shift).unwrap_or(0))
                    .unwrap_or(usize::MAX);
                if offset.saturating_add(mini_size) > self.mini_stream.len() {
                    return Err(MsiError::CfbCorrupted {
                        offset: offset as u64,
                        reason: "Mini-sector extends beyond mini-stream boundary".to_string(),
                    });
                }

                result.extend_from_slice(
                    self.mini_stream
                        .get(offset..offset.saturating_add(mini_size))
                        .unwrap_or_default(),
                );

                let idx = current.as_u32() as usize;
                if idx >= self.minifat.len() {
                    break;
                }
                current = self
                    .minifat
                    .get(idx)
                    .copied()
                    .unwrap_or(MiniSectorId::END_OF_CHAIN);
            }

            if result.len() < stream_len {
                return Err(MsiError::StreamSizeMismatch {
                    expected: stream_len as u64,
                    actual: result.len() as u64,
                });
            }
            result.truncate(stream_len);
            Ok(result)
        } else {
            // Stream is stored in regular sectors
            let raw_bytes = Self::read_sector_chain_bytes(
                &self.data,
                &self.fat,
                entry.start_sector(),
                self.header.sector_shift(),
            )?;

            if raw_bytes.len() < stream_len {
                return Err(MsiError::StreamSizeMismatch {
                    expected: stream_len as u64,
                    actual: raw_bytes.len() as u64,
                });
            }
            let mut result = raw_bytes;
            result.truncate(stream_len);
            Ok(result)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `extract_sub_storage` succeeds on a valid storage and rejects out-of-bounds child indices.
    #[test]
    fn test_extract_sub_storage_success_and_invalid_index() -> Result<()> {
        use crate::cfb::header::CfbVersion;
        use crate::cfb::writer::CfbWriter;
        let mut builder = CfbWriter::new(CfbVersion::V3);
        crate::check!(builder.add_stream("AStream", b"data").is_ok());
        let mut bytes = builder.build();

        let root_dir_sec = crate::error::read_u32_le(&bytes, 48) as usize;
        let offset = (root_dir_sec + 1) * 512;
        for i in 1..4 {
            let entry_off = offset + i * 128;
            if bytes.get(entry_off + 66).copied().unwrap_or_default() == 2 {
                crate::error::slice_set(bytes.as_mut(), entry_off + 66, 1);
            }
        }

        let reader = CfbReader::new(&bytes)?;
        let extracted = reader.extract_sub_storage("AStream")?;
        crate::check_ne!(extracted.len(), 0);

        for i in 1..4 {
            let entry_off = offset + i * 128;
            if bytes.get(entry_off + 66).copied().unwrap_or_default() == 1 {
                let val: u32 = 1000;
                crate::error::slice_copy(
                    bytes.as_mut(),
                    entry_off + 76..entry_off + 80,
                    &val.to_le_bytes(),
                );
            }
        }
        let reader2 = CfbReader::new(&bytes)?;
        crate::check!(reader2.extract_sub_storage("AStream").is_err());
        Ok(())
    }

    /// Verifies `extract_sub_storage` rejects `ObjectType::Stream` targets with `InvalidArgument`.
    #[test]
    fn test_extract_sub_storage_invalid() -> Result<()> {
        use crate::cfb::header::CfbVersion;
        use crate::cfb::writer::CfbWriter;
        let mut builder = CfbWriter::new(CfbVersion::V3);
        crate::check!(builder.add_stream("AStream", b"data").is_ok());

        let temp_dir = tempfile::tempdir()?;
        let path = temp_dir.path().join("test.cfb");
        crate::check!(std::fs::write(&path, builder.build()).is_ok());

        let reader = CfbReader::new(&std::fs::read(&path)?)?;

        crate::check!(matches!(
            reader.extract_sub_storage("AStream"),
            Err(MsiError::InvalidArgument { .. })
        ));
        Ok(())
    }

    use crate::cfb::header::CfbVersion;

    /// Builds a minimal valid `CFB` v3 binary container in memory for reader tests.
    ///
    /// # Returns
    ///
    /// Synthesized 13-sector `CFB` v3 image containing `TestStream` (5000 bytes) and `SubStorage`.
    fn build_minimal_cfb() -> Vec<u8> {
        let mut header = CfbHeader::new(CfbVersion::V3);
        header.set_num_fat_sectors(1);
        header.set_first_dir_sector(SectorId::new(1));
        header.set_first_minifat_sector(SectorId::END_OF_CHAIN);
        header.set_first_difat_sector(SectorId::END_OF_CHAIN);
        header.difat_table_mut()[0] = SectorId::new(0);

        let mut data = vec![0u8; 512 * 4];
        crate::error::slice_copy(data.as_mut(), 0..512, &header.to_bytes());

        let fat_offset = 512;
        crate::error::slice_copy(
            data.as_mut(),
            fat_offset..fat_offset + 4,
            &SectorId::FAT.as_u32().to_le_bytes(),
        );
        crate::error::slice_copy(
            data.as_mut(),
            fat_offset + 4..fat_offset + 8,
            &SectorId::END_OF_CHAIN.as_u32().to_le_bytes(),
        );

        for i in 2u32..11u32 {
            let off = fat_offset.saturating_add((i as usize) * 4);
            crate::error::slice_copy(
                data.as_mut(),
                off..off.saturating_add(4),
                &i.saturating_add(1).to_le_bytes(),
            );
        }
        crate::error::slice_copy(
            data.as_mut(),
            fat_offset + 11 * 4..fat_offset + 12 * 4,
            &SectorId::END_OF_CHAIN.as_u32().to_le_bytes(),
        );

        for i in 12usize..128usize {
            let off = fat_offset.saturating_add(i.saturating_mul(4));
            crate::error::slice_copy(
                data.as_mut(),
                off..off.saturating_add(4),
                &SectorId::FREE.as_u32().to_le_bytes(),
            );
        }

        let mut root = DirectoryEntry::new("Root Entry", ObjectType::Root);
        root.set_child(StreamId::new(1));
        root.set_start_sector(SectorId::END_OF_CHAIN);

        let mut stream_ent = DirectoryEntry::new("TestStream", ObjectType::Stream);
        stream_ent.set_start_sector(SectorId::new(2));
        stream_ent.set_stream_size(5000);
        stream_ent.set_left_sibling(StreamId::new(2));

        let storage_ent = DirectoryEntry::new("SubStorage", ObjectType::Storage);

        let dir_offset = 1024;
        crate::error::slice_copy(
            data.as_mut(),
            dir_offset..dir_offset + 128,
            &root.to_bytes(),
        );
        crate::error::slice_copy(
            data.as_mut(),
            dir_offset + 128..dir_offset + 256,
            &stream_ent.to_bytes(),
        );
        crate::error::slice_copy(
            data.as_mut(),
            dir_offset + 256..dir_offset + 384,
            &storage_ent.to_bytes(),
        );

        data.resize(512 * 13, 0xAA);
        crate::error::slice_fill(data.as_mut(), 1536.., 0xAA);

        data
    }

    /// Verifies zero-padding recovery when the final regular data sector of a stream is truncated.
    #[test]
    fn test_cfb_reader_truncated_sector() -> Result<()> {
        let mut bytes = build_minimal_cfb();
        let truncated_len = 6656 - 512 + 208;
        bytes.truncate(truncated_len);

        let reader = CfbReader::new(&bytes)?;
        let data = reader.read_stream("TestStream")?;
        crate::check_eq!(data.len(), 5000);
        Ok(())
    }

    /// Tests [`CfbReader::default`] constructor.
    #[test]
    fn test_cfb_reader_default() {
        let def = CfbReader::default();
        assert_eq!(def.entries().len(), 0);
        assert_eq!(def.header().version(), CfbVersion::V3);
    }

    /// Tests constructing [`CfbReader`] and reading streams.
    ///
    /// # Returns
    ///
    /// Synthesized CFB container byte vector or unit test completion.
    #[test]
    fn test_cfb_reader_basic() -> Result<()> {
        let bytes = build_minimal_cfb();
        let r = CfbReader::new(&bytes)?;
        crate::check_eq!(r.header().version(), CfbVersion::V3);
        crate::check_eq!(r.entries().len(), 4); // 512 / 128 = 4 entries in sector 1

        let ent = r.find_entry("TestStream");
        crate::check!(ent.is_ok());
        crate::check_eq!(ent.map(DirectoryEntry::name), Ok("TestStream"));

        crate::check!(r.find_entry("NonExistent").is_err());

        // Test reading 0-byte stream
        let mut zero_stream_writer = crate::cfb::writer::CfbWriter::new(CfbVersion::V3);
        crate::check!(zero_stream_writer.add_stream("ZeroStream", &[]).is_ok());
        let zero_cfb = zero_stream_writer.build();
        let zero_reader = CfbReader::new(&zero_cfb)?;
        crate::check_eq!(zero_reader.read_stream("ZeroStream"), Ok(Vec::new()));

        // Read stream data
        let data = r.read_stream("TestStream")?;
        crate::check_eq!(data, vec![0xAA; 5000]);

        // Read non-stream entry (SubStorage)
        crate::check!(r.read_stream("SubStorage").is_err());
        Ok(())
    }

    /// Tests error handling for corrupted headers or zero-length directory.
    ///
    /// # Returns
    ///
    /// Synthesized CFB container byte vector or unit test completion.
    #[test]
    fn test_cfb_reader_errors() -> Result<()> {
        crate::check!(CfbReader::new(&[0u8; 100]).is_err());

        // Corrupted file where sector extends beyond boundary
        let mut bytes = build_minimal_cfb();
        bytes.truncate(1024); // Cut off directory sector
        crate::check!(CfbReader::new(&bytes).is_err());

        // Zero directory entries
        let mut zero_dir_bytes = build_minimal_cfb();
        let mut header = CfbHeader::parse(&zero_dir_bytes)?;
        header.set_first_dir_sector(SectorId::END_OF_CHAIN);
        crate::error::slice_copy(zero_dir_bytes.as_mut(), 0..512, &header.to_bytes());
        crate::check!(CfbReader::new(&zero_dir_bytes).is_err());
        Ok(())
    }

    /// Tests external DIFAT sector chain traversal, cycles, and boundary checks.
    ///
    /// # Returns
    ///
    /// Synthesized CFB container byte vector or unit test completion.
    #[test]
    fn test_cfb_reader_difat_chains() -> Result<()> {
        // Build CFB with 1 external DIFAT sector
        let mut bytes = build_minimal_cfb();
        bytes.resize(512 * 6, 0); // Add sectors 3 and 4

        let mut header = CfbHeader::parse(&bytes)?;
        header.set_first_difat_sector(SectorId::new(3));
        header.set_num_difat_sectors(1);
        crate::error::slice_copy(bytes.as_mut(), 0..512, &header.to_bytes());

        // Write Sector 3: DIFAT sector
        // Contains FAT sector 0 and next DIFAT is END_OF_CHAIN
        let difat_offset = 512 * 4; // Sector 3 offset (header + 3 sectors)
        crate::error::slice_copy(
            bytes.as_mut(),
            difat_offset..difat_offset + 4,
            &0u32.to_le_bytes(),
        );
        for i in 1..127 {
            crate::error::slice_copy(
                bytes.as_mut(),
                difat_offset + i * 4..difat_offset + i * 4 + 4,
                &SectorId::FREE.as_u32().to_le_bytes(),
            );
        }
        let next_difat_offset = difat_offset + 508;
        crate::error::slice_copy(
            bytes.as_mut(),
            next_difat_offset..next_difat_offset + 4,
            &SectorId::END_OF_CHAIN.as_u32().to_le_bytes(),
        );

        let reader = CfbReader::new(&bytes);
        crate::check!(reader.is_ok());

        // Test DIFAT cycle
        let mut cycle_bytes = bytes.clone();
        crate::error::slice_copy(
            cycle_bytes.as_mut(),
            next_difat_offset..next_difat_offset + 4,
            &3u32.to_le_bytes(),
        ); // Points back to sector 3
        let mut header_cycle = header.clone();
        header_cycle.set_num_difat_sectors(2);
        crate::error::slice_copy(cycle_bytes.as_mut(), 0..512, &header_cycle.to_bytes());
        crate::check!(CfbReader::new(&cycle_bytes).is_err());

        // Test partial DIFAT sector zero-padding recovery
        let mut oob_bytes = bytes.clone();
        oob_bytes.truncate(difat_offset + 256);
        crate::check!(CfbReader::new(&oob_bytes).is_ok());

        // Test FAT sector out of bounds
        let mut bad_fat_header = header.clone();
        bad_fat_header.difat_table_mut()[0] = SectorId::new(99);
        let mut bad_fat_bytes = bytes.clone();
        crate::error::slice_copy(bad_fat_bytes.as_mut(), 0..512, &bad_fat_header.to_bytes());
        crate::check!(matches!(
            CfbReader::new(&bad_fat_bytes),
            Err(MsiError::CfbCorrupted { .. })
        ));
        Ok(())
    }

    /// Tests FAT chain cycles, `MiniFAT` stream reading, `MiniFAT` cycles, and size mismatches.
    #[test]
    fn test_cfb_reader_chains_and_mini_stream() -> Result<()> {
        // FAT cycle test
        let mut cycle_bytes = build_minimal_cfb();
        // Set FAT[2] = 2 (self-loop)
        let fat_offset = 512;
        crate::error::slice_copy(
            cycle_bytes.as_mut(),
            fat_offset + 8..fat_offset + 12,
            &2u32.to_le_bytes(),
        );
        let reader = CfbReader::new(&cycle_bytes)?;
        crate::check!(reader.read_stream("TestStream").is_err());

        // Test Mini-Stream reading with writer
        let mut writer = crate::cfb::writer::CfbWriter::new(CfbVersion::V3);
        crate::check!(writer.add_stream("Mini1", b"Mini-stream content 1").is_ok());
        crate::check!(writer.add_stream("Mini2", b"Mini-stream content 2").is_ok());
        let bin = writer.build();

        let r = CfbReader::new(&bin)?;
        crate::check_eq!(r.read_stream("Mini1")?, b"Mini-stream content 1");
        crate::check_eq!(r.read_stream("Mini2")?, b"Mini-stream content 2");

        // Tree navigation: search for name smaller than root child
        // "A_Stream" < "Mini1"
        crate::check!(r.find_entry("A_Stream").is_err());

        // Test mini-stream cycle
        let mut cycle_mini_bin = bin.clone();
        let parsed_header = CfbHeader::parse(&cycle_mini_bin)?;
        let minifat_sec = parsed_header.first_minifat_sector();
        let minifat_off = usize::try_from(minifat_sec.file_offset(parsed_header.sector_shift())?)
            .unwrap_or(usize::MAX);
        crate::error::slice_copy(
            cycle_mini_bin.as_mut(),
            minifat_off..minifat_off + 4,
            &0u32.to_le_bytes(),
        );

        let reader_mini_cycle = CfbReader::new(&cycle_mini_bin)?;
        crate::check!(reader_mini_cycle.read_stream("Mini1").is_err());

        // Test early DIFAT chain end when num_difat_sectors > actual chain
        let mut early_difat_bytes = build_minimal_cfb();
        let mut early_header = CfbHeader::parse(&early_difat_bytes)?;
        early_header.set_num_difat_sectors(5);
        early_header.set_first_difat_sector(SectorId::END_OF_CHAIN);
        crate::error::slice_copy(early_difat_bytes.as_mut(), 0..512, &early_header.to_bytes());
        let r_early = CfbReader::new(&early_difat_bytes);
        crate::check!(r_early.is_ok());

        // Test root mini-stream size mismatch (root entry stream_size > file bytes)
        let mut bad_root_bytes = bin.clone();
        let dir_sec = parsed_header.first_dir_sector();
        let dir_off = usize::try_from(dir_sec.file_offset(parsed_header.sector_shift())?)
            .unwrap_or(usize::MAX);
        crate::error::slice_copy(
            bad_root_bytes.as_mut(),
            dir_off + 120..dir_off + 128,
            &999_999u64.to_le_bytes(),
        );
        crate::check!(CfbReader::new(&bad_root_bytes).is_err());
        assert_cfb_corrupt_stream_bounds(&bin, dir_off, minifat_off)
    }

    /// Exercises stream size mismatches, tree `StreamId` bounds, and `FAT` sector bounds.
    ///
    /// # Arguments
    ///
    /// * `bin` - Baseline valid CFB container with mini-streams.
    /// * `dir_off` - Byte offset of the root directory sector inside `bin`.
    /// * `minifat_off` - Byte offset of the first `MiniFAT` sector inside `bin`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if any expected corruption check unexpectedly succeeds.
    fn assert_cfb_corrupt_stream_bounds(
        bin: &[u8],
        dir_off: usize,
        minifat_off: usize,
    ) -> Result<()> {
        // Test stream size mismatch on regular stream
        let mut bad_stream_bytes = build_minimal_cfb();
        let test_dir_off = 1024 + 128;
        crate::error::slice_copy(
            bad_stream_bytes.as_mut(),
            test_dir_off + 120..test_dir_off + 128,
            &100_000u64.to_le_bytes(),
        );
        let reader_bad = CfbReader::new(&bad_stream_bytes)?;
        crate::check!(reader_bad.read_stream("TestStream").is_err());

        // Test tree search with out-of-bounds StreamId
        let mut bad_tree_bytes = bin.to_vec();
        crate::error::slice_copy(
            bad_tree_bytes.as_mut(),
            dir_off.saturating_add(76)..dir_off.saturating_add(80),
            &9999u32.to_le_bytes(),
        );
        let reader_bad_tree = CfbReader::new(&bad_tree_bytes)?;
        crate::check!(reader_bad_tree.find_entry("Mini1").is_err());

        // Test mini-stream sector out of bounds of mini-stream buffer
        let mut bad_mini_sec_bytes = bin.to_vec();
        let mini1_ent_off = dir_off.saturating_add(128);
        crate::error::slice_copy(
            bad_mini_sec_bytes.as_mut(),
            mini1_ent_off.saturating_add(116)..mini1_ent_off.saturating_add(120),
            &500u32.to_le_bytes(),
        );
        let reader_bad_minisec = CfbReader::new(&bad_mini_sec_bytes)?;
        crate::check!(reader_bad_minisec.read_stream("Mini1").is_err());

        // Test mini-stream size mismatch (mini-stream ends before stream_size)
        let mut short_chain_bytes = bin.to_vec();
        crate::error::slice_copy(
            short_chain_bytes.as_mut(),
            mini1_ent_off.saturating_add(120)..mini1_ent_off.saturating_add(128),
            &2000u64.to_le_bytes(),
        );
        let reader_short_chain = CfbReader::new(&short_chain_bytes)?;
        crate::check!(reader_short_chain.read_stream("Mini1").is_err());

        // Test FAT chain index pointing beyond file boundary
        let mut oob_chain_bytes = build_minimal_cfb();
        let fat_off = 512;
        crate::error::slice_copy(
            oob_chain_bytes.as_mut(),
            fat_off + 8..fat_off + 12,
            &9999u32.to_le_bytes(),
        );
        let reader_oob = CfbReader::new(&oob_chain_bytes)?;
        crate::check!(reader_oob.read_stream("TestStream").is_err());

        // Test read_sector_chain_bytes when idx >= fat.len()
        let short_fat_data = vec![0u8; 512 * 5];
        let short_fat = vec![SectorId::new(2)];
        let chain_res =
            CfbReader::read_sector_chain_bytes(&short_fat_data, &short_fat, SectorId::new(0), 9);
        crate::check_eq!(chain_res.map(|v| v.len()), Ok(1024));

        // Test read_stream with empty minifat (breaks on idx >= minifat.len())
        let mut no_minifat_bin = bin.to_vec();
        crate::error::slice_copy(no_minifat_bin.as_mut(), 64..68, &0u32.to_le_bytes());
        let reader_no_minifat = CfbReader::new(&no_minifat_bin)?;
        crate::check_eq!(
            reader_no_minifat.read_stream("Mini1")?,
            b"Mini-stream content 1"
        );

        // Test MiniFAT sector pointing beyond mini-stream boundary
        let mut oob_minifat_bin = bin.to_vec();
        crate::error::slice_copy(
            oob_minifat_bin.as_mut(),
            minifat_off..minifat_off.saturating_add(4),
            &9999u32.to_le_bytes(),
        );
        let reader_oob_minifat = CfbReader::new(&oob_minifat_bin)?;
        crate::check!(reader_oob_minifat.read_stream("Mini1").is_err());
        Ok(())
    }

    /// Tests handling of non-regular sectors for mini-stream and `MiniFAT` roots.
    #[test]
    fn test_cfb_reader_non_regular_sectors() -> Result<()> {
        let mut bytes = build_minimal_cfb();

        // 1. Root entry has stream_size > 0 but start_sector is END_OF_CHAIN (not regular)
        crate::error::slice_copy(
            bytes.as_mut(),
            1024 + 120..1024 + 128,
            &100u64.to_le_bytes(),
        );

        // 2. Header has num_minifat_sectors > 0 but first_minifat_sector is END_OF_CHAIN (not regular)
        let mut header = CfbHeader::parse(&bytes)?;
        header.set_num_minifat_sectors(1);
        header.set_first_minifat_sector(SectorId::END_OF_CHAIN);
        crate::error::slice_copy(bytes.as_mut(), 0..512, &header.to_bytes());

        let reader = CfbReader::new(&bytes)?;
        crate::check!(reader.find_entry("TestStream").is_ok());
        Ok(())
    }

    /// Tests directory entry parse error and cycle error branches.
    #[test]
    fn test_cfb_reader_error_branches() -> Result<()> {
        // 1. Invalid directory entry name length (> 64 bytes)
        let mut invalid_dir_cfb = build_minimal_cfb();
        crate::error::slice_copy(
            invalid_dir_cfb.as_mut(),
            1024 + 128 + 64..1024 + 128 + 66,
            &100u16.to_le_bytes(),
        );
        crate::check!(CfbReader::new(&invalid_dir_cfb).is_err());

        // 2. Mini-stream and MiniFAT sector chain cycles
        let mut writer = crate::cfb::writer::CfbWriter::new(CfbVersion::V3);
        crate::check!(writer.add_stream("Mini1", b"Mini-stream content 1").is_ok());
        let bin = writer.build();
        let parsed_header = CfbHeader::parse(&bin)?;
        let fat_sec = parsed_header.difat_table()[0];
        let fat_off = usize::try_from(fat_sec.file_offset(parsed_header.sector_shift())?)
            .unwrap_or(usize::MAX);

        // Root entry mini-stream FAT cycle
        let mut root_cycle_cfb = bin.clone();
        let dir_sec = parsed_header.first_dir_sector();
        let dir_off = usize::try_from(dir_sec.file_offset(parsed_header.sector_shift())?)
            .unwrap_or(usize::MAX);
        let root_start = u32::from_le_bytes([
            root_cycle_cfb
                .get(dir_off + 116)
                .copied()
                .unwrap_or_default(),
            root_cycle_cfb
                .get(dir_off + 117)
                .copied()
                .unwrap_or_default(),
            root_cycle_cfb
                .get(dir_off + 118)
                .copied()
                .unwrap_or_default(),
            root_cycle_cfb
                .get(dir_off + 119)
                .copied()
                .unwrap_or_default(),
        ]);
        let root_fat_entry = fat_off + (root_start as usize) * 4;
        crate::error::slice_copy(
            root_cycle_cfb.as_mut(),
            root_fat_entry..root_fat_entry + 4,
            &root_start.to_le_bytes(),
        );
        crate::check!(CfbReader::new(&root_cycle_cfb).is_err());

        // MiniFAT sector chain FAT cycle
        let mut minifat_cycle_cfb = bin;
        let minifat_sec = parsed_header.first_minifat_sector().as_u32();
        let minifat_fat_entry = fat_off + (minifat_sec as usize) * 4;
        crate::error::slice_copy(
            minifat_cycle_cfb.as_mut(),
            minifat_fat_entry..minifat_fat_entry + 4,
            &minifat_sec.to_le_bytes(),
        );
        crate::check!(CfbReader::new(&minifat_cycle_cfb).is_err());
        Ok(())
    }

    /// Verifies `extract_sub_storage` child stream copying, corrupt stream propagation, and duplicate sibling detection.
    #[test]
    fn test_extract_sub_storage() -> Result<()> {
        use crate::cfb::directory::{DirectoryEntry, ObjectType};
        use crate::cfb::reader::CfbReader;
        use crate::cfb::StreamId;

        let mut reader = CfbReader::default();

        let mut root = DirectoryEntry::new("Root Entry", ObjectType::Root);
        root.set_child(StreamId::new(1));

        let mut sub_storage = DirectoryEntry::new("SubStorage", ObjectType::Storage);
        sub_storage.set_child(StreamId::new(2));

        let mut stream = DirectoryEntry::new("MyStream", ObjectType::Stream);
        stream.set_stream_size(0);
        stream.set_right_sibling(StreamId::new(3));

        let mut nested_storage = DirectoryEntry::new("NestedStorage", ObjectType::Storage);
        nested_storage.set_child(StreamId::NO_STREAM);

        reader.directory_entries = vec![root, sub_storage, stream, nested_storage];

        let bytes = reader.extract_sub_storage("SubStorage")?;

        let sub_reader = CfbReader::new(&bytes)?;
        crate::check!(sub_reader.entries().iter().any(|e| e.name() == "MyStream"));

        // Corrupt child stream size (> mini_stream.len()) exercises read_stream_from_entry `?` Err branch
        crate::error::slice_get_mut(&mut reader.directory_entries, 2)?.set_stream_size(64);
        crate::error::slice_get_mut(&mut reader.directory_entries, 2)?
            .set_start_sector(SectorId::new(0));
        crate::check!(matches!(
            reader.extract_sub_storage("SubStorage"),
            Err(MsiError::CfbCorrupted { .. })
        ));

        // Duplicate child sibling stream name exercises writer.add_stream `?` Err branch
        crate::error::slice_get_mut(&mut reader.directory_entries, 2)?.set_stream_size(0);
        let mut dup_stream = DirectoryEntry::new("mystream", ObjectType::Stream);
        dup_stream.set_stream_size(0);
        crate::error::slice_set(reader.directory_entries.as_mut(), 3, dup_stream);
        crate::check!(matches!(
            reader.extract_sub_storage("SubStorage"),
            Err(MsiError::DuplicateDirectoryEntry { .. })
        ));
        Ok(())
    }
}

#[cfg(test)]
mod extra_coverage_tests {
    use super::*;

    /// Verifies `extract_sub_storage` returns `StreamNotFound` on missing names and `InvalidArgument` on streams.
    #[test]
    fn test_coverage_extract_missing() -> Result<()> {
        let mut writer = crate::cfb::writer::CfbWriter::new(CfbVersion::V3);
        crate::check!(writer.add_stream("A", b"1").is_ok());
        let buf = writer.build();
        let reader = CfbReader::new(&buf)?;
        crate::check!(matches!(
            reader.extract_sub_storage("Missing"),
            Err(MsiError::StreamNotFound { .. })
        ));
        crate::check!(matches!(
            reader.extract_sub_storage("A"),
            Err(MsiError::InvalidArgument { .. })
        ));
        Ok(())
    }

    /// Verifies `CfbReader::new` rejects headers whose `first_difat_sector` starts past EOF.
    #[test]
    fn test_cfb_corrupted_difat_bounds() {
        let mut buf = vec![0u8; 512];
        crate::error::slice_copy(
            buf.as_mut(),
            0..8,
            &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1],
        );
        crate::error::slice_set(buf.as_mut(), 24, 0x3E);
        crate::error::slice_set(buf.as_mut(), 25, 0);
        crate::error::slice_set(buf.as_mut(), 26, 3);
        crate::error::slice_set(buf.as_mut(), 27, 0);
        crate::error::slice_set(buf.as_mut(), 28, 0xFE);
        crate::error::slice_set(buf.as_mut(), 29, 0xFF);
        crate::error::slice_set(buf.as_mut(), 30, 9);
        crate::error::slice_set(buf.as_mut(), 32, 6);
        crate::error::slice_set(buf.as_mut(), 56, 0x00);
        crate::error::slice_set(buf.as_mut(), 57, 0x10);
        crate::error::slice_set(buf.as_mut(), 44, 109);
        crate::error::slice_set(buf.as_mut(), 68, 0xE8);
        crate::error::slice_set(buf.as_mut(), 69, 0x03);
        crate::error::slice_set(buf.as_mut(), 72, 1);

        let res = CfbReader::new(&buf);
        assert!(matches!(res, Err(MsiError::CfbCorrupted { .. })));
    }

    /// Verifies `CfbReader::new` pads short `FAT` sectors cleanly before rejecting missing directory sectors.
    #[test]
    fn test_cfb_corrupted_fat_sector_short() {
        let mut buf = vec![0u8; 512];
        crate::error::slice_copy(
            buf.as_mut(),
            0..8,
            &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1],
        );
        crate::error::slice_set(buf.as_mut(), 24, 0x3E);
        crate::error::slice_set(buf.as_mut(), 25, 0);
        crate::error::slice_set(buf.as_mut(), 26, 3);
        crate::error::slice_set(buf.as_mut(), 27, 0);
        crate::error::slice_set(buf.as_mut(), 28, 0xFE);
        crate::error::slice_set(buf.as_mut(), 29, 0xFF);
        crate::error::slice_set(buf.as_mut(), 30, 9);
        crate::error::slice_set(buf.as_mut(), 32, 6);
        crate::error::slice_set(buf.as_mut(), 56, 0x00);
        crate::error::slice_set(buf.as_mut(), 57, 0x10);
        crate::error::slice_set(buf.as_mut(), 44, 1);
        crate::error::slice_set(buf.as_mut(), 76, 0);
        buf.extend_from_slice(&[0u8; 10]);

        let res = CfbReader::new(&buf);
        assert!(matches!(res, Err(MsiError::SectorChainCycle { sector: 0 })));
    }

    /// Verifies `CfbReader::new`, `find_in_tree`, and `extract_sub_storage` reject directory cycles without hanging.
    #[test]
    fn test_cfb_directory_cycles_rejected() -> Result<()> {
        use crate::cfb::writer::CfbWriter;

        let mut writer = CfbWriter::new(CfbVersion::V3);
        writer.add_stream("AA", b"1")?;
        writer.add_stream("ZZ", b"2")?;
        let mut cfb_bytes = writer.build();

        // Corrupt entry 1 (left_sibling -> 2) and entry 2 (right_sibling -> 1) in directory sector
        let header = CfbHeader::parse(&cfb_bytes)?;
        let dir_offset = ((header.first_dir_sector().as_u32() as usize).saturating_add(1))
            << header.sector_shift();
        let entry1_left = dir_offset.saturating_add(128).saturating_add(68);
        let entry2_right = dir_offset.saturating_add(256).saturating_add(72);
        crate::error::slice_copy(
            cfb_bytes.as_mut(),
            entry1_left..entry1_left + 4,
            &2_u32.to_le_bytes(),
        );
        crate::error::slice_copy(
            cfb_bytes.as_mut(),
            entry2_right..entry2_right + 4,
            &1_u32.to_le_bytes(),
        );
        crate::check!(matches!(
            CfbReader::new(&cfb_bytes),
            Err(MsiError::CfbCorrupted { .. })
        ));

        // Also cover out-of-bounds sibling link in validate_directory_tree (Some vs None branch)
        let mut writer2 = CfbWriter::new(CfbVersion::V3);
        writer2.add_stream("AA", b"1")?;
        let mut oob_bytes = writer2.build();
        let hdr2 = CfbHeader::parse(&oob_bytes)?;
        let dir_off2 =
            ((hdr2.first_dir_sector().as_u32() as usize).saturating_add(1)) << hdr2.sector_shift();
        let e1_left = dir_off2.saturating_add(128).saturating_add(68);
        crate::error::slice_copy(
            oob_bytes.as_mut(),
            e1_left..e1_left + 4,
            &99_u32.to_le_bytes(),
        );
        let oob_reader = CfbReader::new(&oob_bytes)?;
        crate::check!(oob_reader.find_entry("A").is_err());

        // Direct find_in_tree cycle check (sibling cycle, right-child cycle, root self-loop)
        let mut root = DirectoryEntry::new("Root Entry", ObjectType::Root);
        root.set_child(StreamId::new(1));
        let mut node_a = DirectoryEntry::new("AA", ObjectType::Stream);
        node_a.set_right_sibling(StreamId::new(2));
        let mut node_b = DirectoryEntry::new("ZZ", ObjectType::Stream);
        node_b.set_left_sibling(StreamId::new(1));
        let direct_reader = CfbReader {
            directory_entries: vec![root.clone(), node_a, node_b],
            ..CfbReader::default()
        };
        crate::check!(matches!(
            direct_reader.find_entry("MM"),
            Err(MsiError::CfbCorrupted { .. })
        ));

        let mut right_self = DirectoryEntry::new("AA", ObjectType::Stream);
        right_self.set_right_sibling(StreamId::new(1));
        let right_cycle_reader = CfbReader {
            directory_entries: vec![root.clone(), right_self],
            ..CfbReader::default()
        };
        crate::check!(matches!(
            right_cycle_reader.find_entry("ZZ"),
            Err(MsiError::CfbCorrupted { .. })
        ));

        let mut root_loop_node = DirectoryEntry::new("ZZ", ObjectType::Stream);
        root_loop_node.set_left_sibling(StreamId::new(1));
        let root_self_reader = CfbReader {
            directory_entries: vec![root, root_loop_node],
            ..CfbReader::default()
        };
        crate::check!(matches!(
            root_self_reader.find_entry("AA"),
            Err(MsiError::CfbCorrupted { .. })
        ));

        // Direct extract_sub_storage self-loop check
        let mut root2 = DirectoryEntry::new("Root Entry", ObjectType::Root);
        root2.set_child(StreamId::new(1));
        let mut storage = DirectoryEntry::new("Sub", ObjectType::Storage);
        storage.set_child(StreamId::new(2));
        let mut loop_stream = DirectoryEntry::new("X", ObjectType::Stream);
        loop_stream.set_left_sibling(StreamId::new(2));
        let sub_reader = CfbReader {
            directory_entries: vec![root2, storage, loop_stream],
            ..CfbReader::default()
        };
        crate::check!(matches!(
            sub_reader.extract_sub_storage("Sub"),
            Err(MsiError::CfbCorrupted { .. })
        ));
        Ok(())
    }
}
