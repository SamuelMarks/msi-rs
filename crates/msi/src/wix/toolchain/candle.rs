//! `WiX` `candle` compiler options and `.wxs` -> `.wixobj` compilation pipeline.

use crate::database::summary_info::Architecture;
use crate::database::tables::core::PropertyRow;
use crate::database::tables::record::FieldValue;
use crate::database::tables::types::PropertyName;
use crate::error::{MsiError, Result};
use crate::wix::preprocessor::PreprocessorContext;
use crate::wix::toolchain::{
    ensure_parent_dir_exists, expand_response_files, is_flag, parse_define_pair, strip_flag_prefix,
    validate_extension,
};
use crate::wix::wixobj::{SectionType, WixObject};
use std::fs;
use std::path::{Path, PathBuf};

/// Command-line options and execution pipeline for the `candle` compiler.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Domain configuration or MSI/WiX option struct models independent boolean flags"
)]
pub struct CandleOptions {
    /// Suppress copyright banner output (`-nologo`).
    pub nologo: bool,
    /// Target architecture (`x86`, `x64`, `arm64`, `ia64`) (`-arch`, `-platform`).
    pub arch: Option<String>,
    /// Preprocessor variable definitions `(Name, Value)` (`-d`, `-define`).
    pub defines: Vec<(String, String)>,
    /// `WiX` extensions to load (`-ext`).
    pub extensions: Vec<String>,
    /// Directory search paths for `<?include ?>` files (`-I`).
    pub include_dirs: Vec<PathBuf>,
    /// Explicit output `.wixobj` file or directory path (`-o`, `-out`).
    pub output: Option<PathBuf>,
    /// Preprocess only to stdout/default `.pp.xml` or specified file (`-p`).
    pub preprocess_only: Option<PathBuf>,
    /// Enforce FIPS-compliant cryptographic algorithms (`-fips`).
    pub fips: bool,
    /// Enforce pedantic schema validation and warnings (`-pedantic`).
    pub pedantic: bool,
    /// Suppress informational status output (`-q`, `-quiet`).
    pub quiet: bool,
    /// Suppress schema validation checks (`-ss`).
    pub suppress_schema: bool,
    /// Suppress specific warning IDs (`-sw<id>`).
    pub suppressed_warnings: Vec<String>,
    /// Suppress all warnings (`-swall`).
    pub suppress_all_warnings: bool,
    /// Enable verbose diagnostic logging (`-v`, `-verbose`).
    pub verbose: bool,
    /// Treat all warnings as fatal errors (`-wx`, `-wxall`).
    pub warnings_as_errors: bool,
    /// Show source trace for diagnostics (`-trace`).
    pub trace: bool,
    /// Suppress marking files as Vital by default (`-sfdvital`).
    pub suppress_vital_files: bool,
    /// Compiled cache directory (`-cc`).
    pub cache_dir: Option<PathBuf>,
    /// Input `.wxs` source files to compile.
    pub sources: Vec<PathBuf>,
}

/// Applies boolean and inline warning flags on [`CandleOptions`], returning `true` when matched.
fn apply_candle_simple_flag(opts: &mut CandleOptions, lower: &str) -> bool {
    match lower {
        "nologo" => opts.nologo = true,
        "pedantic" => opts.pedantic = true,
        "fips" => opts.fips = true,
        "q" | "quiet" => opts.quiet = true,
        "ss" => opts.suppress_schema = true,
        "swall" => opts.suppress_all_warnings = true,
        "v" | "verbose" => opts.verbose = true,
        "wx" | "wxall" => opts.warnings_as_errors = true,
        "trace" => opts.trace = true,
        "sfdvital" => opts.suppress_vital_files = true,
        _ => return false,
    }
    true
}

/// Parses an architecture argument token (`-arch` / `-platform`) for `candle`.
fn parse_candle_arch_arg(args: &[String], idx: &mut usize, flag_label: &str) -> Result<String> {
    *idx = (*idx).saturating_add(1);
    if *idx >= args.len() {
        return Err(MsiError::WixCompiler {
            element: "candle".to_string(),
            message: format!("missing argument value for '{flag_label}'"),
        });
    }
    let parsed = Architecture::parse(crate::error::slice_get(args, *idx)?).map_err(|_| {
        MsiError::UnsupportedArchitecture {
            raw: args.get(*idx).cloned().unwrap_or_default(),
        }
    })?;
    *idx = (*idx).saturating_add(1);
    Ok(parsed.as_wix_str().to_string())
}

