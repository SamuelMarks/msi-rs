//! Unit tests for [`WixBuildOptions`], [`WixToolchainDiscovery`], extensions, and response files.

use crate::error::{MsiError, Result};
use crate::package::Package;
use crate::wix::linker::Linker;
use crate::wix::toolchain::{
    expand_response_files, is_flag, parse_response_file_tokens, set_or_insert_product_platform,
    strip_flag_prefix, validate_extension, CandleOptions, LightOptions, WixBuildOptions,
    WixSubcommand, WixToolchainDiscovery,
};
use crate::wix::wixlib::WixLibrary;
use std::fs;
use std::path::PathBuf;

/// Minimal valid `.wxs` document for `wix build` tests.
const APP_WXS: &str = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{33333333-3333-3333-3333-333333333333}" Name="WixBuildApp" Language="1033" Version="1.0.0" Manufacturer="Acme" UpgradeCode="{44444444-4444-4444-4444-444444444444}">
        <Package Description="!(loc.PackageDesc)" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="Comp1" Guid="*" />
        </Directory>
        <Feature Id="Main" Level="1"><ComponentRef Id="Comp1" /></Feature>
    </Product>
</Wix>"#;

/// Verifies `WixBuildOptions` parsing, `.wxs`/`.wxl`/`.wixobj`/`.wixlib` inputs, and error branches.
#[test]
fn test_wix_build_options_end_to_end() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let src_file = temp_dir.path().join("app.wxs");
    let loc_file = temp_dir.path().join("en.wxl");
    let lib_file = temp_dir.path().join("dep.wixlib");
    let msi_file = temp_dir.path().join("sub").join("app.msi");
    let inc_dir = temp_dir.path().join("inc");
    fs::create_dir_all(&inc_dir)?;
    fs::write(&src_file, APP_WXS)?;
    fs::write(
        &loc_file,
        r#"<WixLocalization Culture="en-US" Codepage="1252"><String Id="PackageDesc">Desc</String></WixLocalization>"#,
    )?;
    fs::write(&lib_file, WixLibrary::new(Vec::new()).to_bytes())?;

    let sub = WixSubcommand::Build(WixBuildOptions::new());
    crate::check_eq!(sub.clone(), sub);
    crate::check!(format!("{sub:?}").contains("Build"));

    let opts = WixBuildOptions::parse(&[
        "build".to_string(),
        "--arch".to_string(),
        "x64".to_string(),
        "--ext".to_string(),
        "WixToolset.UI.wixext".to_string(),
        "--culture".to_string(),
        "en-US".to_string(),
        "--bind-path".to_string(),
        temp_dir.path().to_string_lossy().to_string(),
        "-I".to_string(),
        inc_dir.to_string_lossy().to_string(),
        "-include".to_string(),
        inc_dir.to_string_lossy().to_string(),
        "-dKey=Val".to_string(),
        "-DFlagOnly".to_string(),
        "-d".to_string(),
        "Sep=1".to_string(),
        "-define".to_string(),
        "SepOnly".to_string(),
        "-pedantic".to_string(),
        "-nologo".to_string(),
        "-swall".to_string(),
        "-wx".to_string(),
        "-wxall".to_string(),
        "-wx1103".to_string(),
        "-sw1009".to_string(),
        "-ice:ICE01".to_string(),
        "-sice:ICE38".to_string(),
        "--suppress-validation".to_string(),
        "-unknown".to_string(),
        "-o".to_string(),
        msi_file.to_string_lossy().to_string(),
        "-out".to_string(),
        msi_file.to_string_lossy().to_string(),
        "--output".to_string(),
        msi_file.to_string_lossy().to_string(),
        src_file.to_string_lossy().to_string(),
        loc_file.to_string_lossy().to_string(),
        lib_file.to_string_lossy().to_string(),
    ])?;
    let mut linker = Linker::new();
    opts.configure_linker(&mut linker);
    let built = opts.execute()?;
    crate::check_eq!(built, msi_file);
    crate::check!(msi_file.is_file());

    // Build from precompiled .wixobj and default output path
    let obj_paths = CandleOptions {
        sources: vec![src_file],
        output: Some(temp_dir.path().to_path_buf()),
        ..CandleOptions::new()
    }
    .execute()?;
    let obj_args = [
        "-sval".to_string(),
        crate::error::slice_get(&obj_paths, 0)?
            .to_string_lossy()
            .to_string(),
        loc_file.to_string_lossy().to_string(),
    ];
    let obj_opts = WixBuildOptions::parse(&obj_args)?;
    crate::check!(obj_opts.execute()?.is_file());

    for bad in [
        vec![],
        vec!["-arch"],
        vec!["-d"],
        vec!["-ext"],
        vec!["-ext", "-o"],
        vec!["-culture"],
        vec!["-b"],
        vec!["-o"],
        vec!["-I"],
        vec!["--suppress-validation"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
        crate::check!(WixBuildOptions::parse(&owned).is_err());
    }
    Ok(())
}

