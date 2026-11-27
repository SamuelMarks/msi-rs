//! Strongly-typed exit codes, action modes, repair flags, UI levels, and logging options for `msiexec.exe`.

use crate::error::{MsiError, Result};

/// Standard Windows Installer exit code representation and constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MsiExitCode {
    /// Action completed successfully (`0`).
    Success,
    /// User terminated the installation (`1602`).
    UserExit,
    /// Fatal error occurred during installation (`1603`).
    InstallFailure,
    /// This action is only valid for products that are currently installed (`1605`).
    UnknownProduct,
    /// A restart is required to complete the installation (`3010`).
    SuccessRebootRequired,
    /// Other unmapped Windows Installer exit code.
    Other(u32),
}

/// Standard MSI return code for successful installation (`0`).
pub const ERROR_SUCCESS: u32 = 0;
/// Standard MSI return code when user cancels the operation (`1602`).
pub const ERROR_INSTALL_USEREXIT: u32 = 1602;
/// Standard MSI return code for fatal failure during installation (`1603`).
pub const ERROR_INSTALL_FAILURE: u32 = 1603;
/// Standard MSI return code when product is not currently installed (`1605`).
pub const ERROR_UNKNOWN_PRODUCT: u32 = 1605;
/// Standard MSI return code when operation succeeded but system reboot is required (`3010`).
pub const ERROR_SUCCESS_REBOOT_REQUIRED: u32 = 3010;

impl MsiExitCode {
    /// Converts this [`MsiExitCode`] into its raw numeric Windows Installer return code value (`u32`).
    ///
    /// # Returns
    ///
    /// The numeric exit code (e.g. `0`, `1602`, `1603`, `1605`, `3010`).
    #[must_use]
    pub const fn to_u32(self) -> u32 {
        match self {
            Self::Success => ERROR_SUCCESS,
            Self::UserExit => ERROR_INSTALL_USEREXIT,
            Self::InstallFailure => ERROR_INSTALL_FAILURE,
            Self::UnknownProduct => ERROR_UNKNOWN_PRODUCT,
            Self::SuccessRebootRequired => ERROR_SUCCESS_REBOOT_REQUIRED,
            Self::Other(code) => code,
        }
    }

    /// Converts a raw numeric Windows Installer return code (`u32`) into an [`MsiExitCode`].
    ///
    /// # Arguments
    ///
    /// * `code` - Raw exit code value.
    ///
    /// # Returns
    ///
    /// Corresponding [`MsiExitCode`] variant.
    #[must_use]
    pub const fn from_u32(code: u32) -> Self {
        match code {
            ERROR_SUCCESS => Self::Success,
            ERROR_INSTALL_USEREXIT => Self::UserExit,
            ERROR_INSTALL_FAILURE => Self::InstallFailure,
            ERROR_UNKNOWN_PRODUCT => Self::UnknownProduct,
            ERROR_SUCCESS_REBOOT_REQUIRED => Self::SuccessRebootRequired,
            other => Self::Other(other),
        }
    }
}

impl From<MsiExitCode> for u32 {
    fn from(code: MsiExitCode) -> Self {
        code.to_u32()
    }
}

impl From<u32> for MsiExitCode {
    fn from(code: u32) -> Self {
        Self::from_u32(code)
    }
}

/// Repair mode flags corresponding to `/f[p|o|e|d|c|a|u|m|s|v]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Models the 10 orthogonal MSI /f repair flag switches directly"
)]
pub struct RepairFlags {
    /// `p`: Reinstall only if file is missing.
    pub reinstall_missing: bool,
    /// `o`: Reinstall if file is missing or older version.
    pub reinstall_older: bool,
    /// `e`: Reinstall if file is missing or equal/older version.
    pub reinstall_equal_or_older: bool,
    /// `d`: Reinstall if file is missing or different version.
    pub reinstall_different: bool,
    /// `c`: Reinstall if file is missing or checksum differs.
    pub reinstall_checksum: bool,
    /// `a`: Reinstall all files regardless of checksum/version.
    pub reinstall_all: bool,
    /// `u`: Rewrite all required user registry entries.
    pub rewrite_user_registry: bool,
    /// `m`: Rewrite all required machine registry entries.
    pub rewrite_machine_registry: bool,
    /// `s`: Overwrite all existing shortcuts.
    pub overwrite_shortcuts: bool,
    /// `v`: Run from source and re-cache local package.
    pub recache_source: bool,
}

