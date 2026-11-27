//! Unit tests for `MsiExecOptions`, `RepairFlags`, `LoggingOptions`, `UiLevel`, and `MsiExitCode`.

use super::super::{
    ActionMode, AdvertiseScope, LoggingOptions, MsiExecOptions, MsiExitCode, RepairFlags, UiLevel,
    ERROR_INSTALL_FAILURE, ERROR_INSTALL_USEREXIT, ERROR_SUCCESS, ERROR_SUCCESS_REBOOT_REQUIRED,
    ERROR_UNKNOWN_PRODUCT,
};
use crate::error::Result;
use std::collections::HashMap;

/// Verifies parsing `/i` install action mode, UI level, and public property parameters.
#[test]
fn test_parse_install() {
    let opts = MsiExecOptions::parse(["/i", "setup.msi", "TRANSFORMS=custom.mst", "ADDLOCAL=ALL"]);
    assert_eq!(
        opts,
        Ok(MsiExecOptions {
            action: ActionMode::Install {
                package_path: "setup.msi".to_string(),
            },
            ui_level: UiLevel::Full,
            logging: None,
            properties: [
                ("TRANSFORMS".to_string(), "custom.mst".to_string()),
                ("ADDLOCAL".to_string(), "ALL".to_string()),
            ]
            .into_iter()
            .collect(),
            tui: false,
        })
    );
}

/// Verifies parsing `/x` uninstall action mode and `/qn` silent UI level.
#[test]
fn test_parse_uninstall_and_quiet() {
    let opts = MsiExecOptions::parse(["/x", "package.msi", "/qn"]);
    assert_eq!(
        opts,
        Ok(MsiExecOptions {
            action: ActionMode::Uninstall {
                package_path: "package.msi".to_string(),
            },
            ui_level: UiLevel::None,
            logging: None,
            properties: HashMap::new(),
            tui: false,
        })
    );
}

/// Verifies parsing `/f` repair action with granular repair flags and UI cancellation flag.
#[test]
fn test_parse_repair_flags() {
    let opts = MsiExecOptions::parse(["/fomus", "app.msi", "/qb!"]);
    let expected_flags = RepairFlags {
        reinstall_older: true,
        rewrite_user_registry: true,
        rewrite_machine_registry: true,
        overwrite_shortcuts: true,
        ..RepairFlags::default()
    };
    assert_eq!(
        opts,
        Ok(MsiExecOptions {
            action: ActionMode::Repair {
                flags: expected_flags,
                package_path: "app.msi".to_string(),
            },
            ui_level: UiLevel::Basic { no_cancel: true },
            logging: None,
            properties: HashMap::new(),
            tui: false,
        })
    );
}

/// Verifies parsing `/a` administrative installation, `/j` advertisement, and `/p` patch modes.
#[test]
fn test_parse_admin_and_advertise() {
    assert_eq!(
        MsiExecOptions::parse(["/a", "admin.msi"]),
        Ok(MsiExecOptions {
            action: ActionMode::Administrative {
                package_path: "admin.msi".to_string(),
            },
            ui_level: UiLevel::Full,
            logging: None,
            properties: HashMap::new(),
            tui: false,
        })
    );
    assert_eq!(
        MsiExecOptions::parse(["/ju", "user.msi"]),
        Ok(MsiExecOptions {
            action: ActionMode::Advertise {
                scope: AdvertiseScope::User,
                package_path: "user.msi".to_string(),
            },
            ui_level: UiLevel::Full,
            logging: None,
            properties: HashMap::new(),
            tui: false,
        })
    );
    assert_eq!(
        MsiExecOptions::parse(["/p", "update.msp"]),
        Ok(MsiExecOptions {
            action: ActionMode::ApplyPatch {
                patch_path: "update.msp".to_string(),
            },
            ui_level: UiLevel::Full,
            logging: None,
            properties: HashMap::new(),
            tui: false,
        })
    );
}

