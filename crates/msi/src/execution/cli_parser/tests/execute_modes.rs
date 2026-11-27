//! Execution, interactive TUI wizard, logging, and failure-handling tests for `MsiExecOptions`.

use super::super::options::write_execution_log;
use super::super::{ActionMode, LoggingOptions, MsiExecOptions, MsiExitCode, UiLevel};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::execution::properties::EvaluationContext;
use crate::execution::transaction::WorkerContext;
use crate::package::{Package, ProductVersion};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// Mock output stream that fails on every write to exercise TUI stream error propagation.
struct FailingWriter;

impl std::io::Write for FailingWriter {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("mock stream write error"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Creates a fresh temporary directory and minimal test `.msi` package.
///
/// # Arguments
///
/// * `suffix` - Unique directory name suffix.
///
/// # Returns
///
/// `(temp_dir, msi_path_str)` pair.
///
/// # Errors
///
/// Returns [`MsiError`] if directory creation or package serialization fails.
fn create_temp_test_msi(suffix: &str) -> Result<(PathBuf, String)> {
    let temp_dir =
        std::env::temp_dir().join(format!("msi_exec_test_{suffix}_{}", std::process::id()));
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }
    fs::create_dir_all(&temp_dir)?;
    let msi_path = temp_dir.join("test_app.msi");
    let pkg = Package::builder()
        .product_name("TestExecApp")
        .version(ProductVersion::new(1, 0, 0))
        .manufacturer("TestManufacturer")
        .product_code("{12345678-1234-1234-1234-123456789012}")
        .build()?;
    pkg.save(&msi_path)?;
    Ok((temp_dir, msi_path.to_string_lossy().to_string()))
}

/// Verifies error scenarios encountered during `MsiExecOptions::execute`.
#[test]
fn test_execute_error_cases() -> Result<()> {
    let empty_pkg = MsiExecOptions {
        action: ActionMode::Install {
            package_path: "   ".to_string(),
        },
        ui_level: UiLevel::None,
        logging: None,
        properties: HashMap::new(),
        tui: false,
    };
    crate::check!(empty_pkg.execute().is_err());

    let non_existent = MsiExecOptions {
        action: ActionMode::Install {
            package_path: "/nonexistent/path/to/app.msi".to_string(),
        },
        ui_level: UiLevel::None,
        logging: None,
        properties: HashMap::new(),
        tui: false,
    };
    crate::check!(non_existent.execute().is_err());

    let unknown_guid = MsiExecOptions {
        action: ActionMode::Uninstall {
            package_path: "{12345678-1234-1234-1234-123456789012}".to_string(),
        },
        ui_level: UiLevel::None,
        logging: None,
        properties: HashMap::new(),
        tui: false,
    };
    crate::check_eq!(unknown_guid.execute()?, MsiExitCode::UnknownProduct);

    let patch_no_pkg = MsiExecOptions {
        action: ActionMode::ApplyPatch {
            patch_path: "update.msp".to_string(),
        },
        ui_level: UiLevel::None,
        logging: None,
        properties: HashMap::new(),
        tui: false,
    };
    crate::check!(patch_no_pkg.execute().is_err());
    Ok(())
}

/// Verifies install, uninstall, administrative, repair, advertise, and patch execution modes.
#[test]
fn test_execute_core_action_modes() -> Result<()> {
    let (temp_dir, msi_path_str) = create_temp_test_msi("core")?;

    for args in [
        vec!["/i", &msi_path_str, "/qn", "CUSTOM_PROP=123"],
        vec!["/x", &msi_path_str, "/qn"],
        vec!["/a", &msi_path_str, "/qn"],
        vec!["/f", &msi_path_str, "/qn"],
        vec!["/ju", &msi_path_str, "/qn"],
        vec!["/jm", &msi_path_str, "/qn"],
    ] {
        let opts = MsiExecOptions::parse(&args)?;
        crate::check_eq!(opts.execute()?, MsiExitCode::Success);
    }

    let pkg_arg = format!("PACKAGE={msi_path_str}");
    let patch_opts = MsiExecOptions::parse(["/p", "dummy.msp", &pkg_arg, "/qn"])?;
    crate::check_eq!(patch_opts.execute()?, MsiExitCode::Success);

    let tgt_arg = format!("TARGETPACKAGE={msi_path_str}");
    let target_patch_opts = MsiExecOptions::parse(["/p", "dummy.msp", &tgt_arg, "/qn"])?;
    crate::check_eq!(target_patch_opts.execute()?, MsiExitCode::Success);

    let mut pkg_with_extra = Package::builder()
        .product_name("ExtraPropApp")
        .version(ProductVersion::new(1, 0, 0))
        .manufacturer("TestManufacturer")
        .product_code("{22345678-1234-1234-1234-123456789012}")
        .build()?;
    pkg_with_extra.database_mut().add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String(String::new()),
            FieldValue::String("EmptyPropValue".to_string()),
        ]),
    );
    let extra_msi_path = temp_dir.join("extra_prop.msi");
    pkg_with_extra.save(&extra_msi_path)?;
    let extra_opts = MsiExecOptions::parse(["/i", &extra_msi_path.to_string_lossy(), "/qn"])?;
    crate::check_eq!(extra_opts.execute()?, MsiExitCode::Success);

    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}

