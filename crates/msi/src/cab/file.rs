//! Cabinet File Entry structures and MS-DOS date/time translation (`CFFILE`).

use crate::error::{MsiError, Result};

/// File is read-only.
pub const ATTR_READONLY: u16 = 0x0001;

/// File is hidden.
pub const ATTR_HIDDEN: u16 = 0x0002;

/// File is a system file.
pub const ATTR_SYSTEM: u16 = 0x0004;

/// File has been modified since last backup (Archive attribute).
pub const ATTR_ARCHIVE: u16 = 0x0020;

/// File should be run after extraction.
pub const ATTR_EXECUTE: u16 = 0x0040;

/// Filename string uses UTF-8 encoding instead of ASCII.
pub const ATTR_NAME_IS_UTF: u16 = 0x0080;

/// Legacy MS-DOS attribute constant for read-only.
pub const _A_RDONLY: u16 = ATTR_READONLY;

/// Legacy MS-DOS attribute constant for hidden.
pub const _A_HIDDEN: u16 = ATTR_HIDDEN;

/// Legacy MS-DOS attribute constant for system.
pub const _A_SYSTEM: u16 = ATTR_SYSTEM;

/// Legacy MS-DOS attribute constant for archive.
pub const _A_ARCH: u16 = ATTR_ARCHIVE;

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Checks whether a single path segment names a Windows DOS reserved device (`CON`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, etc.).
///
/// # Arguments
///
/// * `segment` - Individual path component without `/` or `\`.
///
/// # Returns
///
/// `true` if `segment` (ignoring extensions and trailing spaces/dots) matches a reserved device name.
fn is_windows_reserved_device_segment(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .trim_end_matches([' ', '.']);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Sanitized, canonicalized archive-relative path guaranteed free of directory traversal,
/// root prefixes, Windows drive designators, NUL bytes, and empty segments.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SafeRelativePath {
    /// Normalized forward-slash separated relative path (`a/b/c.txt`).
    normalized: String,
    /// Individual validated path segments (`["a", "b", "c.txt"]`).
    segments: Vec<String>,
}

impl SafeRelativePath {
    /// Parses and validates an untrusted archive or staging filename into a [`SafeRelativePath`].
    ///
    /// Backslashes (`\`) are normalized to forward slashes (`/`). Leading slashes, empty paths,
    /// NUL characters, `.` or `..` segments, and Windows drive prefixes (`C:`) are rejected.
    ///
    /// # Arguments
    ///
    /// * `raw` - Untrusted relative entry path from a cabinet, WIM, or INF manifest.
    ///
    /// # Returns
    ///
    /// Validated [`SafeRelativePath`] instance.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::PathTraversal`] if `raw` is empty, absolute, drive-prefixed,
    /// contains NUL bytes, or contains `.` / `..` / empty path segments.
    pub fn parse(raw: &str) -> Result<Self> {
        if raw.is_empty() {
            return Err(MsiError::PathTraversal {
                entry: raw.to_string(),
                reason: "path must not be empty".to_string(),
            });
        }
        if raw.contains('\0') {
            return Err(MsiError::PathTraversal {
                entry: raw.to_string(),
                reason: "path contains NUL byte".to_string(),
            });
        }
        if raw.starts_with('/') || raw.starts_with('\\') {
            return Err(MsiError::PathTraversal {
                entry: raw.to_string(),
                reason: "path must not be absolute".to_string(),
            });
        }
        let bytes = raw.as_bytes();
        if bytes.len() >= 2
            && crate::error::slice_get(bytes, 0)?.is_ascii_alphabetic()
            && bytes.get(1).copied().unwrap_or_default() == b':'
        {
            return Err(MsiError::PathTraversal {
                entry: raw.to_string(),
                reason: "path must not contain a Windows drive prefix".to_string(),
            });
        }

        let canonical = raw.replace('\\', "/");
        let mut segments = Vec::new();
        for part in canonical.split('/') {
            if part.is_empty() || part == "." || part == ".." || part.contains(':') {
                return Err(MsiError::PathTraversal {
                    entry: raw.to_string(),
                    reason: format!("disallowed path segment '{part}'"),
                });
            }
            if is_windows_reserved_device_segment(part) {
                return Err(MsiError::PathTraversal {
                    entry: raw.to_string(),
                    reason: format!("Windows reserved device name '{part}'"),
                });
            }
            segments.push(part.to_string());
        }

        Ok(Self {
            normalized: segments.join("/"),
            segments,
        })
    }

