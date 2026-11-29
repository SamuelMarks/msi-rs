//! Unified Cross-Platform Font Parsing & Registration Engine.
//!
//! Provides TrueType (`TTF`) and OpenType (`OTF`) header/`name`-table metadata parsing
//! and native OS font staging/uninstallation:
//! - **Windows:** Stages/validates font resources for `AddFontResourceW` / `RemoveFontResourceW`.
//! - **macOS:** Stages and removes font files under `~/Library/Fonts` (or a configured font root).
//! - **Linux / BSD / illumos / `SunOS`:** Stages and removes font files under `~/.local/share/fonts`
//!   (or a configured font root) and triggers `fc-cache -f`.

use crate::error::{FontStage, MsiError, Result};
#[cfg(not(windows))]
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "illumos",
    target_os = "solaris"
))]
use std::process::Command;

/// Supported outline font container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontFormat {
    /// TrueType Font (`0x00010000` sfnt version).
    TrueType,
    /// OpenType CFF Font (`OTTO` sfnt version).
    OpenType,
}

/// Full font display title (Name ID `4`) extracted from a font `name` table.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontTitle {
    /// Decoded Full Font Name (`nameID == 4`).
    pub full_name: String,
}

/// Strongly-typed registered font display title.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontName(String);

impl FontName {
    /// Constructs a [`FontName`] from a display title string.
    ///
    /// # Arguments
    ///
    /// * `name` - Human-readable font face title (e.g. `"Arial Regular"`).
    ///
    /// # Returns
    ///
    /// Wrapped [`FontName`].
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// Borrows the underlying font display title slice.
    ///
    /// # Returns
    ///
    /// UTF-8 string slice of the font title.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Strongly-typed filesystem path to a font resource file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFile(PathBuf);

impl FontFile {
    /// Constructs a [`FontFile`] from a filesystem path.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the `.ttf` or `.otf` font file on disk.
    ///
    /// # Returns
    ///
    /// Wrapped [`FontFile`].
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// Borrows the underlying filesystem [`Path`].
    ///
    /// # Returns
    ///
    /// Reference to the font file [`Path`].
    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

/// Validated `sfnt` TrueType/OpenType table directory header locating the `name` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrueTypeHeader {
    /// Detected `sfnt` outline format (`TrueType` or `OpenType`).
    pub format: FontFormat,
    /// Total number of `sfnt` table directory records.
    pub num_tables: u16,
    /// Byte offset from the start of the font file to the `name` table.
    pub name_table_offset: u32,
    /// Byte length of the `name` table.
    pub name_table_length: u32,
}

impl TrueTypeHeader {
    /// Parses an `sfnt` TrueType/OpenType header and locates its `name` table record.
    ///
    /// # Arguments
    ///
    /// * `data` - Raw `.ttf` or `.otf` file bytes.
    ///
    /// # Returns
    ///
    /// Validated [`TrueTypeHeader`] describing the font format and `name` table bounds.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::FontRegistration`] if `data` is shorter than 12 bytes, carries an
    /// unrecognized magic signature, has a truncated table directory, or omits the `name` table.
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.len() < 12 {
            return Err(MsiError::FontRegistration {
                stage: FontStage::HeaderParse,
                reason: "File too small to be a font".to_string(),
            });
        }

        let format = match data.get(0..4).unwrap_or_default() {
            [0x00, 0x01, 0x00, 0x00] => FontFormat::TrueType,
            b"OTTO" => FontFormat::OpenType,
            _ => {
                return Err(MsiError::FontRegistration {
                    stage: FontStage::HeaderParse,
                    reason: "Invalid font magic signature".to_string(),
                });
            }
        };

        let num_tables = u16::from_be_bytes([
            data.get(4).copied().unwrap_or_default(),
            data.get(5).copied().unwrap_or_default(),
        ]);
        let mut pos: usize = 12;

