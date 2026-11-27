//! Compound File Binary Format Writer and Compactor (`[MS-CFB]` Sections 2.3 - 2.6).
//!
//! Serializes streams and nested hierarchical storages into compact, spec-compliant
//! Version 3 (512-byte sectors) and Version 4 (4,096-byte sectors) Compound File Binary
//! containers with balanced Red-Black directory sibling trees, Mini-Stream packing,
//! and chained DIFAT overflow sectors.

use crate::cfb::directory::{
    compare_cfb_names, ColorFlag, DirectoryEntry, ObjectType, StorageClsid, StreamId,
    DIRECTORY_ENTRY_SIZE,
};
use crate::cfb::header::{
    CfbHeader, CfbVersion, CFB_HEADER_DIFAT_ENTRIES, CFB_MINI_SECTOR_SHIFT_STANDARD,
    CFB_MINI_STREAM_CUTOFF_STANDARD,
};
use crate::cfb::sector::{MiniSectorId, SectorId};
use crate::error::{MsiError, Result};
use std::cmp::Ordering;

/// In-memory stream item staged for packaging into a CFB container.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StagedStream {
    /// Directory entry name of the stream (up to 31 UTF-16 code units).
    name: String,
    /// Raw byte payload of the stream.
    data: Vec<u8>,
}

/// Checks that `candidate` does not collide with any existing sibling stream or sub-storage name.
///
/// # Arguments
///
/// * `streams` - Existing sibling streams in the parent storage.
/// * `storages` - Existing sibling sub-storages in the parent storage.
/// * `candidate` - Candidate entry name compared under `[MS-CFB]` 2.6.4 rules.
///
/// # Errors
///
/// Returns [`MsiError::DuplicateDirectoryEntry`] if a case-insensitive CFB name match exists.
fn ensure_unique_sibling_name(
    streams: &[StagedStream],
    storages: &[CfbStorage],
    candidate: &str,
) -> Result<()> {
    for stream in streams {
        if compare_cfb_names(&stream.name, candidate) == Ordering::Equal {
            return Err(MsiError::DuplicateDirectoryEntry {
                name: candidate.to_string(),
            });
        }
    }
    for storage in storages {
        if compare_cfb_names(&storage.name, candidate) == Ordering::Equal {
            return Err(MsiError::DuplicateDirectoryEntry {
                name: candidate.to_string(),
            });
        }
    }
    Ok(())
}

/// Hierarchical sub-storage (`ObjectType::Storage`) staged for packaging into a [`CfbWriter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfbStorage {
    /// Directory entry name of this storage.
    name: String,
    /// Storage class identifier (`CLSID`) recorded in bytes `0x50..0x60` of the directory entry.
    clsid: StorageClsid,
    /// Direct child streams under this storage.
    streams: Vec<StagedStream>,
    /// Direct nested child sub-storages under this storage.
    storages: Vec<Self>,
}

impl CfbStorage {
    /// Creates an empty [`CfbStorage`] with [`StorageClsid::Empty`].
    ///
    /// # Arguments
    ///
    /// * `name` - Storage directory entry name (maximum 31 UTF-16 code units).
    ///
    /// # Returns
    ///
    /// A newly initialized [`CfbStorage`].
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            clsid: StorageClsid::Empty,
            streams: Vec::new(),
            storages: Vec::new(),
        }
    }

    /// Configures the [`StorageClsid`] of this storage using a builder pattern.
    ///
    /// # Arguments
    ///
    /// * `clsid` - [`StorageClsid`] to assign to this storage entry.
    ///
    /// # Returns
    ///
    /// Updated [`CfbStorage`] carrying `clsid`.
    #[must_use]
    pub const fn with_clsid(mut self, clsid: StorageClsid) -> Self {
        self.clsid = clsid;
        self
    }

    /// Updates the [`StorageClsid`] of this storage in place.
    ///
    /// # Arguments
    ///
    /// * `clsid` - [`StorageClsid`] to assign to this storage entry.
    pub const fn set_clsid(&mut self, clsid: StorageClsid) {
        self.clsid = clsid;
    }

    /// Returns the directory entry name of this storage.
    ///
    /// # Returns
    ///
    /// Borrowed storage name slice.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the configured [`StorageClsid`] of this storage.
    ///
    /// # Returns
    ///
    /// Configured [`StorageClsid`].
    #[must_use]
    pub const fn clsid(&self) -> StorageClsid {
        self.clsid
    }

    /// Stages a direct child stream inside this storage.
    ///
    /// # Arguments
    ///
    /// * `name` - Child stream name.
    /// * `data` - Child stream byte payload.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DuplicateDirectoryEntry`] if a sibling stream or storage already uses `name`.
    pub fn add_stream(&mut self, name: &str, data: &[u8]) -> Result<()> {
        ensure_unique_sibling_name(&self.streams, &self.storages, name)?;
        self.streams.push(StagedStream {
            name: name.to_string(),
            data: data.to_vec(),
        });
        Ok(())
    }

    /// Stages a nested child [`CfbStorage`] inside this storage.
    ///
    /// # Arguments
    ///
    /// * `storage` - Nested [`CfbStorage`] to attach under this storage.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DuplicateDirectoryEntry`] if a sibling stream or storage already uses `storage.name()`.
    pub fn add_storage(&mut self, storage: Self) -> Result<()> {
        ensure_unique_sibling_name(&self.streams, &self.storages, &storage.name)?;
        self.storages.push(storage);
        Ok(())
    }
}

/// Mutable layout state accumulated while staging CFB directory trees and stream payloads.
struct LayoutContext {
    /// Flattened CFB directory table (`entry 0` is `"Root Entry"`).
    directory_entries: Vec<DirectoryEntry>,
    /// Concatenated 64-byte-aligned mini-stream payload bytes (`< 4096`-byte streams).
    mini_stream_bytes: Vec<u8>,
    /// `MiniFAT` allocation chain entries corresponding to 64-byte mini-sectors.
    minifat_entries: Vec<MiniSectorId>,
    /// Regular streams (`>= 4096` bytes) paired with their `directory_entries` index.
    regular_streams: Vec<(usize, Vec<u8>)>,
}

impl LayoutContext {
    /// Creates a new [`LayoutContext`] seeded with `"Root Entry"` at index `0`.
    ///
    /// # Arguments
    ///
    /// * `root_clsid` - [`StorageClsid`] assigned to `"Root Entry"`.
    ///
    /// # Returns
    ///
    /// Initialized [`LayoutContext`].
    fn new(root_clsid: StorageClsid) -> Self {
        let mut root_entry = DirectoryEntry::new("Root Entry", ObjectType::Root);
        root_entry.set_storage_clsid(root_clsid);
        Self {
            directory_entries: vec![root_entry],
            mini_stream_bytes: Vec::new(),
            minifat_entries: Vec::new(),
            regular_streams: Vec::new(),
        }
    }