/// Verifies `WixBuildOptions` error branches, pre-existing `Dialog` preservation, and external cabinets.
#[test]
fn test_wix_build_errors_dialogs_and_external_cabs() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let payload = temp_dir.path().join("payload.txt");
    fs::write(&payload, b"external payload")?;

    let wxs_with_ext_cab = format!(
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="*" Name="ExtCabApp" Version="1.0.0" Manufacturer="Acme" UpgradeCode="{{44444444-4444-4444-4444-444444444444}}">
        <Package Description="Test" />
        <Media Id="1" Cabinet="extpayload.cab" EmbedCab="no" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="Comp1" Guid="{{55555555-5555-5555-5555-555555555555}}">
                <File Id="File1" Source="{}" KeyPath="yes" />
            </Component>
        </Directory>
        <Feature Id="Main" Level="1"><ComponentRef Id="Comp1" /></Feature>
        <UI><Dialog Id="ExistingDlg" Width="200" Height="100" Title="Existing" /></UI>
    </Product>
</Wix>"#,
        payload.display()
    );
    let wxs_path = temp_dir.path().join("extcab.wxs");
    fs::write(&wxs_path, wxs_with_ext_cab)?;

    let out_msi = temp_dir.path().join("extcab.msi");
    let wb = WixBuildOptions {
        sources: vec![wxs_path.clone()],
        output: Some(out_msi),
        extensions: vec!["WixUIExtension".to_string()],
        suppress_ice: true,
        ..WixBuildOptions::new()
    };
    crate::check!(wb.execute()?.is_file());
    crate::check!(temp_dir.path().join("extpayload.cab").is_file());

    // Bare relative output filename for write_external_cabinets parent==empty branch
    let rel_msi = PathBuf::from(format!("__rel_wb_{}.msi", std::process::id()));
    let wb_rel = WixBuildOptions {
        sources: vec![wxs_path],
        output: Some(rel_msi.clone()),
        suppress_ice: true,
        ..WixBuildOptions::new()
    };
    let rel_res = wb_rel.execute();
    drop(fs::remove_file(&rel_msi));
    drop(fs::remove_file("extpayload.cab"));
    crate::check!(rel_res.is_ok());
    Ok(())
}

