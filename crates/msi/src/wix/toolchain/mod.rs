//! `WiX` toolchain CLI option parsers, binary discovery, and build pipelines.
//!
//! Decomposes the `WiX` command-line toolchain across dedicated domain modules:
//! - [`candle`]: [`CandleOptions`] (`.wxs` -> `.wixobj` compiler).
//! - [`light`]: [`LightOptions`] (`.wixobj`/`.wixlib` -> `.msi` linker and binder).
//! - [`lit`]: [`LitOptions`] (`.wixobj` -> `.wixlib` library archiver).
//! - [`dark`]: [`DarkOptions`] (`.msi` -> `.wxs` package decompiler).
//! - [`heat`]: [`HeatOptions`] (filesystem/registry -> `.wxs` fragment harvester).
//! - [`torch`]: [`TorchOptions`] (baseline/updated `.msi` -> `.mst` transform generator).
//! - [`pyro`]: [`PyroOptions`] (`.wixobj` + `.mst` -> `.msp` patch assembler).
//! - [`smoke`]: [`SmokeOptions`] (`.msi` ICE consistency validator).
//! - [`wix_build`]: [`WixBuildOptions`] and [`WixSubcommand`] (`wix build` pipeline).

pub mod candle;
pub mod dark;
pub mod heat;
pub mod light;
pub mod lit;
pub mod pyro;
pub mod smoke;
pub mod torch;
pub mod wix_build;

pub use candle::CandleOptions;
pub use dark::DarkOptions;
pub use heat::HeatOptions;
pub use light::LightOptions;
pub use lit::LitOptions;
pub use pyro::PyroOptions;
pub use smoke::SmokeOptions;
pub use torch::TorchOptions;
pub use wix_build::{WixBuildOptions, WixSubcommand};

use crate::database::summary_info::Architecture;
use crate::database::tables::core::PropertyRow;
use crate::database::tables::record::FieldValue;
use crate::database::tables::types::PropertyName;
use crate::error::{MsiError, Result};
use crate::wix::linker::LinkedDatabase;
use crate::wix::ui_library::{inject_ui_library, WixUiDialogSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Updates or inserts the `ProductPlatform` property in `db` for `arch_str`.
pub(crate) fn set_or_insert_product_platform(
    db: &mut LinkedDatabase,
    arch_str: &str,
) -> Result<()> {
    let canonical = Architecture::parse(arch_str)
        .map_err(|_| MsiError::UnsupportedArchitecture {
            raw: arch_str.to_string(),
        })?
        .as_wix_str()
        .to_string();
    let props = db.tables.entry("Property".to_string()).or_default();
    props.retain(|r| r.get(0) != Some(&FieldValue::String("ProductPlatform".to_string())));
    let row = PropertyRow {
        property: PropertyName::from_static("ProductPlatform"),
        value: canonical,
    };
    db.add_record("Property", row.to_record());
    Ok(())
}

/// Injects the default `WixUI_InstallDir` dialog set when `WixUIExtension` is enabled and `Dialog` is empty.
pub(crate) fn maybe_inject_default_ui(extensions: &[String], db: &mut LinkedDatabase) {
    let needs_ui = extensions.iter().any(|ext| {
        ext.eq_ignore_ascii_case("wixuiextension")
            || ext.eq_ignore_ascii_case("wixtoolset.ui.wixext")
    });
    if needs_ui && db.get_records("Dialog").is_empty() {
        drop(inject_ui_library(
            db,
            WixUiDialogSet::InstallDir,
            None,
            None,
            None,
        ));
        crate::wix::linker::section_merger::generate_validation_table(db);
    }
}

/// Writes external cabinet archives alongside `out_path`.
pub(crate) fn write_external_cabinets(
    out_path: &Path,
    ext_cabs: std::collections::HashMap<String, Vec<u8>>,
) -> Result<()> {
    for (cab_name, cab_bytes) in ext_cabs {
        let cab_path = match out_path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.join(&cab_name),
            _ => PathBuf::from(&cab_name),
        };
        ensure_parent_dir_exists(&cab_path);
        fs::write(cab_path, cab_bytes)?;
    }
    Ok(())
}

/// Parses a `Key=Value` or bare `Key` preprocessor definition string into `(Key, Value)`.
pub(crate) fn parse_define_pair(def_str: &str) -> (String, String) {
    if let Some((k, v)) = def_str.split_once('=') {
        (k.to_string(), v.to_string())
    } else {
        (def_str.to_string(), "1".to_string())
    }
}

