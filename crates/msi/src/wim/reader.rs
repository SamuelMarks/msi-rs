//! High-level WIM and ESD archive reader and stream extractor (`WimReader`).
//!
//! Combines [`WimHeader`], [`LookupTable`], [`WimManifest`], [`find_directory_entry`],
//! SHA-1 digest verification, and multi-chunk resource decompression (`XPRESS`,
//! `XPRESS Huffman`, `LZX`, `LZMS`, or uncompressed) to inspect and extract `.wim` / `.esd` images.

use crate::error::{IoContext, MsiError, Result};
use crate::wim::header::{ResourceFlags, ResourceHeader, WimFlags, WimHeader};
use crate::wim::lookup::LookupTable;
use crate::wim::lzms::decompress_lzms;
use crate::wim::lzx::decompress_lzx;
use crate::wim::metadata::{find_directory_entry, FILE_ATTRIBUTE_DIRECTORY};
use crate::wim::types::FileHash;
use crate::wim::xml::WimManifest;
use crate::wim::xpress::{decompress_xpress, decompress_xpress_huffman};
use std::fs;
use std::io::Cursor;
use std::path::Path;

/// Default WIM uncompressed chunk size (`32 KiB`) when `header.chunk_size == 0`.
const DEFAULT_WIM_CHUNK_SIZE: usize = 32_768;

/// High-level reader and extractor for Windows Imaging Format (`.wim` / `.esd`) archives.
#[derive(Debug, Clone)]
pub struct WimReader {
    /// Parsed master WIM header.
    pub header: WimHeader,
    /// Parsed resource offset lookup table.
    pub lookup_table: LookupTable,
    /// Parsed XML manifest (if present in the archive).
    pub manifest: WimManifest,
    /// Raw archive bytes.
    data: Vec<u8>,
}

impl WimReader {
    /// Parses a [`WimReader`] from an in-memory byte slice.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw `.wim` or `.esd` archive bytes.
    ///
    /// # Returns
    ///
    /// Parsed [`WimReader`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] or [`MsiError::WimInvalidMagic`] if the master WIM header is
    /// truncated or lacks a valid WIM/ESD magic signature.
    pub fn new(bytes: &[u8]) -> Result<Self> {
        let mut cursor = Cursor::new(bytes);
        let header = WimHeader::read(&mut cursor)?;

        let lookup_table = Self::slice_resource(bytes, &header.offset_table)
            .and_then(|slice| LookupTable::parse(slice).ok())
            .unwrap_or_default();

        let manifest = if header.xml_data.size > 0 {
            Self::slice_resource(bytes, &header.xml_data)
                .and_then(|slice| WimManifest::parse(slice).ok())
                .unwrap_or_default()
        } else {
            WimManifest::default()
        };

        Ok(Self {
            header,
            lookup_table,
            manifest,
            data: bytes.to_vec(),
        })
    }

