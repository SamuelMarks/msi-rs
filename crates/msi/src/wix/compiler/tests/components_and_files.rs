//! `<Directory>`, `<Component>`, `<File>`, `<Media>`, `<Shortcut>`, `<Environment>`, and `<Feature>` tests.

use super::super::media_payload::compile_posix_element;
use super::super::{format_msi_filename, Compiler};
use super::{get_table, into_vec};
use crate::database::tables::core::{ComponentRow, FileRow};
use crate::database::tables::record::FieldValue;
use crate::error::Result;
use crate::wix::wixobj::{IntermediateSection, Reference, SectionType, Symbol};
use crate::wix::xml::XmlParser;
use std::collections::{HashMap, HashSet};

/// Verifies `<MajorUpgrade>`, `<Upgrade>`, `<RegistryKey>`, `<Shortcut>`, `<Service*>`, and POSIX elements.
#[test]
fn test_compiler_extended_elements() {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi" xmlns:posix="http://schemas.msi-rs.org/wix/posix/v1">
    <Product Id="{12345678-1234-1234-1234-1234567890AB}" Name="ExtendedApp" Version="1.0.0" Manufacturer="Acme">
        <Package Description="Installer" />
        <MajorUpgrade />
        <Upgrade Id="{87654321-4321-4321-4321-BA0987654321}">
            <UpgradeVersion Minimum="1.0.0" Maximum="2.0.0" Property="OLDVERSIONFOUND" />
        </Upgrade>
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="ExtComp" Guid="{22222222-2222-2222-2222-222222222222}">
                <File Id="AppBinary" Source="bin/app" />
                <RegistryKey Root="HKLM" Key="Software\Acme\App">
                    <RegistryValue Id="RegVal1" Name="Installed" Value="1" Type="integer" />
                </RegistryKey>
                <RegistryValue Id="StandaloneVal" Root="HKCU" Key="Software\Acme" Name="UserPref" Value="Dark" />
                <Shortcut Id="AppShortcut" Name="Extended App" Target="[#AppBinary]" Directory="ProgramMenuFolder" Description="Launch app" Arguments="--run" />
                <ServiceInstall Id="AppSvc" Name="AppService" DisplayName="Extended Service" Type="ownProcess" Start="auto" ErrorControl="normal" />
                <ServiceControl Id="AppSvcCtrl" Name="AppService" Start="yes" Stop="yes" Remove="yes" />
                <posix:File File="AppBinary" Mode="0o755" Owner="root" Group="wheel" />
                <posix:Symlink Id="AppSymlink" Target="/usr/local/bin/app" LinkDirectory="TARGETDIR" LinkName="app" />
                <posix:Daemon Service="AppSvc" SupervisorType="Systemd" RestartPolicy="always" RunAsUser="appuser" />
                <posix:Acl Id="AppAcl" File="AppBinary" PrincipalType="user" PrincipalName="appuser" Permissions="7" />
                <posix:Desktop Shortcut="AppShortcut" Categories="Utility;Development;" Terminal="no" />
            </Component>
        </Directory>
        <CustomAction Id="CA_Dll" BinaryKey="CustomDll" DllEntry="RunAction" />
        <CustomAction Id="CA_Exe" FileKey="AppBinary" ExeCommand="--init" />
        <CustomAction Id="CA_Prop" Property="INSTALLDIR" Value="/opt/acme" />
        <UI>
            <TextStyle Id="TitleStyle" FaceName="Arial" Size="12" />
            <Dialog Id="WelcomeDlg" Width="370" Height="270" Title="Welcome Wizard">
                <Control Id="NextBtn" Type="PushButton" X="236" Y="243" Width="56" Height="17" Text="Next" />
            </Dialog>
        </UI>
    </Product>
</Wix>
"#;
    let obj = Compiler::new()
        .compile(&XmlParser::new().parse(xml).unwrap_or_default())
        .unwrap_or_default();
    let sec = &obj.sections.first().cloned().unwrap_or_default();

    for (ns, id) in [
        ("Registry", "RegVal1"),
        ("Registry", "StandaloneVal"),
        ("Shortcut", "AppShortcut"),
        ("ServiceInstall", "AppSvc"),
        ("ServiceControl", "AppSvcCtrl"),
        ("CustomAction", "CA_Dll"),
        ("CustomAction", "CA_Exe"),
        ("CustomAction", "CA_Prop"),
        ("Dialog", "WelcomeDlg"),
        ("Control", "WelcomeDlg.NextBtn"),
        ("TextStyle", "TitleStyle"),
        ("Upgrade", "{87654321-4321-4321-4321-BA0987654321}"),
        ("PosixSymlink", "AppSymlink"),
        ("PosixDaemon", "AppSvc"),
        ("PosixAcl", "AppAcl"),
        ("PosixDesktop", "AppShortcut"),
    ] {
        assert!(sec.symbols.contains(&Symbol::new(ns, id)));
    }

    for expected_tbl in [
        "Registry",
        "Shortcut",
        "ServiceInstall",
        "ServiceControl",
        "CustomAction",
        "Dialog",
        "Control",
        "TextStyle",
        "Upgrade",
        "PosixFile",
        "PosixSymlink",
        "PosixDaemon",
        "PosixAcl",
        "PosixDesktop",
    ] {
        assert!(sec.tables.iter().any(|t| t.name == expected_tbl));
    }
}

