//! Unified `WiX` v4/v5 `wix build` subcommand options and compilation/linking pipeline.

use crate::database::summary_info::Architecture;
use crate::error::{MsiError, Result};
use crate::package::Package;
use crate::wix::linker::Linker;
use crate::wix::localization::{LocalizationCatalog, WixLocalization};
use crate::wix::preprocessor::PreprocessorContext;
use crate::wix::toolchain::{
    ensure_parent_dir_exists, expand_response_files, is_flag, maybe_inject_default_ui,
    parse_define_pair, set_or_insert_product_platform, strip_flag_prefix, validate_extension,
    write_external_cabinets,
};
use crate::wix::wixlib::WixLibrary;
use crate::wix::wixobj::WixObject;
use std::fs;
use std::path::{Path, PathBuf};

/// Subcommand selection for the unified `wix` CLI tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WixSubcommand {
    /// Compiles and links `.wxs`, `.wxl`, `.wixobj`, and `.wixlib` inputs directly into an `.msi`.
    Build(WixBuildOptions),
}

/// Command-line options and execution pipeline for `wix build`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Domain configuration or MSI/WiX option struct models independent boolean flags"
)]
pub struct WixBuildOptions {
    /// Target architecture (`x86`, `x64`, `arm64`, `ia64`) (`-arch`).
    pub arch: Option<String>,
    /// Extension identifiers (`-ext`).
    pub extensions: Vec<String>,
    /// Primary culture specification (`-culture`).
    pub culture: Option<String>,
    /// Base directory paths for payload resolution (`-b`, `-bind-path`).
    pub base_dirs: Vec<PathBuf>,
    /// Output `.msi` package path (`-o`, `-out`, `-output`).
    pub output: Option<PathBuf>,
    /// Preprocessor variable definitions `(Name, Value)` (`-d`, `-define`).
    pub defines: Vec<(String, String)>,
    /// Include search directories for `<?include ?>` (`-I`, `-include`).
    pub include_dirs: Vec<PathBuf>,
    /// Suppress ICE validation (`-sval`, `-suppress-validation`).
    pub suppress_ice: bool,
    /// Specific ICE validation rules to selectively run (`-ice:<ICE>`).
    pub selected_ice: Vec<String>,
    /// Specific ICE validation rules to suppress (`-sice:<ICE>`).
    pub suppressed_ice: Vec<String>,
    /// Suppress all warnings (`-swall`).
    pub suppress_all_warnings: bool,
    /// Specific warning IDs to suppress (`-sw<id>`).
    pub suppressed_warnings: Vec<String>,
    /// Treat all warnings as fatal errors (`-wx`).
    pub warnings_as_errors: bool,
    /// Enforce pedantic schema validation and warnings (`-pedantic`).
    pub pedantic: bool,
    /// Suppress copyright banner output (`-nologo`).
    pub nologo: bool,
    /// Input source files (`.wxs`, `.wxl`, `.wixobj`, `.wixlib`).
    pub sources: Vec<PathBuf>,
}

/// Reads the mandatory next CLI argument token for a `wix build` flag.
fn require_next_wix_arg<'a>(
    args: &'a [String],
    idx: &mut usize,
    flag_label: &str,
) -> Result<&'a str> {
    *idx = (*idx).saturating_add(1);
    if *idx >= args.len() {
        return Err(MsiError::WixCompiler {
            element: "wix".to_string(),
            message: format!("missing argument value for '{flag_label}'"),
        });
    }
    Ok(crate::error::slice_get(args, *idx)?)
}

