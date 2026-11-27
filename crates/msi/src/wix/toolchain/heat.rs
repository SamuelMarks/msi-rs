//! `WiX` `heat` harvester options and filesystem/registry -> `.wxs` fragment pipeline.

use crate::error::{MsiError, Result};
use crate::wix::harvest::Harvester;
use crate::wix::toolchain::{ensure_parent_dir_exists, expand_response_files, strip_flag_prefix};
use std::fs;
use std::path::PathBuf;

/// Command-line options and execution pipeline for the `heat` source harvester.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HeatOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Harvest mode (`dir`, `reg`, or `project`).
    pub harvest_type: String,
    /// Filesystem target directory, `.reg` file, or build directory path.
    pub target_path: PathBuf,
    /// Generated `<ComponentGroup>` identifier (`-cg`).
    pub component_group: String,
    /// Generated root `<DirectoryRef>` identifier (`-dr`).
    pub directory_ref: String,
    /// Automatically generate deterministic GUIDs (`-gg`).
    pub generate_guids: bool,
    /// Destination `.wxs` fragment path (`-o`, `-out`).
    pub output: Option<PathBuf>,
}

/// Reads the mandatory next CLI argument token for a `heat` switch.
fn require_next_heat_arg<'a>(
    args: &'a [String],
    idx: &mut usize,
    flag_label: &str,
) -> Result<&'a str> {
    *idx = (*idx).saturating_add(1);
    if *idx >= args.len() {
        return Err(MsiError::CliUsage {
            tool: "heat",
            reason: format!("missing argument value for '{flag_label}'"),
        });
    }
    Ok(crate::error::slice_get(args, *idx)?)
}

impl HeatOptions {
    /// Creates a new empty [`HeatOptions`].
    ///
    /// # Returns
    ///
    /// Default [`HeatOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments into [`HeatOptions`].
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding the executable name.
    ///
    /// # Returns
    ///
    /// Validated [`HeatOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] when `<type> <path>` positionals or flag values are missing.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self {
            component_group: "HarvestedGroup".to_string(),
            directory_ref: "TARGETDIR".to_string(),
            ..Self::default()
        };
        let mut positionals = Vec::new();
        let mut idx = 0;

        while idx < args.len() {
            let arg = crate::error::slice_get(&args, idx)?;
            if let Some(flag) = strip_flag_prefix(arg) {
                let lower = flag.to_ascii_lowercase();
                if lower == "nologo" {
                    opts.nologo = true;
                } else if lower == "gg" {
                    opts.generate_guids = true;
                } else if lower == "cg" {
                    opts.component_group =
                        require_next_heat_arg(&args, &mut idx, "-cg")?.to_string();
                } else if lower == "dr" {
                    opts.directory_ref = require_next_heat_arg(&args, &mut idx, "-dr")?.to_string();
                } else if lower == "o" || lower == "out" {
                    opts.output = Some(PathBuf::from(require_next_heat_arg(
                        &args, &mut idx, "-out",
                    )?));
                }
            } else {
                positionals.push(arg.clone());
            }
            idx = idx.saturating_add(1);
        }

        if positionals.len() < 2 {
            return Err(MsiError::CliUsage {
                tool: "heat",
                reason: "expected '<dir|reg|project> <path>' arguments".to_string(),
            });
        }
        opts.harvest_type = crate::error::slice_get(&positionals, 0)?.to_ascii_lowercase();
        opts.target_path = PathBuf::from(crate::error::slice_get(&positionals, 1)?);
        Ok(opts)
    }

    /// Executes `Harvester` according to `self.harvest_type` and writes the `.wxs` fragment.
    ///
    /// # Returns
    ///
    /// Filesystem path to the generated `.wxs` fragment file.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] on unsupported harvest types or [`MsiError`] on I/O/harvest failure.
    pub fn execute(&self) -> Result<PathBuf> {
        let harvester = Harvester::new();
        let xml_res = match self.harvest_type.as_str() {
            "dir" | "project" if !self.target_path.is_dir() => Err(MsiError::CliUsage {
                tool: "heat",
                reason: format!(
                    "target directory '{}' does not exist",
                    self.target_path.display()
                ),
            }),
            "dir" => harvester.harvest_directory(
                &self.target_path,
                &self.component_group,
                &self.directory_ref,
            ),
            "reg" => {
                let reg_text = fs::read_to_string(&self.target_path)?;
                harvester.harvest_registry(&reg_text, &self.component_group)
            }
            "project" => harvester.harvest_build_outputs(&self.target_path, &self.component_group),
            other => Err(MsiError::CliUsage {
                tool: "heat",
                reason: format!("unsupported harvest type '{other}'"),
            }),
        };
        let xml = xml_res?;

        let out_path = self
            .output
            .clone()
            .unwrap_or_else(|| self.target_path.with_extension("wxs"));
        ensure_parent_dir_exists(&out_path);
        fs::write(&out_path, xml)?;
        Ok(out_path)
    }
}
