//! # dark
//!
//! `WiX` v3 MSI decompiler executable shim replicating `dark.exe`.
//!
//! Decompiles Windows Installer (`.msi`, `.msm`) databases back into conforming `WiX` source XML.
//!
//! ## Usage
//!
//! ```sh
//! dark [-nologo] [-x <dir>] [-sval] [-sui] [-b <dir>] [-o <out.wxs>] [-v] <package.msi>
//! ```

use msi::cab::reader::CabinetReader;
use msi::package::Package;
use msi::wix::linker::Linker;
use msi::wix::parity::MsiDecompiler;
use msi::wix::schema::WixSchemaVersion;
use msi::MsiError;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Options parsed from command-line arguments for `dark`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Domain configuration or MSI/WiX option struct models independent boolean flags"
)]
pub struct DarkOptions {
    /// Suppress copyright banner (`-nologo`).
    pub nologo: bool,
    /// Extract binaries/streams to specified directory (`-x`).
    pub extract_dir: Option<PathBuf>,
    /// Suppress validation (`-sval`).
    pub suppress_validation: bool,
    /// Suppress UI decompilation (`-sui`).
    pub suppress_ui: bool,
    /// Base directory for emitted relative paths (`-b`).
    pub base_dir: Option<PathBuf>,
    /// Destination path for generated `.wxs` file (`-o`, `-out`).
    pub output: Option<PathBuf>,
    /// Enable verbose diagnostic logging (`-v`, `-verbose`).
    pub verbose: bool,
    /// Target `.msi` package file path.
    pub input_package: PathBuf,
}

