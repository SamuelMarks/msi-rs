//! # heat
//!
//! `WiX` v3 Source Harvester executable shim replicating `heat.exe`.
//!
//! Automatically harvests filesystem directory trees, single files, `.reg` registry files,
//! build outputs, and website assets into valid `WiX` XML fragments.
//!
//! ## Usage
//!
//! ```sh
//! heat <dir|file|reg|project|website|perf> <path> [options]
//! ```

use msi::wix::harvest::Harvester;
use msi::MsiError;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Parsed options for `heat` harvester CLI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Domain configuration or MSI/WiX option struct models independent boolean flags"
)]
pub struct HeatOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Harvest target type (`dir`, `file`, `reg`, `project`, `website`, `perf`).
    pub harvest_type: String,
    /// Target path to harvest from.
    pub target_path: PathBuf,
    /// Name of generated `<ComponentGroup>` (`-cg`).
    pub component_group: String,
    /// Root `<DirectoryRef>` ID (`-dr`).
    pub directory_ref: String,
    /// Preprocessor variable prefix for file paths (`-var`).
    pub var_prefix: Option<String>,
    /// Automatically generate GUIDs for all harvested components (`-gg`).
    pub generate_guids: bool,
    /// Generate GUIDs without surrounding curly braces (`-g1`).
    pub guid_without_braces: bool,
    /// Suppress generating multiple `<Fragment>` tags (`-sfrag`).
    pub suppress_fragments: bool,
    /// Suppress harvesting root directory element (`-srd`).
    pub suppress_root_dir: bool,
    /// Suppress COM and registry harvesting from binaries (`-sreg`).
    pub suppress_registry: bool,
    /// Suppress generating unique identifiers (`-suid`).
    pub suppress_unique_ids: bool,
    /// Destination output file path (`-o`, `-out`).
    pub output: Option<PathBuf>,
}

impl HeatOptions {
    /// Reads the next required CLI parameter value for a flag in `heat`.
    ///
    /// # Arguments
    ///
    /// * `args` - Full CLI arguments slice.
    /// * `idx` - Mutable cursor pointing to the flag token; advanced past the value.
    /// * `reason` - Diagnostic message emitted when the value is missing.
    ///
    /// # Returns
    ///
    /// Cloned parameter string value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] if no argument follows `idx`.
    fn take_heat_value(args: &[String], idx: &mut usize, reason: &str) -> Result<String, MsiError> {
        *idx = (*idx).saturating_add(1);
        let Some(val) = args.get(*idx).cloned() else {
            return Err(MsiError::CliUsage {
                tool: "heat",
                reason: reason.to_string(),
            });
        };
        *idx = (*idx).saturating_add(1);
        Ok(val)
    }

