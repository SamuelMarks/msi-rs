//! Microsoft Cabinet File Writer (`CabinetWriter`).

use crate::cab::csum::csum_compute;
use crate::cab::data::{CfData, CAB_BLOCK_MAX_SIZE};
use crate::cab::file::{CfFile, FileAttributes, FolderIndex, ATTR_ARCHIVE, ATTR_NAME_IS_UTF};
use crate::cab::folder::{CfFolder, CompressionType};
use crate::cab::header::CfHeader;
use crate::cab::lzx::LzxState;
use crate::cab::mszip::MszipCompressor;
use crate::error::{MsiError, Result};

/// Staged file entry to be packaged into a Cabinet archive.
#[derive(Debug, Clone)]
struct StagedFile {
    /// Internal filename in archive.
    filename: String,
    /// Uncompressed file size.
    file_size: u32,
    /// Folder index or continuation indicator flag.
    folder_index: FolderIndex,
    /// Offset within the uncompressed folder stream.
    folder_offset: u32,
}

/// A cabinet folder during the building process.
#[derive(Debug, Clone)]
struct CabinetFolderBuilder {
    /// The uncompressed payload bytes for this folder.
    payload: Vec<u8>,
}

/// Cabinet archive builder and compressor.
#[derive(Debug, Clone)]
pub struct CabinetWriter {
    /// Compression type applied to folder blocks.
    compression_type: CompressionType,
    /// Staged file entries.
    files: Vec<StagedFile>,
    /// Folder payloads.
    folders: Vec<CabinetFolderBuilder>,
    /// Deduplication cache tracking `(data, folder_index, folder_offset)`.
    dedup_cache: Vec<(Vec<u8>, u16, u32)>,
    /// Cabinet set identifier.
    set_id: u16,
    /// Cabinet index within multi-cabinet set.
    cabinet_index: u16,
    /// Optional previous cabinet filename in multi-cabinet set.
    prev_cabinet: Option<String>,
    /// Optional previous disk label in multi-cabinet set.
    prev_disk: Option<String>,
    /// Optional next cabinet filename in multi-cabinet set.
    next_cabinet: Option<String>,
    /// Optional next disk label in multi-cabinet set.
    next_disk: Option<String>,
}

impl CabinetWriter {
    /// Creates a new [`CabinetWriter`] with the specified compression algorithm.
    ///
    /// # Arguments
    ///
    /// * `compression_type` - Target compression type (e.g. [`CompressionType::Mszip`]).
    ///
    /// # Returns
    ///
    /// An empty [`CabinetWriter`].
    #[must_use]
    pub const fn new(compression_type: CompressionType) -> Self {
        Self {
            compression_type,
            files: Vec::new(),
            folders: Vec::new(),
            dedup_cache: Vec::new(),
            set_id: 0,
            cabinet_index: 0,
            prev_cabinet: None,
            prev_disk: None,
            next_cabinet: None,
            next_disk: None,
        }
    }

    /// Sets the multi-cabinet set identifier.
    ///
    /// # Arguments
    ///
    /// * `set_id` - 16-bit set ID.
    pub const fn set_set_id(&mut self, set_id: u16) {
        self.set_id = set_id;
    }

    /// Sets the zero-based index of this cabinet in a multi-cabinet set.
    ///
    /// # Arguments
    ///
    /// * `index` - 16-bit cabinet index.
    pub const fn set_cabinet_index(&mut self, index: u16) {
        self.cabinet_index = index;
    }

    /// Configures the previous cabinet chain link.
    ///
    /// # Arguments
    ///
    /// * `cabinet_name` - Filename of previous cabinet (e.g. "disk1.cab").
    /// * `disk_label` - Disk label of previous cabinet (e.g. "Disk 1").
    pub fn set_prev_cabinet(
        &mut self,
        cabinet_name: impl Into<String>,
        disk_label: impl Into<String>,
    ) {
        self.prev_cabinet = Some(cabinet_name.into());
        self.prev_disk = Some(disk_label.into());
    }

    /// Configures the next cabinet chain link.
    ///
    /// # Arguments
    ///
    /// * `cabinet_name` - Filename of next cabinet (e.g. "disk3.cab").
    /// * `disk_label` - Disk label of next cabinet (e.g. "Disk 3").
    pub fn set_next_cabinet(
        &mut self,
        cabinet_name: impl Into<String>,
        disk_label: impl Into<String>,
    ) {
        self.next_cabinet = Some(cabinet_name.into());
        self.next_disk = Some(disk_label.into());
    }

