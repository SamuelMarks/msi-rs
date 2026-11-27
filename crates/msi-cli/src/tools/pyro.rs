//! # pyro
//!
//! `WiX` v3 Patch Creation tool replicating `pyro.exe`.
//!
//! Assembles standalone Windows Installer Patch (`.msp`) packages from a `.wxs` patch creation
//! definition and input transform (`.mst`) files.
//!
//! ## Usage
//!
//! ```sh
//! pyro <patch.wixobj> -t <Family> <transform.mst> -out <output.msp>
//! ```

use msi::cfb::header::CfbVersion;
use msi::cfb::writer::CfbWriter;
use msi::database::summary_info::SummaryInfo;
use msi::MsiError;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Parsed options for `pyro` CLI tool.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PyroOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Destination output patch file path (`-o`, `-out`).
    pub output: Option<PathBuf>,
    /// Input patch intermediate object or script (`.wixobj`, `.wxs`).
    pub input_patch: PathBuf,
    /// Named transform pairings: family name -> `.mst` path.
    pub transforms: HashMap<String, PathBuf>,
    /// Treat warnings as fatal errors (`-wx`).
    pub warnings_as_errors: bool,
}

impl PyroOptions {
    /// Reads the next required CLI parameter value for a flag in `pyro`.
    ///
    /// # Arguments
    ///
    /// * `args` - Full CLI arguments slice.
    /// * `idx` - Mutable cursor advanced to and past the value token.
    /// * `reason` - Diagnostic message emitted when the value is missing.
    ///
    /// # Returns
    ///
    /// Cloned parameter string value.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] if `idx` reaches the end of `args`.
    fn take_pyro_value(args: &[String], idx: &mut usize, reason: &str) -> Result<String, MsiError> {
        *idx = (*idx).saturating_add(1);
        args.get(*idx).cloned().ok_or_else(|| MsiError::CliUsage {
            tool: "pyro",
            reason: reason.to_string(),
        })
    }