    /// Stages a single stream into `directory_entries` and returns its [`StreamId`].
    ///
    /// # Arguments
    ///
    /// * `stream` - [`StagedStream`] to allocate in either the Mini-Stream or regular sectors.
    ///
    /// # Returns
    ///
    /// Assigned [`StreamId`] in `self.directory_entries`.
    fn stage_stream(&mut self, stream: &StagedStream) -> StreamId {
        let mini_sector_size = 1usize << CFB_MINI_SECTOR_SHIFT_STANDARD;
        let mut entry = DirectoryEntry::new(&stream.name, ObjectType::Stream);
        let size = stream.data.len();
        entry.set_stream_size(size as u64);

        if size > 0 && size < CFB_MINI_STREAM_CUTOFF_STANDARD as usize {
            let start_mini_sector =
                u32::try_from(self.mini_stream_bytes.len() / mini_sector_size).unwrap_or(0);
            entry.set_start_sector(SectorId::new(start_mini_sector));

            let num_mini_sectors = size.div_ceil(mini_sector_size);
            for i in 0..num_mini_sectors {
                let offset_u32 = u32::try_from(i).unwrap_or(0);
                let next_sec = if i.saturating_add(1) == num_mini_sectors {
                    MiniSectorId::END_OF_CHAIN
                } else {
                    MiniSectorId::new(
                        start_mini_sector
                            .saturating_add(offset_u32)
                            .saturating_add(1),
                    )
                };
                self.minifat_entries.push(next_sec);
            }

            self.mini_stream_bytes.extend_from_slice(&stream.data);
            let rem = self.mini_stream_bytes.len() % mini_sector_size;
            if rem != 0 {
                self.mini_stream_bytes.resize(
                    self.mini_stream_bytes
                        .len()
                        .saturating_add(mini_sector_size.saturating_sub(rem)),
                    0,
                );
            }
        } else if size >= CFB_MINI_STREAM_CUTOFF_STANDARD as usize {
            let entry_idx = self.directory_entries.len();
            self.regular_streams.push((entry_idx, stream.data.clone()));
        } else {
            entry.set_start_sector(SectorId::END_OF_CHAIN);
        }

        let id = StreamId::new(u32::try_from(self.directory_entries.len()).unwrap_or(0));
        self.directory_entries.push(entry);
        id
    }

    /// Recursively stages all child streams and sub-storages of a parent storage and builds its Red-Black sibling tree.
    ///
    /// # Arguments
    ///
    /// * `streams` - Direct child streams of the storage.
    /// * `storages` - Direct child sub-storages of the storage.
    ///
    /// # Returns
    ///
    /// Root [`StreamId`] of the balanced Red-Black sibling tree, or [`StreamId::NO_STREAM`] if empty.
    fn stage_children(&mut self, streams: &[StagedStream], storages: &[CfbStorage]) -> StreamId {
        let mut child_ids = Vec::with_capacity(streams.len().saturating_add(storages.len()));

        for stream in streams {
            child_ids.push(self.stage_stream(stream));
        }

        for storage in storages {
            let mut storage_entry = DirectoryEntry::new(&storage.name, ObjectType::Storage);
            storage_entry.set_storage_clsid(storage.clsid);
            storage_entry.set_start_sector(SectorId::new(0));
            storage_entry.set_stream_size(0);
            let storage_idx = self.directory_entries.len();
            let storage_id = StreamId::new(u32::try_from(storage_idx).unwrap_or(0));
            self.directory_entries.push(storage_entry);

            let nested_root = self.stage_children(&storage.streams, &storage.storages);
            {
                let idx_v = storage_idx;
                let arg_v = nested_root;
                crate::error::slice_with_mut(self.directory_entries.as_mut(), idx_v, |e| {
                    e.set_child(arg_v);
                });
            }
            child_ids.push(storage_id);
        }

        if child_ids.is_empty() {
            return StreamId::NO_STREAM;
        }

        let mut parents = vec![StreamId::NO_STREAM; self.directory_entries.len()];
        let mut sibling_root = StreamId::NO_STREAM;
        for child_id in child_ids {
            sibling_root = CfbWriter::rb_insert(
                sibling_root,
                child_id,
                &mut self.directory_entries,
                &mut parents,
            );
        }
        sibling_root
    }
}

/// Allocates contiguous regular sectors for `payload` and appends sector links to `fat`.
///
/// # Arguments
///
/// * `payload` - Raw byte slice to partition into `sector_size` blocks.
/// * `sector_size` - Byte length of each regular sector (`512` for V3, `4096` for V4).
/// * `fat` - Mutable FAT sector link vector.
/// * `blocks` - Mutable list of sector-sized data blocks.
///
/// # Returns
///
/// Starting [`SectorId`] of the allocated chain, or [`SectorId::END_OF_CHAIN`] when `payload` is empty.
fn allocate_sector_chain(
    payload: &[u8],
    sector_size: usize,
    fat: &mut Vec<SectorId>,
    blocks: &mut Vec<Vec<u8>>,
) -> SectorId {
    if payload.is_empty() {
        return SectorId::END_OF_CHAIN;
    }
    let num_sec = payload.len().div_ceil(sector_size);
    let start_sec = SectorId::new(u32::try_from(blocks.len()).unwrap_or(0));

    for i in 0..num_sec {
        let curr_sec = start_sec
            .as_u32()
            .saturating_add(u32::try_from(i).unwrap_or(0));
        let next_sec = if i.saturating_add(1) == num_sec {
            SectorId::END_OF_CHAIN
        } else {
            SectorId::new(curr_sec.saturating_add(1))
        };
        fat.push(next_sec);

        let offset = i.saturating_mul(sector_size);
        let end = offset.saturating_add(sector_size).min(payload.len());
        let mut block = vec![0u8; sector_size];
        crate::error::slice_copy(
            block.as_mut(),
            0..end.saturating_sub(offset),
            payload.get(offset..end).unwrap_or_default(),
        );
        blocks.push(block);
    }

    start_sec
}

/// Computed FAT and DIFAT sector allocation metadata and serialized sector blocks.
struct FatDifatLayout {
    /// Ordered list of all allocated FAT [`SectorId`] indices.
    all_fat_sectors: Vec<SectorId>,
    /// Starting [`SectorId`] of the external DIFAT chain (if `difat_blocks` is non-empty).
    start_difat_sector: SectorId,
    /// Serialized FAT sector byte blocks.
    fat_blocks: Vec<Vec<u8>>,
    /// Serialized DIFAT overflow sector byte blocks.
    difat_blocks: Vec<Vec<u8>>,
}

