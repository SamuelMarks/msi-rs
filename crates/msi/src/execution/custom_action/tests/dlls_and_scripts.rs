//! Unit tests for DLL entry points, `JScript`/`VBScript` execution, port probes, SQL provisioner, and offline policies.

use super::super::*;
use super::c_utf16;
use crate::error::{MsiError, Result};
use crate::execution::properties::EvaluationContext;
use std::collections::HashMap;

/// Mock custom action setting `CUSTOM_PROP = CustomValue`.
///
/// # Arguments
///
/// * `h` - Active MSI install session [`RawMsiHandle`].
///
/// # Returns
///
/// [`ERROR_SUCCESS`] (`0`) after writing `"CUSTOM_PROP"` via [`MsiSetPropertyW`].
///
/// # Safety
///
/// Callable across the `system-unwind` C ABI boundary; `h` is validated against the global handle table before mutation.
unsafe extern "system-unwind" fn mock_executor_action(h: RawMsiHandle) -> u32 {
    let name_utf16 = c_utf16("CUSTOM_PROP");
    let val_utf16 = c_utf16("CustomValue");
    // SAFETY: Pointers to valid NUL-terminated UTF-16 vectors passed to MsiSetPropertyW.
    let status = unsafe { MsiSetPropertyW(h, name_utf16.as_ptr(), val_utf16.as_ptr()) };
    assert_eq!(status, ERROR_SUCCESS);
    ERROR_SUCCESS
}

/// Mock custom action returning `ERROR_INSTALL_FAILURE` (`1603`).
///
/// # Arguments
///
/// * `_h` - Unused MSI install session [`RawMsiHandle`].
///
/// # Returns
///
/// `1603` to simulate a failing DLL entry point.
///
/// # Safety
///
/// Callable across the `system-unwind` C ABI boundary; does not dereference pointers or access `_h`.
const unsafe extern "system-unwind" fn mock_failing_action(_h: RawMsiHandle) -> u32 {
    1603
}

/// Mock custom action closing its own session handle before returning.
///
/// # Arguments
///
/// * `h` - Active MSI install session [`RawMsiHandle`] closed via [`MsiCloseHandle`].
///
/// # Returns
///
/// [`ERROR_SUCCESS`] (`0`) after closing `h`.
///
/// # Safety
///
/// Callable across the `system-unwind` C ABI boundary; [`MsiCloseHandle`] safely handles arbitrary [`RawMsiHandle`] values.
unsafe extern "system-unwind" fn mock_closing_action(h: RawMsiHandle) -> u32 {
    let _code = MsiCloseHandle(h);
    ERROR_SUCCESS
}

/// Mock custom action returning `ERROR_SUCCESS_REBOOT_REQUIRED` (`3010`).
///
/// # Arguments
///
/// * `_h` - Unused MSI install session [`RawMsiHandle`].
///
/// # Returns
///
/// [`crate::execution::native_action::ERROR_SUCCESS_REBOOT_REQUIRED`] (`3010`).
///
/// # Safety
///
/// Callable across the `system-unwind` C ABI boundary; does not dereference pointers or access `_h`.
const unsafe extern "system-unwind" fn mock_reboot_action(_h: RawMsiHandle) -> u32 {
    crate::execution::native_action::ERROR_SUCCESS_REBOOT_REQUIRED
}