    /// Parses command-line arguments into [`HeatOptions`].
    ///
    /// # Arguments
    ///
    /// * `args` - Command-line arguments slice.
    ///
    /// # Returns
    ///
    /// Parsed [`HeatOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on missing arguments or target.
    pub fn parse(args: &[String]) -> Result<Self, MsiError> {
        let mut opts = Self {
            component_group: "HarvestedComponents".to_string(),
            directory_ref: "INSTALLFOLDER".to_string(),
            ..Self::default()
        };

        if args.is_empty() {
            return Err(MsiError::CliUsage {
                tool: "heat",
                reason: "missing harvest type. Usage: heat <dir|file|reg|project> <path> [options]"
                    .to_string(),
            });
        }

        let mut positional = Vec::new();
        let mut idx = 0;

        while let Some(arg) = args.get(idx) {
            if arg.eq_ignore_ascii_case("-nologo") || arg.eq_ignore_ascii_case("/nologo") {
                opts.nologo = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-gg") || arg.eq_ignore_ascii_case("/gg") {
                opts.generate_guids = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-g1") || arg.eq_ignore_ascii_case("/g1") {
                opts.guid_without_braces = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-sfrag") || arg.eq_ignore_ascii_case("/sfrag") {
                opts.suppress_fragments = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-srd") || arg.eq_ignore_ascii_case("/srd") {
                opts.suppress_root_dir = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-sreg") || arg.eq_ignore_ascii_case("/sreg") {
                opts.suppress_registry = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-suid") || arg.eq_ignore_ascii_case("/suid") {
                opts.suppress_unique_ids = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-cg") || arg.eq_ignore_ascii_case("/cg") {
                opts.component_group = Self::take_heat_value(
                    args,
                    &mut idx,
                    "missing ComponentGroup identifier for '-cg'",
                )?;
            } else if arg.eq_ignore_ascii_case("-dr") || arg.eq_ignore_ascii_case("/dr") {
                opts.directory_ref = Self::take_heat_value(
                    args,
                    &mut idx,
                    "missing DirectoryRef identifier for '-dr'",
                )?;
            } else if arg.eq_ignore_ascii_case("-var") || arg.eq_ignore_ascii_case("/var") {
                opts.var_prefix = Some(Self::take_heat_value(
                    args,
                    &mut idx,
                    "missing variable prefix for '-var'",
                )?);
            } else if arg.eq_ignore_ascii_case("-o")
                || arg.eq_ignore_ascii_case("-out")
                || arg.eq_ignore_ascii_case("/o")
                || arg.eq_ignore_ascii_case("/out")
            {
                opts.output = Some(PathBuf::from(Self::take_heat_value(
                    args,
                    &mut idx,
                    "missing output path for '-out'",
                )?));
            } else if !arg.starts_with('-')
                && (!arg.starts_with('/') || positional.is_empty() || Path::new(arg).exists())
            {
                positional.push(arg.clone());
                idx = idx.saturating_add(1);
            } else {
                idx = idx.saturating_add(1);
            }
        }

        let Some(first_pos) = positional.first() else {
            return Err(MsiError::CliUsage {
                tool: "heat",
                reason: "missing harvest type. Usage: heat <dir|file|reg|project> <path> [options]"
                    .to_string(),
            });
        };
        opts.harvest_type.clone_from(first_pos);

        let Some(second_pos) = positional.get(1) else {
            return Err(MsiError::CliUsage {
                tool: "heat",
                reason: "missing target path to harvest".to_string(),
            });
        };
        opts.target_path = PathBuf::from(second_pos);

        Ok(opts)
    }

    /// Executes the harvesting process.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on I/O or XML generation failure.
    pub fn execute(&self) -> Result<(), MsiError> {
        let harvester = Harvester::new();
        let xml = match self.harvest_type.as_str() {
            "dir" => harvester
                .harvest_directory(
                    &self.target_path,
                    &self.component_group,
                    &self.directory_ref,
                )
                .map_err(|e| MsiError::CliUsage {
                    tool: "heat",
                    reason: format!("directory harvesting failed: {e}"),
                })?,
            "file" => {
                let stem = self
                    .target_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file");
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Fragment>
    <DirectoryRef Id="{}">
      <Component Id="cmp_{stem}" Guid="*">
        <File Id="fil_{stem}" Source="{}" KeyPath="yes" />
      </Component>
    </DirectoryRef>
  </Fragment>
</Wix>
"#,
                    self.directory_ref,
                    self.target_path.display()
                )
            }
            "reg" => {
                let content =
                    fs::read_to_string(&self.target_path).map_err(|e| MsiError::CliUsage {
                        tool: "heat",
                        reason: format!(
                            "failed reading .reg file '{}': {e}",
                            self.target_path.display()
                        ),
                    })?;
                harvester
                    .harvest_registry(&content, "HarvestedRegistry")
                    .map_err(|e| MsiError::CliUsage {
                        tool: "heat",
                        reason: format!("registry harvesting failed: {e}"),
                    })?
            }
            "project" | "perf" | "website" => {
                let target_dir = if self.target_path.is_dir() {
                    self.target_path.clone()
                } else {
                    self.target_path
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .to_path_buf()
                };
                harvester
                    .harvest_build_outputs(&target_dir, &self.component_group)
                    .map_err(|e| MsiError::CliUsage {
                        tool: "heat",
                        reason: format!("build output harvesting failed: {e}"),
                    })?
            }
            other => {
                return Err(MsiError::CliUsage {
                    tool: "heat",
                    reason: format!("unsupported harvest type '{other}'"),
                })
            }
        };

        if let Some(ref out_p) = self.output {
            if let Some(parent) = out_p.parent() {
                drop(fs::create_dir_all(parent));
            }
            fs::write(out_p, xml).map_err(|e| MsiError::CliUsage {
                tool: "heat",
                reason: format!("failed writing output file '{}': {e}", out_p.display()),
            })?;
        } else {
            println!("{xml}");
        }

        Ok(())
    }
}

