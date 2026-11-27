//! Tests for end-to-end package lifecycle and `harvest` subcommands.

use super::*;

/// Exercises direct `msiexec` slash-flag parity (`/i`, `/x`, `/tui`, `/console`) in `run_with_args`.
fn assert_msiexec_flag_parity_in_run_with_args(app_str: &str) {
    for args in [
        &["msi", "/i", app_str, "/qn"][..],
        &["msi", "-i", app_str][..],
        &["msi", "/x", app_str, "/qb"][..],
        &["msi", "/i", app_str, "/tui"][..],
        &["msi", "/i", app_str, "--tui"][..],
        &["msi", "/i", app_str, "-tui"][..],
        &["msi", "/i", app_str, "/console"][..],
        &["msi", "/i", app_str, "--console"][..],
    ] {
        assert_eq!(run_with_args(to_os(args)), ExitCode::SUCCESS);
    }

    for bad_args in [
        &["msi", "/i"][..],
        &["msi"][..],
        &["msi", "install", "nonexistent_file_xyz.msi"][..],
        &["msi", "/i", "nonexistent_file_xyz.msi"][..],
        &["msi", "--totally-invalid-cli-flag-xyz"][..],
    ] {
        assert_eq!(run_with_args(to_os(bad_args)), ExitCode::FAILURE);
    }
}

/// Tests `run_with_args` covering command-line invocations including direct `msiexec` syntax.
#[test]
fn test_run_with_args() {
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_run_args_{}", std::process::id()));
    assert!(std::fs::create_dir_all(&temp_dir).is_ok());
    let app_file = temp_dir.join("app.msi");
    let patch_file = temp_dir.join("patch.msp");

    let test_pkg = make_test_pkg(true);
    assert!(test_pkg.save(&app_file).is_ok());

    let patch_builder =
        msi::wix::patch::PatchPackageBuilder::new("{99999999-9999-9999-9999-999999999999}");
    let patch_bytes = patch_builder.build().unwrap_or_default();
    assert!(std::fs::write(&patch_file, patch_bytes).is_ok());

    let app_str = app_file.to_string_lossy().to_string();
    let patch_str = patch_file.to_string_lossy().to_string();

    assert_eq!(
        run_with_args(to_os(&[
            "msi",
            "create",
            "--name",
            "Sample App",
            "--manufacturer",
            "Sample Corp",
            "--version",
            "1.0.0",
            "--product-code",
            "{12345678-1234-1234-1234-1234567890AB}",
        ])),
        ExitCode::SUCCESS
    );
    assert!(std::fs::remove_file("Sample App.msi").is_ok());

    assert_eq!(
        run_with_args(to_os(&[
            "msi",
            "create",
            "--name",
            "",
            "--manufacturer",
            "Sample Corp",
            "--version",
            "1.0.0",
            "--product-code",
            "{12345678-1234-1234-1234-1234567890AB}",
        ])),
        ExitCode::FAILURE
    );
    assert_eq!(
        run_with_args(to_os(&["msi", "--unrecognized-flag"])),
        ExitCode::FAILURE
    );
    assert_eq!(run_with_args(to_os(&["msi", "--help"])), ExitCode::SUCCESS);
    assert_eq!(
        run_with_args(to_os(&["msi", "--version"])),
        ExitCode::SUCCESS
    );

    for cmd in [
        &["msi", "install", app_str.as_str(), "--ui", "quiet"][..],
        &["msi", "uninstall", app_str.as_str()][..],
        &["msi", "admin", app_str.as_str()][..],
        &["msi", "repair", app_str.as_str(), "-f", "omus"][..],
        &["msi", "advertise", app_str.as_str(), "--user"][..],
        &["msi", "patch", app_str.as_str(), patch_str.as_str()][..],
        &["msi", "sign", app_str.as_str()][..],
    ] {
        assert_eq!(run_with_args(to_os(cmd)), ExitCode::SUCCESS);
    }
    assert_eq!(
        run_with_args(to_os(&[
            "msi",
            "pack",
            "-sval",
            "-ext",
            "WixUIExtension",
            "-arch",
            "x64",
            "-out",
            "unused_out.msi",
            "nonexistent_source.wxs",
        ])),
        ExitCode::FAILURE
    );

    assert_msiexec_flag_parity_in_run_with_args(&app_str);
    assert!(std::fs::remove_dir_all(&temp_dir).is_ok());
}