/// Verifies parsing `/l` logging options, individual flags, and `*` wildcards.
#[test]
fn test_parse_logging() -> Result<()> {
    let opts = MsiExecOptions::parse(["/i", "pkg.msi", "/lv*+!", "install.log"]);
    let expected_log = LoggingOptions {
        log_file: "install.log".to_string(),
        status: true,
        warnings: true,
        errors: true,
        action_starts: true,
        action_records: true,
        user_requests: true,
        ui_parameters: true,
        out_of_memory: true,
        out_of_disk: true,
        terminal_props: true,
        verbose: true,
        extra_debugging: false,
        append: true,
        flush_immediately: true,
    };
    crate::check_eq!(
        opts,
        Ok(MsiExecOptions {
            action: ActionMode::Install {
                package_path: "pkg.msi".to_string(),
            },
            ui_level: UiLevel::Full,
            logging: Some(expected_log),
            properties: HashMap::new(),
            tui: false,
        })
    );

    let all_log = LoggingOptions::parse("iwearucmopvx", "all.log");
    crate::check_eq!(
        all_log,
        Ok(LoggingOptions {
            log_file: "all.log".to_string(),
            status: true,
            warnings: true,
            errors: true,
            action_starts: true,
            action_records: true,
            user_requests: true,
            ui_parameters: true,
            out_of_memory: true,
            out_of_disk: true,
            terminal_props: true,
            verbose: true,
            extra_debugging: true,
            append: false,
            flush_immediately: false,
        })
    );

    let opts_upper_l = MsiExecOptions::parse(["/I", "pkg.msi", "/L*", "out.log"])?;
    crate::check!(opts_upper_l.logging.is_some());
    Ok(())
}

/// Verifies parsing attached parameters such as `-ipackage.msi` and `-ppatch.msp`.
#[test]
fn test_parse_attached_params() -> Result<()> {
    crate::check_eq!(
        MsiExecOptions::parse(["-ipackage.msi", "/qr"])?.ui_level,
        UiLevel::Reduced
    );
    crate::check_eq!(
        MsiExecOptions::parse(["-xpackage.msi", "/qb"])?.ui_level,
        UiLevel::Basic { no_cancel: false }
    );
    crate::check_eq!(
        MsiExecOptions::parse(["-apackage.msi", "/qf"])?.ui_level,
        UiLevel::Full
    );
    crate::check_eq!(
        MsiExecOptions::parse(["-ppatch.msp", "/q"])?.ui_level,
        UiLevel::Full
    );
    Ok(())
}

/// Verifies uppercase UI switches, uppercase action switches, advertise scopes, and repair flags.
#[test]
fn test_parse_uppercase_and_repair() -> Result<()> {
    for (ui_flag, expected_ui) in [
        ("/QR", UiLevel::Reduced),
        ("/QN", UiLevel::None),
        ("/QB!", UiLevel::Basic { no_cancel: true }),
        ("/QB-!", UiLevel::Basic { no_cancel: true }),
        ("/QB", UiLevel::Basic { no_cancel: false }),
        ("/QF", UiLevel::Full),
        ("/Q", UiLevel::Full),
    ] {
        crate::check_eq!(
            MsiExecOptions::parse(["/I", "package.msi", ui_flag])?.ui_level,
            expected_ui
        );
    }

    crate::check_eq!(
        MsiExecOptions::parse(["/X", "package.msi"])?.action,
        ActionMode::Uninstall {
            package_path: "package.msi".to_string()
        }
    );
    crate::check_eq!(
        MsiExecOptions::parse(["/A", "package.msi"])?.action,
        ActionMode::Administrative {
            package_path: "package.msi".to_string()
        }
    );
    crate::check_eq!(
        MsiExecOptions::parse(["/P", "patch.msp"])?.action,
        ActionMode::ApplyPatch {
            patch_path: "patch.msp".to_string()
        }
    );

    for (j_flag, scope) in [
        ("/JU", AdvertiseScope::User),
        ("/j", AdvertiseScope::Machine),
        ("/jm", AdvertiseScope::Machine),
    ] {
        crate::check_eq!(
            MsiExecOptions::parse([j_flag, "adv.msi"])?.action,
            ActionMode::Advertise {
                scope,
                package_path: "adv.msi".to_string()
            }
        );
    }

    let all_flags = RepairFlags::parse("poedcaumsv")?;
    crate::check!(
        all_flags.reinstall_missing
            && all_flags.reinstall_older
            && all_flags.reinstall_equal_or_older
            && all_flags.reinstall_different
            && all_flags.reinstall_checksum
            && all_flags.reinstall_all
            && all_flags.rewrite_user_registry
            && all_flags.rewrite_machine_registry
            && all_flags.overwrite_shortcuts
            && all_flags.recache_source
    );

    crate::check_eq!(
        MsiExecOptions::parse(["/f", "app.msi"])?.action,
        ActionMode::Repair {
            flags: RepairFlags {
                reinstall_older: true,
                ..RepairFlags::default()
            },
            package_path: "app.msi".to_string()
        }
    );
    crate::check_eq!(
        MsiExecOptions::parse(["/FOMUS", "app.msi"])?.action,
        ActionMode::Repair {
            flags: RepairFlags::parse("omus")?,
            package_path: "app.msi".to_string()
        }
    );
    Ok(())
}

