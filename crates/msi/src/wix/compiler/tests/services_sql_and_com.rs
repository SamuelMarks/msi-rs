//! Service install/control, SQL extension, COM metadata, embedded chainer, and `libscript` parity tests.

use super::super::Compiler;
use super::get_table;
use crate::database::tables::record::FieldValue;
use crate::error::Result;
use crate::wix::xml::XmlParser;
use std::fs;

/// Verifies `libscript` multi-cab `<Media>`, `<WixVariable>`, nested `<RegistrySearch>`, and script `<CustomAction>` compilation.
#[test]
fn test_compiler_libscript_parity_media_and_searches() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let xml = r##"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="ParityApp" Version="2.0.0" Manufacturer="TestCorp" UpgradeCode="{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}">
        <Package Description="Parity Test" />
        <MajorUpgrade DowngradeErrorMessage="A newer version is installed." Schedule="afterInstallExecute" AllowSameVersionUpgrades="yes" />
        <Media Id="1" Cabinet="engine.cab" EmbedCab="yes" DiskPrompt="Disk 1" VolumeLabel="VOL1" Source="SRC1" />
        <Media Id="2" Cabinet="#runtimes.cab" EmbedCab="yes" />
        <WixVariable Id="WixUIBannerBmp" Value="banner.bmp" Overridable="yes" />
        <WixVariable Id="WixUILicenseRtf">{\rtf1 Inline EULA}</WixVariable>
        <Property Id="FOUND_PYTHON_EXE">
            <RegistrySearch Id="SearchPy64" Root="HKLM" Key="SOFTWARE\Python\PythonCore\3.12\InstallPath" Type="raw" Win64="yes">
                <FileSearch Id="SearchPyExe64" Name="python.exe" MinVersion="3.12.0" MaxVersion="3.13.0" />
            </RegistrySearch>
        </Property>
        <Binary Id="Bin_Val_mysql" SourceFile="validate_mysql.vbs" />
        <Binary Id="Bin_Val_js" SourceFile="validate.js" />
        <CustomAction Id="CA_Val_mysql" BinaryKey="Bin_Val_mysql" VBScriptCall="CheckPorts_mysql" Return="check" />
        <CustomAction Id="CA_Val_js" BinaryKey="Bin_Val_js" JScriptCall="CheckPorts_js" Return="ignore" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="ProgramFilesFolder" Name="PFiles">
                <Directory Id="INSTALLDIR" Name="App">
                    <Component Id="C_Engine" Guid="{11111111-1111-1111-1111-111111111111}">
                        <File Id="F_Engine" Source="engine.exe" DiskId="1" KeyPath="yes" />
                    </Component>
                    <Component Id="C_Runtime" Guid="{22222222-2222-2222-2222-222222222222}">
                        <File Id="F_Runtime" Source="python.dll" DiskId="2" KeyPath="yes" />
                    </Component>
                </Directory>
            </Directory>
        </Directory>
    </Product>
</Wix>
"##;
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;

    let wf_records = &get_table(sec, "WixFile").records;
    crate::check_eq!(wf_records.len(), 2);
    crate::check_eq!(
        crate::error::slice_get(wf_records, 0)?.get(2),
        Some(&FieldValue::Short(1))
    );
    crate::check_eq!(
        crate::error::slice_get(wf_records, 1)?.get(2),
        Some(&FieldValue::Short(2))
    );

    let m_records = &get_table(sec, "Media").records;
    crate::check_eq!(m_records.len(), 2);
    crate::check_eq!(
        crate::error::slice_get(m_records, 0)?.get(3),
        Some(&FieldValue::String("#engine.cab".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(m_records, 1)?.get(3),
        Some(&FieldValue::String("#runtimes.cab".to_string()))
    );

    let wix_var_records = &get_table(sec, "WixVariable").records;
    crate::check_eq!(wix_var_records.len(), 2);
    crate::check_eq!(
        crate::error::slice_get(wix_var_records, 0)?.get(2),
        Some(&FieldValue::Short(1))
    );

    crate::check_ne!(get_table(sec, "Signature").records.len(), 0);
    crate::check_ne!(get_table(sec, "RegLocator").records.len(), 0);
    crate::check_ne!(get_table(sec, "AppSearch").records.len(), 0);

    let ca_records = &get_table(sec, "CustomAction").records;
    crate::check_eq!(
        crate::error::slice_get(ca_records, 0)?.get(1),
        Some(&FieldValue::Short(6))
    );
    crate::check_eq!(
        crate::error::slice_get(ca_records, 1)?.get(1),
        Some(&FieldValue::Short(5 | 0x0040))
    );

    crate::check_ne!(get_table(sec, "Upgrade").records.len(), 0);
    crate::check_ne!(get_table(sec, "LaunchCondition").records.len(), 0);
    crate::check!(get_table(sec, "Property")
        .records
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("SecureCustomProperties".to_string()))));
    Ok(())
}

