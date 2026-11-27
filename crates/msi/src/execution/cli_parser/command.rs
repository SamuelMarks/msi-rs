//! Wine-compatible `MsiexecCommand` multi-target parser and Windows command-line quote tokenizers.

use super::types::{
    extract_switch_param, parse_advertise_scope, parse_embedding_guid, parse_ui_level_flag,
    AdvertiseScope, LoggingOptions, MsiexecMode, RepairFlags, UiLevel,
};
use crate::error::{MsiError, Result};
use std::collections::HashMap;

/// Strongly-typed command structure representing all Wine `msiexec.exe` options, chained targets, and properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsiexecCommand {
    /// Active execution mode.
    pub mode: MsiexecMode,
    /// Primary target package, patch, product code, or module path.
    pub primary_target: Option<String>,
    /// Additional semicolon-delimited targets (e.g., `/update p1.msp;p2.msp` or `/i pkg1.msi;pkg2.msi`).
    pub additional_targets: Vec<String>,
    /// Optional target package when uninstalling or applying patches (`/uninstall <patch> /package <product>`).
    pub target_package: Option<String>,
    /// Custom Action Server GUID when `mode == MsiexecMode::Embedding`.
    pub embedding_guid: Option<String>,
    /// Repair flags when `mode == MsiexecMode::Repair`.
    pub repair_flags: RepairFlags,
    /// Advertisement scope when `mode == MsiexecMode::Advertise`.
    pub advertise_scope: AdvertiseScope,
    /// User interface display level.
    pub ui_level: UiLevel,
    /// Optional logging configuration.
    pub logging: Option<LoggingOptions>,
    /// Public property overrides (`PROPERTY=Value`).
    pub properties: HashMap<String, String>,
    /// Transforms list specified via `/t <transforms>`.
    pub transforms: Vec<String>,
    /// Language ID specified via `/g <langid>`.
    pub language_id: Option<u16>,
    /// MIF status file name specified via `/m <filename>`.
    pub mif_file: Option<String>,
}

/// Mutable accumulator used while parsing [`MsiexecCommand`].
struct CommandBuilder {
    /// Resolved execution mode, if seen so far.
    mode: Option<MsiexecMode>,
    /// Primary target path or product GUID.
    primary_target: Option<String>,
    /// Additional `;`-separated targets.
    additional_targets: Vec<String>,
    /// Target package for patch or uninstall modes.
    target_package: Option<String>,
    /// `/Embedding` IPC GUID.
    embedding_guid: Option<String>,
    /// `/f` repair flags.
    repair_flags: RepairFlags,
    /// `/j` advertisement scope.
    advertise_scope: AdvertiseScope,
    /// `/q` UI level.
    ui_level: UiLevel,
    /// `/l` logging configuration.
    logging: Option<LoggingOptions>,
    /// Public `KEY=VALUE` property map.
    properties: HashMap<String, String>,
    /// `/t` transform paths.
    transforms: Vec<String>,
    /// `/g` language LCID.
    language_id: Option<u16>,
    /// `/m` status MIF filename.
    mif_file: Option<String>,
}

impl Default for CommandBuilder {
    fn default() -> Self {
        Self {
            mode: None,
            primary_target: None,
            additional_targets: Vec::new(),
            target_package: None,
            embedding_guid: None,
            repair_flags: RepairFlags::default(),
            advertise_scope: AdvertiseScope::Machine,
            ui_level: UiLevel::Full,
            logging: None,
            properties: HashMap::new(),
            transforms: Vec::new(),
            language_id: None,
            mif_file: None,
        }
    }
}

impl CommandBuilder {
    /// Parses a single `/` or `-` prefixed switch into this builder.
    ///
    /// # Arguments
    ///
    /// * `arg` - Full switch token (including `/` or `-`).
    /// * `arg_list` - Complete CLI argument slice.
    /// * `i` - Mutable cursor index into `arg_list`.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the switch and any value argument are consumed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] or [`MsiError::InvalidArgument`] on malformed switches.
    fn parse_switch(&mut self, arg: &str, arg_list: &[String], i: &mut usize) -> Result<()> {
        let opt = &arg[1..];
        let opt_lower = opt.to_ascii_lowercase();

        if self.parse_flag_or_server_switch(&opt_lower, arg_list, i)? {
            return Ok(());
        }
        if let Some(level) = parse_ui_level_flag(&opt_lower) {
            self.ui_level = level;
            return Ok(());
        }
        if self.parse_target_action_switch(arg, opt, &opt_lower, arg_list, i)? {
            return Ok(());
        }
        self.parse_metadata_or_log_switch(arg, opt, &opt_lower, arg_list, i)
    }