/// Validates and standardizes a `WiX` extension name passed via `-ext`.
///
/// # Arguments
///
/// * `ext_arg` - Extension identifier or path passed on the command line.
///
/// # Returns
///
/// Canonical static extension identifier string.
///
/// # Errors
///
/// Returns [`MsiError::WixExtension`] when `ext_arg` names an external `.dll` or `.exe` assembly.
pub fn validate_extension(ext_arg: &str) -> Result<&'static str> {
    let trimmed = ext_arg.trim();
    let lower = trimmed.to_ascii_lowercase();
    #[allow(
        clippy::case_sensitive_file_extension_comparisons,
        reason = "Extension check operates on already-normalized or exact-case suffix"
    )]
    if lower.ends_with(".dll") || lower.ends_with(".exe") {
        return Err(MsiError::WixExtension {
            extension: trimmed.to_string(),
            message: format!(
                "unsupported external .NET extension assembly '{trimmed}': msi-rs provides native built-in extensions (WixUIExtension, WixUtilExtension, WixFirewallExtension, WixNetFxExtension, WixBalExtension, WixHttpExtension, WixIIsExtension, WixSqlExtension, WixComPlusExtension, WixDependencyExtension)"
            ),
        });
    }

    let mut norm = lower.as_str();
    if let Some(rest) = norm.strip_prefix("wixtoolset.") {
        norm = rest;
    }
    if let Some(rest) = norm.strip_prefix("wix") {
        norm = rest;
    }
    if let Some(rest) = norm.strip_suffix(".wixext") {
        norm = rest;
    }
    if let Some(rest) = norm.strip_suffix("extension") {
        norm = rest;
    }

    match norm {
        "ui" => Ok("WixUIExtension"),
        "util" => Ok("WixUtilExtension"),
        "firewall" => Ok("WixFirewallExtension"),
        "bal" => Ok("WixBalExtension"),
        "netfx" => Ok("WixNetFxExtension"),
        "http" => Ok("WixHttpExtension"),
        "iis" => Ok("WixIIsExtension"),
        "sql" => Ok("WixSqlExtension"),
        "complus" => Ok("WixComPlusExtension"),
        "dependency" => Ok("WixDependencyExtension"),
        _ => Ok("CustomExtension"),
    }
}

/// Discovered filesystem paths to `WiX` toolchain executables.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WixToolchainDiscovery {
    /// Discovered path to the `candle` compiler executable.
    pub candle: PathBuf,
    /// Discovered path to the `light` linker executable.
    pub light: PathBuf,
    /// Optional discovered path to the unified `wix` CLI executable.
    pub wix: Option<PathBuf>,
}

impl WixToolchainDiscovery {
    /// Discovers `WiX` toolchain executables (`candle`, `light`, and optionally `wix`).
    ///
    /// # Arguments
    ///
    /// * `hint_dir` - Optional installation root directory searched before environment variables.
    ///
    /// # Returns
    ///
    /// Populated [`WixToolchainDiscovery`] containing resolved executable paths.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] if either `candle` or `light` is missing from all search paths.
    pub fn discover(hint_dir: Option<&Path>) -> Result<Self> {
        let cpack_root = std::env::var_os("CPACK_WIX_ROOT").map(PathBuf::from);
        let wix_env = std::env::var_os("WIX").map(PathBuf::from);
        let path_var = std::env::var_os("PATH").unwrap_or_default();
        let path_dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();

        Self::discover_with_search_dirs(
            hint_dir,
            cpack_root.as_deref(),
            wix_env.as_deref(),
            &path_dirs,
        )
    }

