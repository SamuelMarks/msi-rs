//! `WiX` `lit` library archiver options and `.wixobj` -> `.wixlib` pipeline.

use crate::error::{MsiError, Result};
use crate::wix::toolchain::{ensure_parent_dir_exists, expand_response_files, strip_flag_prefix};
use crate::wix::wixlib::WixLibrary;
use crate::wix::wixobj::WixObject;
use std::fs;
use std::path::PathBuf;

/// Command-line options and execution pipeline for the `lit` library tool.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LitOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Bind files directly into library archive (`-bf`).
    pub bind_files: bool,
    /// Destination `.wixlib` output path (`-o`, `-out`).
    pub output: Option<PathBuf>,
    /// Input `.wixobj` or `.wixlib` object files.
    pub inputs: Vec<PathBuf>,
}

impl LitOptions {
    /// Creates a new empty [`LitOptions`].
    ///
    /// # Returns
    ///
    /// Default [`LitOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments into [`LitOptions`].
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding the executable name.
    ///
    /// # Returns
    ///
    /// Validated [`LitOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] when `-o`/`-out` lacks a path or no input `.wixobj` files are given.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self::new();
        let mut idx = 0;

        while idx < args.len() {
            let arg = crate::error::slice_get(&args, idx)?;
            if let Some(flag) = strip_flag_prefix(arg) {
                let lower = flag.to_ascii_lowercase();
                if lower == "nologo" {
                    opts.nologo = true;
                } else if lower == "bf" {
                    opts.bind_files = true;
                } else if lower == "o" || lower == "out" {
                    idx = idx.saturating_add(1);
                    if idx >= args.len() {
                        return Err(MsiError::WixLinker {
                            message: "missing output path for '-out'".to_string(),
                        });
                    }
                    opts.output = Some(PathBuf::from(crate::error::slice_get(&args, idx)?));
                }
            } else {
                opts.inputs.push(PathBuf::from(arg));
            }
            idx = idx.saturating_add(1);
        }

        if opts.inputs.is_empty() {
            return Err(MsiError::WixLinker {
                message: "no input objects specified for lit".to_string(),
            });
        }

        Ok(opts)
    }

    /// Packs all configured `.wixobj` and `.wixlib` inputs into a `.wixlib` archive on disk.
    ///
    /// # Returns
    ///
    /// Filesystem path to the written `.wixlib` file.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on input deserialization or file I/O failure.
    pub fn execute(&self) -> Result<PathBuf> {
        let mut objects = Vec::new();
        let mut bound_files = std::collections::HashMap::new();
        for input_path in &self.inputs {
            let bytes = fs::read(input_path)?;
            if let Ok(nested_lib) = WixLibrary::from_bytes(&bytes) {
                objects.extend(nested_lib.objects);
                bound_files.extend(nested_lib.bound_files);
            } else {
                objects.push(WixObject::deserialize(&bytes)?);
            }
        }
        let mut library = WixLibrary::new(objects);
        library.bound_files = bound_files;

        let out_path = if let Some(ref out) = self.output {
            out.clone()
        } else {
            crate::error::slice_get(&self.inputs, 0)?.with_extension("wixlib")
        };
        ensure_parent_dir_exists(&out_path);
        fs::write(&out_path, library.to_bytes())?;
        Ok(out_path)
    }
}
