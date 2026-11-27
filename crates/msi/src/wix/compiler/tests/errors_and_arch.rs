//! Compiler validation error branches, upgrade version flags, and cross-architecture bitness tests.

use super::super::Compiler;
use super::get_table;
use crate::database::summary_info::Architecture;
use crate::database::tables::record::FieldValue;
use crate::error::Result;
use crate::wix::xml::XmlParser;

/// Verifies compiler error handling for elements missing mandatory `Id` attributes.
#[test]
fn test_compiler_missing_primary_id_errors() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();

    let test_cases = [
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Directory /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Component /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><File /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Feature /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Property /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><DirectoryRef /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><ComponentGroup /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><ComponentGroupRef /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><PackageGroup /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><PackageGroupRef /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><FeatureGroup /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><FeatureGroupRef /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><FeatureRef /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><SetDirectory /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><RemoveFolder /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Environment /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><CustomAction /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><WixVariable /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><UI><Dialog /></UI></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><UI><Dialog Id="D1"><Control /></Dialog></UI></Product></Wix>"#,
    ];

    for xml in test_cases {
        crate::check!(compiler.compile(&parser.parse(xml)?).is_err(), "{xml}");
    }
    Ok(())
}

/// Verifies validation errors across root namespaces, sections, directories, components, files, and features.
#[test]
fn test_compiler_section_and_element_validation_errors() -> Result<()> {
    let compiler = Compiler::new();
    let parser = XmlParser::new();

    for invalid_xml in [
        r#"<Wix xmlns="http://invalid.uri"><Product Id="{11111111-1111-1111-1111-111111111111}" Language="1033" /></Wix>"#,
        r#"<Wix><Module Id="{11111111-1111-1111-1111-111111111111}"><Directory /></Module></Wix>"#,
        "<Wix><Fragment><Directory /></Fragment></Wix>",
        r#"<Wix><PatchCreation Id="PC"><Directory /></PatchCreation></Wix>"#,
        r#"<Wix><Patch Id="P"><Directory /></Patch></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}" Language="1033"><Directory Id="" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}" Language="1033"><Directory Id="D1"><Directory Id="D2"><Component /></Directory></Directory></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}" Language="1033"><Component Id="" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}" Language="1033"><Component Id="C1" Guid="not-a-valid-guid" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Component Id="C1"><File Id="" /></Component></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Feature Id="" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Feature Id="F1"><ComponentRef Id="" /></Feature></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Feature Id="F1"><Component /></Feature></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><FeatureRef Id="FR1"><Component /></FeatureRef></Product></Wix>"#,
    ] {
        crate::check!(
            compiler.compile(&parser.parse(invalid_xml)?).is_err(),
            "{invalid_xml}"
        );
    }
    Ok(())
}

/// Verifies validation errors across groups, sequences, properties, registry keys, SQL, and symlinks.
#[test]
fn test_compiler_group_sequence_and_nested_validation_errors() -> Result<()> {
    let compiler = Compiler::new();
    let parser = XmlParser::new();

    for invalid_xml in [
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><DirectoryRef Id="" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><DirectoryRef Id="TARGETDIR"><Component /></DirectoryRef></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><ComponentGroup Id="CG1" Directory="" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><ComponentGroup Id="CG1"><ComponentRef Id="" /></ComponentGroup></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><ComponentGroup Id="CG1"><Component Id="" /></ComponentGroup></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><ComponentGroup Id="CG1"><Directory /></ComponentGroup></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><PackageGroup Id="PGR1"><Component /></PackageGroup></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><FeatureGroup Id="FGR1"><Component /></FeatureGroup></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Package><Component /></Package></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><InstallUISequence><Custom Action="" After="Cost" /></InstallUISequence></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><SetDirectory Id="TARGETDIR" Action="" Value="C:" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><CreateFolder Directory="" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Property Id="" Value="V" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Property Id="P1"><Component /></Property></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><Component Id="C1" Directory="TARGETDIR"><RegistryKey Root="HKLM" Key="Software\App"><Component /></RegistryKey></Component></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><SqlDatabase Id="DB1"><Component /></SqlDatabase></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><SymbolicLink Directory="" Target="t" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><SetProperty Action="" Value="V" /></Product></Wix>"#,
        r#"<Wix><Product Id="{11111111-1111-1111-1111-111111111111}"><InstallExecuteSequence><Custom Action="" OnExit="success" /></InstallExecuteSequence></Product></Wix>"#,
    ] {
        crate::check!(
            compiler.compile(&parser.parse(invalid_xml)?).is_err(),
            "{invalid_xml}"
        );
    }
    Ok(())
}

/// Verifies top-level fallback `DefaultComp` attribution for elements declared outside `<Component>`.
#[test]
fn test_compiler_top_level_fallback_components() -> Result<()> {
    let compiler = Compiler::new();
    let parser = XmlParser::new();
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="FallbackApp" Version="1.0.0" Manufacturer="Vendor">
        <File Id="TopFile" Source="test.txt" />
        <Environment Id="TopEnv" Name="ENV" Value="1" />
        <RegistryValue Id="TopReg" Key="Software\App" Value="1" />
        <RemoveFile Id="TopRem" On="install" />
    </Product>
</Wix>
"#;
    let obj = compiler.compile(&parser.parse(xml)?)?;
    crate::check_eq!(obj.sections.len(), 1);
    Ok(())
}

