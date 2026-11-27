//! Execution dispatch logic for script, DLL, executable, property, and abort custom actions.

use super::process::{
    is_executable_in_path, parse_command_line, probe_port_available, translate_shell_command,
};
use super::session_api::{alloc_raw_handle, close_handle, InstallSession, MsiObject};
use super::types::{
    CustomActionDefinition, CustomActionExecutionMode, CustomActionSourceType, InScriptMode,
    ERROR_SUCCESS,
};
use super::CustomActionExecutor;
use crate::error::{MsiError, Result};
use crate::execution::native_action::{
    SqlProvisionerAction, SqlProvisionerClient, SqlProvisionerConfig,
};
use crate::execution::properties::EvaluationContext;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Executes a custom action definition against the active evaluation context.
///
/// # Arguments
///
/// * `executor` - Active [`CustomActionExecutor`].
/// * `action` - The [`CustomActionDefinition`] to execute.
/// * `context` - Active [`EvaluationContext`].
///
/// # Returns
///
/// Action return code (`0` for success).
///
/// # Errors
///
/// Returns [`MsiError::CustomActionFailed`] if execution fails.
pub(super) fn execute_action(
    executor: &CustomActionExecutor,
    action: &CustomActionDefinition,
    context: &mut EvaluationContext,
) -> Result<u32> {
    if let Some(early) = check_offline_and_mock_policies(executor, action)? {
        return Ok(early);
    }

    match action.source_type() {
        CustomActionSourceType::Error => {
            let formatted_msg = context.format_string(action.target())?;
            Err(MsiError::CustomActionFailed {
                action: action.name().to_string(),
                reason: if formatted_msg.is_empty() {
                    format!("Custom action '{}' aborted installation", action.name())
                } else {
                    formatted_msg
                },
            })
        }
        CustomActionSourceType::TextData
        | CustomActionSourceType::Property
        | CustomActionSourceType::Directory => {
            let formatted = context.format_string(action.target())?;
            context.set_property(action.source(), formatted);
            Ok(ERROR_SUCCESS)
        }
        CustomActionSourceType::JScript | CustomActionSourceType::VBScript => {
            execute_script_action(executor, action, context)
        }
        CustomActionSourceType::Dll | CustomActionSourceType::InstalledDll => {
            execute_dll_action(executor, action, context)
        }
        CustomActionSourceType::Exe
        | CustomActionSourceType::InstalledExe
        | CustomActionSourceType::DirectoryExe
        | CustomActionSourceType::PropertyExe => execute_exe_action(executor, action, context),
    }
}

/// Evaluates offline execution policy and mock result overrides before dispatching `action`.
///
/// # Arguments
///
/// * `executor` - Active [`CustomActionExecutor`].
/// * `action` - [`CustomActionDefinition`] under evaluation.
///
/// # Returns
///
/// `Ok(Some(code))` when short-circuited; `Ok(None)` when normal execution should proceed.
///
/// # Errors
///
/// Returns [`MsiError::CustomActionFailed`] if offline policy rejects the action or mock code is non-zero.
fn check_offline_and_mock_policies(
    executor: &CustomActionExecutor,
    action: &CustomActionDefinition,
) -> Result<Option<u32>> {
    if let Some(ref policy) = executor.offline_policy {
        match policy.evaluate_action(action.name(), action.raw_type()) {
            crate::execution::bare_metal::OfflineActionDisposition::SkipWithSuccess => {
                return Ok(Some(ERROR_SUCCESS));
            }
            crate::execution::bare_metal::OfflineActionDisposition::RejectUnsafe => {
                return Err(MsiError::CustomActionFailed {
                    action: action.name().to_string(),
                    reason: format!(
                        "Custom action '{}' (type 0x{:04X}) rejected by offline execution policy",
                        action.name(),
                        action.raw_type()
                    ),
                });
            }
            crate::execution::bare_metal::OfflineActionDisposition::ExecuteInChroot
            | crate::execution::bare_metal::OfflineActionDisposition::ExecuteDirect => {}
        }
    }

    if let Some(&code) = executor.mock_results.get(action.name()) {
        if code != ERROR_SUCCESS {
            return Err(MsiError::CustomActionFailed {
                action: action.name().to_string(),
                reason: format!("Mock failure code {code}"),
            });
        }
        return Ok(Some(code));
    }

    Ok(None)
}