/// Verifies interactive TUI wizard rendering, stream events, and `DISPLAY`/`WAYLAND_DISPLAY` handling.
#[test]
fn test_execute_tui_and_display_environment() -> Result<()> {
    let (temp_dir, msi_path_str) = create_temp_test_msi("tui")?;

    let tui_no_dlg = MsiExecOptions::parse(["/i", &msi_path_str, "/tui"])?;
    crate::check_eq!(tui_no_dlg.execute()?, MsiExitCode::Success);

    let wxs_src = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="UIApp" Version="1.0.0" Manufacturer="Test">
        <Package Description="Test" />
        <Directory Id="TARGETDIR" Name="SourceDir" />
        <UI>
            <Dialog Id="WelcomeDlg" Width="370" Height="270" Title="Welcome">
                <Control Id="Next" Type="PushButton" X="236" Y="243" Width="56" Height="17" Default="yes" Text="Next">
                    <Publish Event="EndDialog" Value="Return">1</Publish>
                </Control>
                <Control Id="Cancel" Type="PushButton" X="300" Y="243" Width="56" Height="17" Cancel="yes" Text="Cancel">
                    <Publish Event="EndDialog" Value="Exit">1</Publish>
                </Control>
            </Dialog>
            <InstallUISequence>
                <Show Dialog="WelcomeDlg" Before="ExecuteAction" />
            </InstallUISequence>
        </UI>
    </Product>
</Wix>
"#;
    let ui_wxs_path = temp_dir.join("ui_app.wxs");
    let ui_msi_path = temp_dir.join("ui_app.msi");
    fs::write(&ui_wxs_path, wxs_src)?;
    let build_opts = crate::wix::toolchain::WixBuildOptions {
        output: Some(ui_msi_path.clone()),
        sources: vec![ui_wxs_path],
        suppress_ice: true,
        ..Default::default()
    };
    build_opts.execute()?;

    let tui_opts = MsiExecOptions::parse(["/i", &ui_msi_path.to_string_lossy(), "/tui"])?;
    crate::check_eq!(tui_opts.execute()?, MsiExitCode::Success);

    let mut esc_in = std::io::Cursor::new([0x1bu8]);
    let mut esc_out = Vec::new();
    crate::check_eq!(
        tui_opts.execute_with_streams(Some(&mut esc_in), Some(&mut esc_out))?,
        MsiExitCode::UserExit
    );

    let mut cr_in = std::io::Cursor::new([0x0du8]);
    let mut cr_out = Vec::new();
    crate::check_eq!(
        tui_opts.execute_with_streams(Some(&mut cr_in), Some(&mut cr_out))?,
        MsiExitCode::Success
    );

    let mut fail_in = std::io::Cursor::new([0x0du8]);
    let mut failing_writer = FailingWriter;
    crate::check!(tui_opts
        .execute_with_streams(Some(&mut fail_in), Some(&mut failing_writer))
        .is_err());
    std::io::Write::flush(&mut FailingWriter)?;

    std::env::set_var("DISPLAY", ":0");
    crate::check_eq!(
        MsiExecOptions::parse(["/i", &msi_path_str])?.execute()?,
        MsiExitCode::Success
    );
    std::env::remove_var("DISPLAY");

    std::env::set_var("WAYLAND_DISPLAY", "wayland-0");
    crate::check_eq!(
        MsiExecOptions::parse(["/i", &msi_path_str])?.execute()?,
        MsiExitCode::Success
    );
    std::env::remove_var("WAYLAND_DISPLAY");

    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}

