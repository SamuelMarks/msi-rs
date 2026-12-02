//! # msiinfo
//!
//! Windows Installer Information and Inspection tool replicating GNOME `msiinfo`.
//!
//! Provides inspection and modification of `SummaryInformation` streams,
//! table listing, schema inspection, stream listing, table exporting, and raw stream extraction.
//!
//! ## Usage
//!
//! ```sh
//! msiinfo <msi> [options]
//! msiinfo suminfo <msi> [options]
//! msiinfo tables <msi>
//! msiinfo schema <msi> [table]
//! msiinfo streams <msi>
//! msiinfo export <msi> <table>
//! msiinfo extract <msi> <stream> [out_file]
//! ```

use msi::cfb::directory::ObjectType;
use msi::cfb::reader::CfbReader;
use msi::package::Package;
use msi::MsiError;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

/// Writes a line to the provided writer, gracefully ignoring [`std::io::ErrorKind::BrokenPipe`].
///
/// # Arguments
///
/// * `writer` - Destination writer (such as [`std::io::Stdout`]).
/// * `line` - Text line to write.
///
/// # Errors
///
/// Returns an [`MsiError`] if an I/O error other than `BrokenPipe` occurs.
fn write_stdout_line<W: Write>(writer: &mut W, line: &str) -> Result<(), MsiError> {
    if let Err(err) = writeln!(writer, "{line}") {
        if err.kind() != std::io::ErrorKind::BrokenPipe {
            return Err(MsiError::CliUsage {
                tool: "msiinfo",
                reason: format!("stdout write error: {err}"),
            });
        }
    }
    Ok(())
}

/// Prints a line to standard output, gracefully ignoring [`std::io::ErrorKind::BrokenPipe`].
///
/// # Arguments
///
/// * `line` - Text line to write to stdout.
///
/// # Errors
///
/// Returns an [`MsiError`] if an I/O error other than `BrokenPipe` occurs.
fn print_line(line: &str) -> Result<(), MsiError> {
    write_stdout_line(&mut std::io::stdout(), line)
}

/// Parsed options for `msiinfo`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MsiInfoOptions {
    /// Action mode (`summary`, `tables`, `schema`, `streams`, `export`, `extract`).
    pub action: String,
    /// Path to target MSI database.
    pub msi_path: PathBuf,
    /// Target table name for `schema` or `export`.
    pub table: Option<String>,
    /// Whether `export -s` should extract binary stream columns to `<Table>/<Key>.ibd`.
    pub export_streams: bool,
    /// Target stream name for `extract`.
    pub stream: Option<String>,
    /// Target output file for `extract`.
    pub out_file: Option<PathBuf>,
    /// Summary info property updates: title
    pub set_title: Option<String>,
    /// Summary info property updates: subject
    pub set_subject: Option<String>,
    /// Summary info property updates: author
    pub set_author: Option<String>,
    /// Summary info property updates: keywords
    pub set_keywords: Option<String>,
    /// Summary info property updates: comments
    pub set_comments: Option<String>,
    /// Summary info property updates: template
    pub set_template: Option<String>,
}

impl MsiInfoOptions {
    /// Parses summary modification flags from an argument slice into `self`.
    ///
    /// # Arguments
    ///
    /// * `args` - Slice of trailing arguments after the MSI path / `suminfo` subcommand.
    fn parse_summary_flags(&mut self, args: &[String]) {
        let mut idx = 0;
        while let Some(arg) = args.get(idx) {
            if arg == "-t" || arg == "--title" {
                idx = idx.saturating_add(1);
                if let Some(val) = args.get(idx) {
                    self.set_title = Some(val.clone());
                }
            } else if arg == "-j" || arg == "--subject" {
                idx = idx.saturating_add(1);
                if let Some(val) = args.get(idx) {
                    self.set_subject = Some(val.clone());
                }
            } else if arg == "-a" || arg == "--author" {
                idx = idx.saturating_add(1);
                if let Some(val) = args.get(idx) {
                    self.set_author = Some(val.clone());
                }
            } else if arg == "-k" || arg == "--keywords" {
                idx = idx.saturating_add(1);
                if let Some(val) = args.get(idx) {
                    self.set_keywords = Some(val.clone());
                }
            } else if arg == "-c" || arg == "--comments" {
                idx = idx.saturating_add(1);
                if let Some(val) = args.get(idx) {
                    self.set_comments = Some(val.clone());
                }
            } else if arg == "-p" || arg == "--template" {
                idx = idx.saturating_add(1);
                if let Some(val) = args.get(idx) {
                    self.set_template = Some(val.clone());
                }
            }
            idx = idx.saturating_add(1);
        }
    }

