//! `WiX` `pyro` patch assembler options and `.wixobj` + `.mst` -> `.msp` pipeline.

use crate::cfb::{CfbVersion, CfbWriter, StorageClsid, SUMMARY_INFORMATION_STREAM};
use crate::database::summary_info::SummaryInfo;
use crate::error::{MsiError, Result};
use crate::wix::toolchain::{ensure_parent_dir_exists, expand_response_files, strip_flag_prefix};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// Command-line options and execution pipeline for the `pyro` patch creation tool.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PyroOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Treat warnings as fatal errors (`-wx`).
    pub warnings_as_errors: bool,
    /// Destination `.msp` patch path (`-o`, `-out`).
    pub output: Option<PathBuf>,
    /// Input patch definition `.wixobj` or `.wxs` file.
    pub input_patch: PathBuf,
    /// Deterministic ordered map of patch family name -> `.mst` transform path (`-t <baseline> <mst>`).
    pub transforms: BTreeMap<String, PathBuf>,
}

impl PyroOptions {
    /// Creates a new empty [`PyroOptions`].
    ///
    /// # Returns
    ///
    /// Default [`PyroOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments into [`PyroOptions`].
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding the executable name.
    ///
    /// # Returns
    ///
    /// Validated [`PyroOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] when `-t` or `-out` arguments or the input patch file are missing.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self::new();
        let mut patch_input: Option<PathBuf> = None;
        let mut idx = 0;

        while idx < args.len() {
            let arg = crate::error::slice_get(&args, idx)?;
            if let Some(flag) = strip_flag_prefix(arg) {
                let lower = flag.to_ascii_lowercase();
                if lower == "nologo" {
                    opts.nologo = true;
                    idx = idx.saturating_add(1);
                } else if lower == "wx" {
                    opts.warnings_as_errors = true;
                    idx = idx.saturating_add(1);
                } else if lower == "t" {
                    if idx.saturating_add(2) >= args.len() {
                        return Err(MsiError::CliUsage {
                            tool: "pyro",
                            reason: "expected '<baseline> <transform.mst>' after '-t'".to_string(),
                        });
                    }
                    opts.transforms.insert(
                        crate::error::slice_get(&args, idx.saturating_add(1))?.clone(),
                        PathBuf::from(crate::error::slice_get(&args, idx.saturating_add(2))?),
                    );
                    idx = idx.saturating_add(3);
                } else if lower == "o" || lower == "out" {
                    idx = idx.saturating_add(1);
                    if idx >= args.len() {
                        return Err(MsiError::CliUsage {
                            tool: "pyro",
                            reason: "missing output path for '-out'".to_string(),
                        });
                    }
                    opts.output = Some(PathBuf::from(crate::error::slice_get(&args, idx)?));
                    idx = idx.saturating_add(1);
                } else {
                    idx = idx.saturating_add(1);
                }
            } else {
                patch_input = Some(PathBuf::from(arg));
                idx = idx.saturating_add(1);
            }
        }

        opts.input_patch = patch_input.ok_or_else(|| MsiError::CliUsage {
            tool: "pyro",
            reason: "no input patch file specified".to_string(),
        })?;
        Ok(opts)
    }

    /// Assembles a Windows Installer `.msp` patch CFB container embedding all configured `.mst` streams.
    ///
    /// # Returns
    ///
    /// Filesystem path to the generated `.msp` patch package.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if reading `input_patch` or `.mst` files or writing the `.msp` container fails.
    pub fn execute(&self) -> Result<PathBuf> {
        let patch_def_bytes = fs::read(&self.input_patch)?;
        let mut writer = CfbWriter::new(CfbVersion::V4).with_root_clsid(StorageClsid::MsiPatch);

        let summary = SummaryInfo {
            title: Some("Patch".to_string()),
            app_name: Some("msi-rs pyro".to_string()),
            ..SummaryInfo::default()
        };
        writer.add_stream(SUMMARY_INFORMATION_STREAM, &summary.to_bytes())?;
        writer.add_stream("PatchDefinition", &patch_def_bytes)?;

        for (family, mst_path) in &self.transforms {
            let mst_bytes = fs::read(mst_path)?;
            writer.add_stream(&format!(":{family}"), &mst_bytes)?;
        }

        let out_path = self
            .output
            .clone()
            .unwrap_or_else(|| self.input_patch.with_extension("msp"));
        ensure_parent_dir_exists(&out_path);
        fs::write(&out_path, writer.build())?;
        Ok(out_path)
    }
}
