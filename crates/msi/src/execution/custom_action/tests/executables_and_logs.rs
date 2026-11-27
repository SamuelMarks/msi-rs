//! Unit tests for executable custom actions, shell translation, formatting/script errors, and log mutex recovery.

use super::super::*;
use crate::error::{MsiError, Result};
use crate::execution::properties::EvaluationContext;
use std::fs;
use std::path::{Path, PathBuf};

/// Verifies `parse_command_line`, `is_executable_in_path`, and `translate_shell_command` across `cmd.exe`/`.cmd`/`.bat` cases.
#[test]
fn test_command_line_parsing_and_shell_translation() {
    let (prog, args) =
        parse_command_line(r#""C:\Program Files\App\bin.exe" arg1 "arg with spaces""#);
    assert_eq!(prog, PathBuf::from(r"C:\Program Files\App\bin.exe"));
    assert_eq!(args, vec!["arg1", "arg with spaces"]);

    let (empty_prog, empty_args) = parse_command_line("");
    assert_eq!(empty_prog, PathBuf::new());
    assert_eq!(empty_args.len(), 0);

    let tab = char::from(9u8);
    let (split_prog, split_args) =
        parse_command_line(&format!(r#"cmd.exe   arg1{tab}{tab}arg2  "arg 3""#));
    assert_eq!(split_prog, PathBuf::from("cmd.exe"));
    assert_eq!(split_args, vec!["arg1", "arg2", "arg 3"]);

    #[cfg(not(target_os = "windows"))]
    {
        assert!(is_executable_in_path(Path::new("/bin/sh")));
        assert!(is_executable_in_path(Path::new("sh")));
    }
    assert!(!is_executable_in_path(Path::new(
        "/non/existent/abs/binary/path"
    )));
    assert!(!is_executable_in_path(Path::new(
        "non_existent_binary_xyz_99999"
    )));

    let (non_cmd_p, non_cmd_a) =
        translate_shell_command(Path::new("custom.exe"), &["arg".to_string()]);
    assert_eq!(non_cmd_p, PathBuf::from("custom.exe"));
    assert_eq!(non_cmd_a, vec!["arg".to_string()]);

    #[cfg(not(target_os = "windows"))]
    {
        for (raw_prog, raw_args, expected_args) in [
            (
                "cmd.exe",
                vec!["/c".to_string(), r#""[INSTALLFOLDER]\libscript\libscript.cmd" --arg1"#.to_string()],
                vec!["[INSTALLFOLDER]/libscript/libscript.sh".to_string(), "--arg1".to_string()],
            ),
            (
                "cmd",
                vec!["/crun.bat".to_string(), "extra".to_string()],
                vec!["run.sh".to_string(), "extra".to_string()],
            ),
            (
                "cmd.exe",
                vec!["script.py".to_string(), "arg".to_string()],
                vec!["script.py".to_string(), "arg".to_string()],
            ),
            (r"C:\Windows\System32\cmd.exe", vec![], vec![]),
            (
                "cmd.exe",
                vec!["/k".to_string(), "run.cmd".to_string()],
                vec!["run.sh".to_string()],
            ),
            ("cmd.exe", vec!["/Ctest.bat".to_string()], vec!["test.sh".to_string()]),
            ("cmd.exe", vec!["/c".to_string()], vec![]),
            (
                r"C:\App\setup.cmd",
                vec!["--opt".to_string(), r"sub\dir".to_string()],
                vec!["C:/App/setup.sh".to_string(), "--opt".to_string(), "sub/dir".to_string()],
            ),
            (
                "cmd.exe",
                vec![
                    "/c".to_string(),
                    r#""C:\Program Files\App\setup.cmd" --dir "C:\Data Folder" --name "Test Service""#
                        .to_string(),
                ],
                vec![
                    "C:/Program Files/App/setup.sh".to_string(),
                    "--dir".to_string(),
                    "C:/Data Folder".to_string(),
                    "--name".to_string(),
                    "Test Service".to_string(),
                ],
            ),
        ] {
            let (p, a) = translate_shell_command(Path::new(raw_prog), &raw_args);
            assert_eq!(p, PathBuf::from("/bin/sh"));
            assert_eq!(a, expected_args);
        }
    }
}

/// Verifies Type 2 (`Exe`), Type 18 (`InstalledExe`), Type 34 (`DirectoryExe`), and Type 50 (`PropertyExe`) execution.
#[test]
fn test_executable_custom_action_source_types() -> Result<()> {
    let mut executor = CustomActionExecutor::new();
    executor.binaries.insert("MyExeBinary".to_string(), vec![0]);
    let mut context = EvaluationContext::new();
    context.set_property("INSTALLFOLDER", "/opt/libscript");
    context.set_property("APP_EXE", "/bin/echo");
    context.set_property("CustomActionData", "some_data");

    crate::check!(matches!(
        executor.execute(
            &CustomActionDefinition::parse("ExeAction", 2, "MyExeBinary", "arg1 arg2")?,
            &mut context
        ),
        Err(MsiError::CustomActionFailed { .. })
    ));
    crate::check_eq!(
        executor.execute(
            &CustomActionDefinition::parse("InstalledExeAction", 18, "MyFileKey", "arg3 arg4")?,
            &mut context
        )?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        executor.execute(
            &CustomActionDefinition::parse("DirectoryExeAction", 34, "MyDirKey", "arg5")?,
            &mut context
        )?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        executor.execute(
            &CustomActionDefinition::parse("EmptyDirExe", 34, "MyDirKey", "")?,
            &mut context
        )?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        executor.execute(
            &CustomActionDefinition::parse("PropExeFallback", 50, "non_existent_prog_cmd", "")?,
            &mut context
        )?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        executor.execute(
            &CustomActionDefinition::parse("PropExeRootDir", 50, "/", "")?,
            &mut context
        )?,
        ERROR_SUCCESS
    );

    #[cfg(not(target_os = "windows"))]
    {
        let type50 = CustomActionDefinition::parse(
            "CA_RunProp",
            MSIDB_CUSTOM_ACTION_TYPE_PROPERTY_EXE,
            "APP_EXE",
            "hello world",
        )?;
        crate::check_eq!(executor.execute(&type50, &mut context)?, ERROR_SUCCESS);
    }

    let missing_bin_exe = CustomActionDefinition::parse(
        "MissingBinExe",
        MSIDB_CUSTOM_ACTION_TYPE_EXE,
        "MissingKey",
        "",
    )?;
    crate::check!(executor.execute(&missing_bin_exe, &mut context).is_err());
    Ok(())
}

/// Verifies `stdout`/`stderr` capture, non-zero exit codes, `Continue` mode, and `Async` execution.
#[test]
fn test_executable_action_stderr_continue_and_async() -> Result<()> {
    let executor = CustomActionExecutor::new();
    let mut context = EvaluationContext::new();

    #[cfg(not(target_os = "windows"))]
    {
        context.set_property("SH_EXE", "/bin/sh");

        let type_stderr = CustomActionDefinition::parse(
            "CA_TestStderr",
            50,
            "SH_EXE",
            r#"dummy -c "echo out_msg; echo err_msg >&2; exit 0""#,
        )?;
        crate::check_eq!(executor.execute(&type_stderr, &mut context)?, ERROR_SUCCESS);
        let logs = executor.execution_logs();
        crate::check!(logs.iter().any(|l| l.contains("STDERR: err_msg")));
        crate::check!(logs.iter().any(|l| l.contains("STDOUT: out_msg")));

        let type_fail =
            CustomActionDefinition::parse("CA_TestFail", 50, "SH_EXE", r#"dummy -c "exit 1""#)?;
        crate::check!(matches!(
            executor.execute(&type_fail, &mut context),
            Err(MsiError::CustomActionFailed { .. })
        ));

        let type_fail_continue = CustomActionDefinition::parse(
            "CA_TestFailContinue",
            50 + 64,
            "SH_EXE",
            r#"dummy -c "exit 1""#,
        )?;
        crate::check_eq!(
            executor.execute(&type_fail_continue, &mut context)?,
            ERROR_SUCCESS
        );

        let type_async = CustomActionDefinition::parse(
            "CA_TestAsync",
            50 + 128,
            "SH_EXE",
            r#"dummy -c "exit 0""#,
        )?;
        crate::check_eq!(executor.execute(&type_async, &mut context)?, ERROR_SUCCESS);

        let type_reboot_sync = CustomActionDefinition::parse(
            "CA_TestRebootSync",
            50,
            "SH_EXE",
            r#"dummy -c "exit 194""#,
        )?;
        crate::check_eq!(
            executor.execute(&type_reboot_sync, &mut context)?,
            crate::execution::native_action::ERROR_SUCCESS_REBOOT_REQUIRED
        );

        let type_reboot_continue = CustomActionDefinition::parse(
            "CA_TestRebootContinue",
            50 + 64,
            "SH_EXE",
            r#"dummy -c "exit 194""#,
        )?;
        crate::check_eq!(
            executor.execute(&type_reboot_continue, &mut context)?,
            ERROR_SUCCESS
        );
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let temp_dir =
            std::env::temp_dir().join(format!("msi_test_bad_spawn_{}", std::process::id()));
        if temp_dir.exists() {
            fs::remove_dir_all(&temp_dir)?;
        }
        fs::create_dir_all(&temp_dir)?;
        let non_exec_file = temp_dir.join("non_exec.bin");
        fs::write(&non_exec_file, b"not executable")?;
        fs::set_permissions(&non_exec_file, fs::Permissions::from_mode(0o644))?;
        context.set_property("BAD_EXE", non_exec_file.to_string_lossy());

        let bad_sync = CustomActionDefinition::parse("BadSync", 0x0032, "BAD_EXE", "arg")?;
        crate::check!(executor.execute(&bad_sync, &mut context).is_err());

        let bad_cont = CustomActionDefinition::parse(
            "BadCont",
            0x0032 | MSIDB_CUSTOM_ACTION_TYPE_CONTINUE,
            "BAD_EXE",
            "arg",
        )?;
        crate::check_eq!(executor.execute(&bad_cont, &mut context)?, ERROR_SUCCESS);

        let non_exec_async = CustomActionDefinition::parse(
            "BadAsync",
            0x0032 | MSIDB_CUSTOM_ACTION_TYPE_ASYNC,
            "BAD_EXE",
            "arg",
        )?;
        crate::check!(executor.execute(&non_exec_async, &mut context).is_err());
        fs::remove_dir_all(&temp_dir)?;
    }

    executor.clear_execution_logs();
    crate::check_eq!(executor.execution_logs().len(), 0);
    executor.log("Test log entry");
    crate::check_eq!(
        executor.execution_logs(),
        vec!["Test log entry".to_string()]
    );
    executor.clear_execution_logs();
    crate::check_eq!(executor.execution_logs().len(), 0);
    Ok(())
}

/// Verifies `/bin/sh` relative and absolute script resolution with and without working directories.
#[test]
#[cfg(not(target_os = "windows"))]
fn test_custom_action_sh_script_working_dir_resolution() -> Result<()> {
    let temp_dir = std::env::temp_dir().join(format!("msi_test_sh_rel_{}", std::process::id()));
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }
    fs::create_dir_all(&temp_dir)?;
    let rel_script = "my_script.sh";
    let script_full = temp_dir.join(rel_script);
    fs::write(&script_full, b"echo relative_success")?;

    #[cfg(unix)]
    {
        let runner_link = temp_dir.join("runner.sh");
        std::os::unix::fs::symlink("/bin/sh", &runner_link)?;
    }

    let mut ctx = EvaluationContext::new();
    ctx.set_property("WORKING_DIR", temp_dir.to_string_lossy());
    ctx.set_property("SCRIPT_NAME", rel_script);
    ctx.set_property("RUN_SH", "/bin/sh");

    let executor = CustomActionExecutor::new();
    for (name, raw_type, src, target) in [
        ("TestShRel", 0x0022, "WORKING_DIR", "/bin/sh [SCRIPT_NAME]"),
        (
            "TestShRelMissing",
            0x0022,
            "WORKING_DIR",
            "/bin/sh nonexistent_script.sh",
        ),
        (
            "TestShAbsMissing",
            0x0032,
            "RUN_SH",
            "dummy /nonexistent_dir_12345/missing.sh",
        ),
        (
            "TestShNoWdMissing",
            0x0032,
            "RUN_SH",
            "dummy nonexistent_relative_script.sh",
        ),
        #[cfg(unix)]
        ("RunDirScript", 0x0022, "WORKING_DIR", "runner.sh -c true"),
        ("RunAbsDirScript", 0x0022, "WORKING_DIR", "/bin/sh -c true"),
    ] {
        let ca_def = CustomActionDefinition::parse(name, raw_type, src, target)?;
        crate::check_eq!(executor.execute(&ca_def, &mut ctx)?, ERROR_SUCCESS);
    }

    let ca_sh_in_path =
        CustomActionDefinition::parse("TestShInPath", 0x0032, "RUN_SH", "dummy sh")?;
    crate::check!(matches!(
        executor.execute(&ca_sh_in_path, &mut ctx),
        Err(MsiError::CustomActionFailed { .. })
    ));

    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}

/// Verifies template format errors, script syntax errors, and poisoned `execution_logs` mutex recovery.
#[test]
fn test_custom_action_format_syntax_errors_and_mutex_poison() -> Result<()> {
    let executor = CustomActionExecutor::new();
    let poison_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _lock = executor
            .execution_logs
            .lock()
            .map(|_| std::panic::resume_unwind(Box::new("poison")));
    }));
    crate::check!(poison_res.is_err());

    let cloned = executor.clone();
    crate::check_eq!(cloned.execution_logs().len(), 0);
    crate::check_eq!(executor.execution_logs().len(), 0);
    executor.clear_execution_logs();
    executor.log("ignored");
    crate::check_eq!(executor.execution_logs().len(), 0);

    let mut fresh = CustomActionExecutor::new();
    fresh.binaries.insert("BinKey".to_string(), vec![0]);
    let mut ctx = EvaluationContext::new();
    ctx.set_property("EXE_PROP", "[UNCLOSED");
    ctx.set_property("EXE_PROP2", "echo");
    ctx.set_property("DIR_PROP", "/tmp");

    for (name, raw_type, src, target) in [
        ("ErrAbort", MSIDB_CUSTOM_ACTION_TYPE_ERROR, "", "[UNCLOSED"),
        (
            "PropAct",
            MSIDB_CUSTOM_ACTION_TYPE_PROPERTY,
            "PROP",
            "[UNCLOSED",
        ),
        ("JsAct", 0x0005 | 0x0030, "", "[UNCLOSED"),
        ("PropExe1", 0x0032, "EXE_PROP", "args"),
        ("PropExe2", 0x0032, "EXE_PROP2", "[UNCLOSED"),
        ("DirExe", 0x0022, "DIR_PROP", "[UNCLOSED"),
        (
            "BadType2",
            MSIDB_CUSTOM_ACTION_TYPE_EXE,
            "BinKey",
            "[UNCLOSED",
        ),
        (
            "BadInstExe",
            MSIDB_CUSTOM_ACTION_TYPE_INSTALLED_EXE,
            "FileKey",
            "[UNCLOSED",
        ),
    ] {
        let ca = CustomActionDefinition::parse(name, raw_type, src, target)?;
        crate::check!(fresh.execute(&ca, &mut ctx).is_err(), "{name}");
    }

    fresh.add_binary("BadJs", b"function (".to_vec());
    let bad_js =
        CustomActionDefinition::parse("BadJsAct", MSIDB_CUSTOM_ACTION_TYPE_JSCRIPT, "BadJs", "")?;
    crate::check!(fresh.execute(&bad_js, &mut ctx).is_err());

    fresh.add_binary("BadVbs", b"Sub (".to_vec());
    let bad_vbs = CustomActionDefinition::parse(
        "BadVbsAct",
        MSIDB_CUSTOM_ACTION_TYPE_VBSCRIPT,
        "BadVbs",
        "",
    )?;
    crate::check!(fresh.execute(&bad_vbs, &mut ctx).is_err());

    // DirectoryExe where working_dir exists (/tmp) but /tmp/echo does not exist (falls back to PATH)
    let dir_rel_echo =
        CustomActionDefinition::parse("DirRelEcho", 0x0022, "DIR_PROP", "echo hello")?;
    crate::check_eq!(fresh.execute(&dir_rel_echo, &mut ctx)?, 0);

    ctx.set_property("BIN_ECHO", "/bin/echo");
    let abs_echo = CustomActionDefinition::parse("AbsEcho", 0x0032, "BIN_ECHO", "ok")?;
    crate::check_eq!(fresh.execute(&abs_echo, &mut ctx)?, 0);

    ctx.set_property("BIN_SH", "/bin/sh");
    let empty_sh = CustomActionDefinition::parse("EmptySh", 0x0032, "BIN_SH", "")?;
    crate::check_eq!(fresh.execute(&empty_sh, &mut ctx)?, 0);

    // Preload binary: invalid Mach-O image triggers load_library Err log, and "." fails sandbox write
    let fake_macho = vec![0xCF, 0xFA, 0xED, 0xFE, 0, 0, 0, 0];
    fresh.add_binary("CorruptMacho", fake_macho.clone());
    crate::check!(fresh
        .execution_logs()
        .iter()
        .any(|l| l.contains("Library preload note for 'CorruptMacho'")));
    fresh.add_binary(".", fake_macho);
    Ok(())
}