/// Computes fixed-point FAT/DIFAT sector counts and serializes FAT and DIFAT sector blocks.
///
/// # Arguments
///
/// * `data_sector_count` - Number of regular data, directory, and `MiniFAT` sectors already allocated.
/// * `sector_size` - Byte length of each regular sector (`512` or `4096`).
/// * `fat_table` - Mutable FAT table receiving self-describing `FAT`, `DIFAT`, and `FREE` entries.
///
/// # Returns
///
/// Populated [`FatDifatLayout`].
fn build_fat_and_difat_blocks(
    data_sector_count: usize,
    sector_size: usize,
    fat_table: &mut Vec<SectorId>,
) -> FatDifatLayout {
    let entries_per_fat_sector = sector_size / 4;
    let entries_per_difat_sector = sector_size.saturating_sub(4) / 4;
    let mut num_fat_sectors = 0usize;
    let mut num_difat_sectors = 0usize;

    loop {
        let total_sectors_needed = data_sector_count
            .saturating_add(num_fat_sectors)
            .saturating_add(num_difat_sectors);
        let needed_fat_sectors = total_sectors_needed.div_ceil(entries_per_fat_sector);
        let needed_difat_sectors = if needed_fat_sectors > CFB_HEADER_DIFAT_ENTRIES {
            needed_fat_sectors
                .saturating_sub(CFB_HEADER_DIFAT_ENTRIES)
                .div_ceil(entries_per_difat_sector)
        } else {
            0
        };

        if needed_fat_sectors == num_fat_sectors {
            break;
        }
        num_fat_sectors = needed_fat_sectors;
        num_difat_sectors = needed_difat_sectors;
    }

    let start_fat_sector = SectorId::new(u32::try_from(data_sector_count).unwrap_or(0));
    fat_table.resize(
        fat_table.len().saturating_add(num_fat_sectors),
        SectorId::FAT,
    );

    let start_difat_sector = SectorId::new(
        u32::try_from(data_sector_count.saturating_add(num_fat_sectors)).unwrap_or(0),
    );
    fat_table.resize(
        fat_table.len().saturating_add(num_difat_sectors),
        SectorId::DIFAT,
    );
    fat_table.resize(
        num_fat_sectors.saturating_mul(entries_per_fat_sector),
        SectorId::FREE,
    );

    let mut fat_blocks = Vec::with_capacity(num_fat_sectors);
    for i in 0..num_fat_sectors {
        let mut block = vec![0u8; sector_size];
        for j in 0..entries_per_fat_sector {
            let val = fat_table
                .get(i.saturating_mul(entries_per_fat_sector).saturating_add(j))
                .copied()
                .unwrap_or(SectorId::END_OF_CHAIN)
                .as_u32();
            crate::error::slice_copy(
                block.as_mut(),
                j.saturating_mul(4)..j.saturating_mul(4).saturating_add(4),
                &val.to_le_bytes(),
            );
        }
        fat_blocks.push(block);
    }

    let all_fat_sectors: Vec<SectorId> = (0..num_fat_sectors)
        .map(|i| {
            SectorId::new(
                start_fat_sector
                    .as_u32()
                    .saturating_add(u32::try_from(i).unwrap_or(0)),
            )
        })
        .collect();

    let difat_blocks = build_difat_sector_blocks(
        num_difat_sectors,
        sector_size,
        entries_per_difat_sector,
        start_difat_sector,
        &all_fat_sectors,
    );

    FatDifatLayout {
        all_fat_sectors,
        start_difat_sector,
        fat_blocks,
        difat_blocks,
    }
}

/// Serializes chained overflow `DIFAT` sectors beyond the first 109 `FAT` sector slots.
///
/// # Arguments
///
/// * `num_difat_sectors` - Number of overflow `DIFAT` sectors to emit.
/// * `sector_size` - Active CFB sector byte width.
/// * `entries_per_difat_sector` - Usable `FAT` pointer slots per `DIFAT` sector.
/// * `start_difat_sector` - First allocated `DIFAT` [`SectorId`].
/// * `all_fat_sectors` - Complete list of allocated `FAT` sector identifiers.
///
/// # Returns
///
/// Vector of serialized `DIFAT` sector byte blocks.
fn build_difat_sector_blocks(
    num_difat_sectors: usize,
    sector_size: usize,
    entries_per_difat_sector: usize,
    start_difat_sector: SectorId,
    all_fat_sectors: &[SectorId],
) -> Vec<Vec<u8>> {
    let mut difat_blocks = Vec::with_capacity(num_difat_sectors);
    let mut overflow_idx = CFB_HEADER_DIFAT_ENTRIES;
    for d in 0..num_difat_sectors {
        let mut block = vec![0u8; sector_size];
        for slot in 0..entries_per_difat_sector {
            let val = if overflow_idx < all_fat_sectors.len() {
                let sec = all_fat_sectors
                    .get(overflow_idx)
                    .copied()
                    .unwrap_or(SectorId::END_OF_CHAIN)
                    .as_u32();
                overflow_idx = overflow_idx.saturating_add(1);
                sec
            } else {
                SectorId::FREE.as_u32()
            };
            crate::error::slice_copy(
                block.as_mut(),
                slot.saturating_mul(4)..slot.saturating_mul(4).saturating_add(4),
                &val.to_le_bytes(),
            );
        }

        let next_difat = if d.saturating_add(1) == num_difat_sectors {
            SectorId::END_OF_CHAIN
        } else {
            SectorId::new(
                start_difat_sector
                    .as_u32()
                    .saturating_add(u32::try_from(d).unwrap_or(0))
                    .saturating_add(1),
            )
        };
        let last_offset = sector_size.saturating_sub(4);
        crate::error::slice_copy(
            block.as_mut(),
            last_offset..last_offset.saturating_add(4),
            &next_difat.as_u32().to_le_bytes(),
        );
        difat_blocks.push(block);
    }
    difat_blocks
}

/// Compound File Binary Format (`CFB`) container builder and compactor.
#[derive(Debug, Clone)]
pub struct CfbWriter {
    /// Target CFB major version (`V3` 512-byte sectors or `V4` 4096-byte sectors).
    version: CfbVersion,
    /// Root-level streams staged for packaging.
    streams: Vec<StagedStream>,
    /// Root-level hierarchical sub-storages staged for packaging.
    storages: Vec<CfbStorage>,
    /// Root storage class identifier (`CLSID`).
    root_clsid: StorageClsid,
}

impl CfbWriter {
    /// Creates a new [`CfbWriter`] with the specified format version and default [`StorageClsid::MsiPackage`].
    ///
    /// # Arguments
    ///
    /// * `version` - Target [`CfbVersion`] (typically [`CfbVersion::V3`] for standard `.msi` packages).
    ///
    /// # Returns
    ///
    /// An empty [`CfbWriter`] instance.
    #[must_use]
    pub const fn new(version: CfbVersion) -> Self {
        Self {
            version,
            streams: Vec::new(),
            storages: Vec::new(),
            root_clsid: StorageClsid::MsiPackage,
        }
    }

    /// Sets the root storage `CLSID` via builder pattern.
    ///
    /// # Arguments
    ///
    /// * `clsid` - [`StorageClsid`] to record on Directory Entry 0 (`"Root Entry"`).
    ///
    /// # Returns
    ///
    /// Updated [`CfbWriter`].
    #[must_use]
    pub const fn with_root_clsid(mut self, clsid: StorageClsid) -> Self {
        self.root_clsid = clsid;
        self
    }

    /// Sets the root storage `CLSID` in place.
    ///
    /// # Arguments
    ///
    /// * `clsid` - [`StorageClsid`] to record on Directory Entry 0 (`"Root Entry"`).
    pub const fn set_root_clsid(&mut self, clsid: StorageClsid) {
        self.root_clsid = clsid;
    }

    /// Returns the configured root storage `CLSID`.
    ///
    /// # Returns
    ///
    /// Configured [`StorageClsid`].
    #[must_use]
    pub const fn root_clsid(&self) -> StorageClsid {
        self.root_clsid
    }

    /// Stages a root-level stream in the CFB container.
    ///
    /// # Arguments
    ///
    /// * `name` - Stream directory entry name.
    /// * `data` - Stream payload bytes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DuplicateDirectoryEntry`] if a root stream or storage already uses `name`.
    pub fn add_stream(&mut self, name: &str, data: &[u8]) -> Result<()> {
        ensure_unique_sibling_name(&self.streams, &self.storages, name)?;
        self.streams.push(StagedStream {
            name: name.to_string(),
            data: data.to_vec(),
        });
        Ok(())
    }