/// Verifies invalid command-line inputs and parsing error conditions.
#[test]
fn test_parse_errors() {
    assert!(MsiExecOptions::parse::<[&str; 0], &str>([]).is_err());
    for bad in [
        &["/i"][..],
        &["/x"],
        &["/a"],
        &["/p"],
        &["/j"],
        &["/ju"],
        &["/jm"],
        &["/f"],
        &["/fomus"],
        &["/l"],
        &["/lv"],
        &["/unknown"],
        &["/fz", "pkg.msi"],
        &["/jx", "pkg.msi"],
        &["/l?", "log.txt"],
        &["invalid_arg_without_equals"],
        &["PROPERTY=Val"],
    ] {
        assert!(MsiExecOptions::parse(bad).is_err(), "{bad:?}");
    }
}

/// Verifies conversion to and from Windows Installer exit codes and `RepairFlags` display.
#[test]
fn test_msi_exit_code_and_repair_flags_display() -> Result<()> {
    crate::check_eq!(MsiExitCode::Success.to_u32(), ERROR_SUCCESS);
    crate::check_eq!(MsiExitCode::UserExit.to_u32(), ERROR_INSTALL_USEREXIT);
    crate::check_eq!(MsiExitCode::InstallFailure.to_u32(), ERROR_INSTALL_FAILURE);
    crate::check_eq!(MsiExitCode::UnknownProduct.to_u32(), ERROR_UNKNOWN_PRODUCT);
    crate::check_eq!(
        MsiExitCode::SuccessRebootRequired.to_u32(),
        ERROR_SUCCESS_REBOOT_REQUIRED
    );
    crate::check_eq!(MsiExitCode::Other(9999).to_u32(), 9999);

    crate::check_eq!(MsiExitCode::from_u32(0), MsiExitCode::Success);
    crate::check_eq!(MsiExitCode::from_u32(1602), MsiExitCode::UserExit);
    crate::check_eq!(MsiExitCode::from_u32(1603), MsiExitCode::InstallFailure);
    crate::check_eq!(MsiExitCode::from_u32(1605), MsiExitCode::UnknownProduct);
    crate::check_eq!(
        MsiExitCode::from_u32(3010),
        MsiExitCode::SuccessRebootRequired
    );
    crate::check_eq!(MsiExitCode::from_u32(1234), MsiExitCode::Other(1234));

    let code_u32: u32 = MsiExitCode::InstallFailure.into();
    crate::check_eq!(code_u32, 1603);
    let from_code: MsiExitCode = 1602.into();
    crate::check_eq!(from_code, MsiExitCode::UserExit);

    crate::check_eq!(RepairFlags::parse("poedcaumsv")?.to_string(), "poedcaumsv");
    crate::check_eq!(RepairFlags::default().to_string(), "pecmsu");
    crate::check_eq!(
        RepairFlags {
            reinstall_missing: true,
            reinstall_older: true,
            ..RepairFlags::default()
        }
        .to_string(),
        "po"
    );
    Ok(())
}

/// Verifies parsing terminal user interface flags (`/tui`, `--tui`, `/console`, `--console`) and help/service aliases.
#[test]
fn test_tui_help_and_service_flag_parsing() -> Result<()> {
    for tui_flag in ["/tui", "--tui", "/console", "--console"] {
        crate::check!(MsiExecOptions::parse(["/i", "setup.msi", tui_flag])?.tui);
    }
    crate::check!(!MsiExecOptions::parse(["/i", "setup.msi", "/qn"])?.tui);

    for help_flag in ["/?", "/h", "/help", "--help"] {
        crate::check_eq!(MsiExecOptions::parse([help_flag])?.action, ActionMode::Help);
    }
    for svc_flag in ["/v", "/regserver", "/reg", "/unregserver", "/unreg"] {
        crate::check_eq!(
            MsiExecOptions::parse([svc_flag])?.action,
            ActionMode::Service
        );
    }
    Ok(())
}
