//! Tests for `install`, `uninstall`, `admin`, `repair`, `advertise`, `patch`, and CLI dispatch.

use super::*;

#[test]
fn test_cli_info() {
    let temp_dir = std::env::temp_dir().join("msi_cli_info_test");
    drop(std::fs::create_dir_all(&temp_dir));
    let test_file = temp_dir.join("test.msi");
    drop(std::fs::write(&test_file, b"test payload"));

    let cli = Cli {
        command: Commands::Info(InfoArgs {
            path: test_file.to_string_lossy().to_string(),
        }),
    };
    let result = run(&cli);
    assert!(result.is_ok());

    let cli_empty = Cli {
        command: Commands::Info(InfoArgs {
            path: "   ".to_string(),
        }),
    };
    assert_eq!(
        run(&cli_empty),
        Err(msi::MsiError::CliUsage {
            tool: "msi info",
            reason: "Path cannot be empty".to_string(),
        })
    );

    let cli_nonexistent = Cli {
        command: Commands::Info(InfoArgs {
            path: "/nonexistent/path/package.msi".to_string(),
        }),
    };
    assert_eq!(
        run(&cli_nonexistent),
        Err(msi::MsiError::CliUsage {
            tool: "msi info",
            reason: "File not found: /nonexistent/path/package.msi".to_string(),
        })
    );

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Tests install, uninstall, and admin basic commands.
#[test]
fn test_cli_install_uninstall_admin_basic() {
    let _fallback = make_test_pkg(false);
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_basic_test_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));
    let test_pkg = make_test_pkg(true);
    let test_file = temp_dir.join("test.msi");
    assert!(test_pkg.save(&test_file).is_ok());
    let pkg_path = test_file.to_string_lossy().to_string();

    // Install
    let install_cli = Cli {
        command: Commands::Install(InstallArgs {
            package: pkg_path.clone(),
            ui: CliUiLevel::Quiet,
            log: None,
            properties: vec!["INSTALLDIR=/opt/test".to_string()],
            tui: false,
        }),
    };
    assert!(run(&install_cli).is_ok());

    let install_empty = Cli {
        command: Commands::Install(InstallArgs {
            package: "   ".to_string(),
            ui: CliUiLevel::Full,
            log: None,
            properties: vec![],
            tui: false,
        }),
    };
    assert!(run(&install_empty).is_err());

    let install_nonexistent = Cli {
        command: Commands::Install(InstallArgs {
            package: "/nonexistent/path/pkg.msi".to_string(),
            ui: CliUiLevel::Quiet,
            log: None,
            properties: vec![],
            tui: false,
        }),
    };
    assert!(run(&install_nonexistent).is_err());

    // Uninstall
    let uninstall_cli = Cli {
        command: Commands::Uninstall(UninstallArgs {
            package: pkg_path.clone(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    };
    assert!(run(&uninstall_cli).is_ok());

    let uninstall_empty = Cli {
        command: Commands::Uninstall(UninstallArgs {
            package: String::new(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    };
    assert!(run(&uninstall_empty).is_err());

    let uninstall_nonexistent = Cli {
        command: Commands::Uninstall(UninstallArgs {
            package: "/nonexistent/path/pkg.msi".to_string(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    };
    assert!(run(&uninstall_nonexistent).is_err());

    // Admin
    let admin_cli = Cli {
        command: Commands::Admin(AdminArgs {
            package: pkg_path,
            ui: CliUiLevel::Basic,
            log: None,
        }),
    };
    assert!(run(&admin_cli).is_ok());

    let admin_empty = Cli {
        command: Commands::Admin(AdminArgs {
            package: String::new(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    };
    assert!(run(&admin_empty).is_err());

    let admin_nonexistent = Cli {
        command: Commands::Admin(AdminArgs {
            package: "/nonexistent/path/pkg.msi".to_string(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    };
    assert!(run(&admin_nonexistent).is_err());

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Tests install, uninstall, and admin commands with corrupt package files and bad log paths.
#[test]
fn test_cli_install_uninstall_admin_corrupt_and_bad_logs() {
    let temp_dir =
        std::env::temp_dir().join(format!("msi_cli_corrupt_test_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));
    let corrupt_file = temp_dir.join("corrupt.msi");
    drop(std::fs::write(&corrupt_file, b"corrupted non-msi content"));
    let corrupt_path = corrupt_file.to_string_lossy().to_string();

    let corrupt_install = Cli {
        command: Commands::Install(InstallArgs {
            package: corrupt_path.clone(),
            ui: CliUiLevel::Basic,
            log: None,
            properties: vec![],
            tui: false,
        }),
    };
    assert!(run(&corrupt_install).is_err());

    let corrupt_uninstall = Cli {
        command: Commands::Uninstall(UninstallArgs {
            package: corrupt_path.clone(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    };
    assert!(run(&corrupt_uninstall).is_err());

    let corrupt_admin = Cli {
        command: Commands::Admin(AdminArgs {
            package: corrupt_path,
            ui: CliUiLevel::Basic,
            log: None,
        }),
    };
    assert!(run(&corrupt_admin).is_err());

    // Invalid log paths
    let valid_pkg = make_test_pkg(true);
    let valid_file = temp_dir.join("valid.msi");
    assert!(valid_pkg.save(&valid_file).is_ok());
    let valid_path = valid_file.to_string_lossy().to_string();

    let bad_log = "/nonexistent/path/cannot_open.log".to_string();
    let bad_install = Cli {
        command: Commands::Install(InstallArgs {
            package: valid_path.clone(),
            ui: CliUiLevel::Basic,
            log: Some(bad_log.clone()),
            properties: vec![],
            tui: false,
        }),
    };
    assert!(run(&bad_install).is_err());

    let bad_uninstall = Cli {
        command: Commands::Uninstall(UninstallArgs {
            package: valid_path.clone(),
            ui: CliUiLevel::Basic,
            log: Some(bad_log.clone()),
        }),
    };
    assert!(run(&bad_uninstall).is_err());

    let bad_admin = Cli {
        command: Commands::Admin(AdminArgs {
            package: valid_path,
            ui: CliUiLevel::Basic,
            log: Some(bad_log),
        }),
    };
    assert!(run(&bad_admin).is_err());

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Exercises `repair`, `advertise`, and GUID-based product resolution via `run`.
fn run_repair_and_advertise_cases(pkg_path: &str) {
    assert!(run(&Cli {
        command: Commands::Repair(RepairArgs {
            package: pkg_path.to_string(),
            flags: "omus".to_string(),
            log: None,
        }),
    })
    .is_ok());
    for (pkg, flags) in [
        (pkg_path, "xyz_invalid_flags"),
        ("", "p"),
        ("/nonexistent/pkg.msi", "p"),
    ] {
        assert!(run(&Cli {
            command: Commands::Repair(RepairArgs {
                package: pkg.to_string(),
                flags: flags.to_string(),
                log: None,
            }),
        })
        .is_err());
    }

    for user in [false, true] {
        assert!(run(&Cli {
            command: Commands::Advertise(AdvertiseArgs {
                package: pkg_path.to_string(),
                user,
            }),
        })
        .is_ok());
    }
    for bad_pkg in ["", "/nonexistent/pkg.msi"] {
        assert!(run(&Cli {
            command: Commands::Advertise(AdvertiseArgs {
                package: bad_pkg.to_string(),
                user: false,
            }),
        })
        .is_err());
    }

    let guid = "{12345678-1234-1234-1234-1234567890AB}";
    assert!(run(&Cli {
        command: Commands::Repair(RepairArgs {
            package: guid.to_string(),
            flags: "omus".to_string(),
            log: None,
        }),
    })
    .is_ok());
    assert!(run(&Cli {
        command: Commands::Advertise(AdvertiseArgs {
            package: guid.to_string(),
            user: false,
        }),
    })
    .is_ok());
    assert!(run(&Cli {
        command: Commands::Uninstall(UninstallArgs {
            package: guid.to_string(),
            ui: CliUiLevel::Quiet,
            log: None,
        }),
    })
    .is_ok());
}

/// Exercises `.msp` CFB transform/cabinet application and patch error cases via `run`.
fn run_patch_transform_and_error_cases(
    temp_dir: &Path,
    test_file: &Path,
    pkg_path: &str,
    patch_path: &str,
) {
    assert!(run(&Cli {
        command: Commands::Patch(PatchArgs {
            package: pkg_path.to_string(),
            patch: patch_path.to_string(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    })
    .is_ok());

    for (pkg, msp) in [
        ("", patch_path),
        (pkg_path, ""),
        ("/nonexistent/pkg.msi", patch_path),
        (pkg_path, "/nonexistent/patch.msp"),
    ] {
        assert!(run(&Cli {
            command: Commands::Patch(PatchArgs {
                package: pkg.to_string(),
                patch: msp.to_string(),
                ui: CliUiLevel::Basic,
                log: None,
            }),
        })
        .is_err());
    }

    let mut patch_cfb = msi::cfb::writer::CfbWriter::new(msi::cfb::header::CfbVersion::V3);
    let mut patch_transform = msi::database::transform::DatabaseTransform::new();
    patch_transform.tables.insert(
        "Property".to_string(),
        msi::database::transform::TableTransform {
            table_name: "Property".to_string(),
            is_added: false,
            is_dropped: false,
            operations: vec![msi::database::transform::RowOperation::Insert(
                msi::database::tables::record::Record::with_fields(vec![
                    FieldValue::String("PATCHED".to_string()),
                    FieldValue::String("1".to_string()),
                ]),
            )],
        },
    );
    let mst_bytes = patch_transform.to_bytes().unwrap_or_default();
    assert!(patch_cfb.add_stream("Transform1", &mst_bytes).is_ok());
    assert!(patch_cfb
        .add_stream("NonTransformStream", b"raw non transform bytes")
        .is_ok());
    assert!(patch_cfb
        .add_stream("MsiPatchCert_Cert1", b"dummy certificate")
        .is_ok());
    assert!(patch_cfb
        .add_stream("#patch.cab", b"MSCF dummy cab")
        .is_ok());
    let real_patch_file = temp_dir.join("real_update.msp");
    assert!(std::fs::write(&real_patch_file, patch_cfb.build()).is_ok());
    let real_patch_path = real_patch_file.to_string_lossy().to_string();

    assert!(run(&Cli {
        command: Commands::Patch(PatchArgs {
            package: pkg_path.to_string(),
            patch: real_patch_path.clone(),
            ui: CliUiLevel::Basic,
            log: None,
        }),
    })
    .is_ok());

    run_patch_filesystem_error_cases(temp_dir, test_file, pkg_path, patch_path, &real_patch_path);
}

/// Exercises corrupt MSI/MSP and read-only destination error branches in `handle_patch`.
fn run_patch_filesystem_error_cases(
    temp_dir: &Path,
    test_file: &Path,
    pkg_path: &str,
    patch_path: &str,
    real_patch_path: &str,
) {
    let corrupt_msi = temp_dir.join("corrupt_pkg.msi");
    assert!(std::fs::write(&corrupt_msi, b"not an msi").is_ok());
    let invalid_cfb_file = temp_dir.join("corrupt_patch.msp");
    assert!(std::fs::write(&invalid_cfb_file, b"not a cfb").is_ok());
    let temp_str = temp_dir.to_string_lossy().to_string();

    for (pkg, msp) in [
        (corrupt_msi.to_string_lossy().as_ref(), patch_path),
        (pkg_path, temp_str.as_str()),
        (pkg_path, invalid_cfb_file.to_string_lossy().as_ref()),
    ] {
        assert!(run(&Cli {
            command: Commands::Patch(PatchArgs {
                package: pkg.to_string(),
                patch: msp.to_string(),
                ui: CliUiLevel::Basic,
                log: None,
            }),
        })
        .is_err());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let readonly_msi = temp_dir.join("readonly.msi");
        assert!(std::fs::copy(test_file, &readonly_msi).is_ok());
        assert!(
            std::fs::set_permissions(&readonly_msi, std::fs::Permissions::from_mode(0o444)).is_ok()
        );
        let ro_patch_cli = Cli {
            command: Commands::Patch(PatchArgs {
                package: readonly_msi.to_string_lossy().to_string(),
                patch: real_patch_path.to_string(),
                ui: CliUiLevel::Basic,
                log: None,
            }),
        };
        let can_write_readonly = std::fs::OpenOptions::new()
            .write(true)
            .open(&readonly_msi)
            .is_ok();
        assert_eq!(run(&ro_patch_cli).is_ok(), can_write_readonly);
        assert!(
            std::fs::set_permissions(&readonly_msi, std::fs::Permissions::from_mode(0o644)).is_ok()
        );
    }
    #[cfg(not(unix))]
    std::hint::black_box(&((test_file, real_patch_path)));
}

/// Tests repair, advertise, and patch commands.
#[test]
fn test_cli_repair_advertise_patch() {
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_repair_test_{}", std::process::id()));
    assert!(std::fs::create_dir_all(&temp_dir).is_ok());
    let test_pkg = make_test_pkg(true);
    let test_file = temp_dir.join("test.msi");
    assert!(test_pkg.save(&test_file).is_ok());
    let pkg_path = test_file.to_string_lossy().to_string();

    let patch_builder =
        msi::wix::patch::PatchPackageBuilder::new("{99999999-9999-9999-9999-999999999999}");
    let patch_bytes = patch_builder.build().unwrap_or_default();
    let patch_file = temp_dir.join("update.msp");
    assert!(std::fs::write(&patch_file, patch_bytes).is_ok());
    let patch_path = patch_file.to_string_lossy().to_string();

    run_repair_and_advertise_cases(&pkg_path);
    run_patch_transform_and_error_cases(&temp_dir, &test_file, &pkg_path, &patch_path);

    let corrupt_file = temp_dir.join("corrupt.msi");
    assert!(std::fs::write(&corrupt_file, b"corrupted payload").is_ok());
    let corrupt_path = corrupt_file.to_string_lossy().to_string();

    assert!(run(&Cli {
        command: Commands::Repair(RepairArgs {
            package: corrupt_path.clone(),
            flags: "omus".to_string(),
            log: None,
        }),
    })
    .is_err());
    assert!(run(&Cli {
        command: Commands::Advertise(AdvertiseArgs {
            package: corrupt_path,
            user: false,
        }),
    })
    .is_err());
    assert!(run(&Cli {
        command: Commands::Repair(RepairArgs {
            package: pkg_path,
            flags: "omus".to_string(),
            log: Some("/nonexistent/bad/log.log".to_string()),
        }),
    })
    .is_err());

    assert!(std::fs::remove_dir_all(&temp_dir).is_ok());
}

/// Tests raw msiexec parity commands and logging dispatcher.
#[test]
fn test_msiexec_parity_and_logging() {
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_log_test_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));
    let log_file = temp_dir.join("install.log");
    let log_str = log_file.to_string_lossy().to_string();

    let test_pkg = make_test_pkg(true);
    let app_file = temp_dir.join("app.msi");
    assert!(test_pkg.save(&app_file).is_ok());
    let app_str = app_file.to_string_lossy().to_string();

    let patch_builder =
        msi::wix::patch::PatchPackageBuilder::new("{99999999-9999-9999-9999-999999999999}");
    let patch_bytes = patch_builder.build().unwrap_or_default();
    let patch_file = temp_dir.join("patch.msp");
    drop(std::fs::write(&patch_file, patch_bytes));
    let patch_str = patch_file.to_string_lossy().to_string();

    // Test raw msiexec mode with various action flags and logging
    for raw in [
        vec![
            "/i".to_string(),
            app_str.clone(),
            "/qn".to_string(),
            "TARGETDIR=/opt/app".to_string(),
            "/l*".to_string(),
            log_str.clone(),
        ],
        vec![
            "/x".to_string(),
            app_str.clone(),
            "/l*".to_string(),
            log_str.clone(),
        ],
        vec![
            "/a".to_string(),
            app_str.clone(),
            "/l*".to_string(),
            log_str.clone(),
        ],
        vec![
            "/f".to_string(),
            app_str.clone(),
            "/l*".to_string(),
            log_str.clone(),
        ],
        vec!["/j".to_string(), app_str.clone()],
        vec![
            "/p".to_string(),
            patch_str.clone(),
            format!("TARGETPACKAGE={app_str}"),
            "/l*".to_string(),
            log_str,
        ],
        vec!["/p".to_string(), patch_str, format!("PACKAGE={app_str}")],
    ] {
        let msiexec_cli = Cli {
            command: Commands::Msiexec(MsiexecArgs { raw_args: raw }),
        };
        assert!(run(&msiexec_cli).is_ok());
    }

    // Test msiexec error paths for uninstall, admin, repair, advertise, and patch
    for bad_raw in [
        vec!["/x".to_string(), "/nonexistent/app.msi".to_string()],
        vec!["/a".to_string(), "/nonexistent/app.msi".to_string()],
        vec!["/f".to_string(), "/nonexistent/app.msi".to_string()],
        vec!["/j".to_string(), "/nonexistent/app.msi".to_string()],
        vec!["/p".to_string(), "/nonexistent/patch.msp".to_string()],
    ] {
        let bad_msiexec = Cli {
            command: Commands::Msiexec(MsiexecArgs { raw_args: bad_raw }),
        };
        assert!(run(&bad_msiexec).is_err());
    }

    // Test logging dispatcher
    let log_opts =
        LoggingOptions::parse("*v!", log_file.to_string_lossy().to_string()).unwrap_or_default();
    let logger = LoggingDispatcher::new(log_opts);
    assert!(logger.log('i', "Status informational message").is_ok());
    assert!(logger.log('w', "Warning non-fatal").is_ok());
    assert!(logger.log('e', "Error failure").is_ok());
    assert!(logger.log('p', "Property PROPERTY=1").is_ok());
    assert!(logger.log('z', "Unknown type ignored").is_ok());

    assert!(log_file.exists());
    let content = std::fs::read_to_string(&log_file).unwrap_or_default();
    assert!(content.contains("Status informational message"));
    assert!(content.contains("Warning non-fatal"));

    drop(std::fs::remove_dir_all(&temp_dir));
}
