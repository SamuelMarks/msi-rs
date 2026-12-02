//! UI dialog/control, `AppSearch` locator, custom action, and sequence compilation tests.

use super::super::ui_controls::compile_dialog;
use super::super::{format_msi_filename, Compiler};
use super::get_table;
use crate::database::tables::record::FieldValue;
use crate::error::Result;
use crate::wix::wixobj::{IntermediateSection, Reference, SectionType, Symbol};
use crate::wix::xml::{XmlNode, XmlParser};
use std::collections::HashMap;
use std::fs;

/// Fixture WXS exercising extended `<Product>` COM, locator, file-op, and UI tags.
const EXTENDED_PRODUCT_WXS: &str = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi" xmlns:util="http://schemas.microsoft.com/wix/UtilExtension">
    <Product Id="{11111111-1111-1111-1111-111111111111}" Name="Sec11App" Version="1.0.0" Manufacturer="Acme">
        <Package Description="Test" />
        <Symbol Name="PublishedSym" Namespace="Export" />
        <MediaTemplate CabinetTemplate="cab{0}.cab" DiskPrompt="Disk 1" />
        <PropertyRef Id="EXISTING_PROP" />
        <Property Id="SECURE_PROP" Value="Secret" Secure="yes" />
        <SetProperty Id="CONFIG_DIR" Value="C:\App" Before="CostInitialize" Sequence="800" Condition="NOT Installed" />
        <Launch Message="OS unsupported" Condition="VersionNT &gt;= 600" />
        <Directory Id="TARGETDIR" Name="SourceDir" ShortName="SRCDIR">
            <Component Id="C1" Guid="*">
                <File Id="F1" Source="main.exe" ShortName="MAIN~1.EXE" Vital="yes" ReadOnly="yes" Hidden="yes" System="yes" Checksum="yes" Compressed="yes">
                    <Font Title="MainFont" />
                </File>
                <CopyFile Id="Copy1" FileId="F1" DestinationDirectory="TARGETDIR" DestinationName="main_backup.exe" />
                <CopyFile Id="Copy2" SourceName="temp.dat" DestinationDirectory="TARGETDIR" DestinationName="temp_dest.dat" Delete="yes" />
                <MoveFile Id="Move1" SourceName="old.log" DestName="new.log" />
                <RemoveFile Id="Rem1" Name="*.tmp" On="both" />
                <SymbolicLink Id="Sym1" Target="/usr/bin/app" Name="app_link" />
                <RemoveRegistryKey Id="RemKey1" Root="HKLM" Key="Software\OldAcme" />
                <RemoveRegistryValue Id="RemVal1" Root="HKCU" Key="Software\Acme" Name="OldVal" />
                <IniFile Id="Ini1" Name="test.ini" Section="General" Key="Port" Value="8080" Action="addLine" Directory="TARGETDIR" />
                <RemoveIniFile Id="RemIni1" Name="test.ini" Section="General" Key="OldPort" Value="OldVal" Directory="TARGETDIR" />
                <util:User Id="AppUser" Name="appuser" />
            </Component>
        </Directory>
        <Feature Id="MainFeat" Title="Main Feature" Display="expand" AllowAdvertise="no" InstallDefault="local" TypicalDefault="advertise" Absent="disallow" ConfigurableDirectory="TARGETDIR">
            <ComponentRef Id="C1" />
            <Condition Level="0">NOT ALLOWED</Condition>
            <MergeRef Id="HelperMod" />
        </Feature>
        <Icon Id="AppIco" SourceFile="icon.ico" />
        <ProgId Id="Acme.Doc" Description="Acme Document" Icon="AppIco" IconIndex="0" />
        <Extension Id="acme" ProgId="Acme.Doc" MIME="application/x-acme">
            <Verb Id="open" Command="Open" Argument="&quot;%1&quot;" Sequence="1" />
        </Extension>
        <MIME ContentType="application/x-acme" DefaultExtension="acme" CLSID="{22222222-2222-2222-2222-222222222222}" />
        <Class Id="{22222222-2222-2222-2222-222222222222}" Context="InprocServer32" Description="Acme Class" ProgId="Acme.Doc" AppId="{33333333-3333-3333-3333-333333333333}" />
        <TypeLib Id="{44444444-4444-4444-4444-444444444444}" Language="1033" Description="Acme TypeLib" Directory="TARGETDIR" />
        <AppId Id="{33333333-3333-3333-3333-333333333333}" Description="Acme AppId" />
        <AppSearch Property="NET_FRAMEWORK" Id="AppSearch1" />
        <RegistrySearch Id="Reg1" Root="HKLM" Key="Software\DotNet" Name="Version" Type="raw" />
        <DirectorySearch Id="Dir1" Path="C:\Windows" Depth="2" />
        <FileSearch Id="File1" Name="kernel32.dll" MinVersion="6.0.0.0" />
        <IniFileSearch Id="IniSearch1" Name="boot.ini" Section="boot loader" Key="timeout" />
        <ComponentSearch Id="CompSearch1" Guid="{55555555-5555-5555-5555-555555555555}" />
        <InstallExecuteSequence>
            <Custom Action="SetCONFIG_DIR" Before="CostInitialize" Sequence="700">NOT Installed</Custom>
        </InstallExecuteSequence>
        <CustomActionRef Id="CA_Ext" />
        <PatchCreation Id="PC1" />
        <UIRef Id="WixUI_InstallDir" />
        <Binary Id="BinHelper" SourceFile="helper.dll" />
        <Binary Id="BinNoSrc" />
        <Billboard Id="BB1" Feature="MainFeat" Action="InstallFiles" Ordering="1" />
        <ProgressText Action="InstallFiles" Template="Copying: [1]">Copying files</ProgressText>
        <Error Id="1001" Message="Fatal error occurred" />
        <UI>
            <Dialog Id="CustomDlg" Width="370" Height="270" Title="Dialog Title">
                <Control Id="Btn" Type="PushButton" X="10" Y="10" Width="50" Height="17" Text="Click">
                    <Publish Event="NewDialog" Value="ExitDlg" Order="1" />
                    <Condition Action="disable">DISABLE_BTN = 1</Condition>
                    <Subscribe Event="SetProgress" Attribute="Progress" />
                </Control>
            </Dialog>
        </UI>
    </Product>
