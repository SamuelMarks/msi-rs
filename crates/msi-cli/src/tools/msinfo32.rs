//! # msinfo32
//!
//! System Information inspection utility replicating `../wine/programs/msinfo32/main.c`.
//!
//! Provides cross-platform system summary inspection and `.nfo` / plain-text report generation
//! across Linux, macOS, and Windows.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use msi::{MsiError, Result};

/// System information summary fields collected by `msinfo32`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemInfoSummary {
    /// Host Operating System name (e.g., `macOS`, `Linux`, `Windows`).
    pub os_name: String,
    /// Host Operating System family (`unix` or `windows`).
    pub os_family: String,
    /// CPU architecture (`x86_64`, `aarch64`, `x86`).
    pub processor_arch: String,
    /// Native pointer width bitness (`32-bit` or `64-bit`).
    pub bitness: String,
    /// Windows Installer engine version string (`5.0.22621.1 (msi-rs)`).
    pub installer_version: String,
    /// System root / temporary directory path.
    pub system_directory: String,
}

impl Default for SystemInfoSummary {
    fn default() -> Self {
        Self::collect()
    }
}

/// Escapes XML special characters (`&`, `<`, `>`, `"`, `'`).
fn escape_xml(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

impl SystemInfoSummary {
    /// Collects deterministic host system summary metadata.
    ///
    /// # Returns
    ///
    /// Populated [`SystemInfoSummary`].
    #[must_use]
    pub fn collect() -> Self {
        let bitness = format!("{}-bit", usize::BITS);
        let resolver = msi::platform::paths::PathResolver::new(
            msi::platform::paths::TargetOs::host(),
            "msi-rs",
        );
        let sys_dir = resolver.resolve(msi::platform::paths::StandardDirectoryId::SystemFolder);
        Self {
            os_name: env::consts::OS.to_string(),
            os_family: env::consts::FAMILY.to_string(),
            processor_arch: env::consts::ARCH.to_string(),
            bitness,
            installer_version: format!("5.0.22621.1 (msi-rs {})", env!("CARGO_PKG_VERSION")),
            system_directory: sys_dir.to_string_lossy().to_string(),
        }
    }

    /// Formats the system summary as a plain-text report matching `IDS_SYSTEMINFO` in `../wine/programs/msinfo32/main.c`.
    ///
    /// # Arguments
    ///
    /// * `category` - Optional category filter (`SystemSummary`, `Installer`, etc.).
    ///
    /// # Returns
    ///
    /// Formatted plain-text system summary.
    #[must_use]
    pub fn format_text(&self, category: Option<&str>) -> String {
        let cat = category.unwrap_or("SystemSummary");
        format!(
            "System Information [{cat}]\n\n             OS Name:            {}\n\n             OS Family:          {}\n\n             Processor Arch:     {}\n\n             System Type:        {}\n\n             Windows Installer:  {}\n\n             System Directory:   {}\n",
            self.os_name,
            self.os_family,
            self.processor_arch,
            self.bitness,
            self.installer_version,
            self.system_directory,
        )
    }

    /// Formats the system summary as an `.nfo` XML document (`<MsInfo>`).
    ///
    /// # Arguments
    ///
    /// * `category` - Optional category filter.
    ///
    /// # Returns
    ///
    /// XML `.nfo` string.
    #[must_use]
    pub fn format_nfo_xml(&self, category: Option<&str>) -> String {
        let cat = escape_xml(category.unwrap_or("SystemSummary"));
        format!(
            "<?xml version='1.0' encoding='UTF-8'?>\n<MsInfo>\n  <Category name='{cat}'>\n    <Data><Item>OS Name</Item><Value>{}</Value></Data>\n    <Data><Item>OS Family</Item><Value>{}</Value></Data>\n    <Data><Item>Processor Arch</Item><Value>{}</Value></Data>\n    <Data><Item>System Type</Item><Value>{}</Value></Data>\n    <Data><Item>Windows Installer</Item><Value>{}</Value></Data>\n    <Data><Item>System Directory</Item><Value>{}</Value></Data>\n  </Category>\n</MsInfo>\n",
            escape_xml(&self.os_name),
            escape_xml(&self.os_family),
            escape_xml(&self.processor_arch),
            escape_xml(&self.bitness),
            escape_xml(&self.installer_version),
            escape_xml(&self.system_directory),
        )
    }
}

/// Parsed command-line options for `msinfo32`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Msinfo32Options {
    /// Whether `/?` or `/help` was requested.
    pub show_help: bool,
    /// Optional `.nfo` XML output file path (`/nfo <path>`).
    pub nfo_path: Option<PathBuf>,
    /// Optional plain-text report output file path (`/report <path>`).
    pub report_path: Option<PathBuf>,
    /// Optional category filter (`/categories <cat>`).
    pub categories: Option<String>,
}