/// Verifies `ComponentGroup`, `FeatureGroup`, `PackageGroup`, `SetDirectory`, `CreateFolder`, `RemoveFolder`, and `Environment`.
#[test]
fn test_compiler_wix_section11_features() {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{12345678-1234-1234-1234-1234567890AB}" Name="Section11App" Version="1.2.3" Manufacturer="Acme" UpgradeCode="{87654321-4321-4321-4321-BA0987654321}" Language="1033" Codepage="1252" InstallerVersion="500" Compressed="yes" Description="Product Desc" Comments="Product Comm" Keywords="MSI;Test;" Platform="x64">
        <Package Description="Pkg Desc" Comments="Pkg Comm" Keywords="Pkg Kw" Languages="1033" Manufacturer="Pkg Mfg" Platform="x64" SummaryCodepage="1252" InstallerVersion="500" Compressed="yes" />
        <DirectoryRef Id="TARGETDIR">
            <Directory Id="ProgramFilesFolder" Name="PFiles">
                <Directory Id="INSTALLDIR" Name="MyApp" />
            </Directory>
        </DirectoryRef>
        <ComponentGroup Id="ProductComponents" Directory="INSTALLDIR">
            <Component Id="CompWithAutoGuid" Guid="*" Win64="yes" Permanent="yes" NeverOverwrite="yes" Shared="yes" Transitive="yes" UninstallWhenSuperseded="yes" MultiInstance="yes" Location="local">
                <Condition>VersionNT &gt;= 600</Condition>
                <CreateFolder Directory="INSTALLDIR" />
                <RemoveFolder Id="RemInstallDir" Directory="INSTALLDIR" On="both" />
                <Environment Id="EnvPath" Name="PATH" Value="[INSTALLDIR]" Action="set" System="yes" />
                <File Id="AppExe" Name="app.exe" Vital="yes" ReadOnly="yes" Hidden="yes" System="yes" Checksum="yes" Compressed="yes" DefaultSize="4096" DefaultVersion="1.2.3.4" DefaultLanguage="1033" KeyPath="yes" />
            </Component>
        </ComponentGroup>
        <Feature Id="MainFeat" Title="Main Feature" Level="1">
            <ComponentGroupRef Id="ProductComponents" />
        </Feature>
        <FeatureGroup Id="AllFeatures"><FeatureRef Id="MainFeat" /></FeatureGroup>
        <FeatureGroupRef Id="AllFeatures" />
        <PackageGroup Id="PkgGroup" />
        <PackageGroupRef Id="PkgGroup" />
        <SetDirectory Id="INSTALLDIR" Value="[ProgramFilesFolder]MyApp" Sequence="1">
            <Condition>NOT Installed</Condition>
        </SetDirectory>
    </Product>
</Wix>
"#;
    let obj = Compiler::new()
        .compile(&XmlParser::new().parse(xml).unwrap_or_default())
        .unwrap_or_default();
    let sec = &obj.sections.first().cloned().unwrap_or_default();

    for (ns, id) in [
        ("ComponentGroup", "ProductComponents"),
        ("FeatureGroup", "AllFeatures"),
        ("PackageGroup", "PkgGroup"),
        ("CustomAction", "SetDirectory_INSTALLDIR"),
    ] {
        assert!(sec.symbols.contains(&Symbol::new(ns, id)));
    }
    for (ns, id) in [
        ("Directory", "TARGETDIR"),
        ("ComponentGroup", "ProductComponents"),
        ("FeatureGroup", "AllFeatures"),
        ("PackageGroup", "PkgGroup"),
        ("Feature", "MainFeat"),
    ] {
        assert!(sec.references.contains(&Reference::new(ns, id)));
    }

    assert_eq!(get_table(sec, "CreateFolder").records.len(), 1);
    assert_eq!(get_table(sec, "RemoveFile").records.len(), 1);
    assert_eq!(get_table(sec, "Environment").records.len(), 1);

    let comps = into_vec(ComponentRow::from_record(
        &get_table(sec, "Component")
            .records
            .first()
            .cloned()
            .unwrap_or_default(),
    ));
    assert_eq!(comps.len(), 1);
    assert!(comps.first().is_some_and(|v| v.component_id.is_some()));
    assert_ne!(comps.first().map(|v| v.attributes), Some(0));
    assert_eq!(
        comps.first().map(|v| &v.condition),
        Some(&(Some("VersionNT >= 600".to_string())))
    );

    let files = into_vec(FileRow::from_record(
        &get_table(sec, "File")
            .records
            .first()
            .cloned()
            .unwrap_or_default(),
    ));
    assert_eq!(files.len(), 1);
    assert_eq!(files.first().map(|v| &v.file_size), Some(&(4096)));
    assert_eq!(
        files.first().map(|v| &v.version),
        Some(&(Some("1.2.3.4".to_string())))
    );
    assert_eq!(
        files.first().map(|v| &v.language),
        Some(&(Some("1033".to_string())))
    );
}