</Wix>
"#;

/// Verifies `<Product>` compilation of extended `WiX` tags, COM tables, locators, and UI events.
#[test]
fn test_compiler_wix_section11_extended_product_tags() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(EXTENDED_PRODUCT_WXS)?)?;
    crate::check_eq!(obj.sections.len(), 1);
    let sec = crate::error::slice_get(&obj.sections, 0)?;
    crate::check!(sec.symbols.contains(&Symbol::new("Export", "PublishedSym")));
    crate::check!(sec
        .references
        .contains(&Reference::new("Property", "EXISTING_PROP")));
    crate::check!(sec
        .references
        .contains(&Reference::new("Module", "HelperMod")));
    crate::check!(sec
        .references
        .contains(&Reference::new("CustomAction", "CA_Ext")));

    let table_names: Vec<&str> = sec.tables.iter().map(|t| t.name.as_str()).collect();
    let expected = [
        "Font",
        "DuplicateFile",
        "MoveFile",
        "RemoveFile",
        "PosixSymlink",
        "RemoveRegistry",
        "IniFile",
        "RemoveIniFile",
        "Icon",
        "ProgId",
        "Extension",
        "Verb",
        "MIME",
        "Class",
        "TypeLib",
        "AppId",
        "AppSearch",
        "RegLocator",
        "DrLocator",
        "Signature",
        "IniLocator",
        "CompLocator",
        "LaunchCondition",
        "PatchPackage",
        "Binary",
        "Billboard",
        "ActionText",
        "Error",
        "ControlEvent",
        "ControlCondition",
        "EventMapping",
        "_util:User",
    ];
    for name in expected {
        crate::check!(table_names.contains(&name), "missing table {name}");
    }
    Ok(())
}

