//! Unit tests for [`LitOptions`], [`DarkOptions`], [`HeatOptions`], [`TorchOptions`], [`PyroOptions`], and [`SmokeOptions`].

use crate::cab::folder::CompressionType;
use crate::cab::writer::CabinetWriter;
use crate::cfb::{CfbReader, StorageClsid};
use crate::error::{MsiError, Result};
use crate::package::{Package, ProductVersion};
use crate::wix::preprocessor::PreprocessorContext;
use crate::wix::toolchain::{
    DarkOptions, HeatOptions, LitOptions, PyroOptions, SmokeOptions, TorchOptions,
};
use std::fs;

/// Builds a minimal valid [`Package`] on disk for tool pipeline tests.
fn write_sample_msi(
    path: &std::path::Path,
    product_name: &str,
    cab: Option<Vec<u8>>,
) -> Result<()> {
    let mut builder = Package::builder()
        .product_name(product_name)
        .manufacturer("Contoso")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{11111111-2222-3333-4444-555555555555}");
    if let Some(cab_bytes) = cab {
        builder = builder.add_embedded_cabinet("#cab1.cab", cab_bytes);
    }
    builder.build()?.save(path)
}

/// Verifies `LitOptions` parsing, `.wixobj` + nested `.wixlib` archiving, and error paths.
#[test]
fn test_lit_options_parse_and_execute() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let mut ctx = PreprocessorContext::new();
    let wxs = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Fragment><Property Id="P1" Value="V1"/></Fragment></Wix>"#;
    let obj_path = temp_dir.path().join("frag.wixobj");
    let obj_bytes = crate::wix::compile_wix(wxs, &mut ctx)?.serialize();
    fs::write(&obj_path, obj_bytes)?;

    // Default output (.wixlib derived from first input)
    let lit_def = LitOptions::parse(&[
        "-nologo".to_string(),
        "-bf".to_string(),
        "-unknown".to_string(),
        obj_path.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!((lit_def.nologo, lit_def.bind_files), (true, true));
    let first_lib = lit_def.execute()?;
    crate::check!(first_lib.is_file());

    // Explicit -o and -out merging both .wixobj and nested .wixlib
    let merged_lib = temp_dir.path().join("out").join("merged.wixlib");
    let lit_o = LitOptions::parse(&[
        "-o".to_string(),
        merged_lib.to_string_lossy().to_string(),
        obj_path.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(lit_o.output, Some(merged_lib.clone()));
    let lit_merged = LitOptions::parse(&[
        "-out".to_string(),
        merged_lib.to_string_lossy().to_string(),
        obj_path.to_string_lossy().to_string(),
        first_lib.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(lit_merged.execute()?, merged_lib);
    crate::check!(merged_lib.is_file());

    crate::check!(matches!(
        LitOptions::parse(&["-nologo".to_string()]),
        Err(MsiError::WixLinker { .. })
    ));
    crate::check!(matches!(
        LitOptions::parse(&["-out".to_string()]),
        Err(MsiError::WixLinker { .. })
    ));
    crate::check!(LitOptions::parse(&["@missing_lit.rsp".to_string()]).is_err());

    let corrupt = temp_dir.path().join("corrupt.wixobj");
    fs::write(&corrupt, b"bad")?;
    crate::check!(LitOptions {
        inputs: vec![corrupt],
        ..LitOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(LitOptions {
        inputs: vec![temp_dir.path().join("missing.wixobj")],
        ..LitOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(LitOptions {
        inputs: vec![obj_path],
        output: Some(temp_dir.path().to_path_buf()),
        ..LitOptions::new()
    }
    .execute()
    .is_err());
    Ok(())
}

/// Verifies `DarkOptions` parsing, `.msi` -> `.wxs` decompilation, cabinet extraction, and errors.
#[test]
fn test_dark_options_parse_and_execute() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let mut cab_writer = CabinetWriter::new(CompressionType::None);
    cab_writer.add_file("sub/hello.txt", b"hello dark")?;
    let cab_bytes = cab_writer.build()?;

    let msi_path = temp_dir.path().join("input.msi");
    write_sample_msi(&msi_path, "DarkApp", Some(cab_bytes))?;

    let extract_dir = temp_dir.path().join("extracted");
    let out_wxs = temp_dir.path().join("out").join("decompiled.wxs");
    let opts = DarkOptions::parse(&[
        "-nologo".to_string(),
        "-sval".to_string(),
        "-sui".to_string(),
        "-v".to_string(),
        "-verbose".to_string(),
        "-unknown".to_string(),
        "-x".to_string(),
        extract_dir.to_string_lossy().to_string(),
        "-o".to_string(),
        out_wxs.to_string_lossy().to_string(),
        "-out".to_string(),
        out_wxs.to_string_lossy().to_string(),
        msi_path.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(
        (
            opts.nologo,
            opts.suppress_validation,
            opts.suppress_ui,
            opts.verbose,
        ),
        (true, true, true, true)
    );
    crate::check_eq!(opts.execute()?, out_wxs);
    crate::check!(out_wxs.is_file());
    crate::check_eq!(fs::read(extract_dir.join("sub/hello.txt"))?, b"hello dark");

    // Default output path without -x
    let def_dark = DarkOptions::parse(&[msi_path.to_string_lossy().to_string()])?;
    crate::check_eq!(def_dark.execute()?, msi_path.with_extension("wxs"));

    for bad in [
        vec!["-nologo"],
        vec!["-x"],
        vec!["-out"],
        vec!["@missing.rsp"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
        crate::check!(DarkOptions::parse(&owned).is_err());
    }
    crate::check!(DarkOptions {
        input_package: temp_dir.path().join("missing.msi"),
        ..DarkOptions::new()
    }
    .execute()
    .is_err());

    let bad_cab_msi = temp_dir.path().join("bad_cab.msi");
    write_sample_msi(&bad_cab_msi, "BadCab", Some(b"not_a_cab".to_vec()))?;
    crate::check!(DarkOptions {
        input_package: bad_cab_msi,
        extract_dir: Some(temp_dir.path().join("ext_fail")),
        ..DarkOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(DarkOptions {
        input_package: msi_path,
        output: Some(temp_dir.path().to_path_buf()),
        ..DarkOptions::new()
    }
    .execute()
    .is_err());
    Ok(())
}

/// Verifies `HeatOptions` parsing and harvesting across `dir`, `reg`, `project`, and error paths.
#[test]
fn test_heat_options_parse_and_execute() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let payload_dir = temp_dir.path().join("payload");
    fs::create_dir_all(&payload_dir)?;
    fs::write(payload_dir.join("app.exe"), b"MZ")?;

    let dir_wxs = temp_dir.path().join("dir.wxs");
    let h_dir = HeatOptions::parse(&[
        "-nologo".to_string(),
        "-gg".to_string(),
        "-cg".to_string(),
        "AppGroup".to_string(),
        "-dr".to_string(),
        "INSTALLFOLDER".to_string(),
        "-unknown".to_string(),
        "-out".to_string(),
        dir_wxs.to_string_lossy().to_string(),
        "dir".to_string(),
        payload_dir.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!((h_dir.nologo, h_dir.generate_guids), (true, true));
    crate::check_eq!(h_dir.execute()?, dir_wxs);
    crate::check!(fs::read_to_string(&dir_wxs)?.contains("AppGroup"));

    let reg_file = temp_dir.path().join("settings.reg");
    fs::write(
        &reg_file,
        r#"Windows Registry Editor Version 5.00

[HKEY_LOCAL_MACHINE\Software\Acme]
"Key"="Val"
"#,
    )?;
    let h_reg = HeatOptions::parse(&["reg".to_string(), reg_file.to_string_lossy().to_string()])?;
    crate::check!(h_reg.execute()?.is_file());

    let h_proj = HeatOptions::parse(&[
        "project".to_string(),
        payload_dir.to_string_lossy().to_string(),
        "-o".to_string(),
        temp_dir
            .path()
            .join("proj.wxs")
            .to_string_lossy()
            .to_string(),
    ])?;
    crate::check!(h_proj.execute()?.is_file());

    for bad in [
        vec!["dir"],
        vec!["-cg"],
        vec!["-dr"],
        vec!["-out"],
        vec!["@missing.rsp"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
        crate::check!(HeatOptions::parse(&owned).is_err());
    }
    Ok(())
}

/// Verifies `HeatOptions::execute` error propagation across invalid harvest modes, inputs, and outputs.
#[test]
fn test_heat_options_error_cases() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let payload_dir = temp_dir.path().join("payload");
    fs::create_dir_all(&payload_dir)?;

    let h_unsup = HeatOptions::parse(&["website".to_string(), "iis".to_string()])?;
    crate::check!(matches!(h_unsup.execute(), Err(MsiError::CliUsage { .. })));
    crate::check!(HeatOptions {
        harvest_type: "reg".to_string(),
        target_path: temp_dir.path().join("missing.reg"),
        component_group: "G".to_string(),
        directory_ref: "TARGETDIR".to_string(),
        ..HeatOptions::new()
    }
    .execute()
    .is_err());
    let empty_reg = temp_dir.path().join("empty.reg");
    fs::write(&empty_reg, "   \n")?;
    crate::check!(HeatOptions {
        harvest_type: "reg".to_string(),
        target_path: empty_reg.clone(),
        component_group: "G".to_string(),
        directory_ref: "TARGETDIR".to_string(),
        ..HeatOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(HeatOptions {
        harvest_type: "dir".to_string(),
        target_path: empty_reg.clone(),
        component_group: "G".to_string(),
        directory_ref: "TARGETDIR".to_string(),
        ..HeatOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(HeatOptions {
        harvest_type: "project".to_string(),
        target_path: empty_reg,
        component_group: "G".to_string(),
        directory_ref: "TARGETDIR".to_string(),
        ..HeatOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(HeatOptions {
        harvest_type: "dir".to_string(),
        target_path: payload_dir,
        component_group: "G".to_string(),
        directory_ref: "TARGETDIR".to_string(),
        output: Some(temp_dir.path().to_path_buf()),
        ..HeatOptions::new()
    }
    .execute()
    .is_err());
    Ok(())
}

/// Verifies `TorchOptions`, `PyroOptions`, and `SmokeOptions` end-to-end pipelines and error paths.
#[test]
fn test_torch_pyro_and_smoke_pipelines() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let base_msi = temp_dir.path().join("base.msi");
    let upd_msi = temp_dir.path().join("upd.msi");
    write_sample_msi(&base_msi, "App v1", None)?;
    write_sample_msi(&upd_msi, "App v2", None)?;

    // Torch: default output & explicit -out + -val
    let torch_def = TorchOptions::parse(&[
        "-nologo".to_string(),
        "-p".to_string(),
        "-val".to_string(),
        "39".to_string(),
        "-unknown".to_string(),
        base_msi.to_string_lossy().to_string(),
        upd_msi.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(
        (torch_def.nologo, torch_def.preserve_unmodified_cabs),
        (true, true)
    );
    crate::check_eq!(torch_def.validation_flags, 39);
    let mst_path = torch_def.execute()?;
    crate::check_eq!(mst_path, upd_msi.with_extension("mst"));
    crate::check!(mst_path.is_file());

    let custom_mst = temp_dir.path().join("sub").join("diff.mst");
    let torch_out = TorchOptions::parse(&[
        "-o".to_string(),
        custom_mst.to_string_lossy().to_string(),
        "-out".to_string(),
        custom_mst.to_string_lossy().to_string(),
        base_msi.to_string_lossy().to_string(),
        upd_msi.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(torch_out.execute()?, custom_mst);

    for bad in [
        vec!["only_one.msi"],
        vec!["-val"],
        vec!["-val", "not_int", "a.msi", "b.msi"],
        vec!["-out"],
        vec!["@missing.rsp"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
        crate::check!(TorchOptions::parse(&owned).is_err());
    }
    crate::check!(TorchOptions {
        baseline_msi: temp_dir.path().join("missing.msi"),
        updated_msi: upd_msi.clone(),
        ..TorchOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(TorchOptions {
        baseline_msi: base_msi.clone(),
        updated_msi: temp_dir.path().join("missing.msi"),
        ..TorchOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(TorchOptions {
        baseline_msi: base_msi,
        updated_msi: upd_msi,
        output: Some(temp_dir.path().to_path_buf()),
        ..TorchOptions::new()
    }
    .execute()
    .is_err());
    Ok(())
}

/// Verifies `PyroOptions` `.msp` assembly and `SmokeOptions` ICE validation pipelines and error branches.
#[test]
fn test_pyro_and_smoke_pipelines() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let base_msi = temp_dir.path().join("base.msi");
    let mst_path = temp_dir.path().join("diff.mst");
    write_sample_msi(&base_msi, "App v1", None)?;
    fs::write(&mst_path, b"mst_payload")?;

    let patch_def = temp_dir.path().join("patch.wixmsp");
    fs::write(&patch_def, b"<Patch/>")?;
    let pyro_def = PyroOptions::parse(&[
        "-nologo".to_string(),
        "-wx".to_string(),
        "-unknown".to_string(),
        "-t".to_string(),
        "RTM".to_string(),
        mst_path.to_string_lossy().to_string(),
        patch_def.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!((pyro_def.nologo, pyro_def.warnings_as_errors), (true, true));
    let msp_path = pyro_def.execute()?;
    crate::check_eq!(msp_path, patch_def.with_extension("msp"));
    let msp_reader = CfbReader::new(&fs::read(&msp_path)?)?;
    crate::check_eq!(msp_reader.root_clsid(), StorageClsid::MsiPatch);

    let explicit_msp = temp_dir.path().join("sub").join("custom.msp");
    let pyro_out = PyroOptions::parse(&[
        "-o".to_string(),
        explicit_msp.to_string_lossy().to_string(),
        "-out".to_string(),
        explicit_msp.to_string_lossy().to_string(),
        patch_def.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(pyro_out.execute()?, explicit_msp);

    for bad in [
        vec!["-nologo"],
        vec!["-t", "RTM"],
        vec!["-out"],
        vec!["@missing.rsp"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
        crate::check!(PyroOptions::parse(&owned).is_err());
    }
    crate::check!(PyroOptions {
        input_patch: temp_dir.path().join("missing.wixmsp"),
        ..PyroOptions::new()
    }
    .execute()
    .is_err());
    let mut bad_tx = PyroOptions {
        input_patch: patch_def.clone(),
        ..PyroOptions::new()
    };
    bad_tx
        .transforms
        .insert("RTM".to_string(), temp_dir.path().join("missing.mst"));
    crate::check!(bad_tx.execute().is_err());
    crate::check!(PyroOptions {
        input_patch: patch_def,
        output: Some(temp_dir.path().to_path_buf()),
        ..PyroOptions::new()
    }
    .execute()
    .is_err());

    // Smoke: standalone ICE validation
    let smoke = SmokeOptions::parse(&[
        "-nologo".to_string(),
        "-ice:ICE01".to_string(),
        "-ice:".to_string(),
        "-sice:ICE38".to_string(),
        "-sice:".to_string(),
        "-unknown".to_string(),
        base_msi.to_string_lossy().to_string(),
    ])?;
    crate::check!(smoke.nologo);
    crate::check_eq!(smoke.selected_ice, vec!["ICE01"]);
    crate::check_eq!(smoke.suppressed_ice, vec!["ICE38"]);
    let warnings = smoke.execute()?;
    crate::check_eq!(warnings.len(), 0);

    crate::check!(SmokeOptions::parse(&["-nologo".to_string()]).is_err());
    crate::check!(SmokeOptions::parse(&["@missing.rsp".to_string()]).is_err());
    crate::check!(SmokeOptions {
        input_package: temp_dir.path().join("missing.msi"),
        ..SmokeOptions::new()
    }
    .execute()
    .is_err());
    Ok(())
}