/// Verifies component/file/feature attribute permutations, POSIX daemon variants, and fallback components.
#[test]
fn test_compiler_features_and_components_branches() {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let xml = format!(
        r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi" xmlns:posix="http://schemas.msi-rs.org/wix/posix/v1">
    <Product Id="{{11111111-1111-1111-1111-111111111111}}" Name="App" Version="1.0.0" Manufacturer="Acme">
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="CompSource" Location="source" />
            <Component Id="CompEither" Location="either" />
            <Component Id="CompOtherLoc" Location="unknown" />
            <Component Id="CompEmptyGuid" Guid="" />
            <Component Id="CompQGuid" Guid="?" />
            <Component Id="CompFiles" Guid="{{22222222-2222-2222-2222-222222222222}}">
                <File Id="FileCargo" Source="{manifest_dir}/Cargo.toml" Vital="no" Compressed="no" />
                <File Id="FileWithFontChild" Name="custom.ttf">
                    <Font Title="My Custom Font" />
                    <UnknownChildInFile />
                </File>
                <File Id="FileLong" Name="verylongfilename withspace.longextension" />
                <File Id="FileNoExt" Name="verylongfilenamewithoutanextension" />
                <File Id="FileShortSpace" Name="a b.c" />
                <File Id="FilePlain" Name="test.txt" />
                <CopyFile Id="CopyDestProp" FileId="FilePlain" DestinationProperty="DEST_DIR" />
                <CopyFile Id="CopySrcProp" SourceProperty="SRC_DIR" DestinationProperty="DEST_DIR" Delete="no" />
                <RemoveFile Id="RemInst" Name="*.bak" On="install" />
                <RemoveFile Id="RemUninst" Name="*.old" On="uninstall" />
                <RemoveFile Id="RemDef" Name="*.tmp" />
                <SymbolicLink Id="SymTargPath" TargetPath="/usr/local/bin/link" LinkDirectory="TARGETDIR" LinkName="symlink" />
                <Environment Id="EnvCreate" Name="VAR1" Value="VAL1" System="yes" Action="create" />
                <Environment Id="EnvRemove" Name="VAR2" Value="VAL2" Action="remove" />
                <ServiceInstall Name="SvcShared" Type="shareProcess" Start="demand" ErrorControl="ignore" />
                <ServiceInstall Id="SvcManual" Start="manual" ErrorControl="normal" />
                <ServiceInstall Id="SvcDisabled" Start="disabled" ErrorControl="critical" />
                <ServiceControl Id="SvcCtrlNo" Name="SvcCtrlNo" Start="no" Stop="no" Remove="no" />
                <posix:Daemon Service="SvcLaunchd" SupervisorType="launchd" RestartPolicy="on-failure" />
                <posix:Daemon Service="SvcRcd" SupervisorType="rcd" RestartPolicy="no" />
                <posix:Daemon Service="SvcSmf" SupervisorType="smf" />
                <posix:Desktop Shortcut="S_Yes" Terminal="yes" />
                <posix:Desktop Shortcut="S_True" Terminal="true" />
            </Component>
        </Directory>
        <ComponentGroup Id="CG_NoIds"><ComponentRef /><Component Id="CompInCG_Valid" /><ComponentGroupRef Id="CG_Nested_Valid" /></ComponentGroup>
        <ComponentGroup Id="CG_Nested_Valid" />
        <Feature Id="ParentFeat">
            <ComponentRef /><MergeRef /><Merge Id="ModMerge" /><Condition Level="1" />
            <ComponentGroupRef Id="CG1" />
            <Feature Id="ChildFeat" Display="collapse" InstallDefault="source" />
        </Feature>
        <Feature Id="FeatHidden" Display="hidden" InstallDefault="followParent" />
        <Feature Id="FeatNumericDisplay" Display="3" InstallDefault="local" />
        <Feature Id="FeatAbsentDisallow" Absent="disallow" TypicalDefault="advertise" />
        <Feature Id="FeatDefault" />
    </Product>
</Wix>
"#,
        manifest_dir = env!("CARGO_MANIFEST_DIR")
    );
    let obj = compiler
        .compile(&parser.parse(&xml).unwrap_or_default())
        .unwrap_or_default();
    assert_eq!(obj.sections.len(), 1);

    let fallback_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{11111111-2222-3333-4444-555555555555}" Name="FallbackApp" Version="1.0.0" Manufacturer="Vendor"><File Id="TopFile" Source="test.txt" /><Environment Id="TopEnv" Name="ENV" Value="1" /><RegistryValue Id="TopReg" Key="Software\App" Value="1" /><RemoveFile Id="TopRem" On="install" /></Product></Wix>"#;
    assert_eq!(
        compiler
            .compile(&parser.parse(fallback_xml).unwrap_or_default())
            .unwrap_or_default()
            .sections
            .len(),
        1
    );

    let dummy_node = parser.parse("<posix:UnknownTag />").unwrap_or_default();
    let mut dummy_sec = IntermediateSection::new(SectionType::Product, None);
    let mut dummy_tbls = HashMap::new();
    compile_posix_element(&dummy_node, None, &mut dummy_sec, &mut dummy_tbls);
    assert!(dummy_tbls.is_empty());
}

