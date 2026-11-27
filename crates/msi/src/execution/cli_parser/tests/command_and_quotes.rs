//! Unit tests for `MsiexecCommand`, multi-target chaining, `/Embedding`, `/y`, `/z`, and Windows command-line quote helpers.

use super::super::{
    prepare_runonceex_command, split_windows_command_line, ActionMode, AdvertiseScope,
    MsiExecOptions, MsiExitCode, MsiexecCommand, MsiexecMode,
};
use crate::error::Result;
use std::collections::HashMap;
use std::fs;

/// Verifies `MsiexecCommand` server, help, `/Embedding`, and error branches.
#[test]
fn test_msiexec_command_server_help_and_embedding() -> Result<()> {
    crate::check!(MsiexecCommand::parse(Vec::<String>::new()).is_err());
    crate::check!(MsiexecCommand::parse(["PROP=VAL"]).is_err());
    crate::check!(MsiexecCommand::parse(["unexpected_arg"]).is_err());
    crate::check!(MsiexecCommand::parse(["/unknown_switch"]).is_err());
    crate::check!(MsiexecCommand::parse(["/tui"]).is_err());
    crate::check!(MsiexecCommand::parse(["--tui"]).is_err());

    for help_switch in ["/?", "/h", "/help", "--help"] {
        crate::check_eq!(
            MsiexecCommand::parse([help_switch])?.mode,
            MsiexecMode::Help
        );
    }
    crate::check_eq!(
        MsiExecOptions::parse(["/?"])?.execute()?,
        MsiExitCode::Success
    );

    crate::check_eq!(MsiexecCommand::parse(["/V"])?.mode, MsiexecMode::Service);
    crate::check_eq!(
        MsiexecCommand::parse(["/regserver"])?.mode,
        MsiexecMode::RegServer
    );
    crate::check_eq!(
        MsiexecCommand::parse(["/reg"])?.mode,
        MsiexecMode::RegServer
    );
    crate::check_eq!(
        MsiexecCommand::parse(["/unregserver"])?.mode,
        MsiexecMode::UnregServer
    );
    crate::check_eq!(
        MsiexecCommand::parse(["/unreg"])?.mode,
        MsiexecMode::UnregServer
    );
    crate::check_eq!(
        MsiExecOptions::parse(["/V"])?.execute()?,
        MsiExitCode::Success
    );

    crate::check!(MsiexecCommand::parse(["/Embedding"]).is_err());
    crate::check!(MsiexecCommand::parse(["/Embedding", ""]).is_err());
    crate::check!(MsiexecCommand::parse(["/Embedding", "not_a_guid!"]).is_err());
    crate::check!(MsiExecOptions::parse(["/Embedding"]).is_err());
    crate::check!(MsiExecOptions::parse(["/Embedding", ""]).is_err());
    crate::check!(MsiExecOptions::parse(["/Embedding", "not_a_guid!"]).is_err());

    let emb_cmd = MsiexecCommand::parse(["/Embedding", "{12345678-1234-1234-1234-1234567890AB}"])?;
    crate::check_eq!(emb_cmd.mode, MsiexecMode::Embedding);
    crate::check_eq!(
        emb_cmd.embedding_guid.as_deref(),
        Some("{12345678-1234-1234-1234-1234567890AB}")
    );

    let emb_opts = MsiExecOptions::parse(["/Embedding", "123456781234123412341234567890AB"])?;
    crate::check_eq!(emb_opts.execute()?, MsiExitCode::Success);

    let bad_embed_opts = MsiExecOptions {
        action: ActionMode::Embedding {
            guid: "invalid_guid!".to_string(),
        },
        ui_level: super::super::UiLevel::None,
        logging: None,
        properties: HashMap::new(),
        tui: false,
    };
    crate::check!(bad_embed_opts.execute().is_err());
    Ok(())
}