    /// Returns `true` when `token` names a recognized `msiinfo` subcommand.
    ///
    /// # Arguments
    ///
    /// * `token` - CLI argument token to inspect.
    ///
    /// # Returns
    ///
    /// `true` if `token` is `suminfo`, `summary`, `tables`, `schema`, `streams`, `export`, or `extract`.
    fn is_subcommand(token: &str) -> bool {
        matches!(
            token,
            "suminfo" | "summary" | "tables" | "schema" | "streams" | "export" | "extract"
        )
    }

    /// Populates subcommand-specific options onto `Self` for `(subcmd, msi_path, tail_args)`.
    ///
    /// # Arguments
    ///
    /// * `subcmd` - Subcommand keyword (`suminfo`, `summary`, `tables`, `schema`, `streams`, `export`, `extract`).
    /// * `msi_path` - Target `.msi` file path.
    /// * `tail` - Remaining positional or flag arguments after `<subcommand>` and `<msi>`.
    ///
    /// # Returns
    ///
    /// Configured [`MsiInfoOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] if `export` or `extract` lacks its required name argument.
    fn build_subcommand_options(
        subcmd: &str,
        msi_path: PathBuf,
        tail: &[String],
    ) -> Result<Self, MsiError> {
        let action = if subcmd == "suminfo" {
            "summary".to_string()
        } else {
            subcmd.to_string()
        };
        let mut opts = Self {
            action,
            msi_path,
            ..Self::default()
        };
        match subcmd {
            "suminfo" | "summary" => opts.parse_summary_flags(tail),
            "schema" => {
                if let Some(tbl) = tail.first() {
                    opts.table = Some(tbl.clone());
                }
            }
            "export" => {
                let mut tbl_opt = None;
                let mut i = 0_usize;
                while let Some(tok) = tail.get(i) {
                    if tok == "-s" {
                        opts.export_streams = true;
                    } else if tok == "-d" {
                        i = i.saturating_add(1);
                        if let Some(dir) = tail.get(i) {
                            opts.out_file = Some(PathBuf::from(dir));
                        }
                    } else if tbl_opt.is_none() {
                        tbl_opt = Some(tok.clone());
                    }
                    i = i.saturating_add(1);
                }
                let Some(tbl) = tbl_opt else {
                    return Err(MsiError::CliUsage {
                        tool: "msiinfo",
                        reason: "missing table name for 'export' command".to_string(),
                    });
                };
                opts.table = Some(tbl);
            }
            "extract" => {
                let Some(stm) = tail.first() else {
                    return Err(MsiError::CliUsage {
                        tool: "msiinfo",
                        reason: "missing stream name for 'extract' command".to_string(),
                    });
                };
                opts.stream = Some(stm.clone());
                if let Some(out) = tail.get(1) {
                    opts.out_file = Some(PathBuf::from(out));
                }
            }
            _ => {}
        }
        Ok(opts)
    }

    /// Parses arguments into [`MsiInfoOptions`].
    ///
    /// # Arguments
    ///
    /// * `args` - Command-line argument slice excluding executable name.
    ///
    /// # Returns
    ///
    /// Parsed [`MsiInfoOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on missing arguments or target files.
    pub fn parse(args: &[String]) -> Result<Self, MsiError> {
        let Some(first) = args.first() else {
            return Err(MsiError::CliUsage {
                tool: "msiinfo",
                reason: "missing arguments. Usage: msiinfo <msi> [options] | msiinfo <suminfo|tables|schema|streams|export|extract> <msi> [args]"
                    .to_string(),
            });
        };

        if Self::is_subcommand(first) {
            let mut export_streams = false;
            let mut rest: Vec<String> = Vec::new();
            for tok in args.get(1..).unwrap_or_default() {
                if first == "export" && tok == "-s" {
                    export_streams = true;
                } else {
                    rest.push(tok.clone());
                }
            }
            let Some(msi_arg) = rest.first() else {
                return Err(MsiError::CliUsage {
                    tool: "msiinfo",
                    reason: format!("missing package path for '{first}' command"),
                });
            };
            let mut opts = Self::build_subcommand_options(
                first,
                PathBuf::from(msi_arg),
                rest.get(1..).unwrap_or_default(),
            )?;
            if export_streams {
                opts.export_streams = true;
            }
            return Ok(opts);
        }

        if first.starts_with('-') {
            return Err(MsiError::CliUsage {
                tool: "msiinfo",
                reason: "missing arguments. Usage: msiinfo <msi> [options] | msiinfo <suminfo|tables|schema|streams|export|extract> <msi> [args]"
                    .to_string(),
            });
        }

        if let Some(second) = args.get(1).filter(|s| Self::is_subcommand(s)) {
            return Self::build_subcommand_options(
                second,
                PathBuf::from(first),
                args.get(2..).unwrap_or_default(),
            );
        }

        let mut opts = Self {
            action: "summary".to_string(),
            msi_path: PathBuf::from(first),
            ..Self::default()
        };
        opts.parse_summary_flags(args.get(1..).unwrap_or_default());
        Ok(opts)
    }