/// Verifies `<UpgradeVersion>` bitflags (`IncludeMaximum`, `OnlyDetect`, `MigrateFeatures`, `IgnoreRemoveFailure`) and nested file `<Shortcut>` targets.
#[test]
fn test_compiler_upgrade_version_flags_and_shortcut_targets() -> Result<()> {
    let xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="?" Name="TestPerUser" Version="2.0.0" Manufacturer="TestMfg" UpgradeCode="{22222222-2222-2222-2222-222222222222}">
        <Package Description="Test" InstallScope="perUser" />
        <Upgrade Id="{22222222-2222-2222-2222-222222222222}">
            <UpgradeVersion Minimum="1.0.0" Maximum="2.0.0"
                IncludeMinimum="no"
                IncludeMaximum="yes"
                OnlyDetect="yes"
                MigrateFeatures="yes"
                IgnoreRemoveFailure="yes"
                Property="PREVIOUSVERSIONSINSTALLED" />
        </Upgrade>
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="ProgramFilesFolder" Name="PFiles">
                <Component Id="Comp1" Guid="{33333333-3333-3333-3333-333333333333}">
                    <File Id="File1" Source="main.exe">
                        <Shortcut Id="ScNoTarget" Directory="ProgramFilesFolder" Name="ShortcutNoTarget" />
                        <Shortcut Id="ScWithTarget" Directory="ProgramFilesFolder" Name="ShortcutWithTarget" Target="[#File1]" />
                    </File>
                </Component>
            </Directory>
        </Directory>
    </Product>
</Wix>"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;

    let sc_tbl = get_table(sec, "Shortcut");
    crate::check_eq!(sc_tbl.records.len(), 2);
    crate::check_eq!(
        crate::error::slice_get(&sc_tbl.records, 0)?.get(4),
        Some(&FieldValue::String("[#File1]".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "Upgrade").records, 0)?.get(4),
        Some(&FieldValue::Long(519))
    );
    Ok(())
}

/// Verifies ARM64/x86 cross-architecture `<StandardDirectory>`, `Bitness`, and 64-bit script custom actions.
#[test]
fn test_compiler_cross_architecture_and_bitness() -> Result<()> {
    let parser = XmlParser::new();
    let mut compiler = Compiler::new();
    crate::check_eq!(compiler.architecture(), Architecture::X86);
    compiler.set_architecture(Architecture::Arm64);
    crate::check_eq!(compiler.architecture(), Architecture::Arm64);

    let xml_arm64 = r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
    <Package Name="Arm64App" Version="1.0.0" Manufacturer="Acme" UpgradeCode="{11111111-1111-1111-1111-111111111111}">
        <StandardDirectory Id="ProgramFiles6432Folder">
            <Directory Id="INSTALLFOLDER" Name="Arm64App">
                <Component Id="CompDefault64" Guid="*"><File Id="AppExe" Source="app.exe" /></Component>
                <Component Id="CompForce32" Guid="*" Bitness="always32">
                    <File Id="Helper32Exe" Source="helper32.exe" Assembly=".net" AssemblyApplication="AppExe" />
                </Component>
            </Directory>
        </StandardDirectory>
        <StandardDirectory Id="CommonFiles6432Folder">
            <Component Id="CompCommon64" Guid="*" Bitness="always64" />
        </StandardDirectory>
        <Property Id="FOUND_REG">
            <RegistrySearch Id="RegSearchDefault" Root="HKLM" Key="Software\Acme" />
            <RegistrySearch Id="RegSearch32" Root="HKLM" Key="Software\Acme" Bitness="always32" />
        </Property>
        <CustomAction Id="Script64" Script="vbscript">x = 1</CustomAction>
        <CustomAction Id="Script32" Script="jscript" Bitness="always32">var y = 1;</CustomAction>
    </Package>
</Wix>"#;

    let root_arm64 = parser.parse(xml_arm64)?;
    let obj_arm64 = compiler.compile(&root_arm64)?;
    let sec = crate::error::slice_get(&obj_arm64.sections, 0)?;

    let prop_tbl = get_table(sec, "Property");
    crate::check!(prop_tbl.records.iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("ProductPlatform".to_string()))
            && r.get(1) == Some(&FieldValue::String("arm64".to_string()))
    }));
    crate::check!(sec
        .references
        .iter()
        .any(|rf| rf.namespace == "Directory" && rf.id == "ProgramFiles64Folder"));
    crate::check!(sec
        .references
        .iter()
        .any(|rf| rf.namespace == "Directory" && rf.id == "CommonFiles64Folder"));

    let comp_tbl = get_table(sec, "Component");
    crate::check_eq!(
        crate::error::slice_get(&comp_tbl.records, 0)?.get(3),
        Some(&FieldValue::Short(0x0100))
    );
    crate::check_eq!(
        crate::error::slice_get(&comp_tbl.records, 1)?.get(3),
        Some(&FieldValue::Short(0))
    );
    crate::check_eq!(
        crate::error::slice_get(&comp_tbl.records, 2)?.get(3),
        Some(&FieldValue::Short(0x0100))
    );

    let reg_loc_tbl = get_table(sec, "RegLocator");
    crate::check_eq!(
        crate::error::slice_get(&reg_loc_tbl.records, 0)?.get(4),
        Some(&FieldValue::Short(2 | 0x0010))
    );
    crate::check_eq!(
        crate::error::slice_get(&reg_loc_tbl.records, 1)?.get(4),
        Some(&FieldValue::Short(2))
    );

    let ca_tbl = get_table(sec, "CustomAction");
    crate::check_eq!(
        crate::error::slice_get(&ca_tbl.records, 0)?.get(1),
        Some(&FieldValue::Short(6 | 0x0020))
    );
    crate::check_eq!(
        crate::error::slice_get(&ca_tbl.records, 1)?.get(1),
        Some(&FieldValue::Short(5))
    );

    let obj_x86 = Compiler::new()
        .with_architecture(Architecture::X86)
        .compile(&root_arm64)?;
    let sec_x86 = crate::error::slice_get(&obj_x86.sections, 0)?;
    crate::check!(sec_x86
        .references
        .iter()
        .any(|rf| rf.namespace == "Directory" && rf.id == "ProgramFilesFolder"));
    crate::check!(sec_x86
        .references
        .iter()
        .any(|rf| rf.namespace == "Directory" && rf.id == "CommonFilesFolder"));
    Ok(())
}