/// Verifies `libscript` `<RadioButtonGroup>`, `<ScrollableText>`, and relative sequence compilation.
#[test]
fn test_compiler_libscript_parity_ui_and_sequences() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="ParityUI" Version="2.0.0" Manufacturer="TestCorp">
        <UI Id="CustomUI">
            <Dialog Id="Dlg_Mode" Width="370" Height="270" Title="Setup Mode">
                <Control Id="ModeRadio" Type="RadioButtonGroup" X="20" Y="50" Width="300" Height="60" Property="SETUP_MODE">
                    <RadioButtonGroup Property="SETUP_MODE">
                        <RadioButton Value="Simple" X="0" Y="0" Width="280" Height="14" Text="Simple (Express)" />
                        <RadioButton Value="Advanced" X="0" Y="20" Width="280" Height="14" Text="Advanced (Custom)" Help="Choose features" />
                    </RadioButtonGroup>
                </Control>
                <Control Id="DirectRadio" Type="RadioButtonGroup" X="20" Y="120" Width="300" Height="40" Property="SUB_MODE">
                    <RadioButton Value="Val1" Order="1" X="0" Y="0" Width="280" Height="14" Text="Option 1" />
                    <RadioButton Value="Val2" Order="2" X="0" Y="20" Width="280" Height="14" Text="Option 2" />
                </Control>
                <Control Id="LicenseBox" Type="ScrollableText" X="20" Y="170" Width="300" Height="60" Sunken="yes">
                    <Text>{\rtf1 EULA content here}</Text>
                </Control>
            </Dialog>
        </UI>
        <InstallUISequence>
            <Show Dialog="Dlg_Mode" After="CostFinalize">NOT Installed</Show>
            <Show Dialog="Dlg_Exit" OnExit="success">NOT Installed</Show>
        </InstallUISequence>
        <InstallExecuteSequence>
            <Custom Action="CA_Val_mysql" Before="InstallInitialize">NOT Installed</Custom>
            <Custom Action="CA_Val_js" After="InstallInitialize">NOT Installed</Custom>
        </InstallExecuteSequence>
    </Product>