    /// Returns the normalized forward-slash relative path string.
    ///
    /// # Returns
    ///
    /// Normalized relative path slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.normalized
    }

    /// Returns the validated individual path segments.
    ///
    /// # Returns
    ///
    /// Slice of path component strings.
    #[must_use]
    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    /// Safely resolves and writes `data` beneath `dest_root`, creating intermediate directories
    /// while rejecting any pre-existing symlink along parent components or the target path.
    ///
    /// # Arguments
    ///
    /// * `dest_root` - Trusted destination root directory on disk.
    /// * `data` - File payload bytes to write.
    ///
    /// # Returns
    ///
    /// Full destination [`PathBuf`] written on disk.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::PathTraversal`] if an intermediate or target component is a symlink,
    /// or [`MsiError::Io`] if directory creation or file writing fails.
    pub fn write_under(&self, dest_root: &Path, data: &[u8]) -> Result<PathBuf> {
        fs::create_dir_all(dest_root)?;
        if fs::symlink_metadata(dest_root)?.file_type().is_symlink() {
            return Err(MsiError::PathTraversal {
                entry: self.normalized.clone(),
                reason: "destination root is a symbolic link".to_string(),
            });
        }

        let mut current = dest_root.to_path_buf();
        let parent_count = self.segments.len().saturating_sub(1);
        for seg in self.segments.get(..parent_count).unwrap_or_default() {
            current.push(seg);
            match fs::symlink_metadata(&current) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        return Err(MsiError::PathTraversal {
                            entry: self.normalized.clone(),
                            reason: format!("intermediate component '{seg}' is a symbolic link"),
                        });
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    fs::create_dir_all(&current)?;
                }
                Err(e) => return Err(MsiError::from(e)),
            }
        }

        current.push(crate::error::slice_get(&self.segments, parent_count)?);
        if let Ok(meta) = fs::symlink_metadata(&current) {
            if meta.file_type().is_symlink() {
                return Err(MsiError::PathTraversal {
                    entry: self.normalized.clone(),
                    reason: "target destination path is a symbolic link".to_string(),
                });
            }
        }

        fs::write(&current, data)?;
        Ok(current)
    }
}

impl fmt::Display for SafeRelativePath {
    /// Formats this [`SafeRelativePath`] using forward-slash separators.
    ///
    /// # Arguments
    ///
    /// * `f` - Standard formatter sink.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating formatting outcome.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.normalized)
    }
}

/// Strongly typed file sequence number, enforcing 1-based indexing as mandated by Windows Installer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileSequence(pub u32);

impl FileSequence {
    /// Creates a new [`FileSequence`].
    ///
    /// # Arguments
    ///
    /// * `value` - 1-based cabinet media sequence number.
    ///
    /// # Returns
    ///
    /// Validated 1-based [`FileSequence`] instance.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `value` is `0`.
    pub fn new(value: u32) -> Result<Self> {
        if value == 0 {
            return Err(MsiError::InvalidArgument {
                argument: "value".to_string(),
                reason: "File sequence must be 1-based (cannot be 0)".to_string(),
            });
        }
        Ok(Self(value))
    }

    /// Returns the raw 1-based sequence number.
    ///
    /// # Returns
    ///
    /// Underlying 1-based `u32` file sequence index.
    #[must_use]
    pub const fn as_u32(&self) -> u32 {
        self.0
    }
}

