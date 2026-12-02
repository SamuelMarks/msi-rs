//! `WiX` `light` linker/binder options and `.wixobj`/`.wixlib` -> `.msi` pipeline.

use crate::database::summary_info::Architecture;
use crate::error::{MsiError, Result};
use crate::package::Package;
use crate::wix::linker::Linker;
use crate::wix::localization::{LocalizationCatalog, WixLocalization};
use crate::wix::toolchain::{
    ensure_parent_dir_exists, expand_response_files, is_flag, maybe_inject_default_ui,
    parse_define_pair, set_or_insert_product_platform, strip_flag_prefix, validate_extension,
    write_external_cabinets,
};
use crate::wix::wixlib::WixLibrary;
use crate::wix::wixobj::WixObject;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// Command-line options and execution pipeline for the `light` linker/binder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Domain configuration or MSI/WiX option struct models independent boolean flags"
)]
pub struct LightOptions {
    /// Suppress copyright banner output (`-nologo`).
    pub nologo: bool,
    /// `WiX` extensions to load (`-ext`).
    pub extensions: Vec<String>,
    /// Ordered culture priority list (`-cultures:`).
    pub cultures: Vec<String>,
    /// Localization `.wxl` files to load (`-loc`).
    pub loc_files: Vec<PathBuf>,
    /// Base directory search paths for binding payload files (`-b`).
    pub base_dirs: Vec<PathBuf>,
    /// Named bind paths mapping identifier to directory (`-bd`).
    pub bind_paths: HashMap<String, PathBuf>,
    /// Output `.msi` package path (`-o`, `-out`).
    pub output: Option<PathBuf>,
    /// Suppress all ICE validation (`-sval`).
    pub suppress_ice: bool,
    /// Specific ICE validation rules to selectively run (`-ice:<ICE>`).
    pub selected_ice: Vec<String>,
    /// Specific ICE validation rules to suppress (`-sice:<ICE>`).
    pub suppressed_ice: Vec<String>,
    /// Specific warning IDs to suppress (`-sw<id>`).
    pub suppressed_warnings: Vec<String>,
    /// Target platform architecture override (`-arch`).
    pub arch: Option<String>,
    /// Suppress all linker warnings (`-swall`).
    pub suppress_all_warnings: bool,
    /// Treat warnings as fatal errors (`-wx`).
    pub warnings_as_errors: bool,
    /// Component-split cabinet layout (one CAB per component).
    pub cab_per_component: bool,
    /// Allow identical rows in database tables (`-ai`).
    pub allow_identical_rows: bool,
    /// Allow unresolved references during linking (`-au`).
    pub allow_unresolved_references: bool,
    /// Bind physical files before assembling cabinets (`-bf`).
    pub bind_files_early: bool,
    /// Drop unrealized registry entries (`-dreg`).
    pub drop_unrealized_registry: bool,
    /// Do not delete temporary binder files on exit (`-notidy`).
    pub no_tidy: bool,
    /// Generate intermediate link output (`.wixpdb`) (`-pdb`).
    pub generate_pdb: bool,
    /// Enforce pedantic warnings (`-pedantic`).
    pub pedantic: bool,
    /// Reuse cabinets from previous build (`-reusecab`).
    pub reuse_cab: bool,
    /// Suppress assembly file processing (`-sa`, `-sma`).
    pub suppress_assemblies: bool,
    /// Suppress ACL and security permission stamping (`-sacl`).
    pub suppress_acls: bool,
    /// Suppress administrative image sequencing actions (`-sadmin`).
    pub suppress_admin_sequences: bool,
    /// Suppress advertisement table generation (`-sadv`).
    pub suppress_advt_sequences: bool,
    /// Suppress file existence validation (`-sc`).
    pub suppress_file_checks: bool,
    /// Suppress payload file layout to disk (`-sf`).
    pub suppress_file_layout: bool,
    /// Suppress automatic file checksum hashing (`-sh`).
    pub suppress_file_hash: bool,
    /// Suppress directory and file layout actions (`-sl`).
    pub suppress_layout: bool,
    /// Suppress intermediate debug database creation (`-spdb`).
    pub suppress_pdb: bool,
    /// Suppress database schema checks (`-ss`).
    pub suppress_schema: bool,
    /// Suppress default UI dialog injection (`-sui`).
    pub suppress_ui: bool,
    /// Timestamp database summary info table (`-ts`).
    pub timestamp_summary_info: bool,
    /// Allow duplicate directory identities from other libraries (`-ad`).
    pub allow_duplicate_directories: bool,
    /// Drop unrealized tables from the output image (`-dut`).
    pub drop_unrealized_tables: bool,
    /// Suppress localization (`-sloc`).
    pub suppress_localization: bool,
    /// Suppress tagging sectionId attribute on rows (`-sts`).
    pub suppress_tag_section_id: bool,
    /// Suppress intermediate file version mismatch checking (`-sv`).
    pub suppress_version_mismatch: bool,
    /// Output wixout format instead of MSI format (`-xo`).
    pub output_wixout: bool,
    /// Verbose diagnostic logging (`-v`, `-verbose`).
    pub verbose: bool,
    /// Reusable cabinet caching directory (`-cc`).
    pub cabinet_cache: Option<PathBuf>,
    /// Parallel compression worker thread count (`-ct`).
    pub compression_threads: Option<usize>,
    /// Late preprocessor defines `(Name, Value)` (`-d`).
    pub defines: Vec<(String, String)>,
    /// Drop unrealized directory identifiers (`-dr`).
    pub drop_unrealized_directories: Vec<String>,
    /// Output file path for unreferenced symbols log (`-usf`).
    pub unreferenced_symbols_file: Option<PathBuf>,
    /// Input intermediate `.wixobj` or `.wixlib` object files.
    pub inputs: Vec<PathBuf>,
}