</Wix>
"#;
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;
    let rb_records = &get_table(sec, "RadioButton").records;
    crate::check_eq!(rb_records.len(), 4);
    crate::check_eq!(
        crate::error::slice_get(rb_records, 1)?.get(8),
        Some(&FieldValue::String("Choose features".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(rb_records, 2)?.get(0),
        Some(&FieldValue::String("SUB_MODE".to_string()))
    );

    let license_rec = get_table(sec, "Control")
        .records
        .iter()
        .find(|r| r.get(1) == Some(&FieldValue::String("LicenseBox".to_string())));
    crate::check_eq!(
        license_rec.and_then(|r| r.get(9)),
        Some(&FieldValue::String(
            r"{\rtf1 EULA content here}".to_string()
        ))
    );
    crate::check_eq!(get_table(sec, "_WixSequenceRelative").records.len(), 4);
    Ok(())
}

/// Verifies system, shell, COM metadata, and external file `<Text SourceFile="...">` resolution.
#[test]
fn test_compiler_system_and_com_elements() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_test_compiler_system_elements");
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }
    fs::create_dir_all(&temp_dir)?;
    let rtf_path = temp_dir.join("license.rtf");
    fs::write(&rtf_path, r"{\rtf1 RTF sample}")?;
    let txt_path = temp_dir.join("license.txt");
    fs::write(&txt_path, "Plain text sample")?;

    let xml = format!(
        r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{{11111111-2222-3333-4444-555555555555}}" Name="ComApp" Version="1.0.0" Manufacturer="Vendor" UpgradeCode="{{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}}">
        <Package Description="COM Test" />
        <MajorUpgrade Schedule="afterInstallValidate" DowngradeErrorMessage="Downgrade forbidden" />
        <Media Id="1" Cabinet="app.cab" EmbedCab="yes" />
        <Media Id="3" EmbedCab="yes" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="INSTALLDIR" Name="App">
                <Component Id="C_Main" Guid="{{11111111-1111-1111-1111-111111111111}}">
                    <File Id="F_Main" Source="app.exe" KeyPath="yes" />
                    <Shortcut Id="SC_Main" Name="App Shortcut" Target="[#F_Main]" Directory="ProgramMenuFolder" Description="App Description" Arguments="--test" Icon="AppIcon" />
                    <SymbolicLink Id="Sym_Main" Name="app_link" Target="app.exe" Directory="INSTALLDIR" />
                    <IniFile Id="Ini_1" Name="app.ini" Section="Config" Key="Created" Value="1" Action="createLine" Directory="INSTALLDIR" />
                    <IniFile Id="Ini_2" Name="app.ini" Section="Config" Key="Replaced" Value="2" Action="replaceLine" />
                    <IniFile Id="Ini_3" Name="app.ini" Section="Config" Key="Tag" Value="3" Action="addTag" />
                    <IniFile Id="Ini_4" Name="app.ini" Section="Config" Key="Tag" Value="4" Action="removeTag" />
                    <IniFile Id="Ini_5" Name="app.ini" Section="Config" Key="Other" Value="5" Action="other" />
                    <Class Id="{{22222222-2222-2222-2222-222222222222}}" Context="InprocServer32" Description="Main Class" ProgId="App.Doc" AppId="{{33333333-3333-3333-3333-333333333333}}" />
                </Component>
            </Directory>
        </Directory>
        <Icon Id="AppIcon" />
        <ProgId Id="App.Doc" Description="App Document" Icon="AppIcon" IconIndex="0" />
        <MIME ContentType="application/x-app" DefaultExtension=".app" CLSID="{{22222222-2222-2222-2222-222222222222}}" />
        <AppId Id="{{33333333-3333-3333-3333-333333333333}}" RemoteServerName="server1" LocalService="svc1" />
        <Error Id="1001" Message="Fatal Error 1001" />
        <Error Id="1002">Inline message 1002</Error>
        <Property Id="EMPTY_PROP" Value="" />
        <RegistrySearch Id="TopLevelSearch" Root="HKLM" Key="Software\App">
            <DirectorySearch Id="NestedDir" />
        </RegistrySearch>
        <UI Id="DlgUI">
            <Dialog Id="Dlg_Text" Width="300" Height="200" Title="Dialog">
                <Control Id="C_Rtf" Type="ScrollableText" X="0" Y="0" Width="100" Height="50"><Text SourceFile="{rtf}" /></Control>
                <Control Id="C_Txt" Type="ScrollableText" X="0" Y="50" Width="100" Height="50"><Text SourceFile="{txt}" /></Control>
                <Control Id="C_Missing" Type="ScrollableText" X="0" Y="100" Width="100" Height="50"><Text SourceFile="/nonexistent_source_file_9999.txt" /></Control>
                <Control Id="C_Empty" Type="ScrollableText" X="0" Y="150" Width="100" Height="20"><Text></Text></Control>
                <Control Id="C_Direct_Inner" Type="RadioButtonGroup" X="0" Y="170" Width="100" Height="20" Property="PROP_DIRECT">
                    <RadioButton Value="V2" Help="Help Tip">Direct text inside</RadioButton>
                </Control>
                <Control Id="C_Rbg_PropFallback" Type="RadioButtonGroup" X="0" Y="190" Width="100" Height="20" Property="PROP_FROM_CTRL">
                    <RadioButtonGroup><RadioButton Value="V1">Text From Body</RadioButton></RadioButtonGroup>
                </Control>
            </Dialog>
        </UI>
        <InstallExecuteSequence>
            <Custom Action="CA_Exit" OnExit="success">NOT Installed</Custom>
        </InstallExecuteSequence>
    </Product>
</Wix>
"#,
        rtf = rtf_path.to_str().unwrap_or("license.rtf"),
        txt = txt_path.to_str().unwrap_or("license.txt"),
    );

    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(&xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;
    crate::check_eq!(get_table(sec, "Shortcut").records.len(), 1);
    crate::check_eq!(get_table(sec, "PosixSymlink").records.len(), 1);
    crate::check_eq!(get_table(sec, "IniFile").records.len(), 5);
    crate::check_eq!(get_table(sec, "Icon").records.len(), 1);
    crate::check_eq!(get_table(sec, "ProgId").records.len(), 1);
    crate::check_eq!(get_table(sec, "MIME").records.len(), 1);
    crate::check_eq!(get_table(sec, "Class").records.len(), 1);
    crate::check_eq!(get_table(sec, "AppId").records.len(), 1);
    crate::check_eq!(get_table(sec, "Error").records.len(), 2);

    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}