/// Verifies `<Module>` modularization tags (`Configuration`, `Substitution`, `IgnoreModularization`).
#[test]
fn test_compiler_wix_section11_module_modularization_tags() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let mod_xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Module Id="ModConfig" Version="1.0" Language="1033">
        <Configuration Name="ParamA" Format="0" Type="string" DefaultValue="default" Description="Config param" DisplayName="Param A" Attributes="1" />
        <Substitution Table="Property" Row="PROP" Column="Value" Value="[=ParamA]" />
        <IgnoreModularization Name="ActionA" Type="1" />
    </Module>
</Wix>
"#;
    let mod_obj = compiler.compile(&parser.parse(mod_xml)?)?;
    let mod_table_names: Vec<&str> = crate::error::slice_get(&mod_obj.sections, 0)?
        .tables
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    crate::check!(mod_table_names.contains(&"ModuleConfiguration"));
    crate::check!(mod_table_names.contains(&"ModuleSubstitution"));
    crate::check!(mod_table_names.contains(&"ModuleIgnoreModularization"));
    Ok(())
}

/// Verifies `<CustomAction>` execution modes, return modes, and inline script types.
#[test]
fn test_compiler_custom_actions_all_branches() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-1111-1111-1111-111111111111}" Name="App" Version="1.0.0" Manufacturer="Acme">
        <CustomAction Id="CA1" BinaryKey="Bin" ExeCommand="--init" Execute="deferred" Return="ignore" Impersonate="no" />
        <CustomAction Id="CA2" BinaryKey="Bin" DllEntry="RollbackFn" Execute="rollback" Return="asyncWait" />
        <CustomAction Id="CA3" Directory="TARGETDIR" Value="C:\Dir" Execute="commit" Return="asyncNoWait" />
        <CustomAction Id="CA4" Directory="TARGETDIR" ExeCommand="echo 1" Execute="firstSequence" />
        <CustomAction Id="CA5" Script="vbscript" Execute="oncePerProcess">x = 1</CustomAction>
        <CustomAction Id="CA6" Script="jscript">var y = 2;</CustomAction>
        <CustomAction Id="CA7" Error="Fatal err" />
        <CustomAction Id="CA8" Property="CMD_EXE" ExeCommand="/c echo hi" />
    </Product>
</Wix>
"#;
    let obj = compiler.compile(&parser.parse(xml)?)?;
    crate::check_eq!(obj.sections.len(), 1);
    crate::check_eq!(
        get_table(crate::error::slice_get(&obj.sections, 0)?, "CustomAction")
            .records
            .len(),
        8
    );

    let bad_ca_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{11111111-1111-1111-1111-111111111111}" Name="App" Version="1.0.0" Manufacturer="Acme"><CustomAction Id="CA_BAD" /></Product></Wix>"#;
    crate::check!(compiler.compile(&parser.parse(bad_ca_xml)?).is_err());
    Ok(())
}

/// Verifies `AppSearch` locator searches nested under components and standalone products.
#[test]
fn test_compiler_searches_nested_and_types() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-1111-1111-1111-111111111111}" Name="App" Version="1.0.0" Manufacturer="Acme">
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="CompSearches" Guid="{11111111-2222-3333-4444-555555555555}">
                <RegistrySearch Id="RS_Dir" Root="HKLM" Key="Software\Acme" Type="directory" />
                <RegistrySearch Id="RS_File" Root="HKCU" Key="Software\Acme" Type="file" />
                <DirectorySearch Id="DS_Nested" Path="C:\Windows" />
                <FileSearch Id="FS_Nested" Name="target.exe" />
                <IniFileSearch Id="IS_Nested" FileName="setup.ini" Section="General" Key="Opt" Field="1" Type="0" />
                <ComponentSearch Id="CS_Nested" Guid="{11111111-2222-3333-4444-555555555555}" Type="1" />
            </Component>
        </Directory>
    </Product>