/// Applies a single prefixed CLI flag at `args[*idx]` onto `opts`.
fn apply_wix_build_flag(
    opts: &mut WixBuildOptions,
    args: &[String],
    idx: &mut usize,
    flag: &str,
) -> Result<()> {
    let lower = flag.to_ascii_lowercase();
    if lower == "arch" {
        let raw = require_next_wix_arg(args, idx, "-arch")?;
        let parsed = Architecture::parse(raw).map_err(|_| MsiError::UnsupportedArchitecture {
            raw: raw.to_string(),
        })?;
        opts.arch = Some(parsed.as_wix_str().to_string());
    } else if lower == "ext" {
        *idx = (*idx).saturating_add(1);
        if *idx >= args.len() || is_flag(crate::error::slice_get(args, *idx)?) {
            return Err(MsiError::WixCompiler {
                element: "wix".to_string(),
                message: "missing argument value for '-ext'".to_string(),
            });
        }
        opts.extensions
            .push(crate::error::slice_get(args, *idx)?.clone());
    } else if lower == "culture" {
        opts.culture = Some(require_next_wix_arg(args, idx, "-culture")?.to_string());
    } else if lower == "b" || lower == "bind-path" {
        opts.base_dirs
            .push(PathBuf::from(require_next_wix_arg(args, idx, "-b")?));
    } else if lower == "i" || lower == "include" {
        opts.include_dirs
            .push(PathBuf::from(require_next_wix_arg(args, idx, "-I")?));
    } else if lower == "o" || lower == "out" || lower == "output" {
        opts.output = Some(PathBuf::from(require_next_wix_arg(args, idx, "-o")?));
    } else if flag.eq_ignore_ascii_case("d") || flag.eq_ignore_ascii_case("define") {
        let def_str = require_next_wix_arg(args, idx, "-d")?;
        opts.defines.push(parse_define_pair(def_str));
    } else if let Some(def) = flag.strip_prefix(['d', 'D']) {
        opts.defines.push(parse_define_pair(def));
    } else if lower == "sval" || lower == "suppress-validation" {
        opts.suppress_ice = true;
    } else if lower == "pedantic" {
        opts.pedantic = true;
    } else if lower == "nologo" {
        opts.nologo = true;
    } else if lower == "swall" {
        opts.suppress_all_warnings = true;
    } else if lower == "wx" {
        opts.warnings_as_errors = true;
    } else if let Some(sw_id) = lower.strip_prefix("sw") {
        opts.suppressed_warnings.push(sw_id.to_string());
    } else if let Some(wx_id) = lower.strip_prefix("wx") {
        if wx_id != "all" {
            opts.warnings_as_errors = true;
        }
    } else if let Some(ice) = flag.strip_prefix("ice:") {
        opts.selected_ice.push(ice.to_string());
    } else if let Some(sice) = flag.strip_prefix("sice:") {
        opts.suppressed_ice.push(sice.to_string());
    }
    *idx = (*idx).saturating_add(1);
    Ok(())
}

impl WixBuildOptions {
    /// Creates a new empty [`WixBuildOptions`].
    ///
    /// # Returns
    ///
    /// Default [`WixBuildOptions`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses CLI arguments for `wix build` (supporting `@response` file expansion).
    ///
    /// # Arguments
    ///
    /// * `raw_args` - Command-line argument slice excluding executable name.
    ///
    /// # Returns
    ///
    /// Validated [`WixBuildOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixCompiler`] on missing flag arguments or empty sources, or
    /// [`MsiError::UnsupportedArchitecture`] on unrecognized `-arch` values.
    pub fn parse(raw_args: &[String]) -> Result<Self> {
        let args = expand_response_files(raw_args)?;
        let mut opts = Self::new();
        let mut idx = usize::from(
            !args.is_empty() && crate::error::slice_get(&args, 0)?.eq_ignore_ascii_case("build"),
        );

        while idx < args.len() {
            let arg = crate::error::slice_get(&args, idx)?;
            if let Some(flag) = strip_flag_prefix(arg) {
                apply_wix_build_flag(&mut opts, &args, &mut idx, flag)?;
            } else {
                opts.sources.push(PathBuf::from(arg));
                idx = idx.saturating_add(1);
            }
        }

        if opts.sources.is_empty() {
            return Err(MsiError::WixCompiler {
                element: "wix".to_string(),
                message: "no source files specified for wix build".to_string(),
            });
        }

        Ok(opts)
    }