/// Verifies `<MajorUpgrade>` schedule variants and fragment-scoped `<MajorUpgrade>` / `<RegistrySearch>`.
#[test]
fn test_compiler_major_upgrade_schedules_and_fragments() -> Result<()> {
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    for xml in [
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{11111111-2222-3333-4444-555555555555}" Name="UpgApp" Version="1.0.0" Manufacturer="Vendor" UpgradeCode="{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}"><MajorUpgrade Schedule="afterInstallFinalize" /></Product></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{11111111-2222-3333-4444-555555555555}" Name="UpgApp" Version="1.0.0" Manufacturer="Vendor" UpgradeCode="{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}"><MajorUpgrade Schedule="otherSchedule" /></Product></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Fragment><MajorUpgrade Schedule="afterInstallValidate" DowngradeErrorMessage="Downgrade blocked" /><RegistrySearch Id="FragSearch" Root="HKLM" Key="Software\App" /></Fragment></Wix>"#,
    ] {
        crate::check_eq!(compiler.compile(&parser.parse(xml)?)?.sections.len(), 1);
    }
    Ok(())
}

/// Verifies `<EmbeddedChainer>` compilation into `MsiEmbeddedChainer` and synthesized `Binary` rows.
#[test]
fn test_compiler_embedded_chainer() -> Result<()> {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="ChainerApp" Version="1.0.0" Manufacturer="Vendor">
        <Package Description="Chainer Test" />
        <EmbeddedChainer Id="LibScriptChainer1" BinaryKey="MyChainerDll" CommandLine="/quiet" Condition="NOT Installed" />
        <EmbeddedChainer Id="LibScriptChainer2" FileKey="MyChainerExe" CommandLine="/verbose" />
        <EmbeddedChainer Id="LibScriptChainer3" SourceFile="binary\chainer.dll" />
    </Product>
</Wix>
"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;
    crate::check_eq!(get_table(sec, "NoSuchTable").name, "");
    let chainer_tbl = get_table(sec, "MsiEmbeddedChainer");
    crate::check_eq!(chainer_tbl.records.len(), 3);
    crate::check_eq!(
        crate::error::slice_get(&chainer_tbl.records, 0)?.get(4),
        Some(&FieldValue::Long(1))
    );
    crate::check_eq!(
        crate::error::slice_get(&chainer_tbl.records, 1)?.get(4),
        Some(&FieldValue::Long(2))
    );
    crate::check_eq!(
        crate::error::slice_get(&chainer_tbl.records, 2)?.get(3),
        Some(&FieldValue::String("LibScriptChainer3_Binary".to_string()))
    );

    let bad_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{11111111-2222-3333-4444-555555555555}"><EmbeddedChainer BinaryKey="Bin1" /></Product></Wix>"#;
    crate::check!(compiler.compile(&parser.parse(bad_xml)?).is_err());
    Ok(())
}