</Wix>
"#;
    let obj = compiler.compile(&parser.parse(xml)?)?;
    crate::check_eq!(
        get_table(crate::error::slice_get(&obj.sections, 0)?, "AppSearch")
            .records
            .len(),
        5
    );

    for standalone in [
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{22222222-2222-2222-2222-222222222222}" Name="App2" Version="1.0.0" Manufacturer="Acme"><Directory Id="TARGETDIR"><Component Id="CompIni"><IniFileSearch Id="IS_Alone" FileName="my.ini" Section="S" Key="K" /></Component></Directory></Product></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{33333333-3333-3333-3333-333333333333}" Name="App3" Version="1.0.0" Manufacturer="Acme"><Directory Id="TARGETDIR"><Component Id="CompSearchOnly"><ComponentSearch Id="CS_Alone" Guid="{11111111-2222-3333-4444-555555555555}" /></Component></Directory></Product></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{44444444-4444-4444-4444-444444444444}" Name="App4" Version="1.0.0" Manufacturer="Acme"><Directory Id="TARGETDIR"><Component Id="CompFileOnly"><FileSearch Id="FS_Alone" Name="standalone.exe" /></Component></Directory></Product></Wix>"#,
    ] {
        let standalone_obj = compiler.compile(&parser.parse(standalone)?)?;
        crate::check_eq!(standalone_obj.sections.len(), 1);
    }
    Ok(())
}

/// Verifies UI `<Publish>`, `<ControlCondition>`, `<Subscribe>`, and `<Control>` attribute bitflags.
#[test]
fn test_compiler_ui_controls_publish_and_events() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-1111-1111-1111-111111111111}" Name="App" Version="1.0.0" Manufacturer="Acme">
        <UI>
            <Publish Dialog="Dlg1" Control="BtnNext" Event="NewDialog" Value="Dlg2" Order="1">NOT Installed</Publish>
            <Publish Dialog="Dlg1" Control="BtnCancel" Event="EndDialog" Argument="Exit" />
            <Publish Dialog="Dlg1" Control="BtnNext" Property="CUSTOM_PROP" Value="VAL">1</Publish>
            <ControlCondition Dialog="Dlg1" Control="BtnNext" Action="disable" Condition="VersionNT &lt; 600" />
            <ControlCondition Dialog="Dlg1" Control="BtnNext" Action="hide">VersionNT &lt; 500</ControlCondition>
            <ControlCondition Dialog="Dlg1" Control="BtnNext" Action="enable" />
            <Subscribe Dialog="Dlg1" Control="Prog" Event="SetProgress" Attribute="Progress" />
            <Subscribe />
            <Dialog Id="Dlg1" Width="300" Height="200" Title="Dlg1">
                <Control Id="BtnNext" Type="PushButton" X="10" Y="10" Width="50" Height="20">
                    <Publish Event="DoAction" Value="CA1">1</Publish>
                    <Publish Property="_BrowseProperty" Value="INSTALLFOLDER">1</Publish>
                    <Condition Action="enable" />
                    <UnknownControlChild />
                </Control>
                <Control Id="TxtPass" Type="Edit" X="10" Y="40" Width="100" Height="20" Hidden="yes" Disabled="yes" Multiline="yes" Password="yes" NoPrefix="yes" Cancel="yes" Sunken="yes" Default="yes" />
                <Control Id="TxtNorm" Type="Edit" X="10" Y="70" Width="100" Height="20" Hidden="no" Disabled="no" Multiline="no" Password="no" NoPrefix="no" Cancel="no" Sunken="no" Default="no" />
            </Dialog>
        </UI>
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="INSTALLFOLDER" Name="App">
                <Component Id="CmpGuidQuestion" Guid="?"><CreateFolder /></Component>
                <Component Id="CmpGuidStar" Guid="*"><CreateFolder /></Component>
                <Component Id="CmpGuidEmpty" Guid=""><CreateFolder /></Component>
                <Component Id="CmpGuidNone"><CreateFolder /></Component>
            </Directory>
        </Directory>
    </Product>
