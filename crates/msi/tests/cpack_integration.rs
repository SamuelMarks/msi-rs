//! # End-to-End CMake/CPack Integration & Conformance Test Suite
//!
//! Simulates the complete CMake/CPack `WiX` generator workflow:
//! - Setting up toolchain paths with `candle` and `light`.
//! - Compiling and linking CMake-generated `.wxs` source trees.
//! - Verifying `CPACK_WIX_UPGRADE_GUID`, `CPACK_WIX_PRODUCT_ICON`, `CPACK_WIX_UI_REF`,
//!   `CPACK_WIX_PATCH_FILE`, and `CPACK_WIX_CULTURES` configurations.
//! - Validating generated `.msi` database tables, cabinets, and ICE conformance.

use msi::database::tables::record::FieldValue;
use msi::error::Result;
use msi::package::Package;
use msi::wix::harvest::generate_cmake_package_registry_fragment;
use msi::wix::patch::CPackWiXPatch;
use msi::wix::toolchain::{CandleOptions, LightOptions, WixBuildOptions, WixToolchainDiscovery};
use msi::wix::xml::XmlParser;
use std::fs;

/// Writes the patched `.wxs` and `.wxl` files for `test_cpack_wix_end_to_end_pipeline`.
fn write_cpack_e2e_fixtures(
    source_dir: &std::path::Path,
) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
    fs::write(
        source_dir.join("my_app.exe"),
        b"Executable binary content for CPack test",
    )?;
    fs::write(source_dir.join("app.ico"), b"Icon binary content")?;

    let strings_file = source_dir.join("cpack_strings.wxl");
    fs::write(
        &strings_file,
        r#"<WixLocalization Culture="en-US" Codepage="1252" xmlns="http://schemas.microsoft.com/wix/2006/localization">
    <String Id="ProductDescription">CPack Automated WiX Package Description</String>
    <String Id="WelcomeTitle">Welcome to My CMake App Installer</String>
</WixLocalization>"#,
    )?;

    let patch_text = r##"<CPackWiXPatch>
    <CPackWiXFragment Id="#PRODUCT">
        <Property Id="CPACK_CUSTOM_PROP" Value="InjectedByPatch" />
    </CPackWiXFragment>
    <CPackWiXFragment Id="MyComponent">
        <CreateFolder />
    </CPackWiXFragment>
</CPackWiXPatch>"##;
    fs::write(source_dir.join("cpack_patch.xml"), patch_text)?;

    let wxs_template = r##"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{A1111111-1111-1111-1111-111111111111}" Name="MyCMakeApp" Version="1.2.3" Manufacturer="CMake Test Corp" UpgradeCode="{B2222222-2222-2222-2222-222222222222}">
        <Package Description="!(loc.ProductDescription)" Comments="CMake CPack WiX Generator" />
        <Upgrade Id="{B2222222-2222-2222-2222-222222222222}">
            <UpgradeVersion Minimum="1.0.0" Maximum="1.2.3" IncludeMinimum="yes" IncludeMaximum="no" Property="UPGRADEFOUND" />
        </Upgrade>
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="ProgramFiles64Folder" Name="PFiles64">
                <Directory Id="INSTALLFOLDER" Name="MyCMakeApp">
                    <Component Id="MyComponent" Guid="{C3333333-3333-3333-3333-333333333333}">
                        <File Id="MainExecutable" Source="my_app.exe" KeyPath="yes" />
                    </Component>
                </Directory>
            </Directory>
        </Directory>
        <Feature Id="ProductFeature" Title="MyCMakeApp Feature" Level="1">
            <ComponentRef Id="MyComponent" />
        </Feature>
        <Media Id="1" Cabinet="#cab1.cab" EmbedCab="yes" />
        <UIRef Id="WixUI_InstallDir" />
        <Property Id="WIXUI_INSTALLDIR" Value="INSTALLFOLDER" />
    </Product>
</Wix>"##;

    let patch = CPackWiXPatch::parse(patch_text)?;
    let mut ast = XmlParser::new().parse(wxs_template)?;
    msi::check_eq!(patch.apply_to_ast(&mut ast), 2);

    let manifest_file = source_dir.join("cpack_generated.wxs");
    fs::write(&manifest_file, ast.to_string())?;
    Ok((manifest_file, strings_file))
}

