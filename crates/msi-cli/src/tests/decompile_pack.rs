//! Tests for `decompile`, `pack`, companion discovery, and transaction errors.

use super::*;

/// Tests harvest CLI subcommand across directory, registry, stdout, and error branches.
#[test]
fn test_cli_harvest() {
    let temp_dir =
        std::env::temp_dir().join(format!("msi_cli_harvest_test_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));
    let src_dir = temp_dir.join("source_files");
    assert!(std::fs::create_dir_all(&src_dir).is_ok());
    assert!(std::fs::write(src_dir.join("test.txt"), b"sample").is_ok());

    let harvest_out = temp_dir.join("harvested.wxs");

    // 1. Harvest directory to file with disk rules and gitignore
    let gitignore_file = temp_dir.join(".gitignore");
    assert!(std::fs::write(
        &gitignore_file,
        b"*.tmp
"
    )
    .is_ok());
    assert!(std::fs::write(src_dir.join("test.log"), b"log").is_ok());
    assert!(std::fs::write(src_dir.join("test.bak"), b"bak").is_ok());

    let manifest_out = temp_dir.join("manifest.txt");
    let stage_out = temp_dir.join("staged");

    let harvest_res = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: src_dir.to_string_lossy().to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: None,
            group: "MyHarvestGroup".to_string(),
            dir_id: "INSTALLFOLDER".to_string(),
            output: Some(harvest_out.to_string_lossy().to_string()),
            mode: "dir".to_string(),
            gitignore: Some(gitignore_file.to_string_lossy().to_string()),
            disk_rules: vec![
                "test.txt=2".to_string(),
                "bad_num=not_a_number".to_string(),
                "no_equal_sign".to_string(),
            ],
            default_disk_id: 1,
            split_size: Some(1024 * 1024),
            secondary_groups: vec!["*.txt=SecGroup".to_string(), "no_equal_sign".to_string()],
            exclude_extensions: vec!["bak".to_string(), "log".to_string()],
            exclude_patterns: vec!["ignored/*".to_string(), "*.tmp".to_string()],
            manifest_file: Some(manifest_out.to_string_lossy().to_string()),
            output_dir: Some(stage_out.to_string_lossy().to_string()),
            include_cache: Some(src_dir.to_string_lossy().to_string()),
            include_msi: false,
        })),
    });
    assert!(harvest_res.is_ok());
    assert!(harvest_out.exists());
    assert!(manifest_out.exists());
    assert!(stage_out.join("test.txt").exists());
    let harvested_xml = std::fs::read_to_string(&harvest_out).unwrap_or_default();
    assert!(harvested_xml.contains("MyHarvestGroup"));
    assert!(harvested_xml.contains("test.txt"));
    assert!(harvested_xml.contains("DiskId=\"2\""));
    assert!(harvested_xml.contains("SecGroup"));
    assert!(!harvested_xml.contains("test.log"));
    assert!(!harvested_xml.contains("test.bak"));

    // 2. Harvest directory to stdout using positional "dir <PATH>" syntax
    let harvest_stdout = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: "dir".to_string(),
            extra_target: Some(src_dir.to_string_lossy().to_string()),
            source_dir: None,
            wix_fragment: None,
            group: "StdoutHarvestGroup".to_string(),
            dir_id: "INSTALLFOLDER".to_string(),
            output: None,
            mode: "dir".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(harvest_stdout.is_ok());
    let harvest_arch_args = HarvestArgs {
        target: src_dir.to_string_lossy().to_string(),
        extra_target: None,
        source_dir: None,
        wix_fragment: None,
        group: "ArchHarvestGroup".to_string(),
        dir_id: "INSTALLFOLDER".to_string(),
        output: None,
        mode: "dir".to_string(),
        gitignore: None,
        disk_rules: vec![],
        default_disk_id: 1,
        split_size: None,
        secondary_groups: vec![],
        exclude_extensions: vec![],
        exclude_patterns: vec![],
        manifest_file: None,
        output_dir: None,
        include_cache: None,
        include_msi: false,
    };
    let harvest_arm64 = handle_harvest_with_arch(&harvest_arch_args, Some("arm64"), Some(true));
    assert!(harvest_arm64.is_ok());
    assert!(handle_harvest_with_arch(&harvest_arch_args, Some("bad_arch"), None).is_err());

    // 2b. Test drop-in harvest_payload.sh flag compatibility (--source-dir and --wix-fragment)
    let dropin_fragment = temp_dir.join("dropin_payload.wxs");
    let dropin_res = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: String::new(),
            extra_target: None,
            source_dir: Some(src_dir.to_string_lossy().to_string()),
            wix_fragment: Some(dropin_fragment.to_string_lossy().to_string()),
            group: "LibscriptHarvestedComponents".to_string(),
            dir_id: "LIBSCRIPT_FOLDER".to_string(),
            output: None,
            mode: "dir".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(dropin_res.is_ok());
    assert!(dropin_fragment.exists());
    let dropin_xml = std::fs::read_to_string(&dropin_fragment).unwrap_or_default();
    assert!(dropin_xml.contains("LibscriptHarvestedComponents"));
    assert!(dropin_xml.contains("LIBSCRIPT_FOLDER"));

    // 2c. Test --include-msi flag
    assert!(std::fs::write(src_dir.join("embedded.msi"), b"MSI_DATA").is_ok());
    let msi_harvest_fragment = temp_dir.join("msi_included_payload.wxs");
    let msi_included_res = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: src_dir.to_string_lossy().to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: Some(msi_harvest_fragment.to_string_lossy().to_string()),
            group: "MsiGroup".to_string(),
            dir_id: "INSTALLFOLDER".to_string(),
            output: None,
            mode: "dir".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: true,
        })),
    });
    assert!(msi_included_res.is_ok());
    let msi_xml = std::fs::read_to_string(&msi_harvest_fragment).unwrap_or_default();
    assert!(msi_xml.contains("embedded.msi"));

    // 3. Harvest registry file to stdout and to file
    let reg_file = temp_dir.join("sample.reg");
    assert!(std::fs::write(
        &reg_file,
        b"Windows Registry Editor Version 5.00\r
\r
[HKEY_LOCAL_MACHINE\\Software\\Acme]\r
\"Test\"=\"Val\"\r
",
    )
    .is_ok());
    let reg_harvest_res = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: reg_file.to_string_lossy().to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: None,
            group: "MyRegGroup".to_string(),
            dir_id: "INSTALLFOLDER".to_string(),
            output: None,
            mode: "reg".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(reg_harvest_res.is_ok());

    let reg_file_out = temp_dir.join("sample_reg.wxs");
    let reg_harvest_out_res = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: reg_file.to_string_lossy().to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: None,
            group: "MyRegGroup".to_string(),
            dir_id: "INSTALLFOLDER".to_string(),
            output: Some(reg_file_out.to_string_lossy().to_string()),
            mode: "reg".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(reg_harvest_out_res.is_ok());
    assert!(reg_file_out.exists());

    // File blocker ensuring nested path writes fail reliably across all platforms
    let blocker_file = temp_dir.join("blocker_file_harvest");
    assert!(std::fs::write(&blocker_file, b"blocker").is_ok());
    let bad_out_path = blocker_file.join("impossible_sub").join("bad_reg.wxs");

    // Registry harvest writing to unwritable destination
    let reg_bad_out_res = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: reg_file.to_string_lossy().to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: None,
            group: "MyRegGroup".to_string(),
            dir_id: "INSTALLFOLDER".to_string(),
            output: Some(bad_out_path.to_string_lossy().to_string()),
            mode: "reg".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(reg_bad_out_res.is_err());

    // 4. Errors
    let bad_harvest = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: "/nonexistent/path/missing.reg".to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: None,
            group: "G".to_string(),
            dir_id: "D".to_string(),
            output: None,
            mode: "reg".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(bad_harvest.is_err());

    let bad_dir_harvest_path = blocker_file.join("impossible_sub").join("out.wxs");

    let bad_harvest_out = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: src_dir.to_string_lossy().to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: None,
            group: "G".to_string(),
            dir_id: "D".to_string(),
            output: Some(bad_dir_harvest_path.to_string_lossy().to_string()),
            mode: "dir".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(bad_harvest_out.is_err());

    let bad_gitignore = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: src_dir.to_string_lossy().to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: None,
            group: "G".to_string(),
            dir_id: "D".to_string(),
            output: None,
            mode: "dir".to_string(),
            gitignore: Some("/nonexistent/missing.gitignore".to_string()),
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(bad_gitignore.is_err());

    let empty_reg_file = temp_dir.join("empty.reg");
    assert!(std::fs::write(&empty_reg_file, b"   ").is_ok());
    let empty_reg_err = run(&Cli {
        command: Commands::Harvest(Box::new(HarvestArgs {
            target: empty_reg_file.to_string_lossy().to_string(),
            extra_target: None,
            source_dir: None,
            wix_fragment: None,
            group: "G".to_string(),
            dir_id: "D".to_string(),
            output: None,
            mode: "reg".to_string(),
            gitignore: None,
            disk_rules: vec![],
            default_disk_id: 1,
            split_size: None,
            secondary_groups: vec![],
            exclude_extensions: vec![],
            exclude_patterns: vec![],
            manifest_file: None,
            output_dir: None,
            include_cache: None,
            include_msi: false,
        })),
    });
    assert!(empty_reg_err.is_err());

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Tests decompile CLI subcommand across file output, asset extraction, stdout, and error branches.
#[test]
fn test_cli_decompile() {
    let _fallback = make_decompile_pkg(false);
    let temp_dir =
        std::env::temp_dir().join(format!("msi_cli_decompile_test_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));
    let pkg_path = temp_dir.join("test_decompile.msi");

    let pkg = make_decompile_pkg(true);
    assert!(pkg.save(&pkg_path).is_ok());

    // 1. Decompile to file
    let decompile_out = temp_dir.join("decompiled.wxs");
    let decompile_res = run(&Cli {
        command: Commands::Decompile(DecompileArgs {
            package: pkg_path.to_string_lossy().to_string(),
            output: Some(decompile_out.to_string_lossy().to_string()),
            extract_assets: None,
        }),
    });
    assert!(decompile_res.is_ok());
    assert!(decompile_out.exists());
    let decompiled_xml = std::fs::read_to_string(&decompile_out).unwrap_or_default();
    assert!(decompiled_xml.contains("DecompileTarget"));

    // 2. Decompile with asset extraction and stdout output
    let assets_dir = temp_dir.join("extracted_assets");
    let decompile_assets_res = run(&Cli {
        command: Commands::Decompile(DecompileArgs {
            package: pkg_path.to_string_lossy().to_string(),
            output: None,
            extract_assets: Some(assets_dir.to_string_lossy().to_string()),
        }),
    });
    assert!(decompile_assets_res.is_ok());

    // 3. Errors
    let decompile_blocker = temp_dir.join("blocker_file_decompile");
    assert!(std::fs::write(&decompile_blocker, b"blocker").is_ok());
    let bad_decompile_path = decompile_blocker.join("impossible_sub").join("out.wxs");

    let bad_decompile_out = run(&Cli {
        command: Commands::Decompile(DecompileArgs {
            package: pkg_path.to_string_lossy().to_string(),
            output: Some(bad_decompile_path.to_string_lossy().to_string()),
            extract_assets: None,
        }),
    });
    assert!(bad_decompile_out.is_err());

    let bad_decompile = run(&Cli {
        command: Commands::Decompile(DecompileArgs {
            package: "/nonexistent/missing.msi".to_string(),
            output: None,
            extract_assets: None,
        }),
    });
    assert!(bad_decompile.is_err());

    // 3b. Decompile error when Property table has no properties
    let cfb_no_props = msi::cfb::writer::CfbWriter::new(msi::cfb::header::CfbVersion::V3);
    let empty_pkg_path = temp_dir.join("empty_prop.msi");
    assert!(std::fs::write(&empty_pkg_path, cfb_no_props.build()).is_ok());
    let err_no_props = handle_decompile(&DecompileArgs {
        package: empty_pkg_path.to_string_lossy().to_string(),
        output: None,
        extract_assets: None,
    });
    assert!(err_no_props.is_err());

    // 3c. Write output error when destination is an existing directory
    let err_blocked_write = handle_decompile(&DecompileArgs {
        package: pkg_path.to_string_lossy().to_string(),
        output: Some(temp_dir.to_string_lossy().to_string()),
        extract_assets: None,
    });
    assert!(err_blocked_write.is_err());

    // 3d. Asset extraction error when destination directory cannot be created
    let err_blocked_assets = handle_decompile(&DecompileArgs {
        package: pkg_path.to_string_lossy().to_string(),
        output: None,
        extract_assets: Some(format!("{}/nested_blocked", pkg_path.display())),
    });
    assert!(err_blocked_assets.is_err());

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Exercises `msi pack` with JSON manifest and schema synthesis inputs.
fn run_cli_pack_manifest_synthesis(temp_dir: &Path, manifest_file: &Path) {
    assert!(std::fs::write(
        manifest_file,
        br#"{
            "name": "nginx",
            "title": "Nginx Web Server",
            "version": "1.25.3",
            "upgrade_code": "{99999999-9999-9999-9999-999999999999}"
        }"#,
    )
    .is_ok());
    let schema_file = temp_dir.join("vars.schema.json");
    assert!(std::fs::write(
        &schema_file,
        br#"{
            "properties": {
                "http_port": { "title": "HTTP Port", "type": "integer", "default": 80 },
                "ssl_key": { "title": "SSL Secret Key", "type": "string", "default": "SuperSecretKey" }
            }
        }"#,
    )
    .is_ok());
    let out_msi_synth = temp_dir.join("nginx.msi");
    assert!(run(&Cli {
        command: Commands::Pack(PackArgs {
            output: out_msi_synth.to_string_lossy().to_string(),
            sources: vec![],
            manifest: Some(manifest_file.to_string_lossy().to_string()),
            schema: Some(schema_file.to_string_lossy().to_string()),
            defines: vec![],
            arch: "x64".to_string(),
            suppress_validation: true,
            suppress_ice: vec![],
            select_ice: vec![],
            extensions: vec![],
            bind_paths: vec![],
            verbose: false,
        }),
    })
    .is_ok());
    assert!(out_msi_synth.exists());

    let frag_wxs = temp_dir.join("payload_fragment.wxs");
    assert!(std::fs::write(
        &frag_wxs,
        br#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Fragment>
<ComponentGroup Id="HarvestedPayloadComponents">
  <Component Id="FragmentComponent" Directory="INSTALLFOLDER" Guid="{44444444-5555-6666-7777-888888888888}">
    <CreateFolder />
  </Component>
</ComponentGroup>
  </Fragment>
</Wix>"#,
    )
    .is_ok());
    let out_msi_synth_src = temp_dir.join("nginx_src.msi");
    assert!(run(&Cli {
        command: Commands::Pack(PackArgs {
            output: out_msi_synth_src.to_string_lossy().to_string(),
            sources: vec![frag_wxs.to_string_lossy().to_string()],
            manifest: Some(manifest_file.to_string_lossy().to_string()),
            schema: None,
            defines: vec![],
            arch: "x64".to_string(),
            suppress_validation: true,
            suppress_ice: vec![],
            select_ice: vec![],
            extensions: vec![],
            bind_paths: vec![],
            verbose: false,
        }),
    })
    .is_ok());
    assert!(out_msi_synth_src.exists());
}

/// Constructs default `PackArgs` targeting `output` for negative test mutations.
fn base_pack_args(output: &str) -> PackArgs {
    PackArgs {
        output: output.to_string(),
        sources: vec![],
        manifest: None,
        schema: None,
        defines: vec![],
        arch: "x64".to_string(),
        suppress_validation: false,
        suppress_ice: vec![],
        select_ice: vec![],
        extensions: vec![],
        bind_paths: vec![],
        verbose: false,
    }
}

/// Exercises all negative validation and compiler error branches in `handle_pack`.
fn run_cli_pack_error_cases(
    temp_dir: &Path,
    out_msi: &Path,
    src1_path: &Path,
    manifest_file: &Path,
) {
    let out_str = out_msi.to_string_lossy().to_string();
    let src1_str = src1_path.to_string_lossy().to_string();

    let mut missing_manifest = base_pack_args(&out_str);
    missing_manifest.manifest = Some("/nonexistent/missing_manifest.json".to_string());
    assert!(handle_pack(&missing_manifest).is_err());

    let mut missing_schema = base_pack_args(&out_str);
    missing_schema.manifest = Some(manifest_file.to_string_lossy().to_string());
    missing_schema.schema = Some("/nonexistent/missing_schema.json".to_string());
    assert!(handle_pack(&missing_schema).is_err());

    assert!(handle_pack(&base_pack_args(&out_str)).is_err());

    let mut empty_out = base_pack_args("   ");
    empty_out.sources = vec![src1_str.clone()];
    assert!(handle_pack(&empty_out).is_err());

    let mut missing_src = base_pack_args(&out_str);
    missing_src.sources = vec!["/nonexistent/missing.wxs".to_string()];
    assert!(handle_pack(&missing_src).is_err());

    let mut bad_ext = base_pack_args(&out_str);
    bad_ext.sources = vec![src1_str];
    bad_ext.arch = String::new();
    bad_ext.extensions = vec!["--missing-value".to_string()];
    assert!(handle_pack(&bad_ext).is_err());

    let bad_json_manifest = temp_dir.join("bad_manifest.json");
    assert!(std::fs::write(&bad_json_manifest, b"{}").is_ok());
    let mut bad_synth = base_pack_args(&out_str);
    bad_synth.manifest = Some(bad_json_manifest.to_string_lossy().to_string());
    assert!(handle_pack(&bad_synth).is_err());

    let mut flag_only = base_pack_args(&out_str);
    flag_only.sources = vec!["--unknown-flag-no-sources".to_string()];
    assert!(handle_pack(&flag_only).is_err());

    let invalid_wxs = temp_dir.join("broken.wxs");
    assert!(std::fs::write(&invalid_wxs, "<Broken><Xml").is_ok());
    let mut broken_exec = base_pack_args(&out_str);
    broken_exec.sources = vec![invalid_wxs.to_string_lossy().to_string()];
    assert!(handle_pack(&broken_exec).is_err());
}

/// Tests `pack` CLI subcommand across single/multi source files, flags, and error branches.
#[test]
fn test_cli_pack() {
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_pack_test_{}", std::process::id()));
    assert!(std::fs::create_dir_all(&temp_dir).is_ok());

    let src1_path = temp_dir.join("product.wxs");
    let src2_path = temp_dir.join("payload.wxs");
    let out_msi = temp_dir.join("output_pack.msi");

    let xml1 = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
<Product Id="{11111111-2222-3333-4444-555555555555}" Name="PackApp" Version="1.0.0" Manufacturer="Acme">
    <Package Description="Pack test" />
    <Media Id="1" Cabinet="media1.cab" EmbedCab="yes" />
    <Media Id="2" />
    <Directory Id="TARGETDIR" Name="SourceDir">
        <Directory Id="INSTALLFOLDER" Name="PackApp" />
    </Directory>
    <Feature Id="MainFeature" Level="1">
        <ComponentGroupRef Id="PayloadComponents" />
    </Feature>
</Product>
</Wix>
"#;
    let xml2 = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
<Fragment>
    <ComponentGroup Id="PayloadComponents">
        <Component Id="CmpPayload" Directory="INSTALLFOLDER" Guid="{22222222-3333-4444-5555-666666666666}">
            <CreateFolder />
        </Component>
    </ComponentGroup>
</Fragment>
</Wix>
"#;
    assert!(std::fs::write(&src1_path, xml1).is_ok());
    assert!(std::fs::write(&src2_path, xml2).is_ok());

    let exit = run_with_args(to_os(&[
        "msi",
        "pack",
        "-out",
        &out_msi.to_string_lossy(),
        &src1_path.to_string_lossy(),
        &src2_path.to_string_lossy(),
        "-d",
        "BUILD_ENV=test",
        "-d",
        "STANDALONE_FLAG",
        "-arch",
        "x64",
        "-sval",
        "-ext",
        "WixUIExtension",
        "-v",
    ]));
    assert_eq!(exit, ExitCode::SUCCESS);
    assert!(Package::open(&out_msi).is_ok());

    let out_msi2 = temp_dir.join("output_pack2.msi");
    assert!(run(&Cli {
        command: Commands::Pack(PackArgs {
            output: out_msi2.to_string_lossy().to_string(),
            sources: vec![
                src1_path.to_string_lossy().to_string(),
                src2_path.to_string_lossy().to_string(),
            ],
            manifest: None,
            schema: None,
            defines: vec!["DEBUG=1".to_string(), "NO_VAL_FLAG".to_string()],
            arch: "x64".to_string(),
            suppress_validation: true,
            suppress_ice: vec!["ICE38".to_string()],
            select_ice: vec!["ICE01".to_string()],
            extensions: vec!["WixToolset.UI.wixext".to_string()],
            bind_paths: vec![temp_dir.to_string_lossy().to_string()],
            verbose: false,
        }),
    })
    .is_ok());

    let pkg2 = Package::open(&out_msi2).unwrap_or_default();
    assert_eq!(pkg2.summary_info().template.as_deref(), Some("x64;1033"));
    let raw2 = std::fs::read(&out_msi2).unwrap_or_default();
    let cfb2 = msi::cfb::CfbReader::new(&raw2).unwrap_or_default();
    assert_eq!(cfb2.root_clsid(), msi::cfb::StorageClsid::MsiPackage);

    let manifest_file = temp_dir.join("packaging.json");
    run_cli_pack_manifest_synthesis(&temp_dir, &manifest_file);
    run_cli_pack_error_cases(&temp_dir, &out_msi2, &src1_path, &manifest_file);

    assert!(std::fs::remove_dir_all(&temp_dir).is_ok());
}

/// Tests automatic discovery and linking of companion payload fragments in `msi pack`.
#[test]
fn test_cli_pack_companion_discovery() {
    let temp_dir = std::env::temp_dir().join(format!("msi_cli_companion_{}", std::process::id()));
    drop(std::fs::create_dir_all(&temp_dir));

    let main_wxs = temp_dir.join("app.wxs");
    let payload_wxs = temp_dir.join("app_payload.wxs");
    let out_msi = temp_dir.join("app_linked.msi");

    let main_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
<Product Id="{11111111-2222-3333-4444-555555555555}" Name="CompanionApp" Version="1.0.0" Manufacturer="TestCorp">
    <Package Description="Companion Test" />
    <Directory Id="TARGETDIR" Name="SourceDir">
        <Directory Id="ProgramFilesFolder">
            <Directory Id="INSTALLFOLDER" Name="CompanionApp" />
        </Directory>
    </Directory>
    <Feature Id="MainFeature" Title="Main" Level="1">
        <ComponentGroupRef Id="PayloadComponents" />
    </Feature>
</Product>
</Wix>"#;

    let payload_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
<Fragment>
    <ComponentGroup Id="PayloadComponents" Directory="INSTALLFOLDER">
        <Component Id="cmp_test_file" Guid="{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}">
            <File Id="fil_test_file" Source="app.wxs" KeyPath="yes" />
        </Component>
    </ComponentGroup>
</Fragment>
</Wix>"#;

    drop(std::fs::write(&main_wxs, main_xml));
    drop(std::fs::write(&payload_wxs, payload_xml));

    // Add non-wxs file, a subdirectory, and unrelated wxs files (Product & Module) to test all branch paths
    drop(std::fs::write(temp_dir.join("notes.txt"), "readme"));
    drop(std::fs::create_dir_all(temp_dir.join("subfolder.wxs")));
    drop(std::fs::write(
        temp_dir.join("unrelated.wxs"),
        "<Wix><Product/></Wix>",
    ));
    drop(std::fs::write(
        temp_dir.join("sibling_product.wxs"),
        "<Wix><Product Id=\"*\" Name=\"Sibling\"><ComponentGroup Id=\"PayloadComponents\"/></Product></Wix>",
    ));
    drop(std::fs::write(
        temp_dir.join("sibling_module.wxs"),
        "<Wix><Module Id=\"*\" Version=\"1.0\"><ComponentGroup Id=\"PayloadComponents\"/></Module></Wix>",
    ));
    drop(std::fs::write(
        temp_dir.join("sibling_hybrid_product.wxs"),
        "<Wix><Product Id=\"*\" Name=\"Hybrid\"><Fragment><ComponentGroup Id=\"PayloadComponents\"/></Fragment></Product></Wix>",
    ));
    drop(std::fs::write(
        temp_dir.join("sibling_hybrid_module.wxs"),
        "<Wix><Module Id=\"*\" Version=\"1.0\"><Fragment><ComponentGroup Id=\"PayloadComponents\"/></Fragment></Module></Wix>",
    ));

    // Pack passing ONLY app.wxs - app_payload.wxs must be auto-discovered, ignoring sibling Product/Module!
    let pack_res = handle_pack(&PackArgs {
        output: out_msi.to_string_lossy().to_string(),
        sources: vec![main_wxs.to_string_lossy().to_string()],
        manifest: None,
        schema: None,
        defines: vec![],
        arch: "x64".to_string(),
        suppress_validation: true,
        suppress_ice: vec![],
        select_ice: vec![],
        extensions: vec![],
        bind_paths: vec![temp_dir.to_string_lossy().to_string()],
        verbose: false,
    });

    assert!(pack_res.is_ok());
    assert!(out_msi.exists());

    // Test with already contained path
    let already_contained = discover_companion_fragments(&[
        main_wxs.to_string_lossy().to_string(),
        payload_wxs.to_string_lossy().to_string(),
    ]);
    assert_eq!(already_contained.len(), 2);

    // Test with relative file in current directory to cover relative path parent branch
    let cur_dir_file = "test_companion_cur_dir.wxs";
    drop(std::fs::write(cur_dir_file, "<Wix><Product/></Wix>"));
    drop(discover_companion_fragments(&[cur_dir_file.to_string()]));
    drop(std::fs::remove_file(cur_dir_file));

    #[cfg(unix)]
    assert_companion_unix_permission_edges(&temp_dir, &main_wxs);

    drop(std::fs::remove_dir_all(&temp_dir));
}

/// Exercises unreadable file and execute-only parent directory branches in `discover_companion_fragments`.
///
/// # Arguments
///
/// * `temp_dir` - Scratch directory for permission test fixtures.
/// * `main_wxs` - Primary `.wxs` file path inside `temp_dir`.
#[cfg(unix)]
fn assert_companion_unix_permission_edges(temp_dir: &Path, main_wxs: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let unreadable_wxs = temp_dir.join("unreadable.wxs");
    drop(std::fs::write(&unreadable_wxs, "<Wix/>"));
    drop(std::fs::set_permissions(
        &unreadable_wxs,
        std::fs::Permissions::from_mode(0o000),
    ));
    drop(discover_companion_fragments(&[main_wxs
        .to_string_lossy()
        .to_string()]));
    drop(std::fs::set_permissions(
        &unreadable_wxs,
        std::fs::Permissions::from_mode(0o644),
    ));

    let no_read_dir = temp_dir.join("no_read_dir");
    drop(std::fs::create_dir_all(&no_read_dir));
    let unreadable_parent_file = no_read_dir.join("test.wxs");
    drop(std::fs::write(
        &unreadable_parent_file,
        "<Wix><Product/></Wix>",
    ));
    drop(std::fs::set_permissions(
        &no_read_dir,
        std::fs::Permissions::from_mode(0o300),
    ));
    drop(discover_companion_fragments(&[unreadable_parent_file
        .to_string_lossy()
        .to_string()]));
    drop(std::fs::set_permissions(
        &no_read_dir,
        std::fs::Permissions::from_mode(0o755),
    ));
}