/// Verifies `TextData`, `Property`, `Directory`, inline script, and mock result execution.
#[test]
fn test_custom_action_executor_text_property_and_mocks() -> Result<()> {
    let mut executor = CustomActionExecutor::default();
    let mut context = EvaluationContext::new();
    context.set_property("PRODUCT", "MyApplication");
    context.set_property("BASE_DIR", "/opt/app");
    context.set_property("PART1", "Hello");
    context.set_property("PART2", "World");

    let ca_text = CustomActionDefinition::parse(
        "SetGreeting",
        MSIDB_CUSTOM_ACTION_TYPE_TEXT_DATA,
        "GREETING",
        "Welcome to [PRODUCT]!",
    )?;
    crate::check_eq!(executor.execute(&ca_text, &mut context)?, ERROR_SUCCESS);
    crate::check_eq!(
        context.get_property("GREETING"),
        Some("Welcome to MyApplication!")
    );

    let ca_script = CustomActionDefinition::parse(
        "SetVal",
        MSIDB_CUSTOM_ACTION_TYPE_JSCRIPT,
        "BinaryKey",
        r#"MY_FLAG = "ACTIVE""#,
    )?;
    crate::check_eq!(executor.execute(&ca_script, &mut context)?, ERROR_SUCCESS);
    crate::check_eq!(context.get_property("MY_FLAG"), Some("ACTIVE"));

    executor.set_mock_result("FailingAction", 1603);
    crate::check!(executor.has_mock_result("FailingAction"));
    crate::check!(!executor.has_mock_result("NoMock"));
    let ca_fail = CustomActionDefinition::parse(
        "FailingAction",
        MSIDB_CUSTOM_ACTION_TYPE_DLL,
        "DllKey",
        "BadFn",
    )?;
    crate::check_eq!(
        executor.execute(&ca_fail, &mut context),
        Err(MsiError::CustomActionFailed {
            action: "FailingAction".to_string(),
            reason: "Mock failure code 1603".to_string(),
        })
    );

    executor.set_mock_result("MockSuccessAction", ERROR_SUCCESS);
    let ca_mock_ok = CustomActionDefinition::parse(
        "MockSuccessAction",
        MSIDB_CUSTOM_ACTION_TYPE_DLL,
        "DllSrc",
        "Fn",
    )?;
    crate::check_eq!(executor.execute(&ca_mock_ok, &mut context)?, ERROR_SUCCESS);

    let ca_prop = CustomActionDefinition::parse(
        "SetCombinedProp",
        MSIDB_CUSTOM_ACTION_TYPE_PROPERTY,
        "COMBINED",
        "[PART1] [PART2]!",
    )?;
    crate::check_eq!(executor.execute(&ca_prop, &mut context)?, ERROR_SUCCESS);
    crate::check_eq!(context.get_property("COMBINED"), Some("Hello World!"));

    let ca_dir = CustomActionDefinition::parse(
        "SetDir",
        MSIDB_CUSTOM_ACTION_TYPE_DIRECTORY,
        "TARGETDIR",
        "[BASE_DIR]/subdir",
    )?;
    crate::check_eq!(executor.execute(&ca_dir, &mut context)?, ERROR_SUCCESS);

    let ca_vbs = CustomActionDefinition::parse(
        "RunVbs",
        MSIDB_CUSTOM_ACTION_TYPE_VBSCRIPT,
        "BinaryVbs",
        r#"Session.Property("VBS_OUTPUT") = "ExecutedVbs""#,
    )?;
    crate::check_eq!(executor.execute(&ca_vbs, &mut context)?, ERROR_SUCCESS);
    crate::check_eq!(context.get_property("VBS_OUTPUT"), Some("ExecutedVbs"));
    Ok(())
}

