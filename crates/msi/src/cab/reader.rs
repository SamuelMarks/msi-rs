//! Microsoft Cabinet File Reader (`CabinetReader`).

use crate::cab::data::CfData;
use crate::cab::file::{CfFile, FolderIndex, SafeRelativePath};
use crate::cab::folder::{CfFolder, CompressionType};
use crate::cab::header::CfHeader;
use crate::cab::lzx::LzxState;
use crate::cab::mszip::MszipDecompressor;
use crate::error::{MsiError, Result};

/// Reader for inspecting and extracting files from a Microsoft Cabinet (`.cab`) file.
#[derive(Debug, Clone, Default)]
pub struct CabinetReader {
    /// Parsed Cabinet file header.
    header: CfHeader,
    /// Folders defined in this cabinet.
    folders: Vec<CfFolder>,
    /// Files cataloged in this cabinet.
    files: Vec<CfFile>,
    /// Raw Cabinet file bytes.
    data: Vec<u8>,
}

/// Internal stateful decompression engine selected for a folder.
#[derive(Debug)]
enum FolderDecompressor {
    /// Uncompressed raw payload pass-through.
    None,
    /// MSZIP Deflate decompressor.
    Mszip(MszipDecompressor),
    /// LZX history-window decompressor.
    Lzx(Box<LzxState>),
    /// Quantum arithmetic decompressor.
    Quantum(Box<crate::cab::quantum::QuantumDecompressor>),
}

impl CabinetReader {
    /// Parses a Cabinet archive from a byte slice.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Complete Cabinet file data.
    ///
    /// # Returns
    ///
    /// A parsed [`CabinetReader`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabSignature`], [`MsiError::InvalidCabVersion`], or
    /// [`MsiError::InvalidCabData`] if the archive is corrupted.
    pub fn new(bytes: &[u8]) -> Result<Self> {
        let (header, header_len) = CfHeader::parse(bytes)?;
        let folder_reserve = header
            .reserve_sizes
            .map_or(0, |r| r.folder_reserve as usize);

        // Parse CFFOLDER entries (located immediately after header)
        let mut cursor = header_len;
        let mut folders = Vec::with_capacity(header.folder_count as usize);
        for _ in 0..header.folder_count {
            let (folder, folder_bytes) =
                CfFolder::parse(bytes.get(cursor..).unwrap_or_default(), folder_reserve)?;
            cursor = cursor.saturating_add(folder_bytes);
            folders.push(folder);
        }

        // Parse CFFILE entries (located at header.files_offset)
        let mut file_cursor = header.files_offset as usize;
        let mut files = Vec::with_capacity(header.file_count as usize);
        for _ in 0..header.file_count {
            if file_cursor >= bytes.len() {
                return Err(MsiError::InvalidCabData {
                    reason: "CFFILE entry extends beyond end of file".to_string(),
                });
            }
            let (file, file_bytes) = CfFile::parse(bytes.get(file_cursor..).unwrap_or_default())?;
            file_cursor = file_cursor.saturating_add(file_bytes);
            files.push(file);
        }

        Ok(Self {
            header,
            folders,
            files,
            data: bytes.to_vec(),
        })
    }

    /// Returns a reference to the parsed Cabinet header.
    ///
    /// # Returns
    ///
    /// Reference to [`CfHeader`].
    #[must_use]
    pub const fn header(&self) -> &CfHeader {
        &self.header
    }

    /// Returns a slice of all folders in this cabinet.
    ///
    /// # Returns
    ///
    /// Slice of [`CfFolder`] instances.
    #[must_use]
    pub fn folders(&self) -> &[CfFolder] {
        &self.folders
    }

    /// Returns a slice of all files cataloged in this cabinet.
    ///
    /// # Returns
    ///
    /// Slice of [`CfFile`] instances.
    #[must_use]
    pub fn files(&self) -> &[CfFile] {
        &self.files
    }

    /// Locates a file by name.
    ///
    /// # Arguments
    ///
    /// * `name` - Filename to search for (case-insensitive ASCII comparison).
    ///
    /// # Returns
    ///
    /// Reference to the matching [`CfFile`], or `None` if not found.
    #[must_use]
    pub fn find_file(&self, name: &str) -> Option<&CfFile> {
        self.files
            .iter()
            .find(|f| f.filename.eq_ignore_ascii_case(name))
    }

    /// Extracts and decompresses the complete payload of a file by name.
    ///
    /// # Arguments
    ///
    /// * `name` - Name of the file to extract.
    ///
    /// # Returns
    ///
    /// Decompressed file byte vector.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetFileNotFound`] if not found, [`MsiError::Unsupported`] for
    /// multi-cabinet continuation files, or decompression error.
    pub fn extract_file(&self, name: &str) -> Result<Vec<u8>> {
        let file = self
            .find_file(name)
            .ok_or_else(|| MsiError::CabinetFileNotFound {
                name: name.to_string(),
            })?;

        match file.folder_index {
            FolderIndex::Index(_) => self.extract_file_chunk(name),
            FolderIndex::ContinuedFromPrev
            | FolderIndex::ContinuedToNext
            | FolderIndex::SpansBoth => Err(MsiError::Unsupported {
                name: "multi-cabinet file continuation".to_string(),
            }),
        }
    }