/// Executes a `JScript` or `VBScript` custom action, including `CheckPort` / `validate_` port probes.
///
/// # Arguments
///
/// * `executor` - Active [`CustomActionExecutor`].
/// * `action` - Script [`CustomActionDefinition`].
/// * `context` - Active [`EvaluationContext`].
///
/// # Returns
///
/// [`ERROR_SUCCESS`] when script execution succeeds.
///
/// # Errors
///
/// Returns [`MsiError`] if the embedded script contains syntax or runtime errors.
fn execute_script_action(
    executor: &CustomActionExecutor,
    action: &CustomActionDefinition,
    context: &mut EvaluationContext,
) -> Result<u32> {
    if is_port_probe_action(action) {
        run_port_probe_action(action, context);
        return Ok(ERROR_SUCCESS);
    }

    let script_code = if !action.target().trim().is_empty() {
        action.target().to_string()
    } else if let Some(bytes) = executor.binaries.get(action.source()) {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        String::new()
    };

    let mut session = crate::execution::script_engine::ScriptSession::new(context.clone(), None);
    if action.source_type() == CustomActionSourceType::JScript {
        let mut engine = crate::execution::script_engine::JScriptEngine::new();
        engine.execute(&script_code, &mut session)?;
    } else {
        let mut engine = crate::execution::script_engine::VBScriptEngine::new();
        engine.execute(&script_code, &mut session)?;
    }
    *context = session.context().clone();
    Ok(ERROR_SUCCESS)
}

/// Resolves `(program, args, working_dir)` for an executable custom action.
///
/// # Arguments
///
/// * `executor` - Active [`CustomActionExecutor`].
/// * `action` - Executable [`CustomActionDefinition`].
/// * `context` - Active [`EvaluationContext`].
///
/// # Returns
///
/// Resolved `(PathBuf, Vec<String>, Option<PathBuf>)` tuple.
///
/// # Errors
///
/// Returns [`MsiError`] if a `Binary` key is missing or template formatting fails.
fn resolve_exe_command(
    executor: &CustomActionExecutor,
    action: &CustomActionDefinition,
    context: &EvaluationContext,
) -> Result<(PathBuf, Vec<String>, Option<PathBuf>)> {
    match action.source_type() {
        CustomActionSourceType::Exe => {
            let binary_data = executor.binaries.get(action.source()).ok_or_else(|| {
                MsiError::CustomActionFailed {
                    action: action.name().to_string(),
                    reason: format!("Binary '{}' not found", action.source()),
                }
            })?;
            let temp_dir = std::env::temp_dir().join(format!("msi_exe_{}", std::process::id()));
            std::fs::create_dir_all(&temp_dir)?;
            let exe_path = temp_dir.join(action.source()).with_extension("exe");
            std::fs::write(&exe_path, binary_data)?;
            let formatted_target = context.format_string(action.target())?;
            let (_, args) = parse_command_line(&format!("dummy.exe {formatted_target}"));
            Ok((exe_path, args, Some(temp_dir)))
        }
        CustomActionSourceType::InstalledExe => {
            let file_path = context.format_string(&format!("[#{}]", action.source()))?;
            let formatted_target = context.format_string(action.target())?;
            let (_, args) = parse_command_line(&format!("dummy.exe {formatted_target}"));
            Ok((PathBuf::from(file_path), args, None))
        }
        CustomActionSourceType::DirectoryExe => {
            let work_dir = context.get_property(action.source()).map(PathBuf::from);
            let formatted_target = context.format_string(action.target())?;
            let (prog, args) = parse_command_line(&formatted_target);
            Ok((prog, args, work_dir))
        }
        _ => {
            let prog_str = context
                .get_property(action.source())
                .unwrap_or_else(|| action.source());
            let formatted_prog = context.format_string(prog_str)?;
            let (prog, mut prog_args) = parse_command_line(&formatted_prog);
            let formatted_target = context.format_string(action.target())?;
            let (_, mut extra_args) = parse_command_line(&formatted_target);
            prog_args.append(&mut extra_args);
            Ok((prog, prog_args, None))
        }
    }
}

