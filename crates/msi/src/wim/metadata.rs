//! WIM Metadata Directory & Stream Entry Parsing (`[MS-WIM]` Section 2.5).
//!
//! Parses the `DIRENTRY` hierarchy, `STREAMENTRY` alternate data stream records, and
//! path-to-entry directory tree lookup inside a WIM metadata resource.

use crate::error::{MsiError, Result};
pub use crate::wim::reader::WimReader;
pub use crate::wim::security::{SecurityData, SecurityDescriptor};
use crate::wim::types::FileHash;

/// Windows file attribute bit marking a directory (`FILE_ATTRIBUTE_DIRECTORY`).
pub const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;

/// Alternate or unnamed NTFS data stream record (`STREAMENTRY`, `[MS-WIM]` Section 2.5.2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StreamEntry {
    /// Total aligned byte length of this `STREAMENTRY` structure.
    pub length: u64,
    /// 20-byte SHA-1 content hash of the stream resource.
    pub stream_hash: FileHash,
    /// UTF-16LE decoded stream name (empty for the unnamed default data stream).
    pub stream_name: String,
}

impl StreamEntry {
    /// Parses a single `STREAMENTRY` record (`[MS-WIM]` Section 2.5.2).
    ///
    /// # Arguments
    ///
    /// * `bytes` - Metadata slice starting at the `STREAMENTRY`.
    ///
    /// # Returns
    ///
    /// Parsed [`StreamEntry`] (with `length == 0` when encountering a zero-length sentinel).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimFormat`] if the 38-byte header or UTF-16LE stream name is truncated.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 8 {
            return Err(MsiError::WimFormat {
                context: "StreamEntry",
                reason: "truncated StreamEntry length field".to_string(),
            });
        }
        let length = crate::error::read_u64_le(bytes, 0);
        if length == 0 {
            return Ok(Self::default());
        }
        let entry_len = usize::try_from(length).unwrap_or(usize::MAX);
        if entry_len < 38 || entry_len > bytes.len() {
            return Err(MsiError::WimFormat {
                context: "StreamEntry",
                reason: "truncated StreamEntry body".to_string(),
            });
        }

        let mut hash_bytes = [0u8; 20];
        hash_bytes.copy_from_slice(bytes.get(16..36).unwrap_or_default());
        let name_len = usize::from(crate::error::read_u16_le(bytes, 36));
        let name_end = 38 + name_len;
        if name_end > entry_len {
            return Err(MsiError::WimFormat {
                context: "StreamEntry",
                reason: "StreamEntry name exceeds entry length".to_string(),
            });
        }
        let stream_name = decode_utf16le(bytes.get(38..name_end).unwrap_or_default());

        Ok(Self {
            length,
            stream_hash: FileHash(hash_bytes),
            stream_name,
        })
    }
}

/// Decodes an even-byte UTF-16LE slice into a Rust `String`.
///
/// # Arguments
///
/// * `raw` - Raw UTF-16LE byte slice.
///
/// # Returns
///
/// Decoded UTF-8 `String` with trailing NUL code units stripped.
fn decode_utf16le(raw: &[u8]) -> String {
    let u16s: Vec<u16> = raw
        .chunks_exact(2)
        .map(|c| crate::error::read_u16_le(c, 0))
        .take_while(|&ch| ch != 0)
        .collect();
    String::from_utf16_lossy(&u16s)
}

