//! # wixl
//!
//! Cross-compiler executable shim replicating GNOME `wixl` (msitools).
//!
//! Compiles and links `.wxs` source manifests into complete `.msi` binary packages
//! with full support for UI dialogs, custom actions, multi-cabinet media partitions,
//! and embedded chainers.
//!
//! ## Usage
//!
//! ```sh
//! wixl [-a <arch>] [-o <output.msi>] [-D <VAR=VAL>] [-I <includedir>] [-b <basedir>] [-v] <source.wxs...>
//! ```

use msi::wix::toolchain::WixBuildOptions;
use msi::MsiError;
use std::path::PathBuf;
use std::process::ExitCode;

/// Parsed options for `wixl`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WixlOptions {
    /// Target architecture (`-a`, `--arch`).
    pub arch: Option<String>,
    /// Explicit output MSI path (`-o`, `--output`).
    pub output: Option<PathBuf>,
    /// Preprocessor variable definitions (`-D`, `-d`, `--define`).
    pub defines: Vec<(String, String)>,
    /// Directory search paths for `<?include ?>` files (`-I`, `--include`).
    pub include_dirs: Vec<PathBuf>,
    /// Base directories for resolving relative payload files (`-b`, `--basedir`).
    pub base_dirs: Vec<PathBuf>,
    /// Verbose diagnostic output (`-v`, `--verbose`).
    pub verbose: bool,
    /// Enable UI dialogs (`-u`, `--ui`).
    pub ui: bool,
    /// Loaded `WiX` / `wixl` extensions (`-e`, `--ext`).
    pub extensions: Vec<String>,
    /// Input `.wxs` source manifests to compile and link.
    pub sources: Vec<PathBuf>,
}

/// Maps short `wixl` extension aliases (`ui`, `util`, `firewall`, etc.) to canonical `WiX` extension names.
fn canonicalize_wixl_ext(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ui" => "WixUIExtension".to_string(),
        "util" => "WixUtilExtension".to_string(),
        "firewall" => "WixFirewallExtension".to_string(),
        "netfx" => "WixNetFxExtension".to_string(),
        "iis" => "WixIIsExtension".to_string(),
        "sql" => "WixSqlExtension".to_string(),
        "bal" => "WixBalExtension".to_string(),
        _ => raw.to_string(),
    }
}