    /// Extracts the partial uncompressed chunk of a file present in this cabinet archive.
    ///
    /// Used by multi-cabinet readers to reassemble split files across consecutive volumes.
    ///
    /// # Arguments
    ///
    /// * `name` - Name of the file chunk to extract.
    ///
    /// # Returns
    ///
    /// Decompressed file chunk bytes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetFileNotFound`] or decompression error.
    pub fn extract_file_chunk(&self, name: &str) -> Result<Vec<u8>> {
        let file = self
            .find_file(name)
            .ok_or_else(|| MsiError::CabinetFileNotFound {
                name: name.to_string(),
            })?;

        let folder_idx = match file.folder_index {
            FolderIndex::Index(idx) => idx as usize,
            FolderIndex::ContinuedToNext => self.folders.len().saturating_sub(1),
            FolderIndex::ContinuedFromPrev | FolderIndex::SpansBoth => 0,
        };

        let (start, end) = checked_file_bounds(file)?;
        let folder_decompressed = self.decompress_folder_up_to(folder_idx, end)?;
        if folder_decompressed.len() < end {
            return Err(MsiError::InvalidCabData {
                reason: format!(
                    "decompressed folder produced {} bytes, expected at least {end}",
                    folder_decompressed.len()
                ),
            });
        }

        Ok(folder_decompressed
            .get(start..end)
            .unwrap_or_default()
            .to_vec())
    }

    /// Decompresses all files in the cabinet in `O(N)` single-pass folder order while validating
    /// every entry path as a [`SafeRelativePath`].
    ///
    /// Unlike calling [`Self::extract_file`] in a loop (which re-decompresses solid folders
    /// repeatedly in `O(N^2)`), each referenced `CFFOLDER` is decompressed at most once up to
    /// the maximum byte offset required by its files.
    ///
    /// # Returns
    ///
    /// Vector of `(SafeRelativePath, payload_bytes)` in catalog order.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::PathTraversal`] if any entry contains an unsafe path,
    /// [`MsiError::Unsupported`] if any entry spans multiple cabinets, or [`MsiError::InvalidCabData`]
    /// / codec decompression errors if the cabinet stream is malformed.
    pub fn extract_all(&self) -> Result<Vec<(SafeRelativePath, Vec<u8>)>> {
        let mut safe_paths = Vec::with_capacity(self.files.len());
        let mut max_end_by_folder = vec![0usize; self.folders.len()];
        let mut folder_referenced = vec![false; self.folders.len()];

        for file in &self.files {
            let safe_path = SafeRelativePath::parse(&file.filename)?;
            let FolderIndex::Index(idx_u16) = file.folder_index else {
                return Err(MsiError::Unsupported {
                    name: "multi-cabinet file continuation".to_string(),
                });
            };
            let folder_idx = idx_u16 as usize;
            let (start, file_end) = checked_file_bounds(file)?;
            let slot =
                max_end_by_folder
                    .get_mut(folder_idx)
                    .ok_or_else(|| MsiError::InvalidCabData {
                        reason: format!("invalid folder index {folder_idx}"),
                    })?;
            crate::error::slice_set(folder_referenced.as_mut(), folder_idx, true);
            if file_end > *slot {
                *slot = file_end;
            }
            safe_paths.push((safe_path, folder_idx, start, file_end));
        }

        let mut decompressed_folders: Vec<Vec<u8>> = Vec::with_capacity(self.folders.len());
        for (folder_idx, &required_end) in max_end_by_folder.iter().enumerate() {
            if folder_referenced
                .get(folder_idx)
                .copied()
                .unwrap_or_default()
            {
                decompressed_folders.push(self.decompress_folder_up_to(folder_idx, required_end)?);
            } else {
                decompressed_folders.push(Vec::new());
            }
        }

        let mut extracted = Vec::with_capacity(safe_paths.len());
        for (safe_path, folder_idx, start, end) in safe_paths {
            let folder_buf = crate::error::slice_get(&decompressed_folders, folder_idx)?;
            if folder_buf.len() < end {
                return Err(MsiError::InvalidCabData {
                    reason: format!(
                        "decompressed folder produced {} bytes, expected at least {end}",
                        folder_buf.len()
                    ),
                });
            }
            extracted.push((
                safe_path,
                folder_buf.get(start..end).unwrap_or_default().to_vec(),
            ));
        }

        Ok(extracted)
    }