    /// Discovers `WiX` toolchain executables across explicit candidate search directories.
    ///
    /// # Arguments
    ///
    /// * `hint_dir` - Optional explicit root hint directory (`hint_dir/bin` and `hint_dir`).
    /// * `cpack_wix_root` - Optional `CPACK_WIX_ROOT` directory.
    /// * `wix_root` - Optional `WIX` installation root directory.
    /// * `path_dirs` - Ordered slice of `PATH` search directories.
    ///
    /// # Returns
    ///
    /// Populated [`WixToolchainDiscovery`] containing resolved executable paths.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] if either `candle` or `light` cannot be found.
    pub fn discover_with_search_dirs(
        hint_dir: Option<&Path>,
        cpack_wix_root: Option<&Path>,
        wix_root: Option<&Path>,
        path_dirs: &[PathBuf],
    ) -> Result<Self> {
        let mut candidates = Vec::new();
        for root in [hint_dir, cpack_wix_root, wix_root].into_iter().flatten() {
            candidates.push(root.join("bin"));
            candidates.push(root.to_path_buf());
        }
        candidates.extend(path_dirs.iter().cloned());

        let probe_binary = |name: &str| -> Option<PathBuf> {
            for dir in &candidates {
                for candidate in [dir.join(name), dir.join(format!("{name}.exe"))] {
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
            None
        };

        let candle = probe_binary("candle").ok_or_else(|| MsiError::WixLinker {
            message: "could not discover 'candle' executable in search paths".to_string(),
        })?;
        let light = probe_binary("light").ok_or_else(|| MsiError::WixLinker {
            message: "could not discover 'light' executable in search paths".to_string(),
        })?;
        let wix = probe_binary("wix");

        Ok(Self { candle, light, wix })
    }
}

/// Strips a leading CLI flag prefix (`--`, `-`, or single-segment `/`) from `arg`.
#[allow(
    clippy::option_if_let_else,
    reason = "Explicit match/if-let control flow is clearer than nested map_or_else closures"
)]
pub(crate) fn strip_flag_prefix(arg: &str) -> Option<&str> {
    if let Some(rest) = arg.strip_prefix("--") {
        Some(rest)
    } else if let Some(rest) = arg.strip_prefix('-') {
        Some(rest)
    } else {
        arg.strip_prefix('/').filter(|&rest| !rest.contains('/'))
    }
}

/// Returns whether `arg` starts with a response-file `@` marker or CLI switch prefix (`-`, `--`, `/`).
///
/// # Arguments
///
/// * `arg` - Raw command-line token to classify.
///
/// # Returns
///
/// `true` when `arg` is a flag or `@response` token; `false` when `arg` is a positional path or value.
#[must_use]
pub fn is_flag(arg: &str) -> bool {
    arg.starts_with('@') || strip_flag_prefix(arg).is_some()
}

/// Ensures the parent directory of `path` exists when `path` contains a non-empty parent component.
pub(crate) fn ensure_parent_dir_exists(path: &Path) {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            drop(fs::create_dir_all(parent));
        }
    }
}

/// Tokenizes response-file text while honoring quotes, `#`/`;` comment lines, and backslash escapes.
fn parse_response_file_tokens(content: &str) -> Vec<String> {
    const SINGLE_QUOTE: char = 39 as char;
    const TAB_CHAR: char = 9 as char;
    const BACKSLASH: char = 92 as char;

    let mut tokens = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let mut cur = String::new();
        let mut in_quote = None;
        let mut chars = trimmed.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '"' | SINGLE_QUOTE => {
                    if in_quote == Some(ch) {
                        in_quote = None;
                    } else if in_quote.is_none() {
                        in_quote = Some(ch);
                    } else {
                        cur.push(ch);
                    }
                }
                ' ' | TAB_CHAR if in_quote.is_none() => {
                    if !cur.is_empty() {
                        tokens.push(cur);
                        cur = String::new();
                    }
                }
                BACKSLASH => {
                    if let Some(&next) = chars.peek() {
                        if next == '"' || next == SINGLE_QUOTE || next == BACKSLASH {
                            cur.push(next);
                            chars.next();
                            continue;
                        }
                    }
                    cur.push(BACKSLASH);
                }
                _ => cur.push(ch),
            }
        }
        if !cur.is_empty() {
            tokens.push(cur);
        }
    }
    tokens
}

/// Recursively expands `@response_file` tokens up to a maximum nesting depth of 16.
fn expand_response_files_recursive(args: &[String], depth: usize) -> Result<Vec<String>> {
    if depth > 16 {
        return Err(MsiError::WixCompiler {
            element: "response_file".to_string(),
            message: "maximum response file recursion depth exceeded".to_string(),
        });
    }
    let mut expanded = Vec::new();
    for arg in args {
        if let Some(rsp_path_str) = arg.strip_prefix('@') {
            let rsp_path = PathBuf::from(rsp_path_str);
            let content = fs::read_to_string(&rsp_path)?;
            let parsed_tokens = parse_response_file_tokens(&content);
            let nested = expand_response_files_recursive(&parsed_tokens, depth.saturating_add(1))?;
            expanded.extend(nested);
        } else {
            expanded.push(arg.clone());
        }
    }
    Ok(expanded)
}

/// Expands all `@response_file` tokens in `args`.
pub(crate) fn expand_response_files(args: &[String]) -> Result<Vec<String>> {
    expand_response_files_recursive(args, 0)
}

#[cfg(test)]
mod tests_candle_light;
#[cfg(test)]
mod tests_tools;
#[cfg(test)]
mod tests_wix_discovery;