/// Exercises `DISPLAY` and `WAYLAND_DISPLAY` headless TUI auto-detection branches during `install`.
fn assert_display_env_tui_detection(pkg_str: &str) {
    let old_disp = std::env::var("DISPLAY").ok();
    let old_wayland = std::env::var("WAYLAND_DISPLAY").ok();
    // SAFETY: Test mutations isolated to test process and restored before return.
    unsafe {
        std::env::remove_var("DISPLAY");
        std::env::remove_var("WAYLAND_DISPLAY");
    }
    for (disp, wayland) in [(None, None), (Some(":0"), None), (None, Some("wayland-0"))] {
        // SAFETY: Test mutations isolated to test process.
        unsafe {
            match disp {
                Some(v) => std::env::set_var("DISPLAY", v),
                None => std::env::remove_var("DISPLAY"),
            }
            match wayland {
                Some(v) => std::env::set_var("WAYLAND_DISPLAY", v),
                None => std::env::remove_var("WAYLAND_DISPLAY"),
            }
        }
        assert!(run(&Cli {
            command: Commands::Install(InstallArgs {
                package: pkg_str.to_string(),
                ui: CliUiLevel::Basic,
                log: None,
                properties: vec![],
                tui: false,
            }),
        })
        .is_ok());
    }
    // SAFETY: Test cleanup restores process environment variables.
    let restore_env = |key: &'static str, old: Option<String>| unsafe {
        match old {
            Some(val) => std::env::set_var(key, val),
            None => std::env::remove_var(key),
        }
    };
    restore_env("TEST_CLI_ENV_RESTORE", Some("dummy_val".to_string()));
    assert_eq!(
        std::env::var("TEST_CLI_ENV_RESTORE").ok().as_deref(),
        Some("dummy_val")
    );
    restore_env("TEST_CLI_ENV_RESTORE", None);
    assert!(std::env::var("TEST_CLI_ENV_RESTORE").is_err());
    restore_env("DISPLAY", old_disp);
    restore_env("WAYLAND_DISPLAY", old_wayland);
}