impl DarkOptions {
    /// Parses arguments into [`DarkOptions`].
    ///
    /// # Arguments
    ///
    /// * `args` - Command-line arguments slice excluding executable name.
    ///
    /// # Returns
    ///
    /// Parsed [`DarkOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on missing arguments or input file.
    #[allow(
        clippy::branches_sharing_code,
        reason = "Distinct semantic branches intentionally keep self-contained step sequences"
    )]
    pub fn parse(args: &[String]) -> Result<Self, MsiError> {
        let mut opts = Self::default();
        let mut idx = 0;

        while let Some(arg) = args.get(idx) {
            if arg.eq_ignore_ascii_case("-nologo") || arg.eq_ignore_ascii_case("/nologo") {
                opts.nologo = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-sval") || arg.eq_ignore_ascii_case("/sval") {
                opts.suppress_validation = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-sui") || arg.eq_ignore_ascii_case("/sui") {
                opts.suppress_ui = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-v")
                || arg.eq_ignore_ascii_case("-verbose")
                || arg.eq_ignore_ascii_case("/v")
                || arg.eq_ignore_ascii_case("/verbose")
            {
                opts.verbose = true;
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-x") || arg.eq_ignore_ascii_case("/x") {
                idx = idx.saturating_add(1);
                let Some(dir) = args.get(idx) else {
                    return Err(MsiError::CliUsage {
                        tool: "dark",
                        reason: "missing extract directory for '-x'".to_string(),
                    });
                };
                opts.extract_dir = Some(PathBuf::from(dir));
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-b") || arg.eq_ignore_ascii_case("/b") {
                idx = idx.saturating_add(1);
                let Some(base) = args.get(idx) else {
                    return Err(MsiError::CliUsage {
                        tool: "dark",
                        reason: "missing base directory for '-b'".to_string(),
                    });
                };
                opts.base_dir = Some(PathBuf::from(base));
                idx = idx.saturating_add(1);
            } else if arg.eq_ignore_ascii_case("-o")
                || arg.eq_ignore_ascii_case("-out")
                || arg.eq_ignore_ascii_case("/o")
                || arg.eq_ignore_ascii_case("/out")
            {
                idx = idx.saturating_add(1);
                let Some(out) = args.get(idx) else {
                    return Err(MsiError::CliUsage {
                        tool: "dark",
                        reason: "missing output path for '-out'".to_string(),
                    });
                };
                opts.output = Some(PathBuf::from(out));
                idx = idx.saturating_add(1);
            } else if !arg.starts_with('-')
                && (!arg.starts_with('/')
                    || Path::new(arg).extension().is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("msi") || ext.eq_ignore_ascii_case("msm")
                    }))
            {
                opts.input_package = PathBuf::from(arg);
                idx = idx.saturating_add(1);
            } else {
                idx = idx.saturating_add(1);
            }
        }

        if opts.input_package.as_os_str().is_empty() {
            return Err(MsiError::CliUsage {
                tool: "dark",
                reason: "no input MSI package specified".to_string(),
            });
        }

        Ok(opts)
    }

    /// Executes decompilation using parsed options.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on I/O or decompilation failure.
    pub fn execute(&self) -> Result<(), MsiError> {
        let pkg = Package::open(&self.input_package).map_err(|e| MsiError::CliUsage {
            tool: "dark",
            reason: format!(
                "failed opening package '{}': {e}",
                self.input_package.display()
            ),
        })?;

        if !self.suppress_validation {
            drop(Linker::run_ice_validations(pkg.database()));
        }

        if let Some(ref extract_path) = self.extract_dir {
            fs::create_dir_all(extract_path).map_err(|e| MsiError::CliUsage {
                tool: "dark",
                reason: format!("failed creating extract directory: {e}"),
            })?;
            for (cab_name, cab_data) in pkg.embedded_cabinets() {
                match CabinetReader::new(cab_data).and_then(|r| r.extract_all()) {
                    Ok(entries) => {
                        for (safe_path, file_bytes) in entries {
                            drop(safe_path.write_under(extract_path, &file_bytes)?);
                        }
                    }
                    Err(e @ (MsiError::PathTraversal { .. } | MsiError::Io(_))) => {
                        return Err(e);
                    }
                    Err(_) => {
                        let safe_cab =
                            msi::SafeRelativePath::parse(cab_name.trim_start_matches('#'))?;
                        drop(safe_cab.write_under(extract_path, cab_data)?);
                    }
                }
            }
        }

        let decompiler = MsiDecompiler::new(WixSchemaVersion::V3);
        let xml = decompiler
            .decompile(pkg.database())
            .map_err(|e| MsiError::CliUsage {
                tool: "dark",
                reason: format!("decompilation failed: {e}"),
            })?;

        if let Some(ref out_p) = self.output {
            if let Some(parent) = out_p.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)?;
            }
            fs::write(out_p, xml).map_err(|e| MsiError::CliUsage {
                tool: "dark",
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
    let opts = match DarkOptions::parse(args) {
        Ok(o) => o,
        Err(err) => {
            eprintln!("dark.exe : error DARK0001 : {err}");
            return 1;
        }
    };

    if !opts.nologo {
        println!(
            "Windows Installer XML Toolset Decompiler version 3.14.0.1703
Clean-room reverse-engineered. (Apache-2.0 OR MIT) licensed. See https://github.com/SamuelMarks/msi-rs
"
        );
    }

    match opts.execute() {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("dark.exe : error DARK0002 : {err}");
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

/// Entry point for the `dark` executable.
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
    use std::path::Path;

    /// Helper to open a package and return it in a vector, or empty vector on failure.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to MSI package.
    ///
    /// # Returns
    ///
    /// Vector containing [`Package`] on success, or empty vector on error.
    fn try_open_package(path: &Path) -> Vec<Package> {
        Package::open(path).map_or_else(|_| Vec::new(), |p| vec![p])
    }

    /// Exercises cabinet extraction and error handling branches of `dark`.
    fn run_dark_cabinet_and_error_cases(
        temp_dir: &Path,
        msi_file: &Path,
        extract_dir: &Path,
        out_wxs: &Path,
    ) {
        for mut pkg_with_cab in try_open_package(msi_file) {
            let mut cab_writer =
                msi::cab::writer::CabinetWriter::new(msi::cab::folder::CompressionType::None);
            assert!(cab_writer
                .add_file("valid_file.txt", b"cab payload")
                .is_ok());
            let cab_bytes = cab_writer.build().unwrap_or_default();
            pkg_with_cab.add_embedded_cabinet("#valid.cab", cab_bytes.clone());

            let mut cab_prev = cab_bytes.clone();
            let files_offset = u32::from_le_bytes([
                cab_prev.get(16).copied().unwrap_or_default(),
                cab_prev.get(17).copied().unwrap_or_default(),
                cab_prev.get(18).copied().unwrap_or_default(),
                cab_prev.get(19).copied().unwrap_or_default(),
            ]) as usize;
            let folder_idx_offset = files_offset.saturating_add(8);
            msi::slice_copy(
                &mut cab_prev,
                folder_idx_offset..folder_idx_offset.saturating_add(2),
                &0xFFFDu16.to_le_bytes(),
            );
            pkg_with_cab.add_embedded_cabinet("#continued.cab", cab_prev);
            pkg_with_cab.add_embedded_cabinet("#cab1.cab", vec![1, 2, 3, 4]);

            let msi_with_cab_path = temp_dir.join("with_cab.msi");
            assert!(pkg_with_cab.save(&msi_with_cab_path).is_ok());

            let full_args = vec![
                "-nologo".to_string(),
                "-x".to_string(),
                extract_dir.to_string_lossy().to_string(),
                "-sval".to_string(),
                "-sui".to_string(),
                "-b".to_string(),
                temp_dir.to_string_lossy().to_string(),
                "-o".to_string(),
                out_wxs.to_string_lossy().to_string(),
                "-v".to_string(),
                "-unknown".to_string(),
                msi_with_cab_path.to_string_lossy().to_string(),
            ];
            assert_eq!(run(&full_args), 0);
            assert_eq!(run_app(&full_args), ExitCode::SUCCESS);
            assert!(out_wxs.exists());

            let mut cab_slip = cab_bytes;
            let fname_offset = files_offset.saturating_add(16);
            msi::slice_copy(
                &mut cab_slip,
                fname_offset..fname_offset.saturating_add(14),
                b"../evil_ok.txt",
            );
            pkg_with_cab.add_embedded_cabinet("#slip.cab", cab_slip);
            let slip_msi_path = temp_dir.join("slip_cab.msi");
            assert!(pkg_with_cab.save(&slip_msi_path).is_ok());
            assert_eq!(
                run(&[
                    "-nologo".to_string(),
                    "-x".to_string(),
                    extract_dir.to_string_lossy().to_string(),
                    slip_msi_path.to_string_lossy().to_string(),
                ]),
                1
            );
        }

        run_dark_fs_and_empty_error_cases(temp_dir, msi_file);
    }

    /// Exercises filesystem parent-directory conflict and table-less CFB error paths in `dark`.
    ///
    /// # Arguments
    ///
    /// * `temp_dir` - Temporary scratch directory for test fixtures.
    /// * `msi_file` - Valid `.msi` fixture path used for output path error checks.
    fn run_dark_fs_and_empty_error_cases(temp_dir: &Path, msi_file: &Path) {
        let blocking_file = temp_dir.join("blocking_parent_file");
        assert!(fs::write(&blocking_file, b"occupied").is_ok());
        assert_eq!(
            run(&[
                "-nologo".to_string(),
                "-x".to_string(),
                blocking_file
                    .join("sub_extract")
                    .to_string_lossy()
                    .to_string(),
                msi_file.to_string_lossy().to_string(),
            ]),
            1
        );
        assert_eq!(
            run(&[
                "-nologo".to_string(),
                "-o".to_string(),
                blocking_file
                    .join("sub_out.wxs")
                    .to_string_lossy()
                    .to_string(),
                msi_file.to_string_lossy().to_string(),
            ]),
            1
        );

        let empty_out_opts = DarkOptions {
            nologo: true,
            output: Some(PathBuf::from("")),
            input_package: msi_file.to_path_buf(),
            ..DarkOptions::default()
        };
        assert!(empty_out_opts.execute().is_err());

        let empty_msi = temp_dir.join("empty.msi");
        let mut cfb_writer = msi::cfb::writer::CfbWriter::new(msi::cfb::header::CfbVersion::V3);
        assert!(cfb_writer.add_stream("dummy", &[1, 2, 3]).is_ok());
        assert!(fs::write(&empty_msi, cfb_writer.build()).is_ok());
        assert_eq!(
            run(&[
                "-nologo".to_string(),
                empty_msi.to_string_lossy().to_string()
            ]),
            1
        );
    }

    /// Tests all branches and error handling of `dark` binary execution.
    #[test]
    fn test_dark_run_all_branches() {
        let temp_dir = std::env::temp_dir().join("msi_cli_test_dark_bin");
        drop(fs::create_dir_all(&temp_dir));
        let src_file = temp_dir.join("input.wxs");
        let msi_file = temp_dir.join("input.msi");
        let extract_dir = temp_dir.join("extracted");
        let out_wxs = temp_dir.join("decompiled.wxs");

        let wxs = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{44444444-4444-4444-4444-444444444444}" Name="DarkApp" Version="1.0.0" Manufacturer="Test">
        <Package Description="Test" />
        <Directory Id="TARGETDIR" Name="SourceDir" />
    </Product>
</Wix>
"#;
        assert!(fs::write(&src_file, wxs).is_ok());

        let build_args = vec![
            "-sval".to_string(),
            "-o".to_string(),
            msi_file.to_string_lossy().to_string(),
            src_file.to_string_lossy().to_string(),
        ];
        let wix_build = msi::wix::WixBuildOptions::parse(&build_args).unwrap_or_default();
        drop(wix_build.execute());

        for flag in &["", "-x", "/x", "-b", "/b", "-o", "/o", "-out", "/out"] {
            if flag.is_empty() {
                assert_eq!(run(&[]), 1);
            } else {
                assert_eq!(run(&[(*flag).to_string()]), 1);
            }
        }

        assert!(DarkOptions::parse(&[
            "/nologo".to_string(),
            "/sval".to_string(),
            "/sui".to_string(),
            "-verbose".to_string(),
            "/v".to_string(),
            "/verbose".to_string(),
            "/b".to_string(),
            temp_dir.to_string_lossy().to_string(),
            "/out".to_string(),
            out_wxs.to_string_lossy().to_string(),
            "/unknown_flag.xyz".to_string(),
            "/test.msm".to_string(),
        ])
        .is_ok());

        assert_eq!(run(&["nonexistent.msi".to_string()]), 1);
        assert!(msi_file.exists());
        assert_eq!(run(&[msi_file.to_string_lossy().to_string()]), 0);
        assert_eq!(try_open_package(&temp_dir.join("nonexistent.msi")).len(), 0);

        let invalid_args = vec![
            "dark".to_string(),
            "--tables".to_string(),
            "InvalidTableX".to_string(),
            msi_file.to_string_lossy().to_string(),
        ];
        assert_eq!(run(&invalid_args), 0);

        run_dark_cabinet_and_error_cases(&temp_dir, &msi_file, &extract_dir, &out_wxs);

        let default_opts = DarkOptions::default();
        let mut cloned_opts = default_opts.clone();
        cloned_opts.clone_from(&default_opts);
        let different_opts = DarkOptions {
            nologo: true,
            ..DarkOptions::default()
        };
        assert_eq!(default_opts, cloned_opts);
        assert_ne!(default_opts, different_opts);
        let opts_dbg = format!("{default_opts:?}");
        assert!(opts_dbg.contains("DarkOptions"));

        assert_eq!(run_app(&[]), ExitCode::FAILURE);
        let code = run_env();
        assert_eq!(code, ExitCode::FAILURE);

        drop(fs::remove_dir_all(&temp_dir));
    }
}
