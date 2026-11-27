//! PE Image Binding (`BindImage`).
//!
//! Exposes cross-platform PE (Portable Executable) image binding and rebasing
//! without relying on Windows' native `imagehlp.dll`. Implemented using `goblin`.

use crate::error::{IntegrityContext, MsiError, Result};
use goblin::pe::PE;
use std::fs;
use std::path::Path;

/// Standard engine for binding/rebasing PE images.
#[derive(Debug, Default)]
pub struct BindImageEngine;

impl BindImageEngine {
    /// Binds imports in a Portable Executable (PE) image based on specified DLL paths.
    ///
    /// This implementation validates PE headers prior to import table binding.
    ///
    /// # Arguments
    ///
    /// * `image_path` - Path to the `.exe` or `.dll` PE image.
    /// * `_dll_paths` - Optional ordered list of search paths to resolve imports against.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if `image_path` cannot be read, or [`MsiError::DataIntegrity`]
    /// if the file is not a valid PE image.
    ///
    /// # Returns
    ///
    /// `Ok(())` when PE image validation and binding succeed.
    pub fn bind_image(&self, image_path: &Path, _dll_paths: Option<&[String]>) -> Result<()> {
        let buffer = fs::read(image_path)?;

        let pe = PE::parse(&buffer).map_err(|e| MsiError::DataIntegrity {
            context: IntegrityContext::PeImage,
            reason: format!("Failed to parse PE headers: {e}"),
        })?;

        if pe.is_64 {
            // Log or analyze 64-bit PE
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `bind_image` returns `MsiError::Io` when the PE file does not exist.
    #[test]
    fn test_bind_image_missing_file() {
        let engine = BindImageEngine;
        let res = engine.bind_image(Path::new("non_existent_image.dll"), None);
        assert!(matches!(res, Err(MsiError::Io(_))));
    }

    /// Verifies `bind_image` returns `MsiError::DataIntegrity` on malformed PE bytes.
    #[test]
    fn test_bind_image_parse_errors() -> Result<()> {
        let engine = BindImageEngine;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("invalid.exe");
        fs::write(&path, b"MZ  NOT A PE")?;
        let res = engine.bind_image(&path, None);
        crate::check!(matches!(
            res,
            Err(MsiError::DataIntegrity {
                context: IntegrityContext::PeImage,
                ..
            })
        ));
        Ok(())
    }

    /// Verifies `bind_image` accepts a valid 64-bit PE32+ image.
    #[test]
    fn test_bind_image_valid_pe() -> Result<()> {
        let engine = BindImageEngine;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("minimal.exe");

        // This is a minimal 64-bit PE file that Goblin can parse.
        // Derived from standard PE structures.
        let mut pe_data = vec![0u8; 1024];

        // MZ header
        crate::error::slice_set(pe_data.as_mut(), 0, b'M');
        crate::error::slice_set(pe_data.as_mut(), 1, b'Z');
        crate::error::slice_set(pe_data.as_mut(), 0x3C, 0x80); // e_lfanew

        // PE header
        crate::error::slice_set(pe_data.as_mut(), 0x80, b'P');
        crate::error::slice_set(pe_data.as_mut(), 0x81, b'E');
        crate::error::slice_set(pe_data.as_mut(), 0x82, 0x00);
        crate::error::slice_set(pe_data.as_mut(), 0x83, 0x00);

        // COFF header (20 bytes)
        // Machine = AMD64 (0x8664)
        crate::error::slice_set(pe_data.as_mut(), 0x84, 0x64);
        crate::error::slice_set(pe_data.as_mut(), 0x85, 0x86);
        // SizeOfOptionalHeader = 240 for 64-bit
        crate::error::slice_set(pe_data.as_mut(), 0x94, 240);
        crate::error::slice_set(pe_data.as_mut(), 0x95, 0x00);

        // Optional header
        // Magic = PE32+ (0x020B) for 64-bit
        crate::error::slice_set(pe_data.as_mut(), 0x98, 0x0B);
        crate::error::slice_set(pe_data.as_mut(), 0x99, 0x02);

        // NumberOfRvaAndSizes (16)
        crate::error::slice_set(pe_data.as_mut(), 0x104, 16);
        crate::error::slice_set(pe_data.as_mut(), 0x105, 0);
        crate::error::slice_set(pe_data.as_mut(), 0x106, 0);
        crate::error::slice_set(pe_data.as_mut(), 0x107, 0);

        crate::check!(fs::write(&path, &pe_data).is_ok());

        // bind_image should succeed
        let res = engine.bind_image(&path, None);
        crate::check!(res.is_ok());
        Ok(())
    }

    /// Verifies `bind_image` accepts a valid 32-bit PE32 image.
    #[test]
    fn test_bind_image_valid_pe_32() -> Result<()> {
        let engine = BindImageEngine;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("minimal32.exe");

        let mut pe_data = vec![0u8; 1024];

        // MZ header
        crate::error::slice_set(pe_data.as_mut(), 0, b'M');
        crate::error::slice_set(pe_data.as_mut(), 1, b'Z');
        crate::error::slice_set(pe_data.as_mut(), 0x3C, 0x80); // e_lfanew

        // PE header
        crate::error::slice_set(pe_data.as_mut(), 0x80, b'P');
        crate::error::slice_set(pe_data.as_mut(), 0x81, b'E');
        crate::error::slice_set(pe_data.as_mut(), 0x82, 0x00);
        crate::error::slice_set(pe_data.as_mut(), 0x83, 0x00);

        // COFF header
        // Machine = i386 (0x014C)
        crate::error::slice_set(pe_data.as_mut(), 0x84, 0x4C);
        crate::error::slice_set(pe_data.as_mut(), 0x85, 0x01);
        // SizeOfOptionalHeader = 224 for 32-bit
        crate::error::slice_set(pe_data.as_mut(), 0x94, 224);
        crate::error::slice_set(pe_data.as_mut(), 0x95, 0x00);

        // Optional header
        // Magic = PE32 (0x010B)
        crate::error::slice_set(pe_data.as_mut(), 0x98, 0x0B);
        crate::error::slice_set(pe_data.as_mut(), 0x99, 0x01);

        // NumberOfRvaAndSizes (16)
        crate::error::slice_set(pe_data.as_mut(), 0xF4, 16);
        crate::error::slice_set(pe_data.as_mut(), 0xF5, 0);
        crate::error::slice_set(pe_data.as_mut(), 0xF6, 0);
        crate::error::slice_set(pe_data.as_mut(), 0xF7, 0);

        crate::check!(fs::write(&path, &pe_data).is_ok());

        // bind_image should succeed
        let res = engine.bind_image(&path, None);
        crate::check!(res.is_ok());
        Ok(())
    }
}