impl fmt::Display for FileSequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileSeq({})", self.0)
    }
}

/// Legacy MS-DOS attribute constant for execute.
pub const _A_EXEC: u16 = ATTR_EXECUTE;

/// Legacy MS-DOS attribute constant for UTF-8 filename.
pub const _A_NAME_IS_UTF: u16 = ATTR_NAME_IS_UTF;

/// Special folder index indicating file is continued from previous cabinet (`0xFFFD`).
pub const IFOLDER_PREV: u16 = 0xFFFD;

/// Special folder index indicating file is continued into next cabinet (`0xFFFE`).
pub const IFOLDER_NEXT: u16 = 0xFFFE;

/// Special folder index indicating file spans previous, current, and next cabinets (`0xFFFF`).
pub const IFOLDER_SPANS: u16 = 0xFFFF;

/// Folder location or continuation status of a file within a cabinet set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderIndex {
    /// File resides in the folder with the specified zero-based index.
    Index(u16),
    /// File is continued from the previous cabinet.
    ContinuedFromPrev,
    /// File is continued into the next cabinet.
    ContinuedToNext,
    /// File spans both previous and next cabinets.
    SpansBoth,
}

impl FolderIndex {
    /// Parses a [`FolderIndex`] from a raw 16-bit integer.
    ///
    /// # Arguments
    ///
    /// * `val` - 16-bit folder index integer from `CFFILE`.
    ///
    /// # Returns
    ///
    /// A parsed [`FolderIndex`].
    #[must_use]
    pub const fn from_u16(val: u16) -> Self {
        match val {
            IFOLDER_PREV => Self::ContinuedFromPrev,
            IFOLDER_NEXT => Self::ContinuedToNext,
            IFOLDER_SPANS => Self::SpansBoth,
            other => Self::Index(other),
        }
    }

    /// Converts this [`FolderIndex`] to its 16-bit integer representation.
    ///
    /// # Returns
    ///
    /// The raw 16-bit folder index.
    #[must_use]
    pub const fn to_u16(self) -> u16 {
        match self {
            Self::ContinuedFromPrev => IFOLDER_PREV,
            Self::ContinuedToNext => IFOLDER_NEXT,
            Self::SpansBoth => IFOLDER_SPANS,
            Self::Index(idx) => idx,
        }
    }
}

/// MS-DOS file attributes bitmask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileAttributes(pub u16);

impl FileAttributes {
    /// Creates a new [`FileAttributes`] bitmask.
    ///
    /// # Arguments
    ///
    /// * `bits` - Raw 16-bit attributes.
    ///
    /// # Returns
    ///
    /// A new [`FileAttributes`].
    #[must_use]
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    /// Returns the raw 16-bit attribute integer.
    ///
    /// # Returns
    ///
    /// Raw integer attributes.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Returns `true` if read-only attribute is set.
    ///
    /// # Returns
    ///
    /// `true` if `ATTR_READONLY` (`0x01`) is set, `false` otherwise.
    #[must_use]
    pub const fn is_read_only(self) -> bool {
        (self.0 & ATTR_READONLY) != 0
    }

    /// Returns `true` if hidden attribute is set.
    ///
    /// # Returns
    ///
    /// `true` if `ATTR_HIDDEN` (`0x02`) is set, `false` otherwise.
    #[must_use]
    pub const fn is_hidden(self) -> bool {
        (self.0 & ATTR_HIDDEN) != 0
    }

    /// Returns `true` if system attribute is set.
    ///
    /// # Returns
    ///
    /// `true` if `ATTR_SYSTEM` (`0x04`) is set, `false` otherwise.
    #[must_use]
    pub const fn is_system(self) -> bool {
        (self.0 & ATTR_SYSTEM) != 0
    }