/// Verifies `WixBuildOptions::execute` error propagation across invalid extensions, sources, and outputs.
#[test]
fn test_wix_build_execution_failure_cases() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let payload = temp_dir.path().join("payload.txt");
    fs::write(&payload, b"external payload")?;
    let wxs_path = temp_dir.path().join("extcab.wxs");
    fs::write(
        &wxs_path,
        format!(
            r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="*" Name="E" Version="1.0.0" Manufacturer="M"><Package Description="D"/><Media Id="1" Cabinet="extpayload.cab" EmbedCab="no"/><Directory Id="TARGETDIR" Name="SourceDir"><Component Id="C1" Guid="{{55555555-5555-5555-5555-555555555555}}"><File Id="F1" Source="{}" KeyPath="yes"/></Component></Directory><Feature Id="Main" Level="1"><ComponentRef Id="C1"/></Feature></Product></Wix>"#,
            payload.display()
        ),
    )?;

    let corrupt = temp_dir.path().join("corrupt.bin");
    fs::write(&corrupt, b"corrupt")?;
    let corrupt_lib = temp_dir.path().join("corrupt.wixlib");
    let corrupt_obj = temp_dir.path().join("corrupt.wixobj");
    let invalid_loc = temp_dir.path().join("bad.wxl");
    let bad_wxs = temp_dir.path().join("bad.wxs");
    fs::write(&corrupt_lib, b"bad")?;
    fs::write(&corrupt_obj, b"bad")?;
    fs::write(&invalid_loc, "<Bad/>")?;
    fs::write(&bad_wxs, "<unclosed")?;

    let blocked_dir = temp_dir.path().join("blocked");
    fs::create_dir_all(blocked_dir.join("extpayload.cab"))?;

    for failing in [
        WixBuildOptions {
            extensions: vec!["Ext.dll".to_string()],
            sources: vec![wxs_path.clone()],
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![PathBuf::from("missing.wixlib")],
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![corrupt_lib],
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![PathBuf::from("missing.wixobj")],
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![corrupt_obj],
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![PathBuf::from("missing.wxs")],
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![bad_wxs],
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![wxs_path.clone(), PathBuf::from("missing.wxl")],
            suppress_ice: true,
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![wxs_path.clone(), invalid_loc],
            suppress_ice: true,
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![wxs_path.clone()],
            output: Some(blocked_dir.clone()),
            suppress_ice: true,
            ..WixBuildOptions::new()
        },
        WixBuildOptions {
            sources: vec![wxs_path],
            output: Some(blocked_dir.join("out.msi")),
            suppress_ice: true,
            ..WixBuildOptions::new()
        },
    ] {
        crate::check!(failing.execute().is_err());
    }
    Ok(())
}

/// Verifies cross-architecture persistence, bare source paths, warning switches, and ICE execution.
#[test]
fn test_cross_arch_warning_switches_and_ice_execution() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    for bad_arch in [
        CandleOptions::parse(&[
            "-arch".to_string(),
            "sparc64".to_string(),
            "a.wxs".to_string(),
        ])
        .err(),
        CandleOptions::parse(&[
            "-platform".to_string(),
            "sparc64".to_string(),
            "a.wxs".to_string(),
        ])
        .err(),
        LightOptions::parse(&[
            "-arch".to_string(),
            "sparc64".to_string(),
            "a.wixobj".to_string(),
        ])
        .err(),
        WixBuildOptions::parse(&[
            "-arch".to_string(),
            "sparc64".to_string(),
            "a.wxs".to_string(),
        ])
        .err(),
        set_or_insert_product_platform(&mut crate::wix::linker::LinkedDatabase::default(), "sparc")
            .err(),
    ] {
        crate::check!(matches!(
            bad_arch,
            Some(MsiError::UnsupportedArchitecture { .. })
        ));
    }

    let arm64_wxs = temp_dir.path().join("arm64.wxs");
    let arm64_obj = temp_dir.path().join("arm64.wixobj");
    let arm64_msi = temp_dir.path().join("arm64.msi");
    fs::write(&arm64_wxs, APP_WXS.replace("!(loc.PackageDesc)", "Arm64"))?;
    let c_opts = CandleOptions::parse(&[
        "-arch".to_string(),
        "arm64".to_string(),
        "-out".to_string(),
        arm64_obj.to_string_lossy().to_string(),
        arm64_wxs.to_string_lossy().to_string(),
    ])?;
    c_opts.execute()?;
    let l_opts = LightOptions::parse(&[
        "-sval".to_string(),
        "-out".to_string(),
        arm64_msi.to_string_lossy().to_string(),
        arm64_obj.to_string_lossy().to_string(),
    ])?;
    l_opts.execute()?;
    let opened = Package::open(&arm64_msi)?;
    crate::check_eq!(
        opened.summary_info().template.as_deref(),
        Some("Arm64;1033")
    );

    // Bare relative source filename & ICE execution
    let bare_wxs = PathBuf::from(format!("__bare_tc_{}.wxs", std::process::id()));
    fs::write(&bare_wxs, APP_WXS.replace("!(loc.PackageDesc)", "Bare"))?;
    let c_res = CandleOptions::parse(&[
        "-out".to_string(),
        temp_dir
            .path()
            .join("b.wixobj")
            .to_string_lossy()
            .to_string(),
        bare_wxs.to_string_lossy().to_string(),
    ])?
    .execute();
    let w_res = WixBuildOptions {
        sources: vec![bare_wxs.clone()],
        output: Some(temp_dir.path().join("b.msi")),
        suppress_ice: false,
        ..WixBuildOptions::new()
    }
    .execute();
    drop(fs::remove_file(&bare_wxs));
    crate::check!(c_res.is_ok());
    crate::check!(w_res.is_ok());
    Ok(())
}

