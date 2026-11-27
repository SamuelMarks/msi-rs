//! `MsiExecOptions` CLI parser, interactive TUI launcher, transaction runner, and log writer.

use super::types::{
    extract_switch_param, parse_advertise_scope, parse_embedding_guid, parse_ui_level_flag,
    ActionMode, AdvertiseScope, LoggingOptions, MsiExitCode, RepairFlags, UiLevel,
};
use crate::error::{MsiError, Result};
use crate::execution::costing::DiskCostEngine;
use crate::execution::custom_action_server::CustomActionServer;
use crate::execution::properties::EvaluationContext;
use crate::execution::transaction::{Transaction, WorkerContext};
use crate::package::Package;
use std::collections::HashMap;
use std::path::Path;

/// Fully parsed command-line configuration for `msiexec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsiExecOptions {
    /// Action mode to execute.
    pub action: ActionMode,
    /// User interface display level.
    pub ui_level: UiLevel,
    /// Optional logging configuration.
    pub logging: Option<LoggingOptions>,
    /// Public property overrides (`PROPERTY=Value`).
    pub properties: HashMap<String, String>,
    /// Whether interactive terminal user interface (TUI) is requested.
    pub tui: bool,
}

/// Mutable accumulator used while parsing [`MsiExecOptions`].
#[derive(Default)]
struct OptionsBuilder {
    /// Selected action mode, if parsed yet.
    action: Option<ActionMode>,
    /// UI display level.
    ui_level: UiLevel,
    /// Optional logging configuration.
    logging: Option<LoggingOptions>,
    /// Public `KEY=VALUE` overrides.
    properties: HashMap<String, String>,
    /// Whether interactive TUI mode was explicitly requested.
    tui: bool,
}

impl OptionsBuilder {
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