/// A file or directory node in the WIM metadata directory tree (`DIRENTRY`, `[MS-WIM]` Section 2.5.1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirectoryEntry {
    /// Aligned byte length of this `DIRENTRY` record (`0` marks end-of-directory).
    pub length: u64,
    /// Windows `FILE_ATTRIBUTE_*` bitmask (e.g. `0x10` for directory).
    pub attributes: u32,
    /// Zero-based index into [`SecurityData::descriptors`], or `-1` if no security descriptor applies.
    pub security_id: i32,
    /// Metadata byte offset of child `DIRENTRY` list when this entry is a directory.
    pub subdir_offset: u64,
    /// Inline uncompressed size field (`liUnused1` when populated, otherwise resolved via [`crate::wim::lookup::LookupTable`]).
    pub original_size: u64,
    /// Creation timestamp in 100-nanosecond Windows `FILETIME` intervals since `1601-01-01`.
    pub creation_time: u64,
    /// Last-access timestamp in 100-nanosecond Windows `FILETIME` intervals since `1601-01-01`.
    pub last_access_time: u64,
    /// Last-write timestamp in 100-nanosecond Windows `FILETIME` intervals since `1601-01-01`.
    pub last_write_time: u64,
    /// 20-byte SHA-1 digest of the unnamed default file stream (`[0; 20]` for directories or empty files).
    pub stream_hash: FileHash,
    /// NTFS reparse point tag (`dwReparseTag`, e.g. `0xA000_000C` for `IO_REPARSE_TAG_SYMLINK`).
    pub reparse_tag: u32,
    /// Hard-link group identifier (`liHardLink`).
    pub hard_link_group_id: u64,
    /// Number of trailing [`StreamEntry`] records (`wStreams`) attached to this entry.
    pub stream_count: u16,
    /// Long UTF-16LE file or directory name.
    pub file_name: String,
    /// Optional 8.3 short UTF-16LE name.
    pub short_name: Option<String>,
    /// Parsed trailing [`StreamEntry`] records when `stream_count > 0`.
    pub streams: Vec<StreamEntry>,
}

impl DirectoryEntry {
    /// Parses a `DIRENTRY` (and any trailing `STREAMENTRY` records) from a WIM metadata slice.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw binary payload byte slice starting at the `DIRENTRY`.
    ///
    /// # Returns
    ///
    /// Parsed [`DirectoryEntry`] (`length == 0` denotes an end-of-directory sentinel).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimFormat`] if the 106-byte header, UTF-16LE names, or trailing
    /// `STREAMENTRY` records are truncated.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        Self::parse_with_consumed(bytes).map(|(entry, _)| entry)
    }

    /// Parses a `DIRENTRY` plus its `stream_count` trailing `STREAMENTRY` records and returns
    /// `(entry, total_consumed_bytes)` for sibling directory iteration.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw binary metadata slice starting at the `DIRENTRY`.
    ///
    /// # Returns
    ///
    /// Tuple of `(DirectoryEntry, bytes_consumed)` where `bytes_consumed == 8` for a zero sentinel.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimFormat`] if the entry header, file/short names, or trailing
    /// `STREAMENTRY` records exceed `bytes`.
    pub fn parse_with_consumed(bytes: &[u8]) -> Result<(Self, usize)> {
        if bytes.len() < 8 {
            return Err(MsiError::WimFormat {
                context: "DirectoryEntry",
                reason: "truncated DirectoryEntry length field".to_string(),
            });
        }

        let length = crate::error::read_u64_le(bytes, 0);
        if length == 0 {
            return Ok((Self::default(), 8));
        }

        let entry_len = usize::try_from(length).unwrap_or(usize::MAX);
        if entry_len < 106 || entry_len > bytes.len() {
            return Err(MsiError::WimFormat {
                context: "DirectoryEntry",
                reason: "truncated DirectoryEntry body".to_string(),
            });
        }

        let attributes = crate::error::read_u32_le(bytes, 8);
        let security_id = crate::error::read_i32_le(bytes, 12);
        let subdir_offset = crate::error::read_u64_le(bytes, 16);
        let original_size = crate::error::read_u64_le(bytes, 24);
        let creation_time = crate::error::read_u64_le(bytes, 40);
        let last_access_time = crate::error::read_u64_le(bytes, 48);
        let last_write_time = crate::error::read_u64_le(bytes, 56);

        let mut hash_bytes = [0u8; 20];
        hash_bytes.copy_from_slice(bytes.get(64..84).unwrap_or_default());
        let mut stream_hash = FileHash(hash_bytes);

        let reparse_tag = crate::error::read_u32_le(bytes, 84);
        let hard_link_group_id = crate::error::read_u64_le(bytes, 92);
        let stream_count = crate::error::read_u16_le(bytes, 100);
        let short_name_length = usize::from(crate::error::read_u16_le(bytes, 102));
        let file_name_length = usize::from(crate::error::read_u16_le(bytes, 104));

        let (file_name, short_name) =
            parse_entry_names(bytes, entry_len, file_name_length, short_name_length)?;
        let (streams, consumed) =
            parse_trailing_streams(bytes, entry_len, stream_count, &mut stream_hash)?;

        Ok((
            Self {
                length,
                attributes,
                security_id,
                subdir_offset,
                original_size,
                creation_time,
                last_access_time,
                last_write_time,
                stream_hash,
                reparse_tag,
                hard_link_group_id,
                stream_count,
                file_name,
                short_name,
                streams,
            },
            consumed,
        ))
    }
}