/// Applies simple boolean switches on [`LightOptions`], returning `true` when matched.
fn apply_light_bool_flag(opts: &mut LightOptions, lower: &str) -> bool {
    match lower {
        "nologo" => opts.nologo = true,
        "sval" => opts.suppress_ice = true,
        "ai" => opts.allow_identical_rows = true,
        "au" => opts.allow_unresolved_references = true,
        "bf" => opts.bind_files_early = true,
        "dreg" => opts.drop_unrealized_registry = true,
        "notidy" => opts.no_tidy = true,
        "pdb" => opts.generate_pdb = true,
        "pedantic" => opts.pedantic = true,
        "reusecab" => opts.reuse_cab = true,
        "sa" | "sma" => opts.suppress_assemblies = true,
        "sacl" => opts.suppress_acls = true,
        "sadmin" => opts.suppress_admin_sequences = true,
        "sadv" => opts.suppress_advt_sequences = true,
        "sc" => opts.suppress_file_checks = true,
        "sf" => opts.suppress_file_layout = true,
        "sh" => opts.suppress_file_hash = true,
        "sl" => opts.suppress_layout = true,
        "spdb" => opts.suppress_pdb = true,
        "ss" => opts.suppress_schema = true,
        "sui" => opts.suppress_ui = true,
        "ad" => opts.allow_duplicate_directories = true,
        "dut" => opts.drop_unrealized_tables = true,
        "sloc" => opts.suppress_localization = true,
        "sts" => opts.suppress_tag_section_id = true,
        "sv" => opts.suppress_version_mismatch = true,
        "wx" | "wxall" => opts.warnings_as_errors = true,
        "xo" => opts.output_wixout = true,
        "swall" => opts.suppress_all_warnings = true,
        "ts" => opts.timestamp_summary_info = true,
        "v" | "verbose" => opts.verbose = true,
        _ => return false,
    }
    true
}

/// Reads an inline or next-token value for a prefix switch (such as `-ct`, `-dr`, `-usf`, `-bd`).
fn read_inline_or_next<'a>(
    args: &'a [String],
    idx: &mut usize,
    flag: &'a str,
    prefix_len: usize,
    missing_msg: &str,
) -> Result<&'a str> {
    if flag.len() == prefix_len {
        *idx = (*idx).saturating_add(1);
        if *idx >= args.len() {
            return Err(MsiError::WixLinker {
                message: missing_msg.to_string(),
            });
        }
        Ok(crate::error::slice_get(args, *idx)?)
    } else {
        Ok(&flag[prefix_len..])
    }
}

/// Reads a mandatory next-token path/string value for a standalone switch (`-cc`, `-loc`, `-b`, `-out`).
fn require_next_light_arg<'a>(
    args: &'a [String],
    idx: &mut usize,
    missing_msg: &str,
) -> Result<&'a str> {
    *idx = (*idx).saturating_add(1);
    if *idx >= args.len() {
        return Err(MsiError::WixLinker {
            message: missing_msg.to_string(),
        });
    }
    Ok(crate::error::slice_get(args, *idx)?)
}

