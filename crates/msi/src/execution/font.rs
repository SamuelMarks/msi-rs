//! Execution-Layer Font Registration Facade.
//!
//! Re-exports the unified font metadata parser and OS installer from
//! [`crate::platform::font`] so `RegisterFonts` / `UnregisterFonts` execution actions
//! and platform providers share one implementation without duplication.

use crate::error::Result;
use std::path::Path;

pub use crate::platform::font::{
    extract_font_title, FontFile, FontFormat, FontManager, FontName, FontTitle, TrueTypeHeader,
};

/// Registers a font file with the native OS font subsystem via [`FontManager`].
///
/// # Arguments
///
/// * `font_path` - Filesystem path to the `.ttf` or `.otf` font file to install.
///
/// # Returns
///
/// `Ok(())` when the font is staged and registered.
///
/// # Errors
///
/// Returns [`crate::MsiError::FontRegistration`] if `font_path` is missing, invalid, or cannot be staged.
pub fn register_font(font_path: &Path) -> Result<()> {
    FontManager::new().register_font(&FontName::new(""), &FontFile::new(font_path))
}

/// Unregisters a font file from the native OS font subsystem via [`FontManager`].
///
/// # Arguments
///
/// * `font_path` - Filesystem path to the `.ttf` or `.otf` font file to remove.
///
/// # Returns
///
/// `Ok(())` when the font is unregistered.
///
/// # Errors
///
/// Returns [`crate::MsiError::FontRegistration`] if `font_path` is missing or invalid.
pub fn unregister_font(font_path: &Path) -> Result<()> {
    FontManager::new().unregister_font(&FontName::new(""), &FontFile::new(font_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::IoContext;

    /// Verifies `execution::font::{register_font, unregister_font, extract_font_title}` delegate to `platform::font`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if temporary directory creation or valid registration fails.
    #[test]
    fn test_execution_font_facade_roundtrip() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(IoContext)?;
        let home = tmp.path().join("font_home");
        std::env::set_var("MSI_FONT_HOME_OVERRIDE", &home);

        let font_path = tmp.path().join("facade.ttf");
        std::fs::write(&font_path, b"TTF").map_err(IoContext)?;

        register_font(&font_path)?;
        unregister_font(&font_path)?;
        std::env::remove_var("MSI_FONT_HOME_OVERRIDE");

        crate::check!(register_font(&tmp.path().join("missing.ttf")).is_err());
        crate::check!(unregister_font(&tmp.path().join("missing.ttf")).is_err());
        crate::check!(extract_font_title(&[0, 1]).is_err());
        Ok(())
    }
}