impl RepairFlags {
    /// Parses a string of repair flag characters.
    ///
    /// # Arguments
    ///
    /// * `flags` - Character sequence (e.g. `"omus"`).
    ///
    /// # Returns
    ///
    /// Parsed [`RepairFlags`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if an unrecognized flag character is encountered.
    pub fn parse(flags: &str) -> Result<Self> {
        let mut res = Self::default();
        for ch in flags.chars() {
            match ch.to_ascii_lowercase() {
                'p' => res.reinstall_missing = true,
                'o' => res.reinstall_older = true,
                'e' => res.reinstall_equal_or_older = true,
                'd' => res.reinstall_different = true,
                'c' => res.reinstall_checksum = true,
                'a' => res.reinstall_all = true,
                'u' => res.rewrite_user_registry = true,
                'm' => res.rewrite_machine_registry = true,
                's' => res.overwrite_shortcuts = true,
                'v' => res.recache_source = true,
                other => {
                    return Err(MsiError::InvalidArgument {
                        argument: format!("/f{other}"),
                        reason: format!("unknown repair flag '{other}'"),
                    });
                }
            }
        }
        Ok(res)
    }
}

impl std::fmt::Display for RepairFlags {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = String::new();
        for (enabled, ch) in [
            (self.reinstall_missing, 'p'),
            (self.reinstall_older, 'o'),
            (self.reinstall_equal_or_older, 'e'),
            (self.reinstall_different, 'd'),
            (self.reinstall_checksum, 'c'),
            (self.reinstall_all, 'a'),
            (self.rewrite_user_registry, 'u'),
            (self.rewrite_machine_registry, 'm'),
            (self.overwrite_shortcuts, 's'),
            (self.recache_source, 'v'),
        ] {
            if enabled {
                s.push(ch);
            }
        }
        if s.is_empty() {
            write!(f, "pecmsu")
        } else {
            write!(f, "{s}")
        }
    }
}

/// Target scope for advertisement (`/j[u|m]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvertiseScope {
    /// `/ju`: Advertise to current user.
    User,
    /// `/jm`: Advertise to all users on this machine.
    Machine,
}

/// Primary execution action mode requested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionMode {
    /// `/i <package>`: Install product.
    Install {
        /// Path to the package file.
        package_path: String,
    },
    /// `/x <package>`: Uninstall product.
    Uninstall {
        /// Path or product code of package to uninstall.
        package_path: String,
    },
    /// `/a <package>`: Administrative installation.
    Administrative {
        /// Path to package file.
        package_path: String,
    },
    /// `/f <flags> <package>`: Repair product.
    Repair {
        /// Specific repair flags.
        flags: RepairFlags,
        /// Path to package file.
        package_path: String,
    },
    /// `/j <scope> <package>`: Advertise product.
    Advertise {
        /// Target scope (user or machine).
        scope: AdvertiseScope,
        /// Path to package file.
        package_path: String,
    },
    /// `/p <patch>`: Apply patch package (`.msp`).
    ApplyPatch {
        /// Path to patch file.
        patch_path: String,
    },
    /// `/Embedding <GUID>`: Out-of-process Custom Action Server host mode.
    Embedding {
        /// Custom Action Server pipe/socket GUID token.
        guid: String,
    },
    /// `/V` or `/regserver` or `/unregserver`: Windows Installer service daemon (`MSIServer`) mode.
    Service,
    /// `/y <module>`: Self-register DLL/OCX module via `DllRegisterServer`.
    RegisterModule {
        /// Path to module to register.
        module_path: String,
    },
    /// `/z <module>`: Unregister DLL/OCX module via `DllUnregisterServer`.
    UnregisterModule {
        /// Path to module to unregister.
        module_path: String,
    },
    /// `/?` or `/h`: Display usage help banner.
    Help,
}

/// High-level execution mode for `msiexec.exe` matching Wine's `programs/msiexec/msiexec.c` dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsiexecMode {
    /// Standard package installation (`/i`, `/package`).
    Install,
    /// Product or patch uninstallation (`/x`, `/uninstall`).
    Uninstall,
    /// Administrative installation (`/a`).
    Administrative,
    /// Product repair (`/f`).
    Repair,
    /// Product advertisement (`/j`, `/ju`, `/jm`).
    Advertise,
    /// Patch application (`/p`, `/update`).
    ApplyPatch,
    /// Out-of-process Custom Action Server (`/Embedding <GUID>`).
    Embedding,
    /// Windows Installer `MSIServer` daemon (`/V`).
    Service,
    /// Register `MSIServer` service (`/regserver`).
    RegServer,
    /// Unregister `MSIServer` service (`/unregserver`).
    UnregServer,
    /// Self-register dynamic module (`/y <module>`).
    RegisterModule,
    /// Self-unregister dynamic module (`/z <module>`).
    UnregisterModule,
    /// Display command-line usage (`/?`, `/h`).
    Help,
}