/// Verifies `<Module>` `ModulePlatform` synthesis and cross-architecture error branches.
#[test]
fn test_compiler_module_platform_and_cross_architecture_errors() -> Result<()> {
    let parser = XmlParser::new();
    let mod_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Module Id="Mod64" Version="1.0.0" Language="1033" Guid="{11111111-2222-3333-4444-555555555555}"><Component Id="ModComp" Guid="*" /></Module></Wix>"#;
    let obj_mod = Compiler::new()
        .with_architecture(Architecture::X64)
        .compile(&parser.parse(mod_xml)?)?;
    crate::check!(
        get_table(crate::error::slice_get(&obj_mod.sections, 0)?, "Property")
            .records
            .iter()
            .any(|r| {
                r.get(0) == Some(&FieldValue::String("ModulePlatform".to_string()))
                    && r.get(1) == Some(&FieldValue::String("x64".to_string()))
            })
    );

    let compiler_x86 = Compiler::new().with_architecture(Architecture::X86);
    let mod_explicit_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Module Id="ModArm" Version="1.0.0" Language="1033" Platform="arm64" Guid="{11111111-2222-3333-4444-555555555555}" /></Wix>"#;
    let obj_mod_exp = compiler_x86.compile(&parser.parse(mod_explicit_xml)?)?;
    crate::check!(get_table(
        crate::error::slice_get(&obj_mod_exp.sections, 0)?,
        "Property"
    )
    .records
    .iter()
    .any(|r| {
        r.get(0) == Some(&FieldValue::String("ModulePlatform".to_string()))
            && r.get(1) == Some(&FieldValue::String("arm64".to_string()))
    }));

    let file_no_asm = r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="A" Version="1.0.0" Manufacturer="M"><Component Id="CNoAsm" Guid="*"><File Id="FNoAsm" Name="plain.dll" Assembly="no" /></Component></Package></Wix>"#;
    crate::check_eq!(
        compiler_x86
            .compile(&parser.parse(file_no_asm)?)?
            .sections
            .len(),
        1
    );

    for bad_xml in [
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="A" Version="1.0.0" Manufacturer="M"><StandardDirectory /></Package></Wix>"#,
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="A" Version="1.0.0" Manufacturer="M"><StandardDirectory Id="" /></Package></Wix>"#,
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="A" Version="1.0.0" Manufacturer="M"><StandardDirectory Id="ProgramFiles6432Folder"><Directory /></StandardDirectory></Package></Wix>"#,
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="A" Version="1.0.0" Manufacturer="M"><Component Id="CBad" Bitness="invalid" /></Package></Wix>"#,
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="A" Version="1.0.0" Manufacturer="M"><RegistrySearch Id="RBad" Root="HKLM" Key="Software\Acme" Bitness="invalid" /></Package></Wix>"#,
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="A" Version="1.0.0" Manufacturer="M"><CustomAction Id="CABad" Script="vbscript" Bitness="invalid" /></Package></Wix>"#,
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="A" Version="1.0.0" Manufacturer="M" InstallerPlatform="invalid_arch" /></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="*" Name="A" Language="1033" Version="1.0.0" Manufacturer="M"><Package Platform="invalid_arch" /></Product></Wix>"#,
    ] {
        crate::check!(
            compiler_x86.compile(&parser.parse(bad_xml)?).is_err(),
            "{bad_xml}"
        );
    }
    Ok(())
}