impl WixlOptions {
    /// Parses arguments into [`WixlOptions`].
    ///
    /// # Arguments
    ///
    /// * `args` - Command-line argument slice excluding executable name.
    ///
    /// # Returns
    ///
    /// Parsed [`WixlOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on missing arguments or target files.
    pub fn parse(args: &[String]) -> Result<Self, MsiError> {
        if args.is_empty() {
            return Err(MsiError::CliUsage {
                tool: "wixl",
                reason: "missing arguments. Usage: wixl [-a <arch>] [-o <output.msi>] [-D <VAR=VAL>] <source.wxs...>"
                    .to_string(),
            });
        }

        let mut opts = Self::default();
        let mut idx = 0;

        while let Some(arg) = args.get(idx) {
            if arg == "-a" || arg == "--arch" {
                idx = idx.saturating_add(1);
                if let Some(arch) = args.get(idx) {
                    opts.arch = Some(arch.clone());
                    idx = idx.saturating_add(1);
                }
            } else if let Some(rest) = arg.strip_prefix("-a") {
                opts.arch = Some(rest.to_string());
                idx = idx.saturating_add(1);
            } else if arg == "-o" || arg == "--output" {
                idx = idx.saturating_add(1);
                if let Some(out) = args.get(idx) {
                    opts.output = Some(PathBuf::from(out));
                    idx = idx.saturating_add(1);
                }
            } else if let Some(rest) = arg.strip_prefix("-o") {
                opts.output = Some(PathBuf::from(rest));
                idx = idx.saturating_add(1);
            } else if arg == "-D" || arg == "-d" || arg == "--define" {
                idx = idx.saturating_add(1);
                if let Some(def) = args.get(idx) {
                    if let Some((k, v)) = def.split_once('=') {
                        opts.defines.push((k.to_string(), v.to_string()));
                    } else {
                        opts.defines.push((def.clone(), "1".to_string()));
                    }
                    idx = idx.saturating_add(1);
                }
            } else if let Some(rest) = arg.strip_prefix("-D").or_else(|| arg.strip_prefix("-d")) {
                if let Some((k, v)) = rest.split_once('=') {
                    opts.defines.push((k.to_string(), v.to_string()));
                } else {
                    opts.defines.push((rest.to_string(), "1".to_string()));
                }
                idx = idx.saturating_add(1);
            } else if arg == "-I" || arg == "--include" {
                idx = idx.saturating_add(1);
                if let Some(inc) = args.get(idx) {
                    opts.include_dirs.push(PathBuf::from(inc));
                    idx = idx.saturating_add(1);
                }
            } else if let Some(rest) = arg.strip_prefix("-I") {
                opts.include_dirs.push(PathBuf::from(rest));
                idx = idx.saturating_add(1);
            } else if arg == "-b" || arg == "--basedir" {
                idx = idx.saturating_add(1);
                if let Some(base) = args.get(idx) {
                    opts.base_dirs.push(PathBuf::from(base));
                    idx = idx.saturating_add(1);
                }
            } else if arg == "-v" || arg == "--verbose" {
                opts.verbose = true;
                idx = idx.saturating_add(1);
            } else if arg == "-u" || arg == "--ui" {
                opts.ui = true;
                opts.extensions.push("WixUIExtension".to_string());
                idx = idx.saturating_add(1);
            } else if arg == "-e" || arg == "--ext" {
                idx = idx.saturating_add(1);
                let Some(ext_name) = args.get(idx).filter(|s| !s.starts_with('-')) else {
                    return Err(MsiError::CliUsage {
                        tool: "wixl",
                        reason: "missing argument value for '--ext'".to_string(),
                    });
                };
                opts.extensions.push(canonicalize_wixl_ext(ext_name));
                idx = idx.saturating_add(1);
            } else if let Some(ext_name) = arg
                .strip_prefix("--ext=")
                .or_else(|| arg.strip_prefix("-e="))
            {
                opts.extensions.push(canonicalize_wixl_ext(ext_name));
                idx = idx.saturating_add(1);
            } else if !arg.starts_with('-') {
                opts.sources.push(PathBuf::from(arg));
                idx = idx.saturating_add(1);
            } else {
                idx = idx.saturating_add(1);
            }
        }

        if opts.sources.is_empty() {
            return Err(MsiError::CliUsage {
                tool: "wixl",
                reason: "no input .wxs source files specified".to_string(),
            });
        }

        Ok(opts)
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
/// Integer return code: `0` on success, `1` on error.
#[must_use]
pub fn run(args: &[String]) -> i32 {
    let opts = match WixlOptions::parse(args) {
        Ok(o) => o,
        Err(err) => {
            eprintln!("wixl: error: {err}");
            return 1;
        }
    };

    let build_opts = WixBuildOptions {
        arch: opts.arch,
        extensions: opts.extensions,
        output: opts.output,
        defines: opts.defines,
        include_dirs: opts.include_dirs,
        base_dirs: opts.base_dirs,
        suppress_ice: true,
        sources: opts.sources,
        ..WixBuildOptions::default()
    };

    match build_opts.execute() {
        Ok(out) => {
            if opts.verbose {
                println!("wixl: wrote {}", out.display());
            }
            0
        }
        Err(err) => {
            eprintln!("wixl: error: {err}");
            1
        }
    }
}

/// Execution helper converting return code to process [`ExitCode`].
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

/// Entry point for the `wixl` executable.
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

    #[test]
    fn test_wixl_options_parse_errors() {
        assert!(WixlOptions::parse(&[]).is_err());
        assert!(WixlOptions::parse(&["-a".to_string()]).is_err());
        assert!(WixlOptions::parse(&["-o".to_string()]).is_err());
        assert!(WixlOptions::parse(&["-D".to_string()]).is_err());
        assert!(WixlOptions::parse(&["-I".to_string()]).is_err());
        assert!(WixlOptions::parse(&["-b".to_string()]).is_err());
        assert!(WixlOptions::parse(&["--ext".to_string()]).is_err());
        assert!(WixlOptions::parse(&["-e".to_string()]).is_err());
        assert!(WixlOptions::parse(&[
            "--ext".to_string(),
            "-o".to_string(),
            "out.msi".to_string(),
            "product.wxs".to_string(),
        ])
        .is_err());
        assert!(WixlOptions::parse(&["-a".to_string(), "x64".to_string()]).is_err());
    }

    #[test]
    fn test_wixl_options_parse_ext_variants() {
        let args = vec![
            "--ext".to_string(),
            "ui".to_string(),
            "-e".to_string(),
            "util".to_string(),
            "--ext=firewall".to_string(),
            "-e=netfx".to_string(),
            "--ext=iis".to_string(),
            "--ext=sql".to_string(),
            "--ext=bal".to_string(),
            "--ext=CustomExt".to_string(),
            "-o".to_string(),
            "out.msi".to_string(),
            "product.wxs".to_string(),
        ];
        let opts = WixlOptions::parse(&args).unwrap_or_default();
        assert_eq!(
            opts.extensions,
            vec![
                "WixUIExtension".to_string(),
                "WixUtilExtension".to_string(),
                "WixFirewallExtension".to_string(),
                "WixNetFxExtension".to_string(),
                "WixIIsExtension".to_string(),
                "WixSqlExtension".to_string(),
                "WixBalExtension".to_string(),
                "CustomExt".to_string(),
            ]
        );
        assert_eq!(opts.sources, vec![PathBuf::from("product.wxs")]);
    }

    #[test]
    fn test_wixl_options_parse_flags() {
        let args = vec![
            "-a".to_string(),
            "x64".to_string(),
            "-o".to_string(),
            "out.msi".to_string(),
            "-D".to_string(),
            "VAR=1".to_string(),
            "-D".to_string(),
            "SINGLE_DEF".to_string(),
            "-DDEF".to_string(),
            "-I".to_string(),
            "/inc".to_string(),
            "-b".to_string(),
            "/base".to_string(),
            "-v".to_string(),
            "-u".to_string(),
            "main.wxs".to_string(),
            "payload.wxs".to_string(),
        ];
        let parsed = WixlOptions::parse(&args);
        assert!(parsed.is_ok());
        let opts = parsed.unwrap_or_default();
        assert_eq!(opts.arch, Some("x64".to_string()));
        assert_eq!(opts.output, Some(PathBuf::from("out.msi")));
        assert_eq!(
            opts.defines,
            vec![
                ("VAR".to_string(), "1".to_string()),
                ("SINGLE_DEF".to_string(), "1".to_string()),
                ("DEF".to_string(), "1".to_string())
            ]
        );
        assert_eq!(opts.include_dirs, vec![PathBuf::from("/inc")]);
        assert_eq!(opts.base_dirs, vec![PathBuf::from("/base")]);
        assert!(opts.verbose);
        assert!(opts.ui);
        assert_eq!(
            opts.sources,
            vec![PathBuf::from("main.wxs"), PathBuf::from("payload.wxs")]
        );

        // Test long flags and alternate forms
        let long_args = vec![
            "--arch".to_string(),
            "arm64".to_string(),
            "--output".to_string(),
            "long_out.msi".to_string(),
            "--define".to_string(),
            "LONG_VAR=42".to_string(),
            "-d".to_string(),
            "SHORT_D=99".to_string(),
            "--include".to_string(),
            "/long/inc".to_string(),
            "--basedir".to_string(),
            "/long/base".to_string(),
            "--verbose".to_string(),
            "--ui".to_string(),
            "long_input.wxs".to_string(),
        ];
        let long_parsed = WixlOptions::parse(&long_args);
        assert!(long_parsed.is_ok());
        let long_opts = long_parsed.unwrap_or_default();
        assert_eq!(long_opts.arch, Some("arm64".to_string()));
        assert_eq!(long_opts.output, Some(PathBuf::from("long_out.msi")));
        assert!(long_opts.verbose);
        assert!(long_opts.ui);

        // Test combined short flags
        let short_args = vec![
            "-ax86".to_string(),
            "-ooutput2.msi".to_string(),
            "-dVAL=2".to_string(),
            "-dFLAG".to_string(),
            "-I/search".to_string(),
            "--unknown-ignored".to_string(),
            "input.wxs".to_string(),
        ];
        let short_parsed = WixlOptions::parse(&short_args);
        assert!(short_parsed.is_ok());
        let short_opts = short_parsed.unwrap_or_default();
        assert_eq!(short_opts.arch, Some("x86".to_string()));
        assert_eq!(short_opts.output, Some(PathBuf::from("output2.msi")));
        assert_eq!(short_opts.sources, vec![PathBuf::from("input.wxs")]);
    }

    #[test]
    fn test_wixl_run_app_invalid() {
        assert_eq!(run(&[]), 1);
        assert_ne!(run_app(&[]), ExitCode::SUCCESS);
    }

    #[test]
    fn test_wixl_run_success_and_error() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_cli_test_wixl_{}", std::process::id()));
        drop(std::fs::create_dir_all(&temp_dir));
        let src_file = temp_dir.join("test.wxs");
        let out_file = temp_dir.join("out.msi");

        let wxs = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-1111-1111-1111-111111111111}" Name="App" Version="1.0.0" Manufacturer="Test">
        <Package Description="Test" />
        <Directory Id="TARGETDIR" Name="SourceDir" />
    </Product>
</Wix>
"#;
        assert!(std::fs::write(&src_file, wxs).is_ok());