/// UI display level requested via `/q` options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiLevel {
    /// `/qf`: Full UI (all wizards and dialogs).
    #[default]
    Full,
    /// `/qr`: Reduced UI.
    Reduced,
    /// `/qb`: Basic UI (progress bar only).
    Basic {
        /// Whether Cancel button is disabled (`/qb!`).
        no_cancel: bool,
    },
    /// `/qn`: Quiet / Silent (No UI).
    None,
}

/// Logging mode flags corresponding to `/l[i|w|e|a|r|u|c|m|o|p|v|x|+|!]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Models the 14 orthogonal MSI /l logging flag switches directly"
)]
pub struct LoggingOptions {
    /// Log file destination path.
    pub log_file: String,
    /// `i`: Status messages.
    pub status: bool,
    /// `w`: Non-fatal warnings.
    pub warnings: bool,
    /// `e`: All error messages.
    pub errors: bool,
    /// `a`: Action starts.
    pub action_starts: bool,
    /// `r`: Action-specific records.
    pub action_records: bool,
    /// `u`: User requests.
    pub user_requests: bool,
    /// `c`: Initial UI parameters.
    pub ui_parameters: bool,
    /// `m`: Out of memory / fatal exit.
    pub out_of_memory: bool,
    /// `o`: Out of disk space messages.
    pub out_of_disk: bool,
    /// `p`: Terminal properties.
    pub terminal_props: bool,
    /// `v`: Verbose output.
    pub verbose: bool,
    /// `x`: Extra debugging information.
    pub extra_debugging: bool,
    /// `+`: Append to existing log.
    pub append: bool,
    /// `!`: Flush each line immediately to disk.
    pub flush_immediately: bool,
}

impl LoggingOptions {
    /// Parses logging flags and log file path from argument pair.
    ///
    /// # Arguments
    ///
    /// * `flags` - Flag characters following `/l` (e.g. `"iwearm+!"` or `"*v"`).
    /// * `log_file` - Destination file path.
    ///
    /// # Returns
    ///
    /// Parsed [`LoggingOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if an unrecognized logging flag is encountered.
    pub fn parse<F: AsRef<str>, S: Into<String>>(flags: F, log_file: S) -> Result<Self> {
        Self::parse_impl(flags.as_ref(), log_file.into())
    }

    /// Internal non-generic logging options parser.
    ///
    /// # Arguments
    ///
    /// * `flags` - Character sequence of `/l` logging mode flags (e.g. `"*v"`).
    /// * `log_file` - Filesystem path for the log file.
    ///
    /// # Returns
    ///
    /// Populated [`LoggingOptions`] matching `flags` and `log_file`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if an unrecognized logging flag is encountered.
    fn parse_impl(flags: &str, log_file: String) -> Result<Self> {
        let mut opts = Self {
            log_file,
            ..Self::default()
        };

        for ch in flags.chars() {
            match ch {
                'i' => opts.status = true,
                'w' => opts.warnings = true,
                'e' => opts.errors = true,
                'a' => opts.action_starts = true,
                'r' => opts.action_records = true,
                'u' => opts.user_requests = true,
                'c' => opts.ui_parameters = true,
                'm' => opts.out_of_memory = true,
                'o' => opts.out_of_disk = true,
                'p' => opts.terminal_props = true,
                'v' => opts.verbose = true,
                'x' => opts.extra_debugging = true,
                '+' => opts.append = true,
                '!' => opts.flush_immediately = true,
                '*' => {
                    opts.status = true;
                    opts.warnings = true;
                    opts.errors = true;
                    opts.action_starts = true;
                    opts.action_records = true;
                    opts.user_requests = true;
                    opts.ui_parameters = true;
                    opts.out_of_memory = true;
                    opts.out_of_disk = true;
                    opts.terminal_props = true;
                }
                other => {
                    return Err(MsiError::InvalidArgument {
                        argument: format!("/l{other}"),
                        reason: format!("unknown logging flag '{other}'"),
                    });
                }
            }
        }

        Ok(opts)
    }
}