    /// Handles mode/flag switches without package paths (`/?`, `/V`, `/regserver`, `/Embedding`, `/quiet`, `/norestart`, etc.).
    ///
    /// # Arguments
    ///
    /// * `opt_lower` - Lowercased option body.
    /// * `arg_list` - Complete CLI argument slice.
    /// * `i` - Mutable cursor index into `arg_list`.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if matched; `Ok(false)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] if `/Embedding` lacks a valid GUID.
    fn parse_flag_or_server_switch(
        &mut self,
        opt_lower: &str,
        arg_list: &[String],
        i: &mut usize,
    ) -> Result<bool> {
        match opt_lower {
            "?" | "h" | "help" | "-help" => self.mode = Some(MsiexecMode::Help),
            "v" => self.mode = Some(MsiexecMode::Service),
            "regserver" | "reg" => self.mode = Some(MsiexecMode::RegServer),
            "unregserver" | "unreg" => self.mode = Some(MsiexecMode::UnregServer),
            "embedding" => {
                let guid = parse_embedding_guid(arg_list, i)?;
                self.mode = Some(MsiexecMode::Embedding);
                self.embedding_guid = Some(guid);
            }
            "quiet" => self.ui_level = UiLevel::None,
            "passive" => {
                self.ui_level = UiLevel::Basic { no_cancel: false };
                self.properties
                    .insert("REBOOTPROMPT".to_string(), "S".to_string());
            }
            "norestart" => {
                self.properties
                    .insert("REBOOT".to_string(), "ReallySuppress".to_string());
            }
            "forcerestart" => {
                self.properties
                    .insert("REBOOT".to_string(), "Force".to_string());
            }
            "promptrestart" => {
                self.properties
                    .insert("REBOOTPROMPT".to_string(), String::new());
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Handles package, patch, repair, advertise, and DLL registration switches (`/i`, `/x`, `/p`, `/a`, `/f`, `/j`, `/y`, `/z`).
    ///
    /// # Arguments
    ///
    /// * `arg` - Original switch string for diagnostics.
    /// * `opt` - Case-preserved option body after `/` or `-`.
    /// * `opt_lower` - Lowercased option body.
    /// * `arg_list` - Complete CLI argument slice.
    /// * `i` - Mutable cursor index into `arg_list`.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if matched; `Ok(false)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if target arguments or flags are invalid.
    fn parse_target_action_switch(
        &mut self,
        arg: &str,
        opt: &str,
        opt_lower: &str,
        arg_list: &[String],
        i: &mut usize,
    ) -> Result<bool> {
        if opt_lower == "package" || opt_lower.starts_with('i') {
            let prefix = if opt_lower.starts_with("package") {
                "package"
            } else {
                "i"
            };
            let val = extract_switch_param(opt, prefix, arg_list, i)?;
            if matches!(
                self.mode,
                Some(MsiexecMode::Uninstall | MsiexecMode::ApplyPatch)
            ) {
                self.target_package = Some(val.clone());
                self.properties.insert("PACKAGE".to_string(), val);
            } else {
                self.mode = Some(MsiexecMode::Install);
                push_semicolon_targets(
                    &val,
                    &mut self.primary_target,
                    &mut self.additional_targets,
                );
            }
        } else if opt_lower == "uninstall" || opt_lower.starts_with('x') {
            let prefix = if opt_lower.starts_with("uninstall") {
                "uninstall"
            } else {
                "x"
            };
            let val = extract_switch_param(opt, prefix, arg_list, i)?;
            self.promote_install_to_target_package();
            self.mode = Some(MsiexecMode::Uninstall);
            push_semicolon_targets(&val, &mut self.primary_target, &mut self.additional_targets);
        } else if opt_lower == "update" || opt_lower.starts_with('p') {
            let prefix = if opt_lower.starts_with("update") {
                "update"
            } else {
                "p"
            };
            let val = extract_switch_param(opt, prefix, arg_list, i)?;
            self.promote_install_to_target_package();
            self.mode = Some(MsiexecMode::ApplyPatch);
            push_semicolon_targets(&val, &mut self.primary_target, &mut self.additional_targets);
        } else if opt_lower.starts_with('a') {
            let val = extract_switch_param(opt, "a", arg_list, i)?;
            self.mode = Some(MsiexecMode::Administrative);
            push_semicolon_targets(&val, &mut self.primary_target, &mut self.additional_targets);
        } else if opt_lower.starts_with('f') {
            self.parse_repair_switch(arg, &opt[1..], arg_list, i)?;
        } else if opt_lower.starts_with('j') {
            self.advertise_scope = parse_advertise_scope(arg, opt_lower)?;
            *i = (*i).saturating_add(1);
            if *i >= arg_list.len() {
                return Err(MsiError::InvalidArgument {
                    argument: arg.to_string(),
                    reason: "missing package path for advertise".to_string(),
                });
            }
            self.mode = Some(MsiexecMode::Advertise);
            push_semicolon_targets(
                crate::error::slice_get(arg_list, *i)?,
                &mut self.primary_target,
                &mut self.additional_targets,
            );
        } else if opt_lower.starts_with('y') {
            self.primary_target = Some(extract_switch_param(opt, "y", arg_list, i)?);
            self.mode = Some(MsiexecMode::RegisterModule);
        } else if opt_lower.starts_with('z') {
            self.primary_target = Some(extract_switch_param(opt, "z", arg_list, i)?);
            self.mode = Some(MsiexecMode::UnregisterModule);
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Promotes a previously parsed `/i` or `/package` primary target into `target_package`.
    fn promote_install_to_target_package(&mut self) {
        if self.mode == Some(MsiexecMode::Install) {
            if let Some(prev_pkg) = self.primary_target.take() {
                self.properties
                    .insert("PACKAGE".to_string(), prev_pkg.clone());
                self.target_package = Some(prev_pkg);
            }
            self.additional_targets.clear();
        }
    }

    /// Parses `/f[flags] <package>` into `repair_flags`, `mode`, and target lists.
    ///
    /// # Arguments
    ///
    /// * `arg` - Original switch string for diagnostics.
    /// * `flag_chars` - Characters attached to `/f`.
    /// * `arg_list` - Complete CLI argument slice.
    /// * `i` - Mutable cursor index into `arg_list`.
    ///
    /// # Returns
    ///
    /// `Ok(())` on valid flags and target path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if repair flags are invalid or package path is missing.
    fn parse_repair_switch(
        &mut self,
        arg: &str,
        flag_chars: &str,
        arg_list: &[String],
        i: &mut usize,
    ) -> Result<()> {
        self.repair_flags = if flag_chars.is_empty() {
            RepairFlags {
                reinstall_older: true,
                ..RepairFlags::default()
            }
        } else {
            RepairFlags::parse(flag_chars)?
        };
        *i = (*i).saturating_add(1);
        if *i >= arg_list.len() {
            return Err(MsiError::InvalidArgument {
                argument: arg.to_string(),
                reason: "missing package path for repair".to_string(),
            });
        }
        self.mode = Some(MsiexecMode::Repair);
        push_semicolon_targets(
            crate::error::slice_get(arg_list, *i)?,
            &mut self.primary_target,
            &mut self.additional_targets,
        );
        Ok(())
    }

    /// Parses `/t`, `/g`, `/m`, and `/l` metadata/logging switches, or returns an unrecognized-option error.
    ///
    /// # Arguments
    ///
    /// * `arg` - Original switch string for diagnostics.
    /// * `opt` - Case-preserved option body.
    /// * `opt_lower` - Lowercased option body.
    /// * `arg_list` - Complete CLI argument slice.
    /// * `i` - Mutable cursor index into `arg_list`.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the switch is handled.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if the switch is unrecognized or malformed.
    fn parse_metadata_or_log_switch(
        &mut self,
        arg: &str,
        opt: &str,
        opt_lower: &str,
        arg_list: &[String],
        i: &mut usize,
    ) -> Result<()> {
        if opt_lower.starts_with('t') && !matches!(opt_lower, "tui" | "-tui") {
            let val = extract_switch_param(opt, "t", arg_list, i)?;
            for t in val.split(';') {
                if !t.is_empty() {
                    self.transforms.push(t.to_string());
                }
            }
            self.properties
                .insert("TRANSFORMS".to_string(), self.transforms.join(";"));
        } else if opt_lower.starts_with('g') {
            let val = extract_switch_param(opt, "g", arg_list, i)?;
            let lang = val.parse::<u16>().map_err(|_| MsiError::InvalidArgument {
                argument: arg.to_string(),
                reason: format!("invalid language ID '{val}'"),
            })?;
            self.language_id = Some(lang);
        } else if opt_lower.starts_with('m') {
            self.mif_file = Some(extract_switch_param(opt, "m", arg_list, i)?);
        } else if opt_lower.starts_with('l') {
            let flag_chars = opt.get(1..).unwrap_or("");
            *i = (*i).saturating_add(1);
            let Some(log_path) = arg_list.get(*i) else {
                return Err(MsiError::InvalidArgument {
                    argument: arg.to_string(),
                    reason: "missing log file path".to_string(),
                });
            };
            self.logging = Some(LoggingOptions::parse(flag_chars, log_path)?);
        } else {
            return Err(MsiError::InvalidArgument {
                argument: arg.to_string(),
                reason: format!("unrecognized command-line option '{arg}'"),
            });
        }
        Ok(())
    }
}

impl MsiexecCommand {
    /// Parses a slice of command-line arguments with full Wine `msiexec.exe` flag parity.
    ///
    /// Supports `/i`, `/package`, `/x`, `/uninstall`, `/a`, `/f`, `/j`, `/p`, `/update`,
    /// `/Embedding <GUID>`, `/V`, `/regserver`, `/unregserver`, `/y`, `/z`, `/t`, `/g`, `/m`,
    /// `/q*`, `/l*`, `/norestart`, `/forcerestart`, `/promptrestart`, `/quiet`, `/passive`,
    /// and `PROPERTY=Value` tokens.
    ///
    /// # Arguments
    ///
    /// * `args` - Iterator of command-line string tokens (excluding executable name).
    ///
    /// # Returns
    ///
    /// Parsed [`MsiexecCommand`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] or [`MsiError::InvalidArgument`] if arguments are missing or invalid.
    pub fn parse<I, S>(args: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let arg_list: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
        Self::parse_strings(&arg_list)
    }

    /// Internal parser operating on a concrete slice of string arguments.
    ///
    /// # Arguments
    ///
    /// * `arg_list` - Concrete command-line argument tokens.
    ///
    /// # Returns
    ///
    /// Parsed [`MsiexecCommand`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CliUsage`] or [`MsiError::InvalidArgument`] if arguments are missing or invalid.
    fn parse_strings(arg_list: &[String]) -> Result<Self> {
        if arg_list.is_empty() {
            return Err(MsiError::CliUsage {
                tool: "msiexec",
                reason: "no arguments provided to msiexec".to_string(),
            });
        }

        let mut builder = CommandBuilder::default();
        let mut i = 0;
        while i < arg_list.len() {
            let arg = crate::error::slice_get(arg_list, i)?;
            if arg.starts_with('/') || arg.starts_with('-') {
                builder.parse_switch(arg, arg_list, &mut i)?;
            } else if let Some((key, val)) = arg.split_once('=') {
                builder
                    .properties
                    .insert(key.to_string(), strip_surrounding_quotes(val));
            } else {
                return Err(MsiError::InvalidArgument {
                    argument: arg.clone(),
                    reason: format!("unexpected argument '{arg}'"),
                });
            }
            i = i.saturating_add(1);
        }

        let Some(resolved_mode) = builder.mode else {
            return Err(MsiError::InvalidArgument {
                argument: "action".to_string(),
                reason: "no action mode specified".to_string(),
            });
        };

        Ok(Self {
            mode: resolved_mode,
            primary_target: builder.primary_target,
            additional_targets: builder.additional_targets,
            target_package: builder.target_package,
            embedding_guid: builder.embedding_guid,
            repair_flags: builder.repair_flags,
            advertise_scope: builder.advertise_scope,
            ui_level: builder.ui_level,
            logging: builder.logging,
            properties: builder.properties,
            transforms: builder.transforms,
            language_id: builder.language_id,
            mif_file: builder.mif_file,
        })
    }
}

/// Splits semicolon-separated target paths into primary and additional target slots.
///
/// # Arguments
///
/// * `raw` - Raw target argument (potentially `;`-separated).
/// * `primary` - Primary target slot populated if currently `None`.
/// * `additional` - Additional targets list receiving subsequent targets.
fn push_semicolon_targets(raw: &str, primary: &mut Option<String>, additional: &mut Vec<String>) {
    for part in raw.split(';') {
        if !part.is_empty() {
            if primary.is_none() {
                *primary = Some(part.to_string());
            } else {
                additional.push(part.to_string());
            }
        }
    }
}

/// Strips outer double quotes from a property value if wrapped.
///
/// # Arguments
///
/// * `val` - Raw property value slice.
///
/// # Returns
///
/// Unquoted string with doubled inner quotes (`""`) unescaped to `"`.
#[must_use]
fn strip_surrounding_quotes(val: &str) -> String {
    if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
        val[1..val.len().saturating_sub(1)].replace("\"\"", "\"")
    } else {
        val.to_string()
    }
}

/// Splits a raw Windows command-line string into tokens replicating Wine's `msiexec.c`
/// quote-preserving `parse_cmd_line` state machine.
///
/// Standalone quoted arguments (`"C:\My Path\app.msi"`) have outer quotes stripped, whereas
/// `PROPERTY="Value With Spaces"` tokens normalize their property assignment into a single argument.
///
/// # Arguments
///
/// * `cmdline` - Raw command line string.
///
/// # Returns
///
/// Vector of parsed argument strings.
#[must_use]
pub fn split_windows_command_line(cmdline: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = cmdline.chars().peekable();

    while let Some(ch) = chars.next() {
        if !in_quotes && ch.is_ascii_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }

        if ch == '\\' {
            consume_backslash_run(&mut chars, &mut current, &mut in_quotes);
            continue;
        }

        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                chars.next();
                current.push('"');
            } else {
                in_quotes = !in_quotes;
            }
            continue;
        }

        current.push(ch);
    }

    if !current.is_empty() {
        tokens.push(current);
    }

    tokens
}

/// Processes a contiguous sequence of `\` characters and any immediately following `"` according to Windows `CommandLineToArgvW` rules.
///
/// # Arguments
///
/// * `chars` - Peekable character iterator positioned right after the first `\`.
/// * `current` - Active token buffer.
/// * `in_quotes` - Mutable flag tracking whether parsing is currently inside double quotes.
fn consume_backslash_run(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    current: &mut String,
    in_quotes: &mut bool,
) {
    let mut backslashes = 1usize;
    while chars.peek() == Some(&'\\') {
        chars.next();
        backslashes = backslashes.saturating_add(1);
    }
    if chars.peek() == Some(&'"') {
        chars.next();
        for _ in 0..(backslashes / 2) {
            current.push('\\');
        }
        if backslashes % 2 == 0 {
            *in_quotes = !*in_quotes;
        } else {
            current.push('"');
        }
    } else {
        for _ in 0..backslashes {
            current.push('\\');
        }
    }
}

/// Normalizes a deferred `RunOnceEx` command-line string by unquoting `/i` or `/package` switches
/// wrapped in quotes, matching Wine's `process_args_from_reg` in `programs/msiexec/msiexec.c`.
///
/// # Arguments
///
/// * `cmdline` - Raw command line stored in a `RunOnceEx` registry entry.
///
/// # Returns
///
/// Normalized command-line string ready for [`split_windows_command_line`].
#[must_use]
pub fn prepare_runonceex_command(cmdline: &str) -> String {
    let mut out = String::with_capacity(cmdline.len());
    let bytes = cmdline.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes.get(i).copied().unwrap_or_default() == b'"'
            && i.saturating_add(2) < bytes.len()
            && (bytes.get(i.saturating_add(1)).copied().unwrap_or_default() == b'/'
                || bytes.get(i.saturating_add(1)).copied().unwrap_or_default() == b'-')
            && bytes
                .get(i.saturating_add(2))
                .copied()
                .unwrap_or_default()
                .eq_ignore_ascii_case(&b'i')
        {
            i = i.saturating_add(1);
            while i < bytes.len() && bytes.get(i).copied().unwrap_or_default() != b'"' {
                out.push(char::from(bytes.get(i).copied().unwrap_or_default()));
                i = i.saturating_add(1);
            }
            if i < bytes.len() {
                out.push(' ');
                i = i.saturating_add(1);
            }
        } else {
            out.push(char::from(bytes.get(i).copied().unwrap_or_default()));
            i = i.saturating_add(1);
        }
    }
    out
}