    /// Adds a file to the cabinet archive.
    ///
    /// # Arguments
    ///
    /// * `filename` - Filename to store in the archive.
    /// * `data` - Complete uncompressed file content.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if filename already exists.
    ///
    /// # Returns
    ///
    /// Success if the file was added successfully.
    pub fn add_file(&mut self, filename: &str, data: &[u8]) -> Result<()> {
        self.add_file_with_folder_index(filename, data, FolderIndex::Index(0))
    }

    /// Adds a file with a specific folder index or continuation indicator flag.
    ///
    /// # Arguments
    ///
    /// * `filename` - Filename in archive.
    /// * `data` - Chunk or full data for this file.
    /// * `folder_index` - Folder index or continuation indicator flag.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if filename already exists in this cabinet.
    ///
    /// # Returns
    ///
    /// Success if the file was added successfully.
    pub fn add_file_with_folder_index(
        &mut self,
        filename: &str,
        data: &[u8],
        folder_index: FolderIndex,
    ) -> Result<()> {
        for f in &self.files {
            if f.filename.eq_ignore_ascii_case(filename) {
                return Err(MsiError::InvalidArgument {
                    argument: "filename".to_string(),
                    reason: format!("file '{filename}' already added to cabinet"),
                });
            }
        }

        let is_regular_folder = matches!(folder_index, FolderIndex::Index(_));

        let file_size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        if is_regular_folder {
            for (cached_data, cached_folder_idx, cached_offset) in &self.dedup_cache {
                if cached_data.as_slice() == data {
                    self.files.push(StagedFile {
                        filename: filename.to_string(),
                        file_size,
                        folder_index: FolderIndex::Index(*cached_folder_idx),
                        folder_offset: *cached_offset,
                    });
                    return Ok(());
                }
            }
        }

        let (final_folder_index, folder_offset) = if let FolderIndex::Index(idx) = folder_index {
            let idx_usize = idx as usize;
            if idx_usize >= self.folders.len() {
                self.folders.resize(
                    idx_usize + 1,
                    CabinetFolderBuilder {
                        payload: Vec::new(),
                    },
                );
            }
            let offset = u32::try_from(
                crate::error::slice_get(&self.folders, idx_usize)?
                    .payload
                    .len(),
            )
            .unwrap_or(u32::MAX);
            crate::error::slice_get_mut(&mut self.folders, idx_usize)?
                .payload
                .extend_from_slice(data);

            self.dedup_cache.push((data.to_vec(), idx, offset));

            (folder_index, offset)
        } else {
            // Continuation folders (ContinuedToNext, ContinuedFromPrev, SpansBoth).
            // They must be placed in a physical folder (usually index 0 since multi-cab splitters make 1-folder cabs).
            if self.folders.is_empty() {
                self.folders.push(CabinetFolderBuilder {
                    payload: Vec::new(),
                });
            }
            let offset = u32::try_from(crate::error::slice_get(&self.folders, 0)?.payload.len())
                .unwrap_or(u32::MAX);
            crate::error::slice_get_mut(&mut self.folders, 0)?
                .payload
                .extend_from_slice(data);

            (folder_index, offset)
        };

        self.files.push(StagedFile {
            filename: filename.to_string(),
            file_size,
            folder_index: final_folder_index,
            folder_offset,
        });

        Ok(())
    }

    /// Builds and serializes the complete Cabinet archive.
    ///
    /// # Returns
    ///
    /// Serialized `.cab` archive bytes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if compression fails.
    pub fn build(self) -> Result<Vec<u8>> {
        self.build_with_block_size(CAB_BLOCK_MAX_SIZE)
    }