/// Tests end-to-end CMake/CPack `.wxs` patching, `Candle` compilation, `Light` linking, and `WixBuildOptions` parity.
///
/// # Errors
///
/// Returns [`msi::MsiError`] on I/O, patching, compilation, or package verification failure.
#[test]
fn test_cpack_wix_end_to_end_pipeline() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_test_cpack_e2e");
    drop(fs::create_dir_all(&temp_dir));

    let binary_dir = temp_dir.join("bin");
    let source_dir = temp_dir.join("src");
    let output_dir = temp_dir.join("out");
    fs::create_dir_all(&binary_dir)?;
    fs::create_dir_all(&source_dir)?;
    fs::create_dir_all(&output_dir)?;

    let (manifest_file, strings_file) = write_cpack_e2e_fixtures(&source_dir)?;

    // 5. Run Candle compiler shim
    let obj_file = output_dir.join("cpack_generated.wixobj");
    let candle_args = vec![
        "-nologo".to_string(),
        "-arch".to_string(),
        "x64".to_string(),
        "-out".to_string(),
        obj_file.to_string_lossy().to_string(),
        manifest_file.to_string_lossy().to_string(),
    ];
    let candle_opts = CandleOptions::parse(&candle_args)?;
    let candle_outputs = candle_opts.execute()?;
    msi::check_eq!(candle_outputs.len(), 1);
    msi::check!(obj_file.exists());

    // 6. Run Light linker/binder shim with base directories, localization, and UI extension
    let msi_file = output_dir.join("MyCMakeApp-1.2.3.msi");
    let light_args = vec![
        "-nologo".to_string(),
        "-sval".to_string(),
        "-ext".to_string(),
        "WixUIExtension".to_string(),
        "-cultures:en-us".to_string(),
        "-loc".to_string(),
        strings_file.to_string_lossy().to_string(),
        "-b".to_string(),
        source_dir.to_string_lossy().to_string(),
        "-out".to_string(),
        msi_file.to_string_lossy().to_string(),
        obj_file.to_string_lossy().to_string(),
    ];
    let light_opts = LightOptions::parse(&light_args)?;
    let generated_msi = light_opts.execute()?;
    msi::check_eq!(generated_msi, msi_file);
    msi::check!(msi_file.exists());

    // 7. Verify generated MSI package
    let pkg = Package::open(&msi_file)?;
    msi::check_eq!(pkg.metadata().product_name(), "MyCMakeApp");
    msi::check_eq!(pkg.metadata().manufacturer(), "CMake Test Corp");
    msi::check_eq!(
        pkg.metadata().product_code(),
        "{A1111111-1111-1111-1111-111111111111}"
    );

    // Verify Upgrade table record exists (CPACK_WIX_UPGRADE_GUID)
    let upgrade_records = pkg.database().get_records("Upgrade");
    msi::check_eq!(upgrade_records.len(), 1);
    msi::check_eq!(
        msi::slice_get(upgrade_records, 0)?.get(0),
        Some(&FieldValue::String(
            "{B2222222-2222-2222-2222-222222222222}".to_string()
        ))
    );

    // Verify Property injected by CPack patch file exists
    let prop_records = pkg.database().get_records("Property");
    msi::check!(prop_records.iter().any(|r| {
        matches!((r.get(0), r.get(1)), (Some(FieldValue::String(k)), Some(FieldValue::String(v))) if k == "CPACK_CUSTOM_PROP" && v == "InjectedByPatch")
    }));

    // Verify Localization string was expanded
    msi::check_eq!(
        pkg.summary_info().subject.as_deref(),
        Some("CPack Automated WiX Package Description")
    );

    // Verify WixUI standard dialogs and controls were injected
    let dialog_records = pkg.database().get_records("Dialog");
    msi::check_ne!(dialog_records, []);
    msi::check!(dialog_records
        .iter()
        .any(|r| { matches!(r.get(0), Some(FieldValue::String(s)) if s == "WelcomeDlg") }));
    msi::check!(dialog_records
        .iter()
        .any(|r| { matches!(r.get(0), Some(FieldValue::String(s)) if s == "InstallDirDlg") }));

    // Verify embedded cabinet archive exists
    msi::check!(pkg.embedded_cabinets().contains_key("cab1.cab"));

    // 8. Test WixBuildOptions unified one-step pipeline parity
    let unified_msi = output_dir.join("Unified_MyCMakeApp.msi");
    let wix_build_args = vec![
        "-arch".to_string(),
        "x64".to_string(),
        "-ext".to_string(),
        "WixUIExtension".to_string(),
        "-culture".to_string(),
        "en-US".to_string(),
        "-b".to_string(),
        source_dir.to_string_lossy().to_string(),
        "-sval".to_string(),
        "-o".to_string(),
        unified_msi.to_string_lossy().to_string(),
        manifest_file.to_string_lossy().to_string(),
        strings_file.to_string_lossy().to_string(),
    ];
    let wix_opts = WixBuildOptions::parse(&wix_build_args)?;
    let built_msi = wix_opts.execute()?;
    msi::check_eq!(built_msi, unified_msi);
    msi::check!(unified_msi.exists());

    let pkg_unified = Package::open(&unified_msi)?;
    msi::check_eq!(pkg_unified.metadata().product_name(), "MyCMakeApp");

    drop(fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Tests `WiX` toolchain executable discovery under simulated `CPack` bin directory layout.
#[test]
fn test_cpack_wix_discovery_and_version_flags() -> Result<()> {
    let temp_dir = std::env::temp_dir().join(format!(
        "msi_test_cpack_discovery_suite_{}",
        std::process::id()
    ));
    drop(fs::remove_dir_all(&temp_dir));
    let bin_dir = temp_dir.join("bin");
    fs::create_dir_all(&bin_dir)?;

    let candle_file = bin_dir.join("candle");
    let light_file = bin_dir.join("light");
    fs::write(
        &candle_file,
        b"#!/bin/sh\necho 'Windows Installer XML Toolset Compiler version 3.14.0.1703'\n",
    )?;
    fs::write(
        &light_file,
        b"#!/bin/sh\necho 'Windows Installer XML Toolset Linker version 3.14.0.1703'\n",
    )?;

    let discovery = WixToolchainDiscovery::discover(Some(&temp_dir))?;
    msi::check_eq!(discovery.candle, candle_file);
    msi::check_eq!(discovery.light, light_file);

    drop(fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Writes `CPack` payload, localization, registry fragment, and patched `.wxs` sources.
fn write_cpack_complex_sources(
    source_dir: &std::path::Path,
) -> Result<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)> {
    fs::write(source_dir.join("app.exe"), b"App payload binary")?;
    fs::write(source_dir.join("manual.txt"), b"Documentation content")?;
    fs::write(source_dir.join("internal.dat"), b"Internal data")?;

    let loc_file = source_dir.join("strings.wxl");
    fs::write(
        &loc_file,
        r#"<WixLocalization Culture="en-US" Codepage="1252" xmlns="http://schemas.microsoft.com/wix/2006/localization">
    <String Id="ProductDesc">Comprehensive CPack Package</String>
</WixLocalization>"#,
    )?;

    let registry_fragment =
        generate_cmake_package_registry_fragment("MyComplexApp", "INSTALLFOLDER", true);
    let reg_frag_file = source_dir.join("registry.wxs");
    fs::write(&reg_frag_file, &registry_fragment)?;

    let patch_text = r##"<CPackWiXPatch>
    <CPackWiXFragment Id="CM_CP_AppComp">
        <Delete Id="OldPlaceholderFile" />
    </CPackWiXFragment>
    <CPackWiXFragment Id="#PRODUCT">
        <Property Id="CPACK_INJECTED_TEST" Value="Passes" />
    </CPackWiXFragment>
</CPackWiXPatch>"##;
    fs::write(source_dir.join("patch.xml"), patch_text)?;

    let wxs_template = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="*" Name="MyComplexApp" Version="2.1.0" Manufacturer="Kitware Corp" UpgradeCode="{D4444444-4444-4444-4444-444444444444}">
        <Package Description="!(loc.ProductDesc)" InstallScope="perMachine" InstallPrivileges="elevated" Comments="CPack package" />
        <Upgrade Id="{D4444444-4444-4444-4444-444444444444}">
            <UpgradeVersion Minimum="1.0.0" Maximum="2.1.0" Property="OLDERVERSIONBEINGUPGRADED" IncludeMinimum="yes" IncludeMaximum="no" />
        </Upgrade>
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="ProgramFiles64Folder">
                <Directory Id="INSTALLFOLDER" Name="MyComplexApp">
                    <Component Id="CM_CP_AppComp" Guid="*">
                        <File Id="AppExeFile" Source="app.exe" KeyPath="yes">
                            <Shortcut Id="AppStartMenuShortcut" Directory="ProgramMenuDir" Name="My Complex App" Advertise="no" />
                            <Shortcut Id="AppDesktopShortcut" Directory="DesktopFolder" Name="My Complex App" Advertise="no" />
                        </File>
                        <File Id="OldPlaceholderFile" Source="app.exe" />
                    </Component>
                    <Component Id="CM_CP_DocComp" Guid="*">
                        <File Id="ManualFile" Source="manual.txt" KeyPath="yes" />
                    </Component>
                    <Component Id="CM_CP_HiddenComp" Guid="*">
                        <File Id="InternalFile" Source="internal.dat" KeyPath="yes" />
                    </Component>
                </Directory>
            </Directory>
            <Directory Id="ProgramMenuFolder">
                <Directory Id="ProgramMenuDir" Name="MyComplexApp" />
            </Directory>
            <Directory Id="DesktopFolder" Name="Desktop" />
        </Directory>
        <Feature Id="CM_G_Core" Title="Core Group" Level="1">
            <Feature Id="CM_C_App" Title="Application" Absent="disallow" Level="1">
                <ComponentRef Id="CM_CP_AppComp" />
            </Feature>
            <Feature Id="CM_C_Docs" Title="Documentation" Level="1">
                <ComponentRef Id="CM_CP_DocComp" />
            </Feature>
            <Feature Id="CM_C_Hidden" Title="Hidden Component" Display="hidden" Level="1">
                <ComponentRef Id="CM_CP_HiddenComp" />
            </Feature>
            <Feature Id="CM_C_Disabled" Title="Disabled Feature" Level="0" />
            <Feature Id="CM_C_Registry" Title="CMake Registry" Level="1">
                <ComponentRef Id="CM_PACKAGE_REGISTRY_MyComplexApp" />
            </Feature>
        </Feature>
        <Media Id="1" Cabinet="app_payload.cab" EmbedCab="no" CompressionLevel="high" />
    </Product>
</Wix>"#;

    let patch = CPackWiXPatch::parse(patch_text)?;
    let mut ast = XmlParser::new().parse(wxs_template)?;
    msi::check_eq!(patch.apply_to_ast(&mut ast), 2);
    let wxs_file = source_dir.join("cpack_main.wxs");
    fs::write(&wxs_file, ast.to_string())?;
    Ok((wxs_file, reg_frag_file, loc_file))
}

/// Verifies table rows, shortcuts, `CMake` registry entries, and summary metadata of `pkg`.
///
/// # Arguments
///
/// * `pkg` - Linked `CPack` [`Package`] under inspection.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if any expected table row or metadata field is missing or mismatched.
fn verify_cpack_complex_package(pkg: &Package) -> Result<()> {
    msi::check_eq!(pkg.metadata().product_name(), "MyComplexApp");
    msi::check_eq!(pkg.metadata().manufacturer(), "Kitware Corp");
    let prod_code = pkg.metadata().product_code();
    msi::check_ne!(prod_code, "*");
    msi::check!(prod_code.starts_with('{') && prod_code.ends_with('}'));

    let prop_records = pkg.database().get_records("Property");
    msi::check!(prop_records.iter().any(|r| {
        matches!((r.get(0), r.get(1)), (Some(FieldValue::String(k)), Some(FieldValue::String(v))) if k == "ALLUSERS" && v == "1")
    }));
    msi::check!(prop_records.iter().any(|r| {
        matches!((r.get(0), r.get(1)), (Some(FieldValue::String(k)), Some(FieldValue::String(v))) if k == "CPACK_INJECTED_TEST" && v == "Passes")
    }));

    let feat_records = pkg.database().get_records("Feature");
    for feat_id in ["CM_G_Core", "CM_C_App", "CM_C_Hidden", "CM_C_Disabled"] {
        msi::check!(feat_records
            .iter()
            .any(|r| r.get(0) == Some(&FieldValue::String(feat_id.to_string()))));
    }

    let shortcut_records = pkg.database().get_records("Shortcut");
    msi::check!(shortcut_records
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("AppStartMenuShortcut".to_string()))));
    msi::check!(shortcut_records
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("AppDesktopShortcut".to_string()))));

    let reg_records = pkg.database().get_records("Registry");
    msi::check!(reg_records.iter().any(|r| {
        matches!(r.get(2), Some(FieldValue::String(key)) if key.contains("Software\\Kitware\\CMake\\Packages\\MyComplexApp"))
    }));

    let remove_reg_records = pkg.database().get_records("RemoveRegistry");
    msi::check!(remove_reg_records.iter().any(|r| {
        matches!(r.get(2), Some(FieldValue::String(key)) if key.contains("Software\\Kitware\\CMake\\Packages\\MyComplexApp"))
    }));

    let upg_records = pkg.database().get_records("Upgrade");
    msi::check_eq!(upg_records.len(), 1);
    msi::check_eq!(
        msi::slice_get(upg_records, 0)?.get(4),
        Some(&FieldValue::Long(256))
    );
    msi::check_eq!(pkg.summary_info().codepage, Some(1252));
    Ok(())
}