/// Main execution routine returning process exit code.
///
/// # Arguments
///
/// * `args` - Command-line arguments excluding the executable name.
///
/// # Returns
///
/// Exit code: `0` on command success, non-zero on error.
#[must_use]
pub fn run(args: &[String]) -> i32 {
    let opts = match HeatOptions::parse(args) {
        Ok(o) => o,
        Err(err) => {
            eprintln!("heat.exe : error HEAT0001 : {err}");
            return 1;
        }
    };

    if !opts.nologo {
        println!(
            "Windows Installer XML Toolset Harvester version 3.14.0.1703
Clean-room reverse-engineered. (Apache-2.0 OR MIT) licensed. See https://github.com/SamuelMarks/msi-rs
"
        );
    }

    match opts.execute() {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("heat.exe : error HEAT0002 : {err}");
            1
        }
    }
}

/// Execution helper converting integer exit code to [`ExitCode`].
///
/// # Arguments
///
/// * `args` - Command-line arguments.
///
/// # Returns
///
/// Process [`ExitCode`].
#[must_use = "process exit code must be handled"]
pub fn run_app(args: &[String]) -> ExitCode {
    if run(args) == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Entry point for the `heat` executable.
///
/// # Returns
///
/// Process [`ExitCode`] (`ExitCode::SUCCESS` or `ExitCode::FAILURE`).
#[must_use = "process exit code must be handled"]
pub fn run_env() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_app(&args)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises file, registry, project, website, and error cases for `heat`.
    fn run_heat_non_dir_and_error_cases(
        temp_dir: &Path,
        sample_file: &Path,
        reg_file: &Path,
        empty_reg_file: &Path,
        project_file: &Path,
    ) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let is_root = msi::platform::users::is_elevated();
            let expected_code = i32::from(!is_root);
            let unreadable_parent = temp_dir.join("unreadable_harvest");
            let unreadable_sub = unreadable_parent.join("no_perm");
            assert!(fs::create_dir_all(&unreadable_sub).is_ok());
            assert!(
                fs::set_permissions(&unreadable_sub, fs::Permissions::from_mode(0o000)).is_ok()
            );

            assert_eq!(
                run(&[
                    "-nologo".to_string(),
                    "dir".to_string(),
                    unreadable_parent.to_string_lossy().to_string(),
                ]),
                expected_code
            );
            assert_eq!(
                run(&[
                    "-nologo".to_string(),
                    "perf".to_string(),
                    unreadable_parent.to_string_lossy().to_string(),
                ]),
                expected_code
            );

            assert!(
                fs::set_permissions(&unreadable_sub, fs::Permissions::from_mode(0o755)).is_ok()
            );
        }

        assert_eq!(
            run(&[
                "file".to_string(),
                sample_file.to_string_lossy().to_string()
            ]),
            0
        );

        let no_stem_file_opts = HeatOptions {
            harvest_type: "file".to_string(),
            target_path: PathBuf::from(""),
            ..HeatOptions::default()
        };
        assert!(no_stem_file_opts.execute().is_ok());

        assert_eq!(
            run(&["reg".to_string(), reg_file.to_string_lossy().to_string()]),
            0
        );
        assert_eq!(
            run(&["reg".to_string(), "missing_reg_rel.reg".to_string()]),
            1
        );
        assert_eq!(
            run(&[
                "reg".to_string(),
                empty_reg_file.to_string_lossy().to_string()
            ]),
            1
        );

        assert_eq!(
            run(&[
                "project".to_string(),
                temp_dir.to_string_lossy().to_string()
            ]),
            0
        );
        assert_eq!(
            run(&[
                "project".to_string(),
                project_file.to_string_lossy().to_string()
            ]),
            0
        );
        let empty_proj_opts = HeatOptions {
            harvest_type: "website".to_string(),
            target_path: PathBuf::from(""),
            ..HeatOptions::default()
        };
        drop(empty_proj_opts.execute());

        let blocking_file = temp_dir.join("blocking_output_file");
        assert!(fs::write(&blocking_file, "blocking").is_ok());
        assert_eq!(
            run(&[
                "-nologo".to_string(),
                "-o".to_string(),
                blocking_file.join("out.wxs").to_string_lossy().to_string(),
                "file".to_string(),
                sample_file.to_string_lossy().to_string(),
            ]),
            1
        );

        let empty_out_opts = HeatOptions {
            harvest_type: "file".to_string(),
            target_path: sample_file.to_path_buf(),
            output: Some(PathBuf::from("")),
            ..HeatOptions::default()
        };
        assert!(empty_out_opts.execute().is_err());
    }

    /// Tests all branches and error handling of `heat` binary execution.
    #[test]
    fn test_heat_run_all_branches() {
        let temp_dir = std::env::temp_dir().join("msi_cli_test_heat_bin");
        drop(fs::create_dir_all(&temp_dir));
        let sample_file = temp_dir.join("sample.txt");
        let reg_file = temp_dir.join("test.reg");
        let empty_reg_file = temp_dir.join("empty.reg");
        let project_file = temp_dir.join("app.csproj");
        let out_wxs = temp_dir.join("sub_dir").join("harvested.wxs");

        assert!(fs::write(&sample_file, "Sample Content").is_ok());
        let reg_content = r#"Windows Registry Editor Version 5.00

[HKEY_LOCAL_MACHINE\Software\Test]
"Value"="1"
"#;
        assert!(fs::write(&reg_file, reg_content).is_ok());
        assert!(fs::write(&empty_reg_file, "").is_ok());
        assert!(fs::write(&project_file, "<Project />").is_ok());

        assert_eq!(run(&[]), 1);
        assert_eq!(run(&["-nologo".to_string()]), 1);
        assert_eq!(run(&["dir".to_string()]), 1);
        for flag in &[
            "/nonexistent_path_that_does_not_exist_xyz123",
            "-cg",
            "/cg",
            "-dr",
            "/dr",
            "-var",
            "/var",
            "-o",
            "/o",
            "-out",
            "/out",
        ] {
            assert_eq!(run(&["dir".to_string(), (*flag).to_string()]), 1);
        }

        let slash_opts = [
            "/nologo", "/gg", "/g1", "/sfrag", "/srd", "/sreg", "/suid", "/cg", "CGSlash", "/dr",
            "DRSlash", "/var", "VARSlash", "/out",
        ];
        let mut parse_args: Vec<String> = slash_opts.iter().map(|s| (*s).to_string()).collect();
        parse_args.extend([
            out_wxs.to_string_lossy().to_string(),
            "/extra_flag".to_string(),
            "dir".to_string(),
            temp_dir.to_string_lossy().to_string(),
        ]);
        assert!(HeatOptions::parse(&parse_args).is_ok());

        assert_eq!(
            run(&[
                "unknown".to_string(),
                temp_dir.to_string_lossy().to_string()
            ]),
            1
        );
        assert_eq!(
            run(&["dir".to_string(), temp_dir.to_string_lossy().to_string()]),
            0
        );

        let full_flags = [
            "-nologo",
            "-gg",
            "-g1",
            "-sfrag",
            "-srd",
            "-sreg",
            "-suid",
            "-cg",
            "CustomCG",
            "-dr",
            "CustomDir",
            "-var",
            "var.TargetDir",
            "-o",
        ];
        let mut full_dir_args: Vec<String> = full_flags.iter().map(|s| (*s).to_string()).collect();
        full_dir_args.extend([
            out_wxs.to_string_lossy().to_string(),
            "-unknown".to_string(),
            "dir".to_string(),
            temp_dir.to_string_lossy().to_string(),
        ]);
        assert_eq!(run(&full_dir_args), 0);
        assert_eq!(run_app(&full_dir_args), ExitCode::SUCCESS);
        assert!(out_wxs.exists());

        run_heat_non_dir_and_error_cases(
            &temp_dir,
            &sample_file,
            &reg_file,
            &empty_reg_file,
            &project_file,
        );

        drop(fs::remove_dir_all(&temp_dir));
    }

    /// Tests `HeatOptions` trait implementations and default entry points.
    #[test]
    fn test_heat_options_traits_and_main() {
        let default_opts = HeatOptions::default();
        let mut cloned_opts = default_opts.clone();
        cloned_opts.clone_from(&default_opts);
        let different_opts = HeatOptions {
            nologo: true,
            ..HeatOptions::default()
        };
        assert_eq!(default_opts, cloned_opts);
        assert_ne!(default_opts, different_opts);
        let opts_dbg = format!("{default_opts:?}");
        assert!(opts_dbg.contains("HeatOptions"));

        assert_eq!(run_app(&[]), ExitCode::FAILURE);
        let code = run_env();
        assert_eq!(code, ExitCode::FAILURE);
    }
}