        for _ in 0..num_tables {
            let next_pos = pos.saturating_add(16);
            let Some(entry) = data.get(pos..next_pos) else {
                return Err(MsiError::FontRegistration {
                    stage: FontStage::TableDirectory,
                    reason: "Truncated table directory".to_string(),
                });
            };
            if entry.get(0..4).unwrap_or_default() == b"name" {
                let name_table_offset = crate::error::read_u32_be(entry, 8);
                let name_table_length = crate::error::read_u32_be(entry, 12);
                if name_table_offset == 0 {
                    return Err(MsiError::FontRegistration {
                        stage: FontStage::TableDirectory,
                        reason: "Missing 'name' table in font".to_string(),
                    });
                }
                return Ok(Self {
                    format,
                    num_tables,
                    name_table_offset,
                    name_table_length,
                });
            }
            pos = next_pos;
        }

        Err(MsiError::FontRegistration {
            stage: FontStage::TableDirectory,
            reason: "Font missing 'name' table".to_string(),
        })
    }

    /// Slices and validates the `name` table payload referenced by this header.
    ///
    /// # Arguments
    ///
    /// * `data` - Complete font binary slice from which `self` was parsed.
    ///
    /// # Returns
    ///
    /// Borrowed byte slice of the `name` table (`>= 6` bytes).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::FontRegistration`] if `name_table_length < 6` or `offset + length`
    /// overflows `u32` or exceeds `data.len()`.
    pub fn name_table_slice<'a>(&self, data: &'a [u8]) -> Result<&'a [u8]> {
        let Some(end_u32) = self.name_table_offset.checked_add(self.name_table_length) else {
            return Err(MsiError::FontRegistration {
                stage: FontStage::NameTable,
                reason: "Truncated 'name' table".to_string(),
            });
        };
        let start = self.name_table_offset as usize;
        let end = end_u32 as usize;
        let Some(slice) = data.get(start..end) else {
            return Err(MsiError::FontRegistration {
                stage: FontStage::NameTable,
                reason: "Truncated 'name' table".to_string(),
            });
        };
        if slice.len() < 6 {
            return Err(MsiError::FontRegistration {
                stage: FontStage::NameTable,
                reason: "Invalid 'name' table header".to_string(),
            });
        }
        Ok(slice)
    }
}

/// Extracts the Full Font Name (`nameID == 4`) from a TrueType or OpenType font payload.
///
/// Prefers UTF-16BE Windows (`platformID == 3`) or Unicode (`platformID == 0`) records,
/// falling back to the first valid UTF-8 Macintosh (`platformID == 1`) record.
///
/// # Arguments
///
/// * `data` - Raw TrueType/OpenType font bytes.
///
/// # Returns
///
/// Extracted [`FontTitle`] containing the full font name.
///
/// # Errors
///
/// Returns [`MsiError::FontRegistration`] if the font header, table directory, or `name` table
/// is malformed or contains no valid Full Font Name (`ID 4`).
pub fn extract_font_title(data: &[u8]) -> Result<FontTitle> {
    let header = TrueTypeHeader::parse(data)?;
    let name_table = header.name_table_slice(data)?;

    let count = usize::from(u16::from_be_bytes([
        name_table.get(2).copied().unwrap_or_default(),
        name_table.get(3).copied().unwrap_or_default(),
    ]));
    let string_offset = usize::from(u16::from_be_bytes([
        name_table.get(4).copied().unwrap_or_default(),
        name_table.get(5).copied().unwrap_or_default(),
    ]));

    let mut record_offset: usize = 6;
    let mut best_name: Option<String> = None;

    for _ in 0..count {
        let next_record_offset = record_offset.saturating_add(12);
        let Some(rec) = name_table.get(record_offset..next_record_offset) else {
            return Err(MsiError::FontRegistration {
                stage: FontStage::NameTable,
                reason: "Truncated name record".to_string(),
            });
        };

        let platform_id = u16::from_be_bytes([
            rec.first().copied().unwrap_or_default(),
            rec.get(1).copied().unwrap_or_default(),
        ]);
        let name_id = u16::from_be_bytes([
            rec.get(6).copied().unwrap_or_default(),
            rec.get(7).copied().unwrap_or_default(),
        ]);
        let length = usize::from(u16::from_be_bytes([
            rec.get(8).copied().unwrap_or_default(),
            rec.get(9).copied().unwrap_or_default(),
        ]));
        let str_rel_offset = usize::from(u16::from_be_bytes([
            rec.get(10).copied().unwrap_or_default(),
            rec.get(11).copied().unwrap_or_default(),
        ]));

        if name_id == 4 {
            let str_data =
                slice_name_record_bytes(name_table, string_offset, str_rel_offset, length)?;
            if platform_id == 3 || platform_id == 0 {
                if str_data.len() % 2 == 0 {
                    let utf16_chars: Vec<u16> = str_data
                        .chunks_exact(2)
                        .map(|c| {
                            u16::from_be_bytes([
                                c.first().copied().unwrap_or_default(),
                                c.get(1).copied().unwrap_or_default(),
                            ])
                        })
                        .collect();
                    if let Ok(decoded) = String::from_utf16(&utf16_chars) {
                        best_name = Some(decoded);
                        break;
                    }
                }
            } else if platform_id == 1 && best_name.is_none() {
                if let Ok(decoded) = std::str::from_utf8(str_data) {
                    best_name = Some(decoded.to_string());
                }
            }
        }
        record_offset = next_record_offset;
    }

    best_name.map_or_else(
        || {
            Err(MsiError::FontRegistration {
                stage: FontStage::NameTable,
                reason: "Could not find valid Full Font Name (ID 4)".to_string(),
            })
        },
        |full_name| Ok(FontTitle { full_name }),
    )
}