/// Applies a single prefixed CLI flag at `args[*idx]` onto `opts`.
fn apply_candle_flag(
    opts: &mut CandleOptions,
    args: &[String],
    idx: &mut usize,
    flag: &str,
) -> Result<()> {
    let lower = flag.to_ascii_lowercase();
    if apply_candle_simple_flag(opts, &lower) {
        *idx = (*idx).saturating_add(1);
    } else if lower == "arch" {
        opts.arch = Some(parse_candle_arch_arg(args, idx, "-arch")?);
    } else if lower == "platform" {
        opts.arch = Some(parse_candle_arch_arg(args, idx, "-platform")?);
    } else if flag.eq_ignore_ascii_case("d") || flag.eq_ignore_ascii_case("define") {
        *idx = (*idx).saturating_add(1);
        if *idx >= args.len() || is_flag(crate::error::slice_get(args, *idx)?) {
            return Err(MsiError::WixCompiler {
                element: "candle".to_string(),
                message: "missing argument value for '-d'".to_string(),
            });
        }
        opts.defines
            .push(parse_define_pair(crate::error::slice_get(args, *idx)?));
        *idx = (*idx).saturating_add(1);
    } else if let Some(def) = flag.strip_prefix(['d', 'D']) {
        opts.defines.push(parse_define_pair(def));
        *idx = (*idx).saturating_add(1);
    } else if lower == "ext" {
        *idx = (*idx).saturating_add(1);
        if *idx >= args.len() || is_flag(crate::error::slice_get(args, *idx)?) {
            return Err(MsiError::WixCompiler {
                element: "candle".to_string(),
                message: "missing argument value for '-ext'".to_string(),
            });
        }
        opts.extensions
            .push(crate::error::slice_get(args, *idx)?.clone());
        *idx = (*idx).saturating_add(1);
    } else if let Some(inc_path) = flag.strip_prefix(['I', 'i']) {
        if inc_path.is_empty() {
            *idx = (*idx).saturating_add(1);
            if *idx >= args.len() {
                return Err(MsiError::WixCompiler {
                    element: "candle".to_string(),
                    message: "missing path for '-I'".to_string(),
                });
            }
            opts.include_dirs
                .push(PathBuf::from(crate::error::slice_get(args, *idx)?));
        } else {
            opts.include_dirs.push(PathBuf::from(inc_path));
        }
        *idx = (*idx).saturating_add(1);
    } else if lower == "o" || lower == "out" {
        *idx = (*idx).saturating_add(1);
        if *idx >= args.len() {
            return Err(MsiError::WixCompiler {
                element: "candle".to_string(),
                message: "missing output path for '-out'".to_string(),
            });
        }
        opts.output = Some(PathBuf::from(crate::error::slice_get(args, *idx)?));
        *idx = (*idx).saturating_add(1);
    } else if let Some(p_str) = flag.strip_prefix(['p', 'P']) {
        opts.preprocess_only = Some(PathBuf::from(p_str));
        *idx = (*idx).saturating_add(1);
    } else if lower == "sw" {
        *idx = (*idx).saturating_add(1);
        if *idx < args.len() && !is_flag(crate::error::slice_get(args, *idx)?) {
            let clean = crate::error::slice_get(args, *idx)?.trim_start_matches(':');
            if !clean.is_empty() {
                opts.suppressed_warnings.push(clean.to_string());
            }
            *idx = (*idx).saturating_add(1);
        }
    } else if let Some(sw_id) = lower.strip_prefix("sw") {
        let clean = sw_id.trim_start_matches(':');
        if !clean.is_empty() {
            opts.suppressed_warnings.push(clean.to_string());
        }
        *idx = (*idx).saturating_add(1);
    } else if let Some(wx_id) = lower.strip_prefix("wx") {
        opts.warnings_as_errors = true;
        let clean = wx_id.trim_start_matches(':');
        if !clean.is_empty() {
            opts.suppressed_warnings.retain(|w| w != clean);
        }
        *idx = (*idx).saturating_add(1);
    } else if lower == "cc" {
        *idx = (*idx).saturating_add(1);
        if *idx >= args.len() {
            return Err(MsiError::WixCompiler {
                element: "candle".to_string(),
                message: "missing cache directory for '-cc'".to_string(),
            });
        }
        opts.cache_dir = Some(PathBuf::from(crate::error::slice_get(args, *idx)?));
        *idx = (*idx).saturating_add(1);
    } else {
        *idx = (*idx).saturating_add(1);
    }
    Ok(())
}