impl Msinfo32Options {
    /// Parses `msinfo32` command-line arguments.
    ///
    /// # Arguments
    ///
    /// * `args` - Slice of command-line arguments (excluding program name).
    ///
    /// # Returns
    ///
    /// Parsed [`Msinfo32Options`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] if an option is missing its required argument or is unrecognized.
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut opts = Self::default();
        let mut i = 0;
        while let Some(arg) = args.get(i) {
            let lower = arg.to_ascii_lowercase();
            match lower.as_str() {
                "/?" | "-?" | "/h" | "-h" | "/help" | "--help" => {
                    opts.show_help = true;
                }
                "/nfo" | "-nfo" | "--nfo" => {
                    i = i.saturating_add(1);
                    let Some(val) = args.get(i) else {
                        return Err(MsiError::CliUsage {
                            tool: "msinfo32",
                            reason: "missing file path after /nfo".to_string(),
                        });
                    };
                    opts.nfo_path = Some(PathBuf::from(val));
                }
                "/report" | "-report" | "--report" => {
                    i = i.saturating_add(1);
                    let Some(val) = args.get(i) else {
                        return Err(MsiError::CliUsage {
                            tool: "msinfo32",
                            reason: "missing file path after /report".to_string(),
                        });
                    };
                    opts.report_path = Some(PathBuf::from(val));
                }
                "/categories" | "-categories" | "--categories" => {
                    i = i.saturating_add(1);
                    let Some(val) = args.get(i) else {
                        return Err(MsiError::CliUsage {
                            tool: "msinfo32",
                            reason: "missing category name after /categories".to_string(),
                        });
                    };
                    opts.categories = Some(val.clone());
                }
                other => {
                    return Err(MsiError::CliUsage {
                        tool: "msinfo32",
                        reason: format!("unrecognized msinfo32 option '{other}'"),
                    });
                }
            }
            i = i.saturating_add(1);
        }
        Ok(opts)
    }
}

/// Executes `msinfo32` with the given options.
///
/// # Arguments
///
/// * `opts` - Parsed [`Msinfo32Options`].
///
/// # Returns
///
/// Formatted output string written to stdout or saved to disk.
///
/// # Errors
///
/// Returns [`MsiError`] if writing `/nfo` or `/report` fails.
pub fn execute_msinfo32(opts: &Msinfo32Options) -> Result<String> {
    if opts.show_help {
        let usage =
            "Usage: msinfo32 [/?] [/nfo <file.nfo>] [/report <file.txt>] [/categories <category>]
";
        print!("{usage}");
        return Ok(usage.to_string());
    }

    let summary = SystemInfoSummary::collect();
    let cat = opts.categories.as_deref();

    if let Some(ref nfo_path) = opts.nfo_path {
        let xml = summary.format_nfo_xml(cat);
        write_report_file(nfo_path, &xml)?;
        return Ok(xml);
    }

    let text = summary.format_text(cat);
    if let Some(ref report_path) = opts.report_path {
        write_report_file(report_path, &text)?;
        return Ok(text);
    }

    print!("{text}");
    Ok(text)
}