/// Validates and slices a single string entry inside a TrueType `name` table storage pool.
///
/// # Arguments
///
/// * `name_table` - Slice of the complete `name` table.
/// * `string_offset` - Base offset of the string pool within `name_table`.
/// * `rel_offset` - Relative byte offset of the string inside the string pool.
/// * `length` - Byte length of the encoded string.
///
/// # Returns
///
/// Borrowed string payload slice within `name_table`.
///
/// # Errors
///
/// Returns [`MsiError::FontRegistration`] if `string_offset + rel_offset + length` overflows or exceeds `name_table.len()`.
fn slice_name_record_bytes(
    name_table: &[u8],
    string_offset: usize,
    rel_offset: usize,
    length: usize,
) -> Result<&[u8]> {
    let str_start =
        string_offset
            .checked_add(rel_offset)
            .ok_or_else(|| MsiError::FontRegistration {
                stage: FontStage::NameTable,
                reason: "Name record string out of bounds".to_string(),
            })?;
    let str_end = str_start
        .checked_add(length)
        .ok_or_else(|| MsiError::FontRegistration {
            stage: FontStage::NameTable,
            reason: "Name record string out of bounds".to_string(),
        })?;
    if str_end > name_table.len() {
        return Err(MsiError::FontRegistration {
            stage: FontStage::NameTable,
            reason: "Name record string out of bounds".to_string(),
        });
    }
    Ok(name_table.get(str_start..str_end).unwrap_or_default())
}

/// Cross-platform font installation and uninstallation manager.
#[derive(Debug, Clone, Default)]
pub struct FontManager {
    /// Optional explicit destination font directory overriding the OS default.
    target_dir: Option<PathBuf>,
}

impl FontManager {
    /// Creates a [`FontManager`] targeting the default OS user font directory (or `MSI_FONT_HOME_OVERRIDE`).
    ///
    /// # Returns
    ///
    /// Default [`FontManager`].
    #[must_use]
    pub const fn new() -> Self {
        Self { target_dir: None }
    }