    /// Returns `true` if archive attribute is set.
    ///
    /// # Returns
    ///
    /// `true` if `ATTR_ARCHIVE` (`0x20`) is set, `false` otherwise.
    #[must_use]
    pub const fn is_archive(self) -> bool {
        (self.0 & ATTR_ARCHIVE) != 0
    }

    /// Returns `true` if execute-after-extract attribute is set.
    ///
    /// # Returns
    ///
    /// `true` if `ATTR_EXECUTE` (`0x40`) is set, `false` otherwise.
    #[must_use]
    pub const fn is_exec(self) -> bool {
        (self.0 & ATTR_EXECUTE) != 0
    }

    /// Returns `true` if the filename is encoded in UTF-8.
    ///
    /// # Returns
    ///
    /// `true` if `ATTR_NAME_IS_UTF` (`0x80`) is set, `false` otherwise.
    #[must_use]
    pub const fn is_utf8_name(self) -> bool {
        (self.0 & ATTR_NAME_IS_UTF) != 0
    }
}

/// Encodes a calendar date into MS-DOS 16-bit date format.
///
/// Format: `(year - 1980) << 9 | month << 5 | day`.
///
/// # Arguments
///
/// * `year` - Year (1980..=2107).
/// * `month` - Month (1..=12).
/// * `day` - Day of month (1..=31).
///
/// # Returns
///
/// 16-bit packed MS-DOS date.
#[must_use]
pub const fn encode_dos_date(year: u16, month: u8, day: u8) -> u16 {
    let y = year.saturating_sub(1980);
    ((y & 0x7F) << 9) | (((month as u16) & 0x0F) << 5) | ((day as u16) & 0x1F)
}

/// Decodes an MS-DOS 16-bit date into `(year, month, day)`.
///
/// # Arguments
///
/// * `val` - 16-bit packed MS-DOS date.
///
/// # Returns
///
/// A tuple containing `(year, month, day)`.
#[must_use]
pub const fn decode_dos_date(val: u16) -> (u16, u8, u8) {
    let year = ((val >> 9) & 0x7F).saturating_add(1980);
    let month = ((val >> 5) & 0x0F) as u8;
    let day = (val & 0x1F) as u8;
    (year, month, day)
}

/// Encodes a wall-clock time into MS-DOS 16-bit time format.
///
/// Format: `hour << 11 | minute << 5 | (second / 2)`.
///
/// # Arguments
///
/// * `hour` - Hour (0..=23).
/// * `minute` - Minute (0..=59).
/// * `second` - Second (0..=59).
///
/// # Returns
///
/// 16-bit packed MS-DOS time.
#[must_use]
pub const fn encode_dos_time(hour: u8, minute: u8, second: u8) -> u16 {
    (((hour as u16) & 0x1F) << 11)
        | (((minute as u16) & 0x3F) << 5)
        | (((second as u16) / 2) & 0x1F)
}

/// Decodes an MS-DOS 16-bit time into `(hour, minute, second)`.
///
/// # Arguments
///
/// * `val` - 16-bit packed MS-DOS time.
///
/// # Returns
///
/// A tuple containing `(hour, minute, second)`.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "Bounded binary format or domain value fits within target integer width"
)]
pub const fn decode_dos_time(val: u16) -> (u8, u8, u8) {
    let hour = ((val >> 11) & 0x1F) as u8;
    let minute = ((val >> 5) & 0x3F) as u8;
    let second = (val & 0x1F).saturating_mul(2) as u8;
    (hour, minute, second)
}

/// Parsed Cabinet file entry structure (`CFFILE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfFile {
    /// Uncompressed file size in bytes.
    pub file_size: u32,
    /// Uncompressed byte offset within the folder.
    pub folder_offset: u32,
    /// Folder location or continuation status.
    pub folder_index: FolderIndex,
    /// MS-DOS packed date.
    pub date: u16,
    /// MS-DOS packed time.
    pub time: u16,
    /// File attributes bitmask.
    pub attributes: FileAttributes,
    /// Null-terminated filename.
    pub filename: String,
}