/// Verifies `-sw` and `-wx` warning suppression/promotion combinations in `CandleOptions` and `LightOptions`.
#[test]
fn test_candle_and_light_warning_switches() -> Result<()> {
    let c_sw = CandleOptions::parse(&[
        "-sw:101".to_string(),
        "-wx:101".to_string(),
        "-wxall".to_string(),
        "-wx:".to_string(),
        "-sw:".to_string(),
        "-sw".to_string(),
        "1080".to_string(),
        "-sw".to_string(),
        String::new(),
        "-sw".to_string(),
        "-v".to_string(),
        "in.wxs".to_string(),
        "-sw".to_string(),
    ])?;
    crate::check_eq!(c_sw.suppressed_warnings, vec!["1080"]);

    let l_sw = LightOptions::parse(&[
        "-sw:101".to_string(),
        "-wx:101".to_string(),
        "-wxall".to_string(),
        "-wx:".to_string(),
        "-sw:".to_string(),
        "-sw".to_string(),
        "2003".to_string(),
        "-sw".to_string(),
        String::new(),
        "-sw".to_string(),
        "-v".to_string(),
        "in.wixobj".to_string(),
        "-sw".to_string(),
    ])?;
    crate::check_eq!(l_sw.suppressed_warnings, vec!["2003"]);
    Ok(())
}

/// Verifies `WixToolchainDiscovery`, `validate_extension`, `is_flag`, and response-file tokenizers.
#[test]
fn test_discovery_extensions_and_response_tokenizers() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    let bin_dir = temp_dir.path().join("bin");
    fs::create_dir_all(&bin_dir)?;

    crate::check!(WixToolchainDiscovery::discover_with_search_dirs(
        Some(temp_dir.path()),
        None,
        None,
        &[]
    )
    .is_err());
    fs::write(bin_dir.join("candle"), b"shim")?;
    crate::check!(WixToolchainDiscovery::discover_with_search_dirs(
        Some(temp_dir.path()),
        None,
        None,
        &[]
    )
    .is_err());
    fs::write(bin_dir.join("light"), b"shim")?;
    fs::write(bin_dir.join("wix"), b"shim")?;

    let disc =
        WixToolchainDiscovery::discover_with_search_dirs(Some(temp_dir.path()), None, None, &[])?;
    crate::check!(disc.wix.is_some());
    crate::check!(WixToolchainDiscovery::discover(Some(temp_dir.path())).is_ok());
    let none_disc = WixToolchainDiscovery::discover(None);
    crate::check!(matches!(none_disc, Ok(_) | Err(MsiError::WixLinker { .. })));
    crate::check!(WixToolchainDiscovery::discover_with_search_dirs(
        None,
        Some(temp_dir.path()),
        None,
        &[]
    )
    .is_ok());
    crate::check!(WixToolchainDiscovery::discover_with_search_dirs(
        None,
        None,
        Some(temp_dir.path()),
        &[]
    )
    .is_ok());
    crate::check!(WixToolchainDiscovery::discover_with_search_dirs(
        None,
        None,
        None,
        std::slice::from_ref(&bin_dir)
    )
    .is_ok());

    let win_dir = temp_dir.path().join("win");
    fs::create_dir_all(&win_dir)?;
    fs::write(win_dir.join("candle.exe"), b"shim")?;
    fs::write(win_dir.join("light.exe"), b"shim")?;
    let win_disc =
        WixToolchainDiscovery::discover_with_search_dirs(Some(&win_dir), None, None, &[])?;
    crate::check_eq!(win_disc.wix, None);
    Ok(())
}