    /// Stages a root-level sub-storage (`ObjectType::Storage`) in the CFB container.
    ///
    /// # Arguments
    ///
    /// * `storage` - [`CfbStorage`] hierarchy to embed under `"Root Entry"`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DuplicateDirectoryEntry`] if a root stream or storage already uses `storage.name()`.
    pub fn add_storage(&mut self, storage: CfbStorage) -> Result<()> {
        ensure_unique_sibling_name(&self.streams, &self.storages, &storage.name)?;
        self.storages.push(storage);
        Ok(())
    }

    /// Inserts `new_id` into a Red-Black sibling tree maintaining `[MS-CFB]` 2.6.3 invariants.
    ///
    /// # Arguments
    ///
    /// * `root` - Current root [`StreamId`] of the sibling Red-Black tree.
    /// * `new_id` - [`StreamId`] of the newly staged [`DirectoryEntry`].
    /// * `entries` - Mutable slice of all [`DirectoryEntry`] nodes.
    /// * `parents` - Mutable parent pointer map indexed by [`StreamId`].
    ///
    /// # Returns
    ///
    /// Updated root [`StreamId`] after Red-Black insertion and rebalancing.
    /// Reads the left sibling [`StreamId`] of node `id` in `entries`.
    ///
    /// # Arguments
    ///
    /// * `entries` - Directory entry table.
    /// * `id` - Target [`StreamId`].
    ///
    /// # Returns
    ///
    /// Left sibling [`StreamId`], or [`StreamId::NO_STREAM`] if out of bounds.
    fn entry_left(entries: &[DirectoryEntry], id: StreamId) -> StreamId {
        entries
            .get(id.as_u32() as usize)
            .map_or(StreamId::NO_STREAM, DirectoryEntry::left_sibling)
    }

    /// Reads the right sibling [`StreamId`] of node `id` in `entries`.
    ///
    /// # Arguments
    ///
    /// * `entries` - Directory entry table.
    /// * `id` - Target [`StreamId`].
    ///
    /// # Returns
    ///
    /// Right sibling [`StreamId`], or [`StreamId::NO_STREAM`] if out of bounds.
    fn entry_right(entries: &[DirectoryEntry], id: StreamId) -> StreamId {
        entries
            .get(id.as_u32() as usize)
            .map_or(StreamId::NO_STREAM, DirectoryEntry::right_sibling)
    }

    /// Reads the Red-Black [`ColorFlag`] of node `id` in `entries`.
    ///
    /// # Arguments
    ///
    /// * `entries` - Directory entry table.
    /// * `id` - Target [`StreamId`].
    ///
    /// # Returns
    ///
    /// Node [`ColorFlag`], or [`ColorFlag::Black`] if out of bounds.
    fn entry_color(entries: &[DirectoryEntry], id: StreamId) -> ColorFlag {
        entries
            .get(id.as_u32() as usize)
            .map_or(ColorFlag::Black, DirectoryEntry::color)
    }

    /// Updates the Red-Black [`ColorFlag`] of node `id` in `entries`.
    ///
    /// # Arguments
    ///
    /// * `entries` - Mutable directory entry table.
    /// * `id` - Target [`StreamId`].
    /// * `color` - New [`ColorFlag`] to assign.
    fn set_entry_color(entries: &mut [DirectoryEntry], id: StreamId, color: ColorFlag) {
        crate::error::slice_with_mut(entries, id.as_u32() as usize, |e| e.set_color(color));
    }

    /// Inserts `new_id` into the Red-Black sibling tree rooted at `root`.
    ///
    /// # Arguments
    ///
    /// * `root` - Current root [`StreamId`] of the sibling tree.
    /// * `new_id` - Newly allocated [`StreamId`] to insert.
    /// * `entries` - Mutable slice of all [`DirectoryEntry`] nodes.
    /// * `parents` - Mutable parent pointer map indexed by [`StreamId`].
    ///
    /// # Returns
    ///
    /// Updated root [`StreamId`] after Red-Black insertion and rebalancing.
    fn rb_insert(
        root: StreamId,
        new_id: StreamId,
        entries: &mut [DirectoryEntry],
        parents: &mut [StreamId],
    ) -> StreamId {
        if root.is_none() {
            Self::set_entry_color(entries, new_id, ColorFlag::Black);
            return new_id;
        }

        let mut curr = root;
        let new_name = entries
            .get(new_id.as_u32() as usize)
            .map_or("", DirectoryEntry::name)
            .to_string();

        loop {
            let curr_idx = curr.as_u32() as usize;
            let curr_name = entries.get(curr_idx).map_or("", DirectoryEntry::name);
            let order = compare_cfb_names(&new_name, curr_name);
            if order == Ordering::Less {
                let left = Self::entry_left(entries, curr);
                if left.is_none() {
                    crate::error::slice_with_mut(entries, curr_idx, |e| e.set_left_sibling(new_id));
                    crate::error::slice_set(parents, new_id.as_u32() as usize, curr);
                    break;
                }
                curr = left;
            } else {
                let right = Self::entry_right(entries, curr);
                if right.is_none() {
                    crate::error::slice_with_mut(entries, curr_idx, |e| {
                        e.set_right_sibling(new_id);
                    });
                    crate::error::slice_set(parents, new_id.as_u32() as usize, curr);
                    break;
                }
                curr = right;
            }
        }

        Self::set_entry_color(entries, new_id, ColorFlag::Red);
        Self::rb_fixup(root, new_id, entries, parents)
    }