impl Default for CfFile {
    fn default() -> Self {
        Self::new("", 0)
    }
}

impl CfFile {
    /// Creates a new [`CfFile`].
    ///
    /// # Arguments
    ///
    /// * `filename` - Name of the file.
    /// * `file_size` - Uncompressed size in bytes.
    ///
    /// # Returns
    ///
    /// An initialized [`CfFile`].
    #[must_use]
    pub fn new(filename: impl Into<String>, file_size: u32) -> Self {
        Self {
            file_size,
            folder_offset: 0,
            folder_index: FolderIndex::Index(0),
            date: encode_dos_date(2026, 1, 1),
            time: encode_dos_time(12, 0, 0),
            attributes: FileAttributes::from_bits(ATTR_ARCHIVE | ATTR_NAME_IS_UTF),
            filename: filename.into(),
        }
    }

    /// Parses a [`CfFile`] from raw bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Slice containing at least 16 bytes plus null-terminated filename.
    ///
    /// # Returns
    ///
    /// A tuple containing `(file, bytes_consumed)`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidCabData`] if the entry is truncated or filename is unterminated.
    pub fn parse(bytes: &[u8]) -> Result<(Self, usize)> {
        if bytes.len() < 16 {
            return Err(MsiError::InvalidCabData {
                reason: format!("file structure too short: {} bytes (min 16)", bytes.len()),
            });
        }

        let file_size = crate::error::read_u32_le(bytes, 0);
        let folder_offset = crate::error::read_u32_le(bytes, 4);
        let raw_folder = crate::error::read_u16_le(bytes, 8);
        let folder_index = FolderIndex::from_u16(raw_folder);
        let date = crate::error::read_u16_le(bytes, 10);
        let time = crate::error::read_u16_le(bytes, 12);
        let raw_attribs = crate::error::read_u16_le(bytes, 14);
        let attributes = FileAttributes::from_bits(raw_attribs);

        let Some(pos) = bytes
            .get(16..)
            .unwrap_or_default()
            .iter()
            .position(|&b| b == 0)
        else {
            return Err(MsiError::InvalidCabData {
                reason: "unterminated filename in file structure".to_string(),
            });
        };

        let end = pos.saturating_add(16);
        let filename = String::from_utf8_lossy(bytes.get(16..end).unwrap_or_default()).to_string();
        let cursor = end.saturating_add(1); // consume null byte

        Ok((
            Self {
                file_size,
                folder_offset,
                folder_index,
                date,
                time,
                attributes,
                filename,
            },
            cursor,
        ))
    }

    /// Serializes this [`CfFile`] into binary format.
    ///
    /// # Returns
    ///
    /// Byte vector containing the serialized file structure.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(self.filename.len().saturating_add(16).saturating_add(1));
        buf.extend_from_slice(&self.file_size.to_le_bytes());
        buf.extend_from_slice(&self.folder_offset.to_le_bytes());
        buf.extend_from_slice(&self.folder_index.to_u16().to_le_bytes());
        buf.extend_from_slice(&self.date.to_le_bytes());
        buf.extend_from_slice(&self.time.to_le_bytes());
        buf.extend_from_slice(&self.attributes.bits().to_le_bytes());
        buf.extend_from_slice(self.filename.as_bytes());
        buf.push(0); // Null terminator
        buf
    }
}

#[cfg(test)]
/// Unit tests.
mod tests {
    use super::*;

    /// Verifies 1-based [`FileSequence`] construction and zero rejection.
    #[test]
    fn test_file_sequence() -> Result<()> {
        let seq = FileSequence::new(1)?;
        crate::check_eq!(seq.as_u32(), 1);
        crate::check_eq!(format!("{seq}"), "FileSeq(1)");

        let err = FileSequence::new(0);
        crate::check!(matches!(err, Err(MsiError::InvalidArgument { .. })));
        Ok(())
    }