/// Applies warning (`-wx`, `-sw`) and ICE (`-ice:`, `-sice:`) flags on [`LightOptions`].
fn apply_light_diagnostic_flag(
    opts: &mut LightOptions,
    args: &[String],
    idx: &mut usize,
    flag: &str,
    lower: &str,
) -> bool {
    if let Some(wx_id) = lower.strip_prefix("wx") {
        opts.warnings_as_errors = true;
        let clean = wx_id.trim_start_matches(':');
        if !clean.is_empty() {
            opts.suppressed_warnings.retain(|w| w != clean);
        }
        *idx = (*idx).saturating_add(1);
    } else if lower == "sw" {
        *idx = (*idx).saturating_add(1);
        if let Some(next_arg) = args.get(*idx).filter(|a| !is_flag(a)) {
            let clean = next_arg.trim_start_matches(':');
            if !clean.is_empty() {
                opts.suppressed_warnings.push(clean.to_string());
            }
            *idx = (*idx).saturating_add(1);
        }
    } else if let Some(sw) = lower.strip_prefix("sw") {
        let clean = sw.trim_start_matches(':');
        if !clean.is_empty() {
            opts.suppressed_warnings.push(clean.to_string());
        }
        *idx = (*idx).saturating_add(1);
    } else if let Some(ice) = flag.strip_prefix("ice:") {
        opts.selected_ice.push(ice.to_string());
        *idx = (*idx).saturating_add(1);
    } else if let Some(sice) = flag.strip_prefix("sice:") {
        opts.suppressed_ice.push(sice.to_string());
        *idx = (*idx).saturating_add(1);
    } else {
        return false;
    }
    true
}

/// Applies a single prefixed CLI flag at `args[*idx]` onto `opts`.
fn apply_light_flag(
    opts: &mut LightOptions,
    args: &[String],
    idx: &mut usize,
    flag: &str,
) -> Result<()> {
    let lower = flag.to_ascii_lowercase();
    if apply_light_bool_flag(opts, &lower) {
        *idx = (*idx).saturating_add(1);
        return Ok(());
    }
    if apply_light_diagnostic_flag(opts, args, idx, flag, &lower) {
        return Ok(());
    }
    if lower == "arch" {
        let raw = require_next_light_arg(args, idx, "missing architecture argument for '-arch'")?;
        let parsed = Architecture::parse(raw).map_err(|_| MsiError::UnsupportedArchitecture {
            raw: raw.to_string(),
        })?;
        opts.arch = Some(parsed.as_wix_str().to_string());
    } else if lower == "cc" {
        let val = require_next_light_arg(args, idx, "missing cabinet cache directory for '-cc'")?;
        opts.cabinet_cache = Some(PathBuf::from(val));
    } else if lower.starts_with("ct") {
        let ct_str = read_inline_or_next(args, idx, flag, 2, "missing thread count for '-ct'")?;
        if let Ok(threads) = ct_str.parse::<usize>() {
            opts.compression_threads = Some(threads);
        }
    } else if lower.starts_with("dr") {
        let dr_str = read_inline_or_next(args, idx, flag, 2, "missing directory ID for '-dr'")?;
        opts.drop_unrealized_directories.push(dr_str.to_string());
    } else if flag.eq_ignore_ascii_case("d") || flag.eq_ignore_ascii_case("define") {
        *idx = (*idx).saturating_add(1);
        if *idx >= args.len() || is_flag(crate::error::slice_get(args, *idx)?) {
            return Err(MsiError::WixLinker {
                message: "missing argument value for '-d'".to_string(),
            });
        }
        opts.defines
            .push(parse_define_pair(crate::error::slice_get(args, *idx)?));
    } else if let Some(def_str) = flag.strip_prefix(['d', 'D']) {
        opts.defines.push(parse_define_pair(def_str));
    } else if lower.starts_with("usf") {
        let usf = read_inline_or_next(args, idx, flag, 3, "missing output path for '-usf'")?;
        opts.unreferenced_symbols_file = Some(PathBuf::from(usf));
    } else if lower == "ext" {
        *idx = (*idx).saturating_add(1);
        if *idx >= args.len() || is_flag(crate::error::slice_get(args, *idx)?) {
            return Err(MsiError::WixLinker {
                message: "missing argument value for '-ext'".to_string(),
            });
        }
        opts.extensions
            .push(crate::error::slice_get(args, *idx)?.clone());
    } else if lower.starts_with("cultures:") {
        for c in flag[9..].split([';', ',']) {
            let trimmed = c.trim();
            if !trimmed.is_empty() {
                opts.cultures.push(trimmed.to_string());
            }
        }
    } else if lower == "loc" {
        let val = require_next_light_arg(args, idx, "missing argument value for '-loc'")?;
        opts.loc_files.push(PathBuf::from(val));
    } else if lower == "b" {
        let val = require_next_light_arg(args, idx, "missing argument value for '-b'")?;
        opts.base_dirs.push(PathBuf::from(val));
    } else if lower.starts_with("bd") {
        let rest = read_inline_or_next(args, idx, flag, 2, "missing argument value for '-bd'")?;
        if let Some((id, path)) = rest.split_once('=') {
            opts.bind_paths.insert(id.to_string(), PathBuf::from(path));
        }
    } else if lower == "out" || lower == "o" {
        let val = require_next_light_arg(args, idx, "missing argument value for '-out'")?;
        opts.output = Some(PathBuf::from(val));
    }
    *idx = (*idx).saturating_add(1);
    Ok(())
}