    /// Restores Red-Black color and rotation invariants after inserting red node `node`.
    ///
    /// # Arguments
    ///
    /// * `current_root` - Current root [`StreamId`] of the sibling tree.
    /// * `node` - Newly inserted red [`StreamId`].
    /// * `entries` - Mutable slice of all [`DirectoryEntry`] nodes.
    /// * `parents` - Mutable parent pointer map indexed by [`StreamId`].
    ///
    /// # Returns
    ///
    /// Rebalanced root [`StreamId`] with black root color.
    fn rb_fixup(
        mut current_root: StreamId,
        mut node: StreamId,
        entries: &mut [DirectoryEntry],
        parents: &mut [StreamId],
    ) -> StreamId {
        while node != current_root
            && Self::entry_color(
                entries,
                parents
                    .get(node.as_u32() as usize)
                    .copied()
                    .unwrap_or(StreamId::NO_STREAM),
            ) == ColorFlag::Red
        {
            let p = parents
                .get(node.as_u32() as usize)
                .copied()
                .unwrap_or(StreamId::NO_STREAM);
            let gp = parents
                .get(p.as_u32() as usize)
                .copied()
                .unwrap_or(StreamId::NO_STREAM);

            if p == Self::entry_left(entries, gp) {
                let uncle = Self::entry_right(entries, gp);
                if uncle.is_valid() && Self::entry_color(entries, uncle) == ColorFlag::Red {
                    Self::set_entry_color(entries, p, ColorFlag::Black);
                    Self::set_entry_color(entries, uncle, ColorFlag::Black);
                    Self::set_entry_color(entries, gp, ColorFlag::Red);
                    node = gp;
                } else {
                    if node == Self::entry_right(entries, p) {
                        node = p;
                        current_root = Self::rotate_left(node, current_root, entries, parents);
                    }
                    let p2 = parents
                        .get(node.as_u32() as usize)
                        .copied()
                        .unwrap_or(StreamId::NO_STREAM);
                    let gp2 = parents
                        .get(p2.as_u32() as usize)
                        .copied()
                        .unwrap_or(StreamId::NO_STREAM);
                    Self::set_entry_color(entries, p2, ColorFlag::Black);
                    Self::set_entry_color(entries, gp2, ColorFlag::Red);
                    current_root = Self::rotate_right(gp2, current_root, entries, parents);
                }
            } else {
                let uncle = Self::entry_left(entries, gp);
                if uncle.is_valid() && Self::entry_color(entries, uncle) == ColorFlag::Red {
                    Self::set_entry_color(entries, p, ColorFlag::Black);
                    Self::set_entry_color(entries, uncle, ColorFlag::Black);
                    Self::set_entry_color(entries, gp, ColorFlag::Red);
                    node = gp;
                } else {
                    if node == Self::entry_left(entries, p) {
                        node = p;
                        current_root = Self::rotate_right(node, current_root, entries, parents);
                    }
                    let p2 = parents
                        .get(node.as_u32() as usize)
                        .copied()
                        .unwrap_or(StreamId::NO_STREAM);
                    let gp2 = parents
                        .get(p2.as_u32() as usize)
                        .copied()
                        .unwrap_or(StreamId::NO_STREAM);
                    Self::set_entry_color(entries, p2, ColorFlag::Black);
                    Self::set_entry_color(entries, gp2, ColorFlag::Red);
                    current_root = Self::rotate_left(gp2, current_root, entries, parents);
                }
            }
        }

        Self::set_entry_color(entries, current_root, ColorFlag::Black);
        current_root
    }

    /// Performs a left Red-Black tree rotation around pivot `x`.
    ///
    /// # Arguments
    ///
    /// * `x` - Pivot [`StreamId`] to rotate left around.
    /// * `root` - Current root [`StreamId`] of the Red-Black tree.
    /// * `entries` - Mutable slice of all [`DirectoryEntry`] nodes.
    /// * `parents` - Mutable parent pointer map indexed by [`StreamId`].
    ///
    /// # Returns
    ///
    /// Updated root [`StreamId`] after rotation.
    fn rotate_left(
        x: StreamId,
        root: StreamId,
        entries: &mut [DirectoryEntry],
        parents: &mut [StreamId],
    ) -> StreamId {
        let x_idx = x.as_u32() as usize;
        let y = Self::entry_right(entries, x);
        let y_idx = y.as_u32() as usize;

        let y_left = Self::entry_left(entries, y);
        crate::error::slice_with_mut(entries, x_idx, |e| e.set_right_sibling(y_left));
        if y_left.is_valid() {
            crate::error::slice_set(parents, y_left.as_u32() as usize, x);
        }

        let p = parents.get(x_idx).copied().unwrap_or(StreamId::NO_STREAM);
        crate::error::slice_set(parents, y_idx, p);

        let new_root = if p.is_none() {
            y
        } else {
            let p_idx = p.as_u32() as usize;
            if x == Self::entry_left(entries, p) {
                crate::error::slice_with_mut(entries, p_idx, |e| e.set_left_sibling(y));
            } else {
                crate::error::slice_with_mut(entries, p_idx, |e| e.set_right_sibling(y));
            }
            root
        };

        crate::error::slice_with_mut(entries, y_idx, |e| e.set_left_sibling(x));
        crate::error::slice_set(parents, x_idx, y);

        new_root
    }

    /// Performs a right Red-Black tree rotation around pivot `y`.
    ///
    /// # Arguments
    ///
    /// * `y` - Pivot [`StreamId`] to rotate right around.
    /// * `root` - Current root [`StreamId`] of the Red-Black tree.
    /// * `entries` - Mutable slice of all [`DirectoryEntry`] nodes.
    /// * `parents` - Mutable parent pointer map indexed by [`StreamId`].
    ///
    /// # Returns
    ///
    /// Updated root [`StreamId`] after rotation.
    fn rotate_right(
        y: StreamId,
        root: StreamId,
        entries: &mut [DirectoryEntry],
        parents: &mut [StreamId],
    ) -> StreamId {
        let y_idx = y.as_u32() as usize;
        let x = Self::entry_left(entries, y);
        let x_idx = x.as_u32() as usize;

        let x_right = Self::entry_right(entries, x);
        crate::error::slice_with_mut(entries, y_idx, |e| e.set_left_sibling(x_right));
        if x_right.is_valid() {
            crate::error::slice_set(parents, x_right.as_u32() as usize, y);
        }

        let p = parents.get(y_idx).copied().unwrap_or(StreamId::NO_STREAM);
        crate::error::slice_set(parents, x_idx, p);

        let new_root = if p.is_none() {
            x
        } else {
            let p_idx = p.as_u32() as usize;
            if y == Self::entry_left(entries, p) {
                crate::error::slice_with_mut(entries, p_idx, |e| e.set_left_sibling(x));
            } else {
                crate::error::slice_with_mut(entries, p_idx, |e| e.set_right_sibling(x));
            }
            root
        };

        crate::error::slice_with_mut(entries, x_idx, |e| e.set_right_sibling(y));
        crate::error::slice_set(parents, y_idx, x);

        new_root
    }