/// Executes an `Exe`, `InstalledExe`, `DirectoryExe`, or `PropertyExe` custom action.
///
/// # Arguments
///
/// * `executor` - Active [`CustomActionExecutor`].
/// * `action` - Executable [`CustomActionDefinition`].
/// * `context` - Active [`EvaluationContext`].
///
/// # Returns
///
/// Subprocess exit code (or [`ERROR_SUCCESS`] when skipped/continued).
///
/// # Errors
///
/// Returns [`MsiError::CustomActionFailed`] if subprocess execution fails without `Continue`.
fn execute_exe_action(
    executor: &CustomActionExecutor,
    action: &CustomActionDefinition,
    context: &EvaluationContext,
) -> Result<u32> {
    let (prog, args, working_dir) = resolve_exe_command(executor, action, context)?;

    let effective_prog = match working_dir.as_ref() {
        Some(wd) if !prog.is_absolute() && wd.join(&prog).exists() => wd.join(&prog),
        _ => prog,
    };

    let (final_prog, final_args) = translate_shell_command(&effective_prog, &args);
    if final_prog.as_os_str().is_empty() {
        return Ok(ERROR_SUCCESS);
    }

    let envs = build_subprocess_env(context);
    if !final_prog.is_file() && !is_executable_in_path(&final_prog) {
        return Ok(ERROR_SUCCESS);
    }

    if final_prog == Path::new("/bin/sh")
        && !final_args.is_empty()
        && !crate::error::slice_get(&final_args, 0)?.starts_with('-')
    {
        let script = Path::new(crate::error::slice_get(&final_args, 0)?);
        let script_buf = working_dir
            .as_deref()
            .filter(|_| !script.is_absolute())
            .map_or_else(|| script.to_path_buf(), |wd| wd.join(script));
        if !(script_buf.exists() || is_executable_in_path(&script_buf)) {
            return Ok(ERROR_SUCCESS);
        }
    }

    if action.execution_mode() == CustomActionExecutionMode::Async {
        let _child = executor.subprocess_runner.spawn_async(
            &final_prog,
            &final_args,
            working_dir.as_deref(),
            &envs,
        )?;
        return Ok(ERROR_SUCCESS);
    }

    run_sync_subprocess(
        executor,
        action,
        &final_prog,
        &final_args,
        working_dir.as_deref(),
        &envs,
    )
}

/// Runs a synchronous subprocess custom action and records `stdout`/`stderr` output logs.
///
/// # Arguments
///
/// * `executor` - Active [`CustomActionExecutor`].
/// * `action` - Active [`CustomActionDefinition`].
/// * `final_prog` - Executable path.
/// * `final_args` - Command-line arguments.
/// * `working_dir` - Optional working directory.
/// * `envs` - Environment variable map.
///
/// # Returns
///
/// Process exit code or [`ERROR_SUCCESS`] if `Continue` mode is enabled.
///
/// # Errors
///
/// Returns [`MsiError::CustomActionFailed`] if spawning/execution fails without `Continue`.
fn run_sync_subprocess(
    executor: &CustomActionExecutor,
    action: &CustomActionDefinition,
    final_prog: &Path,
    final_args: &[String],
    working_dir: Option<&Path>,
    envs: &HashMap<String, String>,
) -> Result<u32> {
    match executor
        .subprocess_runner
        .run(final_prog, final_args, working_dir, envs)
    {
        Ok(res) => {
            if !res.stdout.is_empty() {
                executor.log(format!(
                    "[CustomAction:{}] STDOUT: {}",
                    action.name(),
                    res.stdout.trim()
                ));
            }
            if !res.stderr.is_empty() {
                executor.log(format!(
                    "[CustomAction:{}] STDERR: {}",
                    action.name(),
                    res.stderr.trim()
                ));
            }
            if res.exit_code != ERROR_SUCCESS && action.execution_mode().is_continue() {
                Ok(ERROR_SUCCESS)
            } else {
                Ok(res.exit_code)
            }
        }
        Err(e) => {
            executor.log(format!("[CustomAction:{}] ERROR: {e}", action.name()));
            if action.execution_mode().is_continue() {
                Ok(ERROR_SUCCESS)
            } else {
                Err(MsiError::CustomActionFailed {
                    action: action.name().to_string(),
                    reason: e.to_string(),
                })
            }
        }
    }
}

/// Dispatches a native DLL custom action with session registration and property synchronization.
///
/// # Arguments
///
/// * `executor` - Active [`CustomActionExecutor`].
/// * `action` - Parsed [`CustomActionDefinition`] specifying the DLL source and entry point.
/// * `context` - Mutable [`EvaluationContext`] synchronized with the active MSI session handle.
///
/// # Returns
///
/// Win32 status code returned by the DLL custom action entry point (e.g. `ERROR_SUCCESS`).
///
/// # Errors
///
/// Returns [`MsiError`] if the DLL or entry point fails without `Continue` mode.
fn execute_dll_action(
    executor: &CustomActionExecutor,
    action: &CustomActionDefinition,
    context: &mut EvaluationContext,
) -> Result<u32> {
    if is_sql_provisioner_action(action) {
        let cfg = SqlProvisionerConfig::from_context(context);
        let client = SqlProvisionerClient::new(cfg);
        let prov_action = if action.in_script() == InScriptMode::Rollback {
            SqlProvisionerAction::Uninstall
        } else {
            SqlProvisionerAction::Install
        };
        return match client.execute(prov_action) {
            Ok(_res) => Ok(ERROR_SUCCESS),
            Err(_) if action.execution_mode().is_continue() => Ok(ERROR_SUCCESS),
            Err(e) => Err(MsiError::CustomActionFailed {
                action: action.name().to_string(),
                reason: e.to_string(),
            }),
        };
    }

    let session = InstallSession {
        context: context.clone(),
        database: None,
        messages: Vec::new(),
    };
    let h_install = alloc_raw_handle(MsiObject::Session(Box::new(session)));

    let res = executor
        .library_loader
        .invoke_action(action.target(), h_install)
        .or_else(|_| {
            executor
                .library_loader
                .invoke_action(action.name(), h_install)
        });

    crate::execution::handles::with_handle_mut(h_install, |obj| {
        let () = obj.as_session_mut().map_or((), |sess| {
            for (k, v) in sess.context.properties() {
                context.set_property(k, v);
            }
        });
    });
    let _closed = close_handle(h_install);

    match res {
        Ok(code) => Ok(code),
        Err(_) if action.execution_mode().is_continue() => Ok(ERROR_SUCCESS),
        Err(e) => Err(e),
    }
}