/// Verifies `<Media>` `CompressionLevel` and `EmbedCab="no"` emit `WixMediaCompression` and `WixExternalMedia`.
#[test]
fn test_compiler_media_compression_level() {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="MediaApp" Version="1.0.0" Manufacturer="Vendor">
        <Package Description="Media Test" />
        <Media Id="1" Cabinet="app.cab" EmbedCab="yes" CompressionLevel="high" />
        <Media Id="2" Cabinet="none.cab" EmbedCab="no" CompressionLevel="none" />
        <Media Id="3" Cabinet="default.cab" />
    </Product>
</Wix>
"#;
    let obj = Compiler::new()
        .compile(&XmlParser::new().parse(xml).unwrap_or_default())
        .unwrap_or_default();
    let sec = &obj.sections.first().cloned().unwrap_or_default();
    let comp_tbl = get_table(sec, "WixMediaCompression");
    assert_eq!(comp_tbl.records.len(), 2);
    assert_eq!(
        comp_tbl.records.first().cloned().unwrap_or_default().get(1),
        Some(&FieldValue::String("high".to_string()))
    );
    assert_eq!(
        comp_tbl.records.get(1).cloned().unwrap_or_default().get(1),
        Some(&FieldValue::String("none".to_string()))
    );
    assert_eq!(get_table(sec, "WixExternalMedia").records.len(), 1);
}