    /// Partitions `self.sources` into `(wxs_sources, loc_files, obj_files, lib_files)`.
    fn partition_sources(&self) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
        let mut wxs_sources = Vec::new();
        let mut loc_files = Vec::new();
        let mut obj_files = Vec::new();
        let mut lib_files = Vec::new();

        for s in &self.sources {
            if s.extension().is_some_and(|e| e.eq_ignore_ascii_case("wxl")) {
                loc_files.push(s.clone());
            } else if s
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("wixobj"))
            {
                obj_files.push(s.clone());
            } else if s
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("wixlib"))
            {
                lib_files.push(s.clone());
            } else {
                wxs_sources.push(s.clone());
            }
        }

        (wxs_sources, loc_files, obj_files, lib_files)
    }

    /// Configures `linker` from this [`WixBuildOptions`] instance.
    pub(crate) fn configure_linker(&self, linker: &mut Linker) {
        for dir in &self.base_dirs {
            linker.add_base_dir(dir);
        }
        for (k, v) in &self.defines {
            linker.set_wix_variable(k, v);
        }
        if self.suppress_ice {
            linker.set_suppress_ice(true);
        }
        for rule in &self.suppressed_ice {
            linker.suppress_ice(rule);
        }
        for rule in &self.selected_ice {
            linker.select_ice(rule);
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
        if let Some(ref c) = self.culture {
            linker.set_cultures(vec![c.clone()]);
        }
    }

    /// Compiles a single `.wxs` file into an in-memory [`WixObject`].
    fn compile_wxs_file(&self, src: &Path) -> Result<WixObject> {
        let content = fs::read_to_string(src)?;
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
        if let Some(parent) = src.parent().filter(|p| !p.as_os_str().is_empty()) {
            ctx.add_include_path(parent);
        }
        crate::wix::compile_wix(&content, &mut ctx)
    }

    /// Compiles and links all configured sources directly into an `.msi` package on disk.
    ///
    /// # Returns
    ///
    /// Filesystem path to the generated `.msi` package.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on extension validation, compilation, linking, or file I/O failure.
    pub fn execute(&self) -> Result<PathBuf> {
        for ext in &self.extensions {
            validate_extension(ext)?;
        }

        let (wxs_sources, loc_files, obj_files, lib_files) = self.partition_sources();
        let mut linker = Linker::new();

        for lib_path in &lib_files {
            linker.add_library(WixLibrary::from_bytes(&fs::read(lib_path)?)?);
        }
        for obj_path in &obj_files {
            if let Some(parent) = obj_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                linker.add_base_dir(parent);
            }
            linker.add_object(WixObject::deserialize(&fs::read(obj_path)?)?);
        }
        for src in &wxs_sources {
            if let Some(parent) = src.parent().filter(|p| !p.as_os_str().is_empty()) {
                linker.add_base_dir(parent);
            }
            linker.add_object(self.compile_wxs_file(src)?);
        }
        linker.add_base_dir(".");

        self.configure_linker(&mut linker);

        let mut loc_catalog = LocalizationCatalog::new();
        for loc_path in &loc_files {
            loc_catalog.add_document(WixLocalization::parse(&fs::read_to_string(loc_path)?)?);
        }
        let primary_cp = self
            .culture
            .as_ref()
            .and_then(|c| loc_catalog.get_primary_codepage(std::slice::from_ref(c)));
        linker.set_localization_catalog(loc_catalog);

        let mut db = linker.link()?;
        maybe_inject_default_ui(&self.extensions, &mut db);

        if let Some(ref arch_str) = self.arch {
            set_or_insert_product_platform(&mut db, arch_str)?;
        }

        let mut package = Package::from_database(db, linker.take_embedded_cabinets());
        if let Some(cp) = primary_cp {
            package.summary_info_mut().codepage = Some(cp);
        }

        let out_path = if let Some(ref out) = self.output {
            out.clone()
        } else {
            crate::error::slice_get(&self.sources, 0)?.with_extension("msi")
        };
        ensure_parent_dir_exists(&out_path);
        package.save(&out_path)?;
        write_external_cabinets(&out_path, linker.take_external_cabinets())?;

        Ok(out_path)
    }
}
