//! Manifest extraction from PE files.

use crate::error::{MsiError, Result};
use goblin::pe::PE;
use std::path::Path;

/// Extracts an embedded XML manifest from a PE (Portable Executable) file's resources.
///
/// # Errors
/// Returns an `MsiError` if the file cannot be read, is not a valid PE file,
/// or does not contain an embedded manifest resource.
///
/// # Arguments
///
/// * `pe_path` - The path to the PE file (e.g., an .exe or .dll).
///
/// # Returns
///
/// The extracted XML manifest content as a string.
pub fn extract_manifest(pe_path: &Path) -> Result<String> {
    let bytes = std::fs::read(pe_path)?;
    let target = pe_path.display().to_string();

    let pe = PE::parse(&bytes).map_err(|e| MsiError::SxS {
        assembly: target.clone(),
        reason: format!("Failed to parse PE file: {e:?}"),
    })?;

    if let Some(manifest_data) = pe.resource_data.and_then(|r| r.manifest_data) {
        let xml = String::from_utf8_lossy(manifest_data.data).to_string();
        return Ok(xml);
    }

    Err(MsiError::SxS {
        assembly: target,
        reason: "No embedded manifest found in PE file".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `extract_manifest` returns `MsiError::Io` when the PE file does not exist.
    #[test]
    fn test_extract_manifest_no_file() {
        let result = extract_manifest(Path::new("does_not_exist.dll"));
        assert!(matches!(result, Err(MsiError::Io(_))));
    }

    /// Verifies `extract_manifest` returns `MsiError::SxS` on non-PE bytes.
    #[test]
    fn test_extract_manifest_not_pe() -> Result<()> {
        let temp_dir = tempfile::tempdir()?;
        let bad_pe = temp_dir.path().join("bad.dll");
        std::fs::write(&bad_pe, b"not a pe file")?;
        let result = extract_manifest(&bad_pe);
        crate::check!(matches!(result, Err(MsiError::SxS { .. })));
        Ok(())
    }

    /// Verifies `extract_manifest` returns `MsiError::SxS` when resource directory lacks `RT_MANIFEST`.
    #[test]
    fn test_extract_manifest_res_data_no_manifest() -> Result<()> {
        let temp_dir = tempfile::tempdir()?;
        let pe_path = temp_dir.path().join("dummy_res_no_manifest.exe");

        let mut pe = vec![0u8; 512];
        crate::error::slice_set(pe.as_mut(), 0, b'M');
        crate::error::slice_set(pe.as_mut(), 1, b'Z');
        crate::error::slice_set(pe.as_mut(), 0x3C, 0x40);
        crate::error::slice_set(pe.as_mut(), 0x40, b'P');
        crate::error::slice_set(pe.as_mut(), 0x41, b'E');
        crate::error::slice_set(pe.as_mut(), 0x42, 0);
        crate::error::slice_set(pe.as_mut(), 0x43, 0);
        crate::error::slice_set(pe.as_mut(), 0x44, 0x64);
        crate::error::slice_set(pe.as_mut(), 0x45, 0x86);
        crate::error::slice_set(pe.as_mut(), 0x54, 0xF0);
        crate::error::slice_set(pe.as_mut(), 0x55, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x56, 0x22);
        crate::error::slice_set(pe.as_mut(), 0x57, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x58, 0x0B);
        crate::error::slice_set(pe.as_mut(), 0x59, 0x02);
        crate::error::slice_set(pe.as_mut(), 0x108, 16);

        // Let's create an empty resource directory!
        crate::error::slice_set(pe.as_mut(), 0xD8, 0x00);
        crate::error::slice_set(pe.as_mut(), 0xD9, 0x01); // RVA = 0x100
        crate::error::slice_set(pe.as_mut(), 0xDC, 0x10); // Size = 16

        std::fs::write(&pe_path, &pe)?;
        let result = extract_manifest(&pe_path).err().unwrap_or_default();
        crate::check!(result.to_string().contains("No embedded manifest found"));
        Ok(())
    }

    /// Verifies `extract_manifest` extracts an embedded `RT_MANIFEST` XML payload from `.rsrc`.
    #[test]
    fn test_extract_manifest_success() -> Result<()> {
        let temp_dir = tempfile::tempdir()?;
        let pe_path = temp_dir.path().join("dummy_manifest.exe");

        let mut pe = vec![0u8; 1024];
        crate::error::slice_set(pe.as_mut(), 0, b'M');
        crate::error::slice_set(pe.as_mut(), 1, b'Z');
        crate::error::slice_set(pe.as_mut(), 0x3C, 0x40); // Offset to PE header
        crate::error::slice_set(pe.as_mut(), 0x40, b'P');
        crate::error::slice_set(pe.as_mut(), 0x41, b'E');
        crate::error::slice_set(pe.as_mut(), 0x44, 0x4C);
        crate::error::slice_set(pe.as_mut(), 0x45, 0x01); // Machine: 0x014c
        crate::error::slice_set(pe.as_mut(), 0x46, 0x01); // NumberOfSections: 1
        crate::error::slice_set(pe.as_mut(), 0x54, 0xE0); // SizeOfOptionalHeader
        crate::error::slice_set(pe.as_mut(), 0x56, 0x02);
        crate::error::slice_set(pe.as_mut(), 0x57, 0x01); // Characteristics

        // Optional Header
        crate::error::slice_set(pe.as_mut(), 0x58, 0x0B);
        crate::error::slice_set(pe.as_mut(), 0x59, 0x01); // Magic
        crate::error::slice_set(pe.as_mut(), 0x58 + 32, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x58 + 33, 0x10); // SectionAlignment = 0x1000
        crate::error::slice_set(pe.as_mut(), 0x58 + 36, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x58 + 37, 0x02); // FileAlignment = 0x200
        crate::error::slice_set(pe.as_mut(), 0x58 + 56, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x58 + 57, 0x20); // SizeOfImage = 0x2000
        crate::error::slice_set(pe.as_mut(), 0x58 + 60, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x58 + 61, 0x02); // SizeOfHeaders = 0x200
        crate::error::slice_set(pe.as_mut(), 0xB4, 0x10); // NumberOfRvaAndSizes

        // Resource Data Directory
        crate::error::slice_set(pe.as_mut(), 0xB8 + 16, 0x00);
        crate::error::slice_set(pe.as_mut(), 0xB8 + 17, 0x10); // RVA: 0x1000
        crate::error::slice_set(pe.as_mut(), 0xB8 + 20, 0x00);
        crate::error::slice_set(pe.as_mut(), 0xB8 + 21, 0x01); // Size: 256

        // Section Header
        crate::error::slice_set(pe.as_mut(), 0x138, b'.');
        crate::error::slice_set(pe.as_mut(), 0x139, b'r');
        crate::error::slice_set(pe.as_mut(), 0x13A, b's');
        crate::error::slice_set(pe.as_mut(), 0x13B, b'r');
        crate::error::slice_set(pe.as_mut(), 0x13C, b'c');
        crate::error::slice_set(pe.as_mut(), 0x140, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x141, 0x01); // VirtualSize (0x100)
        crate::error::slice_set(pe.as_mut(), 0x144, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x145, 0x10); // VirtualAddress (0x1000)
        crate::error::slice_set(pe.as_mut(), 0x148, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x149, 0x02); // SizeOfRawData (0x200)
        crate::error::slice_set(pe.as_mut(), 0x14C, 0x00);
        crate::error::slice_set(pe.as_mut(), 0x14D, 0x02); // PointerToRawData (0x200)

        // Resource Directory (starts at 0x200)
        crate::error::slice_set(pe.as_mut(), 0x20E, 1); // 1 ID entry
        crate::error::slice_set(pe.as_mut(), 0x210, 24); // RT_MANIFEST
        crate::error::slice_set(pe.as_mut(), 0x214, 0x18);
        crate::error::slice_set(pe.as_mut(), 0x217, 0x80); // Offset to next dir

        // Level 2 Directory (at 0x218)
        crate::error::slice_set(pe.as_mut(), 0x226, 1);
        crate::error::slice_set(pe.as_mut(), 0x228, 1); // ID 1
        crate::error::slice_set(pe.as_mut(), 0x22C, 0x30);
        crate::error::slice_set(pe.as_mut(), 0x22F, 0x80);

        // Level 3 Directory (at 0x230)
        crate::error::slice_set(pe.as_mut(), 0x23E, 1);
        crate::error::slice_set(pe.as_mut(), 0x240, 0x09);
        crate::error::slice_set(pe.as_mut(), 0x241, 0x04); // Lang 1033
        crate::error::slice_set(pe.as_mut(), 0x244, 0x48); // Offset to Data Entry

        // Data Entry (at 0x248)
        crate::error::slice_set(pe.as_mut(), 0x248, 0x58);
        crate::error::slice_set(pe.as_mut(), 0x249, 0x10); // RVA 0x1058
        crate::error::slice_set(pe.as_mut(), 0x24C, 0x05); // Size 5

        crate::error::slice_set(pe.as_mut(), 0x258, b'<');
        crate::error::slice_set(pe.as_mut(), 0x259, b'x');
        crate::error::slice_set(pe.as_mut(), 0x25A, b'/');
        crate::error::slice_set(pe.as_mut(), 0x25B, b'>');
        crate::error::slice_set(pe.as_mut(), 0x25C, 0);

        crate::check!(std::fs::write(&pe_path, &pe).is_ok());
        let xml = extract_manifest(&pe_path)?;
        crate::check_eq!(xml.trim_end_matches('\0'), "<x/>");
        Ok(())
    }
}