        let args = vec![
            "-v".to_string(),
            "-a".to_string(),
            "x64".to_string(),
            "-o".to_string(),
            out_file.to_string_lossy().to_string(),
            src_file.to_string_lossy().to_string(),
        ];
        assert_eq!(run(&args), 0);
        assert_eq!(run_app(&args), ExitCode::SUCCESS);

        let pkg = msi::Package::open(&out_file).unwrap_or_default();
        assert_eq!(pkg.summary_info().template.as_deref(), Some("x64;1033"));

        // Run non-verbose to cover !opts.verbose branch
        let non_verbose_args = vec![
            "-o".to_string(),
            out_file.to_string_lossy().to_string(),
            src_file.to_string_lossy().to_string(),
        ];
        assert_eq!(run(&non_verbose_args), 0);

        let ext_parsed = WixlOptions::parse(&[
            "-e".to_string(),
            "ui".to_string(),
            "--ext".to_string(),
            "util".to_string(),
            "--ext=firewall".to_string(),
            "-e=netfx".to_string(),
            "-e".to_string(),
            "iis".to_string(),
            "-e".to_string(),
            "sql".to_string(),
            "-e".to_string(),
            "bal".to_string(),
            "-e".to_string(),
            "CustomExt".to_string(),
            src_file.to_string_lossy().to_string(),
        ]);
        assert!(ext_parsed.is_ok());
        assert!(WixlOptions::parse(&["-e".to_string()]).is_err());
        assert!(WixlOptions::parse(&["--ext".to_string(), "-v".to_string()]).is_err());

        // Error during build execution
        let bad_src = temp_dir.join("bad.wxs");
        assert!(std::fs::write(&bad_src, "not valid wxs xml").is_ok());
        let bad_args = vec![bad_src.to_string_lossy().to_string()];
        assert_eq!(run(&bad_args), 1);

        // Test main
        let main_exit = run_env();
        assert_eq!(main_exit, ExitCode::FAILURE);

        drop(std::fs::remove_dir_all(&temp_dir));
    }
}