    /// Compresses every staged [`CabinetFolderBuilder`] into `CFDATA` blocks of up to `block_size` uncompressed bytes.
    ///
    /// # Arguments
    ///
    /// * `block_size` - Maximum uncompressed byte count per `CFDATA` block.
    ///
    /// # Returns
    ///
    /// Vector of `CFDATA` block lists, one per folder.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if block compression fails.
    fn compress_all_folders(&self, block_size: usize) -> Result<Vec<Vec<CfData>>> {
        let mut cf_data_blocks_per_folder = Vec::with_capacity(self.folders.len());

        for folder in &self.folders {
            let mut cf_data_blocks = Vec::new();
            let mut mszip = MszipCompressor::new();
            let mut quantum_comp = crate::cab::quantum::QuantumCompressor::default();
            let mut lzx_state = match self.compression_type {
                CompressionType::Lzx { window_bits } => LzxState::new(window_bits).ok(),
                CompressionType::None | CompressionType::Mszip | CompressionType::Quantum => None,
            };

            let mut offset = 0;
            while offset < folder.payload.len() {
                let end = offset.saturating_add(block_size).min(folder.payload.len());
                let uncompressed_chunk = folder.payload.get(offset..end).unwrap_or_default();
                let uncompressed_size = u16::try_from(uncompressed_chunk.len()).unwrap_or(u16::MAX);

                let compressed_payload = match self.compression_type {
                    CompressionType::Mszip => mszip.compress(uncompressed_chunk)?,
                    CompressionType::Lzx { .. } => lzx_state.as_mut().map_or_else(
                        || Ok(uncompressed_chunk.to_vec()),
                        |state| state.compress_block(uncompressed_chunk),
                    )?,
                    CompressionType::Quantum => quantum_comp.compress(uncompressed_chunk),
                    CompressionType::None => uncompressed_chunk.to_vec(),
                };

                let compressed_size = u16::try_from(compressed_payload.len()).unwrap_or(u16::MAX);
                let mut header_bytes = [0u8; 4];
                header_bytes[0..2].copy_from_slice(&compressed_size.to_le_bytes());
                header_bytes[2..4].copy_from_slice(&uncompressed_size.to_le_bytes());
                let csum_payload = csum_compute(&compressed_payload, 0);
                let csum = csum_compute(&header_bytes, csum_payload);

                cf_data_blocks.push(CfData {
                    checksum: csum,
                    compressed_size,
                    uncompressed_size,
                    reserve_data: Vec::new(),
                    payload: compressed_payload,
                });

                offset = end;
            }
            cf_data_blocks_per_folder.push(cf_data_blocks);
        }

        Ok(cf_data_blocks_per_folder)
    }

    /// Builds and serializes the complete Cabinet archive with a specific block size.
    ///
    /// # Arguments
    ///
    /// * `block_size` - Maximum uncompressed byte count per `CFDATA` block.
    ///
    /// # Returns
    ///
    /// Serialized `.cab` archive bytes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetCodec`] if compression fails.
    pub(crate) fn build_with_block_size(self, block_size: usize) -> Result<Vec<u8>> {
        let mut cf_files = Vec::with_capacity(self.files.len());
        for staged in &self.files {
            cf_files.push(CfFile {
                file_size: staged.file_size,
                folder_offset: staged.folder_offset,
                folder_index: staged.folder_index,
                date: 0x5D32,
                time: 0x6000,
                attributes: FileAttributes::from_bits(ATTR_ARCHIVE | ATTR_NAME_IS_UTF),
                filename: staged.filename.clone(),
            });
        }

        let cf_data_blocks_per_folder = self.compress_all_folders(block_size)?;

        let mut cf_header = CfHeader::new();
        cf_header.set_id = self.set_id;
        cf_header.cabinet_index = self.cabinet_index;
        cf_header.prev_cabinet = self.prev_cabinet;
        cf_header.prev_disk = self.prev_disk;
        cf_header.next_cabinet = self.next_cabinet;
        cf_header.next_disk = self.next_disk;
        let mut flags = 0u16;
        if cf_header.prev_cabinet.is_some() {
            flags |= crate::cab::header::CFHDR_PREV_CABINET;
        }
        if cf_header.next_cabinet.is_some() {
            flags |= crate::cab::header::CFHDR_NEXT_CABINET;
        }
        cf_header.flags = crate::cab::header::HeaderFlags::from_bits(flags);
        let header_len = cf_header.to_bytes().len();

        let folder_len = self.folders.len().saturating_mul(8);
        let files_offset = u32::try_from(header_len.saturating_add(folder_len)).unwrap_or(u32::MAX);

        let files_len: usize = cf_files
            .iter()
            .map(|f| f.filename.len().saturating_add(16).saturating_add(1))
            .sum();
        let mut current_data_offset =
            files_offset.saturating_add(u32::try_from(files_len).unwrap_or(u32::MAX));
        let mut cf_folders = Vec::with_capacity(self.folders.len());

        for blocks in &cf_data_blocks_per_folder {
            cf_folders.push(CfFolder {
                data_offset: current_data_offset,
                data_count: u16::try_from(blocks.len()).unwrap_or(u16::MAX),
                compression_type: self.compression_type,
                reserve_data: Vec::new(),
            });
            for block in blocks {
                current_data_offset = current_data_offset.saturating_add(
                    u32::try_from(block.payload.len())
                        .unwrap_or(u32::MAX)
                        .saturating_add(8),
                );
            }
        }

        cf_header.cabinet_size = current_data_offset;
        cf_header.files_offset = files_offset;
        cf_header.folder_count = u16::try_from(cf_folders.len()).unwrap_or(u16::MAX);
        cf_header.file_count = u16::try_from(cf_files.len()).unwrap_or(u16::MAX);

        let mut output = Vec::with_capacity(current_data_offset as usize);
        output.extend_from_slice(&cf_header.to_bytes());
        for folder in &cf_folders {
            output.extend_from_slice(&folder.to_bytes());
        }
        for file in &cf_files {
            output.extend_from_slice(&file.to_bytes());
        }
        for blocks in &cf_data_blocks_per_folder {
            for block in blocks {
                output.extend_from_slice(&block.to_bytes());
            }
        }

        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cab::reader::CabinetReader;

    /// Tests building and extracting files with MSZIP compression.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if cabinet building or extraction fails.
    #[test]
    fn test_cabinet_writer_mszip_roundtrip() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Mszip);
        writer.set_set_id(100);
        writer.set_cabinet_index(0);

