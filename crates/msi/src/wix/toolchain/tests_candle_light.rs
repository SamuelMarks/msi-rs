//! Unit tests for [`CandleOptions`] and [`LightOptions`] CLI parsing and execution pipelines.

use crate::cfb::{CfbReader, StorageClsid};
use crate::error::{MsiError, Result};
use crate::package::Package;
use crate::wix::preprocessor::PreprocessorContext;
use crate::wix::toolchain::{ensure_parent_dir_exists, CandleOptions, LightOptions};
use crate::wix::wixlib::WixLibrary;
use std::fs;
use std::path::PathBuf;

/// Minimal valid `.wxs` document used across compiler and linker unit tests.
const MINIMAL_WXS: &str = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{55555555-5555-5555-5555-555555555555}" Name="TestApp" Version="1.0.0" Manufacturer="Acme" UpgradeCode="{66666666-6666-6666-6666-666666666666}">
        <Package Description="Test" />
        <Directory Id="TARGETDIR" Name="SourceDir" />
    </Product>
</Wix>"#;

/// Verifies `CandleOptions` basic compilation, inline flags, and missing-source/flag errors.
#[test]
fn test_candle_parse_execute_and_errors() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let src_file = temp_dir.path().join("app.wxs");
    let out_file = temp_dir.path().join("nested").join("app.wixobj");
    fs::write(&src_file, MINIMAL_WXS)?;

    let args = vec![
        "-nologo".to_string(),
        "-arch".to_string(),
        "x64".to_string(),
        "-dFoo=Bar".to_string(),
        "-DFlag".to_string(),
        "-d".to_string(),
        "Sep=Val".to_string(),
        "-define".to_string(),
        "DefOnly".to_string(),
        "-ext".to_string(),
        "WixUIExtension".to_string(),
        format!("-I{}", temp_dir.path().display()),
        "-I".to_string(),
        temp_dir.path().to_string_lossy().to_string(),
        "-out".to_string(),
        out_file.to_string_lossy().to_string(),
        "-trace".to_string(),
        "-sfdvital".to_string(),
        src_file.to_string_lossy().to_string(),
    ];
    let opts = CandleOptions::parse(&args)?;
    crate::check!(opts.nologo);
    crate::check!(opts.trace);
    crate::check!(opts.suppress_vital_files);
    crate::check_eq!(opts.arch.as_deref(), Some("x64"));
    crate::check_eq!(opts.defines.len(), 4);
    crate::check_eq!(opts.include_dirs.len(), 2);

    let outputs = opts.execute()?;
    crate::check_eq!(outputs, vec![out_file.clone()]);
    crate::check!(out_file.is_file());

    let plat_opts = CandleOptions::parse(&[
        "-platform".to_string(),
        "arm64".to_string(),
        src_file.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(plat_opts.arch.as_deref(), Some("arm64"));

    for bad in [
        vec!["-nologo"],
        vec!["-arch"],
        vec!["-platform"],
        vec!["-ext"],
        vec!["-ext", "-o"],
        vec!["-I"],
        vec!["-out"],
        vec!["-cc"],
        vec!["-d"],
        vec!["-d", "-arch"],
        vec!["@nonexistent_rsp.txt"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
        crate::check!(matches!(
            CandleOptions::parse(&owned),
            Err(MsiError::WixCompiler { .. } | MsiError::Io(_))
        ));
    }
    Ok(())
}

/// Verifies `CandleOptions` response file expansion, `-p` preprocess mode, and multi-source directory output.
#[test]
fn test_candle_response_file_preprocess_and_multi_source() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let src1 = temp_dir.path().join("one.wxs");
    let src2 = temp_dir.path().join("two.wxs");
    let rsp = temp_dir.path().join("flags.rsp");
    fs::write(&src1, MINIMAL_WXS)?;
    fs::write(&src2, MINIMAL_WXS)?;

    let rsp_body = format!(
        "-nologo
# comment
-arch
x64
-fips
-pedantic
-q
-ss
-swall
-sw1075
-v
-wx
-cc
{}
{}
",
        temp_dir.path().display(),
        src1.display()
    );
    fs::write(&rsp, rsp_body)?;

    let c_opts = CandleOptions::parse(&[format!("@{}", rsp.display())])?;
    crate::check_eq!(
        (
            c_opts.fips,
            c_opts.pedantic,
            c_opts.quiet,
            c_opts.suppress_schema,
            c_opts.suppress_all_warnings,
            c_opts.verbose,
            c_opts.warnings_as_errors,
        ),
        (true, true, true, true, true, true, true)
    );
    crate::check_eq!(c_opts.suppressed_warnings, vec!["1075"]);
    crate::check_eq!(c_opts.cache_dir, Some(temp_dir.path().to_path_buf()));
    crate::check_eq!(c_opts.execute()?.len(), 1);

    // Compile a Fragment with -arch x64 so SectionType::Fragment branch is exercised
    let frag_wxs = temp_dir.path().join("frag.wxs");
    fs::write(
        &frag_wxs,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Fragment><Property Id="FP" Value="1"/></Fragment></Wix>"#,
    )?;
    let c_frag = CandleOptions::parse(&[
        "-arch".to_string(),
        "x64".to_string(),
        frag_wxs.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(c_frag.execute()?.len(), 1);

    let c_prep_def = CandleOptions::parse(&["-p".to_string(), src1.to_string_lossy().to_string()])?;
    let prep1 = c_prep_def.execute()?;
    let prep1_first = crate::error::slice_get(&prep1, 0)?;
    crate::check_eq!(prep1_first, &src1.with_extension("pp.xml"));
    crate::check!(prep1_first.is_file());

    let custom_pp = temp_dir.path().join("pp_sub").join("custom.pp.xml");
    let c_prep_custom = CandleOptions::parse(&[
        format!("-p{}", custom_pp.display()),
        src1.to_string_lossy().to_string(),
    ])?;
    let prep2 = c_prep_custom.execute()?;
    crate::check_eq!(crate::error::slice_get(&prep2, 0)?, &custom_pp);

    let out_dir = temp_dir.path().join("objs");
    fs::create_dir_all(&out_dir)?;
    let multi = CandleOptions::parse(&[
        "/quiet".to_string(),
        "-verbose".to_string(),
        "-unknown".to_string(),
        "-o".to_string(),
        out_dir.to_string_lossy().to_string(),
        src1.to_string_lossy().to_string(),
        src2.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(multi.execute()?.len(), 2);

    // Single source with existing directory output
    let single_dir = CandleOptions::parse(&[
        "-o".to_string(),
        out_dir.to_string_lossy().to_string(),
        src1.to_string_lossy().to_string(),
    ])?;
    crate::check_eq!(single_dir.execute()?.len(), 1);
    Ok(())
}

/// Verifies `LightOptions` extended boolean/value flags and parse validation errors.
#[test]
fn test_light_extended_flags_and_parse_errors() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let obj_file = temp_dir.path().join("ext.wixobj");
    let mut ctx = PreprocessorContext::new();
    let obj = crate::wix::compile_wix(MINIMAL_WXS, &mut ctx)?;
    fs::write(&obj_file, obj.serialize())?;

    let usf_file = temp_dir.path().join("symbols.txt");
    let light_args = vec![
        "-ai".to_string(),
        "-au".to_string(),
        "-bf".to_string(),
        "-dreg".to_string(),
        "-notidy".to_string(),
        "-pdb".to_string(),
        "-pedantic".to_string(),
        "-reusecab".to_string(),
        "-sa".to_string(),
        "-sma".to_string(),
        "-sacl".to_string(),
        "-sadmin".to_string(),
        "-sadv".to_string(),
        "-sc".to_string(),
        "-sf".to_string(),
        "-sh".to_string(),
        "-sl".to_string(),
        "-spdb".to_string(),
        "-ss".to_string(),
        "-sui".to_string(),
        "-ad".to_string(),
        "-dut".to_string(),
        "-sloc".to_string(),
        "-sts".to_string(),
        "-sv".to_string(),
        "-xo".to_string(),
        "-swall".to_string(),
        "-ts".to_string(),
        "-verbose".to_string(),
        "-cc".to_string(),
        temp_dir.path().to_string_lossy().to_string(),
        "-ct8".to_string(),
        "-dLateVar=1".to_string(),
        "-drTARGETDIR".to_string(),
        format!("-usf{}", usf_file.display()),
        "-sval".to_string(),
        obj_file.to_string_lossy().to_string(),
    ];
    let l_opts = LightOptions::parse(&light_args)?;
    crate::check_eq!(
        (
            l_opts.allow_identical_rows,
            l_opts.allow_unresolved_references,
            l_opts.allow_duplicate_directories,
            l_opts.drop_unrealized_tables,
            l_opts.suppress_localization,
            l_opts.suppress_tag_section_id,
            l_opts.suppress_version_mismatch,
            l_opts.output_wixout,
        ),
        (true, true, true, true, true, true, true, true)
    );
    crate::check_eq!(l_opts.compression_threads, Some(8));
    crate::check_eq!(l_opts.drop_unrealized_directories, vec!["TARGETDIR"]);
    crate::check_eq!(l_opts.unreferenced_symbols_file, Some(usf_file));
    crate::check!(l_opts.execute()?.is_file());

    // Also exercise -o short switch and suppress_ice = false with -ice:ICE01
    let ice_msi = temp_dir.path().join("ice_checked.msi");
    let l_ice = LightOptions::parse(&[
        "-ice:ICE01".to_string(),
        "-o".to_string(),
        ice_msi.to_string_lossy().to_string(),
        obj_file.to_string_lossy().to_string(),
    ])?;
    crate::check!(l_ice.execute()?.is_file());

    for bad in [
        vec!["-nologo"],
        vec!["-arch"],
        vec!["-ext"],
        vec!["-ext", "-o"],
        vec!["-loc"],
        vec!["-b"],
        vec!["-bd"],
        vec!["-out"],
        vec!["-cc"],
        vec!["-ct"],
        vec!["-dr"],
        vec!["-usf"],
        vec!["-d"],
        vec!["-d", "-out"],
        vec!["@nonexistent_light.rsp"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
        crate::check!(matches!(
            LightOptions::parse(&owned),
            Err(MsiError::WixLinker { .. } | MsiError::Io(_))
        ));
    }
    Ok(())
}

/// Verifies `LightOptions` end-to-end execution with UI extension, `.wixlib`, `.wxl`, and slash flags.
#[test]
fn test_light_execute_ui_wixlib_and_slash_flags() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let obj_file = temp_dir.path().join("test.wixobj");
    let msi_file = temp_dir.path().join("nested").join("test.msi");
    let mut ctx = PreprocessorContext::new();
    let obj = crate::wix::compile_wix(MINIMAL_WXS, &mut ctx)?;
    fs::write(&obj_file, obj.serialize())?;

    let args = vec![
        "/nologo".to_string(),
        "/sval".to_string(),
        "/wx".to_string(),
        "-d".to_string(),
        "SepDef=1".to_string(),
        "-define".to_string(),
        "SepFlag".to_string(),
        "/ext".to_string(),
        "WixToolset.UI.wixext".to_string(),
        "/cultures:en-us;;de-de".to_string(),
        "/b".to_string(),
        temp_dir.path().to_string_lossy().to_string(),
        format!("-bdBind1={}", temp_dir.path().display()),
        "-bd".to_string(),
        "InvalidNoEq".to_string(),
        "-ct".to_string(),
        "not_a_number".to_string(),
        "-dr".to_string(),
        "INSTALLDIR".to_string(),
        "-usf".to_string(),
        temp_dir.path().join("u.txt").to_string_lossy().to_string(),
        "/ice:ICE01".to_string(),
        "/sice:ICE38".to_string(),
        "/sw101".to_string(),
        "-v".to_string(),
        "-unknown".to_string(),
        "-arch".to_string(),
        "x64".to_string(),
        "-out".to_string(),
        msi_file.to_string_lossy().to_string(),
        obj_file.to_string_lossy().to_string(),
    ];
    let mut opts = LightOptions::parse(&args)?;
    opts.cab_per_component = true;
    crate::check_eq!(opts.compression_threads, None);
    let produced = opts.execute()?;
    crate::check_eq!(produced, msi_file);
    let pkg = Package::open(&produced)?;
    crate::check_eq!(pkg.summary_info().template.as_deref(), Some("x64;1033"));
    let reader = CfbReader::new(&fs::read(&produced)?)?;
    crate::check_eq!(reader.root_clsid(), StorageClsid::MsiPackage);

    // Link with WixLibrary and localization file
    let lib_file = temp_dir.path().join("extra.wixlib");
    fs::write(&lib_file, WixLibrary::new(Vec::new()).to_bytes())?;
    let loc_file = temp_dir.path().join("strings.wxl");
    fs::write(
        &loc_file,
        r#"<WixLocalization Culture="en-US" Codepage="1252"><String Id="S">Hi</String></WixLocalization>"#,
    )?;
    let l_lib = LightOptions::parse(&[
        "-sval".to_string(),
        "-cultures:en-US".to_string(),
        "-loc".to_string(),
        loc_file.to_string_lossy().to_string(),
        obj_file.to_string_lossy().to_string(),
        lib_file.to_string_lossy().to_string(),
    ])?;
    crate::check!(l_lib.execute()?.is_file());
    Ok(())
}

/// Verifies `CandleOptions` and `LightOptions` error propagation on corrupt inputs and blocked outputs.
#[test]
fn test_candle_and_light_execution_error_branches() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    ensure_parent_dir_exists(std::path::Path::new(""));
    ensure_parent_dir_exists(std::path::Path::new("plain.msi"));

    let valid_wxs = temp_dir.path().join("valid.wxs");
    fs::write(&valid_wxs, MINIMAL_WXS)?;
    let blocking_dir = temp_dir.path().join("dir_block");
    fs::create_dir_all(&blocking_dir)?;

    let prep_err = temp_dir.path().join("prep_err.wxs");
    fs::write(&prep_err, "<?error Fail?>")?;
    crate::check!(CandleOptions {
        sources: vec![prep_err],
        preprocess_only: Some(temp_dir.path().join("out.pp.xml")),
        ..CandleOptions::new()
    }
    .execute()
    .is_err());

    crate::check!(CandleOptions {
        sources: vec![valid_wxs.clone()],
        preprocess_only: Some(blocking_dir),
        ..CandleOptions::new()
    }
    .execute()
    .is_err());

    let bad_wxs = temp_dir.path().join("bad.wxs");
    fs::write(&bad_wxs, "<unclosed")?;
    crate::check!(CandleOptions {
        sources: vec![bad_wxs],
        ..CandleOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(CandleOptions {
        sources: vec![PathBuf::from("missing_src_123.wxs")],
        ..CandleOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(CandleOptions {
        sources: vec![valid_wxs.clone()],
        extensions: vec!["Bad.dll".to_string()],
        ..CandleOptions::new()
    }
    .execute()
    .is_err());

    let blocked_obj_dir = temp_dir.path().join("obj_dir");
    fs::create_dir_all(blocked_obj_dir.join("valid.wixobj"))?;
    crate::check!(CandleOptions {
        sources: vec![valid_wxs],
        output: Some(blocked_obj_dir),
        ..CandleOptions::new()
    }
    .execute()
    .is_err());
    Ok(())
}

/// Verifies `LightOptions` error propagation on corrupt objects, bad `.wxl` files, and unresolved symbols.
#[test]
fn test_light_execution_error_branches() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let blocking_dir = temp_dir.path().join("dir_block");
    fs::create_dir_all(&blocking_dir)?;

    let corrupt_obj = temp_dir.path().join("corrupt.wixobj");
    fs::write(&corrupt_obj, b"invalid")?;
    crate::check!(LightOptions {
        inputs: vec![corrupt_obj],
        ..LightOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(LightOptions {
        inputs: vec![PathBuf::from("missing_123.wixobj")],
        ..LightOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(LightOptions {
        inputs: Vec::new(),
        extensions: vec!["Bad.exe".to_string()],
        ..LightOptions::new()
    }
    .execute()
    .is_err());

    let mut ctx = PreprocessorContext::new();
    let valid_obj = temp_dir.path().join("valid.wixobj");
    let valid_bytes = crate::wix::compile_wix(MINIMAL_WXS, &mut ctx)?.serialize();
    fs::write(&valid_obj, valid_bytes)?;
    crate::check!(LightOptions {
        inputs: vec![valid_obj.clone()],
        loc_files: vec![temp_dir.path().join("missing.wxl")],
        suppress_ice: true,
        ..LightOptions::new()
    }
    .execute()
    .is_err());

    let invalid_loc = temp_dir.path().join("bad.wxl");
    fs::write(&invalid_loc, "<Invalid/>")?;
    crate::check!(LightOptions {
        inputs: vec![valid_obj.clone()],
        loc_files: vec![invalid_loc],
        suppress_ice: true,
        ..LightOptions::new()
    }
    .execute()
    .is_err());
    crate::check!(LightOptions {
        inputs: vec![valid_obj],
        output: Some(blocking_dir),
        suppress_ice: true,
        ..LightOptions::new()
    }
    .execute()
    .is_err());

    let mut unres_ctx = PreprocessorContext::new();
    let unres_wxs = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="*" Name="U" Version="1.0.0" Manufacturer="M"><Package Description="D"/><Directory Id="TARGETDIR" Name="SourceDir"/><Feature Id="F" Level="1"><ComponentRef Id="MissingComp"/></Feature></Product></Wix>"#;
    let unres_obj = temp_dir.path().join("unres.wixobj");
    let unres_bytes = crate::wix::compile_wix(unres_wxs, &mut unres_ctx)?.serialize();
    fs::write(&unres_obj, unres_bytes)?;
    crate::check!(LightOptions {
        inputs: vec![unres_obj],
        suppress_ice: true,
        ..LightOptions::new()
    }
    .execute()
    .is_err());
    Ok(())
}