/// Parses a `/q*` UI level flag suffix into its corresponding [`UiLevel`].
///
/// # Arguments
///
/// * `opt_lower` - Lowercased option text following `/` or `-`.
///
/// # Returns
///
/// `Some(UiLevel)` if `opt_lower` matches a recognized `/q` switch; `None` otherwise.
#[must_use]
pub(super) fn parse_ui_level_flag(opt_lower: &str) -> Option<UiLevel> {
    if opt_lower.starts_with("qn") {
        Some(UiLevel::None)
    } else if opt_lower.starts_with("qb!") || opt_lower.starts_with("qb-!") {
        Some(UiLevel::Basic { no_cancel: true })
    } else if opt_lower.starts_with("qb") {
        Some(UiLevel::Basic { no_cancel: false })
    } else if opt_lower.starts_with("qr") {
        Some(UiLevel::Reduced)
    } else if opt_lower.starts_with("qf") || opt_lower == "q" {
        Some(UiLevel::Full)
    } else {
        None
    }
}

/// Parses an advertise scope character from `/j[u|m]`.
///
/// # Arguments
///
/// * `arg` - Original raw switch token for error diagnostics.
/// * `opt_lower` - Lowercased option text following `/` or `-`.
///
/// # Returns
///
/// Validated [`AdvertiseScope`].
///
/// # Errors
///
/// Returns [`MsiError::InvalidArgument`] if an unrecognized scope character follows `/j`.
pub(super) fn parse_advertise_scope(arg: &str, opt_lower: &str) -> Result<AdvertiseScope> {
    match opt_lower.chars().nth(1) {
        Some('u') => Ok(AdvertiseScope::User),
        Some('m') | None => Ok(AdvertiseScope::Machine),
        Some(other) => Err(MsiError::InvalidArgument {
            argument: arg.to_string(),
            reason: format!("unknown advertise scope '{other}'"),
        }),
    }
}

/// Extracts an option parameter either attached to the switch or from the next CLI token.
///
/// # Arguments
///
/// * `opt` - Option text after stripping `/` or `-`.
/// * `prefix` - Switch prefix string (e.g. `"i"`, `"package"`).
/// * `arg_list` - Full CLI argument list.
/// * `i` - Mutable cursor index into `arg_list`.
///
/// # Returns
///
/// Extracted parameter string.
///
/// # Errors
///
/// Returns [`MsiError::InvalidArgument`] if no value is attached and no next argument exists.
pub(super) fn extract_switch_param(
    opt: &str,
    prefix: &str,
    arg_list: &[String],
    i: &mut usize,
) -> Result<String> {
    let rest = &opt[prefix.len()..];
    if rest.is_empty() {
        *i = (*i).saturating_add(1);
        if *i >= arg_list.len() {
            return Err(MsiError::InvalidArgument {
                argument: format!("/{prefix}"),
                reason: format!("missing argument following /{prefix}"),
            });
        }
        Ok(crate::error::slice_get(arg_list, *i)?.clone())
    } else {
        Ok(rest.to_string())
    }
}

/// Checks whether a token is a valid hex or braced GUID token for `/Embedding <GUID>`.
///
/// # Arguments
///
/// * `token` - Candidate GUID token string.
///
/// # Returns
///
/// `true` if `token` consists of valid hexadecimal digits, hyphens, or surrounding braces.
#[must_use]
pub(super) fn is_valid_embedding_token(token: &str) -> bool {
    let trimmed = token.trim_start_matches('{').trim_end_matches('}');
    !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Parses the GUID argument immediately following `/Embedding`.
///
/// # Arguments
///
/// * `arg_list` - Full CLI argument list.
/// * `i` - Mutable cursor index into `arg_list`.
///
/// # Returns
///
/// Validated `/Embedding` GUID token.
///
/// # Errors
///
/// Returns [`MsiError::CliUsage`] if the GUID token is missing, empty, or malformed.
pub(super) fn parse_embedding_guid(arg_list: &[String], i: &mut usize) -> Result<String> {
    *i = (*i).saturating_add(1);
    let raw = arg_list.get(*i).map_or("", |s| s.trim());
    if raw.is_empty() {
        return Err(MsiError::CliUsage {
            tool: "msiexec",
            reason: "missing GUID argument following /Embedding".to_string(),
        });
    }
    if !is_valid_embedding_token(raw) {
        return Err(MsiError::CliUsage {
            tool: "msiexec",
            reason: format!("invalid /Embedding GUID token '{raw}'"),
        });
    }
    Ok(raw.to_string())
}
