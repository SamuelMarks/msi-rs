//! `WiX` `torch` transform generator options and baseline/updated `.msi` -> `.mst` pipeline.

use crate::database::transform::DatabaseTransform;
use crate::error::{MsiError, Result};
use crate::package::Package;
use crate::wix::toolchain::{ensure_parent_dir_exists, expand_response_files, strip_flag_prefix};
use std::fs;
use std::path::PathBuf;

/// Command-line options and execution pipeline for the `torch` database transform generator.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TorchOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Preserve unmodified cabinet streams (`-p`).
    pub preserve_unmodified_cabs: bool,
    /// Numeric transform validation bitmask (`-val`).
    pub validation_flags: u32,
    /// Destination `.mst` transform path (`-o`, `-out`).
    pub output: Option<PathBuf>,
    /// Baseline `.msi` package path.
    pub baseline_msi: PathBuf,
    /// Updated `.msi` package path.
    pub updated_msi: PathBuf,
}

impl TorchOptions {
    /// Creates a new empty [`TorchOptions`].
    ///
    /// # Returns
    ///
    /// Default [`TorchOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments into [`TorchOptions`].
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding the executable name.
    ///
    /// # Returns
    ///
    /// Validated [`TorchOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] when `<baseline.msi> <updated.msi>` or flag values are missing or invalid.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self::new();
        let mut positionals = Vec::new();
        let mut idx = 0;

        while idx < args.len() {
            let arg = crate::error::slice_get(&args, idx)?;
            if let Some(flag) = strip_flag_prefix(arg) {
                let lower = flag.to_ascii_lowercase();
                if lower == "nologo" {
                    opts.nologo = true;
                } else if lower == "p" {
                    opts.preserve_unmodified_cabs = true;
                } else if lower == "val" {
                    idx = idx.saturating_add(1);
                    if idx >= args.len() {
                        return Err(MsiError::CliUsage {
                            tool: "torch",
                            reason: "missing validation flags for '-val'".to_string(),
                        });
                    }
                    opts.validation_flags = crate::error::slice_get(&args, idx)?
                        .parse::<u32>()
                        .map_err(|_| MsiError::CliUsage {
                            tool: "torch",
                            reason: format!(
                                "invalid integer validation mask '{}'",
                                args.get(idx).cloned().unwrap_or_default()
                            ),
                        })?;
                } else if lower == "o" || lower == "out" {
                    idx = idx.saturating_add(1);
                    if idx >= args.len() {
                        return Err(MsiError::CliUsage {
                            tool: "torch",
                            reason: "missing output path for '-out'".to_string(),
                        });
                    }
                    opts.output = Some(PathBuf::from(crate::error::slice_get(&args, idx)?));
                }
            } else {
                positionals.push(PathBuf::from(arg));
            }
            idx = idx.saturating_add(1);
        }

        if positionals.len() < 2 {
            return Err(MsiError::CliUsage {
                tool: "torch",
                reason: "expected '<baseline.msi> <updated.msi>' arguments".to_string(),
            });
        }
        opts.baseline_msi
            .clone_from(crate::error::slice_get(&positionals, 0)?);
        opts.updated_msi
            .clone_from(crate::error::slice_get(&positionals, 1)?);
        Ok(opts)
    }

    /// Computes a [`DatabaseTransform`] between `baseline_msi` and `updated_msi` and writes `.mst`.
    ///
    /// # Returns
    ///
    /// Filesystem path to the generated `.mst` transform container.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on package load, database diffing, `.mst` serialization, or disk write failure.
    pub fn execute(&self) -> Result<PathBuf> {
        let base_pkg = Package::open(&self.baseline_msi)?;
        let upd_pkg = Package::open(&self.updated_msi)?;
        let mut transform = DatabaseTransform::diff(base_pkg.database(), upd_pkg.database())?;
        transform.validation_flags = self.validation_flags;

        let out_path = self
            .output
            .clone()
            .unwrap_or_else(|| self.updated_msi.with_extension("mst"));
        ensure_parent_dir_exists(&out_path);
        fs::write(&out_path, transform.to_bytes()?)?;
        Ok(out_path)
    }
}