/// Verifies registered DLL entry points, session handle closing, `Continue` flags, and name fallback.
#[test]
fn test_custom_action_executor_native_dll_dispatch() -> Result<()> {
    let mut executor = CustomActionExecutor::new();
    let mut ctx = EvaluationContext::new();
    crate::check!(!std::ptr::eq(global_handle_table(), std::ptr::null()));

    crate::check_eq!(
        executor.subprocess_runner().timeout_ms,
        crate::execution::native_action::DEFAULT_ACTION_TIMEOUT_MS
    );
    executor.subprocess_runner_mut().timeout_ms = 10_000;
    crate::check_eq!(executor.subprocess_runner().timeout_ms, 10_000);
    crate::check!(!executor.library_loader().has_function("MyNativeEntry"));

    executor
        .library_loader_mut()
        .register_function("MyNativeEntry", mock_executor_action);
    executor
        .library_loader_mut()
        .register_function("FailingEntry", mock_failing_action);
    executor
        .library_loader_mut()
        .register_function("ClosingEntry", mock_closing_action);
    executor
        .library_loader_mut()
        .register_function("RebootEntry", mock_reboot_action);
    executor
        .library_loader_mut()
        .register_function("FallbackByName", mock_executor_action);

    let dll_def = CustomActionDefinition::parse(
        "DllAction",
        MSIDB_CUSTOM_ACTION_TYPE_DLL,
        "BinaryKey",
        "MyNativeEntry",
    )?;
    crate::check_eq!(executor.execute(&dll_def, &mut ctx)?, ERROR_SUCCESS);
    crate::check_eq!(ctx.get_property("CUSTOM_PROP"), Some("CustomValue"));

    let closing_dll = CustomActionDefinition::parse(
        "ClosingDll",
        MSIDB_CUSTOM_ACTION_TYPE_DLL,
        "BinaryKey",
        "ClosingEntry",
    )?;
    crate::check_eq!(executor.execute(&closing_dll, &mut ctx)?, ERROR_SUCCESS);

    let failing_dll = CustomActionDefinition::parse(
        "FailingEntry",
        MSIDB_CUSTOM_ACTION_TYPE_DLL,
        "BinaryKey",
        "FailingEntry",
    )?;
    crate::check_eq!(
        executor.execute(&failing_dll, &mut ctx),
        Err(MsiError::CustomActionFailed {
            action: "FailingEntry".to_string(),
            reason: "native custom action returned error code 1603".to_string(),
        })
    );

    let failing_continue_dll = CustomActionDefinition::parse(
        "FailingContinueDll",
        MSIDB_CUSTOM_ACTION_TYPE_DLL | MSIDB_CUSTOM_ACTION_TYPE_CONTINUE,
        "BinaryKey",
        "FailingEntry",
    )?;
    crate::check_eq!(
        executor.execute(&failing_continue_dll, &mut ctx)?,
        ERROR_SUCCESS
    );

    let unreg_dll = CustomActionDefinition::parse(
        "UnregDll",
        MSIDB_CUSTOM_ACTION_TYPE_INSTALLED_DLL | MSIDB_CUSTOM_ACTION_TYPE_CONTINUE,
        "BinaryKey",
        "NonExistentEntry",
    )?;
    crate::check_eq!(executor.execute(&unreg_dll, &mut ctx)?, ERROR_SUCCESS);

    let unreg_strict_dll = CustomActionDefinition::parse(
        "UnregStrictDll",
        MSIDB_CUSTOM_ACTION_TYPE_INSTALLED_DLL,
        "BinaryKey",
        "NonExistentEntry",
    )?;
    crate::check!(executor.execute(&unreg_strict_dll, &mut ctx).is_err());

    let ca_reboot = CustomActionDefinition::parse(
        "RebootAction",
        MSIDB_CUSTOM_ACTION_TYPE_DLL,
        "BinaryDll",
        "RebootEntry",
    )?;
    crate::check_eq!(
        executor.execute(&ca_reboot, &mut ctx)?,
        crate::execution::native_action::ERROR_SUCCESS_REBOOT_REQUIRED
    );

    let ca_fallback = CustomActionDefinition::parse(
        "FallbackByName",
        MSIDB_CUSTOM_ACTION_TYPE_DLL,
        "BinaryDll",
        "NonExistentTargetName",
    )?;
    crate::check_eq!(executor.execute(&ca_fallback, &mut ctx)?, ERROR_SUCCESS);
    Ok(())
}