</Wix>
"#;
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;
    crate::check_eq!(get_table(sec, "ControlEvent").records.len(), 5);
    crate::check_eq!(get_table(sec, "ControlCondition").records.len(), 4);
    crate::check_eq!(get_table(sec, "EventMapping").records.len(), 2);
    Ok(())
}

/// Verifies component/package/feature groups, sequence tables, mock extensions, and fragments.
#[test]
fn test_compiler_groups_sequences_and_helpers() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi" xmlns:mockext="http://schemas.example.com/mockext">
    <Product Id="{11111111-1111-1111-1111-111111111111}" Name="App" Version="1.0.0" Manufacturer="Acme">
        <Symbol Id="SymIdOnly" />
        <Symbol Path="SymPathOnly" />
        <ComponentGroup Id="CG_Outer" Directory="TARGETDIR">
            <ComponentRef Id="CompRef1" />
            <Component Id="CompInCG" Guid="*" />
            <ComponentGroupRef Id="CG_Inner" />
            <UnknownInCG />
        </ComponentGroup>
        <ComponentGroup Id="CG_Inner" />
        <PackageGroup Id="PG1">
            <PackageGroupRef Id="PG2" />
        </PackageGroup>
        <PackageGroup Id="PG2" />
        <FeatureGroup Id="FG1">
            <FeatureGroupRef Id="FG2" />
        </FeatureGroup>
        <FeatureGroup Id="FG2" />
        <FeatureRef Id="FeatRef1" />
        <SetDirectory Id="TARGETDIR" Value="C:\Target" Condition="NOT Installed" />
        <SetDirectory Id="TARGETDIR" Value="C:\Target">
            <Condition>NOT Installed</Condition>
        </SetDirectory>
        <RemoveFolder Id="RemF_Prop" Property="MY_PROP" On="install" />
        <RemoveFolder Id="RemF_Uninst" On="uninstall" />
        <PropertyRef />
        <CustomActionRef />
        <MergeRef />
        <Extension Id="xyz" ContentType="application/x-xyz">
            <UnknownSubElementInExt />
        </Extension>
        <MIME ContentType="application/x-xyz" Extension="xyz" Class="{22222222-2222-2222-2222-222222222222}" />
        <SetProperty Property="SET_PROP" Value="1">
            <Condition>NOT Installed</Condition>
        </SetProperty>
        <Launch />
        <Launch>VersionNT &gt;= 600</Launch>
        <InstallUISequence>
            <Custom Id="ActId" Sequence="100" />
            <Custom Action="ActCond" Sequence="101" Condition="NOT Installed" />
            <Custom Action="ActEmpty" Sequence="102" />
            <Custom Action="ActText" Sequence="103">VersionNT</Custom>
        </InstallUISequence>
        <ProgressText Action="CustomAction1" Template="[1]" />
        <Error Id="2001" />
        <Error Id="2002">Custom error message</Error>
        <Upgrade Id="{11111111-2222-3333-4444-555555555555}">
            <UnknownInUpgrade />
        </Upgrade>
        <RegistryKey Root="HKLM" Key="Software\Test">
            <UnknownInRegKey />
        </RegistryKey>
    </Product>