impl LightOptions {
    /// Creates a new empty [`LightOptions`].
    ///
    /// # Returns
    ///
    /// Default [`LightOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments (supporting `-flag`, `/flag`, and `@response` files) into [`LightOptions`].
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding the executable name.
    ///
    /// # Returns
    ///
    /// Validated [`LightOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] on missing flag arguments or empty inputs, or
    /// [`MsiError::UnsupportedArchitecture`] on unrecognized `-arch` values.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self::new();
        let mut idx = 0;

        while idx < args.len() {
            let arg = crate::error::slice_get(&args, idx)?;
            if let Some(flag) = strip_flag_prefix(arg) {
                apply_light_flag(&mut opts, &args, &mut idx, flag)?;
            } else {
                opts.inputs.push(PathBuf::from(arg));
                idx = idx.saturating_add(1);
            }
        }

        if opts.inputs.is_empty() {
            return Err(MsiError::WixLinker {
                message: "no input objects specified for linking".to_string(),
            });
        }

        Ok(opts)
    }

    /// Applies linker configuration flags from this [`LightOptions`] onto `linker`.
    fn configure_linker(&self, linker: &mut Linker) {
        for dir in &self.base_dirs {
            linker.add_base_dir(dir);
        }
        for (k, v) in &self.bind_paths {
            linker.add_bind_path(k, v);
        }
        for (k, v) in &self.defines {
            linker.set_wix_variable(k, v);
        }
        if self.suppress_ice {
            linker.set_suppress_ice(true);
        }
        for ice in &self.selected_ice {
            linker.select_ice(ice);
        }
        for ice in &self.suppressed_ice {
            linker.suppress_ice(ice);
        }
        for sw in &self.suppressed_warnings {
            linker.suppress_warning(sw);
        }
        if self.warnings_as_errors {
            linker.set_warnings_as_errors(true);
        }
        if self.suppress_all_warnings {
            linker.set_suppress_all_warnings(true);
        }
        if self.pedantic {
            linker.set_pedantic(true);
        }
        if !self.cultures.is_empty() {
            linker.set_cultures(self.cultures.clone());
        }
        if self.cab_per_component {
            linker.set_cab_per_component(true);
        }
    }

    /// Executes the linker and binder to produce the final `.msi` package on disk.
    ///
    /// # Returns
    ///
    /// Filesystem path to the written `.msi` package.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on extension validation, object deserialization, linking, or file I/O failure.
    pub fn execute(&self) -> Result<PathBuf> {
        for ext in &self.extensions {
            validate_extension(ext)?;
        }

        let mut linker = Linker::new();
        for input_path in &self.inputs {
            if !self.suppress_file_checks {
                if let Some(parent) = input_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    linker.add_base_dir(parent);
                }
            }
            let data = fs::read(input_path)?;
            if let Ok(lib) = WixLibrary::from_bytes(&data) {
                linker.add_library(lib);
            } else {
                linker.add_object(WixObject::deserialize(&data)?);
            }
        }
        if !self.suppress_file_checks {
            linker.add_base_dir(".");
        }

        self.configure_linker(&mut linker);

        let mut loc_catalog = LocalizationCatalog::new();
        for loc_path in &self.loc_files {
            let content = fs::read_to_string(loc_path)?;
            loc_catalog.add_document(WixLocalization::parse(&content)?);
        }
        let primary_cp = loc_catalog.get_primary_codepage(&self.cultures);
        linker.set_localization_catalog(loc_catalog);

        let mut db = linker.link()?;
        maybe_inject_default_ui(&self.extensions, &mut db);

        if let Some(ref arch_str) = self.arch {
            set_or_insert_product_platform(&mut db, arch_str)?;
        }

        let cabs = linker.take_embedded_cabinets();
        let mut package = Package::from_database(db, cabs);
        if let Some(cp) = primary_cp {
            package.summary_info_mut().codepage = Some(cp);
        }

        let out_path = if let Some(ref out) = self.output {
            out.clone()
        } else {
            crate::error::slice_get(&self.inputs, 0)?.with_extension("msi")
        };
        ensure_parent_dir_exists(&out_path);
        package.save(&out_path)?;
        write_external_cabinets(&out_path, linker.take_external_cabinets())?;

        Ok(out_path)
    }
}