/// Verifies `CustomActionExecutor` integration with `OfflineExecutionPolicy` and Type 19 abort actions.
#[test]
fn test_offline_policy_and_type_19_abort_actions() -> Result<()> {
    use crate::execution::bare_metal::{OfflineActionPolicyMode, OfflineExecutionPolicy};

    let mut context = EvaluationContext::new();
    let strict_policy =
        OfflineExecutionPolicy::new(OfflineActionPolicyMode::StrictReject, "/mnt/target");
    let executor_strict = CustomActionExecutor::new().with_offline_policy(strict_policy);
    crate::check!(executor_strict.offline_policy().is_some());

    let ca_dll = CustomActionDefinition::parse("UnsafeAction", 1, "BinaryKey", "EntryPoint")?;
    crate::check!(matches!(
        executor_strict.execute(&ca_dll, &mut context),
        Err(MsiError::CustomActionFailed { .. })
    ));

    let skip_policy =
        OfflineExecutionPolicy::new(OfflineActionPolicyMode::SkipWithSuccess, "/mnt/target");
    let executor_skip = CustomActionExecutor::new().with_offline_policy(skip_policy);
    crate::check_eq!(executor_skip.execute(&ca_dll, &mut context)?, ERROR_SUCCESS);

    let ca_prop = CustomActionDefinition::parse("SetPropAction", 51, "MY_PROP", "PropertyValue")?;
    crate::check_eq!(
        executor_strict.execute(&ca_prop, &mut context)?,
        ERROR_SUCCESS
    );
    crate::check_eq!(context.get_property("MY_PROP"), Some("PropertyValue"));

    context.set_property("ProductName", "LibScript CMS");
    let err_action = CustomActionDefinition::parse(
        "AbortLicense",
        MSIDB_CUSTOM_ACTION_TYPE_ERROR,
        "",
        "Installation of [ProductName] cannot continue without agreeing to all licenses.",
    )?;
    crate::check_eq!(
        executor_skip
            .clone()
            .with_offline_policy(OfflineExecutionPolicy::new(
                OfflineActionPolicyMode::PermissiveChroot,
                "/mnt/target"
            ))
            .execute(&err_action, &mut context),
        Err(MsiError::CustomActionFailed {
            action: "AbortLicense".to_string(),
            reason:
                "Installation of LibScript CMS cannot continue without agreeing to all licenses."
                    .to_string(),
        })
    );

    let plain_exec = CustomActionExecutor::new();
    let empty_err_action =
        CustomActionDefinition::parse("EmptyAbort", MSIDB_CUSTOM_ACTION_TYPE_ERROR, "", "")?;
    crate::check_eq!(
        plain_exec.execute(&empty_err_action, &mut context),
        Err(MsiError::CustomActionFailed {
            action: "EmptyAbort".to_string(),
            reason: "Custom action 'EmptyAbort' aborted installation".to_string(),
        })
    );
    Ok(())
}

/// Verifies port-availability probe heuristics (`CheckPort*`, `validate_*`, `netstat`) and binary scripts.
#[test]
fn test_port_probe_heuristics_and_binary_scripts() -> Result<()> {
    let mut executor = CustomActionExecutor::new()
        .with_binary("bin_one", vec![1, 2, 3])
        .with_binaries(HashMap::from([("bin_two".to_string(), vec![4, 5, 6])]));
    crate::check_eq!(executor.binaries().len(), 2);
    crate::check!(!executor.has_native_function("NonExistentFunction"));

    executor.library_loader_mut().wine_mode =
        crate::execution::native_action::WineMode::Custom("/usr/bin/true".into());
    executor.add_binary("mock.dll", b"MZ_header_stub".to_vec());
    crate::check!(executor.execution_logs().is_empty());
    crate::check!(executor.has_native_function("AnyFunctionInLoadedLib"));

    let _port_zero = probe_port_available(0);
    let mut context = EvaluationContext::new();
    context.set_property("PROP_MYSQL_PORT", "3399");

    for (name, target, expected_prop) in [
        ("CheckPorts_mysql", "dummy_target", "PORT_mysql_AVAILABLE"),
        ("CheckPort_8080", "dummy_target", "PORT_8080_AVAILABLE"),
        ("CheckPort_custom", "dummy_target", "PORT_custom_AVAILABLE"),
        ("VerifyNetworkPorts", "CheckPort", "PORT_SERVICE_AVAILABLE"),
        ("NetstatAction", "netstat -an", "PORT_SERVICE_AVAILABLE"),
        ("Validate_nginx", "dummy_target", "PORT_nginx_AVAILABLE"),
        (
            "CustomCheckAction",
            "call validate_ports()",
            "PORT_SERVICE_AVAILABLE",
        ),
    ] {
        let action = CustomActionDefinition::parse(
            name,
            MSIDB_CUSTOM_ACTION_TYPE_VBSCRIPT,
            "BinaryVbs",
            target,
        )?;
        crate::check_eq!(executor.execute(&action, &mut context)?, ERROR_SUCCESS);
        crate::check!(
            context.get_property(expected_prop).is_some(),
            "{expected_prop}"
        );
    }

    context.set_property("PROP_REDIS_PORT", "46379");
    let vbs_val_action = CustomActionDefinition::parse(
        "validate_redis.vbs",
        MSIDB_CUSTOM_ACTION_TYPE_VBSCRIPT,
        "BinaryVbs",
        "dummy_target",
    )?;
    crate::check_eq!(
        executor.execute(&vbs_val_action, &mut context)?,
        ERROR_SUCCESS
    );
    crate::check_eq!(context.get_property("VALID_redis"), Some("1"));
    crate::check_eq!(context.get_property("VALID_REDIS"), Some("1"));

    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let bound_port = listener.local_addr()?.port();
    context.set_property("PROP_BOUND_PORT", bound_port.to_string());
    let check_busy = CustomActionDefinition::parse(
        "CheckPort_bound",
        MSIDB_CUSTOM_ACTION_TYPE_VBSCRIPT,
        "BinaryVbs",
        "dummy_target",
    )?;
    crate::check_eq!(executor.execute(&check_busy, &mut context)?, ERROR_SUCCESS);
    crate::check_eq!(context.get_property("PORT_bound_AVAILABLE"), Some("0"));
    crate::check_eq!(context.get_property("bound_PORT_IN_USE"), Some("1"));
    drop(listener);

    executor.add_binary(
        "script.vbs",
        br#"Session.Property("VBS_RAN") = "1""#.to_vec(),
    );
    let script_from_bin = CustomActionDefinition::parse(
        "RunBinScript",
        MSIDB_CUSTOM_ACTION_TYPE_VBSCRIPT,
        "script.vbs",
        "",
    )?;
    crate::check_eq!(
        executor.execute(&script_from_bin, &mut context)?,
        ERROR_SUCCESS
    );
    crate::check_eq!(context.get_property("VBS_RAN"), Some("1"));

    let script_missing = CustomActionDefinition::parse(
        "RunMissingScript",
        MSIDB_CUSTOM_ACTION_TYPE_JSCRIPT,
        "missing.js",
        "",
    )?;
    crate::check_eq!(
        executor.execute(&script_missing, &mut context)?,
        ERROR_SUCCESS
    );
    Ok(())
}