/// Prepares `pkg_path` with `Dialog`, `Property`, and `MsiEmbeddedChainer` rows for lifecycle tests.
fn write_lifecycle_package_fixture(pkg_path: &Path) {
    let mut pkg = make_real_app_pkg(true);
    pkg.database_mut().add_record(
        "Property",
        msi::database::tables::record::Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    let dlg_row = msi::database::tables::ui::DialogRow {
        dialog: "WelcomeDlg".to_string(),
        h_centering: 50,
        v_centering: 50,
        width: 370,
        height: 270,
        attributes: 3,
        title: Some("Welcome to Real Cli App".to_string()),
        control_first: "NextButton".to_string(),
        control_default: Some("NextButton".to_string()),
        control_cancel: Some("CancelButton".to_string()),
    };
    pkg.database_mut().add_record("Dialog", dlg_row.to_record());
    for id in [FieldValue::String("Chainer1".to_string()), FieldValue::Null] {
        pkg.database_mut().add_record(
            "MsiEmbeddedChainer",
            msi::database::tables::record::Record::with_fields(vec![
                id,
                FieldValue::String("1".to_string()),
                FieldValue::String("/q".to_string()),
                FieldValue::String("Src".to_string()),
                FieldValue::Short(0),
            ]),
        );
    }
    assert!(pkg.save(pkg_path).is_ok());
}

/// Tests full end-to-end package lifecycle via CLI (`info`, `install`, `repair`, `admin`, `advertise`, `uninstall`).
#[test]
fn test_cli_real_package_lifecycle() {
    let fallback = make_real_app_pkg(false);
    assert!(fallback.database().tables.is_empty());
    let temp_dir = std::env::temp_dir().join("msi_cli_lifecycle_test");
    assert!(std::fs::create_dir_all(&temp_dir).is_ok());
    let pkg_path = temp_dir.join("lifecycle.msi");
    let log_path = temp_dir.join("install.log");
    write_lifecycle_package_fixture(&pkg_path);

    let pkg_str = pkg_path.to_string_lossy().to_string();
    let log_str = log_path.to_string_lossy().to_string();

    let info_str = run(&Cli {
        command: Commands::Info(InfoArgs {
            path: pkg_str.clone(),
        }),
    })
    .unwrap_or_default();
    assert!(info_str.contains("Package: Real Cli App"));
    assert!(info_str.contains("Version: 1.2.0"));
    assert!(info_str.contains("Manufacturer: Acme Systems"));

    let install_str = run(&Cli {
        command: Commands::Install(InstallArgs {
            package: pkg_str.clone(),
            ui: CliUiLevel::Full,
            log: Some(log_str.clone()),
            properties: vec![
                "MYPROP=Value1".to_string(),
                "NO_EQUALS_PROPERTY".to_string(),
            ],
            tui: true,
        }),
    })
    .unwrap_or_default();
    assert!(install_str.contains("Successfully installed package 'Real Cli App' v1.2.0"));

    assert_display_env_tui_detection(&pkg_str);

    let repair_str = run(&Cli {
        command: Commands::Repair(RepairArgs {
            package: pkg_str.clone(),
            flags: "omus".to_string(),
            log: Some(log_str.clone()),
        }),
    })
    .unwrap_or_default();
    assert!(repair_str.contains("Successfully repaired package 'Real Cli App' v1.2.0"));

    let admin_str = run(&Cli {
        command: Commands::Admin(AdminArgs {
            package: pkg_str.clone(),
            ui: CliUiLevel::Basic,
            log: Some(log_str.clone()),
        }),
    })
    .unwrap_or_default();
    assert!(
        admin_str.contains("Administrative installation completed for 'Real Cli App' (cabs: 1)")
    );

    let adv_str = run(&Cli {
        command: Commands::Advertise(AdvertiseArgs {
            package: pkg_str.clone(),
            user: true,
        }),
    })
    .unwrap_or_default();
    assert!(adv_str.contains("Successfully advertised package 'Real Cli App' (User)"));

    let uninstall_str = run(&Cli {
        command: Commands::Uninstall(UninstallArgs {
            package: pkg_str,
            ui: CliUiLevel::Quiet,
            log: Some(log_str),
        }),
    })
    .unwrap_or_default();
    assert!(uninstall_str.contains("Successfully uninstalled package 'Real Cli App' v1.2.0"));

    assert!(std::fs::remove_dir_all(&temp_dir).is_ok());
}

/// Tests package commands with no log file specified and property loading.
#[test]
fn test_cli_real_package_no_log_and_properties() {
    let _fallback = make_nolog_pkg(false);
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_nolog_test_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));
    let pkg_path = temp_dir.join("nolog.msi");

    let mut pkg = make_nolog_pkg(true);

    pkg.database_mut().add_record(
        "Property",
        msi::database::tables::record::Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    assert!(pkg.save(&pkg_path).is_ok());

    assert!(run(&Cli {
        command: Commands::Install(InstallArgs {
            package: pkg_path.to_string_lossy().to_string(),
            ui: CliUiLevel::Quiet,
            log: None,
            properties: vec![],
            tui: false,
        }),
    })
    .is_ok());

    assert!(run(&Cli {
        command: Commands::Install(InstallArgs {
            package: pkg_path.to_string_lossy().to_string(),
            ui: CliUiLevel::Quiet,
            log: None,
            properties: vec![],
            tui: true,
        }),
    })
    .is_ok());

    assert!(run(&Cli {
        command: Commands::Repair(RepairArgs {
            package: pkg_path.to_string_lossy().to_string(),
            flags: "omus".to_string(),
            log: None,
        }),
    })
    .is_ok());

    assert!(run(&Cli {
        command: Commands::Admin(AdminArgs {
            package: pkg_path.to_string_lossy().to_string(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    })
    .is_ok());

    assert!(run(&Cli {
        command: Commands::Uninstall(UninstallArgs {
            package: pkg_path.to_string_lossy().to_string(),
            ui: CliUiLevel::Quiet,
            log: None,
        }),
    })
    .is_ok());

    let mut test_ctx = EvaluationContext::new();
    load_package_properties(&pkg, &mut test_ctx);

    drop(std::fs::remove_dir_all(&temp_dir));
}