/// Verifies `write_execution_log` flag permutations and log generation on prepare/execute failures.
#[test]
fn test_execute_logging_and_failure_paths() -> Result<()> {
    let (temp_dir, msi_path_str) = create_temp_test_msi("logging")?;
    let log_file = temp_dir.join("exec_test.log");
    let full_logging = LoggingOptions::parse("iwearucmopvx!", log_file.to_string_lossy())?;

    let log_opts = MsiExecOptions {
        action: ActionMode::Install {
            package_path: msi_path_str,
        },
        ui_level: UiLevel::None,
        logging: Some(full_logging.clone()),
        properties: HashMap::new(),
        tui: false,
    };
    crate::check_eq!(log_opts.execute()?, MsiExitCode::Success);
    let log_text = fs::read_to_string(&log_file)?;
    crate::check!(log_text.contains("=== Verbose logging started ==="));
    crate::check!(log_text.contains("=== Logging stopped ==="));

    let test_err = MsiError::ExecutionFailed {
        action: "TestAction".to_string(),
        return_code: 1603,
        message: "Simulated test error".to_string(),
    };
    let mut test_ctx = EvaluationContext::new();
    test_ctx.set_property("PROP_FOO", "BAR");
    let mut worker = WorkerContext::new();
    worker.register_component_client(
        "comp_sample",
        "{11111111-1111-1111-1111-111111111111}",
        None,
    );
    worker.commit()?;
    worker
        .custom_action_executor()
        .log("Custom action detail log line");

    for flags in [
        "+iwearucmopvx!",
        "+iwearucmopvx",
        "+",
        "+r",
        "+i",
        "+v",
        "+e",
        "+p",
    ] {
        let opts = LoggingOptions::parse(flags, log_file.to_string_lossy())?;
        write_execution_log(&opts, &test_ctx, &worker, Some(&test_err))?;
        write_execution_log(&opts, &test_ctx, &worker, None)?;
    }

    let bad_logging = LoggingOptions::parse("v", "/nonexistent_dir_xyz123/impossible/test.log")?;
    crate::check!(write_execution_log(
        &bad_logging,
        &EvaluationContext::new(),
        &WorkerContext::new(),
        None
    )
    .is_err());

    verify_corrupt_and_failing_packages(&temp_dir, &full_logging)?;
    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}

/// Exercises corrupt MSI, invalid condition syntax, Type 19 abort, and deferred custom action failure paths.
///
/// # Arguments
///
/// * `temp_dir` - Scratch directory for temporary `.msi` fixtures.
/// * `full_logging` - Verbose [`LoggingOptions`] for failure-log verification.
///
/// # Returns
///
/// `Ok(())` when all failure modes produce expected results.
///
/// # Errors
///
/// Returns [`MsiError`] if fixture creation fails unexpectedly.
fn verify_corrupt_and_failing_packages(
    temp_dir: &std::path::Path,
    full_logging: &LoggingOptions,
) -> Result<()> {
    let corrupt_path = temp_dir.join("corrupted.msi");
    fs::write(&corrupt_path, b"not a valid package")?;
    crate::check!(
        MsiExecOptions::parse(["/i", &corrupt_path.to_string_lossy(), "/qn"])?
            .execute()
            .is_err()
    );

    let mut pkg_bad_cond = Package::builder()
        .product_name("BadCondApp")
        .version(ProductVersion::new(1, 0, 0))
        .manufacturer("TestManufacturer")
        .product_code("{32345678-1234-1234-1234-123456789012}")
        .build()?;
    pkg_bad_cond.database_mut().add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("BadAction".to_string()),
            FieldValue::String("== INVALID_SYNTAX".to_string()),
            FieldValue::Short(1),
        ]),
    );
    let bad_cond_path = temp_dir.join("bad_cond.msi");
    pkg_bad_cond.save(&bad_cond_path)?;
    crate::check!(
        MsiExecOptions::parse(["/i", &bad_cond_path.to_string_lossy(), "/qn"])?
            .execute()
            .is_err()
    );

    let mut pkg_fail_ca = Package::builder()
        .product_name("FailCaApp")
        .version(ProductVersion::new(1, 0, 0))
        .manufacturer("TestManufacturer")
        .product_code("{42345678-1234-1234-1234-123456789012}")
        .build()?;
    pkg_fail_ca.database_mut().add_record(
        "CustomAction",
        Record::with_fields(vec![
            FieldValue::String("FailAction".to_string()),
            FieldValue::Short(19),
            FieldValue::String("Installation Aborted By Action".to_string()),
            FieldValue::String(String::new()),
            FieldValue::Null,
        ]),
    );
    pkg_fail_ca.database_mut().add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("FailAction".to_string()),
            FieldValue::String("1".to_string()),
            FieldValue::Short(1),
        ]),
    );
    let fail_ca_path = temp_dir.join("fail_ca.msi");
    pkg_fail_ca.save(&fail_ca_path)?;
    let mut fail_ca_opts = MsiExecOptions::parse(["/i", &fail_ca_path.to_string_lossy(), "/qn"])?;
    crate::check_eq!(fail_ca_opts.execute()?, MsiExitCode::InstallFailure);
    fail_ca_opts.logging = Some(full_logging.clone());
    crate::check_eq!(fail_ca_opts.execute()?, MsiExitCode::InstallFailure);

    verify_deferred_exec_failure_package(temp_dir, full_logging)
}