/// Verifies `validate_extension`, `is_flag`, `strip_flag_prefix`, and response-file quoting/recursion.
#[test]
fn test_extensions_and_response_tokenizers() -> Result<()> {
    let temp_dir = tempfile::tempdir()?;
    for (raw, expected) in [
        ("WixUIExtension", "WixUIExtension"),
        ("wixui", "WixUIExtension"),
        ("wixtoolset.ui.wixext", "WixUIExtension"),
        ("WixUtilExtension", "WixUtilExtension"),
        ("WixFirewallExtension", "WixFirewallExtension"),
        ("WixBalExtension", "WixBalExtension"),
        ("WixNetFxExtension", "WixNetFxExtension"),
        ("WixHttpExtension", "WixHttpExtension"),
        ("WixIIsExtension", "WixIIsExtension"),
        ("WixSqlExtension", "WixSqlExtension"),
        ("WixComPlusExtension", "WixComPlusExtension"),
        ("WixDependencyExtension", "WixDependencyExtension"),
        ("OtherCustomExt", "CustomExtension"),
    ] {
        crate::check_eq!(validate_extension(raw)?, expected);
    }
    crate::check!(matches!(
        validate_extension("Custom.dll"),
        Err(MsiError::WixExtension { .. })
    ));
    crate::check!(matches!(
        validate_extension("Custom.exe"),
        Err(MsiError::WixExtension { .. })
    ));

    crate::check_eq!(
        (
            is_flag("-f"),
            is_flag("--f"),
            is_flag("/f"),
            is_flag("@r.rsp"),
            is_flag("/usr/bin"),
            is_flag("file.wxs"),
        ),
        (true, true, true, true, false, false)
    );
    crate::check_eq!(strip_flag_prefix("--opt"), Some("opt"));
    crate::check_eq!(strip_flag_prefix("/a/b"), None);

    let bs = char::from(92);
    let tab = char::from(9);
    let sq = char::from(39);
    let dq = '"';
    let sample = format!(
        "\n; semi comment\ntok1 {dq}q {sq}in{sq}{dq} {sq}q {dq}in{dq}{sq} {dq}q{tab}t{dq} {bs}\n  sp{tab}{tab}t  {bs}{dq}eq{bs}{dq}  {bs}{sq}es{bs}{sq}  {bs}{bs}eb{bs}{bs}  {bs}zord  trail \n{dq}{dq}\n"
    );
    let toks = parse_response_file_tokens(&sample);
    crate::check!(toks.contains(&format!("q {sq}in{sq}")));
    crate::check!(toks.contains(&format!("{dq}eq{dq}")));
    crate::check!(toks.contains(&format!("{sq}es{sq}")));
    crate::check!(toks.contains(&format!("{bs}eb{bs}")));
    crate::check!(toks.contains(&format!("{bs}zord")));

    let loop_a = temp_dir.path().join("a.rsp");
    let loop_b = temp_dir.path().join("b.rsp");
    fs::write(&loop_a, format!("@{}", loop_b.display()))?;
    fs::write(&loop_b, format!("@{}", loop_a.display()))?;
    crate::check!(expand_response_files(&[format!("@{}", loop_a.display())]).is_err());
    Ok(())
}