    /// Verifies [`SafeRelativePath::parse`] accepts nested relative paths and rejects all traversal vectors.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid relative paths fail to parse.
    #[test]
    fn test_safe_relative_path_parse() -> Result<()> {
        crate::check_eq!(SafeRelativePath::parse("a")?.as_str(), "a");
        let nested = SafeRelativePath::parse(r"sub\dir/file.txt")?;
        crate::check_eq!(nested.as_str(), "sub/dir/file.txt");
        crate::check_eq!(nested.segments(), &["sub", "dir", "file.txt"]);
        crate::check_eq!(format!("{nested}"), "sub/dir/file.txt");

        for bad in [
            "",
            "bad\0name.txt",
            "/etc/passwd",
            r"\Windows\System32\cmd.exe",
            r"C:\evil.dll",
            "D:relative.dll",
            "../outside.txt",
            "a/../../outside.txt",
            "./dot.txt",
            "a//b.txt",
            "sub/C:stream.txt",
        ] {
            crate::check!(
                matches!(
                    SafeRelativePath::parse(bad),
                    Err(MsiError::PathTraversal { .. })
                ),
                "expected PathTraversal for '{bad}'"
            );
        }
        Ok(())
    }

    /// Verifies [`SafeRelativePath::write_under`] creates subdirectories and blocks symlink escapes and file-as-directory collisions.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if temporary directory setup or valid extraction fails.
    #[test]
    fn test_safe_relative_path_write_under() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("extract_root");

        let safe = SafeRelativePath::parse(r"nested\leaf\hello.txt")?;
        let written = safe.write_under(&root, b"payload-1")?;
        crate::check_eq!(fs::read(&written)?, b"payload-1");
        let written_again = safe.write_under(&root, b"payload-2")?;
        crate::check_eq!(fs::read(&written_again)?, b"payload-2");

        // Regular file blocking intermediate directory (`ENOTDIR` on `nested_file/sub`)
        let file_blocker_root = tmp.path().join("blocker_root");
        fs::create_dir_all(&file_blocker_root)?;
        fs::write(file_blocker_root.join("blocker"), b"file")?;
        let blocked_child = SafeRelativePath::parse("blocker/sub/item.txt")?;
        crate::check!(blocked_child.write_under(&file_blocker_root, b"x").is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let outside = root.join("outside_target");
            fs::create_dir_all(&outside)?;

            // 1. Symlinked destination root is rejected
            let symlink_root = root.join("symlink_root");
            symlink(&outside, &symlink_root)?;
            crate::check!(matches!(
                safe.write_under(&symlink_root, b"blocked"),
                Err(MsiError::PathTraversal { .. })
            ));

            // 2. Symlinked intermediate directory is rejected
            let sym_parent_root = root.join("sym_parent_root");
            fs::create_dir_all(&sym_parent_root)?;
            symlink(&outside, sym_parent_root.join("nested"))?;
            crate::check!(matches!(
                safe.write_under(&sym_parent_root, b"blocked"),
                Err(MsiError::PathTraversal { .. })
            ));

            // 3. Symlinked leaf target file is rejected
            let outside_file = outside.join("secret.txt");
            fs::write(&outside_file, b"original")?;
            let sym_leaf_root = root.join("sym_leaf_root");
            fs::create_dir_all(sym_leaf_root.join("nested/leaf"))?;
            symlink(&outside_file, sym_leaf_root.join("nested/leaf/hello.txt"))?;
            crate::check!(matches!(
                safe.write_under(&sym_leaf_root, b"overwrite"),
                Err(MsiError::PathTraversal { .. })
            ));
            crate::check_eq!(fs::read(&outside_file)?, b"original");
        }

        // Propagates I/O error when intermediate segment is a regular file blocking mkdir
        let blocked_root = root.join("blocked_root");
        fs::create_dir_all(&blocked_root)?;
        fs::write(blocked_root.join("nested"), b"regular-file")?;
        crate::check!(matches!(
            safe.write_under(&blocked_root, b"fail"),
            Err(MsiError::Io(_))
        ));