    /// Compiles, lays out, compacts, and serializes the complete CFB binary container.
    ///
    /// # Returns
    ///
    /// Serialized CFB binary image containing header, data sectors, directory stream, `MiniFAT`, FAT, and DIFAT.
    #[must_use]
    pub fn build(self) -> Vec<u8> {
        let sector_size = self.version.sector_size();
        let mut ctx = LayoutContext::new(self.root_clsid);
        let root_child = ctx.stage_children(&self.streams, &self.storages);
        crate::error::slice_with_mut(&mut ctx.directory_entries, 0, |e| e.set_child(root_child));

        let mut sector_data_blocks: Vec<Vec<u8>> = Vec::new();
        let mut fat_table: Vec<SectorId> = Vec::new();

        for (ent_idx, data) in ctx.regular_streams {
            let start =
                allocate_sector_chain(&data, sector_size, &mut fat_table, &mut sector_data_blocks);
            crate::error::slice_with_mut(&mut ctx.directory_entries, ent_idx, |e| {
                e.set_start_sector(start);
            });
        }

        let mini_len = ctx.mini_stream_bytes.len() as u64;
        crate::error::slice_with_mut(&mut ctx.directory_entries, 0, |e| {
            e.set_stream_size(mini_len);
        });
        let mini_stream_start = allocate_sector_chain(
            &ctx.mini_stream_bytes,
            sector_size,
            &mut fat_table,
            &mut sector_data_blocks,
        );
        crate::error::slice_with_mut(&mut ctx.directory_entries, 0, |e| {
            e.set_start_sector(mini_stream_start);
        });

        let dir_stream_bytes = serialize_directory_entries(&mut ctx.directory_entries, sector_size);
        let first_dir_sector = allocate_sector_chain(
            &dir_stream_bytes,
            sector_size,
            &mut fat_table,
            &mut sector_data_blocks,
        );
        let num_dir_sectors =
            u32::try_from(dir_stream_bytes.len().checked_div(sector_size).unwrap_or(0))
                .unwrap_or(0);

        let mut minifat_bytes = Vec::with_capacity(ctx.minifat_entries.len().saturating_mul(4));
        for &m in &ctx.minifat_entries {
            minifat_bytes.extend_from_slice(&m.as_u32().to_le_bytes());
        }
        let (first_minifat_sector, num_minifat_sectors) = if minifat_bytes.is_empty() {
            (SectorId::END_OF_CHAIN, 0)
        } else {
            let num = u32::try_from(minifat_bytes.len().div_ceil(sector_size)).unwrap_or(0);
            let start = allocate_sector_chain(
                &minifat_bytes,
                sector_size,
                &mut fat_table,
                &mut sector_data_blocks,
            );
            (start, num)
        };

        let layout =
            build_fat_and_difat_blocks(sector_data_blocks.len(), sector_size, &mut fat_table);
        let num_fat_sectors = layout.all_fat_sectors.len();
        let num_difat_sectors = layout.difat_blocks.len();

        let mut header = CfbHeader::new(self.version);
        if self.version == CfbVersion::V4 {
            header.set_num_dir_sectors(num_dir_sectors);
        }
        header.set_first_dir_sector(first_dir_sector);
        header.set_first_minifat_sector(first_minifat_sector);
        header.set_num_minifat_sectors(num_minifat_sectors);
        header.set_num_fat_sectors(u32::try_from(num_fat_sectors).unwrap_or(0));

        let difat_in_header = num_fat_sectors.min(CFB_HEADER_DIFAT_ENTRIES);
        crate::error::slice_copy(
            &mut *header.difat_table_mut(),
            ..difat_in_header,
            layout
                .all_fat_sectors
                .get(..difat_in_header)
                .unwrap_or_default(),
        );

        if num_difat_sectors > 0 {
            header.set_first_difat_sector(layout.start_difat_sector);
            header.set_num_difat_sectors(u32::try_from(num_difat_sectors).unwrap_or(0));
        } else {
            header.set_first_difat_sector(SectorId::END_OF_CHAIN);
            header.set_num_difat_sectors(0);
        }

        let total_sectors = sector_data_blocks
            .len()
            .saturating_add(1)
            .saturating_add(layout.fat_blocks.len())
            .saturating_add(layout.difat_blocks.len());
        let mut output = Vec::with_capacity(total_sectors.saturating_mul(sector_size));
        output.extend_from_slice(&header.to_bytes());
        if sector_size > 512 {
            output.resize(sector_size, 0);
        }
        for block in sector_data_blocks {
            output.extend_from_slice(&block);
        }
        for block in layout.fat_blocks {
            output.extend_from_slice(&block);
        }
        for block in layout.difat_blocks {
            output.extend_from_slice(&block);
        }
        output
    }
}