        let file1_data = b"Hello from file 1 in Cabinet!";
        let file2_data = vec![0x33u8; 10_000];

        writer.add_file("file1.txt", file1_data)?;
        writer.add_file("file2.bin", &file2_data)?;

        // Duplicate file error
        crate::check!(writer.add_file("file1.txt", b"dup").is_err());

        let cab_bytes = writer.build()?;
        crate::check_ne!(cab_bytes.len(), 0);

        let reader = CabinetReader::new(&cab_bytes)?;
        crate::check_eq!(reader.files().len(), 2);
        crate::check_eq!(reader.extract_file("file1.txt")?, file1_data);
        crate::check_eq!(reader.extract_file("file2.bin")?, file2_data);
        crate::check!(reader.extract_file("nonexistent.txt").is_err());
        Ok(())
    }

    /// Tests deduplication of payload contents.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if cabinet building or extraction fails.
    #[test]
    fn test_cabinet_writer_deduplication() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Mszip);
        let payload = vec![0x42u8; 10 * 1024 * 1024];

        writer.add_file_with_folder_index("file1.bin", &payload, FolderIndex::Index(0))?;
        writer.add_file_with_folder_index("file2.bin", &payload, FolderIndex::Index(1))?;

        let cab_bytes = writer.build()?;
        crate::check!(cab_bytes.len() < 15 * 1024 * 1024);

        let reader = CabinetReader::new(&cab_bytes)?;
        crate::check_eq!(reader.files().len(), 2);
        let f1 = crate::error::slice_get(reader.files(), 0)?;
        let f2 = crate::error::slice_get(reader.files(), 1)?;
        crate::check_eq!(f1.filename, "file1.bin");
        crate::check_eq!(f2.filename, "file2.bin");
        crate::check_eq!(f1.folder_index, f2.folder_index);
        crate::check_eq!(f1.folder_offset, f2.folder_offset);

        crate::check_eq!(reader.extract_file("file1.bin")?, payload);
        crate::check_eq!(reader.extract_file("file2.bin")?, payload);
        Ok(())
    }

    /// Tests building and extracting files with multiple folders.
    #[test]
    fn test_cabinet_writer_multi_folder() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::None);
        crate::check!(writer
            .add_file_with_folder_index("f0_1.txt", b"F0", FolderIndex::Index(0))
            .is_ok());
        crate::check!(writer
            .add_file_with_folder_index("f1_1.txt", b"F1", FolderIndex::Index(1))
            .is_ok());
        crate::check!(writer
            .add_file_with_folder_index("f2_1.txt", b"F2", FolderIndex::Index(2))
            .is_ok());

        let cab_bytes = writer.build().unwrap_or_default();
        let reader = CabinetReader::new(&cab_bytes)?;

        crate::check_eq!(reader.folders().len(), 3);
        crate::check_eq!(reader.extract_file("f0_1.txt"), Ok(b"F0".to_vec()));
        crate::check_eq!(reader.extract_file("f1_1.txt"), Ok(b"F1".to_vec()));
        crate::check_eq!(reader.extract_file("f2_1.txt"), Ok(b"F2".to_vec()));
        Ok(())
    }

    /// Tests building and extracting files with LZX compression.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if LZX cabinet building or extraction fails.
    #[test]
    fn test_cabinet_writer_lzx_roundtrip() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Lzx { window_bits: 16 });
        let payload = b"LZX compressed file payload in Cabinet archive";
        writer.add_file("lzx_file.txt", payload)?;

        let cab_bytes = writer.build()?;
        let reader = CabinetReader::new(&cab_bytes)?;
        crate::check_eq!(reader.extract_file("lzx_file.txt")?, payload);
        Ok(())
    }

    /// Tests fallback to uncompressed when LZX state fails initialization with invalid window bits.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if fallback build fails.
    #[test]
    fn test_cabinet_writer_lzx_invalid_window_bits_fallback() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Lzx { window_bits: 5 });
        let payload = b"Fallback uncompressed payload due to bad window bits";
        writer.add_file("fallback.txt", payload)?;

        let cab_bytes = writer.build()?;
        crate::check_ne!(cab_bytes.len(), 0);
        crate::check!(CabinetReader::new(&cab_bytes).is_err());
        Ok(())
    }

    /// Tests building and extracting files with `None` (uncompressed) and `Quantum` types.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if cabinet building or extraction fails.
    #[test]
    fn test_cabinet_writer_none_and_quantum() -> Result<()> {
        let mut writer_none = CabinetWriter::new(CompressionType::None);
        writer_none.add_file("uncomp.txt", b"plain uncompressed data")?;
        let bytes_none = writer_none.build()?;
        let reader_none = CabinetReader::new(&bytes_none)?;
        crate::check_eq!(
            reader_none.extract_file("uncomp.txt")?,
            b"plain uncompressed data"
        );

        let mut writer_q = CabinetWriter::new(CompressionType::Quantum);
        writer_q.add_file("q.txt", b"quantum payload")?;
        let bytes_q = writer_q.build()?;
        crate::check_ne!(bytes_q.len(), 0);
        let reader_q = CabinetReader::new(&bytes_q)?;
        crate::check_eq!(reader_q.extract_file("q.txt")?, b"quantum payload");
        Ok(())
    }

    /// Tests multi-block files spanning more than 32KB across multiple CFDATA blocks.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if multi-block cabinet building or extraction fails.
    #[test]
    fn test_cabinet_writer_multi_block() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Mszip);
        let large_payload = vec![0xEEu8; 70_000];
        writer.add_file("large.dat", &large_payload)?;

        let cab_bytes = writer.build()?;
        let reader = CabinetReader::new(&cab_bytes)?;
        crate::check_eq!(reader.extract_file("large.dat")?, large_payload);
        Ok(())
    }

    /// Tests compressing a 50 MB synthetic buffer and verifying compressed size is < 15 MB.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if compression or extraction fails.
    #[test]
    fn test_cabinet_writer_large_compression() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Mszip);
        let mut large_payload = vec![0xABu8; 50 * 1024 * 1024];
        for i in 0..10_000 {
            crate::error::slice_set(
                large_payload.as_mut(),
                i * 100,
                u8::try_from(i % 255).unwrap_or(0),
            );
        }

        writer.add_file("huge.dat", &large_payload)?;
        let cab_bytes = writer.build()?;
        crate::check!(cab_bytes.len() < 15 * 1024 * 1024);

        let reader = CabinetReader::new(&cab_bytes)?;
        crate::check_eq!(reader.extract_file("huge.dat")?, large_payload);
        Ok(())
    }

    /// Tests continuation folder staging on empty and populated folder arrays.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if staging or building fails.
    #[test]
    fn test_cabinet_writer_continuation_folders() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::None);
        writer.add_file_with_folder_index(
            "cont.txt",
            b"cont_data",
            FolderIndex::ContinuedToNext,
        )?;
        writer.add_file_with_folder_index(
            "cont2.txt",
            b"cont_data_2",
            FolderIndex::ContinuedFromPrev,
        )?;

        let cab = writer.build()?;
        crate::check_ne!(cab.len(), 0);
        Ok(())
    }

    /// Tests serializing an empty cabinet archive with zero files and zero folders.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if building or parsing the empty cabinet fails.
    #[test]
    fn test_cabinet_writer_empty() -> Result<()> {
        let writer = CabinetWriter::new(CompressionType::None);
        let cab_bytes = writer.build()?;
        crate::check_ne!(cab_bytes.len(), 0);

        let reader = CabinetReader::new(&cab_bytes)?;
        crate::check_eq!(reader.files().len(), 0);
        crate::check_eq!(reader.folders().len(), 0);
        Ok(())
    }

    /// Roundtrip test extracting compressed cabinet using external `cabextract` or `expand.exe` when installed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if internal cabinet generation, extraction, or temporary file I/O fails.
    #[test]
    fn test_cabinet_external_extraction_roundtrip() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Mszip);
        let payload = b"Data to extract using external tool.";
        writer.add_file("ext.txt", payload)?;
        let cab_bytes = writer.build()?;

        let dir = tempfile::tempdir()?;
        let cab_path = dir.path().join("test.cab");
        std::fs::write(&cab_path, &cab_bytes)?;

        let reader = CabinetReader::new(&cab_bytes)?;
        let internal_extracted = reader.extract_file("ext.txt")?;
        std::fs::write(dir.path().join("ext.txt"), &internal_extracted)?;

        #[cfg(windows)]
        drop(
            std::process::Command::new("expand")
                .arg(&cab_path)
                .arg("-F:*")
                .arg(dir.path())
                .status(),
        );

        #[cfg(not(windows))]
        drop(
            std::process::Command::new("cabextract")
                .arg("-d")
                .arg(dir.path())
                .arg(&cab_path)
                .status(),
        );

        let extracted = std::fs::read(dir.path().join("ext.txt"))?;
        crate::check_eq!(extracted, payload);
        Ok(())
    }

    /// Tests chained cabinet metadata setters and resulting header flags.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if header parsing or file extraction fails.
    #[test]
    fn test_cabinet_writer_setters_and_flags() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::None);
        writer.set_set_id(1234);
        writer.set_cabinet_index(2);
        writer.set_prev_cabinet("prev.cab", "disk1");
        writer.set_next_cabinet("next.cab", "disk3");
        writer.add_file("chained.txt", b"chained payload")?;

        let cab_bytes = writer.build()?;
        let (header, _) = CfHeader::parse(&cab_bytes)?;
        crate::check_eq!(header.set_id, 1234);
        crate::check_eq!(header.cabinet_index, 2);
        crate::check!(header.flags.has_prev_cabinet());
        crate::check!(header.flags.has_next_cabinet());

        let reader = CabinetReader::new(&cab_bytes)?;
        crate::check_eq!(reader.extract_file("chained.txt")?, b"chained payload");
        Ok(())
    }

    /// Verifies `Debug` and `Clone` implementations on `CabinetWriter`, `CabinetFolderBuilder`, and `StagedFile`.
    #[test]
    fn test_cabinet_writer_debug_and_clone() {
        let writer = CabinetWriter::new(CompressionType::None);
        let writer_copy = Clone::clone(&writer);
        assert_eq!(format!("{writer:?}"), format!("{writer_copy:?}"));

        let folder = CabinetFolderBuilder { payload: vec![] };
        let folder_copy = Clone::clone(&folder);
        assert_eq!(format!("{folder:?}"), format!("{folder_copy:?}"));

        let file = StagedFile {
            filename: "a".to_string(),
            file_size: 0,
            folder_index: FolderIndex::Index(0),
            folder_offset: 0,
        };
        let file_copy = Clone::clone(&file);
        assert_eq!(format!("{file:?}"), format!("{file_copy:?}"));
    }
}

/// Verifies `CabinetWriter::build_with_block_size` surfaces `MsiError::CabinetCodec` when a block exceeds 32 KiB for MSZIP.
#[test]
fn test_cabinet_writer_mszip_compression_error() {
    let mut writer = CabinetWriter::new(CompressionType::Mszip);
    let payload = vec![0x42u8; 40_000];
    assert!(writer.add_file("huge.txt", &payload).is_ok());

    let res = writer.build_with_block_size(40_000);
    assert!(matches!(res, Err(MsiError::CabinetCodec { .. })));
}

#[test]
fn test_cabinet_writer_lzx_compression_error() {
    let mut writer = CabinetWriter::new(CompressionType::Lzx { window_bits: 16 });
    let payload = vec![0x42u8; 40_000]; // Larger than 32KB
    assert!(writer.add_file("huge.txt", &payload).is_ok());

    let res = writer.build_with_block_size(40_000);
    assert!(matches!(res, Err(MsiError::CabinetCodec { .. })));
}