/// Decodes the UTF-16LE `file_name` and optional `short_name` fields from a `DIRENTRY` body.
///
/// # Arguments
///
/// * `bytes` - Raw `DIRENTRY` slice.
/// * `entry_len` - Validated aligned length of the `DIRENTRY`.
/// * `file_name_length` - Byte length of the UTF-16LE long name.
/// * `short_name_length` - Byte length of the UTF-16LE short 8.3 name.
///
/// # Returns
///
/// Tuple of `(file_name, short_name)`.
///
/// # Errors
///
/// Returns [`MsiError::WimFormat`] if either name length exceeds `entry_len`.
fn parse_entry_names(
    bytes: &[u8],
    entry_len: usize,
    file_name_length: usize,
    short_name_length: usize,
) -> Result<(String, Option<String>)> {
    let mut name_pos: usize = 106;
    let mut file_name = String::new();
    if file_name_length > 0 {
        let name_end = name_pos.saturating_add(file_name_length);
        if name_end > entry_len {
            return Err(MsiError::WimFormat {
                context: "DirectoryEntry",
                reason: "file_name_length exceeds DirectoryEntry length".to_string(),
            });
        }
        file_name = decode_utf16le(bytes.get(name_pos..name_end).unwrap_or_default());
        name_pos = name_end.saturating_add(2);
    }

    let short_name = if short_name_length > 0 {
        let short_end = name_pos.saturating_add(short_name_length);
        if short_end > entry_len {
            return Err(MsiError::WimFormat {
                context: "DirectoryEntry",
                reason: "short_name_length exceeds DirectoryEntry length".to_string(),
            });
        }
        Some(decode_utf16le(
            bytes.get(name_pos..short_end).unwrap_or_default(),
        ))
    } else {
        None
    };

    Ok((file_name, short_name))
}

/// Parses `stream_count` trailing [`StreamEntry`] records immediately following a `DIRENTRY`.
///
/// # Arguments
///
/// * `bytes` - Metadata slice starting at the `DIRENTRY`.
/// * `entry_len` - Byte offset where the first trailing `STREAMENTRY` starts.
/// * `stream_count` - Number of trailing stream entries declared on the `DIRENTRY`.
/// * `stream_hash` - Mutable primary stream hash updated if an unnamed `STREAMENTRY` supplies the hash.
///
/// # Returns
///
/// Tuple of `(streams, total_consumed_bytes)`.
///
/// # Errors
///
/// Returns [`MsiError::WimFormat`] if any declared `STREAMENTRY` is missing or truncated.
fn parse_trailing_streams(
    bytes: &[u8],
    entry_len: usize,
    stream_count: u16,
    stream_hash: &mut FileHash,
) -> Result<(Vec<StreamEntry>, usize)> {
    let mut consumed = entry_len;
    let mut streams = Vec::with_capacity(usize::from(stream_count));
    for _ in 0..stream_count {
        if consumed >= bytes.len() {
            return Err(MsiError::WimFormat {
                context: "StreamEntry",
                reason: "missing trailing StreamEntry after DirectoryEntry".to_string(),
            });
        }
        let stream = StreamEntry::parse(bytes.get(consumed..).unwrap_or_default())?;
        let step = if stream.length == 0 {
            8
        } else {
            usize::try_from(stream.length).unwrap_or(0)
        };
        if stream.stream_name.is_empty()
            && *stream_hash == FileHash::default()
            && stream.stream_hash != FileHash::default()
        {
            *stream_hash = stream.stream_hash;
        }
        streams.push(stream);
        consumed = consumed.saturating_add(step);
    }
    Ok((streams, consumed))
}