        fs::remove_dir_all(&root)?;
        Ok(())
    }

    /// Tests MS-DOS date and time encoding and decoding roundtrip.
    #[test]
    fn test_dos_date_time() {
        let date = encode_dos_date(2026, 9, 18);
        assert_eq!(decode_dos_date(date), (2026, 9, 18));

        // Year before 1980 clamps to 1980
        assert_eq!(decode_dos_date(encode_dos_date(1975, 1, 1)), (1980, 1, 1));

        let time = encode_dos_time(14, 30, 44);
        assert_eq!(decode_dos_time(time), (14, 30, 44));
    }

    /// Tests [`FolderIndex`] variants and conversions.
    #[test]
    fn test_folder_index() {
        assert_eq!(FolderIndex::from_u16(0), FolderIndex::Index(0));
        assert_eq!(FolderIndex::Index(0).to_u16(), 0);

        assert_eq!(FolderIndex::from_u16(42), FolderIndex::Index(42));
        assert_eq!(FolderIndex::Index(42).to_u16(), 42);

        assert_eq!(
            FolderIndex::from_u16(IFOLDER_PREV),
            FolderIndex::ContinuedFromPrev
        );
        assert_eq!(FolderIndex::ContinuedFromPrev.to_u16(), IFOLDER_PREV);

        assert_eq!(
            FolderIndex::from_u16(IFOLDER_NEXT),
            FolderIndex::ContinuedToNext
        );
        assert_eq!(FolderIndex::ContinuedToNext.to_u16(), IFOLDER_NEXT);

        assert_eq!(FolderIndex::from_u16(IFOLDER_SPANS), FolderIndex::SpansBoth);
        assert_eq!(FolderIndex::SpansBoth.to_u16(), IFOLDER_SPANS);
    }

    /// Tests [`FileAttributes`] bit flags.
    #[test]
    fn test_file_attributes() {
        assert_eq!(CfFile::default().file_size, 0);
        let attr = FileAttributes::from_bits(
            ATTR_READONLY
                | ATTR_HIDDEN
                | ATTR_SYSTEM
                | ATTR_ARCHIVE
                | ATTR_EXECUTE
                | ATTR_NAME_IS_UTF,
        );
        assert!(attr.is_read_only());
        assert!(attr.is_hidden());
        assert!(attr.is_system());
        assert!(attr.is_archive());
        assert!(attr.is_exec());
        assert!(attr.is_utf8_name());
        assert_eq!(attr.bits(), 0x00E7);
    }

    /// Tests [`CfFile`] serialization and parsing roundtrip.
    #[test]
    fn test_cf_file_roundtrip() {
        let mut file = CfFile::new("sample.txt", 1024);
        file.folder_offset = 256;
        file.folder_index = FolderIndex::Index(1);

        let bytes = file.to_bytes();
        let parsed_res = CfFile::parse(&bytes);
        assert_eq!(parsed_res, Ok((file, bytes.len())));

        // Truncated structure (< 16 bytes)
        assert!(CfFile::parse(bytes.get(0..15).unwrap_or_default()).is_err());

        // Unterminated filename (remove null byte)
        assert!(CfFile::parse(bytes.get(0..bytes.len() - 1).unwrap_or_default()).is_err());
    }

    /// Verifies [`SafeRelativePath::parse`] rejects Windows reserved device names.
    #[test]
    fn test_safe_relative_path_reserved_devices() {
        for bad in [
            "CON", "con.txt", "sub/NUL", "PRN.log", "aux", "COM1.dat", "LPT9",
        ] {
            assert!(matches!(
                SafeRelativePath::parse(bad),
                Err(MsiError::PathTraversal { .. })
            ));
        }
        assert!(SafeRelativePath::parse("sub/CONFIG.txt").is_ok());
    }
}