/// Writes report content to a target file path.
///
/// # Arguments
///
/// * `path` - Destination file path.
/// * `content` - Report payload string.
///
/// # Returns
///
/// `Ok(())` on success.
///
/// # Errors
///
/// Returns [`MsiError`] if the file cannot be written.
fn write_report_file(path: &Path, content: &str) -> Result<()> {
    fs::write(path, content)?;
    Ok(())
}

/// Runs the `msinfo32` CLI entrypoint from an argument slice.
///
/// # Arguments
///
/// * `args` - Command-line arguments (excluding executable name).
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] on success, or [`ExitCode::FAILURE`] on error.
pub fn run_app(args: &[String]) -> ExitCode {
    let opts = match Msinfo32Options::parse(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("msinfo32 error: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = execute_msinfo32(&opts) {
        eprintln!("msinfo32 error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Entry point for the `msinfo32` binary.
/// Runs the tool using `std::env::args()`.
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] on completion or [`ExitCode::FAILURE`] on CLI/report error.
#[must_use = "process exit code must be handled"]
pub fn run_env() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    run_app(&args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_msinfo32_execution_and_reports() {
        let temp_dir = env::temp_dir().join(format!("msinfo32_test_{}", std::process::id()));
        drop(fs::remove_dir_all(&temp_dir));
        assert!(fs::create_dir_all(&temp_dir).is_ok());

        // Default invocation
        assert_eq!(run_app(&[]), ExitCode::SUCCESS);

        // Help
        assert_eq!(run_app(&["/?".to_string()]), ExitCode::SUCCESS);

        // /nfo report with /categories
        let nfo_path = temp_dir.join("out.nfo");
        let nfo_str = nfo_path.to_string_lossy().to_string();
        assert_eq!(
            run_app(&[
                "/nfo".to_string(),
                nfo_str,
                "/categories".to_string(),
                "Installer".to_string(),
            ]),
            ExitCode::SUCCESS
        );
        let nfo_content = fs::read_to_string(&nfo_path).unwrap_or_default();
        assert!(nfo_content.contains("<MsInfo>"));
        assert!(nfo_content.contains("Installer"));

        // /report plain-text
        let txt_path = temp_dir.join("out.txt");
        let txt_str = txt_path.to_string_lossy().to_string();
        assert_eq!(
            run_app(&["/report".to_string(), txt_str]),
            ExitCode::SUCCESS
        );
        let txt_content = fs::read_to_string(&txt_path).unwrap_or_default();
        assert!(txt_content.contains("Windows Installer:"));

        // Error branches
        assert_eq!(run_app(&["/nfo".to_string()]), ExitCode::FAILURE);
        assert_eq!(run_app(&["/report".to_string()]), ExitCode::FAILURE);
        assert_eq!(run_app(&["/categories".to_string()]), ExitCode::FAILURE);
        assert_eq!(run_app(&["/unknown".to_string()]), ExitCode::FAILURE);
        assert_eq!(
            run_app(&[
                "/report".to_string(),
                temp_dir.to_string_lossy().to_string() // directory path fails fs::write
            ]),
            ExitCode::FAILURE
        );

        let def_summary = SystemInfoSummary::default();
        let cloned = def_summary.clone();
        assert_eq!(def_summary, cloned);
        assert!(format!("{cloned:?}").contains("SystemInfoSummary"));
        assert_ne!(
            SystemInfoSummary::collect().system_directory,
            env::temp_dir().to_string_lossy()
        );
        let escaped_nfo = def_summary.format_nfo_xml(Some("Cat&<>\"'"));
        assert!(escaped_nfo.contains("Cat&amp;&lt;&gt;&quot;&apos;"));

        let opts = Msinfo32Options::default();
        let opts_clone = opts.clone();
        assert_eq!(opts, opts_clone);
        assert!(format!("{opts_clone:?}").contains("Msinfo32Options"));

        std::hint::black_box(&run_env());
        drop(fs::remove_dir_all(&temp_dir));
    }
}