/// Checks whether a script custom action represents a port-availability probe.
///
/// # Arguments
///
/// * `action` - Script [`CustomActionDefinition`].
///
/// # Returns
///
/// `true` if `action` matches `CheckPort*`, `validate_*`, or `netstat` heuristics.
fn is_port_probe_action(action: &CustomActionDefinition) -> bool {
    action.name().starts_with("CheckPorts_")
        || action.name().starts_with("CheckPort_")
        || action.name().starts_with("validate_")
        || action.name().starts_with("Validate_")
        || action.target().contains("CheckPort")
        || action.target().contains("validate_")
        || action.target().contains("netstat")
}

/// Executes a local TCP port probe and populates `VALID_*`, `PORT_*_AVAILABLE`, and `*_PORT_IN_USE` properties.
///
/// # Arguments
///
/// * `action` - Port-probe [`CustomActionDefinition`].
/// * `context` - Mutable [`EvaluationContext`] receiving probe status properties.
fn run_port_probe_action(action: &CustomActionDefinition, context: &mut EvaluationContext) {
    let pkg_suffix = action
        .name()
        .strip_prefix("CheckPorts_")
        .or_else(|| action.name().strip_prefix("CheckPort_"))
        .or_else(|| action.name().strip_prefix("validate_"))
        .or_else(|| action.name().strip_prefix("Validate_"))
        .map_or("SERVICE", |s| s.strip_suffix(".vbs").unwrap_or(s));
    let port_prop_name = format!("PROP_{}_PORT", pkg_suffix.to_ascii_uppercase());
    let port_num = context
        .get_property(&port_prop_name)
        .and_then(|p| p.parse::<u16>().ok())
        .or_else(|| pkg_suffix.parse::<u16>().ok())
        .unwrap_or(3306);

    let available = probe_port_available(port_num);
    let valid_val = if available { "1" } else { "0" };
    context.set_property(format!("VALID_{pkg_suffix}"), valid_val);
    context.set_property(
        format!("VALID_{}", pkg_suffix.to_ascii_uppercase()),
        valid_val,
    );
    context.set_property(format!("PORT_{pkg_suffix}_AVAILABLE"), valid_val);
    context.set_property(
        format!("{pkg_suffix}_PORT_IN_USE"),
        if available { "0" } else { "1" },
    );
}

/// Builds the environment variable map passed to child custom action processes.
///
/// # Arguments
///
/// * `context` - Active [`EvaluationContext`].
///
/// # Returns
///
/// Map containing raw property names, `MSI_PROPERTY_*` prefixed names, and `CustomActionData`.
fn build_subprocess_env(context: &EvaluationContext) -> HashMap<String, String> {
    let mut envs = HashMap::new();
    for (k, v) in context.properties() {
        envs.insert(k.clone(), v.clone());
        envs.insert(format!("MSI_PROPERTY_{k}"), v.clone());
    }
    if let Some(ca_data) = context.get_property("CustomActionData") {
        envs.insert("CustomActionData".to_string(), ca_data.to_string());
    }
    envs
}

/// Checks whether a DLL custom action targets the built-in SQL provisioner shim.
///
/// # Arguments
///
/// * `action` - DLL [`CustomActionDefinition`].
///
/// # Returns
///
/// `true` if `source`, `name`, or `target` references `sql_provisioner`.
fn is_sql_provisioner_action(action: &CustomActionDefinition) -> bool {
    action
        .source()
        .to_ascii_lowercase()
        .contains("sql_provisioner")
        || action
            .name()
            .to_ascii_lowercase()
            .contains("sql_provisioner")
        || action
            .target()
            .to_ascii_lowercase()
            .contains("sql_provisioner")
}