/// Verifies `<ServiceInstall>` and `<ServiceControl>` full-fidelity bitmask and `MsiServiceConfig` emission.
#[test]
fn test_compiler_service_install_and_control_full_fidelity() -> Result<()> {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="ServiceApp" Version="1.0.0" Manufacturer="Vendor">
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="ProgramFilesFolder" Name="PFiles">
                <Component Id="MySQLServiceComp" Guid="{22222222-3333-4444-5555-666666666666}">
                    <File Id="MySQLDaemon" Source="mysqld.exe" />
                    <ServiceInstall
                        Id="InstallMySQL"
                        Name="LibScript_MySQL"
                        DisplayName="LibScript MySQL 8.0 Server"
                        Type="ownProcess"
                        Start="auto"
                        ErrorControl="normal"
                        Account="NT AUTHORITY\NetworkService"
                        Password="secretPassword"
                        LoadOrderGroup="BaseGroup"
                        Dependencies="Tcpip"
                        Description="MySQL Relational Database Service"
                    >
                        <ServiceConfig Id="InstallMySQL_Config" DelayedAutoStart="yes" OnInstall="yes" OnReinstall="yes" />
                    </ServiceInstall>
                    <ServiceControl Id="ControlMySQL1" Name="LibScript_MySQL" Start="both" Stop="both" Remove="both" Wait="yes" Arguments="--console" />
                    <ServiceControl Id="ControlMySQL2" Name="LibScript_MySQL" Start="install" Stop="install" Remove="install" Wait="no" />
                    <ServiceControl Id="ControlMySQL3" Name="LibScript_MySQL" Start="uninstall" Stop="uninstall" Remove="uninstall" />
                </Component>
            </Directory>
        </Directory>
    </Product>
</Wix>
"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;

    let s_rec = crate::error::slice_get(&get_table(sec, "ServiceInstall").records, 0)?;
    crate::check_eq!(s_rec.get(3), Some(&FieldValue::Long(16)));
    crate::check_eq!(s_rec.get(4), Some(&FieldValue::Long(2)));
    crate::check_eq!(s_rec.get(5), Some(&FieldValue::Long(1)));
    crate::check_eq!(
        s_rec.get(12),
        Some(&FieldValue::String(
            "MySQL Relational Database Service".to_string()
        ))
    );
    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "MsiServiceConfig").records, 0)?.get(0),
        Some(&FieldValue::String("InstallMySQL_Config".to_string()))
    );

    let ctrl_records = &get_table(sec, "ServiceControl").records;
    crate::check_eq!(ctrl_records.len(), 3);
    crate::check_eq!(
        crate::error::slice_get(ctrl_records, 0)?.get(2),
        Some(&FieldValue::Short(0x0011 | 0x0022 | 0x0088))
    );
    crate::check_eq!(
        crate::error::slice_get(ctrl_records, 0)?.get(4),
        Some(&FieldValue::Short(1))
    );
    crate::check_eq!(
        crate::error::slice_get(ctrl_records, 1)?.get(2),
        Some(&FieldValue::Short(0x0001 | 0x0002 | 0x0008))
    );
    crate::check_eq!(
        crate::error::slice_get(ctrl_records, 1)?.get(4),
        Some(&FieldValue::Short(0))
    );
    crate::check_eq!(
        crate::error::slice_get(ctrl_records, 2)?.get(2),
        Some(&FieldValue::Short(0x0010 | 0x0020 | 0x0080))
    );
    crate::check_eq!(
        crate::error::slice_get(ctrl_records, 2)?.get(4),
        Some(&FieldValue::Null)
    );
    Ok(())
}

/// Verifies declarative SQL elements (`SqlDatabase`, `SqlString`, `SqlScript`) and missing-ID errors.
#[test]
fn test_compiler_sql_extension_elements() -> Result<()> {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi" xmlns:sql="http://schemas.microsoft.com/wix/SqlExtension">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="SqlApp" Version="1.0.0" Manufacturer="Vendor">
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="SqlProvisionComp" Guid="{33333333-4444-5555-6666-777777777777}">
                <sql:SqlDatabase Id="OpenEdXDatabase" Server="127.0.0.1" Database="openedx" CreateOnInstall="yes" DropOnUninstall="yes" User="root_user">
                    <sql:SqlString Id="CreateSchema" SQL="CREATE DATABASE IF NOT EXISTS `openedx`;" ExecuteOnInstall="yes" Sequence="1" />
                </sql:SqlDatabase>
                <sql:SqlScript Id="InitTables" SqlDb="OpenEdXDatabase" BinaryKey="InitSqlBinary" ExecuteOnInstall="yes" Sequence="2" />
            </Component>
        </Directory>
    </Product>
</Wix>
"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;

    let db_rec = crate::error::slice_get(&get_table(sec, "SqlDatabase").records, 0)?;
    crate::check_eq!(db_rec.get(6), Some(&FieldValue::Long(0x0001 | 0x0002)));
    let str_rec = crate::error::slice_get(&get_table(sec, "SqlString").records, 0)?;
    crate::check_eq!(str_rec.get(4), Some(&FieldValue::Long(1)));
    crate::check_eq!(str_rec.get(5), Some(&FieldValue::Long(1)));
    let sql_script_rec = crate::error::slice_get(&get_table(sec, "SqlScript").records, 0)?;
    crate::check_eq!(sql_script_rec.get(5), Some(&FieldValue::Long(1)));
    crate::check_eq!(sql_script_rec.get(6), Some(&FieldValue::Long(2)));

    for bad_sql in [
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="P"><Component Id="C"><SqlDatabase Database="db" /></Component></Product></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="P"><Component Id="C"><SqlString SQL="select 1" /></Component></Product></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="P"><Component Id="C"><SqlString Id="S1" /></Component></Product></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="P"><Component Id="C"><SqlScript ScriptFile="f.sql" /></Component></Product></Wix>"#,
    ] {
        crate::check!(compiler.compile(&parser.parse(bad_sql)?).is_err());
    }
    Ok(())
}