/// Stamps `ProductPlatform` on any `Product` section's `Property` table inside `obj`.
fn stamp_object_product_platform(obj: &mut WixObject, arch_str: &str) -> Result<()> {
    let canonical = Architecture::parse(arch_str)?.as_wix_str().to_string();
    let prop_row = PropertyRow {
        property: PropertyName::from_static("ProductPlatform"),
        value: canonical,
    };
    for sec in &mut obj.sections {
        if sec.section_type == SectionType::Product {
            for tbl in &mut sec.tables {
                if tbl.name == "Property" {
                    tbl.records.retain(|r| {
                        r.get(0) != Some(&FieldValue::String("ProductPlatform".to_string()))
                    });
                    tbl.push_record(prop_row.to_record());
                }
            }
        }
    }
    Ok(())
}

/// Resolves the output `.wixobj` path for a single `src_path`.
fn resolve_candle_output_path(
    src_path: &Path,
    output: Option<&Path>,
    multi_source: bool,
) -> PathBuf {
    match output {
        None => src_path.with_extension("wixobj"),
        Some(out_target) if !multi_source && !out_target.is_dir() => out_target.to_path_buf(),
        Some(out_target) => {
            let stem = src_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("output");
            out_target.join(format!("{stem}.wixobj"))
        }
    }
}

impl CandleOptions {
    /// Creates a new empty [`CandleOptions`].
    ///
    /// # Returns
    ///
    /// Default [`CandleOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments (supporting `-flag`, `/flag`, and `@response` files) into [`CandleOptions`].
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding the executable name.
    ///
    /// # Returns
    ///
    /// Validated [`CandleOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixCompiler`] on missing flag arguments or empty sources, or
    /// [`MsiError::UnsupportedArchitecture`] on unrecognized `-arch`/`-platform` values.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self::new();
        let mut idx = 0;

        while idx < args.len() {
            let arg = crate::error::slice_get(&args, idx)?;
            if let Some(flag) = strip_flag_prefix(arg) {
                apply_candle_flag(&mut opts, &args, &mut idx, flag)?;
            } else {
                opts.sources.push(PathBuf::from(arg));
                idx = idx.saturating_add(1);
            }
        }

        if opts.sources.is_empty() {
            return Err(MsiError::WixCompiler {
                element: "candle".to_string(),
                message: "no source files specified for compilation".to_string(),
            });
        }

        Ok(opts)
    }

    /// Compiles all `.wxs` sources into `.wixobj` files (or `.pp.xml` preprocessed XML when `-p` is active).
    ///
    /// # Returns
    ///
    /// Ordered vector of output `.wixobj` (or preprocessed XML) paths written to disk.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on extension validation, preprocessing, XML compilation, or file I/O failure.
    pub fn execute(&self) -> Result<Vec<PathBuf>> {
        for ext in &self.extensions {
            validate_extension(ext)?;
        }

        let mut outputs = Vec::new();
        let multi_source = self.sources.len() > 1;

        for src_path in &self.sources {
            let content = fs::read_to_string(src_path)?;
            let mut ctx = PreprocessorContext::new();

            if let Some(ref arch_str) = self.arch {
                let parsed_arch = Architecture::parse(arch_str)?;
                ctx.set_build_arch(parsed_arch);
                ctx.define_var("sys.BUILDARCH", parsed_arch.as_wix_str());
                ctx.define_var("arch", parsed_arch.as_wix_str());
            }
            for (k, v) in &self.defines {
                ctx.define_var(k, v);
            }
            for inc in &self.include_dirs {
                ctx.add_include_path(inc);
            }
            if let Some(parent) = src_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                ctx.add_include_path(parent);
            }

            if let Some(ref p_target) = self.preprocess_only {
                let prep = crate::wix::Preprocessor::new();
                let preprocessed = prep.process(&content, &mut ctx)?;
                let out_file = if p_target.as_os_str().is_empty() {
                    src_path.with_extension("pp.xml")
                } else {
                    p_target.clone()
                };
                ensure_parent_dir_exists(&out_file);
                fs::write(&out_file, preprocessed)?;
                outputs.push(out_file);
                continue;
            }

            let mut obj = crate::wix::compile_wix(&content, &mut ctx)?;
            if let Some(ref arch_str) = self.arch {
                stamp_object_product_platform(&mut obj, arch_str)?;
            }

            let out_file =
                resolve_candle_output_path(src_path, self.output.as_deref(), multi_source);
            ensure_parent_dir_exists(&out_file);
            fs::write(&out_file, obj.serialize())?;
            outputs.push(out_file);
        }

        Ok(outputs)
    }
}
