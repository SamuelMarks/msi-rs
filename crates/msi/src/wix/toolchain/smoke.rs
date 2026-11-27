//! `WiX` `smoke` standalone ICE validator options and `.msi` validation pipeline.

use crate::error::{MsiError, Result};
use crate::package::Package;
use crate::wix::ice::rules::IceReport;
use crate::wix::linker::Linker;
use crate::wix::toolchain::{expand_response_files, strip_flag_prefix};
use std::path::PathBuf;

/// Command-line options and execution pipeline for the `smoke` ICE validator.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SmokeOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Explicit ICE rule codes to run (`-ice:<ICE>`).
    pub selected_ice: Vec<String>,
    /// Explicit ICE rule codes to suppress (`-sice:<ICE>`).
    pub suppressed_ice: Vec<String>,
    /// Target `.msi` package path to validate.
    pub input_package: PathBuf,
}

impl SmokeOptions {
    /// Creates a new empty [`SmokeOptions`].
    ///
    /// # Returns
    ///
    /// Default [`SmokeOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments into [`SmokeOptions`].
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding the executable name.
    ///
    /// # Returns
    ///
    /// Validated [`SmokeOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] when no target `.msi` package is specified.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self::new();
        let mut target: Option<PathBuf> = None;

        for arg in &args {
            if let Some(flag) = strip_flag_prefix(arg) {
                if flag.eq_ignore_ascii_case("nologo") {
                    opts.nologo = true;
                } else if let Some(ice) = flag.strip_prefix("ice:") {
                    if !ice.is_empty() {
                        opts.selected_ice.push(ice.to_string());
                    }
                } else if let Some(sice) = flag.strip_prefix("sice:") {
                    if !sice.is_empty() {
                        opts.suppressed_ice.push(sice.to_string());
                    }
                }
            } else {
                target = Some(PathBuf::from(arg));
            }
        }

        opts.input_package = target.ok_or_else(|| MsiError::CliUsage {
            tool: "smoke",
            reason: "no input MSI package specified".to_string(),
        })?;
        Ok(opts)
    }

    /// Evaluates configured ICE rules against `self.input_package` and returns non-fatal warnings.
    ///
    /// # Returns
    ///
    /// Vector of non-fatal [`IceReport`] warnings when no fatal ICE error occurs.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::IceValidation`] on fatal ICE violations or [`MsiError`] on package open failure.
    pub fn execute(&self) -> Result<Vec<IceReport>> {
        let pkg = Package::open(&self.input_package)?;
        Linker::run_ice_validations_filtered(
            pkg.database(),
            &self.selected_ice,
            &self.suppressed_ice,
        )
    }
}