/// Verifies multi-target `/package`, `/uninstall`, `/update`, `/t`, `/g`, `/m`, and target promotion.
#[test]
fn test_msiexec_command_multi_targets_and_promotion() -> Result<()> {
    let quoted_prop = r#"PROP="Quoted ""Val""""#;
    let unquoted_short = r#"SHORT=""#;
    let multi_inst = MsiexecCommand::parse([
        "/package",
        "pkg1.msi;pkg2.msi;pkg3.msi",
        "/quiet",
        "/norestart",
        quoted_prop,
        unquoted_short,
    ])?;
    crate::check_eq!(multi_inst.mode, MsiexecMode::Install);
    crate::check_eq!(multi_inst.primary_target.as_deref(), Some("pkg1.msi"));
    crate::check_eq!(multi_inst.additional_targets, vec!["pkg2.msi", "pkg3.msi"]);
    crate::check_eq!(
        multi_inst.properties.get("PROP").map(String::as_str),
        Some(r#"Quoted "Val""#)
    );
    crate::check_eq!(
        multi_inst.properties.get("SHORT").map(String::as_str),
        Some("\"")
    );

    let patch_uninst1 =
        MsiexecCommand::parse(["/uninstall", "p1.msp;p2.msp", "/package", "prod.msi"])?;
    crate::check_eq!(patch_uninst1.mode, MsiexecMode::Uninstall);
    crate::check_eq!(patch_uninst1.primary_target.as_deref(), Some("p1.msp"));
    crate::check_eq!(patch_uninst1.additional_targets, vec!["p2.msp"]);
    crate::check_eq!(patch_uninst1.target_package.as_deref(), Some("prod.msi"));

    let patch_uninst2 = MsiexecCommand::parse([
        "/package",
        "prod.msi",
        "/uninstall",
        "p1.msp;p2.msp",
        "/passive",
        "/forcerestart",
    ])?;
    crate::check_eq!(patch_uninst2.mode, MsiexecMode::Uninstall);
    crate::check_eq!(patch_uninst2.primary_target.as_deref(), Some("p1.msp"));
    crate::check_eq!(patch_uninst2.target_package.as_deref(), Some("prod.msi"));

    let upd_cmd = MsiexecCommand::parse([
        "/i",
        "prod.msi",
        "/update",
        "p1.msp;;p2.msp",
        "/promptrestart",
        "/t",
        "t1.mst;;t2.mst",
        "/g",
        "1033",
        "/m",
        "status.mif",
        "/qb-!",
    ])?;
    crate::check_eq!(upd_cmd.mode, MsiexecMode::ApplyPatch);
    crate::check_eq!(upd_cmd.target_package.as_deref(), Some("prod.msi"));
    crate::check_eq!(upd_cmd.language_id, Some(1033));
    crate::check_eq!(upd_cmd.mif_file.as_deref(), Some("status.mif"));
    crate::check!(MsiexecCommand::parse(["/i", "prod.msi", "/g", "bad_lang"]).is_err());

    let opts_pkg_uninst = MsiExecOptions::parse(["/package", "a.msi", "/uninstall", "p.msp"])?;
    crate::check_eq!(
        opts_pkg_uninst
            .properties
            .get("PACKAGE")
            .map(String::as_str),
        Some("a.msi")
    );
    let opts_semi_uninst = MsiExecOptions::parse(["/package", ";", "/uninstall", "p.msp"])?;
    crate::check_eq!(
        opts_semi_uninst.action,
        ActionMode::Uninstall {
            package_path: "p.msp".to_string()
        }
    );
    let cmd_semi_uninst = MsiexecCommand::parse(["/package", ";", "/uninstall", "p.msp"])?;
    crate::check!(cmd_semi_uninst.target_package.is_none());

    let opts_rev_uninst = MsiExecOptions::parse(["/uninstall", "p.msp", "/package", "a.msi"])?;
    crate::check_eq!(
        opts_rev_uninst
            .properties
            .get("PACKAGE")
            .map(String::as_str),
        Some("a.msi")
    );
    let opts_pkg_upd = MsiExecOptions::parse(["/package", "a.msi", "/update", "p.msp"])?;
    crate::check_eq!(
        opts_pkg_upd.properties.get("PACKAGE").map(String::as_str),
        Some("a.msi")
    );
    let opts_semi_upd = MsiExecOptions::parse(["/package", ";", "/update", "p.msp"])?;
    crate::check_eq!(
        opts_semi_upd.action,
        ActionMode::ApplyPatch {
            patch_path: "p.msp".to_string()
        }
    );
    let cmd_semi_upd = MsiexecCommand::parse(["/package", ";", "/update", "p.msp"])?;
    crate::check!(cmd_semi_upd.target_package.is_none());
    Ok(())
}

/// Verifies `/a`, `/f`, `/j`, `/y`, `/z` modes in both `MsiexecCommand` and `MsiExecOptions`.
#[test]
fn test_msiexec_command_repair_advertise_and_dll_registration() -> Result<()> {
    crate::check_eq!(
        MsiexecCommand::parse(["/a", "admin.msi", "/qr"])?.mode,
        MsiexecMode::Administrative
    );
    crate::check_eq!(
        MsiexecCommand::parse(["/f", "rep.msi", "/qf"])?.mode,
        MsiexecMode::Repair
    );
    crate::check_eq!(
        MsiexecCommand::parse(["/fpoed", "rep.msi", "/qb"])?.mode,
        MsiexecMode::Repair
    );
    crate::check!(MsiexecCommand::parse(["/f"]).is_err());

    let ju = MsiexecCommand::parse(["/ju", "adv.msi", "/qn"])?;
    crate::check_eq!(
        (ju.mode, ju.advertise_scope),
        (MsiexecMode::Advertise, AdvertiseScope::User)
    );
    let jm = MsiexecCommand::parse(["/jm", "adv.msi", "/l*v", "out.log"])?;
    crate::check_eq!(
        (jm.mode, jm.advertise_scope),
        (MsiexecMode::Advertise, AdvertiseScope::Machine)
    );
    crate::check!(MsiexecCommand::parse(["/jz", "adv.msi"]).is_err());
    crate::check!(MsiexecCommand::parse(["/ju"]).is_err());
    crate::check!(MsiexecCommand::parse(["/i", "a.msi", "/l*v"]).is_err());

    crate::check_eq!(
        MsiexecCommand::parse(["/y", "mod.dll"])?.mode,
        MsiexecMode::RegisterModule
    );
    crate::check_eq!(
        MsiexecCommand::parse(["/z", "mod.dll"])?.mode,
        MsiexecMode::UnregisterModule
    );
    crate::check_eq!(
        MsiexecCommand::parse(["/x", "prod.msi", "/q"])?.mode,
        MsiexecMode::Uninstall
    );
    crate::check_eq!(
        MsiexecCommand::parse(["/p", "patch.msp"])?.mode,
        MsiexecMode::ApplyPatch
    );

    let temp_dir = std::env::temp_dir().join(format!("msi_cli_reg_test_{}", std::process::id()));
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }
    fs::create_dir_all(&temp_dir)?;
    let dll_path = temp_dir.join("test_mod.dll");
    fs::write(&dll_path, [b'M', b'Z', 0x90, 0x00, b'P', b'E'])?;
    let dll_str = dll_path.to_string_lossy().to_string();

    let reg_opts = MsiExecOptions::parse([
        "/y",
        &dll_str,
        "/quiet",
        "/passive",
        "/qb-!",
        "/norestart",
        "/forcerestart",
        "/promptrestart",
        "/t",
        "trans.mst",
        "/g",
        "1033",
        "/m",
        "mif",
    ])?;
    crate::check_eq!(reg_opts.execute()?, MsiExitCode::Success);
    crate::check_eq!(
        MsiExecOptions::parse(["/z", &dll_str])?.execute()?,
        MsiExitCode::Success
    );
    crate::check!(MsiExecOptions::parse(["/i", "a.msi", "/g", "invalid_lang"]).is_err());
    crate::check!(MsiExecOptions::parse(["/y", "/nonexistent/missing.dll"])?
        .execute()
        .is_err());
    crate::check!(MsiExecOptions::parse(["/z", "/nonexistent/missing.dll"])?
        .execute()
        .is_err());

    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}