        if self.parse_mode_or_ui_flag(&opt_lower, arg_list, i)? {
            return Ok(());
        }
        if let Some(level) = parse_ui_level_flag(&opt_lower) {
            self.ui_level = level;
            return Ok(());
        }
        if self.parse_action_target_switch(arg, opt, &opt_lower, arg_list, i)? {
            return Ok(());
        }
        self.parse_meta_or_log_switch(arg, opt, &opt_lower, arg_list, i)
    }

    /// Handles service/help/embedding/TUI/reboot/quiet switches that do not take package paths.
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
    fn parse_mode_or_ui_flag(
        &mut self,
        opt_lower: &str,
        arg_list: &[String],
        i: &mut usize,
    ) -> Result<bool> {
        match opt_lower {
            "?" | "h" | "help" | "-help" => self.action = Some(ActionMode::Help),
            "v" | "regserver" | "reg" | "unregserver" | "unreg" => {
                self.action = Some(ActionMode::Service);
            }
            "embedding" => {
                let guid = parse_embedding_guid(arg_list, i)?;
                self.action = Some(ActionMode::Embedding { guid });
            }
            "tui" | "-tui" | "console" | "-console" => self.tui = true,
            "quiet" => self.ui_level = UiLevel::None,
            "passive" => self.ui_level = UiLevel::Basic { no_cancel: false },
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

    /// Handles `/i`, `/x`, `/a`, `/f`, `/j`, `/p`, `/y`, and `/z` target-bearing switches.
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
    /// `Ok(true)` if matched; `Ok(false)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if target arguments or flags are invalid.
    fn parse_action_target_switch(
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
            let path = extract_switch_param(opt, prefix, arg_list, i)?;
            if matches!(
                self.action,
                Some(ActionMode::ApplyPatch { .. } | ActionMode::Uninstall { .. })
            ) {
                self.properties.insert("PACKAGE".to_string(), path);
            } else {
                let first = path.split(';').next().unwrap_or(&path).to_string();
                self.action = Some(ActionMode::Install {
                    package_path: first,
                });
            }
        } else if opt_lower == "uninstall" || opt_lower.starts_with('x') {
            let prefix = if opt_lower.starts_with("uninstall") {
                "uninstall"
            } else {
                "x"
            };
            let path = extract_switch_param(opt, prefix, arg_list, i)?;
            if let Some(ActionMode::Install {
                package_path: ref prev,
            }) = self.action
            {
                self.properties.insert("PACKAGE".to_string(), prev.clone());
            }
            let first = path.split(';').next().unwrap_or(&path).to_string();
            self.action = Some(ActionMode::Uninstall {
                package_path: first,
            });
        } else if opt_lower.starts_with('a') {
            let package_path = extract_switch_param(opt, "a", arg_list, i)?;
            self.action = Some(ActionMode::Administrative { package_path });
        } else if opt_lower.starts_with('f') {
            self.parse_repair_action(arg, &opt[1..], arg_list, i)?;
        } else if opt_lower.starts_with('j') {
            let scope = parse_advertise_scope(arg, opt_lower)?;
            *i = (*i).saturating_add(1);
            if *i >= arg_list.len() {
                return Err(MsiError::InvalidArgument {
                    argument: arg.to_string(),
                    reason: "missing package path for advertise".to_string(),
                });
            }
            self.action = Some(ActionMode::Advertise {
                scope,
                package_path: crate::error::slice_get(arg_list, *i)?.clone(),
            });
        } else if opt_lower == "update" || opt_lower.starts_with('p') {
            let prefix = if opt_lower.starts_with("update") {
                "update"
            } else {
                "p"
            };
            let path = extract_switch_param(opt, prefix, arg_list, i)?;
            if let Some(ActionMode::Install {
                package_path: ref prev,
            }) = self.action
            {
                self.properties.insert("PACKAGE".to_string(), prev.clone());
            }
            let first = path.split(';').next().unwrap_or(&path).to_string();
            self.action = Some(ActionMode::ApplyPatch { patch_path: first });
        } else if opt_lower.starts_with('y') {
            let module_path = extract_switch_param(opt, "y", arg_list, i)?;
            self.action = Some(ActionMode::RegisterModule { module_path });
        } else if opt_lower.starts_with('z') {
            let module_path = extract_switch_param(opt, "z", arg_list, i)?;
            self.action = Some(ActionMode::UnregisterModule { module_path });
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Parses `/f[flags] <package>` into [`ActionMode::Repair`].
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
    /// `Ok(())` when repair action is populated.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if repair flags are invalid or package path is missing.
    fn parse_repair_action(
        &mut self,
        arg: &str,
        flag_chars: &str,
        arg_list: &[String],
        i: &mut usize,
    ) -> Result<()> {
        let flags = if flag_chars.is_empty() {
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
        self.action = Some(ActionMode::Repair {
            flags,
            package_path: crate::error::slice_get(arg_list, *i)?.clone(),
        });
        Ok(())
    }

    /// Parses `/t`, `/g`, `/m`, and `/l` switches, or returns an unrecognized-option error.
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
    /// `Ok(())` when handled.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] on malformed or unrecognized options.
    fn parse_meta_or_log_switch(
        &mut self,
        arg: &str,
        opt: &str,
        opt_lower: &str,
        arg_list: &[String],
        i: &mut usize,
    ) -> Result<()> {
        if opt_lower.starts_with('t') {
            let val = extract_switch_param(opt, "t", arg_list, i)?;
            self.properties.insert("TRANSFORMS".to_string(), val);
        } else if opt_lower.starts_with('g') {
            let val = extract_switch_param(opt, "g", arg_list, i)?;
            val.parse::<u16>().map_err(|_| MsiError::InvalidArgument {
                argument: arg.to_string(),
                reason: format!("invalid language ID '{val}'"),
            })?;
            self.properties.insert("ProductLanguage".to_string(), val);
        } else if opt_lower.starts_with('m') {
            let val = extract_switch_param(opt, "m", arg_list, i)?;
            self.properties.insert("MIF_FILE".to_string(), val);
        } else if opt_lower.starts_with('l') {
            let flag_chars = &opt[1..];
            *i = (*i).saturating_add(1);
            if *i >= arg_list.len() {
                return Err(MsiError::InvalidArgument {
                    argument: arg.to_string(),
                    reason: "missing log file path".to_string(),
                });
            }
            self.logging = Some(LoggingOptions::parse(
                flag_chars,
                crate::error::slice_get(arg_list, *i)?,
            )?);
        } else {
            return Err(MsiError::InvalidArgument {
                argument: arg.to_string(),
                reason: format!("unrecognized command-line option '{arg}'"),
            });
        }
        Ok(())
    }
}

/// Resolved action target for [`MsiExecOptions::execute_with_streams`].
enum ExecutionTarget {
    /// Standalone command completed with an immediate exit code.
    EarlyExit(MsiExitCode),
    /// Package-backed transaction target with action property overrides.
    Package {
        /// Filesystem path or product GUID string.
        path: String,
        /// Action-specific `(Property, Value)` pairs.
        props: Vec<(&'static str, String)>,
    },
}

impl MsiExecOptions {
    /// Parses command-line arguments matching `msiexec.exe` syntax.
    ///
    /// # Arguments
    ///
    /// * `args` - Iterator of command line strings (excluding executable name).
    ///
    /// # Returns
    ///
    /// Parsed [`MsiExecOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] or [`MsiError::CliUsage`] if options are missing or malformed.
    pub fn parse<I, S>(args: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let arg_list: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
        Self::parse_strings(&arg_list)
    }

    /// Internal parser operating on concrete string slice.
    ///
    /// # Arguments
    ///
    /// * `arg_list` - Tokenized CLI argument strings excluding `argv[0]`.
    ///
    /// # Returns
    ///
    /// Validated [`MsiExecOptions`] containing the action mode, UI level, logging, and public properties.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] or [`MsiError::CliUsage`] if options are missing or malformed.
    fn parse_strings(arg_list: &[String]) -> Result<Self> {
        if arg_list.is_empty() {
            return Err(MsiError::InvalidArgument {
                argument: "args".to_string(),
                reason: "no arguments provided to msiexec".to_string(),
            });
        }

        let mut builder = OptionsBuilder::default();
        let mut i = 0;
        while i < arg_list.len() {
            let arg = crate::error::slice_get(arg_list, i)?;
            if arg.starts_with('/') || arg.starts_with('-') {
                builder.parse_switch(arg, arg_list, &mut i)?;
            } else if let Some((key, val)) = arg.split_once('=') {
                builder.properties.insert(key.to_string(), val.to_string());
            } else {
                return Err(MsiError::InvalidArgument {
                    argument: arg.clone(),
                    reason: format!("unexpected argument '{arg}'"),
                });
            }
            i = i.saturating_add(1);
        }

        let Some(action) = builder.action else {
            return Err(MsiError::InvalidArgument {
                argument: "action".to_string(),
                reason: "no action mode specified (/i, /x, /a, /f, /j, /p)".to_string(),
            });
        };

        Ok(Self {
            action,
            ui_level: builder.ui_level,
            logging: builder.logging,
            properties: builder.properties,
            tui: builder.tui,
        })
    }

    /// Executes standalone non-package modes (`Help`, `Service`, `Embedding`, `RegisterModule`, `UnregisterModule`)
    /// or resolves [`ExecutionTarget::Package`] for package-backed modes.
    ///
    /// # Returns
    ///
    /// Resolved [`ExecutionTarget`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] on server/module failure or missing `PACKAGE` property for patches.
    fn resolve_execution_target(&self) -> Result<ExecutionTarget> {
        match &self.action {
            ActionMode::Help => Ok(ExecutionTarget::EarlyExit(MsiExitCode::Success)),
            ActionMode::Service => {
                let mut runtime = crate::platform::daemon::MsiServerRuntime::new();
                runtime.start()?;
                runtime.stop()?;
                Ok(ExecutionTarget::EarlyExit(MsiExitCode::Success))
            }
            ActionMode::Embedding { guid } => {
                let status = CustomActionServer::serve_embedding(guid)?;
                Ok(ExecutionTarget::EarlyExit(MsiExitCode::from_u32(status)))
            }
            ActionMode::RegisterModule { module_path } => {
                crate::execution::native_action::register_module(Path::new(module_path), true)?;
                Ok(ExecutionTarget::EarlyExit(MsiExitCode::Success))
            }
            ActionMode::UnregisterModule { module_path } => {
                crate::execution::native_action::register_module(Path::new(module_path), false)?;
                Ok(ExecutionTarget::EarlyExit(MsiExitCode::Success))
            }
            ActionMode::Install { package_path } => Ok(ExecutionTarget::Package {
                path: package_path.clone(),
                props: vec![("ACTION", "INSTALL".to_string())],
            }),
            ActionMode::Uninstall { package_path } => Ok(ExecutionTarget::Package {
                path: package_path.clone(),
                props: vec![
                    ("ACTION", "UNINSTALL".to_string()),
                    ("REMOVE", "ALL".to_string()),
                ],
            }),
            ActionMode::Administrative { package_path } => Ok(ExecutionTarget::Package {
                path: package_path.clone(),
                props: vec![("ACTION", "ADMIN".to_string())],
            }),
            ActionMode::Repair {
                package_path,
                flags,
            } => Ok(ExecutionTarget::Package {
                path: package_path.clone(),
                props: vec![
                    ("ACTION", "REPAIR".to_string()),
                    ("REINSTALL", "ALL".to_string()),
                    ("REINSTALLMODE", flags.to_string()),
                ],
            }),
            ActionMode::Advertise {
                package_path,
                scope,
            } => {
                let scope_val = match scope {
                    AdvertiseScope::User => "u",
                    AdvertiseScope::Machine => "m",
                };
                Ok(ExecutionTarget::Package {
                    path: package_path.clone(),
                    props: vec![
                        ("ACTION", "ADVERTISE".to_string()),
                        ("ADVERTISE", scope_val.to_string()),
                    ],
                })
            }
            ActionMode::ApplyPatch { patch_path } => {
                let Some(target) = self
                    .properties
                    .get("PACKAGE")
                    .or_else(|| self.properties.get("TARGETPACKAGE"))
                else {
                    return Err(MsiError::InvalidArgument {
                        argument: patch_path.clone(),
                        reason: "patch application requires target package path via PACKAGE=path"
                            .to_string(),
                    });
                };
                Ok(ExecutionTarget::Package {
                    path: target.clone(),
                    props: vec![
                        ("ACTION", "PATCH".to_string()),
                        ("PATCH", patch_path.clone()),
                    ],
                })
            }
        }
    }

    /// Runs interactive TUI dialog wizard when requested or when running headless with non-quiet UI.
    ///
    /// # Arguments
    ///
    /// * `pkg` - Loaded [`Package`].
    /// * `context` - Mutable [`EvaluationContext`] updated with wizard property edits.
    /// * `input` - Optional custom input stream for terminal events.
    /// * `output` - Optional custom output stream for terminal rendering.
    ///
    /// # Returns
    ///
    /// `Ok(Some(MsiExitCode::UserExit))` if the user cancelled the wizard; `Ok(None)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if loading UI tables or reading/writing terminal event streams fails.
    fn maybe_run_tui(
        &self,
        pkg: &Package,
        context: &mut EvaluationContext,
        mut input: Option<&mut dyn std::io::Read>,
        mut output: Option<&mut dyn std::io::Write>,
    ) -> Result<Option<MsiExitCode>> {
        let is_headless =
            std::env::var("DISPLAY").is_err() && std::env::var("WAYLAND_DISPLAY").is_err();
        let use_tui = self.tui || (is_headless && self.ui_level != UiLevel::None);
        if !use_tui {
            return Ok(None);
        }

        let mut engine = crate::ui::UiEngine::new(context.clone());
        engine.load_from_database(pkg.database())?;
        if engine.active_dialog().is_some() {
            let mut wizard = crate::ui::TerminalWizard::new(engine);
            wizard.set_action_text(format!("Installing {}...", pkg.metadata().product_name()));
            if let (Some(ref mut inp), Some(ref mut out)) = (input.as_mut(), output.as_mut()) {
                match wizard.run_event_stream(inp, out, 80, 24)? {
                    crate::ui::DialogReturnCode::Exit => return Ok(Some(MsiExitCode::UserExit)),
                    _ => *context = wizard.engine().context().clone(),
                }
            } else {
                let mut guard = crate::ui::TerminalSafetyGuard::new();
                let _frame = wizard.render_frame(80, 24);
                guard.disarm();
            }
        }
        Ok(None)
    }

    /// Executes the parsed `msiexec` configuration with optional I/O stream overrides for interactive TUI.
    ///
    /// # Arguments
    ///
    /// * `input` - Optional custom input stream for terminal events.
    /// * `output` - Optional custom output stream for terminal rendering.
    ///
    /// # Returns
    ///
    /// Process exit code indicating completion status.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] on fatal filesystem, database, or transaction execution failure.
    pub fn execute_with_streams(
        &self,
        input: Option<&mut dyn std::io::Read>,
        output: Option<&mut dyn std::io::Write>,
    ) -> Result<MsiExitCode> {
        let (package_path, action_props) = match self.resolve_execution_target()? {
            ExecutionTarget::Package { path, props } => (path, props),
            ExecutionTarget::EarlyExit(early_code) => return Ok(early_code),
        };

        if package_path.trim().is_empty() {
            return Err(MsiError::InvalidArgument {
                argument: "package".to_string(),
                reason: "package path cannot be empty".to_string(),
            });
        }

        let path = Path::new(&package_path);
        if !path.exists() {
            if package_path.starts_with('{') {
                return Ok(MsiExitCode::UnknownProduct);
            }
            return Err(MsiError::FileNotFound {
                path: package_path.clone(),
            });
        }

        let pkg = Package::open(path)?;
        let mut context = self.build_initial_context(&pkg, &action_props);

        if let Some(early_exit) = self.maybe_run_tui(&pkg, &mut context, input, output)? {
            return Ok(early_exit);
        }

        let tx = Transaction::from_package(&pkg, context.clone(), DiskCostEngine::new());
        let prep_tx = match tx.prepare() {
            Ok(p) => p,
            Err(err) => {
                if let Some(ref log_opts) = self.logging {
                    let dummy_worker = WorkerContext::new();
                    write_execution_log(log_opts, &context, &dummy_worker, Some(&err))?;
                }
                return match &err {
                    MsiError::CustomActionFailed { .. } => Ok(MsiExitCode::InstallFailure),
                    _ => Err(err),
                };
            }
        };

        let mut worker = WorkerContext::new();
        let exec_res = prep_tx.execute(&mut worker);

        if let Some(ref log_opts) = self.logging {
            write_execution_log(
                log_opts,
                worker.evaluation_context(),
                &worker,
                exec_res.as_ref().err(),
            )?;
        }

        let Ok(exec_tx) = exec_res else {
            return Ok(MsiExitCode::InstallFailure);
        };
        exec_tx.commit(&mut worker)?;
        Ok(MsiExitCode::Success)
    }

    /// Constructs the initial [`EvaluationContext`] from `Property` rows, CLI overrides, `UILevel`, and action props.
    ///
    /// # Arguments
    ///
    /// * `pkg` - Opened [`Package`].
    /// * `action_props` - Action-specific `(Name, Value)` pairs.
    ///
    /// # Returns
    ///
    /// Populated [`EvaluationContext`].
    fn build_initial_context(
        &self,
        pkg: &Package,
        action_props: &[(&'static str, String)],
    ) -> EvaluationContext {
        let mut context = EvaluationContext::new();
        for rec in pkg.database().get_records("Property") {
            if let Ok(prop) = crate::database::tables::core::PropertyRow::from_record(rec) {
                context.set_property(prop.property.as_str(), &prop.value);
            }
        }
        for (k, v) in &self.properties {
            context.set_property(k, v);
        }
        context.set_property("UILevel", format!("{:?}", self.ui_level));
        for (k, v) in action_props {
            context.set_property(*k, v);
        }
        context
    }

    /// Executes the parsed `msiexec` configuration against the target package or product.
    ///
    /// # Returns
    ///
    /// Process exit code indicating completion status.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] on fatal filesystem, database, or transaction execution failure.
    pub fn execute(&self) -> Result<MsiExitCode> {
        self.execute_with_streams(None, None)
    }
}

/// Writes execution details, actions, and properties to the requested log file.
///
/// # Arguments
///
/// * `opts` - Logging options controlling verbosity and targets.
/// * `context` - Active evaluation context.
/// * `worker` - Worker context containing executed actions.
/// * `err` - Optional error encountered during execution.
///
/// # Returns
///
/// `Ok(())` on success, or [`std::io::Error`] on failure.
///
/// # Errors
///
/// Returns [`std::io::Error`] if opening, writing, or flushing the log file fails.
pub(super) fn write_execution_log(
    opts: &LoggingOptions,
    context: &EvaluationContext,
    worker: &WorkerContext,
    err: Option<&MsiError>,
) -> std::io::Result<()> {
    use std::fs::OpenOptions;
    use std::io::Write;

    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(opts.append)
        .truncate(!opts.append)
        .open(&opts.log_file)?;

    let mut buf = String::from("=== Verbose logging started ===\n");

    if opts.verbose {
        buf.push_str("MSI (c): Initial Property Values:\n");
        for (k, v) in context.properties() {
            let masked = context.mask_log_string(&format!("{k}={v}"));
            buf.push_str("    ");
            buf.push_str(&masked);
            buf.push('\n');
        }
    }

    if opts.action_starts || opts.action_records || opts.status || opts.verbose {
        for action in worker.executed_actions() {
            buf.push_str("MSI (s): Action: ");
            buf.push_str(action);
            buf.push('\n');
        }
        for log in worker.custom_action_executor().execution_logs() {
            buf.push_str("MSI (s): ");
            buf.push_str(&log);
            buf.push('\n');
        }
    }

    if let Some(e) = err {
        if opts.errors || opts.verbose {
            buf.push_str("MSI (s): Execution Error: ");
            buf.push_str(&e.to_string());
            buf.push('\n');
        }
    }

    if opts.terminal_props || opts.verbose {
        buf.push_str("=== Property values at termination ===\n");
        for (k, v) in context.properties() {
            let masked = context.mask_log_string(&format!("{k} = {v}"));
            buf.push_str("    Property(S): ");
            buf.push_str(&masked);
            buf.push('\n');
        }
    }

    buf.push_str("=== Logging stopped ===\n");
    file.write_all(buf.as_bytes())?;
    if opts.flush_immediately {
        file.flush()?;
    }
    Ok(())
}
