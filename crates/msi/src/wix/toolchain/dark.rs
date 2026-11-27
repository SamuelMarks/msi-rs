//! `WiX` `dark` decompiler options and `.msi` -> `.wxs` decompilation pipeline.

use crate::cab::reader::CabinetReader;
use crate::error::{MsiError, Result};
use crate::package::Package;
use crate::wix::parity::MsiDecompiler;
use crate::wix::schema::WixSchemaVersion;
use crate::wix::toolchain::{ensure_parent_dir_exists, expand_response_files, strip_flag_prefix};
use std::fs;
use std::path::PathBuf;

/// Command-line options and execution pipeline for the `dark` MSI decompiler.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Domain configuration or MSI/WiX option struct models independent boolean flags"
)]
pub struct DarkOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Optional extraction directory for embedded cabinets (`-x`).
    pub extract_dir: Option<PathBuf>,
    /// Suppress package validation prior to decompilation (`-sval`).
    pub suppress_validation: bool,
    /// Suppress UI table decompilation (`-sui`).
    pub suppress_ui: bool,
    /// Optional destination `.wxs` file path (`-o`, `-out`).
    pub output: Option<PathBuf>,
    /// Enable verbose output (`-v`, `-verbose`).
    pub verbose: bool,
    /// Input `.msi` package path.
    pub input_package: PathBuf,
}

impl DarkOptions {
    /// Creates a new empty [`DarkOptions`].
    ///
    /// # Returns
    ///
    /// Default [`DarkOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments into [`DarkOptions`].
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding the executable name.
    ///
    /// # Returns
    ///
    /// Validated [`DarkOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] when `-x` or `-o` lacks a path or no `.msi` input is supplied.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self::new();
        let mut input: Option<PathBuf> = None;
        let mut idx = 0;

        while idx < args.len() {
            let arg = crate::error::slice_get(&args, idx)?;
            if let Some(flag) = strip_flag_prefix(arg) {
                let lower = flag.to_ascii_lowercase();
                if lower == "nologo" {
                    opts.nologo = true;
                } else if lower == "sval" {
                    opts.suppress_validation = true;
                } else if lower == "sui" {
                    opts.suppress_ui = true;
                } else if lower == "v" || lower == "verbose" {
                    opts.verbose = true;
                } else if lower == "x" {
                    idx = idx.saturating_add(1);
                    if idx >= args.len() {
                        return Err(MsiError::CliUsage {
                            tool: "dark",
                            reason: "missing extraction directory for '-x'".to_string(),
                        });
                    }
                    opts.extract_dir = Some(PathBuf::from(crate::error::slice_get(&args, idx)?));
                } else if lower == "o" || lower == "out" {
                    idx = idx.saturating_add(1);
                    if idx >= args.len() {
                        return Err(MsiError::CliUsage {
                            tool: "dark",
                            reason: "missing output path for '-out'".to_string(),
                        });
                    }
                    opts.output = Some(PathBuf::from(crate::error::slice_get(&args, idx)?));
                }
            } else {
                input = Some(PathBuf::from(arg));
            }
            idx = idx.saturating_add(1);
        }

        opts.input_package = input.ok_or_else(|| MsiError::CliUsage {
            tool: "dark",
            reason: "no input MSI package specified".to_string(),
        })?;
        Ok(opts)
    }

    /// Decompiles `self.input_package` into `.wxs` source XML and optionally extracts embedded cabinets.
    ///
    /// # Returns
    ///
    /// Filesystem path to the generated `.wxs` file.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on package read, cabinet extraction, XML decompilation, or write failure.
    pub fn execute(&self) -> Result<PathBuf> {
        let pkg = Package::open(&self.input_package)?;
        if let Some(ref ext_dir) = self.extract_dir {
            fs::create_dir_all(ext_dir)?;
            for cab_bytes in pkg.embedded_cabinets().values() {
                let reader = CabinetReader::new(cab_bytes)?;
                for (safe_rel, payload) in reader.extract_all()? {
                    safe_rel.write_under(ext_dir, &payload)?;
                }
            }
        }

        let decompiler = MsiDecompiler::new(WixSchemaVersion::V3);
        let xml = decompiler.decompile_package(&pkg)?;
        let out_path = self
            .output
            .clone()
            .unwrap_or_else(|| self.input_package.with_extension("wxs"));
        ensure_parent_dir_exists(&out_path);
        fs::write(&out_path, xml)?;
        Ok(out_path)
    }
}