    /// Decompresses `folder_idx` sequentially until at least `target_len` uncompressed bytes
    /// have been produced or all `CFDATA` blocks in the folder have been consumed.
    ///
    /// # Arguments
    ///
    /// * `folder_idx` - Zero-based index into `self.folders`.
    /// * `target_len` - Minimum uncompressed byte count needed from the folder.
    ///
    /// # Returns
    ///
    /// Uncompressed folder prefix buffer.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] or codec decompression errors if malformed.
    fn decompress_folder_up_to(&self, folder_idx: usize, target_len: usize) -> Result<Vec<u8>> {
        let folder = self
            .folders
            .get(folder_idx)
            .ok_or_else(|| MsiError::InvalidCabData {
                reason: format!("invalid folder index {folder_idx}"),
            })?;

        let data_reserve = self
            .header
            .reserve_sizes
            .map_or(0, |r| r.data_reserve as usize);
        let mut cursor = folder.data_offset as usize;
        let mut folder_decompressed = Vec::with_capacity(target_len);
        let mut decompressor = match folder.compression_type {
            CompressionType::None => FolderDecompressor::None,
            CompressionType::Mszip => FolderDecompressor::Mszip(MszipDecompressor::new()),
            CompressionType::Lzx { window_bits } => {
                let state = LzxState::new(window_bits)?;
                FolderDecompressor::Lzx(Box::new(state))
            }
            CompressionType::Quantum => {
                let header_bytes_len = self.header.to_bytes().len();
                let folder_reserve = self
                    .header
                    .reserve_sizes
                    .map_or(0_usize, |r| usize::from(r.folder_reserve));
                let folder_stride = folder_reserve.saturating_add(8);
                let type_off = header_bytes_len
                    .saturating_add(folder_idx.saturating_mul(folder_stride))
                    .saturating_add(6);
                let raw_comp = crate::error::read_u16_le(&self.data, type_off);
                let raw_wb = ((raw_comp >> 8) & 0x1F) as u8;
                let state = crate::cab::quantum::QuantumDecompressor::new(raw_wb)?;
                FolderDecompressor::Quantum(Box::new(state))
            }
        };

        for _ in 0..folder.data_count {
            if folder_decompressed.len() >= target_len {
                break;
            }
            if cursor >= self.data.len() {
                return Err(MsiError::InvalidCabData {
                    reason: "CFDATA block offset extends beyond file".to_string(),
                });
            }

            let (cf_data, bytes_consumed) =
                CfData::parse(self.data.get(cursor..).unwrap_or_default(), data_reserve)?;
            cursor = cursor.saturating_add(bytes_consumed);

            let block_uncomp =
                match &mut decompressor {
                    FolderDecompressor::None => cf_data.payload,
                    FolderDecompressor::Mszip(mszip) => mszip
                        .decompress_block(&cf_data.payload, cf_data.uncompressed_size as usize)?,
                    FolderDecompressor::Lzx(state) => state
                        .decompress_block(&cf_data.payload, cf_data.uncompressed_size as usize)?,
                    FolderDecompressor::Quantum(state) => state
                        .decompress_block(&cf_data.payload, cf_data.uncompressed_size as usize)?,
                };

            folder_decompressed.extend_from_slice(&block_uncomp);
        }

        Ok(folder_decompressed)
    }
}