/// Verifies `<Shortcut>` `Show` modes (`normal`, `minimized`, `maximized`) and `<Condition>` launch conditions.
#[test]
fn test_compiler_shortcuts_and_launch_condition() {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="SearchApp" Version="1.0.0" Manufacturer="Vendor">
        <Condition Message="Windows 10 or later is required.">VersionNT &gt;= 603</Condition>
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="INSTALLFOLDER" Name="AppFolder">
                <Component Id="CompApp" Guid="{22222222-3333-4444-5555-666666666666}">
                    <File Id="FileCli" Source="app.exe" KeyPath="yes" />
                    <Shortcut Id="DesktopShortcut" Directory="DesktopFolder" Name="Open edX" Target="[#FileCli]" Arguments="--console" Description="Open edX CLI Management Console" Icon="AppIcon.ico" IconIndex="0" Show="normal" WorkingDirectory="INSTALLFOLDER" />
                    <Shortcut Id="DesktopShortcutMin" Directory="DesktopFolder" Name="Open edX Min" Target="[#FileCli]" Show="minimized" />
                    <Shortcut Id="DesktopShortcutMax" Directory="DesktopFolder" Name="Open edX Max" Target="[#FileCli]" Show="maximized" />
                </Component>
            </Directory>
        </Directory>
    </Product>
</Wix>
"#;
    let obj = Compiler::new()
        .compile(&XmlParser::new().parse(xml).unwrap_or_default())
        .unwrap_or_default();
    let sec = &obj.sections.first().cloned().unwrap_or_default();

    let lc_tbl = get_table(sec, "LaunchCondition");
    assert_eq!(lc_tbl.records.len(), 1);
    assert_eq!(
        lc_tbl.records.first().cloned().unwrap_or_default().get(0),
        Some(&FieldValue::String("VersionNT >= 603".to_string()))
    );

    let sc_tbl = get_table(sec, "Shortcut");
    assert_eq!(sc_tbl.records.len(), 3);
    assert_eq!(
        sc_tbl.records.first().cloned().unwrap_or_default().get(2),
        Some(&FieldValue::String("OPENED~1|Open edX".to_string()))
    );
    assert_eq!(
        sc_tbl.records.first().cloned().unwrap_or_default().get(10),
        Some(&FieldValue::Short(1))
    );
    assert_eq!(
        sc_tbl.records.get(1).cloned().unwrap_or_default().get(10),
        Some(&FieldValue::Short(7))
    );
    assert_eq!(
        sc_tbl.records.get(2).cloned().unwrap_or_default().get(10),
        Some(&FieldValue::Short(3))
    );
}

