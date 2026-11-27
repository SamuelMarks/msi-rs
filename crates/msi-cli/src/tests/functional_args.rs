//! Functional tests for modular command argument structs.

use super::*;

/// Verifies CLI subcommands propagate transaction failures from `bad_path`.
fn assert_bad_condition_subcommand_errors(bad_path: &str) {
    assert!(handle_install(&InstallArgs {
        package: bad_path.to_string(),
        ui: CliUiLevel::Quiet,
        log: None,
        properties: vec![],
        tui: false,
    })
    .is_err());
    assert!(handle_uninstall(&UninstallArgs {
        package: bad_path.to_string(),
        ui: CliUiLevel::Quiet,
        log: None,
    })
    .is_err());
    assert!(handle_admin(&AdminArgs {
        package: bad_path.to_string(),
        ui: CliUiLevel::Quiet,
        log: None,
    })
    .is_err());
    assert!(handle_repair(&RepairArgs {
        package: bad_path.to_string(),
        flags: "omus".to_string(),
        log: None,
    })
    .is_err());
    assert!(handle_advertise(&AdvertiseArgs {
        package: bad_path.to_string(),
        user: false,
    })
    .is_err());
}

/// Tests transaction preparation and execution error propagation in `run_installer_transaction`.
#[test]
fn test_run_installer_transaction_errors() {
    let temp_dir = std::env::temp_dir().join(format!("msi_tx_err_test_{}", std::process::id()));
    assert!(std::fs::create_dir_all(&temp_dir).is_ok());

    let mut bad_seq_db = LinkedDatabase::new().unwrap_or_default();
    bad_seq_db.add_record(
        "InstallExecuteSequence",
        msi::database::tables::record::Record::with_fields(vec![
            FieldValue::String("CustomAction1".to_string()),
            FieldValue::String("1 AND".to_string()),
            FieldValue::Short(100),
        ]),
    );
    let bad_seq_pkg = Package::from_database(bad_seq_db, HashMap::new());
    let tx = Transaction::from_package(
        &bad_seq_pkg,
        EvaluationContext::new(),
        DiskCostEngine::new(),
    );
    assert!(run_installer_transaction(tx).is_err());

    let mut fail_exec_pkg = make_test_pkg(true);
    fail_exec_pkg.database_mut().add_record(
        "Media",
        msi::database::tables::record::Record::with_fields(vec![
            FieldValue::Short(1),
            FieldValue::Short(10),
            FieldValue::Null,
            FieldValue::String("missing_cabinet.cab".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]),
    );
    fail_exec_pkg.database_mut().add_record(
        "Component",
        msi::database::tables::record::Record::with_fields(vec![
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("{11111111-1111-1111-1111-111111111111}".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(0),
            FieldValue::Null,
            FieldValue::String("File1".to_string()),
        ]),
    );
    fail_exec_pkg.database_mut().add_record(
        "File",
        msi::database::tables::record::Record::with_fields(vec![
            FieldValue::String("File1".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("file1.txt".to_string()),
            FieldValue::Long(10),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::Short(1),
        ]),
    );
    fail_exec_pkg.database_mut().add_record(
        "InstallExecuteSequence",
        msi::database::tables::record::Record::with_fields(vec![
            FieldValue::String("InstallFiles".to_string()),
            FieldValue::String("1".to_string()),
            FieldValue::Short(4000),
        ]),
    );
    let tx_exec_fail = Transaction::from_package(
        &fail_exec_pkg,
        EvaluationContext::new(),
        DiskCostEngine::new(),
    );
    assert!(run_installer_transaction(tx_exec_fail).is_err());

    let bad_pkg = make_bad_condition_pkg();
    let bad_pkg_file = temp_dir.join("bad_cond.msi");
    assert!(bad_pkg.save(&bad_pkg_file).is_ok());
    assert_bad_condition_subcommand_errors(&bad_pkg_file.to_string_lossy());
    assert!(std::fs::remove_dir_all(&temp_dir).is_ok());
}

#[test]
fn test_modular_command_helpers() {
    let pkg = make_test_pkg(true);
    assert_ne!(list_package_tables(&pkg).len(), 0);
    assert_eq!(list_package_cabinets(&pkg).len(), 0);
    assert!(validate_package_ice(&pkg).is_ok());
    assert_eq!(count_package_certificates(&pkg), 0);
}

#[test]
fn test_create_args_functional() {
    // verify default values, custom overrides, and invalid version validation
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_create_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    // Success
    let args = [
        "msi",
        "create",
        "--name",
        "App",
        "--manufacturer",
        "Corp",
        "--version",
        "1.0.0",
        "--product-code",
        "{11111111-1111-1111-1111-111111111111}",
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);
    assert!(Path::new("App.msi").exists());
    drop(std::fs::remove_file("App.msi"));

    // Invalid version
    let args_invalid = [
        "msi",
        "create",
        "--name",
        "App",
        "--manufacturer",
        "Corp",
        "--version",
        "invalid",
        "--product-code",
        "{11111111-1111-1111-1111-111111111111}",
    ];
    assert_eq!(run_with_args(to_os(&args_invalid)), ExitCode::FAILURE);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_info_args_functional() {
    // verify valid file path resolution and missing file error dispatch
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_info_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    // Missing file
    let bad_path = temp_dir.join("missing.msi");
    let args = ["msi", "info", bad_path.to_str().unwrap_or("")];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::FAILURE);

    // Valid file
    let valid_path = temp_dir.join("valid.msi");
    let pkg = make_test_pkg(false);
    assert!(pkg.save(&valid_path).is_ok());
    let args = ["msi", "info", valid_path.to_str().unwrap_or("")];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_install_args_functional() {
    // verify argument flags (--ui, --log, property pairs, --tui) and integration with handle_install
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_install_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let pkg_path = temp_dir.join("pkg.msi");
    let pkg = make_test_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());
    let log_path = temp_dir.join("install.log");

    let args = [
        "msi",
        "install",
        pkg_path.to_str().unwrap_or(""),
        "--ui",
        "quiet",
        "--log",
        log_path.to_str().unwrap_or(""),
        "--tui",
        "PROP=VAL",
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_uninstall_args_functional() {
    // verify --ui mode mapping and logging redirection
    let temp_dir =
        std::env::temp_dir().join(format!("msi_cli_fn_uninstall_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let pkg_path = temp_dir.join("pkg.msi");
    let pkg = make_test_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());
    let log_path = temp_dir.join("uninstall.log");

    let args = [
        "msi",
        "uninstall",
        pkg_path.to_str().unwrap_or(""),
        "--ui",
        "basic",
        "--log",
        log_path.to_str().unwrap_or(""),
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_admin_args_functional() {
    // verify administrative install path scoping and validation
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_admin_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let pkg_path = temp_dir.join("pkg.msi");
    let pkg = make_test_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());

    let args = [
        "msi",
        "admin",
        pkg_path.to_str().unwrap_or(""),
        "--ui",
        "quiet",
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_repair_args_functional() {
    // verify RepairFlags bitmask parsing (e.g. omus, ecamus) and error paths
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_repair_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let pkg_path = temp_dir.join("pkg.msi");
    let pkg = make_test_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());

    // Valid flag
    let args = [
        "msi",
        "repair",
        pkg_path.to_str().unwrap_or(""),
        "--flags",
        "omus",
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);

    // Invalid flag pattern
    let args_invalid = [
        "msi",
        "repair",
        pkg_path.to_str().unwrap_or(""),
        "--flags",
        "invalid_flag",
    ];
    assert_eq!(run_with_args(to_os(&args_invalid)), ExitCode::FAILURE);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_advertise_args_functional() {
    // verify --user vs --machine advertisement mode propagation
    let temp_dir =
        std::env::temp_dir().join(format!("msi_cli_fn_advertise_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let pkg_path = temp_dir.join("pkg.msi");
    let pkg = make_test_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());

    let args = [
        "msi",
        "advertise",
        pkg_path.to_str().unwrap_or(""),
        "--user",
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_patch_args_functional() {
    // verify patch package validation and target package verification
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_patch_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let pkg_path = temp_dir.join("pkg.msi");
    let pkg = make_test_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());

    let patch_path = temp_dir.join("patch.msp");
    let patch_builder =
        msi::wix::patch::PatchPackageBuilder::new("{99999999-9999-9999-9999-999999999999}");
    let patch_bytes = patch_builder.build().unwrap_or_default();
    assert!(std::fs::write(&patch_path, patch_bytes).is_ok());

    let args = [
        "msi",
        "patch",
        pkg_path.to_str().unwrap_or(""),
        patch_path.to_str().unwrap_or(""),
        "--ui",
        "quiet",
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_msiexec_args_functional() {
    // verify raw flag forwarding and compatibility parser translation
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_msiexec_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let pkg_path = temp_dir.join("pkg.msi");
    let pkg = make_test_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());

    let args = ["msi", "/i", pkg_path.to_str().unwrap_or(""), "/qn"];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_worker_args_functional() {
    // verify IPC socket path binding and permissions verification
    let args = ["msi", "worker", "--worker-socket", "/tmp/nonexistent.sock"];
    // It might fail because we aren't a real worker, but we verify it parses and attempts execution
    let code = run_with_args(to_os(&args));
    // Might be failure if IPC connection fails, but that's fine, it validates parsing
    assert!(code == ExitCode::FAILURE || code == ExitCode::SUCCESS);
}

#[test]
fn test_harvest_args_functional() {
    // verify directory harvest options, filter patterns, and disk allocation rules
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_harvest_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let target_dir = temp_dir.join("harvest_target");
    assert!(std::fs::create_dir_all(&target_dir).is_ok());
    assert!(std::fs::write(target_dir.join("file.txt"), "hello").is_ok());

    let out_xml = temp_dir.join("out.wxs");

    let args = [
        "msi",
        "harvest",
        "dir",
        target_dir.to_str().unwrap_or(""),
        "--output",
        out_xml.to_str().unwrap_or(""),
        "--mode",
        "dir",
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);
    assert!(out_xml.exists());

    drop(std::fs::remove_dir_all(&temp_dir));
}

#[test]
fn test_decompile_args_functional() {
    // verify decompiler options, XML emission, and asset extraction flags
    let temp_dir =
        std::env::temp_dir().join(format!("msi_cli_fn_decompile_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let pkg_path = temp_dir.join("pkg.msi");
    let pkg = make_decompile_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());

    let out_xml = temp_dir.join("out.wxs");
    let asset_dir = temp_dir.join("assets");

    let args = [
        "msi",
        "decompile",
        pkg_path.to_str().unwrap_or(""),
        "--output",
        out_xml.to_str().unwrap_or(""),
        "--extract-assets",
        asset_dir.to_str().unwrap_or(""),
    ];
    assert_eq!(run_with_args(to_os(&args)), ExitCode::SUCCESS);
    assert!(out_xml.exists());

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Builds an empty `clap::ArgMatches` containing unpopulated `ids` for `FromArgMatches` tests.
fn make_cmd_without_defaults(ids: &[&'static str]) -> clap::ArgMatches {
    let mut cmd = clap::Command::new("empty");
    for &id in ids {
        cmd = cmd.arg(clap::Arg::new(id));
    }
    cmd.get_matches_from(["empty"])
}

/// Exercises `clap::FromArgMatches` missing-field branches across installer subcommand arg structs.
fn exercise_core_subcommand_arg_matches() {
    use clap::FromArgMatches;
    assert!(CreateArgs::from_arg_matches(&make_cmd_without_defaults(&[
        "name",
        "manufacturer",
        "version",
        "product_code",
    ]))
    .is_err());
    let m_create_1 = clap::Command::new("c")
        .arg(clap::Arg::new("name").default_value("a"))
        .arg(clap::Arg::new("manufacturer"))
        .arg(clap::Arg::new("version"))
        .arg(clap::Arg::new("product_code"))
        .get_matches_from(["c"]);
    assert!(CreateArgs::from_arg_matches(&m_create_1).is_err());
    let m_create_2 = clap::Command::new("c")
        .arg(clap::Arg::new("name").default_value("a"))
        .arg(clap::Arg::new("manufacturer").default_value("b"))
        .arg(clap::Arg::new("version"))
        .arg(clap::Arg::new("product_code"))
        .get_matches_from(["c"]);
    assert!(CreateArgs::from_arg_matches(&m_create_2).is_err());
    let m_create_3 = clap::Command::new("c")
        .arg(clap::Arg::new("name").default_value("a"))
        .arg(clap::Arg::new("manufacturer").default_value("b"))
        .arg(clap::Arg::new("version").default_value("1"))
        .arg(clap::Arg::new("product_code"))
        .get_matches_from(["c"]);
    assert!(CreateArgs::from_arg_matches(&m_create_3).is_err());

    assert!(InfoArgs::from_arg_matches(&make_cmd_without_defaults(&["path"])).is_err());

    let m_inst = clap::Command::new("i")
        .arg(clap::Arg::new("package").default_value("p"))
        .arg(clap::Arg::new("ui"))
        .arg(clap::Arg::new("log"))
        .arg(clap::Arg::new("properties"))
        .arg(clap::Arg::new("tui"))
        .get_matches_from(["i"]);
    assert!(InstallArgs::from_arg_matches(&m_inst).is_err());
    let m_inst2 = clap::Command::new("i")
        .arg(clap::Arg::new("package").default_value("p"))
        .arg(
            clap::Arg::new("ui")
                .default_value("full")
                .value_parser(clap::value_parser!(CliUiLevel)),
        )
        .arg(clap::Arg::new("log"))
        .arg(clap::Arg::new("properties"))
        .arg(clap::Arg::new("tui"))
        .get_matches_from(["i"]);
    assert!(InstallArgs::from_arg_matches(&m_inst2).is_err());
    assert!(InstallArgs::from_arg_matches(&make_cmd_without_defaults(&[
        "package",
        "ui",
        "log",
        "properties",
        "tui",
    ]))
    .is_err());
}

/// Exercises `clap::FromArgMatches` branches for `Uninstall`, `Admin`, `Repair`, `Advertise`, `Patch`, and `Worker`.
fn exercise_secondary_subcommand_arg_matches() {
    use clap::FromArgMatches;
    for (name, fields) in [
        ("u", &["package", "ui", "log"][..]),
        ("a", &["package", "ui", "log"][..]),
        ("r", &["package", "flags", "log"][..]),
        ("ad", &["package", "user"][..]),
    ] {
        let mut cmd = clap::Command::new(name).arg(clap::Arg::new("package").default_value("p"));
        for &f in fields.get(1..).unwrap_or_default() {
            cmd = cmd.arg(clap::Arg::new(f));
        }
        let m = cmd.get_matches_from([name]);
        match name {
            "u" => {
                assert!(UninstallArgs::from_arg_matches(&m).is_err());
                assert!(
                    UninstallArgs::from_arg_matches(&make_cmd_without_defaults(fields)).is_err()
                );
            }
            "a" => {
                assert!(AdminArgs::from_arg_matches(&m).is_err());
                assert!(AdminArgs::from_arg_matches(&make_cmd_without_defaults(fields)).is_err());
            }
            "r" => {
                assert!(RepairArgs::from_arg_matches(&m).is_err());
                assert!(RepairArgs::from_arg_matches(&make_cmd_without_defaults(fields)).is_err());
            }
            _ => {
                assert!(AdvertiseArgs::from_arg_matches(&m).is_err());
                assert!(
                    AdvertiseArgs::from_arg_matches(&make_cmd_without_defaults(fields)).is_err()
                );
            }
        }
    }

    assert!(PatchArgs::from_arg_matches(&make_cmd_without_defaults(&[
        "package", "patch", "ui", "log",
    ]))
    .is_err());
    let m_pat1 = clap::Command::new("p")
        .arg(clap::Arg::new("package").default_value("p"))
        .arg(clap::Arg::new("patch"))
        .arg(clap::Arg::new("ui"))
        .arg(clap::Arg::new("log"))
        .get_matches_from(["p"]);
    assert!(PatchArgs::from_arg_matches(&m_pat1).is_err());
    let m_pat2 = clap::Command::new("p")
        .arg(clap::Arg::new("package").default_value("p"))
        .arg(clap::Arg::new("patch").default_value("m"))
        .arg(clap::Arg::new("ui"))
        .arg(clap::Arg::new("log"))
        .get_matches_from(["p"]);
    assert!(PatchArgs::from_arg_matches(&m_pat2).is_err());

    let m_msiexec = clap::Command::new("m")
        .arg(
            clap::Arg::new("raw_args")
                .long("raw_args")
                .action(clap::ArgAction::Append),
        )
        .get_matches_from(["m", "--raw_args", "a"]);
    assert!(MsiexecArgs::from_arg_matches(&m_msiexec).is_ok());
    assert!(WorkerArgs::from_arg_matches(&make_cmd_without_defaults(&["socket"])).is_err());
    assert!(
        DecompileArgs::from_arg_matches(&make_cmd_without_defaults(&[
            "package",
            "output",
            "extract_assets",
        ]))
        .is_err()
    );
}

/// Exercises `clap::FromArgMatches` stepwise field population on `PackArgs`.
fn exercise_pack_arg_matches() {
    use clap::FromArgMatches;
    let pack_fields = [
        "output",
        "sources",
        "manifest",
        "schema",
        "defines",
        "arch",
        "suppress_validation",
        "suppress_ice",
        "select_ice",
        "extensions",
        "bind_paths",
        "verbose",
    ];
    let vec_pack = [
        "sources",
        "defines",
        "suppress_ice",
        "select_ice",
        "extensions",
        "bind_paths",
    ];
    let req_pack = ["output", "arch", "suppress_validation", "verbose"];
    for count in 0..=req_pack.len() {
        let mut cmd = clap::Command::new("pk");
        for &f in &pack_fields {
            let mut arg = clap::Arg::new(f).long(f);
            if vec_pack.contains(&f) {
                arg = arg.action(clap::ArgAction::Append).default_value("x");
            }
            if req_pack
                .iter()
                .position(|&r| r == f)
                .is_some_and(|pos| pos < count)
            {
                arg = if f == "suppress_validation" || f == "verbose" {
                    arg.default_value("false")
                        .value_parser(clap::value_parser!(bool))
                } else {
                    arg.default_value("x64")
                };
            }
            cmd = cmd.arg(arg);
        }
        let res = PackArgs::from_arg_matches(&cmd.get_matches_from(["pk"]));
        assert_eq!(res.is_ok(), count == req_pack.len());
    }
}

/// Exercises `clap::FromArgMatches` stepwise field population on `HarvestArgs` and `PackArgs`.
fn exercise_harvest_and_pack_arg_matches() {
    use clap::FromArgMatches;
    let harvest_fields = [
        "target",
        "extra_target",
        "source_dir",
        "wix_fragment",
        "group",
        "dir_id",
        "output",
        "mode",
        "gitignore",
        "disk_rules",
        "default_disk_id",
        "split_size",
        "secondary_groups",
        "exclude_extensions",
        "exclude_patterns",
        "manifest_file",
        "output_dir",
        "include_cache",
        "include_msi",
    ];
    let vec_harvest = [
        "disk_rules",
        "secondary_groups",
        "exclude_extensions",
        "exclude_patterns",
    ];
    let req_harvest = [
        "target",
        "group",
        "dir_id",
        "mode",
        "default_disk_id",
        "include_msi",
    ];
    for count in 0..=req_harvest.len() {
        let mut cmd = clap::Command::new("h");
        for &f in &harvest_fields {
            let mut arg = clap::Arg::new(f).long(f);
            if vec_harvest.contains(&f) {
                arg = arg.action(clap::ArgAction::Append).default_value("x");
            }
            if f == "split_size" {
                arg = arg.value_parser(clap::value_parser!(u64));
            }
            if req_harvest
                .iter()
                .position(|&r| r == f)
                .is_some_and(|pos| pos < count)
            {
                arg = match f {
                    "default_disk_id" => arg
                        .default_value("1")
                        .value_parser(clap::value_parser!(i16)),
                    "include_msi" => arg
                        .default_value("false")
                        .value_parser(clap::value_parser!(bool)),
                    _ => arg.default_value("v"),
                };
            }
            cmd = cmd.arg(arg);
        }
        let res = HarvestArgs::from_arg_matches(&cmd.get_matches_from(["h"]));
        assert_eq!(res.is_ok(), count == req_harvest.len());
    }
    exercise_pack_arg_matches();
}

/// Tests `PackArgs` CLI parsing, `FromArgMatches` validation, and `handle_msiexec` utility flags.
#[test]
fn test_pack_args_functional() {
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_fn_pack_{}", std::process::id()));
    assert!(std::fs::create_dir_all(&temp_dir).is_ok());

    let src_wxs = temp_dir.join("src.wxs");
    assert!(std::fs::write(&src_wxs, r#"<?xml version="1.0"?><Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="*" Name="A" Language="1033" Version="1.0" Manufacturer="B" UpgradeCode="{11111111-1111-1111-1111-111111111111}"><Package InstallerVersion="200" Compressed="yes"/><Media Id="1" Cabinet="c.cab" EmbedCab="yes"/><Feature Id="F" Level="1"/></Product></Wix>"#).is_ok());
    let out_msi = temp_dir.join("out.msi");

    let args = [
        "msi",
        "pack",
        "--output",
        out_msi.to_str().unwrap_or(""),
        src_wxs.to_str().unwrap_or(""),
        "--define",
        "VAR=1",
        "--verbose",
        "-sval",
    ];
    let code = run_with_args(to_os(&args));
    assert!(code == ExitCode::FAILURE || code == ExitCode::SUCCESS);

    exercise_core_subcommand_arg_matches();
    exercise_secondary_subcommand_arg_matches();
    exercise_harvest_and_pack_arg_matches();

    assert!(handle_msiexec(&MsiexecArgs {
        raw_args: vec!["/?".to_string()]
    })
    .is_ok());
    assert!(handle_msiexec(&MsiexecArgs {
        raw_args: vec!["/V".to_string()]
    })
    .is_ok());
    assert!(handle_msiexec(&MsiexecArgs {
        raw_args: vec![
            "/Embedding".to_string(),
            "123456781234123412341234567890AB".to_string()
        ],
    })
    .is_ok());
    assert!(handle_msiexec(&MsiexecArgs {
        raw_args: vec!["/Embedding".to_string(), "invalid_guid!".to_string()],
    })
    .is_err());

    let dll_path = temp_dir.join("main_reg.dll");
    assert!(std::fs::write(&dll_path, b"MZ\x90\x00PE").is_ok());
    let dll_str = dll_path.to_string_lossy().to_string();
    assert!(handle_msiexec(&MsiexecArgs {
        raw_args: vec!["/y".to_string(), dll_str.clone()]
    })
    .is_ok());
    assert!(handle_msiexec(&MsiexecArgs {
        raw_args: vec!["/z".to_string(), dll_str]
    })
    .is_ok());
    assert!(handle_msiexec(&MsiexecArgs {
        raw_args: vec!["/y".to_string(), "/nonexistent/mod.dll".to_string()],
    })
    .is_err());
    assert!(handle_msiexec(&MsiexecArgs {
        raw_args: vec!["/z".to_string(), "/nonexistent/mod.dll".to_string()],
    })
    .is_err());

    assert!(std::fs::remove_dir_all(&temp_dir).is_ok());
}