</Wix>
"#;
    let obj = compiler.compile(&parser.parse(xml)?)?;
    crate::check_eq!(obj.sections.len(), 1);

    let xml_fragments = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Fragment><Package Description="PkgInFrag" /></Fragment>
    <Fragment><Property Id="PropInFrag" Value="1" /></Fragment>
    <Fragment><Upgrade Id="{00000000-1111-2222-3333-444444444444}"><UpgradeVersion Minimum="1.0" Property="UPG" /></Upgrade></Fragment>
    <Fragment><Directory Id="TARGETDIR"><Component Id="C_MoveAlone"><MoveFile Id="MoveAlone" SourceName="a" DestName="b" /></Component></Directory></Fragment>
</Wix>
"#;
    let obj_frag = compiler.compile(&parser.parse(xml_fragments)?)?;
    crate::check_eq!(obj_frag.sections.len(), 4);
    Ok(())
}

/// Verifies `<Dialog>` compilation and automatic detection of first, default, and cancel controls.
#[test]
fn test_compile_dialog_controls_first_default_cancel() -> Result<()> {
    let xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="*" Name="T" Version="1.0" Manufacturer="M" UpgradeCode="{11111111-1111-1111-1111-111111111111}">
        <Package Description="D" />
        <UI>
            <Dialog Id="CustomDlg" Width="370" Height="270" Title="Title">
                <Control Id="NextBtn" Type="PushButton" X="0" Y="0" Width="50" Height="20" Default="yes" />
                <Control Id="CancelBtn" Type="PushButton" X="60" Y="0" Width="50" Height="20" Cancel="yes" />
            </Dialog>
        </UI>
    </Product>
</Wix>"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let dlg_tbl = get_table(crate::error::slice_get(&obj.sections, 0)?, "Dialog");
    crate::check_eq!(dlg_tbl.records.len(), 1);
    let rec = crate::error::slice_get(&dlg_tbl.records, 0)?;
    crate::check_eq!(rec.get(7), Some(&FieldValue::String("NextBtn".to_string())));
    crate::check_eq!(rec.get(8), Some(&FieldValue::String("NextBtn".to_string())));
    crate::check_eq!(
        rec.get(9),
        Some(&FieldValue::String("CancelBtn".to_string()))
    );

    let mut dlg_node = XmlNode {
        tag: "Dialog".to_string(),
        ..Default::default()
    };
    dlg_node
        .attributes
        .insert("Id".to_string(), "DlgNoCtrlId".to_string());
    dlg_node.children.push(XmlNode {
        tag: "Control".to_string(),
        ..Default::default()
    });
    dlg_node.children.push(XmlNode {
        tag: "NonControl".to_string(),
        ..Default::default()
    });
    let mut dialog_sec = IntermediateSection::new(SectionType::Product, Some("Prod".to_string()));
    let mut tables = HashMap::new();
    compile_dialog(&dlg_node, &mut dialog_sec, &mut tables)?;
    crate::check_eq!(
        crate::error::slice_get(&crate::error::map_get(&tables, "Dialog")?.records, 0)?.get(7),
        Some(&FieldValue::String("FirstControl".to_string()))
    );
    Ok(())
}