/// Verifies `<Environment>` `Part` (`last`, `first`, `all`, existing `[~]`) and nested `RegistrySearch` -> `FileSearch`.
#[test]
fn test_compiler_environment_parts_and_python_search() {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="EnvApp" Version="1.0.0" Manufacturer="Vendor">
        <Property Id="PYTHON_EXE">
            <RegistrySearch Id="SearchPython" Root="HKLM" Key="Software\Python\PythonCore\3.11\InstallPath" Type="file" Win64="yes">
                <FileSearch Id="SearchPythonExe" Name="python.exe" MinVersion="3.11.0.0" />
            </RegistrySearch>
        </Property>
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="CompApp" Guid="{22222222-3333-4444-5555-666666666666}">
                <Environment Id="EnvPath" Name="PATH" Value="[INSTALLFOLDER]bin" Part="last" System="yes" Action="set" />
                <Environment Id="EnvRoot" Name="LIBSCRIPT_ROOT_DIR" Value="[INSTALLFOLDER]" Part="all" System="yes" Action="create" />
                <Environment Id="EnvPrepend" Name="CUSTOM_PATH" Value="[INSTALLFOLDER]lib" Part="first" System="no" Action="set" />
                <Environment Id="EnvLastWithTilde" Name="EXISTING_LAST" Value="[~];custom" Part="last" System="no" Action="set" />
                <Environment Id="EnvFirstWithTilde" Name="EXISTING_FIRST" Value="custom;[~]" Part="first" System="no" Action="set" />
            </Component>
        </Directory>
    </Product>
</Wix>
"#;
    let obj = Compiler::new()
        .compile(&XmlParser::new().parse(xml).unwrap_or_default())
        .unwrap_or_default();
    let sec = &obj.sections.first().cloned().unwrap_or_default();

    let env_tbl = get_table(sec, "Environment");
    assert_eq!(env_tbl.records.len(), 5);
    assert_eq!(
        env_tbl.records.first().cloned().unwrap_or_default().get(1),
        Some(&FieldValue::String("*=PATH".to_string()))
    );
    assert_eq!(
        env_tbl.records.first().cloned().unwrap_or_default().get(2),
        Some(&FieldValue::String("[~];[INSTALLFOLDER]bin".to_string()))
    );
    assert_eq!(
        env_tbl.records.get(2).cloned().unwrap_or_default().get(2),
        Some(&FieldValue::String("[INSTALLFOLDER]lib;[~]".to_string()))
    );
    assert_eq!(
        env_tbl.records.get(3).cloned().unwrap_or_default().get(2),
        Some(&FieldValue::String("[~];custom".to_string()))
    );
    assert_eq!(
        env_tbl.records.get(4).cloned().unwrap_or_default().get(2),
        Some(&FieldValue::String("custom;[~]".to_string()))
    );
    assert_eq!(
        get_table(sec, "RegLocator")
            .records
            .first()
            .cloned()
            .unwrap_or_default()
            .get(4),
        Some(&FieldValue::Short(16))
    );
    assert_eq!(get_table(sec, "Signature").records.len(), 1);
}