    /// Executes the `summary` inspection or in-place summary-property update action.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if opening, saving, or printing fails.
    fn execute_summary(&self) -> Result<(), MsiError> {
        let mut pkg = Package::open(&self.msi_path).map_err(|e| MsiError::CliUsage {
            tool: "msiinfo",
            reason: format!("failed opening MSI '{}': {e}", self.msi_path.display()),
        })?;

        let has_edits = self.set_title.is_some()
            || self.set_subject.is_some()
            || self.set_author.is_some()
            || self.set_keywords.is_some()
            || self.set_comments.is_some()
            || self.set_template.is_some();

        if has_edits {
            if let Some(ref title) = self.set_title {
                pkg.summary_info_mut().title = Some(title.clone());
            }
            if let Some(ref subject) = self.set_subject {
                pkg.summary_info_mut().subject = Some(subject.clone());
            }
            if let Some(ref author) = self.set_author {
                pkg.summary_info_mut().author = Some(author.clone());
            }
            if let Some(ref keywords) = self.set_keywords {
                pkg.summary_info_mut().keywords = Some(keywords.clone());
            }
            if let Some(ref comments) = self.set_comments {
                pkg.summary_info_mut().comments = Some(comments.clone());
            }
            if let Some(ref template) = self.set_template {
                pkg.summary_info_mut().template = Some(template.clone());
            }
            pkg.save(&self.msi_path).map_err(|e| MsiError::CliUsage {
                tool: "msiinfo",
                reason: format!("failed saving updated MSI: {e}"),
            })?;
            print_line(&format!(
                "msiinfo: updated summary information in '{}'",
                self.msi_path.display()
            ))?;
        } else {
            let s = pkg.summary_info();
            for line in [
                format!("Title: {}", s.title.as_deref().unwrap_or("")),
                format!("Subject: {}", s.subject.as_deref().unwrap_or("")),
                format!("Author: {}", s.author.as_deref().unwrap_or("")),
                format!("Keywords: {}", s.keywords.as_deref().unwrap_or("")),
                format!("Comments: {}", s.comments.as_deref().unwrap_or("")),
                format!("Template: {}", s.template.as_deref().unwrap_or("")),
                format!("PackageCode: {}", s.rev_number.as_deref().unwrap_or("")),
                format!("CreateTime: {}", s.create_time.unwrap_or(0)),
                format!("LastSaveTime: {}", s.last_save_time.unwrap_or(0)),
                format!("SchemaVersion: {}", s.page_count.unwrap_or(0)),
                format!("WordCount: {}", s.word_count.unwrap_or(0)),
                format!(
                    "CreatingApplication: {}",
                    s.app_name.as_deref().unwrap_or("")
                ),
                format!("Security: {}", s.security.unwrap_or(0)),
            ] {
                print_line(&line)?;
            }
        }
        Ok(())
    }