/// Computes `(start, end)` folder byte bounds for `file`, rejecting 32-bit `uoffFolderStart + cbFile` overflow.
///
/// # Arguments
///
/// * `file` - Parsed [`CfFile`] catalog entry.
///
/// # Returns
///
/// Tuple of `(start_offset, end_offset)` within the decompressed folder stream.
///
/// # Errors
///
/// Returns [`MsiError::InvalidCabData`] if `folder_offset + file_size` overflows `u32`.
fn checked_file_bounds(file: &CfFile) -> Result<(usize, usize)> {
    let start = file.folder_offset as usize;
    let end_u32 = file
        .folder_offset
        .checked_add(file.file_size)
        .ok_or_else(|| MsiError::InvalidCabData {
            reason: "file offset + size overflows 32-bit folder bounds".to_string(),
        })?;
    Ok((start, end_u32 as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cab::folder::CompressionType;
    use crate::cab::writer::CabinetWriter;
    use crate::cab::FileAttributes;

    /// Verifies [`CabinetReader::extract_file_chunk`] returns [`MsiError::CabinetFileNotFound`] on unknown file.
    #[test]
    fn test_cabinet_reader_file_chunk_not_found() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::None);
        writer.add_file("test.txt", b"hello")?;
        let cab_bytes = writer.build()?;
        let reader = CabinetReader::new(&cab_bytes)?;
        let err = reader.extract_file_chunk("missing");
        crate::check!(matches!(err, Err(MsiError::CabinetFileNotFound { .. })));
        Ok(())
    }

    /// Verifies [`CabinetReader::extract_file_chunk`] rejects out-of-bounds folder indices.
    #[test]
    fn test_cabinet_reader_invalid_folder_index() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::None);
        writer.add_file("test.txt", b"hello")?;
        let mut cab_bytes = writer.build()?;
        crate::error::slice_set(cab_bytes.as_mut(), 0x24, 0xFF);
        let reader = CabinetReader::new(&cab_bytes)?;
        let res = reader.extract_file_chunk("test.txt");
        crate::check!(res.is_err());
        Ok(())
    }

    /// Verifies [`CabinetReader::extract_file`] rejects out-of-range LZX window bits.
    #[test]
    fn test_cabinet_reader_lzx_invalid_window() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::None);
        writer.add_file("test.txt", b"hello")?;
        let mut cab_bytes = writer.build()?;
        crate::error::slice_set(cab_bytes.as_mut(), 0x2A, 0x03);
        crate::error::slice_set(cab_bytes.as_mut(), 0x2B, 0x0F);
        let reader = CabinetReader::new(&cab_bytes)?;
        let err = reader.extract_file("test.txt");
        crate::check!(matches!(err, Err(MsiError::CabinetCodec { .. })));
        Ok(())
    }

    /// Verifies single-pass [`CabinetReader::extract_all`] across multi-file solid folders and traversal rejection.
    #[test]
    fn test_cabinet_reader_extract_all_and_traversal() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Mszip);
        writer.add_file(r"dir\first.txt", b"alpha")?;
        writer.add_file("empty.txt", b"")?;
        writer.add_file("dir/second.txt", b"beta-payload")?;
        let cab_bytes = writer.build()?;
        let reader = CabinetReader::new(&cab_bytes)?;

        let all = reader.extract_all()?;
        crate::check_eq!(all.len(), 3);
        crate::check_eq!(
            crate::error::slice_get(&all, 0)?.0.as_str(),
            "dir/first.txt"
        );
        crate::check_eq!(crate::error::slice_get(&all, 0)?.1, b"alpha");
        crate::check_eq!(crate::error::slice_get(&all, 1)?.0.as_str(), "empty.txt");
        crate::check_eq!(crate::error::slice_get(&all, 1)?.1.len(), 0);
        crate::check_eq!(
            crate::error::slice_get(&all, 2)?.0.as_str(),
            "dir/second.txt"
        );
        crate::check_eq!(crate::error::slice_get(&all, 2)?.1, b"beta-payload");

        // Cab-Slip traversal filename is rejected by extract_all
        let mut evil_writer = CabinetWriter::new(CompressionType::None);
        evil_writer.add_file("../evil.dll", b"pwn")?;
        let evil_reader = CabinetReader::new(&evil_writer.build()?)?;
        crate::check!(matches!(
            evil_reader.extract_all(),
            Err(MsiError::PathTraversal { .. })
        ));

        // Multi-cabinet continuation rejected by extract_all
        let mut cont_reader = CabinetReader::default();
        cont_reader.files.push(CfFile {
            file_size: 4,
            folder_offset: 0,
            folder_index: FolderIndex::ContinuedFromPrev,
            date: 0,
            time: 0,
            attributes: FileAttributes::from_bits(0),
            filename: "part.bin".to_string(),
        });
        crate::check!(matches!(
            cont_reader.extract_all(),
            Err(MsiError::Unsupported { .. })
        ));

        // Invalid folder index rejected by extract_all
        let mut bad_idx_reader = CabinetReader::default();
        bad_idx_reader.files.push(CfFile {
            file_size: 4,
            folder_offset: 0,
            folder_index: FolderIndex::Index(7),
            date: 0,
            time: 0,
            attributes: FileAttributes::from_bits(0),
            filename: "orphan.bin".to_string(),
        });
        crate::check!(matches!(
            bad_idx_reader.extract_all(),
            Err(MsiError::InvalidCabData { .. })
        ));

        // Short folder buffer rejected by extract_all
        let mut short_reader = CabinetReader::default();
        short_reader.folders.push(CfFolder {
            data_offset: 0,
            data_count: 0,
            compression_type: CompressionType::None,
            reserve_data: Vec::new(),
        });
        short_reader.files.push(CfFile {
            file_size: 16,
            folder_offset: 0,
            folder_index: FolderIndex::Index(0),
            date: 0,
            time: 0,
            attributes: FileAttributes::from_bits(0),
            filename: "short.bin".to_string(),
        });
        crate::check!(matches!(
            short_reader.extract_all(),
            Err(MsiError::InvalidCabData { .. })
        ));

        Ok(())
    }

    /// Tests [`CabinetReader::default`] constructor.
    #[test]
    fn test_cabinet_reader_default() {
        let def = CabinetReader::default();
        assert_eq!(def.folders().len(), 0);
        assert_eq!(def.files().len(), 0);
    }

    /// Tests reader error branches: truncated CFFILE list, continued files, invalid folder index,
    /// truncated data blocks, and quantum compression.
    #[test]
    fn test_cabinet_reader_errors() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::None);
        writer.add_file("test.txt", b"sample content")?;
        let cab_bytes = writer.build()?;

        // 1. Truncated before CFFILE entries and truncated during CFFILE entry
        let mut truncated_cab = cab_bytes.clone();
        let files_offset = crate::error::read_u32_le(&cab_bytes, 16) as usize;
        truncated_cab.truncate(files_offset);
        crate::check!(CabinetReader::new(&truncated_cab).is_err());
        let mut truncated_cffile_cab = cab_bytes.clone();
        truncated_cffile_cab.truncate(files_offset + 5);
        crate::check!(CabinetReader::new(&truncated_cffile_cab).is_err());

        // 1b. Folder with invalid LZX window bits returns error when initializing decompressor
        let mut invalid_lzx_reader = CabinetReader::default();
        invalid_lzx_reader.folders.push(CfFolder {
            data_offset: 0,
            data_count: 1,
            compression_type: CompressionType::Lzx { window_bits: 5 },
            reserve_data: Vec::new(),
        });
        invalid_lzx_reader.files.push(CfFile {
            file_size: 10,
            folder_offset: 0,
            folder_index: FolderIndex::Index(0),
            date: 0,
            time: 0,
            attributes: FileAttributes::from_bits(0),
            filename: "invalid_lzx.txt".to_string(),
        });
        crate::check!(invalid_lzx_reader.extract_file("invalid_lzx.txt").is_err());

        // 2. Continued file (multi-cabinet) error in extract_file
        let mut continued_cab = cab_bytes.clone();
        let folder_idx_offset = files_offset + 8;
        crate::error::slice_copy(
            continued_cab.as_mut(),
            folder_idx_offset..folder_idx_offset + 2,
            &0xFFFDu16.to_le_bytes(),
        );
        let reader = CabinetReader::new(&continued_cab)?;
        crate::check!(reader.extract_file("test.txt").is_err());

        // 3. Invalid folder index
        let mut bad_folder_cab = cab_bytes.clone();
        crate::error::slice_copy(
            bad_folder_cab.as_mut(),
            folder_idx_offset..folder_idx_offset + 2,
            &99u16.to_le_bytes(),
        );
        let reader_bad_folder = CabinetReader::new(&bad_folder_cab)?;
        crate::check!(reader_bad_folder.extract_file("test.txt").is_err());

        // 4. CFDATA block offset extends beyond file
        let mut bad_data_offset_cab = cab_bytes.clone();
        crate::error::slice_copy(
            bad_data_offset_cab.as_mut(),
            36..40,
            &999_999u32.to_le_bytes(),
        );
        let reader_bad_offset = CabinetReader::new(&bad_data_offset_cab)?;
        crate::check!(reader_bad_offset.extract_file("test.txt").is_err());

        // 5. Quantum compression with corrupted raw payload fails decompression
        let mut quantum_cab = cab_bytes.clone();
        crate::error::slice_copy(quantum_cab.as_mut(), 42..44, &0x0002u16.to_le_bytes());
        let reader_quantum = CabinetReader::new(&quantum_cab)?;
        crate::check!(reader_quantum.extract_file("test.txt").is_err());

        // 6. Decompressed folder produced fewer bytes than expected
        let mut short_cab = cab_bytes;
        crate::error::slice_copy(
            short_cab.as_mut(),
            files_offset..files_offset + 4,
            &1000u32.to_le_bytes(),
        );
        let reader_short = CabinetReader::new(&short_cab)?;
        crate::check!(reader_short.extract_file("test.txt").is_err());
        Ok(())
    }

    /// Tests successful decompression and chunk extraction with uncompressed (None) storage.
    #[test]
    fn test_cabinet_reader_extract_none() {
        let mut writer = CabinetWriter::new(CompressionType::None);
        assert!(writer.add_file("hello.txt", b"Hello, world!").is_ok());
        assert!(writer
            .add_file("second.bin", &[1, 2, 3, 4, 5, 6, 7, 8])
            .is_ok());
        let cab_bytes = writer.build().unwrap_or_default();

        let reader = CabinetReader::new(&cab_bytes).unwrap_or_default();
        assert_eq!(reader.files().len(), 2);
        assert_eq!(reader.folders().len(), 1);
        assert_eq!(reader.header().file_count, 2);

        assert_eq!(
            reader.extract_file("hello.txt"),
            Ok(b"Hello, world!".to_vec())
        );
        assert_eq!(
            reader.extract_file_chunk("hello.txt"),
            Ok(b"Hello, world!".to_vec())
        );
        assert_eq!(
            reader.extract_file("second.bin"),
            Ok(vec![1, 2, 3, 4, 5, 6, 7, 8])
        );
    }

    /// Tests successful extraction with MSZIP compression.
    #[test]
    fn test_cabinet_reader_extract_mszip() {
        let mut writer = CabinetWriter::new(CompressionType::Mszip);
        assert!(writer
            .add_file("compressed.txt", b"MSZIP compression test payload.")
            .is_ok());
        let cab_bytes = writer.build().unwrap_or_default();

        let reader = CabinetReader::new(&cab_bytes).unwrap_or_default();
        assert_eq!(
            reader.extract_file("compressed.txt"),
            Ok(b"MSZIP compression test payload.".to_vec())
        );
        assert_eq!(
            reader.extract_file_chunk("compressed.txt"),
            Ok(b"MSZIP compression test payload.".to_vec())
        );
    }

    /// Tests successful extraction with LZX compression.
    #[test]
    fn test_cabinet_reader_extract_lzx() {
        let mut writer = CabinetWriter::new(CompressionType::Lzx { window_bits: 15 });
        assert!(writer
            .add_file(
                "lzx.txt",
                b"LZX compression test payload with repetition repetition repetition."
            )
            .is_ok());
        let cab_bytes = writer.build().unwrap_or_default();

        let reader = CabinetReader::new(&cab_bytes).unwrap_or_default();
        assert_eq!(
            reader.extract_file("lzx.txt"),
            Ok(b"LZX compression test payload with repetition repetition repetition.".to_vec())
        );
    }

    /// Tests successful extraction with Quantum compression.
    #[test]
    fn test_cabinet_reader_extract_quantum() {
        let mut writer = CabinetWriter::new(CompressionType::Quantum);
        assert!(writer
            .add_file("quantum.txt", b"Quantum decompression test content")
            .is_ok());
        let cab_bytes = writer.build().unwrap_or_default();

        let reader = CabinetReader::new(&cab_bytes).unwrap_or_default();
        assert_eq!(
            reader.extract_file("quantum.txt"),
            Ok(b"Quantum decompression test content".to_vec())
        );
    }

    /// Tests error branches for file chunk extraction and missing files.
    #[test]
    fn test_cabinet_reader_chunk_errors_and_missing() {
        let mut writer = CabinetWriter::new(CompressionType::None);
        assert!(writer.add_file("tiny.txt", b"abc").is_ok());
        let cab_bytes = writer.build().unwrap_or_default();
        let reader = CabinetReader::new(&cab_bytes).unwrap_or_default();

        // File not found errors
        assert!(reader.extract_file("missing.txt").is_err());
        assert!(reader.extract_file_chunk("missing.txt").is_err());
    }

    /// Tests continuation folder indices (`ContinuedToNext`, `ContinuedFromPrev`, `SpansBoth`) in `extract_file_chunk`.
    #[test]
    fn test_cabinet_reader_continued_folder_indices() {
        let mut writer = CabinetWriter::new(CompressionType::None);
        assert!(writer
            .add_file("continued.txt", b"Continued file chunk payload")
            .is_ok());
        let cab_bytes = writer.build().unwrap_or_default();

        let files_offset = crate::error::read_u32_le(&cab_bytes, 16) as usize;
        let folder_idx_offset = files_offset + 8;

        // 1. IFOLDER_NEXT (ContinuedToNext: 0xFFFE)
        let mut next_cab = cab_bytes.clone();
        crate::error::slice_copy(
            next_cab.as_mut(),
            folder_idx_offset..folder_idx_offset + 2,
            &0xFFFEu16.to_le_bytes(),
        );
        let reader_next = CabinetReader::new(&next_cab).unwrap_or_default();
        assert_eq!(
            reader_next.extract_file_chunk("continued.txt"),
            Ok(b"Continued file chunk payload".to_vec())
        );

        // 2. IFOLDER_PREV (ContinuedFromPrev: 0xFFFD)
        let mut prev_cab = cab_bytes.clone();
        crate::error::slice_copy(
            prev_cab.as_mut(),
            folder_idx_offset..folder_idx_offset + 2,
            &0xFFFDu16.to_le_bytes(),
        );
        let reader_prev = CabinetReader::new(&prev_cab).unwrap_or_default();
        assert_eq!(
            reader_prev.extract_file_chunk("continued.txt"),
            Ok(b"Continued file chunk payload".to_vec())
        );

        // 3. IFOLDER_SPANS (SpansBoth: 0xFFFF)
        let mut spans_cab = cab_bytes;
        crate::error::slice_copy(
            spans_cab.as_mut(),
            folder_idx_offset..folder_idx_offset + 2,
            &0xFFFFu16.to_le_bytes(),
        );
        let reader_spans = CabinetReader::new(&spans_cab).unwrap_or_default();
        assert_eq!(
            reader_spans.extract_file_chunk("continued.txt"),
            Ok(b"Continued file chunk payload".to_vec())
        );
    }

    /// Tests `target_len` loop break across multiple data blocks.
    #[test]
    fn test_cabinet_reader_target_len_loop_break() {
        let mut writer = CabinetWriter::new(CompressionType::None);
        assert!(writer.add_file("first.txt", b"First short file").is_ok());
        let large_payload = vec![b'X'; 40_000];
        assert!(writer.add_file("second.txt", &large_payload).is_ok());
        let cab_bytes = writer.build().unwrap_or_default();

        let reader = CabinetReader::new(&cab_bytes).unwrap_or_default();
        assert_eq!(
            reader.extract_file("first.txt"),
            Ok(b"First short file".to_vec())
        );
    }

    /// Tests `Debug` and `Clone` traits for `CabinetReader`.
    #[test]
    fn test_cabinet_reader_traits() {
        let mut writer = CabinetWriter::new(CompressionType::None);
        assert!(writer.add_file("data.txt", b"traits test").is_ok());
        let cab_bytes = writer.build().unwrap_or_default();

        let reader = CabinetReader::new(&cab_bytes).unwrap_or_default();
        let cloned = Clone::clone(&reader);
        assert_eq!(reader.files().len(), cloned.files().len());
        let rdr_dbg = format!("{reader:?}");
        assert!(rdr_dbg.contains("CabinetReader"));

        let dec = FolderDecompressor::None;
        let dec_dbg = format!("{dec:?}");
        assert!(dec_dbg.contains("None"));
    }

    /// Verifies `CabinetReader::extract_all` batch extraction, unreferenced folders, out-of-order file offsets, and all error branches.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid batch extraction setup fails.
    #[test]
    fn test_cabinet_reader_extract_all_and_bounds() -> Result<()> {
        let mut writer = CabinetWriter::new(CompressionType::Mszip);
        writer.add_file("a.txt", b"Alpha")?;
        writer.add_file("empty.txt", b"")?;
        writer.add_file("dup_alpha.txt", b"Alpha")?;
        let cab_bytes = writer.build()?;

        let mut reader = CabinetReader::new(&cab_bytes)?;
        // Add an unreferenced trailing folder to exercise `folder_referenced[idx] == false`
        reader.folders.push(CfFolder {
            data_offset: 0,
            data_count: 0,
            compression_type: CompressionType::None,
            reserve_data: Vec::new(),
        });

        let extracted = reader.extract_all()?;
        crate::check_eq!(extracted.len(), 3);
        crate::check_eq!(crate::error::slice_get(&extracted, 0)?.0.as_str(), "a.txt");
        crate::check_eq!(crate::error::slice_get(&extracted, 0)?.1, b"Alpha");
        crate::check_eq!(crate::error::slice_get(&extracted, 1)?.1, b"");
        crate::check_eq!(crate::error::slice_get(&extracted, 2)?.1, b"Alpha");

        // Quantum folder with `Some(CabReserveSizes)` exercises `r.folder_reserve` stride calculation
        let mut q_writer = CabinetWriter::new(CompressionType::Quantum);
        q_writer.add_file("q.txt", b"QuantumReserve")?;
        let q_cab = q_writer.build()?;
        let mut q_reader = CabinetReader::new(&q_cab)?;
        crate::check_eq!(q_reader.extract_file("q.txt")?, b"QuantumReserve");
        q_reader.header.reserve_sizes = Some(crate::cab::header::CabReserveSizes {
            header_reserve: 0,
            folder_reserve: 4,
            data_reserve: 0,
        });
        crate::check!(q_reader.extract_file("q.txt").is_err());

        // 32-bit `uoffFolderStart + cbFile` overflow in both `extract_file` and `extract_all`
        let mut overflow_reader = reader.clone();
        crate::error::slice_get_mut(&mut overflow_reader.files, 0)?.folder_offset = u32::MAX;
        crate::error::slice_get_mut(&mut overflow_reader.files, 0)?.file_size = 4;
        crate::check!(overflow_reader.extract_file("a.txt").is_err());
        crate::check!(overflow_reader.extract_all().is_err());

        // Path traversal rejected in `extract_all`
        let mut traversal_reader = reader.clone();
        crate::error::slice_get_mut(&mut traversal_reader.files, 0)?.filename =
            "../evil.dll".to_string();
        crate::check!(matches!(
            traversal_reader.extract_all(),
            Err(MsiError::PathTraversal { .. })
        ));

        // Multi-cabinet continuation rejected in `extract_all`
        let mut cont_reader = reader.clone();
        crate::error::slice_get_mut(&mut cont_reader.files, 0)?.folder_index =
            FolderIndex::ContinuedToNext;
        crate::check!(matches!(
            cont_reader.extract_all(),
            Err(MsiError::Unsupported { .. })
        ));

        // Out-of-bounds folder index in `extract_all`
        let mut bad_idx_reader = reader.clone();
        crate::error::slice_get_mut(&mut bad_idx_reader.files, 0)?.folder_index =
            FolderIndex::Index(99);
        crate::check!(bad_idx_reader.extract_all().is_err());

        // Truncated folder output (`folder_buf.len() < end`) in `extract_all`
        let mut trunc_out_reader = reader;
        crate::error::slice_get_mut(&mut trunc_out_reader.files, 0)?.file_size = 9999;
        crate::check!(trunc_out_reader.extract_all().is_err());
        Ok(())
    }

    /// Tests reading a cabinet with header, folder, and data reserve sizes.
    #[test]
    fn test_cabinet_reader_reserve_sizes() {
        let mut writer = CabinetWriter::new(CompressionType::None);
        assert!(writer.add_file("res.txt", b"reserve test").is_ok());
        let cab_bytes = writer.build().unwrap_or_default();

        // Reconstruct cab with CFHDR_RESERVE_PRESENT:
        // Original header is 36 bytes.
        // We insert 4 bytes of reserve sizes (0, 0, 0) right after byte 36.
        let mut res_cab = Vec::new();
        res_cab.extend_from_slice(cab_bytes.get(0..16).unwrap_or_default());

        // files_offset at 16..20 needs +4
        let old_files_offset = crate::error::read_u32_le(&cab_bytes, 16);
        res_cab.extend_from_slice(&(old_files_offset + 4).to_le_bytes());

        // bytes 20..30
        res_cab.extend_from_slice(cab_bytes.get(20..30).unwrap_or_default());

        // flags at 30..32 set CFHDR_RESERVE_PRESENT (0x0004)
        res_cab.extend_from_slice(&0x0004u16.to_le_bytes());

        // bytes 32..36 (set_id, cabinet_index)
        res_cab.extend_from_slice(cab_bytes.get(32..36).unwrap_or_default());

        // reserve sizes (cb_header = 0, cb_folder = 0, cb_data = 0)
        res_cab.extend_from_slice(&[0u8, 0, 0, 0]);

        // CFFOLDER at 36: data_offset at 0..4 needs +4
        let old_data_offset = crate::error::read_u32_le(&cab_bytes, 36);
        res_cab.extend_from_slice(&(old_data_offset + 4).to_le_bytes());

        // rest of cabinet from byte 40 onwards
        res_cab.extend_from_slice(cab_bytes.get(40..).unwrap_or_default());

        let reader = CabinetReader::new(&res_cab).unwrap_or_default();
        assert_eq!(reader.extract_file("res.txt"), Ok(b"reserve test".to_vec()));
    }

    /// Tests decompression failure error paths for corrupted MSZIP and corrupted LZX payloads.
    #[test]
    fn test_cabinet_reader_decompression_failures() {
        // 1. Corrupted MSZIP payload with zero checksum
        let mut writer_mszip = CabinetWriter::new(CompressionType::Mszip);
        assert!(writer_mszip
            .add_file("mszip.txt", b"Valid MSZIP data to corrupt")
            .is_ok());
        let mut bad_mszip_cab = writer_mszip.build().unwrap_or_default();
        let mszip_data_offset = crate::error::read_u32_le(&bad_mszip_cab, 36) as usize;
        // Zero checksum to bypass CfData checksum check
        crate::error::slice_fill(
            bad_mszip_cab.as_mut(),
            mszip_data_offset..mszip_data_offset + 4,
            0,
        );
        // Corrupt CK magic bytes in payload
        crate::error::slice_fill(
            bad_mszip_cab.as_mut(),
            mszip_data_offset + 8..mszip_data_offset + 10,
            0,
        );
        let reader_bad_mszip = CabinetReader::new(&bad_mszip_cab).unwrap_or_default();
        assert!(reader_bad_mszip.extract_file("mszip.txt").is_err());

        // 2. Corrupted LZX payload with zero checksum
        let mut writer_lzx = CabinetWriter::new(CompressionType::Lzx { window_bits: 15 });
        assert!(writer_lzx
            .add_file("lzx.txt", b"Valid LZX data to corrupt")
            .is_ok());
        let mut bad_lzx_payload = writer_lzx.build().unwrap_or_default();
        let lzx_data_offset = crate::error::read_u32_le(&bad_lzx_payload, 36) as usize;
        // Zero checksum to bypass CfData checksum check
        crate::error::slice_fill(
            bad_lzx_payload.as_mut(),
            lzx_data_offset..lzx_data_offset + 4,
            0,
        );
        // Corrupt payload header words (sets block_type=0 / block_size=0)
        crate::error::slice_fill(
            bad_lzx_payload.as_mut(),
            lzx_data_offset + 8..lzx_data_offset + 16,
            0,
        );
        let reader_bad_lzx = CabinetReader::new(&bad_lzx_payload).unwrap_or_default();
        assert!(reader_bad_lzx.extract_file("lzx.txt").is_err());
    }
}