/// Verifies deferred executable custom action failure handling with and without logging.
///
/// # Arguments
///
/// * `temp_dir` - Temporary directory for writing the test package.
/// * `full_logging` - Verbose [`LoggingOptions`] configuration.
///
/// # Returns
///
/// `Ok(())` when both runs return [`MsiExitCode::InstallFailure`].
///
/// # Errors
///
/// Returns [`MsiError`] if fixture creation fails unexpectedly.
fn verify_deferred_exec_failure_package(
    temp_dir: &std::path::Path,
    full_logging: &LoggingOptions,
) -> Result<()> {
    #[cfg(windows)]
    let fail_cmd = "cmd.exe /c exit 1";
    #[cfg(not(windows))]
    let fail_cmd = "/usr/bin/false";

    let mut pkg_fail_exec = Package::builder()
        .product_name("FailExecApp")
        .version(ProductVersion::new(1, 0, 0))
        .manufacturer("TestManufacturer")
        .product_code("{52345678-1234-1234-1234-123456789012}")
        .build()?;
    pkg_fail_exec.database_mut().add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("FAIL_CMD".to_string()),
            FieldValue::String(fail_cmd.to_string()),
        ]),
    );
    pkg_fail_exec.database_mut().add_record(
        "CustomAction",
        Record::with_fields(vec![
            FieldValue::String("FailExeAction".to_string()),
            FieldValue::Short(0x0032 | 0x0400),
            FieldValue::String("FAIL_CMD".to_string()),
            FieldValue::String(String::new()),
            FieldValue::Null,
        ]),
    );
    pkg_fail_exec.database_mut().add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("FailExeAction".to_string()),
            FieldValue::String("1".to_string()),
            FieldValue::Short(1),
        ]),
    );
    let fail_exec_path = temp_dir.join("fail_exec.msi");
    pkg_fail_exec.save(&fail_exec_path)?;
    let mut fail_exec_opts =
        MsiExecOptions::parse(["/i", &fail_exec_path.to_string_lossy(), "/qn"])?;
    crate::check_eq!(fail_exec_opts.execute()?, MsiExitCode::InstallFailure);
    fail_exec_opts.logging = Some(full_logging.clone());
    crate::check_eq!(fail_exec_opts.execute()?, MsiExitCode::InstallFailure);
    Ok(())
}

/// Verifies `maybe_run_tui` returns `Ok(None)` when `DISPLAY` is set and `tui` is false.
#[test]
fn test_execute_non_tui_when_display_set() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let pkg_path = temp_dir.path().join("disp_test.msi");
    Package::builder()
        .product_name("DispApp")
        .manufacturer("Vendor")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{11111111-1111-1111-1111-111111111199}")
        .build()?
        .save(&pkg_path)?;

    std::env::remove_var("DISPLAY");
    std::env::remove_var("WAYLAND_DISPLAY");
    let non_tui_opts = MsiExecOptions::parse(["/i", &pkg_path.to_string_lossy()])?;
    crate::check_eq!(non_tui_opts.execute()?, MsiExitCode::Success);

    std::env::set_var("DISPLAY", ":99");
    crate::check_eq!(non_tui_opts.execute()?, MsiExitCode::Success);
    std::env::remove_var("DISPLAY");

    std::env::set_var("WAYLAND_DISPLAY", "wayland-0");
    crate::check_eq!(non_tui_opts.execute()?, MsiExitCode::Success);
    std::env::remove_var("WAYLAND_DISPLAY");
    Ok(())
}