    /// Executes the `schema` inspection subcommand.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if opening the MSI, resolving `self.table`, or printing fails.
    fn execute_schema(&self) -> Result<(), MsiError> {
        let pkg = Package::open(&self.msi_path).map_err(|e| MsiError::CliUsage {
            tool: "msiinfo",
            reason: format!("failed opening MSI '{}': {e}", self.msi_path.display()),
        })?;
        let catalog = &pkg.database().catalog;

        if let Some(ref table_name) = self.table {
            let Some(schema) = catalog.get_table(table_name) else {
                return Err(MsiError::CliUsage {
                    tool: "msiinfo",
                    reason: format!("table '{table_name}' not found in database"),
                });
            };
            print_line(&format!("Table: {table_name}"))?;
            for col in &schema.columns {
                let pk_str = if col.primary_key { " [PK]" } else { "" };
                let null_str = if col.nullable { " [Nullable]" } else { "" };
                print_line(&format!(
                    "  - {}: {:?}{pk_str}{null_str}",
                    col.name, col.data_type
                ))?;
            }
        } else {
            for name in catalog.table_names() {
                let col_count = catalog.get_table(name).map_or(0, |s| s.columns.len());
                print_line(&format!("Table: {name} ({col_count} columns)"))?;
            }
        }
        Ok(())
    }

    /// Executes the `extract` CFB stream subcommand.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if reading the CFB stream or writing `self.out_file` fails.
    fn execute_extract(&self) -> Result<(), MsiError> {
        let bytes = fs::read(&self.msi_path).map_err(|e| MsiError::CliUsage {
            tool: "msiinfo",
            reason: format!("failed reading file '{}': {e}", self.msi_path.display()),
        })?;
        let reader = CfbReader::new(&bytes).map_err(|e| MsiError::CliUsage {
            tool: "msiinfo",
            reason: format!("failed reading CFB container: {e}"),
        })?;

        let stream_name = self.stream.as_deref().unwrap_or("");
        let data = reader
            .read_stream(stream_name)
            .map_err(|e| MsiError::CliUsage {
                tool: "msiinfo",
                reason: format!("failed reading stream '{stream_name}': {e}"),
            })?;

        if let Some(ref out_p) = self.out_file {
            if let Some(parent) = out_p.parent() {
                drop(fs::create_dir_all(parent));
            }
            fs::write(out_p, &data).map_err(|e| MsiError::CliUsage {
                tool: "msiinfo",
                reason: format!("failed writing output file: {e}"),
            })?;
            print_line(&format!(
                "msiinfo: extracted {stream_name} to '{}'",
                out_p.display()
            ))?;
        } else {
            print_line(&format!(
                "msiinfo: extracted {stream_name} ({} bytes)",
                data.len()
            ))?;
        }
        Ok(())
    }