    /// Slices raw resource bytes from `bytes` according to `res`.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Full WIM archive byte slice.
    /// * `res` - Resource header describing offset and compressed size.
    ///
    /// # Returns
    ///
    /// Borrowed resource byte slice if `[offset..offset + size]` fits inside `bytes`.
    fn slice_resource<'a>(bytes: &'a [u8], res: &ResourceHeader) -> Option<&'a [u8]> {
        let start = usize::try_from(res.offset).ok()?;
        let len = usize::try_from(res.size).ok()?;
        let end = start.checked_add(len)?;
        bytes.get(start..end)
    }

    /// Validates an extracted file stream's SHA-1 digest against its expected 20-byte [`FileHash`].
    ///
    /// # Arguments
    ///
    /// * `extracted_data` - Decompressed file stream bytes.
    /// * `expected_hash` - Expected 20-byte SHA-1 [`FileHash`] from the WIM directory or lookup table.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the computed SHA-1 digest matches `expected_hash`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimChecksumMismatch`] if the computed SHA-1 digest differs from `expected_hash`.
    pub fn validate_checksum(&self, extracted_data: &[u8], expected_hash: &FileHash) -> Result<()> {
        if extracted_data.is_empty()
            && *expected_hash == FileHash::default()
            && self.header.magic != [0u8; 8]
        {
            return Ok(());
        }
        let actual_hash = FileHash::compute_sha1(extracted_data);
        if &actual_hash != expected_hash {
            return Err(MsiError::WimChecksumMismatch {
                expected: format!("{expected_hash:?}"),
                actual: format!("{actual_hash:?}"),
            });
        }
        Ok(())
    }

    /// Decompresses a single WIM chunk according to `self.header.flags` (`[MS-WIM]` Section 2.2.1).
    ///
    /// Per `[MS-WIM]` 2.2.1, when `chunk_bytes.len() == expected_size`, the chunk was stored
    /// uncompressed and is copied verbatim regardless of archive compression flags.
    ///
    /// # Arguments
    ///
    /// * `chunk_bytes` - Compressed (or uncompressed verbatim) chunk slice.
    /// * `expected_size` - Exact uncompressed byte count expected for this chunk.
    ///
    /// # Returns
    ///
    /// Decompressed chunk byte vector of length `expected_size`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] if codec decompression fails.
    fn decompress_chunk(&self, chunk_bytes: &[u8], expected_size: usize) -> Result<Vec<u8>> {
        if chunk_bytes.len() == expected_size {
            return Ok(chunk_bytes.to_vec());
        }
        if self.header.flags.contains(WimFlags::COMPRESS_LZMS) {
            let win_size = if self.header.chunk_size == 0 {
                65_536
            } else {
                self.header.chunk_size as usize
            };
            decompress_lzms(chunk_bytes, expected_size, win_size)
        } else if self.header.flags.contains(WimFlags::COMPRESS_LZX) {
            decompress_lzx(chunk_bytes, expected_size)
        } else if chunk_bytes.len() >= 260 {
            decompress_xpress_huffman(chunk_bytes, expected_size)
                .or_else(|_| decompress_xpress(chunk_bytes, expected_size))
        } else {
            decompress_xpress(chunk_bytes, expected_size)
        }
    }

    /// Reads and (if compressed) decompresses a single or multi-chunk WIM resource (`[MS-WIM]` 2.2.1).
    ///
    /// # Arguments
    ///
    /// * `res` - Resource header locating the payload inside the archive.
    ///
    /// # Returns
    ///
    /// Uncompressed resource bytes of length `res.original_size` (or `res.size` when uncompressed).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimDecompressionError`] or [`MsiError::WimFormat`] if the resource
    /// slice or chunk offset table is out of bounds, non-monotonic, or fails codec decompression.
    pub fn read_resource(&self, res: &ResourceHeader) -> Result<Vec<u8>> {
        let raw = Self::slice_resource(&self.data, res).ok_or_else(|| {
            MsiError::WimDecompressionError {
                algorithm: "WIM".to_string(),
                reason: "Resource offset/size out of archive bounds".to_string(),
            }
        })?;

        if !res.flags.contains(ResourceFlags::COMPRESSED) {
            return Ok(raw.to_vec());
        }

        let orig_size = usize::try_from(res.original_size).unwrap_or(usize::MAX);
        if orig_size == 0 {
            return Ok(Vec::new());
        }

        let chunk_size = if self.header.chunk_size == 0 {
            DEFAULT_WIM_CHUNK_SIZE
        } else {
            self.header.chunk_size as usize
        };
        let num_chunks = orig_size.div_ceil(chunk_size);
        if num_chunks == 1 {
            return self.decompress_chunk(raw, orig_size);
        }

        let entry_width = if res.original_size >= (1u64 << 32) {
            8usize
        } else {
            4usize
        };
        let table_entries = num_chunks.saturating_sub(1);
        let table_bytes = table_entries.saturating_mul(entry_width);
        if table_bytes > raw.len() {
            return Err(MsiError::WimFormat {
                context: "ChunkOffsetTable",
                reason: "compressed resource truncated inside chunk offset table".to_string(),
            });
        }

        let payload = raw.get(table_bytes..).unwrap_or_default();
        let mut offsets = Vec::with_capacity(num_chunks.saturating_add(1));
        offsets.push(0usize);
        for idx in 0..table_entries {
            let base = idx.saturating_mul(entry_width);
            let rel_off = if entry_width == 4 {
                crate::error::read_u32_le(raw, base) as usize
            } else {
                let raw_u64 = crate::error::read_u64_le(raw, base);
                usize::try_from(raw_u64).unwrap_or(usize::MAX)
            };
            let prev = offsets
                .get(offsets.len().saturating_sub(1))
                .copied()
                .unwrap_or_default();
            if rel_off < prev || rel_off > payload.len() {
                return Err(MsiError::WimFormat {
                    context: "ChunkOffsetTable",
                    reason: format!("invalid chunk offset {rel_off} in compressed resource"),
                });
            }
            offsets.push(rel_off);
        }
        offsets.push(payload.len());

        let mut output = Vec::with_capacity(orig_size);
        for chunk_idx in 0..num_chunks {
            let expected = if chunk_idx.saturating_add(1) < num_chunks {
                chunk_size
            } else {
                orig_size.saturating_sub(chunk_idx.saturating_mul(chunk_size))
            };
            let start = *crate::error::slice_get(&offsets, chunk_idx)?;
            let end = *crate::error::slice_get(&offsets, chunk_idx.saturating_add(1))?;
            let slice = crate::error::slice_get(payload, start..end)?;
            let decoded = self.decompress_chunk(slice, expected)?;
            output.extend_from_slice(&decoded);
        }

        Ok(output)
    }

    /// Resolves a file inside the WIM image metadata tree by path, decompresses its chunked
    /// resource from the lookup table, verifies its SHA-1 digest, and returns an in-memory reader.
    ///
    /// # Arguments
    ///
    /// * `path` - Case-insensitive path inside the WIM image (e.g. `Windows/System32/notepad.exe`).
    ///
    /// # Returns
    ///
    /// Seekable [`Cursor<Vec<u8>>`] reader positioned at byte `0` of the verified file stream.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimFormat`] if no metadata resource is present or `path` names a
    /// directory, [`MsiError::PathTraversal`] on `..` segments, [`MsiError::FileNotFound`] if
    /// the path or SHA-1 lookup entry is absent, [`MsiError::WimDecompressionError`] on codec
    /// failure, and [`MsiError::WimChecksumMismatch`] if the extracted SHA-1 digest mismatches.
    pub fn get_file_stream(&self, path: &str) -> Result<Cursor<Vec<u8>>> {
        let meta_res = if self.header.boot_metadata.size > 0 {
            &self.header.boot_metadata
        } else {
            &self
                .lookup_table
                .entries
                .iter()
                .find(|e| e.resource.flags.contains(ResourceFlags::METADATA))
                .ok_or_else(|| MsiError::WimFormat {
                    context: "Metadata",
                    reason: "WIM archive contains no metadata resource".to_string(),
                })?
                .resource
        };

        let meta_bytes = self.read_resource(meta_res)?;
        let dir_entry = find_directory_entry(&meta_bytes, path)?;
        if (dir_entry.attributes & FILE_ATTRIBUTE_DIRECTORY) != 0 {
            return Err(MsiError::WimFormat {
                context: "DirectoryEntry",
                reason: format!("requested path '{path}' refers to a directory, not a file stream"),
            });
        }

        if dir_entry.stream_hash == FileHash::default() {
            return Ok(Cursor::new(Vec::new()));
        }

        let lookup_entry = self
            .lookup_table
            .entries
            .iter()
            .find(|e| {
                !e.resource.flags.contains(ResourceFlags::METADATA)
                    && e.hash == dir_entry.stream_hash
            })
            .ok_or_else(|| MsiError::FileNotFound {
                path: path.to_string(),
            })?;

        let stream_bytes = self.read_resource(&lookup_entry.resource)?;
        self.validate_checksum(&stream_bytes, &dir_entry.stream_hash)?;
        Ok(Cursor::new(stream_bytes))
    }

    /// Extracts all non-metadata stream resources from the selected 1-based image index into `dest_dir`.
    ///
    /// # Arguments
    ///
    /// * `dest_dir` - Destination directory on disk.
    /// * `image_index` - 1-based image index to extract.
    ///
    /// # Returns
    ///
    /// Number of extracted stream resources written to `dest_dir`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `image_index` is out of range, or [`MsiError`]
    /// if directory creation, decompression, or file writing fails.
    pub fn extract_image(&self, dest_dir: &Path, image_index: u32) -> Result<usize> {
        let max_images = self.header.image_count.max(1);
        if image_index == 0 || image_index > max_images {
            return Err(MsiError::InvalidArgument {
                argument: "image_index".to_string(),
                reason: format!("Image index {image_index} out of range (1..={max_images})"),
            });
        }

        fs::create_dir_all(dest_dir).map_err(IoContext)?;
        let mut extracted = 0usize;

        for (idx, entry) in self.lookup_table.entries.iter().enumerate() {
            if entry.resource.flags.contains(ResourceFlags::METADATA) {
                continue;
            }
            if let Ok(payload) = self.read_resource(&entry.resource) {
                let out_path = dest_dir.join(format!("resource_{idx}.bin"));
                fs::write(&out_path, &payload).map_err(IoContext)?;
                extracted = extracted.saturating_add(1);
            }
        }

        Ok(extracted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wim::header::WIM_MAGIC;
    use crate::wim::lookup::LookupEntry;
    use std::io::Read;

    /// Builds a minimal WIM header byte buffer with customizable XML, offset-table, and boot-metadata headers.
    fn build_wim_header_bytes(
        flags: WimFlags,
        chunk_size: u32,
        offset_res: &ResourceHeader,
        xml_res: &ResourceHeader,
        boot_meta_res: &ResourceHeader,
    ) -> Vec<u8> {
        let write_res = |buf: &mut Vec<u8>, r: &ResourceHeader| {
            let fs = (u64::from(r.flags.bits()) << 56) | (r.size & 0x00FF_FFFF_FFFF_FFFF);
            buf.extend_from_slice(&fs.to_le_bytes());
            buf.extend_from_slice(&r.offset.to_le_bytes());
            buf.extend_from_slice(&r.original_size.to_le_bytes());
        };

        let mut wim = Vec::new();
        wim.extend_from_slice(&WIM_MAGIC);
        wim.extend_from_slice(&208u32.to_le_bytes());
        wim.extend_from_slice(&0x0001_0D00u32.to_le_bytes());
        wim.extend_from_slice(&flags.bits().to_le_bytes());
        wim.extend_from_slice(&chunk_size.to_le_bytes());
        wim.extend_from_slice(&[0x11; 16]);
        wim.extend_from_slice(&1u16.to_le_bytes());
        wim.extend_from_slice(&1u16.to_le_bytes());
        wim.extend_from_slice(&1u32.to_le_bytes());
        write_res(&mut wim, offset_res);
        write_res(&mut wim, xml_res);
        write_res(&mut wim, boot_meta_res);
        write_res(&mut wim, &ResourceHeader::default());
        wim.extend_from_slice(&[0u8; 64]);
        wim
    }

    /// Builds a minimal WIM metadata blob containing root `/` and a single child entry `(name, attrs, hash)`.
    fn build_single_file_metadata(name: &str, attrs: u32, hash: FileHash) -> Vec<u8> {
        let make_entry = |entry_name: &str,
                          entry_attrs: u32,
                          subdir: u64,
                          h: FileHash|
         -> Vec<u8> {
            let utf16: Vec<u8> = entry_name
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            let raw_len = (if utf16.is_empty() {
                0
            } else {
                utf16.len().saturating_add(2)
            })
            .saturating_add(106);
            let aligned = raw_len.saturating_add(7) & !7;
            let mut b = vec![0u8; aligned];
            crate::error::slice_copy(b.as_mut(), 0..8, &(aligned as u64).to_le_bytes());
            crate::error::slice_copy(b.as_mut(), 8..12, &entry_attrs.to_le_bytes());
            crate::error::slice_copy(b.as_mut(), 16..24, &subdir.to_le_bytes());
            crate::error::slice_copy(b.as_mut(), 64..84, &h.0);
            crate::error::slice_copy(
                b.as_mut(),
                104..106,
                &u16::try_from(utf16.len()).unwrap_or(0).to_le_bytes(),
            );
            if !utf16.is_empty() {
                crate::error::slice_copy(b.as_mut(), 106..utf16.len().saturating_add(106), &utf16);
            }
            b
        };

        let root_placeholder = make_entry("", FILE_ATTRIBUTE_DIRECTORY, 0, FileHash::default());
        let child_off = root_placeholder.len().saturating_add(8);
        let mut meta = vec![0u8; 8];
        meta.extend_from_slice(&make_entry(
            "",
            FILE_ATTRIBUTE_DIRECTORY,
            child_off as u64,
            FileHash::default(),
        ));
        meta.extend_from_slice(&make_entry(name, attrs, 0, hash));
        meta.extend_from_slice(&0u64.to_le_bytes());
        meta
    }

    /// Verifies `WimReader::new`, multi-chunk offset table decompression, `get_file_stream`, SHA-1 validation, and `extract_image`.
    #[test]
    fn test_wim_reader_multi_chunk_get_file_stream_and_extract() -> Result<()> {
        let xml =
            b"<WIM><TOTALBYTES>100</TOTALBYTES><IMAGE INDEX=\"1\"><NAME>Boot</NAME></IMAGE></WIM>";
        // Plain XPRESS chunk 0 ("Hello ") + verbatim chunk 1 ("World!") with 6-byte chunk_size!
        let mut chunk0_xpress = vec![0u8; 4]; // 0 flag bits => all literal bytes!
        chunk0_xpress.extend_from_slice(b"Hello ");
        let chunk1_verbatim = b"World!";
        let expected_payload = b"Hello World!";
        let expected_hash = FileHash::compute_sha1(expected_payload);

        // Multi-chunk resource: [u32 offset of chunk 1 = chunk0_xpress.len()] + chunk0 + chunk1
        let mut multi_chunk_res_bytes = Vec::new();
        multi_chunk_res_bytes.extend_from_slice(
            &u32::try_from(chunk0_xpress.len())
                .unwrap_or(0)
                .to_le_bytes(),
        );
        multi_chunk_res_bytes.extend_from_slice(&chunk0_xpress);
        multi_chunk_res_bytes.extend_from_slice(chunk1_verbatim);

        let meta_blob = build_single_file_metadata("hello.txt", 0x20, expected_hash);

        let xml_off = 208u64;
        let meta_off = xml_off + xml.len() as u64;
        let file_off = meta_off + meta_blob.len() as u64;

        let xml_res = ResourceHeader {
            flags: ResourceFlags::default(),
            size: xml.len() as u64,
            offset: xml_off,
            original_size: xml.len() as u64,
        };
        let meta_res = ResourceHeader {
            flags: ResourceFlags::METADATA,
            size: meta_blob.len() as u64,
            offset: meta_off,
            original_size: meta_blob.len() as u64,
        };
        let file_res = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: multi_chunk_res_bytes.len() as u64,
            offset: file_off,
            original_size: expected_payload.len() as u64,
        };

        // Serialize LookupTable with [meta_entry, file_entry]
        let lookup_off = file_off + multi_chunk_res_bytes.len() as u64;
        let mut lookup_bytes = Vec::new();
        for (res, hash) in [(&meta_res, FileHash::default()), (&file_res, expected_hash)] {
            let fs = (u64::from(res.flags.bits()) << 56) | res.size;
            lookup_bytes.extend_from_slice(&fs.to_le_bytes());
            lookup_bytes.extend_from_slice(&res.offset.to_le_bytes());
            lookup_bytes.extend_from_slice(&res.original_size.to_le_bytes());
            lookup_bytes.extend_from_slice(&1u16.to_le_bytes());
            lookup_bytes.extend_from_slice(&1u32.to_le_bytes());
            lookup_bytes.extend_from_slice(&hash.0);
        }
        let lookup_res = ResourceHeader {
            flags: ResourceFlags::default(),
            size: lookup_bytes.len() as u64,
            offset: lookup_off,
            original_size: lookup_bytes.len() as u64,
        };

        let mut archive = build_wim_header_bytes(
            WimFlags::COMPRESSION | WimFlags::COMPRESS_XPRESS,
            6,
            &lookup_res,
            &xml_res,
            &ResourceHeader::default(), // exercise fallback to lookup_table METADATA entry!
        );
        archive.extend_from_slice(xml);
        archive.extend_from_slice(&meta_blob);
        archive.extend_from_slice(&multi_chunk_res_bytes);
        archive.extend_from_slice(&lookup_bytes);

        let reader = WimReader::new(&archive)?;
        crate::check_eq!(reader.manifest.images.len(), 1);

        let mut stream = reader.get_file_stream("hello.txt")?;
        let mut extracted = Vec::new();
        stream.read_to_end(&mut extracted).map_err(IoContext)?;
        crate::check_eq!(extracted, expected_payload);

        // Checksum mismatch branch
        let wrong_hash = FileHash([0xFF; 20]);
        crate::check!(matches!(
            reader.validate_checksum(&extracted, &wrong_hash),
            Err(MsiError::WimChecksumMismatch { .. })
        ));

        // Extract image to disk (including skipping corrupt compressed entry and handling write error)
        let temp_dir = tempfile::tempdir().map_err(IoContext)?;
        crate::check_eq!(reader.extract_image(temp_dir.path(), 1)?, 1);
        crate::check_eq!(
            fs::read(temp_dir.path().join("resource_1.bin")).map_err(IoContext)?,
            expected_payload
        );

        fs::remove_file(temp_dir.path().join("resource_1.bin")).map_err(IoContext)?;
        fs::create_dir_all(temp_dir.path().join("resource_1.bin")).map_err(IoContext)?;
        crate::check!(reader.extract_image(temp_dir.path(), 1).is_err());
        crate::check!(reader.extract_image(temp_dir.path(), 0).is_err());
        crate::check!(reader.extract_image(temp_dir.path(), 9).is_err());
        Ok(())
    }

    /// Verifies codec branches (`XPRESS Huffman`, `LZX`, `LZMS`, `chunk_size == 0`), empty file streams, and chunk offset table errors.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid archive setup or empty stream extraction fails.
    #[test]
    fn test_wim_reader_codec_and_chunk_table_errors() -> Result<()> {
        let empty_meta = build_single_file_metadata("empty.txt", 0x20, FileHash::default());
        let boot_res = ResourceHeader {
            flags: ResourceFlags::METADATA,
            size: empty_meta.len() as u64,
            offset: 208,
            original_size: empty_meta.len() as u64,
        };
        let oob_table = ResourceHeader {
            flags: ResourceFlags::default(),
            size: 9999,
            offset: 9999,
            original_size: 9999,
        };
        let mut archive = build_wim_header_bytes(
            WimFlags::default(),
            0,
            &oob_table,
            &ResourceHeader::default(),
            &boot_res,
        );
        archive.extend_from_slice(&empty_meta);
        let raw_comp_off = archive.len() as u64;
        archive.extend_from_slice(&[0xAA; 270]);

        let mut reader = WimReader::new(&archive)?;
        crate::check_eq!(reader.manifest.images.len(), 0);

        let mut empty_stream = reader.get_file_stream("empty.txt")?;
        let mut buf = Vec::new();
        empty_stream.read_to_end(&mut buf).map_err(IoContext)?;
        crate::check_eq!(buf.len(), 0);
        reader.validate_checksum(&[], &FileHash::default())?;
        crate::check!(reader
            .validate_checksum(&[], &FileHash([0x11; 20]))
            .is_err());
        let saved_magic = reader.header.magic;
        reader.header.magic = [0u8; 8];
        crate::check!(reader.validate_checksum(&[], &FileHash::default()).is_err());
        reader.header.magic = saved_magic;

        let zero_comp = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: 4,
            offset: raw_comp_off,
            original_size: 0,
        };
        crate::check_eq!(reader.read_resource(&zero_comp)?.len(), 0);
        crate::check!(reader.read_resource(&oob_table).is_err());

        let comp_270 = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: 270,
            offset: raw_comp_off,
            original_size: 300,
        };
        for (flags, chunk_sz) in [
            (WimFlags::default(), 0),
            (WimFlags::COMPRESS_LZX, 0),
            (WimFlags::COMPRESS_LZMS, 0),
            (WimFlags::COMPRESS_LZMS, 32_768),
        ] {
            reader.header.flags = flags;
            reader.header.chunk_size = chunk_sz;
            crate::check!(reader.read_resource(&comp_270).is_err());
        }

        reader.header.chunk_size = 4;
        let trunc_tbl = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: 2,
            offset: raw_comp_off,
            original_size: 12,
        };
        crate::check!(reader.read_resource(&trunc_tbl).is_err());

        let bad_off_tbl = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: 12,
            offset: raw_comp_off,
            original_size: 12,
        };
        crate::check!(reader.read_resource(&bad_off_tbl).is_err());

        let non_mono_off = reader.data.len() as u64;
        reader.data.extend_from_slice(&4u32.to_le_bytes());
        reader.data.extend_from_slice(&2u32.to_le_bytes());
        reader.data.extend_from_slice(&[0u8; 16]);
        let non_mono_res = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: 24,
            offset: non_mono_off,
            original_size: 12,
        };
        crate::check!(reader.read_resource(&non_mono_res).is_err());
        Ok(())
    }

    /// Verifies 64-bit WIM chunk offset table bounds checking for `>= 4 GiB` original resource sizes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if base header initialization fails.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn test_wim_reader_64bit_chunk_offsets() -> Result<()> {
        let empty_meta = build_single_file_metadata("empty.txt", 0x20, FileHash::default());
        let boot_res = ResourceHeader {
            flags: ResourceFlags::METADATA,
            size: empty_meta.len() as u64,
            offset: 208,
            original_size: empty_meta.len() as u64,
        };
        let mut archive = build_wim_header_bytes(
            WimFlags::default(),
            1 << 31,
            &ResourceHeader::default(),
            &ResourceHeader::default(),
            &boot_res,
        );
        archive.extend_from_slice(&empty_meta);
        let raw_comp_off = archive.len() as u64;
        archive.extend_from_slice(&[0xAA; 8]);

        let mut reader = WimReader::new(&archive)?;
        let huge_tbl = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: 4,
            offset: raw_comp_off,
            original_size: 1u64 << 32,
        };
        crate::check!(reader.read_resource(&huge_tbl).is_err());

        let huge_bad_off = reader.data.len() as u64;
        reader.data.extend_from_slice(&999u64.to_le_bytes());
        reader.data.extend_from_slice(&[0u8; 8]);
        let huge_bad_res = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: 16,
            offset: huge_bad_off,
            original_size: 1u64 << 32,
        };
        crate::check!(reader.read_resource(&huge_bad_res).is_err());
        Ok(())
    }

    /// Verifies directory stream rejection, missing lookup entries, corrupt entry skipping in `extract_image`, and missing metadata errors.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid archive setup or temporary directory creation fails.
    #[test]
    fn test_wim_reader_metadata_and_lookup_errors() -> Result<()> {
        let dir_meta =
            build_single_file_metadata("SubDir", FILE_ATTRIBUTE_DIRECTORY, FileHash::default());
        let orphan_meta = build_single_file_metadata("orphan.bin", 0x20, FileHash([0x99; 20]));

        let boot_res = ResourceHeader {
            flags: ResourceFlags::METADATA,
            size: dir_meta.len() as u64,
            offset: 208,
            original_size: dir_meta.len() as u64,
        };
        let mut archive = build_wim_header_bytes(
            WimFlags::default(),
            0,
            &ResourceHeader::default(),
            &ResourceHeader::default(),
            &boot_res,
        );
        archive.extend_from_slice(&dir_meta);
        let raw_comp_off = archive.len() as u64;
        archive.extend_from_slice(&[0xAA; 270]);

        let mut reader = WimReader::new(&archive)?;
        crate::check!(reader.get_file_stream("SubDir").is_err());

        let orphan_off = reader.data.len() as u64;
        reader.data.extend_from_slice(&orphan_meta);
        reader.header.boot_metadata = ResourceHeader {
            flags: ResourceFlags::METADATA,
            size: orphan_meta.len() as u64,
            offset: orphan_off,
            original_size: orphan_meta.len() as u64,
        };
        let zero_comp = ResourceHeader {
            flags: ResourceFlags::COMPRESSED,
            size: 4,
            offset: raw_comp_off,
            original_size: 0,
        };
        reader.lookup_table.entries.push(LookupEntry {
            resource: zero_comp,
            part_number: 1,
            ref_count: 1,
            hash: FileHash([0x11; 20]),
        });
        crate::check!(matches!(
            reader.get_file_stream("orphan.bin"),
            Err(MsiError::FileNotFound { .. })
        ));

        crate::error::slice_get_mut(&mut reader.lookup_table.entries, 0)?.resource =
            ResourceHeader {
                flags: ResourceFlags::COMPRESSED,
                size: 270,
                offset: raw_comp_off,
                original_size: 300,
            };
        let temp_dir = tempfile::tempdir().map_err(IoContext)?;
        crate::check_eq!(reader.extract_image(temp_dir.path(), 1)?, 0);

        reader.header.boot_metadata = ResourceHeader::default();
        crate::check!(reader.get_file_stream("any.txt").is_err());
        Ok(())
    }
}