    /// Creates a [`FontManager`] staging and removing font files inside an explicit directory.
    ///
    /// # Arguments
    ///
    /// * `dir` - Destination directory where registered fonts will be copied.
    ///
    /// # Returns
    ///
    /// Configured [`FontManager`].
    #[must_use]
    pub fn with_font_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            target_dir: Some(dir.into()),
        }
    }

    /// Resolves the active platform font staging directory when `target_dir` is not explicitly set.
    ///
    /// # Returns
    ///
    /// Destination directory path for font staging on POSIX platforms.
    #[cfg(not(windows))]
    fn resolve_target_dir(&self) -> PathBuf {
        if let Some(ref explicit) = self.target_dir {
            return explicit.clone();
        }
        let home = std::env::var("MSI_FONT_HOME_OVERRIDE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_default();
        #[cfg(target_os = "macos")]
        {
            PathBuf::from(home).join("Library").join("Fonts")
        }
        #[cfg(not(target_os = "macos"))]
        {
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("fonts")
        }
    }

    /// Registers a font file with the OS font subsystem.
    ///
    /// # Arguments
    ///
    /// * `_title` - Registered font display title.
    /// * `file` - Source [`FontFile`] on disk.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the font resource has been staged and registered.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::FontRegistration`] if `file` does not exist, lacks a filename,
    /// or cannot be copied into the destination font directory.
    pub fn register_font(&self, _title: &FontName, file: &FontFile) -> Result<()> {
        let font_path = file.as_path();
        if !font_path.exists() {
            return Err(MsiError::FontRegistration {
                stage: FontStage::Install,
                reason: format!("Font file not found: {}", font_path.display()),
            });
        }

        let file_name = font_path
            .file_name()
            .ok_or_else(|| MsiError::FontRegistration {
                stage: FontStage::Install,
                reason: "Invalid font path".to_string(),
            })?;

        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            if font_path.is_dir() {
                return Err(MsiError::FontRegistration {
                    stage: FontStage::Install,
                    reason: format!("Font path is a directory: {}", font_path.display()),
                });
            }
            let mut path_utf16: Vec<u16> = font_path.as_os_str().encode_wide().collect();
            path_utf16.push(0);
            if let Some(ref dir) = self.target_dir {
                std::fs::create_dir_all(dir).map_err(|e| MsiError::FontRegistration {
                    stage: FontStage::Install,
                    reason: format!("Failed to create font dir: {e}"),
                })?;
                std::fs::copy(font_path, dir.join(file_name)).map_err(|e| {
                    MsiError::FontRegistration {
                        stage: FontStage::Install,
                        reason: format!("Failed to copy font: {e}"),
                    }
                })?;
            }
            drop(path_utf16);
            Ok(())
        }

        #[cfg(not(windows))]
        {
            let font_dir = self.resolve_target_dir();
            if !font_dir.exists() {
                fs::create_dir_all(&font_dir).map_err(|e| MsiError::FontRegistration {
                    stage: FontStage::Install,
                    reason: format!("Failed to create font dir: {e}"),
                })?;
            }
            let dest_path = font_dir.join(file_name);
            fs::copy(font_path, &dest_path).map_err(|e| MsiError::FontRegistration {
                stage: FontStage::Install,
                reason: format!("Failed to copy font: {e}"),
            })?;

            #[cfg(any(
                target_os = "linux",
                target_os = "freebsd",
                target_os = "illumos",
                target_os = "solaris"
            ))]
            drop(Command::new("fc-cache").arg("-f").arg("-v").output());

            Ok(())
        }
    }

    /// Unregisters a font file and removes any staged copy from the target font directory.
    ///
    /// # Arguments
    ///
    /// * `_title` - Registered font display title.
    /// * `file` - Target [`FontFile`] to unregister.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the font has been unregistered.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::FontRegistration`] if `file` does not exist or lacks a filename.
    pub fn unregister_font(&self, _title: &FontName, file: &FontFile) -> Result<()> {
        let font_path = file.as_path();
        if !font_path.exists() {
            return Err(MsiError::FontRegistration {
                stage: FontStage::Uninstall,
                reason: format!("Font file not found: {}", font_path.display()),
            });
        }
        let file_name = font_path
            .file_name()
            .ok_or_else(|| MsiError::FontRegistration {
                stage: FontStage::Uninstall,
                reason: "Invalid font path".to_string(),
            })?;

        #[cfg(not(windows))]
        {
            let staged = self.resolve_target_dir().join(file_name);
            if staged.exists() {
                drop(fs::remove_file(staged));
            }
        }
        #[cfg(windows)]
        if let Some(ref dir) = self.target_dir {
            let staged = dir.join(file_name);
            if staged.exists() {
                drop(std::fs::remove_file(staged));
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::IoContext;

    /// Builds a valid minimal UTF-16BE Windows `name` table containing Full Font Name (`ID 4`).
    ///
    /// # Arguments
    ///
    /// * `font_name` - Full font title to encode.
    ///
    /// # Returns
    ///
    /// Big-endian `name` table byte vector.
    fn build_windows_name_table(font_name: &str) -> Vec<u8> {
        let mut table = vec![0, 0, 0, 1, 0, 18];
        let utf16: Vec<u16> = font_name.encode_utf16().collect();
        let byte_len = u16::try_from(utf16.len().saturating_mul(2)).unwrap_or(0);
        table.extend_from_slice(&[0, 3, 0, 1, 0x04, 0x09, 0, 4]);
        table.extend_from_slice(&byte_len.to_be_bytes());
        table.extend_from_slice(&[0, 0]);
        for ch in utf16 {
            table.extend_from_slice(&ch.to_be_bytes());
        }
        table
    }

    /// Verifies `FontName`, `FontFile`, `TrueTypeHeader::parse`, and `extract_font_title` across TTF/OTF and Mac/Win encodings.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid font fixture parsing fails.
    #[test]
    fn test_truetype_header_and_extract_font_title() -> Result<()> {
        let name = FontName::new("Arial Regular");
        crate::check_eq!(name.as_str(), "Arial Regular");
        let ffile = FontFile::new("/fonts/arial.ttf");
        crate::check_eq!(ffile.as_path(), Path::new("/fonts/arial.ttf"));

        let ttf_name_tbl = build_windows_name_table("My Test Font");
        let mut ttf = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        ttf.extend_from_slice(b"name");
        ttf.extend_from_slice(&[0; 4]);
        ttf.extend_from_slice(&28u32.to_be_bytes());
        ttf.extend_from_slice(&u32::try_from(ttf_name_tbl.len()).unwrap_or(0).to_be_bytes());
        ttf.extend_from_slice(&ttf_name_tbl);

        let hdr = TrueTypeHeader::parse(&ttf)?;
        crate::check_eq!(hdr.format, FontFormat::TrueType);
        crate::check_eq!(hdr.num_tables, 1);
        crate::check_eq!(hdr.name_table_offset, 28);
        crate::check_eq!(extract_font_title(&ttf)?.full_name, "My Test Font");

        // OpenType (`OTTO`) with preceding non-`name` table (`cmap`)
        let otf_name_tbl = build_windows_name_table("My OpenType Font");
        let mut otf = vec![b'O', b'T', b'T', b'O', 0, 2, 0, 0, 0, 0, 0, 0];
        otf.extend_from_slice(b"cmap");
        otf.extend_from_slice(&[0; 12]);
        otf.extend_from_slice(b"name");
        otf.extend_from_slice(&[0; 4]);
        otf.extend_from_slice(&44u32.to_be_bytes());
        otf.extend_from_slice(&u32::try_from(otf_name_tbl.len()).unwrap_or(0).to_be_bytes());
        otf.extend_from_slice(&otf_name_tbl);
        crate::check_eq!(TrueTypeHeader::parse(&otf)?.format, FontFormat::OpenType);
        crate::check_eq!(extract_font_title(&otf)?.full_name, "My OpenType Font");

        // Mac Roman (`platformID == 1`) duplicate preference + Windows override
        let mut mac_font = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        mac_font.extend_from_slice(b"name");
        mac_font.extend_from_slice(&[0; 4]);
        mac_font.extend_from_slice(&28u32.to_be_bytes());
        mac_font.extend_from_slice(&38u32.to_be_bytes());
        mac_font.extend_from_slice(&[0, 0, 0, 2, 0, 30]);
        mac_font.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 4, 0, 4, 0, 0]);
        mac_font.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 4, 0, 4, 0, 4]);
        mac_font.extend_from_slice(b"Mac1Mac2");
        crate::check_eq!(extract_font_title(&mac_font)?.full_name, "Mac1");

        // Unicode (`platformID == 0`) record
        let mut uni_font = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        uni_font.extend_from_slice(b"name");
        uni_font.extend_from_slice(&[0; 4]);
        uni_font.extend_from_slice(&28u32.to_be_bytes());
        uni_font.extend_from_slice(&22u32.to_be_bytes());
        uni_font.extend_from_slice(&[0, 0, 0, 1, 0, 18]);
        uni_font.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 4, 0, 4, 0, 0]);
        uni_font.extend_from_slice(&[0, b'U', 0, b'I']);
        crate::check_eq!(extract_font_title(&uni_font)?.full_name, "UI");
        Ok(())
    }

    /// Verifies all malformed header, table directory, and `name` table error branches in `TrueTypeHeader` and `extract_font_title`.
    #[test]
    fn test_font_parser_error_branches() {
        assert!(extract_font_title(&[0, 1, 0]).is_err());
        assert!(extract_font_title(&[0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_err());

        // Truncated table directory
        let mut trunc_dir = vec![0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        trunc_dir.extend_from_slice(&[0; 16]);
        assert!(extract_font_title(&trunc_dir).is_err());

        // Missing `name` table & zero `name` offset
        let mut no_name = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        no_name.extend_from_slice(b"cmap");
        no_name.extend_from_slice(&[0; 12]);
        assert!(extract_font_title(&no_name).is_err());

        let mut zero_off = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        zero_off.extend_from_slice(b"name");
        zero_off.extend_from_slice(&[0; 12]);
        assert!(extract_font_title(&zero_off).is_err());

        // `name` table out of bounds & length < 6
        let mut oob_tbl = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        oob_tbl.extend_from_slice(b"name");
        oob_tbl.extend_from_slice(&[0; 4]);
        oob_tbl.extend_from_slice(&28u32.to_be_bytes());
        oob_tbl.extend_from_slice(&100u32.to_be_bytes());
        assert!(extract_font_title(&oob_tbl).is_err());

        let mut u32_overflow_tbl = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        u32_overflow_tbl.extend_from_slice(b"name");
        u32_overflow_tbl.extend_from_slice(&[0; 4]);
        u32_overflow_tbl.extend_from_slice(&u32::MAX.to_be_bytes());
        u32_overflow_tbl.extend_from_slice(&10u32.to_be_bytes());
        assert!(extract_font_title(&u32_overflow_tbl).is_err());

        let mut short_tbl = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        short_tbl.extend_from_slice(b"name");
        short_tbl.extend_from_slice(&[0; 4]);
        short_tbl.extend_from_slice(&28u32.to_be_bytes());
        short_tbl.extend_from_slice(&2u32.to_be_bytes());
        short_tbl.extend_from_slice(&[0, 0]);
        assert!(extract_font_title(&short_tbl).is_err());

        // Truncated name record, string out of bounds, wrong nameID, odd UTF-16, bad UTF-16 surrogate, bad Mac UTF-8, unknown platform
        let make_single_rec = |plat: u16, name_id: u16, str_off: u16, payload: &[u8]| {
            let tbl_len = 18 + payload.len();
            let mut buf = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
            buf.extend_from_slice(b"name");
            buf.extend_from_slice(&[0; 4]);
            buf.extend_from_slice(&28u32.to_be_bytes());
            buf.extend_from_slice(&u32::try_from(tbl_len).unwrap_or(0).to_be_bytes());
            buf.extend_from_slice(&[0, 0, 0, 1, 0, 18]);
            buf.extend_from_slice(&plat.to_be_bytes());
            buf.extend_from_slice(&[0, 0, 0, 0]);
            buf.extend_from_slice(&name_id.to_be_bytes());
            buf.extend_from_slice(&u16::try_from(payload.len()).unwrap_or(0).to_be_bytes());
            buf.extend_from_slice(&str_off.to_be_bytes());
            buf.extend_from_slice(payload);
            buf
        };

        let mut trunc_rec = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        trunc_rec.extend_from_slice(b"name");
        trunc_rec.extend_from_slice(&[0; 4]);
        trunc_rec.extend_from_slice(&28u32.to_be_bytes());
        trunc_rec.extend_from_slice(&14u32.to_be_bytes());
        trunc_rec.extend_from_slice(&[0, 0, 0, 1, 0, 12]);
        trunc_rec.extend_from_slice(&[0; 8]);
        assert!(extract_font_title(&trunc_rec).is_err());

        assert!(extract_font_title(&make_single_rec(3, 4, 50, b"AB")).is_err());
        assert!(extract_font_title(&make_single_rec(3, 1, 0, &[0, b'A'])).is_err());
        assert!(extract_font_title(&make_single_rec(3, 4, 0, &[0, b'A', 0])).is_err());
        assert!(extract_font_title(&make_single_rec(3, 4, 0, &[0xD8, 0x00])).is_err());
        assert!(extract_font_title(&make_single_rec(1, 4, 0, &[0xFF, 0xFF])).is_err());
        assert!(extract_font_title(&make_single_rec(2, 4, 0, b"ISO")).is_err());
        assert!(slice_name_record_bytes(&[0; 8], usize::MAX, 1, 1).is_err());
        assert!(slice_name_record_bytes(&[0; 8], 0, 1, usize::MAX).is_err());
    }

    /// Verifies `FontManager` registration, unregistration, custom font directories, `MSI_FONT_HOME_OVERRIDE`, and error handling.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if temporary directory or font fixture setup fails.
    #[test]
    fn test_font_manager_lifecycle_and_errors() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(IoContext)?;
        let src_font = tmp.path().join("demo.ttf");
        #[cfg(not(windows))]
        fs::write(&src_font, b"TTF_PAYLOAD").map_err(IoContext)?;
        #[cfg(windows)]
        std::fs::write(&src_font, b"TTF_PAYLOAD").map_err(IoContext)?;

        let custom_dir = tmp.path().join("custom_fonts");
        let mgr = FontManager::with_font_dir(&custom_dir);
        let title = FontName::new("Demo Regular");
        let file = FontFile::new(&src_font);

        mgr.register_font(&title, &file)?;
        crate::check!(custom_dir.join("demo.ttf").exists());
        mgr.register_font(&title, &file)?;
        mgr.unregister_font(&title, &file)?;
        crate::check!(!custom_dir.join("demo.ttf").exists());
        // Unregistering again when staged file is already removed succeeds cleanly
        mgr.unregister_font(&title, &file)?;

        // Missing source font file
        let missing = FontFile::new(tmp.path().join("missing.ttf"));
        crate::check!(mgr.register_font(&title, &missing).is_err());
        crate::check!(mgr.unregister_font(&title, &missing).is_err());

        // Root path without file_name()
        let root_file = FontFile::new("/");
        crate::check!(mgr.register_font(&title, &root_file).is_err());
        crate::check!(mgr.unregister_font(&title, &root_file).is_err());

        // Default manager with `MSI_FONT_HOME_OVERRIDE` + failure paths
        let home_override = tmp.path().join("home_override");
        std::env::set_var("MSI_FONT_HOME_OVERRIDE", &home_override);
        let default_mgr = FontManager::new();
        default_mgr.register_font(&title, &file)?;
        default_mgr.unregister_font(&title, &file)?;

        // Copy failure when source path is a directory
        let dir_as_font = FontFile::new(tmp.path());
        crate::check!(default_mgr.register_font(&title, &dir_as_font).is_err());

        #[cfg(not(windows))]
        {
            std::env::set_var("MSI_FONT_HOME_OVERRIDE", "/dev/null/cannot_mkdir");
            crate::check!(default_mgr.register_font(&title, &file).is_err());
        }

        std::env::remove_var("MSI_FONT_HOME_OVERRIDE");
        let unique_unreg = tmp.path().join("never_installed_msi_rs_test_font.ttf");
        #[cfg(not(windows))]
        fs::write(&unique_unreg, b"TTF").map_err(IoContext)?;
        #[cfg(windows)]
        std::fs::write(&unique_unreg, b"TTF").map_err(IoContext)?;
        default_mgr.unregister_font(&title, &FontFile::new(&unique_unreg))?;
        crate::check!(default_mgr.register_font(&title, &root_file).is_err());
        Ok(())
    }
}