    /// Executes the specified inspection or modification action.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on I/O or database failure.
    pub fn execute(&self) -> Result<(), MsiError> {
        match self.action.as_str() {
            "summary" => self.execute_summary(),
            "tables" => {
                let pkg = Package::open(&self.msi_path).map_err(|e| MsiError::CliUsage {
                    tool: "msiinfo",
                    reason: format!("failed opening MSI '{}': {e}", self.msi_path.display()),
                })?;
                let mut names: Vec<&str> = pkg
                    .database()
                    .tables
                    .keys()
                    .map(String::as_str)
                    .filter(|n| !matches!(*n, "_Tables" | "_Columns" | "_Streams" | "_Storages"))
                    .collect();
                names.sort_unstable();
                for name in names {
                    print_line(name)?;
                }
                Ok(())
            }
            "schema" => self.execute_schema(),
            "streams" => {
                let bytes = fs::read(&self.msi_path).map_err(|e| MsiError::CliUsage {
                    tool: "msiinfo",
                    reason: format!("failed reading file '{}': {e}", self.msi_path.display()),
                })?;
                let reader = CfbReader::new(&bytes).map_err(|e| MsiError::CliUsage {
                    tool: "msiinfo",
                    reason: format!("failed reading CFB container: {e}"),
                })?;
                for entry in reader.entries() {
                    if entry.object_type() == ObjectType::Stream {
                        print_line(&format!("{} ({} bytes)", entry.name(), entry.stream_size()))?;
                    }
                }
                Ok(())
            }
            "export" => {
                let pkg = Package::open(&self.msi_path).map_err(|e| MsiError::CliUsage {
                    tool: "msiinfo",
                    reason: format!("failed opening MSI '{}': {e}", self.msi_path.display()),
                })?;
                let table_name = self.table.as_deref().unwrap_or("");
                pkg.database().tables.get(table_name).map_or_else(
                    || {
                        Err(MsiError::CliUsage {
                            tool: "msiinfo",
                            reason: format!("table '{table_name}' not found in database"),
                        })
                    },
                    |rows| {
                        let base_dir = self
                            .out_file
                            .as_deref()
                            .unwrap_or_else(|| std::path::Path::new("."));
                        for r in rows {
                            let pk = r.get_str(0).unwrap_or("stream");
                            let mut rendered = Vec::with_capacity(r.fields().len());
                            for (col_idx, f) in r.fields().iter().enumerate() {
                                if matches!(f, msi::database::FieldValue::Stream(_)) {
                                    if self.export_streams {
                                        let rel = msi::cab::SafeRelativePath::parse(&format!(
                                            "{table_name}/{pk}.ibd"
                                        ))?;
                                        let bytes = r.get_stream_bytes(col_idx).unwrap_or_default();
                                        rel.write_under(base_dir, bytes)?;
                                        rendered.push(format!("{pk}.ibd"));
                                    } else {
                                        rendered.push("[Binary data]".to_string());
                                    }
                                } else {
                                    rendered.push(f.to_string());
                                }
                            }
                            print_line(&rendered.join("\t"))?;
                        }
                        Ok(())
                    },
                )
            }
            "extract" => self.execute_extract(),
            other => Err(MsiError::CliUsage {
                tool: "msiinfo",
                reason: format!("unknown msiinfo command '{other}'"),
            }),
        }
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
/// Exit code: `0` on success, non-zero on error.
#[must_use]
pub fn run(args: &[String]) -> i32 {
    let opts = match MsiInfoOptions::parse(args) {
        Ok(o) => o,
        Err(err) => {
            eprintln!("msiinfo : error : {err}");
            return 1;
        }
    };

    match opts.execute() {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("msiinfo : error : {err}");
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

/// Entry point for the `msiinfo` executable.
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

    /// Mock writer that simulates a `BrokenPipe` or other I/O error.
    struct MockStdoutWriter {
        /// Error kind to return on write.
        error_kind: Option<std::io::ErrorKind>,
    }

    impl Write for MockStdoutWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.error_kind.map_or_else(
                || Ok(buf.len()),
                |kind| Err(std::io::Error::new(kind, "mock write error")),
            )
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Exercises `tables`, `schema`, and `streams` subcommands in `msiinfo`.
    fn run_msiinfo_tables_schema_streams_cases(temp_dir: &Path, msi_file: &Path) {
        assert_eq!(
            run(&["tables".to_string(), msi_file.to_string_lossy().to_string()]),
            0
        );
        assert_eq!(
            run(&[msi_file.to_string_lossy().to_string(), "tables".to_string()]),
            0
        );
        assert_eq!(
            run(&["tables".to_string(), "nonexistent.msi".to_string()]),
            1
        );

        assert_eq!(
            run(&["schema".to_string(), msi_file.to_string_lossy().to_string()]),
            0
        );
        assert_eq!(
            run(&[msi_file.to_string_lossy().to_string(), "schema".to_string()]),
            0
        );
        for tbl in &["Property", "Directory"] {
            assert_eq!(
                run(&[
                    "schema".to_string(),
                    msi_file.to_string_lossy().to_string(),
                    (*tbl).to_string(),
                ]),
                0
            );
            assert_eq!(
                run(&[
                    msi_file.to_string_lossy().to_string(),
                    "schema".to_string(),
                    (*tbl).to_string(),
                ]),
                0
            );
        }
        assert_eq!(
            run(&[
                "schema".to_string(),
                msi_file.to_string_lossy().to_string(),
                "NonexistentTable".to_string(),
            ]),
            1
        );
        assert_eq!(
            run(&["schema".to_string(), "nonexistent.msi".to_string()]),
            1
        );

        assert_eq!(
            run(&[
                "streams".to_string(),
                msi_file.to_string_lossy().to_string(),
            ]),
            0
        );
        assert_eq!(
            run(&[
                msi_file.to_string_lossy().to_string(),
                "streams".to_string(),
            ]),
            0
        );
        assert_eq!(
            run(&["streams".to_string(), "nonexistent.msi".to_string()]),
            1
        );

        let corrupt_msi = temp_dir.join("corrupt.msi");
        assert!(fs::write(&corrupt_msi, b"not cfb format").is_ok());
        assert_eq!(
            run(&[
                "streams".to_string(),
                corrupt_msi.to_string_lossy().to_string(),
            ]),
            1
        );
    }

    /// Exercises `export` subcommand positional and error variants in `msiinfo`.
    fn run_msiinfo_export_cases(msi_file: &Path) {
        let msi_str = msi_file.to_string_lossy().to_string();
        assert_eq!(
            run(&[
                "export".to_string(),
                msi_str.clone(),
                "Property".to_string()
            ]),
            0
        );
        assert_eq!(
            run(&[
                msi_str.clone(),
                "export".to_string(),
                "Property".to_string()
            ]),
            0
        );
        assert_eq!(run(&[msi_str.clone(), "export".to_string()]), 1);
        assert_eq!(
            run(&["export".to_string(), msi_str, "Nonexistent".to_string()]),
            1
        );
        assert_eq!(
            run(&[
                "export".to_string(),
                "nonexistent.msi".to_string(),
                "Property".to_string(),
            ]),
            1
        );
    }

    /// Exercises `extract` subcommand stream extraction and output failures in `msiinfo`.
    fn run_msiinfo_extract_cases(temp_dir: &Path, msi_file: &Path, out_extract: &Path) {
        let corrupt_msi = temp_dir.join("corrupt.msi");
        let msi_str = msi_file.to_string_lossy().to_string();
        let out_str = out_extract.to_string_lossy().to_string();
        assert_eq!(
            run(&[
                "extract".to_string(),
                msi_str.clone(),
                "\u{0005}SummaryInformation".to_string(),
            ]),
            0
        );
        assert_eq!(
            run(&[
                msi_str.clone(),
                "extract".to_string(),
                "\u{0005}SummaryInformation".to_string(),
            ]),
            0
        );
        assert_eq!(
            run(&[
                msi_str.clone(),
                "extract".to_string(),
                "\u{0005}SummaryInformation".to_string(),
                out_str.clone(),
            ]),
            0
        );
        assert_eq!(run(&[msi_str.clone(), "extract".to_string()]), 1);
        assert_eq!(
            run(&[
                "extract".to_string(),
                msi_str.clone(),
                "\u{0005}SummaryInformation".to_string(),
                out_str,
            ]),
            0
        );
        assert!(out_extract.exists());

        for bad_target in &["nonexistent.msi", &corrupt_msi.to_string_lossy()] {
            assert_eq!(
                run(&[
                    "extract".to_string(),
                    (*bad_target).to_string(),
                    "stream".to_string(),
                ]),
                1
            );
        }
        assert_eq!(
            run(&[
                "extract".to_string(),
                msi_str,
                "NonexistentStream".to_string()
            ]),
            1
        );

        let blocking_file = temp_dir.join("blocking_parent_extract");
        assert!(fs::write(&blocking_file, "blocking").is_ok());
        assert_eq!(
            run(&[
                "extract".to_string(),
                msi_file.to_string_lossy().to_string(),
                "\u{0005}SummaryInformation".to_string(),
                blocking_file.join("out.bin").to_string_lossy().to_string(),
            ]),
            1
        );

        let empty_out_extract = MsiInfoOptions {
            action: "extract".to_string(),
            msi_path: msi_file.to_path_buf(),
            stream: Some("\u{0005}SummaryInformation".to_string()),
            out_file: Some(PathBuf::from("")),
            ..MsiInfoOptions::default()
        };
        assert!(empty_out_extract.execute().is_err());
    }

    /// Exercises summary inspection and flag-parsing options in `msiinfo`.
    fn run_msiinfo_summary_query_cases(msi_file: &Path) {
        let msi_str = msi_file.to_string_lossy().to_string();
        let long_edit_args = vec![
            msi_str.clone(),
            "--title".to_string(),
            "Long Title".to_string(),
            "--subject".to_string(),
            "Long Subject".to_string(),
            "--author".to_string(),
            "Long Author".to_string(),
            "--keywords".to_string(),
            "Long Keywords".to_string(),
            "--comments".to_string(),
            "Long Comments".to_string(),
            "--template".to_string(),
            "Intel;1033".to_string(),
        ];
        assert_eq!(run(&long_edit_args), 0);

        for args in [
            ["suminfo", msi_str.as_str()],
            ["summary", msi_str.as_str()],
            [msi_str.as_str(), "suminfo"],
            [msi_str.as_str(), "summary"],
        ] {
            assert_eq!(run(&[args[0].to_string(), args[1].to_string()]), 0);
        }

        for opt in [
            "-t",
            "-j",
            "-a",
            "-k",
            "-c",
            "-p",
            "--title",
            "--subject",
            "--author",
            "--keywords",
            "--comments",
            "--template",
            "--unknown-flag",
        ] {
            assert_eq!(run(&[msi_str.clone(), opt.to_string()]), 0);
        }
        assert_eq!(run(&[msi_str]), 0);
    }

    /// Exercises summary short-flag mutations and read-only file error handling in `msiinfo`.
    fn run_msiinfo_summary_mutation_cases(temp_dir: &Path, msi_file: &Path) {
        let msi_str = msi_file.to_string_lossy().to_string();
        for (flag, val) in [
            ("-t", "T"),
            ("-j", "J"),
            ("-a", "A"),
            ("-k", "K"),
            ("-c", "C"),
            ("-p", "P"),
        ] {
            assert_eq!(
                run(&[msi_str.clone(), flag.to_string(), val.to_string()]),
                0
            );
        }

        let edit_args = vec![
            msi_str,
            "-t".to_string(),
            "New Title".to_string(),
            "-j".to_string(),
            "New Subject".to_string(),
            "-a".to_string(),
            "New Author".to_string(),
            "-k".to_string(),
            "New Keywords".to_string(),
            "-c".to_string(),
            "New Comments".to_string(),
            "-p".to_string(),
            "x64;1033".to_string(),
        ];
        assert_eq!(run(&edit_args), 0);
        assert_eq!(run_app(&edit_args), ExitCode::SUCCESS);

        let ro_msi = temp_dir.join("readonly.msi");
        assert!(fs::copy(msi_file, &ro_msi).is_ok());
        assert!(fs::metadata(&ro_msi).is_ok_and(|m| {
            let mut perms = m.permissions();
            perms.set_readonly(true);
            fs::set_permissions(&ro_msi, perms).is_ok()
        }));
        #[cfg(unix)]
        let is_root = msi::platform::users::is_elevated();
        #[cfg(not(unix))]
        let is_root = false;
        assert_eq!(
            run(&[
                ro_msi.to_string_lossy().to_string(),
                "-t".to_string(),
                "FailTitle".to_string(),
            ]),
            i32::from(!is_root)
        );
        assert!(fs::metadata(&ro_msi).is_ok_and(|m| {
            let mut restore_perms = m.permissions();
            #[allow(
                clippy::permissions_set_readonly_false,
                reason = "Test cleanup restores write permission before deleting temp dir"
            )]
            restore_perms.set_readonly(false);
            fs::set_permissions(&ro_msi, restore_perms).is_ok()
        }));
    }

    /// Exercises `msiinfo export` and `msiinfo export -s -d <dir>` on `Binary` stream columns.
    ///
    /// # Arguments
    ///
    /// * `temp_dir` - Temporary working directory for stream output files.
    /// * `msi_file` - Baseline MSI file to clone and enrich with binary streams.
    fn run_msiinfo_stream_export_cases(temp_dir: &Path, msi_file: &Path) {
        let stream_msi = temp_dir.join("with_stream.msi");
        let mut stream_pkg = Package::open(msi_file).unwrap_or_default();
        stream_pkg.database_mut().add_record(
            "Binary",
            msi::database::Record::with_fields(vec![
                msi::database::FieldValue::String("Bin1".to_string()),
                msi::database::FieldValue::Stream(msi::database::tables::types::StringPoolId::new(
                    1,
                )),
            ]),
        );
        stream_pkg.database_mut().add_record(
            "Binary",
            msi::database::Record::with_fields(vec![
                msi::database::FieldValue::String("Bin2".to_string()),
                msi::database::FieldValue::Stream(msi::database::tables::types::StringPoolId::new(
                    2,
                )),
            ]),
        );
        stream_pkg
            .embedded_cabinets_mut()
            .insert("Binary.Bin1".to_string(), vec![1, 2, 3, 4]);
        stream_pkg
            .embedded_cabinets_mut()
            .insert("Bin2".to_string(), vec![5, 6]);
        assert!(stream_pkg.save(&stream_msi).is_ok());
        assert_eq!(
            run(&[
                "export".to_string(),
                stream_msi.to_string_lossy().to_string(),
                "Binary".to_string(),
            ]),
            0
        );
        assert_eq!(
            run(&[
                "export".to_string(),
                "-s".to_string(),
                stream_msi.to_string_lossy().to_string(),
                "-d".to_string(),
                temp_dir.to_string_lossy().to_string(),
                "Binary".to_string(),
            ]),
            0
        );
        assert_eq!(
            run(&[
                "export".to_string(),
                stream_msi.to_string_lossy().to_string(),
                "-s".to_string(),
                "-d".to_string(),
            ]),
            1
        );
        assert_eq!(
            fs::read(temp_dir.join("Binary").join("Bin1.ibd")).ok(),
            Some(vec![1, 2, 3, 4])
        );
        assert_eq!(
            fs::read(temp_dir.join("Binary").join("Bin2.ibd")).ok(),
            Some(vec![5, 6])
        );
    }

    /// Exercises all `msiinfo` subcommands and error paths for full branch coverage.
    #[test]
    fn test_msiinfo_run_all_branches() {
        let temp_dir = std::env::temp_dir().join("msi_cli_test_msiinfo_bin");
        drop(fs::create_dir_all(&temp_dir));
        let src_file = temp_dir.join("info.wxs");
        let msi_file = temp_dir.join("info.msi");
        let out_extract = temp_dir.join("sub_extract").join("extracted_stream.bin");

        let wxs = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-3333-5555-7777-999999999999}" Name="InfoApp" Version="1.0.0" Manufacturer="Test">
        <Package Description="Test" />
        <Directory Id="TARGETDIR" Name="SourceDir" />
    </Product>
</Wix>
"#;
        assert!(fs::write(&src_file, wxs).is_ok());

        drop(
            msi::wix::WixBuildOptions::parse(&[
                "-sval".to_string(),
                "-o".to_string(),
                msi_file.to_string_lossy().to_string(),
                src_file.to_string_lossy().to_string(),
            ])
            .unwrap_or_default()
            .execute(),
        );

        assert_eq!(run(&[]), 1);
        for sub in &[
            "-invalid", "suminfo", "summary", "tables", "schema", "streams",
        ] {
            assert_eq!(run(&[(*sub).to_string()]), 1);
        }
        for sub in &["export", "extract"] {
            assert_eq!(
                run(&[(*sub).to_string(), msi_file.to_string_lossy().to_string()]),
                1
            );
        }

        // Test BrokenPipe handling on write_stdout_line
        let mut ok_writer = MockStdoutWriter { error_kind: None };
        assert!(write_stdout_line(&mut ok_writer, "ok").is_ok());
        assert!(ok_writer.flush().is_ok());
        let mut broken_pipe_writer = MockStdoutWriter {
            error_kind: Some(std::io::ErrorKind::BrokenPipe),
        };
        assert!(write_stdout_line(&mut broken_pipe_writer, "ignored").is_ok());
        let mut other_err_writer = MockStdoutWriter {
            error_kind: Some(std::io::ErrorKind::PermissionDenied),
        };
        assert!(write_stdout_line(&mut other_err_writer, "failed").is_err());

        run_msiinfo_summary_query_cases(&msi_file);
        run_msiinfo_summary_mutation_cases(&temp_dir, &msi_file);
        run_msiinfo_tables_schema_streams_cases(&temp_dir, &msi_file);
        run_msiinfo_export_cases(&msi_file);
        run_msiinfo_extract_cases(&temp_dir, &msi_file, &out_extract);
        run_msiinfo_stream_export_cases(&temp_dir, &msi_file);
        assert_eq!(
            run(&[
                msi_file.to_string_lossy().to_string(),
                "export".to_string(),
                "-s".to_string(),
                "-d".to_string(),
                temp_dir.to_string_lossy().to_string(),
                "Property".to_string(),
                "extra_positional".to_string(),
            ]),
            0
        );

        assert_eq!(run(&["nonexistent.msi".to_string()]), 1);

        let other_opts = MsiInfoOptions {
            action: "unknown_cmd".to_string(),
            ..MsiInfoOptions::default()
        };
        assert!(other_opts.execute().is_err());

        let default_opts = MsiInfoOptions::default();
        let mut cloned_opts = default_opts.clone();
        cloned_opts.clone_from(&default_opts);
        let different_opts = MsiInfoOptions {
            action: "schema".to_string(),
            ..MsiInfoOptions::default()
        };
        assert_eq!(default_opts, cloned_opts);
        assert_ne!(default_opts, different_opts);
        let opts_dbg = format!("{default_opts:?}");
        assert!(opts_dbg.contains("MsiInfoOptions"));

        assert_eq!(run_app(&[]), ExitCode::FAILURE);
        let code = run_env();
        assert_eq!(code, ExitCode::FAILURE);

        drop(fs::remove_dir_all(&temp_dir));
    }
}