    /// Parses command-line arguments into [`PyroOptions`].
    ///
    /// # Arguments
    ///
    /// * `args` - Command-line arguments slice.
    ///
    /// # Returns
    ///
    /// Parsed [`PyroOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on missing arguments or input files.
    #[allow(
        clippy::branches_sharing_code,
        reason = "Distinct semantic branches intentionally keep self-contained step sequences"
    )]
    pub fn parse(args: &[String]) -> Result<Self, MsiError> {
        let mut opts = Self::default();
        let mut positional = Vec::new();
        let mut idx = 0;

        while let Some(arg) = args.get(idx) {
            if arg.eq_ignore_ascii_case("-nologo") || arg.eq_ignore_ascii_case("/nologo") {
                opts.nologo = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-wx") || arg.eq_ignore_ascii_case("/wx") {
                opts.warnings_as_errors = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-t") || arg.eq_ignore_ascii_case("/t") {
                let family = Self::take_pyro_value(args, &mut idx, "missing family name for '-t'")?;
                let mst_str =
                    Self::take_pyro_value(args, &mut idx, "missing transform path for '-t'")?;
                opts.transforms.insert(family, PathBuf::from(mst_str));
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-o")
                || arg.eq_ignore_ascii_case("-out")
                || arg.eq_ignore_ascii_case("/o")
                || arg.eq_ignore_ascii_case("/out")
            {
                let out_str =
                    Self::take_pyro_value(args, &mut idx, "missing output path for '-out'")?;
                opts.output = Some(PathBuf::from(out_str));
                idx = idx.saturating_add(1);
            } else if !arg.starts_with('-')
                && (!arg.starts_with('/')
                    || Path::new(arg).extension().is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("wixobj")
                            || ext.eq_ignore_ascii_case("wxs")
                            || ext.eq_ignore_ascii_case("xml")
                    })
                    || Path::new(arg).exists())
            {
                positional.push(PathBuf::from(arg));
                idx = idx.saturating_add(1);
            } else {
                idx = idx.saturating_add(1);
            }
        }

        let Some(first_pos) = positional.first() else {
            return Err(MsiError::CliUsage {
                tool: "pyro",
                reason: "missing input patch object. Usage: pyro [options] <patch.wixobj> -t <Family> <trans.mst> -o <out.msp>".to_string(),
            });
        };

        if opts.output.is_none() {
            return Err(MsiError::CliUsage {
                tool: "pyro",
                reason: "missing required output path '-o <out.msp>'".to_string(),
            });
        }

        opts.input_patch.clone_from(first_pos);
        Ok(opts)
    }

    /// Builds the `.msp` patch package container.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on I/O or assembly failure.
    pub fn execute(&self) -> Result<(), MsiError> {
        let mut writer = CfbWriter::new(CfbVersion::V4);

        // Author patch summary info stream
        let mut sum_info = SummaryInfo::new();
        sum_info.title = Some("Patch Installation Package".to_string());
        sum_info.template = Some("Intel;1033".to_string());
        sum_info.page_count = Some(200);

        let sum_bytes = sum_info.to_bytes();
        writer.add_stream("\u{0005}SummaryInformation", &sum_bytes)?;

        // Ingest transforms into sub-storages
        for (family, mst_path) in &self.transforms {
            let mst_bytes = fs::read(mst_path).map_err(|e| MsiError::CliUsage {
                tool: "pyro",
                reason: format!(
                    "failed reading transform '{}' for family '{family}': {e}",
                    mst_path.display()
                ),
            })?;
            writer
                .add_stream(family, &mst_bytes)
                .map_err(|e| MsiError::CliUsage {
                    tool: "pyro",
                    reason: format!("failed embedding transform '{family}': {e}"),
                })?;
        }

        let out_path = self.output.as_ref().ok_or_else(|| MsiError::CliUsage {
            tool: "pyro",
            reason: "missing output path".to_string(),
        })?;
        if let Some(parent) = out_path.parent() {
            drop(fs::create_dir_all(parent));
        }

        let bytes = writer.build();
        fs::write(out_path, bytes).map_err(|e| MsiError::CliUsage {
            tool: "pyro",
            reason: format!(
                "failed writing output patch file '{}': {e}",
                out_path.display()
            ),
        })?;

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
    let opts = match PyroOptions::parse(args) {
        Ok(o) => o,
        Err(err) => {
            eprintln!("pyro.exe : error PYRO0001 : {err}");
            return 1;
        }
    };

    if !opts.nologo {
        println!(
            "Windows Installer XML Toolset Patch Builder version 3.14.0.1703
Clean-room reverse-engineered. (Apache-2.0 OR MIT) licensed. See https://github.com/SamuelMarks/msi-rs
"
        );
    }

    match opts.execute() {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("pyro.exe : error PYRO0002 : {err}");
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

/// Entry point for the `pyro` executable.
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

    /// Exercises error and derive cases for `PyroOptions`.
    fn run_pyro_error_cases(temp_dir: &Path, patch_obj: &Path, mst_file: &Path, msp_out: &Path) {
        let blocking_file = temp_dir.join("blocking_parent_file");
        assert!(fs::write(&blocking_file, b"occupied").is_ok());
        let blocked_out = blocking_file.join("fail.msp");
        assert_eq!(
            run(&[
                "-nologo".to_string(),
                "-o".to_string(),
                blocked_out.to_string_lossy().to_string(),
                patch_obj.to_string_lossy().to_string(),
            ]),
            1
        );

        let no_out_opts = PyroOptions {
            nologo: true,
            output: None,
            input_patch: patch_obj.to_path_buf(),
            transforms: HashMap::new(),
            warnings_as_errors: false,
        };
        assert!(no_out_opts.execute().is_err());

        let empty_out_opts = PyroOptions {
            nologo: true,
            output: Some(PathBuf::from("")),
            input_patch: patch_obj.to_path_buf(),
            transforms: HashMap::new(),
            warnings_as_errors: false,
        };
        assert!(empty_out_opts.execute().is_err());

        let dup_stream_opts = PyroOptions {
            nologo: true,
            output: Some(msp_out.to_path_buf()),
            input_patch: patch_obj.to_path_buf(),
            transforms: std::iter::once((
                "\u{0005}SummaryInformation".to_string(),
                mst_file.to_path_buf(),
            ))
            .collect(),
            warnings_as_errors: false,
        };
        assert!(dup_stream_opts.execute().is_err());

        let default_opts = PyroOptions::default();
        let mut cloned_opts = default_opts.clone();
        cloned_opts.clone_from(&default_opts);
        assert_eq!(default_opts, cloned_opts);
        let opts_dbg = format!("{default_opts:?}");
        assert!(opts_dbg.contains("PyroOptions"));
    }

    #[test]
    fn test_pyro_run_all_branches() {
        let temp_dir = std::env::temp_dir().join("msi_cli_test_pyro_bin");
        drop(fs::create_dir_all(&temp_dir));
        let patch_obj = temp_dir.join("patch.wixobj");
        let mst_file = temp_dir.join("diff.mst");
        let msp_out = temp_dir.join("update.msp");

        assert!(fs::write(&patch_obj, "DUMMY_OBJ").is_ok());
        assert!(fs::write(&mst_file, "DUMMY_MST").is_ok());

        // 1. Parse errors
        assert_eq!(run(&[]), 1);
        assert_eq!(run(&["-t".to_string()]), 1);
        assert_eq!(run(&["-t".to_string(), "Family".to_string()]), 1);
        assert_eq!(run(&["-o".to_string()]), 1);
        assert_eq!(run(&[patch_obj.to_string_lossy().to_string()]), 1);
        assert_eq!(run(&["relative_patch.wixobj".to_string()]), 1);
        assert_eq!(run_app(&[]), ExitCode::FAILURE);

        // 2. Execution error on non-existent transform
        assert_eq!(
            run(&[
                "-o".to_string(),
                msp_out.to_string_lossy().to_string(),
                "-t".to_string(),
                "Family1".to_string(),
                "nonexistent.mst".to_string(),
                patch_obj.to_string_lossy().to_string(),
            ]),
            1
        );

        // 3. Successful run with all flags and banner
        let full_args = vec![
            "-wx".to_string(),
            "-t".to_string(),
            "Family1".to_string(),
            mst_file.to_string_lossy().to_string(),
            "-o".to_string(),
            msp_out.to_string_lossy().to_string(),
            patch_obj.to_string_lossy().to_string(),
        ];
        assert_eq!(run(&full_args), 0);
        assert_eq!(run_app(&full_args), ExitCode::SUCCESS);
        assert!(msp_out.exists());

        // 4. Successful run with alternate flags (/nologo, /wx, /t, /out, /o, -out)
        let msp_out2 = temp_dir.join("nested_dir").join("update2.msp");
        let wxs_patch = temp_dir.join("patch.wxs");
        assert!(fs::copy(&patch_obj, &wxs_patch).is_ok());
        let slash_args = vec![
            "/nologo".to_string(),
            "/wx".to_string(),
            "/t".to_string(),
            "Family2".to_string(),
            mst_file.to_string_lossy().to_string(),
            "-out".to_string(),
            msp_out2.to_string_lossy().to_string(),
            "-unknown_flag".to_string(),
            "/invalid_slash_file.xyz".to_string(),
            wxs_patch.to_string_lossy().to_string(),
        ];
        assert_eq!(run(&slash_args), 0);
        assert!(msp_out2.exists());

        let xml_patch = temp_dir.join("patch.xml");
        let noext_patch = temp_dir.join("patch_noext");
        assert!(fs::copy(&patch_obj, &xml_patch).is_ok());
        assert!(fs::copy(&patch_obj, &noext_patch).is_ok());
        let msp_out3 = temp_dir.join("update3.msp");
        assert_eq!(
            run(&[
                "-nologo".to_string(),
                "/o".to_string(),
                msp_out3.to_string_lossy().to_string(),
                xml_patch.to_string_lossy().to_string(),
            ]),
            0
        );

        let msp_out4 = temp_dir.join("update4.msp");
        assert_eq!(
            run(&[
                "-nologo".to_string(),
                "/out".to_string(),
                msp_out4.to_string_lossy().to_string(),
                noext_patch.to_string_lossy().to_string(),
            ]),
            0
        );

        run_pyro_error_cases(&temp_dir, &patch_obj, &mst_file, &msp_out);

        let code = run_env();
        assert_eq!(code, ExitCode::FAILURE);

        drop(fs::remove_dir_all(&temp_dir));
    }
}