/// Verifies `<File Source="...">` basename extraction, `Compiler::with_source_dir`, and `ScrollableText` RTF resolution.
#[test]
fn test_file_source_basename_and_scrollable_text_branches() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_test_compiler_src_dir_scroll");
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }
    fs::create_dir_all(&temp_dir)?;
    fs::write(temp_dir.join("rel_lic.rtf"), r"{\rtf1\ansi Relative RTF}")?;
    fs::write(temp_dir.join("rel_lic.txt"), "Relative Plain Text")?;

    let xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="*" Name="T" Version="1.0.0" Manufacturer="M">
        <Package Description="D" SummaryCodepage="1252" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="C1" Guid="{11111111-2222-3333-4444-555555555555}">
                <File Id="F1" Source="a/b/c/my_long_script_name.sh" />
                <File Id="F2" Source="x\y\z\my_long_script_two.sh" />
            </Component>
        </Directory>
        <UI>
            <Dialog Id="D1" Width="370" Height="270" Title="T">
                <Control Id="S1" Type="ScrollableText" X="0" Y="0" Width="100" Height="50"><Text SourceFile="rel_lic.rtf" /></Control>
                <Control Id="S2" Type="ScrollableText" X="0" Y="0" Width="100" Height="50"><Text SourceFile="rel_lic.txt" /></Control>
                <Control Id="S3" Type="ScrollableText" X="0" Y="0" Width="100" Height="50"><Text SourceFile="missing_deferred.txt" /></Control>
                <Control Id="S4" Type="Text" X="0" Y="0" Width="100" Height="50"><Text SourceFile="missing_non_scroll.txt" /></Control>
                <Control Id="S5" Type="ScrollableText" X="0" Y="0" Width="100" Height="50"><Text>Inline Plain License Text</Text></Control>
                <Control Id="S6" Type="ScrollableText" X="0" Y="0" Width="100" Height="50"><Text>{\rtf1 Already RTF}</Text></Control>
                <Control Id="S7" Type="ScrollableText" X="0" Y="0" Width="100" Height="50"><Text>!(wix.WixUILicenseRtf)</Text></Control>
                <Control Id="S8" Type="ScrollableText" X="0" Y="0" Width="100" Height="50" Text="Attr Plain Text" />
                <Control Id="S9" Type="ScrollableText" X="0" Y="0" Width="100" Height="50" Text="{\rtf1 Attr RTF}" />
                <Control Id="S10" Type="ScrollableText" X="0" Y="0" Width="100" Height="50" Text="!(wix.WixUILicenseRtf)" />
                <Control Id="S11" Type="ScrollableText" X="0" Y="0" Width="100" Height="50" Text="!(bindpath.rtf:lic.rtf)" />
                <Control Id="S12" Type="ScrollableText" X="0" Y="0" Width="100" Height="50" Text="" />
            </Dialog>
        </UI>
    </Product>
</Wix>"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new().with_source_dir(&temp_dir);
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;

    crate::check_eq!(
        format_msi_filename(None, "SHORT~1.SH|already_formatted.sh", &[]),
        "SHORT~1.SH|already_formatted.sh"
    );
    crate::check_eq!(
        format_msi_filename(None, "   +++   .txt", &[]),
        "FILE~1.TXT|   +++   .txt"
    );

    let file_tbl = get_table(sec, "File");
    crate::check_eq!(file_tbl.records.len(), 2);
    crate::check_eq!(
        crate::error::slice_get(&file_tbl.records, 0)?.get(2),
        Some(&FieldValue::String(
            "MY_LON~1.SH|my_long_script_name.sh".to_string()
        ))
    );
    crate::check_eq!(
        crate::error::slice_get(&file_tbl.records, 1)?.get(2),
        Some(&FieldValue::String(
            "MY_LON~2.SH|my_long_script_two.sh".to_string()
        ))
    );

    let ctrl_tbl = get_table(sec, "Control");
    crate::check_eq!(ctrl_tbl.records.len(), 12);
    crate::check_eq!(
        crate::error::slice_get(&ctrl_tbl.records, 2)?.get(9),
        Some(&FieldValue::String(
            "!(bindpath.rtf:missing_deferred.txt)".to_string()
        ))
    );
    crate::check_eq!(
        crate::error::slice_get(&ctrl_tbl.records, 3)?.get(9),
        Some(&FieldValue::String("missing_non_scroll.txt".to_string()))
    );
    crate::check!(crate::error::slice_get(&ctrl_tbl.records, 4)?
        .get(9)
        .map(ToString::to_string)
        .unwrap_or_default()
        .starts_with(r"{\rtf1\ansi\ansicpg1252"));
    crate::check!(crate::error::slice_get(&ctrl_tbl.records, 7)?
        .get(9)
        .map(ToString::to_string)
        .unwrap_or_default()
        .starts_with(r"{\rtf1\ansi\ansicpg1252"));

    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}