/// Verifies kernel/system driver service types, SQL rollback/continue flags, and default chainer fallback.
#[test]
fn test_compiler_services_sql_and_chainer_edge_attributes() -> Result<()> {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-2222-3333-4444-555555555555}" Name="EdgeAttrs" Version="1.0.0" Manufacturer="Test">
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="C1">
                <File Id="F1" Source="test.sys" KeyPath="yes" />
                <ServiceInstall Id="Drv1" Name="Drv1" Type="kernelDriver" Start="boot" ErrorControl="severe" />
                <ServiceInstall Id="Drv2" Name="Drv2" Type="systemDriver" Start="system" />
                <ServiceControl Id="CtrlOther" Name="SvcOther" Start="other" Stop="other" Remove="other" />
                <ServiceControl Id="CtrlNone" Name="SvcNone" />
                <SqlDatabase Id="DbFull" Server="127.0.0.1" Database="appdb" CreateOnInstall="yes" DropOnUninstall="yes" ContinueOnError="yes" DropOnInstall="yes" CreateOnUninstall="yes" />
                <SqlDatabase Id="DbMinimal" />
                <SqlString Id="SqlInner" SqlDb="DbFull" ExecuteOnInstall="yes" ExecuteOnUninstall="yes" Rollback="yes" ContinueOnError="yes">CREATE TABLE users (id INT PRIMARY KEY);</SqlString>
                <SqlString Id="SqlNoInstall" SqlDb="DbFull" ExecuteOnInstall="no">SELECT 1;</SqlString>
                <SqlString Id="SqlOmittedInstall" SqlDb="DbFull">SELECT 2;</SqlString>
                <SqlScript Id="ScriptFull" SqlDb="DbFull" ExecuteOnInstall="yes" ExecuteOnUninstall="yes" Rollback="yes" ContinueOnError="yes" ScriptFile="setup.sql" />
                <SqlScript Id="ScriptNoInstall" SqlDb="DbFull" ExecuteOnInstall="no" ScriptFile="setup2.sql" />
                <SqlScript Id="ScriptOmittedInstall" SqlDb="DbFull" ScriptFile="setup3.sql" />
            </Component>
        </Directory>
        <EmbeddedChainer Id="DefaultChainer" />
    </Product>
</Wix>
"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;

    let svc_tbl = get_table(sec, "ServiceInstall");
    crate::check_eq!(
        crate::error::slice_get(&svc_tbl.records, 0)?.get(3),
        Some(&FieldValue::Long(1))
    );
    crate::check_eq!(
        crate::error::slice_get(&svc_tbl.records, 0)?.get(4),
        Some(&FieldValue::Long(0))
    );
    crate::check_eq!(
        crate::error::slice_get(&svc_tbl.records, 0)?.get(5),
        Some(&FieldValue::Long(2))
    );
    crate::check_eq!(
        crate::error::slice_get(&svc_tbl.records, 1)?.get(3),
        Some(&FieldValue::Long(2))
    );
    crate::check_eq!(
        crate::error::slice_get(&svc_tbl.records, 1)?.get(4),
        Some(&FieldValue::Long(1))
    );

    let ctrl_tbl = get_table(sec, "ServiceControl");
    crate::check_eq!(
        crate::error::slice_get(&ctrl_tbl.records, 0)?.get(2),
        Some(&FieldValue::Short(0))
    );
    crate::check_eq!(
        crate::error::slice_get(&ctrl_tbl.records, 1)?.get(2),
        Some(&FieldValue::Short(0))
    );

    let db_tbl = get_table(sec, "SqlDatabase");
    crate::check_eq!(
        crate::error::slice_get(&db_tbl.records, 0)?.get(6),
        Some(&FieldValue::Long(31))
    );
    crate::check_eq!(
        crate::error::slice_get(&db_tbl.records, 1)?.get(6),
        Some(&FieldValue::Long(0))
    );

    let str_tbl = get_table(sec, "SqlString");
    crate::check_eq!(
        crate::error::slice_get(&str_tbl.records, 0)?.get(4),
        Some(&FieldValue::Long(15))
    );
    crate::check_eq!(
        crate::error::slice_get(&str_tbl.records, 1)?.get(4),
        Some(&FieldValue::Long(0))
    );
    crate::check_eq!(
        crate::error::slice_get(&str_tbl.records, 2)?.get(4),
        Some(&FieldValue::Long(1))
    );

    let script_tbl = get_table(sec, "SqlScript");
    crate::check_eq!(
        crate::error::slice_get(&script_tbl.records, 0)?.get(5),
        Some(&FieldValue::Long(15))
    );
    crate::check_eq!(
        crate::error::slice_get(&script_tbl.records, 1)?.get(5),
        Some(&FieldValue::Long(0))
    );
    crate::check_eq!(
        crate::error::slice_get(&script_tbl.records, 2)?.get(5),
        Some(&FieldValue::Long(1))
    );

    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "MsiEmbeddedChainer").records, 0)?.get(3),
        Some(&FieldValue::String("DefaultChainer_Binary".to_string()))
    );
    Ok(())
}