/// Normalizes a Windows or POSIX WIM archive path into clean segments, rejecting `..` traversal.
///
/// # Arguments
///
/// * `path` - Archive-relative or drive-prefixed path (e.g. `C:/Windows/System32/cmd.exe`).
///
/// # Returns
///
/// Ordered path component slices.
///
/// # Errors
///
/// Returns [`MsiError::PathTraversal`] if any path component is `..`.
fn split_wim_path(path: &str) -> Result<Vec<&str>> {
    let stripped = if path.len() >= 2
        && crate::error::slice_get(path.as_bytes(), 0)?.is_ascii_alphabetic()
        && path.as_bytes().get(1).copied().unwrap_or_default() == b':'
    {
        &path[2..]
    } else {
        path
    };

    let sep_win = char::from(0x5Cu8);
    let mut segments = Vec::new();
    for part in stripped.split([sep_win, '/']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(MsiError::PathTraversal {
                entry: path.to_string(),
                reason: "parent directory ('..') segment is forbidden in WIM path lookup"
                    .to_string(),
            });
        }
        segments.push(part);
    }
    Ok(segments)
}

/// Resolves a file or directory [`DirectoryEntry`] by path inside a decompressed WIM metadata resource.
///
/// # Arguments
///
/// * `metadata_bytes` - Decompressed WIM metadata stream (`SECURITYBLOCK_DISK` + `DIRENTRY` tree).
/// * `path` - Case-insensitive path inside the image (e.g. `Windows/System32/notepad.exe`).
///
/// # Returns
///
/// Matching [`DirectoryEntry`] for `path`.
///
/// # Errors
///
/// Returns [`MsiError::PathTraversal`] on `..` segments, [`MsiError::WimFormat`] on corrupt
/// metadata structures or out-of-bounds `subdir_offset`, and [`MsiError::FileNotFound`] when
/// `path` does not exist in the directory tree.
pub fn find_directory_entry(metadata_bytes: &[u8], path: &str) -> Result<DirectoryEntry> {
    let segments = split_wim_path(path)?;
    let sec = SecurityData::parse(metadata_bytes)?;

    let root_offset = if sec.total_length > 0 {
        ((sec.total_length as usize) + 7) & !7
    } else if metadata_bytes.len() >= 8 {
        8
    } else {
        return Err(MsiError::WimFormat {
            context: "Metadata",
            reason: "metadata resource too short to contain root DirectoryEntry".to_string(),
        });
    };

    if root_offset >= metadata_bytes.len() {
        return Err(MsiError::WimFormat {
            context: "Metadata",
            reason: "root DirectoryEntry offset exceeds metadata resource".to_string(),
        });
    }

    let (root_entry, _) =
        DirectoryEntry::parse_with_consumed(metadata_bytes.get(root_offset..).unwrap_or_default())?;
    let mut current = root_entry;

    for seg in segments {
        if (current.attributes & FILE_ATTRIBUTE_DIRECTORY) == 0 {
            return Err(MsiError::FileNotFound {
                path: path.to_string(),
            });
        }
        let dir_offset = usize::try_from(current.subdir_offset).unwrap_or(usize::MAX);
        if dir_offset == 0 || dir_offset >= metadata_bytes.len() {
            return Err(MsiError::FileNotFound {
                path: path.to_string(),
            });
        }

        let mut cursor = dir_offset;
        let mut matched: Option<DirectoryEntry> = None;
        while cursor < metadata_bytes.len() {
            let (entry, consumed) = DirectoryEntry::parse_with_consumed(
                metadata_bytes.get(cursor..).unwrap_or_default(),
            )?;
            if entry.length == 0 {
                break;
            }
            let name_match = entry.file_name.eq_ignore_ascii_case(seg)
                || entry
                    .short_name
                    .as_deref()
                    .is_some_and(|short| short.eq_ignore_ascii_case(seg));
            if name_match {
                matched = Some(entry);
                break;
            }
            cursor = cursor.saturating_add(consumed);
        }

        let Some(found) = matched else {
            return Err(MsiError::FileNotFound {
                path: path.to_string(),
            });
        };
        current = found;
    }

    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a serialized `[MS-WIM]` `DIRENTRY` for testing directory and file parsing.
    fn build_direntry(
        name: &str,
        short: Option<&str>,
        attrs: u32,
        subdir_offset: u64,
        hash: FileHash,
        stream_count: u16,
    ) -> Vec<u8> {
        let name_utf16: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let short_utf16: Vec<u8> = short
            .unwrap_or("")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut raw_len = 106usize;
        if !name_utf16.is_empty() {
            raw_len = raw_len.saturating_add(name_utf16.len().saturating_add(2));
        }
        if !short_utf16.is_empty() {
            raw_len = raw_len.saturating_add(short_utf16.len().saturating_add(2));
        }
        let aligned_len = raw_len.saturating_add(7) & !7;
        let mut buf = vec![0u8; aligned_len];
        crate::error::slice_copy(buf.as_mut(), 0..8, &(aligned_len as u64).to_le_bytes());
        crate::error::slice_copy(buf.as_mut(), 8..12, &attrs.to_le_bytes());
        crate::error::slice_copy(buf.as_mut(), 12..16, &0i32.to_le_bytes());
        crate::error::slice_copy(buf.as_mut(), 16..24, &subdir_offset.to_le_bytes());
        crate::error::slice_copy(buf.as_mut(), 24..32, &4096u64.to_le_bytes());
        crate::error::slice_copy(
            buf.as_mut(),
            40..48,
            &133_000_000_000_000_000u64.to_le_bytes(),
        );
        crate::error::slice_copy(
            buf.as_mut(),
            48..56,
            &133_000_000_100_000_000u64.to_le_bytes(),
        );
        crate::error::slice_copy(
            buf.as_mut(),
            56..64,
            &133_000_000_200_000_000u64.to_le_bytes(),
        );
        crate::error::slice_copy(buf.as_mut(), 64..84, &hash.0);
        crate::error::slice_copy(buf.as_mut(), 84..88, &0xA000_000Cu32.to_le_bytes());
        crate::error::slice_copy(buf.as_mut(), 92..100, &77u64.to_le_bytes());
        crate::error::slice_copy(buf.as_mut(), 100..102, &stream_count.to_le_bytes());
        crate::error::slice_copy(
            buf.as_mut(),
            102..104,
            &u16::try_from(short_utf16.len()).unwrap_or(0).to_le_bytes(),
        );
        crate::error::slice_copy(
            buf.as_mut(),
            104..106,
            &u16::try_from(name_utf16.len()).unwrap_or(0).to_le_bytes(),
        );

        let mut pos = 106_usize;
        if !name_utf16.is_empty() {
            crate::error::slice_copy(
                buf.as_mut(),
                pos..pos.saturating_add(name_utf16.len()),
                &name_utf16,
            );
            pos = pos.saturating_add(name_utf16.len().saturating_add(2));
        }
        if !short_utf16.is_empty() {
            crate::error::slice_copy(
                buf.as_mut(),
                pos..pos.saturating_add(short_utf16.len()),
                &short_utf16,
            );
        }
        buf
    }

    /// Verifies `DirectoryEntry`, `StreamEntry`, timestamps, hashes, and truncated entry error handling.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid fixture parsing fails.
    #[test]
    fn test_directory_entry_and_stream_parsing() -> Result<()> {
        crate::check_eq!(DirectoryEntry::parse(&[0u8; 8])?.length, 0);
        crate::check_eq!(StreamEntry::parse(&[0u8; 8])?.length, 0);

        let primary_zero = FileHash::default();
        let unnamed_hash = FileHash([0xAB; 20]);
        let ads_hash = FileHash([0xCD; 20]);
        let mut entry_with_streams =
            build_direntry("notepad.exe", Some("NOTEPAD.EXE"), 0x20, 0, primary_zero, 4);

        let mut s0 = vec![0u8; 40];
        crate::error::slice_copy(s0.as_mut(), 0..8, &40u64.to_le_bytes());
        entry_with_streams.extend_from_slice(&s0);

        let mut s1 = vec![0u8; 40];
        crate::error::slice_copy(s1.as_mut(), 0..8, &40u64.to_le_bytes());
        crate::error::slice_copy(s1.as_mut(), 16..36, &unnamed_hash.0);
        entry_with_streams.extend_from_slice(&s1);

        let ads_utf16: Vec<u8> = "Zone\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut s2 = vec![0u8; 48];
        crate::error::slice_copy(s2.as_mut(), 0..8, &48u64.to_le_bytes());
        crate::error::slice_copy(s2.as_mut(), 16..36, &ads_hash.0);
        crate::error::slice_copy(
            s2.as_mut(),
            36..38,
            &u16::try_from(ads_utf16.len()).unwrap_or(0).to_le_bytes(),
        );
        crate::error::slice_copy(s2.as_mut(), 38..38 + ads_utf16.len(), &ads_utf16);
        entry_with_streams.extend_from_slice(&s2);
        entry_with_streams.extend_from_slice(&0u64.to_le_bytes());

        let (parsed, consumed) = DirectoryEntry::parse_with_consumed(&entry_with_streams)?;
        crate::check_eq!(consumed, entry_with_streams.len());
        crate::check_eq!(parsed.file_name, "notepad.exe");
        crate::check_eq!(parsed.short_name.as_deref(), Some("NOTEPAD.EXE"));
        crate::check_eq!(parsed.original_size, 4096);
        crate::check_eq!(parsed.creation_time, 133_000_000_000_000_000);
        crate::check_eq!(parsed.last_access_time, 133_000_000_100_000_000);
        crate::check_eq!(parsed.last_write_time, 133_000_000_200_000_000);
        crate::check_eq!(parsed.reparse_tag, 0xA000_000C);
        crate::check_eq!(parsed.hard_link_group_id, 77);
        crate::check_eq!(parsed.stream_count, 4);
        crate::check_eq!(parsed.stream_hash, unnamed_hash);
        crate::check_eq!(
            crate::error::slice_get(&parsed.streams, 2)?.stream_name,
            "Zone"
        );

        let preset_hash = FileHash([0x55; 20]);
        let mut preset_entry = build_direntry("cmd.exe", None, 0x20, 0, preset_hash, 1);
        preset_entry.extend_from_slice(&s1);
        crate::check_eq!(
            DirectoryEntry::parse(&preset_entry)?.stream_hash,
            preset_hash
        );

        crate::check!(DirectoryEntry::parse(&[0u8; 4]).is_err());
        crate::check!(DirectoryEntry::parse(&50u64.to_le_bytes()).is_err());
        crate::check!(DirectoryEntry::parse(&120u64.to_le_bytes()).is_err());
        let mut bad_long_name = build_direntry("A", None, 0, 0, FileHash::default(), 0);
        crate::error::slice_copy(bad_long_name.as_mut(), 104..106, &500u16.to_le_bytes());
        crate::check!(DirectoryEntry::parse(&bad_long_name).is_err());
        let mut bad_short_name = build_direntry("", Some("S"), 0, 0, FileHash::default(), 0);
        crate::error::slice_copy(bad_short_name.as_mut(), 102..104, &500u16.to_le_bytes());
        crate::check!(DirectoryEntry::parse(&bad_short_name).is_err());
        let missing_stream = build_direntry("A", None, 0, 0, FileHash::default(), 1);
        crate::check!(DirectoryEntry::parse(&missing_stream).is_err());

        crate::check!(StreamEntry::parse(&[0u8; 4]).is_err());
        crate::check!(StreamEntry::parse(&20u64.to_le_bytes()).is_err());
        crate::check!(StreamEntry::parse(&80u64.to_le_bytes()).is_err());
        let mut bad_stream = vec![0u8; 40];
        crate::error::slice_copy(bad_stream.as_mut(), 0..8, &40u64.to_le_bytes());
        crate::error::slice_copy(bad_stream.as_mut(), 36..38, &100u16.to_le_bytes());
        crate::check!(StreamEntry::parse(&bad_stream).is_err());
        Ok(())
    }

    /// Verifies `find_directory_entry` tree traversal, 8.3 short-name matching, `SecurityData` alignment, and drive stripping.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid directory lookup fails.
    #[test]
    fn test_find_directory_entry_tree_traversal() -> Result<()> {
        let unnamed_hash = FileHash([0xAB; 20]);
        let notepad = build_direntry("notepad.exe", Some("NOTEPAD.EXE"), 0x20, 0, unnamed_hash, 0);
        let root_placeholder = build_direntry(
            "",
            None,
            FILE_ATTRIBUTE_DIRECTORY,
            0,
            FileHash::default(),
            0,
        );
        let win_offset = 8 + root_placeholder.len();
        let win_placeholder = build_direntry(
            "Windows",
            Some("WIN"),
            FILE_ATTRIBUTE_DIRECTORY,
            0,
            FileHash::default(),
            0,
        );
        let sys_offset = win_offset + win_placeholder.len() + 8;

        let mut meta = vec![0u8; 8];
        meta.extend_from_slice(&build_direntry(
            "",
            None,
            FILE_ATTRIBUTE_DIRECTORY,
            win_offset as u64,
            FileHash::default(),
            0,
        ));
        meta.extend_from_slice(&build_direntry(
            "Windows",
            Some("WIN"),
            FILE_ATTRIBUTE_DIRECTORY,
            sys_offset as u64,
            FileHash::default(),
            0,
        ));
        meta.extend_from_slice(&0u64.to_le_bytes());
        let other_file = build_direntry("boot.ini", None, 0x20, 0, FileHash([0x11; 20]), 0);
        meta.extend_from_slice(&other_file);
        meta.extend_from_slice(&notepad);
        meta.extend_from_slice(&0u64.to_le_bytes());

        let win_sep = char::from(0x5Cu8);
        crate::check_eq!(
            find_directory_entry(&meta, &win_sep.to_string())?.subdir_offset,
            win_offset as u64
        );
        let win_path = format!("C:{win_sep}.{win_sep}WIN{win_sep}notepad.exe");
        crate::check_eq!(
            find_directory_entry(&meta, &win_path)?.stream_hash,
            unnamed_hash
        );
        crate::check_eq!(
            find_directory_entry(&meta, "Windows/boot.ini")?.file_name,
            "boot.ini"
        );
        crate::check!(matches!(
            find_directory_entry(&meta, "1:/"),
            Err(MsiError::FileNotFound { .. })
        ));
        crate::check!(matches!(
            find_directory_entry(&meta, "Windows/../secret"),
            Err(MsiError::PathTraversal { .. })
        ));
        crate::check!(matches!(
            find_directory_entry(&meta, "Windows/missing.dll"),
            Err(MsiError::FileNotFound { .. })
        ));
        crate::check!(matches!(
            find_directory_entry(&meta, "Windows/boot.ini/child"),
            Err(MsiError::FileNotFound { .. })
        ));
        Ok(())
    }

    /// Verifies `find_directory_entry` error handling on aligned `SecurityData`, missing sentinels, out-of-bounds subdirs, and truncated metadata.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid root entry lookup fails.
    #[test]
    fn test_find_directory_entry_error_paths() -> Result<()> {
        let root_placeholder = build_direntry(
            "",
            None,
            FILE_ATTRIBUTE_DIRECTORY,
            0,
            FileHash::default(),
            0,
        );
        let win_offset = 8 + root_placeholder.len();
        let other_file = build_direntry("boot.ini", None, 0x20, 0, FileHash([0x11; 20]), 0);

        let mut meta_with_sec = Vec::new();
        meta_with_sec.extend_from_slice(&16u32.to_le_bytes());
        meta_with_sec.extend_from_slice(&1u32.to_le_bytes());
        meta_with_sec.extend_from_slice(&0u64.to_le_bytes());
        meta_with_sec.extend_from_slice(&root_placeholder);
        crate::check_eq!(
            find_directory_entry(&meta_with_sec, "")?.attributes,
            FILE_ATTRIBUTE_DIRECTORY
        );
        crate::check!(matches!(
            find_directory_entry(&meta_with_sec, "Windows/notepad.exe"),
            Err(MsiError::FileNotFound { .. })
        ));

        let mut meta_no_sentinel = vec![0u8; 8];
        meta_no_sentinel.extend_from_slice(&build_direntry(
            "",
            None,
            FILE_ATTRIBUTE_DIRECTORY,
            win_offset as u64,
            FileHash::default(),
            0,
        ));
        meta_no_sentinel.extend_from_slice(&other_file);
        crate::check!(matches!(
            find_directory_entry(&meta_no_sentinel, "missing.txt"),
            Err(MsiError::FileNotFound { .. })
        ));

        let mut meta_oob_subdir = vec![0u8; 8];
        meta_oob_subdir.extend_from_slice(&build_direntry(
            "",
            None,
            FILE_ATTRIBUTE_DIRECTORY,
            9999,
            FileHash::default(),
            0,
        ));
        crate::check!(matches!(
            find_directory_entry(&meta_oob_subdir, "any"),
            Err(MsiError::FileNotFound { .. })
        ));
        crate::check!(find_directory_entry(&[0u8; 4], "a").is_err());
        crate::check!(find_directory_entry(&[0u8; 8], "a").is_err());
        Ok(())
    }
}