/// Verifies `<FeatureRef>`, nested `<File>` `<Shortcut>` target synthesis, `<UpgradeVersion>` bitflags, and deterministic IDs.
///
/// # Returns
///
/// `Ok(())` when `FeatureRef` rows, `[#File1]` targets, and collision-free deterministic IDs match.
///
/// # Errors
///
/// Returns [`MsiError`](crate::error::MsiError) if valid XML compilation fails.
#[test]
fn test_feature_ref_nested_shortcuts_and_deterministic_ids() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();

    let feat_wxs = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{11111111-1111-1111-1111-111111111111}"><FeatureRef Id="MainFeature"><ComponentRef Id="Comp1" /><ComponentRef /><ComponentGroupRef Id="CG1" /><MergeRef Id="Mod1" /><Feature Id="SubFeature" /></FeatureRef></Product></Wix>"#;
    let feat_obj = compiler.compile(&parser.parse(feat_wxs)?)?;
    let feat_sec = crate::error::slice_get(&feat_obj.sections, 0)?;
    crate::check_eq!(get_table(feat_sec, "FeatureComponents").records.len(), 1);
    crate::check_eq!(
        get_table(feat_sec, "_FeatureComponentGroupRef")
            .records
            .len(),
        1
    );

    let sc_upg_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="*" Name="ShortcutUpgradeApp" Version="2.0.0" Manufacturer="TestMfg" UpgradeCode="{22222222-2222-2222-2222-222222222222}"><Upgrade Id="{22222222-2222-2222-2222-222222222222}"><UpgradeVersion Minimum="1.0.0" Maximum="2.0.0" IncludeMinimum="no" IncludeMaximum="yes" OnlyDetect="yes" MigrateFeatures="yes" IgnoreRemoveFailure="yes" Property="PREVIOUSVERSIONSINSTALLED" /></Upgrade><Directory Id="TARGETDIR" Name="SourceDir"><Component Id="Comp1" Guid="{33333333-3333-3333-3333-333333333333}"><File Id="File1" Source="main.exe"><Shortcut Id="ScNoTarget" Directory="TARGETDIR" Name="ShortcutNoTarget" /><Shortcut Id="ScWithTarget" Directory="TARGETDIR" Name="ShortcutWithTarget" Target="[#File1]" /></File></Component></Directory></Product></Wix>"#;
    let sc_obj = compiler.compile(&parser.parse(sc_upg_xml)?)?;
    crate::check_eq!(
        crate::error::slice_get(
            &get_table(crate::error::slice_get(&sc_obj.sections, 0)?, "Shortcut").records,
            0
        )?
        .get(4),
        Some(&FieldValue::String("[#File1]".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(
            &get_table(crate::error::slice_get(&sc_obj.sections, 0)?, "Upgrade").records,
            0
        )?
        .get(4),
        Some(&FieldValue::Long(519))
    );

    let det_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{11111111-2222-3333-4444-555555555555}" Name="MultiRegApp" Version="1.0.0" Manufacturer="Vendor"><Directory Id="TARGETDIR" Name="SourceDir"><Component Id="CompMulti" Guid="{22222222-3333-4444-5555-666666666666}"><RegistryKey Root="HKLM" Key="Software\LibScript\MySQL"><RegistryValue Name="Installed" Value="1" /><RegistryValue Name="Variant" Value="online" /><RegistryValue Name="Port" Value="3306" /></RegistryKey><Shortcut Name="App" Target="[TARGETDIR]app.exe" /><ServiceControl Name="MySQLService" Start="install" /></Component></Directory><Property Id="FOUND_EXE"><RegistrySearch Root="HKLM" Key="Software\App" Name="Path"><FileSearch Name="app.exe" /></RegistrySearch></Property><Property Id="FOUND_FILE"><FileSearch Name="direct.exe" /></Property><Property Id="FOUND_DIR"><DirectorySearch Path="C:\App" /></Property><Property Id="FOUND_INI"><IniFileSearch Name="app.ini" Section="Config" Key="Port" /></Property><Property Id="FOUND_COMP"><ComponentSearch Guid="{22222222-3333-4444-5555-666666666666}" /></Property></Product></Wix>"#;
    let det_obj = compiler.compile(&parser.parse(det_xml)?)?;
    let det_sec = crate::error::slice_get(&det_obj.sections, 0)?;
    let reg_ids: HashSet<String> = get_table(det_sec, "Registry")
        .records
        .iter()
        .filter_map(|r| r.fields().first().map(ToString::to_string))
        .collect();
    crate::check_eq!(reg_ids.len(), 3);
    crate::check_eq!(
        format_msi_filename(None, "SHORT~1.SH|already_formatted.sh", &[]),
        "SHORT~1.SH|already_formatted.sh"
    );
    crate::check_eq!(
        format_msi_filename(None, "   +++   .txt", &[]),
        "FILE~1.TXT|   +++   .txt"
    );
    Ok(())
}