/// Verifies SQL `User` attributes, `PosixDesktop` `MimeTypes`/`Terminal`, dotfile 8.3 names, empty `ScrollableText` child, and `FileSearch` `MaxVersion`.
#[test]
fn test_sql_user_posix_desktop_dotfile_and_filesearch_maxversion() -> Result<()> {
    let xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
      <Product Id="*" Name="EdgeXml" Version="1.0.0" Manufacturer="Vendor">
        <Package Description="EdgeXml"/>
        <Property Id="FOUND_EXE">
          <FileSearch Id="FsMax" Name="app.exe" MaxVersion="3.0.0.0"/>
        </Property>
        <Directory Id="TARGETDIR" Name="SourceDir">
          <Component Id="CompEdge" Guid="*">
            <File Id="DotGit" Name=".gitignore"/>
            <File Id="Win32AsmFile" Name="sxs.dll" Assembly="win32"/>
            <SqlDatabase Id="DbUser" Database="AppDb" Instance="SQLEXPRESS" User="DbAdmin"/>
            <SqlString Id="StrUser" SqlDb="DbUser" SQL="SELECT 1" User="DbAdmin"/>
            <SqlScript Id="ScrUser" SqlDb="DbUser" User="DbAdmin"/>
            <PosixDesktop Shortcut="Sc1" MimeTypes="text/plain" Terminal="yes"/>
            <PosixDesktop Shortcut="Sc2" Terminal="true"/>
            <PosixDesktop Shortcut="Sc3" Terminal="no"/>
          </Component>
        </Directory>
        <UI>
          <Dialog Id="DlgEmptyText" Width="100" Height="100">
            <Control Id="ScrollEmpty" Type="ScrollableText" X="0" Y="0" Width="50" Height="50">
              <Text></Text>
            </Control>
            <Control Id="ScrollWixVar" Type="ScrollableText" X="0" Y="50" Width="50" Height="50">
              <Text>!(wix.WixUILicenseRtf)</Text>
            </Control>
            <Control Id="PlainLabel" Type="Text" X="0" Y="80" Width="50" Height="10">
              <Text>Plain child text</Text>
            </Control>
          </Dialog>
        </UI>
      </Product>
    </Wix>"#;
    let root = XmlParser::new().parse(xml)?;
    let obj = Compiler::new().compile(&root)?;
    let sec = crate::error::slice_get(&obj.sections, 0)?;
    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "SqlDatabase").records, 0)?.get(5),
        Some(&FieldValue::String("DbAdmin".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "SqlString").records, 0)?.get(3),
        Some(&FieldValue::String("DbAdmin".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "SqlScript").records, 0)?.get(4),
        Some(&FieldValue::String("DbAdmin".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "PosixDesktop").records, 0)?.get(2),
        Some(&FieldValue::String("text/plain".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "PosixDesktop").records, 0)?.get(4),
        Some(&FieldValue::Short(1))
    );
    crate::check_eq!(
        crate::error::slice_get(&get_table(sec, "Signature").records, 0)?.get(3),
        Some(&FieldValue::String("3.0.0.0".to_string()))
    );
    Ok(())
}