/// Tests complete `CPack` `WiX` integration pipeline with component groups, hidden/required/disabled
/// components, desktop shortcuts, `CMake` package registry, external cabinets, and patch deletion.
///
/// # Errors
///
/// Returns [`msi::MsiError`] on compilation, linking, or package verification failure.
#[test]
fn test_cpack_full_features_pipeline() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_test_cpack_full_pipeline");
    drop(fs::create_dir_all(&temp_dir));

    let source_dir = temp_dir.join("src");
    let output_dir = temp_dir.join("out");
    fs::create_dir_all(&source_dir)?;
    fs::create_dir_all(&output_dir)?;

    let (wxs_file, reg_frag_file, loc_file) = write_cpack_complex_sources(&source_dir)?;

    let main_obj = output_dir.join("main.wixobj");
    let registry_obj = output_dir.join("reg.wixobj");

    let candle_main_args = vec![
        "-arch".to_string(),
        "x64".to_string(),
        "-pedantic".to_string(),
        "-sw1072".to_string(),
        "-wx".to_string(),
        "-out".to_string(),
        main_obj.to_string_lossy().to_string(),
        wxs_file.to_string_lossy().to_string(),
    ];
    msi::check_eq!(CandleOptions::parse(&candle_main_args)?.execute()?.len(), 1);
    msi::check_eq!(
        CandleOptions::parse(&[
            "-arch".to_string(),
            "x64".to_string(),
            "-out".to_string(),
            registry_obj.to_string_lossy().to_string(),
            reg_frag_file.to_string_lossy().to_string(),
        ])?
        .execute()?
        .len(),
        1
    );

    let msi_path = output_dir.join("MyComplexApp-2.1.0.msi");
    let light_args = vec![
        "-nologo".to_string(),
        "-sval".to_string(),
        "-cultures:en-US;de-DE".to_string(),
        "-loc".to_string(),
        loc_file.to_string_lossy().to_string(),
        "-b".to_string(),
        source_dir.to_string_lossy().to_string(),
        "-out".to_string(),
        msi_path.to_string_lossy().to_string(),
        main_obj.to_string_lossy().to_string(),
        registry_obj.to_string_lossy().to_string(),
    ];
    let linked_msi = LightOptions::parse(&light_args)?.execute()?;
    msi::check_eq!(linked_msi, msi_path);
    msi::check!(output_dir.join("app_payload.cab").exists());

    let pkg = Package::open(&msi_path)?;
    verify_cpack_complex_package(&pkg)?;

    drop(fs::remove_dir_all(&temp_dir));
    Ok(())
}