/// Pads `directory_entries` to a whole CFB sector boundary and serializes all 128-byte entries.
///
/// # Arguments
///
/// * `directory_entries` - Directory entries vector padded in-place with [`DirectoryEntry::empty`].
/// * `sector_size` - Active CFB sector byte width (`512` or `4096`).
///
/// # Returns
///
/// Contiguous byte vector of serialized 128-byte directory entries.
fn serialize_directory_entries(
    directory_entries: &mut Vec<DirectoryEntry>,
    sector_size: usize,
) -> Vec<u8> {
    let entries_per_sector = sector_size / DIRECTORY_ENTRY_SIZE;
    let rem_entries = directory_entries
        .len()
        .checked_rem(entries_per_sector)
        .unwrap_or(0);
    if rem_entries != 0 {
        directory_entries.resize(
            directory_entries
                .len()
                .saturating_add(entries_per_sector.saturating_sub(rem_entries)),
            DirectoryEntry::empty(),
        );
    }

    let mut dir_stream_bytes =
        Vec::with_capacity(directory_entries.len().saturating_mul(DIRECTORY_ENTRY_SIZE));
    for entry in directory_entries.iter() {
        dir_stream_bytes.extend_from_slice(&entry.to_bytes());
    }
    dir_stream_bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfb::directory::MSI_PACKAGE_STORAGE_CLSID;
    use crate::cfb::reader::CfbReader;

    /// Verifies mini-stream, regular-sector stream, duplicate rejection, and missing-stream errors.
    #[test]
    fn test_cfb_writer_roundtrip() -> Result<()> {
        let mut writer = CfbWriter::new(CfbVersion::V3);

        let small_data = b"Hello, small mini-stream world!";
        writer.add_stream("SmallStream", small_data)?;

        let second_data = b"Another small stream payload";
        writer.add_stream("SecondStream", second_data)?;

        let large_data = vec![0x42u8; 8192];
        writer.add_stream("LargeStream", &large_data)?;

        crate::check!(matches!(
            writer.add_stream("SmallStream", b"dup"),
            Err(MsiError::DuplicateDirectoryEntry { .. })
        ));

        let bin = writer.build();
        let reader = CfbReader::new(&bin)?;
        crate::check_eq!(reader.read_stream("SmallStream")?, small_data);
        crate::check_eq!(reader.read_stream("SecondStream")?, second_data);
        crate::check_eq!(reader.read_stream("LargeStream")?, large_data);
        crate::check!(matches!(
            reader.read_stream("Missing"),
            Err(MsiError::StreamNotFound { .. })
        ));
        Ok(())
    }

    /// Verifies empty V3 containers, V4 4096-byte sector containers, and large-only containers without `MiniFAT`.
    #[test]
    fn test_cfb_writer_empty_v4_and_large_only() -> Result<()> {
        let bin_v3 = CfbWriter::new(CfbVersion::V3).build();
        let reader_v3 = CfbReader::new(&bin_v3)?;
        crate::check_eq!(reader_v3.header().version(), CfbVersion::V3);

        let mut writer_v4 = CfbWriter::new(CfbVersion::V4);
        writer_v4.add_stream("V4Stream", &[0x11; 5000])?;
        let bin_v4 = writer_v4.build();
        let reader_v4 = CfbReader::new(&bin_v4)?;
        crate::check_eq!(reader_v4.header().version(), CfbVersion::V4);
        crate::check_eq!(reader_v4.read_stream("V4Stream")?, vec![0x11; 5000]);

        let mut writer_large = CfbWriter::new(CfbVersion::V3);
        writer_large.add_stream("Large1", &[1u8; 4096])?;
        writer_large.add_stream("Large2", &[2u8; 4096])?;
        let reader_large = CfbReader::new(&writer_large.build())?;
        crate::check_eq!(reader_large.read_stream("Large1")?, vec![1u8; 4096]);
        crate::check_eq!(reader_large.read_stream("Large2")?, vec![2u8; 4096]);
        Ok(())
    }

    /// Verifies Red-Black tree balancing across 26 insertions and zero-byte stream preservation.
    #[test]
    fn test_cfb_writer_red_black_tree_and_zero_size() -> Result<()> {
        let mut writer = CfbWriter::new(CfbVersion::V3);
        writer.add_stream("Empty", &[])?;

        let names = [
            "M10", "E05", "T20", "B02", "H08", "P15", "X25", "A01", "C03", "F06", "K09", "N12",
            "R18", "V22", "Z26", "D04", "G07", "J10", "L11", "O14", "Q16", "S19", "U21", "W23",
            "Y24",
        ];
        for &name in &names {
            writer.add_stream(name, name.as_bytes())?;
        }

        let reader = CfbReader::new(&writer.build())?;
        crate::check_eq!(reader.read_stream("Empty")?, Vec::<u8>::new());
        for &name in &names {
            crate::check_eq!(reader.read_stream(name)?, name.as_bytes());
        }
        Ok(())
    }

    /// Verifies all 4 canonical 3-node Red-Black rotation orders and deep multi-mini-sector topologies.
    #[test]
    fn test_cfb_writer_rb_rotation_topologies() -> Result<()> {
        for order in [
            ["A", "B", "C"],
            ["A", "C", "B"],
            ["C", "B", "A"],
            ["C", "A", "B"],
        ] {
            let mut writer = CfbWriter::new(CfbVersion::V3);
            for name in order {
                writer.add_stream(name, name.as_bytes())?;
            }
            let reader = CfbReader::new(&writer.build())?;
            for name in order {
                crate::check_eq!(reader.read_stream(name)?, name.as_bytes());
            }
        }

        let mut deep = CfbWriter::new(CfbVersion::V3);
        for &name in &[
            "M", "E", "T", "B", "H", "P", "X", "A", "C", "F", "K", "N", "R", "U", "Z", "D",
        ] {
            deep.add_stream(name, &[1])?;
        }
        let deep_reader = CfbReader::new(&deep.build())?;
        crate::check_eq!(deep_reader.read_stream("D")?, &[1]);

        let mut aligned = CfbWriter::new(CfbVersion::V3);
        aligned.add_stream("Mini100", &[7u8; 100])?;
        aligned.add_stream("Mini128", &[8u8; 128])?;
        for &name in &["B", "M", "T", "P", "C", "D", "E", "F"] {
            aligned.add_stream(name, &[9])?;
        }
        let aligned_reader = CfbReader::new(&aligned.build())?;
        crate::check_eq!(aligned_reader.read_stream("Mini100")?, vec![7u8; 100]);
        crate::check_eq!(aligned_reader.read_stream("Mini128")?, vec![8u8; 128]);
        crate::check_eq!(aligned_reader.read_stream("F")?, &[9]);
        Ok(())
    }

    /// Verifies direct root-level `rotate_left` and `rotate_right` child/parent pointer updates.
    #[test]
    fn test_cfb_writer_rotate_left_and_right_root() {
        let mut entries_l = vec![
            DirectoryEntry::empty(),
            DirectoryEntry::new("X", ObjectType::Stream),
            DirectoryEntry::new("Y", ObjectType::Stream),
            DirectoryEntry::new("YLeft", ObjectType::Stream),
        ];
        {
            let idx_v = 1;
            let arg_v = StreamId::new(2);
            crate::error::slice_with_mut(entries_l.as_mut(), idx_v, |e| e.set_right_sibling(arg_v));
        }
        {
            let idx_v = 2;
            let arg_v = StreamId::new(3);
            crate::error::slice_with_mut(entries_l.as_mut(), idx_v, |e| e.set_left_sibling(arg_v));
        }
        let mut parents_l = vec![
            StreamId::NO_STREAM,
            StreamId::NO_STREAM,
            StreamId::new(1),
            StreamId::new(2),
        ];
        assert_eq!(
            CfbWriter::rotate_left(
                StreamId::new(1),
                StreamId::new(1),
                &mut entries_l,
                &mut parents_l
            ),
            StreamId::new(2)
        );
        assert_eq!(
            parents_l.get(3).copied().unwrap_or(StreamId::NO_STREAM),
            StreamId::new(1)
        );

        let mut entries_r = vec![
            DirectoryEntry::empty(),
            DirectoryEntry::new("Y", ObjectType::Stream),
            DirectoryEntry::new("X", ObjectType::Stream),
            DirectoryEntry::new("XRight", ObjectType::Stream),
        ];
        {
            let idx_v = 1;
            let arg_v = StreamId::new(2);
            crate::error::slice_with_mut(entries_r.as_mut(), idx_v, |e| e.set_left_sibling(arg_v));
        }
        {
            let idx_v = 2;
            let arg_v = StreamId::new(3);
            crate::error::slice_with_mut(entries_r.as_mut(), idx_v, |e| e.set_right_sibling(arg_v));
        }
        let mut parents_r = vec![
            StreamId::NO_STREAM,
            StreamId::NO_STREAM,
            StreamId::new(1),
            StreamId::new(2),
        ];
        assert_eq!(
            CfbWriter::rotate_right(
                StreamId::new(1),
                StreamId::new(1),
                &mut entries_r,
                &mut parents_r
            ),
            StreamId::new(2)
        );
        assert_eq!(
            parents_r.get(3).copied().unwrap_or(StreamId::NO_STREAM),
            StreamId::new(1)
        );
    }

    /// Verifies non-root parent link updates in `rotate_left` and `rotate_right`.
    #[test]
    fn test_cfb_writer_rotate_parent_links() {
        for is_left_child in [false, true] {
            let mut entries = vec![
                DirectoryEntry::empty(),
                DirectoryEntry::new("Y", ObjectType::Stream),
                DirectoryEntry::new("X", ObjectType::Stream),
                DirectoryEntry::new("P", ObjectType::Stream),
            ];
            if is_left_child {
                crate::error::slice_with_mut(&mut entries, 3, |e| {
                    e.set_left_sibling(StreamId::new(1));
                });
            } else {
                crate::error::slice_with_mut(&mut entries, 3, |e| {
                    e.set_right_sibling(StreamId::new(1));
                });
            }
            crate::error::slice_with_mut(&mut entries, 1, |e| e.set_left_sibling(StreamId::new(2)));
            let mut parents = vec![
                StreamId::NO_STREAM,
                StreamId::new(3),
                StreamId::new(1),
                StreamId::NO_STREAM,
            ];
            assert_eq!(
                CfbWriter::rotate_right(
                    StreamId::new(1),
                    StreamId::new(3),
                    &mut entries,
                    &mut parents
                ),
                StreamId::new(3)
            );
            let updated = if is_left_child {
                CfbWriter::entry_left(&entries, StreamId::new(3))
            } else {
                CfbWriter::entry_right(&entries, StreamId::new(3))
            };
            assert_eq!(updated, StreamId::new(2));
        }

        let mut left_child_entries = vec![
            DirectoryEntry::empty(),
            DirectoryEntry::new("X", ObjectType::Stream),
            DirectoryEntry::new("Y", ObjectType::Stream),
            DirectoryEntry::new("P", ObjectType::Stream),
        ];
        crate::error::slice_with_mut(&mut left_child_entries, 3, |e| {
            e.set_left_sibling(StreamId::new(1));
        });
        crate::error::slice_with_mut(&mut left_child_entries, 1, |e| {
            e.set_right_sibling(StreamId::new(2));
        });
        let mut left_child_parents = vec![
            StreamId::NO_STREAM,
            StreamId::new(3),
            StreamId::new(1),
            StreamId::NO_STREAM,
        ];
        assert_eq!(
            CfbWriter::rotate_left(
                StreamId::new(1),
                StreamId::new(3),
                &mut left_child_entries,
                &mut left_child_parents,
            ),
            StreamId::new(3)
        );
        assert_eq!(
            CfbWriter::entry_left(&left_child_entries, StreamId::new(3)),
            StreamId::new(2)
        );
    }

    /// Verifies black-uncle rebalancing during `CfbWriter::rb_insert`.
    #[test]
    fn test_cfb_writer_rb_insert_black_uncle() {
        let mut uncle_entries = vec![
            DirectoryEntry::empty(),
            DirectoryEntry::new("B", ObjectType::Stream),
            DirectoryEntry::new("A", ObjectType::Stream),
            DirectoryEntry::new("D", ObjectType::Stream),
            DirectoryEntry::new("E", ObjectType::Stream),
        ];
        crate::error::slice_with_mut(&mut uncle_entries, 1, |e| {
            e.set_color(ColorFlag::Black);
            e.set_left_sibling(StreamId::new(2));
            e.set_right_sibling(StreamId::new(3));
        });
        crate::error::slice_with_mut(&mut uncle_entries, 2, |e| e.set_color(ColorFlag::Black));
        crate::error::slice_with_mut(&mut uncle_entries, 3, |e| e.set_color(ColorFlag::Red));
        let mut uncle_parents = vec![
            StreamId::NO_STREAM,
            StreamId::NO_STREAM,
            StreamId::new(1),
            StreamId::new(1),
            StreamId::NO_STREAM,
        ];
        assert_eq!(
            CfbWriter::rb_insert(
                StreamId::new(1),
                StreamId::new(4),
                &mut uncle_entries,
                &mut uncle_parents
            ),
            StreamId::new(3)
        );
        assert_eq!(
            CfbWriter::entry_color(&uncle_entries, StreamId::new(3)),
            ColorFlag::Black
        );
        assert_eq!(
            CfbWriter::entry_color(&uncle_entries, StreamId::new(1)),
            ColorFlag::Red
        );
    }

    /// Verifies multi-sector chained `DIFAT` overflow (> 109 `FAT` sectors) round-tripping.
    #[test]
    fn test_cfb_writer_difat_sectors_multi_chain() -> Result<()> {
        let mut writer = CfbWriter::new(CfbVersion::V3);
        let large_payload = vec![0xABu8; 16 * 1024 * 1024];
        writer.add_stream("LargeStream", &large_payload)?;
        writer.add_stream("MiniStream", b"hello small stream in minifat")?;

        let bytes = writer.build();
        let reader = CfbReader::new(&bytes)?;
        crate::check_eq!(reader.header().num_difat_sectors(), 2);
        crate::check!(reader.header().first_difat_sector().is_regular());
        crate::check_eq!(reader.read_stream("LargeStream")?, large_payload);
        crate::check_eq!(
            reader.read_stream("MiniStream")?,
            b"hello small stream in minifat"
        );
        Ok(())
    }

    /// Verifies root `CLSID` configuration and mandatory default `MSI_PACKAGE_STORAGE_CLSID` serialization.
    #[test]
    fn test_cfb_writer_root_clsid_and_msi_guid() -> Result<()> {
        let mut writer = CfbWriter::new(CfbVersion::V3).with_root_clsid(StorageClsid::MsiPackage);
        crate::check_eq!(writer.root_clsid(), StorageClsid::MsiPackage);
        writer.set_root_clsid(StorageClsid::MsiTransform);
        crate::check_eq!(writer.root_clsid(), StorageClsid::MsiTransform);

        let mut default_writer = CfbWriter::new(CfbVersion::V3);
        default_writer.add_stream("TestStream", b"content")?;
        let bytes = default_writer.build();
        let first_dir_sector = crate::error::read_u32_le(&bytes, 48);
        let root_entry_offset = 512 + (first_dir_sector as usize * 512);
        crate::check_eq!(
            bytes
                .get(root_entry_offset + 80..root_entry_offset + 96)
                .unwrap_or_default(),
            MSI_PACKAGE_STORAGE_CLSID
        );

        let reader = CfbReader::new(&bytes)?;
        crate::check_eq!(reader.root_clsid(), StorageClsid::MsiPackage);
        crate::check!(reader.root_clsid().is_msi_package());
        Ok(())
    }

    /// Verifies hierarchical [`CfbStorage`] serialization, `CLSID` preservation, and duplicate sibling checks.
    #[test]
    fn test_cfb_writer_nested_storages_roundtrip() -> Result<()> {
        let mut leaf_storage = CfbStorage::new("LeafStorage").with_clsid(StorageClsid::MsiPatch);
        crate::check_eq!(leaf_storage.name(), "LeafStorage");
        crate::check_eq!(leaf_storage.clsid(), StorageClsid::MsiPatch);
        leaf_storage.set_clsid(StorageClsid::MsiTransform);
        crate::check_eq!(leaf_storage.clsid(), StorageClsid::MsiTransform);
        leaf_storage.add_stream("LeafMini", b"nested-leaf-payload")?;
        crate::check!(matches!(
            leaf_storage.add_stream("leafmini", b"dup"),
            Err(MsiError::DuplicateDirectoryEntry { .. })
        ));
        crate::check!(matches!(
            leaf_storage.add_storage(CfbStorage::new("LEAFMINI")),
            Err(MsiError::DuplicateDirectoryEntry { .. })
        ));

        let mut parent_storage =
            CfbStorage::new("Transform1").with_clsid(StorageClsid::MsiTransform);
        parent_storage.add_stream("TransformData", &[0x5Au8; 5000])?;
        parent_storage.add_storage(leaf_storage)?;
        parent_storage.add_storage(CfbStorage::new("EmptySub"))?;
        crate::check!(matches!(
            parent_storage
                .add_storage(CfbStorage::new("transform1").with_clsid(StorageClsid::Empty)),
            Ok(())
        ));
        crate::check!(matches!(
            parent_storage.add_stream("LeafStorage", b"collide-with-storage"),
            Err(MsiError::DuplicateDirectoryEntry { .. })
        ));
        crate::check!(matches!(
            parent_storage.add_storage(CfbStorage::new("leafstorage")),
            Err(MsiError::DuplicateDirectoryEntry { .. })
        ));

        let mut writer = CfbWriter::new(CfbVersion::V3);
        writer.add_stream("RootStream", b"root-bytes")?;
        writer.add_storage(parent_storage)?;
        crate::check!(matches!(
            writer.add_storage(CfbStorage::new("rootstream")),
            Err(MsiError::DuplicateDirectoryEntry { .. })
        ));
        crate::check!(matches!(
            writer.add_stream("Transform1", b"collide"),
            Err(MsiError::DuplicateDirectoryEntry { .. })
        ));

        let bin = writer.build();
        let reader = CfbReader::new(&bin)?;
        crate::check_eq!(reader.read_stream("RootStream")?, b"root-bytes");

        let extracted_bytes = reader.extract_sub_storage("Transform1")?;
        let sub_reader = CfbReader::new(&extracted_bytes)?;
        crate::check_eq!(sub_reader.root_clsid(), StorageClsid::MsiTransform);
        crate::check_eq!(sub_reader.read_stream("TransformData")?, vec![0x5Au8; 5000]);
        Ok(())
    }
}