/// Verifies `split_windows_command_line` and `prepare_runonceex_command` edge cases.
#[test]
fn test_windows_command_line_and_runonceex_helpers() {
    assert_eq!(split_windows_command_line("   ").len(), 0);
    assert_eq!(
        split_windows_command_line("  /i   a.msi  "),
        vec!["/i", "a.msi"]
    );
    let bs = char::from(92u8);
    let raw_cmd = format!(
        r#"/i "C:{bs}My Path{bs}app.msi" PROP1="Val With Spaces" PROP2="Escaped ""Quote""" {bs}"literal{bs}" {bs}{bs}"quoted{bs}{bs}" trailing{bs}{bs}"#
    );
    let split = split_windows_command_line(&raw_cmd);
    assert_eq!(split.first().cloned().unwrap_or_default(), "/i");
    assert_eq!(
        split.get(1).cloned().unwrap_or_default(),
        format!("C:{bs}My Path{bs}app.msi")
    );
    assert_eq!(
        split.get(2).cloned().unwrap_or_default(),
        "PROP1=Val With Spaces"
    );
    assert_eq!(
        split.get(3).cloned().unwrap_or_default(),
        r#"PROP2=Escaped "Quote""#
    );
    assert_eq!(split.get(4).cloned().unwrap_or_default(), r#""literal""#);
    assert_eq!(
        split.get(5).cloned().unwrap_or_default(),
        format!("{bs}quoted{bs}")
    );
    assert_eq!(
        split.get(6).cloned().unwrap_or_default(),
        format!("trailing{bs}{bs}")
    );

    let runonce = prepare_runonceex_command(&format!(r#"msiexec.exe "/i C:{bs}app.msi" /qn"#));
    assert_eq!(runonce, format!("msiexec.exe /i C:{bs}app.msi  /qn"));
    let runonce_unclosed = prepare_runonceex_command(&format!(r#"msiexec.exe "/i C:{bs}app.msi"#));
    assert_eq!(runonce_unclosed, format!("msiexec.exe /i C:{bs}app.msi"));
    let runonce_dash = prepare_runonceex_command(&format!(r#"msiexec.exe "-i C:{bs}app.msi""#));
    assert_eq!(runonce_dash, format!("msiexec.exe -i C:{bs}app.msi "));
    assert_eq!(prepare_runonceex_command("\""), "\"");
    assert_eq!(prepare_runonceex_command(r#""/x""#), r#""/x""#);
    assert_eq!(prepare_runonceex_command(r#""x""#), r#""x""#);

    let multi_patch = MsiexecCommand::parse([
        "/i",
        "base.msi",
        "/p",
        "p1.msp",
        "/p",
        "p2.msp",
        r#"PROP="unclosed"#,
    ]);
    assert!(multi_patch.is_ok());
    if let Ok(cmd) = multi_patch {
        assert_eq!(cmd.target_package.as_deref(), Some("base.msi"));
        assert_eq!(
            cmd.properties.get("PROP").map(String::as_str),
            Some("\"unclosed")
        );
    }
    assert!(MsiexecCommand::parse(["/Embedding", "{}"]).is_err());
}