/// Verifies `sql_provisioner` DLL interception in install, rollback, `Continue`, and failure modes.
#[test]
fn test_sql_provisioner_dll_interception() -> Result<()> {
    let executor = CustomActionExecutor::new();
    let mut sql_ctx = EvaluationContext::new();
    sql_ctx.set_property("SQL_PROVISION_MOCK", "1");
    sql_ctx.set_property("PROP_PROVISION_DB_NAME", "testdb");

    for (name, raw_type, src, target) in [
        (
            "ProvisionDatabase",
            MSIDB_CUSTOM_ACTION_TYPE_DLL,
            "sql_provisioner.dll",
            "ProvisionEntry",
        ),
        (
            "RollbackDatabase",
            MSIDB_CUSTOM_ACTION_TYPE_DLL | MSIDB_CUSTOM_ACTION_TYPE_ROLLBACK,
            "sql_provisioner.dll",
            "RollbackEntry",
        ),
        (
            "Run_sql_provisioner_action",
            MSIDB_CUSTOM_ACTION_TYPE_DLL,
            "custom_helper.dll",
            "Entry",
        ),
        (
            "TargetProvision",
            MSIDB_CUSTOM_ACTION_TYPE_DLL,
            "custom_helper.dll",
            "sql_provisioner_entry",
        ),
    ] {
        let action = CustomActionDefinition::parse(name, raw_type, src, target)?;
        crate::check_eq!(executor.execute(&action, &mut sql_ctx)?, ERROR_SUCCESS);
    }

    let mut sql_fail_ctx = EvaluationContext::new();
    sql_fail_ctx.set_property("SQL_PROVISION_MOCK", "0");
    sql_fail_ctx.set_property("TARGET_HOST", "invalid-domain-that-does-not-exist.example");
    sql_fail_ctx.set_property("TARGET_PORT", "9999");

    let sql_fail_continue = CustomActionDefinition::parse(
        "ProvisionFailContinue",
        MSIDB_CUSTOM_ACTION_TYPE_DLL | MSIDB_CUSTOM_ACTION_TYPE_CONTINUE,
        "sql_provisioner.dll",
        "ProvisionEntry",
    )?;
    crate::check_eq!(
        executor.execute(&sql_fail_continue, &mut sql_fail_ctx)?,
        ERROR_SUCCESS
    );

    let sql_fail_sync = CustomActionDefinition::parse(
        "ProvisionFailSync",
        MSIDB_CUSTOM_ACTION_TYPE_DLL,
        "sql_provisioner.dll",
        "ProvisionEntry",
    )?;
    crate::check!(executor.execute(&sql_fail_sync, &mut sql_fail_ctx).is_err());
    Ok(())
}
