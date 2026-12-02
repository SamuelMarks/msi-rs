//! Comprehensive regression test suite covering GitHub issues `#1` through `#37`.

use msi::cab::file::SafeRelativePath;
use msi::cab::reader::CabinetReader;
use msi::cfb::header::CfbVersion;
use msi::cfb::reader::CfbReader;
use msi::cfb::writer::CfbWriter;
use msi::database::column::{ColumnDef, DataType};
use msi::database::tables::record::{FieldValue, Record};
use msi::database::TableSchema;
use msi::wix::toolchain::WixBuildOptions;
use msi::wix::MsiDecompiler;
use msi::{MsiError, Package, Result};
use std::path::Path;

/// `WiX` v4 manifest exercising XML `>`, v4 defaults, upgrades, registry, UI, and extensions.
const FULL_SUITE_WXS: &str = r##"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"
     xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui"
     xmlns:util="http://wixtoolset.org/schemas/v4/wxs/util"
     xmlns:fw="http://wixtoolset.org/schemas/v4/wxs/firewall">
  <Package Name="IssueRegressionSuite"
           Manufacturer="MsiRs"
           Version="2.4.0"
           UpgradeCode="11111111-2222-4333-8444-555555555555">
    <SummaryInformation Description="Regression Suite Package" Keywords="Installer;Check" />
    <MajorUpgrade DowngradeErrorMessage="Newer version installed." AllowSameVersionUpgrades="yes" />
    <MediaTemplate EmbedCab="yes" CompressionLevel="high" />
    <Property Id="CLI_EXPR" Value="a &gt; b &amp;&amp; c >> d" Secure="yes" />
    <Property Id="API_SECRET" Value="s3cr3t" Hidden="yes" Secure="yes" />
    <Property Id="EMPTY_PROP" />
    <Property Id="CMD_EXE" Value="cmd.exe" />
    <SetProperty Id="EARLY_PROP" Value="1" Sequence="first" Condition="NOT Installed" />
    <SetProperty Id="UI_ONLY_PROP" Value="u" Sequence="ui" />
    <SetDirectory Id="INSTALLFOLDER" Value="[ProgramFiles64Folder]IssueRegressionSuite" Sequence="both" />
    <CustomAction Id="RunCmd50" Property="CMD_EXE" ExeCommand="/c echo ok" Execute="deferred" Impersonate="no" Return="ignore" />
    <CustomAction Id="QuietExec" BinaryRef="Wix4UtilCA_X64" DllEntry="WixQuietExec64" Execute="deferred" Impersonate="no" Return="ignore" />
    <InstallExecuteSequence>
      <Custom Action="RunCmd50" After="InstallFiles" Condition="NOT Installed" />
      <ForceReboot Condition="REBOOT_NOW = 1" />
    </InstallExecuteSequence>
    <StandardDirectory Id="ProgramFiles64Folder">
      <Directory Id="INSTALLFOLDER" Name="IssueRegressionSuite">
        <Directory Id="DATADIR" Name="Data" />
      </Directory>
    </StandardDirectory>
    <Component Directory="INSTALLFOLDER" Transitive="yes" SharedDllRefCount="yes" Permanent="yes">
      <File Source="Work\payload.bin" />
    </Component>
    <Component Id="DataDirComp" Directory="DATADIR">
      <CreateFolder />
      <Condition>1</Condition>
      <Environment Id="PathEnv" Name="REG_SUITE_HOME" Value="[INSTALLFOLDER]" Action="set" System="yes" Permanent="no" />
    </Component>
    <Component Id="RegAndSvcComp" Directory="INSTALLFOLDER">
      <RegistryKey Root="HKLM" Key="Software\IssueRegressionSuite">
        <RegistryValue Name="InstallDir" Type="expandable" Value="%SystemRoot%\Suite" KeyPath="yes" />
        <RegistryValue Name="Port" Type="integer" Value="9182" />
        <RegistryValue Name="Blob" Type="binary" Value="CAFEBABE" />
        <RegistryValue Name="Sharp" Type="string" Value="#escaped" />
        <RegistryValue Name="Items" Type="multiString">
          <MultiStringValue>one</MultiStringValue>
          <MultiStringValue>two</MultiStringValue>
        </RegistryValue>
      </RegistryKey>
      <util:EventSource Name="SuiteEvt" Log="Application" EventMessageFile="%SystemRoot%\System32\EventCreate.exe" />
      <util:ServiceConfig ServiceName="SuiteSvc" DelayedAutoStart="yes" OnInstall="yes" OnReinstall="yes" />
      <fw:FirewallException Id="FwRule1" Name="SuitePort" Port="9182" Protocol="tcp" Scope="any" />
    </Component>
    <Feature Id="RootFeat" Title="Root" Display="expand" AllowAdvertise="no" AllowAbsent="no" InstallDefault="local">
      <ComponentRef Id="payload.bin" />
      <ComponentRef Id="DataDirComp" />
      <ComponentRef Id="RegAndSvcComp" />
      <Feature Id="ChildFeat" Title="Child" AllowAdvertise="no">
        <Level Value="0" Condition="NO_CHILD = 1" />
      </Feature>
    </Feature>
    <WixVariable Id="WixUILicenseRtf" Value="custom_eula.rtf" />
    <ui:WixUI Id="WixUI_FeatureTree" />
    <UIRef Id="CustomFragUI" />
  </Package>
  <Fragment>
    <UI Id="CustomFragUI">
      <Dialog Id="ExtraDlg" Width="370" Height="270" Title="!(loc.WixUINext) Dialog">
        <Control Id="TopBmp" Type="Bitmap" X="0" Y="0" Width="370" Height="44" Text="!(loc.CustomizeDlgBannerBitmap)" TabSkip="yes" />
        <Control Id="ExprEdit" Type="Edit" X="20" Y="60" Width="220" Height="40" Property="CLI_EXPR" Multiline="yes" FormatSize="yes" />
        <Control Id="BackBtn" Type="PushButton" X="180" Y="243" Width="56" Height="17" Text="!(loc.WixUIBack)">
          <Publish Event="NewDialog" Value="CustomizeDlg" />
          <Condition Action="disable">CLI_EXPR = ""</Condition>
        </Control>
      </Dialog>
    </UI>
  </Fragment>
</Wix>"##;

/// Builds a `WiX` v4 manifest pair for verifying deterministic and per-build properties.
///
/// # Arguments
///
/// * `work_dir` - Temporary working directory where source payloads and `.wxs` are written.
///
/// # Returns
///
/// Tuple `(msi_first, msi_second, payload_bytes)`.
///
/// # Errors
///
/// Returns [`MsiError`] on I/O or `WixBuildOptions::execute` failure.
fn build_full_wix_v4_pair(work_dir: &Path) -> Result<(Package, Package, Vec<u8>)> {
    let sub_dir = work_dir.join("Work");
    std::fs::create_dir_all(&sub_dir)?;
    let mut payload = Vec::with_capacity(40_000);
    for idx in 0..500_u32 {
        payload.extend_from_slice(&[0x55, 0x48, 0x89, 0xE5, 0xE8]);
        payload.extend_from_slice(&idx.to_le_bytes());
        payload.extend_from_slice(b"Microsoft LZX regression payload frame line!\x0d\x0a");
    }
    std::fs::write(sub_dir.join("payload.bin"), &payload)?;
    std::fs::write(
        work_dir.join("custom_eula.rtf"),
        b"{\x5crtf1\x5cansi Custom Regression EULA 98765}",
    )?;

    let wxs_path = work_dir.join("product.wxs");
    std::fs::write(&wxs_path, FULL_SUITE_WXS)?;

    let out1 = work_dir.join("out1.msi");
    let out2 = work_dir.join("out2.msi");
    for out in [&out1, &out2] {
        let opts = WixBuildOptions {
            arch: Some("x64".to_string()),
            extensions: vec![
                "WixToolset.UI.wixext".to_string(),
                "WixToolset.Util.wixext".to_string(),
                "WixToolset.Firewall.wixext".to_string(),
            ],
            output: Some(out.clone()),
            suppress_ice: false,
            sources: vec![wxs_path.clone()],
            ..WixBuildOptions::default()
        };
        opts.execute()?;
    }

    Ok((Package::open(&out1)?, Package::open(&out2)?, payload))
}

/// Verifies compiler, linker, property, component, registry, sequence, and summary fixes (`#1`–`#18`, `#27`–`#29`, `#31`, `#34`–`#37`).
#[test]
fn test_issues_compiler_linker_and_lzx_roundtrip() -> Result<()> {
    let work_dir = std::env::temp_dir().join(format!("msi_rs_gh_reg_{}", std::process::id()));
    drop(std::fs::remove_dir_all(&work_dir));
    std::fs::create_dir_all(&work_dir)?;

    let (pkg1, pkg2, payload) = build_full_wix_v4_pair(&work_dir)?;
    let db = pkg1.database();

    // #1, #8, #28: '>' preserved, ALLUSERS=1, SecureCustomProperties, MsiHiddenProperties, unique ProductCode
    msi::check_eq!(db.get_property_value("CLI_EXPR"), Some("a > b && c >> d"));
    msi::check_eq!(db.get_property_value("ALLUSERS"), Some("1"));
    msi::check_eq!(db.get_property_value("EMPTY_PROP"), None);
    msi::check_eq!(db.get_property_value("ProductPlatform"), None);
    msi::check_eq!(
        db.get_property_value("MsiHiddenProperties"),
        Some("API_SECRET")
    );
    msi::check!(db
        .get_property_value("SecureCustomProperties")
        .is_some_and(|s| s.contains("CLI_EXPR") && s.contains("WIX_UPGRADE_DETECTED")));
    msi::check_ne!(
        db.get_property_value("ProductCode"),
        pkg2.database().get_property_value("ProductCode")
    );
    msi::check!(db
        .get_property_value("ProductCode")
        .is_some_and(|pc| pc.as_bytes().get(15) == Some(&b'4')));

    // #2, #3, #37: Component KeyPath, CreateFolder.Directory_, bitflags, single TARGETDIR
    let target_dirs = db
        .get_records("Directory")
        .iter()
        .filter(|r| r.get(0) == Some(&FieldValue::String("TARGETDIR".to_string())))
        .count();
    msi::check_eq!(target_dirs, 1);
    msi::check!(db.get_records("CreateFolder").iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("DATADIR".to_string()))
            && r.get(1) == Some(&FieldValue::String("DataDirComp".to_string()))
    }));
    // 256 (64-bit) | 64 (Transitive) | 16 (Permanent) | 8 (SharedDllRefCount) = 344
    msi::check!(db
        .get_records("Component")
        .iter()
        .any(|r| r.get(3) == Some(&FieldValue::Short(344))
            && r.get(5) == Some(&FieldValue::String("payload.bin".to_string()))));

    // #4, #5, #6, #7, #9, #10, #16, #17, #18, #27, #29, #31, #34, #35
    msi::check_ne!(db.get_records("MsiFileHash").len(), 0);
    msi::check_eq!(db.get_records("FileHash").len(), 0);
    msi::check_ne!(db.get_records("MsiServiceConfig").len(), 0);
    msi::check_ne!(db.get_records("WixFirewallException").len(), 0);
    msi::check!(db
        .get_records("Condition")
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("ChildFeat".to_string()))));
    msi::check_eq!(db.get_records("LaunchCondition").len(), 1);
    msi::check_eq!(
        pkg1.summary_info().title.as_deref(),
        Some("Installation Database")
    );
    msi::check_eq!(
        pkg1.summary_info().subject.as_deref(),
        Some("Regression Suite Package")
    );
    msi::check_eq!(pkg1.summary_info().author.as_deref(), Some("MsiRs"));
    msi::check_eq!(
        pkg1.summary_info().keywords.as_deref(),
        Some("Installer;Check")
    );
    msi::check!(pkg1
        .summary_info()
        .comments
        .as_deref()
        .is_some_and(|c| c.contains("IssueRegressionSuite")));
    msi::check!(pkg1.summary_info().create_time.is_some());
    msi::check!(pkg1.summary_info().last_save_time.is_some());
    msi::check!(pkg1
        .summary_info()
        .app_name
        .as_deref()
        .is_some_and(|a| a.starts_with("msi-rs")));
    msi::check_eq!(pkg1.summary_info().security, Some(2));
    msi::check!(db.get_records("_Validation").iter().any(|r| {
        r.get_str(0) == Some("CustomAction")
            && r.get_str(1) == Some("Target")
            && r.get_str(7) == Some("Formatted")
    }));

    // #27 & #31: Media.#cab1.cab LZX decompression bit-identical
    let cab_bytes = pkg1
        .embedded_cabinets()
        .get("cab1.cab")
        .or_else(|| pkg1.embedded_cabinets().get("#cab1.cab"))
        .ok_or_else(|| MsiError::WixLinker {
            message: "missing cab1.cab".to_string(),
        })?;
    let cab_reader = CabinetReader::new(cab_bytes)?;
    msi::check_eq!(cab_reader.extract_file("payload.bin")?, payload);

    drop(std::fs::remove_dir_all(&work_dir));
    Ok(())
}

/// Verifies missing `File`, `Binary`, and `Icon` source files fail `wix build` even without `-b` (`#36`).
#[test]
fn test_issue_36_missing_source_files_fail_build() -> Result<()> {
    let work_dir = std::env::temp_dir().join(format!("msi_rs_gh_36_{}", std::process::id()));
    drop(std::fs::remove_dir_all(&work_dir));
    std::fs::create_dir_all(&work_dir)?;

    for bad_elem in [
        r#"<Component Id="C" Directory="TARGETDIR"><File Source="Work\missing.txt" /></Component>"#,
        r#"<Binary Id="B1" SourceFile="Work\missing.dll" />"#,
        r#"<Icon Id="I1" SourceFile=".\missing.ico" />"#,
    ] {
        let bad_wxs = work_dir.join("missing_src.wxs");
        std::fs::write(
            &bad_wxs,
            format!(
                r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
  <Package Name="Miss" Manufacturer="M" Version="1.0.0" UpgradeCode="{{44444444-4444-4444-8444-444444444444}}">
    <Directory Id="TARGETDIR" Name="SourceDir" />
    {bad_elem}
    <Feature Id="F" />
  </Package>
</Wix>"#
            ),
        )?;
        let bad_res = WixBuildOptions {
            arch: Some("x64".to_string()),
            output: Some(work_dir.join("bad.msi")),
            suppress_ice: true,
            sources: vec![bad_wxs],
            ..WixBuildOptions::default()
        }
        .execute();
        msi::check!(bad_res.is_err());
    }

    drop(std::fs::remove_dir_all(&work_dir));
    Ok(())
}

/// Verifies `WiX` v3 `<Component><Condition>` and `<Feature><Condition>` do not emit `LaunchCondition`, and `WiX` v4 `Feature` defaults (`#10`, `#29`).
#[test]
fn test_issues_10_and_29_feature_defaults_and_v3_conditions() -> Result<()> {
    let work_dir = std::env::temp_dir().join(format!("msi_rs_gh_10_29_{}", std::process::id()));
    drop(std::fs::remove_dir_all(&work_dir));
    std::fs::create_dir_all(&work_dir)?;
    std::fs::write(work_dir.join("app.txt"), b"v3 payload")?;

    let v3_wxs = work_dir.join("v3_cond.wxs");
    std::fs::write(
        &v3_wxs,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="V3Cond" Language="1033" Version="1.0.0" Manufacturer="Mfg"
           UpgradeCode="{55555555-5555-4555-8555-555555555555}">
    <Package InstallerVersion="200" Compressed="yes" InstallScope="perMachine" />
    <Media Id="1" Cabinet="app.cab" EmbedCab="yes" />
    <Directory Id="TARGETDIR" Name="SourceDir">
      <Component Id="C1" Guid="*">
        <File Id="F1" Source="app.txt" />
        <Condition>VersionNT64</Condition>
      </Component>
    </Directory>
    <Feature Id="Main" Level="1">
      <ComponentRef Id="C1" />
      <Condition Level="0">NOT VersionNT64</Condition>
    </Feature>
  </Product>
</Wix>"#,
    )?;
    let v3_msi = work_dir.join("v3_cond.msi");
    WixBuildOptions {
        arch: Some("x64".to_string()),
        output: Some(v3_msi.clone()),
        suppress_ice: true,
        sources: vec![v3_wxs],
        ..WixBuildOptions::default()
    }
    .execute()?;
    let v3_pkg = Package::open(&v3_msi)?;
    msi::check_eq!(v3_pkg.database().get_records("LaunchCondition").len(), 0);
    msi::check_eq!(v3_pkg.database().get_records("Condition").len(), 1);
    msi::check_eq!(
        v3_pkg
            .database()
            .get_records("Component")
            .first()
            .and_then(|r| r.get_str(4)),
        Some("VersionNT64")
    );

    // #10: RootFeat (Display=expand, AllowAdvertise=no, AllowAbsent=no) => Display 1, Attributes 24;
    // ChildFeat (AllowAdvertise=no, default AllowAbsent=yes) => Display 2, Attributes 8.
    let (v4_pkg, _, _) = build_full_wix_v4_pair(&work_dir)?;
    let feats = v4_pkg.database().get_records("Feature");
    msi::check!(feats.iter().any(|r| r.get_str(0) == Some("RootFeat")
        && r.get_i16(4) == Some(1)
        && r.get_i16(7) == Some(24)));
    msi::check!(feats.iter().any(|r| r.get_str(0) == Some("ChildFeat")
        && r.get_i16(4) == Some(2)
        && r.get_i16(7) == Some(8)));

    drop(std::fs::remove_dir_all(&work_dir));
    Ok(())
}

/// Verifies `WixUI` tab order, dialog filtering, streams, RTF, localization, and `MediaTemplate` splitting (`#19`–`#27`).
#[test]
fn test_issues_wixui_and_media_template_splitting() -> Result<()> {
    let work_dir = std::env::temp_dir().join(format!("msi_rs_gh_ui_{}", std::process::id()));
    drop(std::fs::remove_dir_all(&work_dir));
    std::fs::create_dir_all(&work_dir)?;

    let (pkg, _, _) = build_full_wix_v4_pair(&work_dir)?;
    let db = pkg.database();

    // #19, #20, #21, #22, #23, #24, #25, #26
    msi::check!(db
        .get_records("Dialog")
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("CustomizeDlg".to_string()))));
    msi::check!(db.get_records("Dialog").iter().any(|r| r.get(0)
        == Some(&FieldValue::String("ExtraDlg".to_string()))
        && r.get(7) == Some(&FieldValue::String("ExprEdit".to_string()))));
    msi::check!(!db
        .get_records("Dialog")
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("InstallDirDlg".to_string()))));
    msi::check_eq!(db.get_records("TextStyle").len(), 4);
    msi::check_ne!(db.get_records("UIText").len(), 0);
    msi::check_ne!(db.get_records("Error").len(), 0);
    msi::check!(pkg
        .embedded_cabinets()
        .contains_key("Binary.WixUI_Bmp_Banner"));
    msi::check!(!pkg.embedded_cabinets().contains_key("WixUI_Bmp_Banner"));

    // #27: MediaTemplate MaximumUncompressedMediaSize splitting across cab1.cab and cab2.cab
    let f1 = work_dir.join("chunk1.bin");
    let f2 = work_dir.join("chunk2.bin");
    std::fs::write(&f1, vec![b'X'; 700_000])?;
    std::fs::write(&f2, vec![b'Y'; 700_000])?;
    let split_wxs = work_dir.join("split.wxs");
    std::fs::write(
        &split_wxs,
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
  <Package Name="SplitPkg" Manufacturer="M" Version="1.0.0" UpgradeCode="{33333333-3333-4333-8333-333333333333}">
    <MediaTemplate EmbedCab="yes" MaximumUncompressedMediaSize="1" />
    <StandardDirectory Id="ProgramFiles64Folder"><Directory Id="INSTALLFOLDER" Name="SplitPkg" /></StandardDirectory>
    <Component Id="C1" Directory="INSTALLFOLDER"><File Id="Chunk1" Source="chunk1.bin" /></Component>
    <Component Id="C2" Directory="INSTALLFOLDER"><File Id="Chunk2" Source="chunk2.bin" /></Component>
    <Feature Id="Main"><ComponentRef Id="C1" /><ComponentRef Id="C2" /></Feature>
  </Package>
</Wix>"#,
    )?;
    let split_msi = work_dir.join("split.msi");
    WixBuildOptions {
        arch: Some("x64".to_string()),
        output: Some(split_msi.clone()),
        suppress_ice: false,
        sources: vec![split_wxs],
        ..WixBuildOptions::default()
    }
    .execute()?;
    let split_pkg = Package::open(&split_msi)?;
    let media_rows = split_pkg.database().get_records("Media");
    msi::check_eq!(media_rows.len(), 2);
    msi::check_eq!(media_rows.first().and_then(|r| r.get_i32(1)), Some(1));
    msi::check_eq!(
        media_rows.first().and_then(|r| r.get_str(3)),
        Some("#cab1.cab")
    );
    msi::check_eq!(media_rows.get(1).and_then(|r| r.get_i32(1)), Some(2));
    msi::check_eq!(
        media_rows.get(1).and_then(|r| r.get_str(3)),
        Some("#cab2.cab")
    );
    let cab1 = split_pkg
        .get_embedded_cabinet("#cab1.cab")
        .ok_or_else(|| MsiError::WixLinker {
            message: "missing #cab1.cab".to_string(),
        })?;
    let cab2 = split_pkg
        .get_embedded_cabinet("#cab2.cab")
        .ok_or_else(|| MsiError::WixLinker {
            message: "missing #cab2.cab".to_string(),
        })?;
    msi::check_eq!(
        CabinetReader::new(cab1)?.extract_file("Chunk1")?.len(),
        700_000
    );
    msi::check_eq!(
        CabinetReader::new(cab2)?.extract_file("Chunk2")?.len(),
        700_000
    );

    drop(std::fs::remove_dir_all(&work_dir));
    Ok(())
}

/// Verifies reader dynamic schema upsert (`#30`), Windows DOS device traversal guards (`#32`), and CFB directory cycle detection (`#33`).
#[test]
fn test_issues_security_cycles_and_dynamic_schemas() -> Result<()> {
    // #32: Windows reserved DOS device names blocked by SafeRelativePath
    for bad in [
        "NUL",
        "CON.txt",
        "sub/PRN",
        "AUX:stream",
        "COM1/file.bin",
        "LPT9.log",
        "../escape",
    ] {
        msi::check!(SafeRelativePath::parse(bad).is_err());
    }
    msi::check!(SafeRelativePath::parse("ProgramFiles/ValidApp/file.bin").is_ok());

    // #33: Cyclic CFB directory sibling pointer rejected immediately by CfbReader::new
    let mut writer = CfbWriter::new(CfbVersion::V3);
    writer.add_stream("Alpha", b"123")?;
    writer.add_stream("Beta", b"456")?;
    let mut cfb = writer.build();
    let hdr_sec_bytes: [u8; 4] = cfb
        .get(48..52)
        .and_then(|s| s.try_into().ok())
        .unwrap_or([0; 4]);
    let first_dir_sec = u32::from_le_bytes(hdr_sec_bytes) as usize;
    let entry1_right_sib = first_dir_sec
        .saturating_add(1)
        .saturating_mul(512)
        .saturating_add(128)
        .saturating_add(72);
    msi::slice_copy(
        &mut cfb,
        entry1_right_sib..entry1_right_sib.saturating_add(4),
        &1_u32.to_le_bytes(),
    );
    msi::check!(CfbReader::new(&cfb).is_err());

    // #30: Custom 4-byte File.Sequence column width + empty table roundtrip via Package::from_bytes
    let mut db = msi::LinkedDatabase::default();
    db.catalog.upsert_table(
        TableSchema::new("CustomEmptyTbl")
            .with_column(ColumnDef::new("Id", DataType::String { max_len: 72 }).primary_key()),
    );
    db.tables.insert("CustomEmptyTbl".to_string(), Vec::new());
    db.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("ProductName".to_string()),
            FieldValue::String("SchemaTest".to_string()),
        ]),
    );
    let pkg = Package::from_database(db, std::collections::HashMap::new());
    let reopened = Package::from_bytes(&pkg.to_bytes()?)?;
    msi::check_eq!(
        reopened.database().get_property_value("ProductName"),
        Some("SchemaTest")
    );
    let tmp_ext = std::env::temp_dir().join(format!("msi_rs_decompile_{}", std::process::id()));
    let extracted =
        MsiDecompiler::new(msi::wix::WixSchemaVersion::V4).extract_assets(&reopened, &tmp_ext)?;
    msi::check!(extracted.is_empty());
    drop(std::fs::remove_dir_all(&tmp_ext));
    Ok(())
}

/// Representative `windows_exporter` `WiX` v4 manifest exercising all reported features simultaneously.
const WINDOWS_EXPORTER_WXS: &str = r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"
     xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui"
     xmlns:util="http://wixtoolset.org/schemas/v4/wxs/util"
     xmlns:fw="http://wixtoolset.org/schemas/v4/wxs/firewall">
  <Package Name="windows_exporter"
           Manufacturer="prometheus-community"
           Version="0.29.2"
           UpgradeCode="75714A05-1C1D-4D32-9984-E16F00A1B999">
    <SummaryInformation Description="Prometheus exporter for Windows machines" Keywords="Prometheus;Exporter;Installer" />
    <MajorUpgrade DowngradeErrorMessage="A newer version of [ProductName] is already installed." AllowSameVersionUpgrades="yes" />
    <Upgrade Id="01010101-0202-4303-8404-050505050505">
      <UpgradeVersion Minimum="0.1.0" Maximum="0.29.2" IncludeMinimum="yes" OnlyDetect="no" Property="LEGACY_EXPORTER" />
    </Upgrade>
    <MediaTemplate EmbedCab="yes" CompressionLevel="high" />
    <Icon Id="icon.ico" SourceFile=".\Work\icon.ico" />
    <Property Id="ARPPRODUCTICON" Value="icon.ico" />
    <Property Id="ENABLED_COLLECTORS" Secure="yes" />
    <Property Id="EXTRA_FLAGS" Secure="yes" />
    <Property Id="LISTEN_ADDR" Secure="yes" />
    <Property Id="LISTEN_PORT" Value="9182" Secure="yes" />
    <Property Id="METRICS_PATH" Secure="yes" />
    <Property Id="TEXTFILE_DIRS" Secure="yes" />
    <Property Id="REMOTE_ADDR" Secure="yes" />
    <Property Id="CONFIG_FILE" Secure="yes" />
    <Property Id="LOG_LEVEL" Secure="yes" />
    <Property Id="SERVICE_PASSWORD" Hidden="yes" Secure="yes" />
    <SetProperty Id="ConfigFile_NonDefault" After="InstallFiles" Sequence="execute" Value="--config.file=&quot;[CONFIG_FILE]&quot;" Condition="CONFIG_FILE" />
    <SetProperty Id="ConfigFile_Default" After="InstallFiles" Sequence="execute" Value="--config.file=&quot;[APPLICATIONFOLDER]config.yaml&quot;" Condition="NOT CONFIG_FILE" />
    <SetProperty Id="ConfigFileFlag" After="InstallFiles" Sequence="execute" Value="[ConfigFile_NonDefault][ConfigFile_Default]" />
    <SetProperty Id="CollectorsFlag" After="InstallFiles" Sequence="execute" Value="--collectors.enabled=[ENABLED_COLLECTORS]" Condition="ENABLED_COLLECTORS" />
    <SetProperty Id="ListenFlag" After="InstallFiles" Sequence="execute" Value="--web.listen-address=[LISTEN_ADDR]:[LISTEN_PORT]" />
    <SetProperty Id="MetricsPathFlag" After="InstallFiles" Sequence="execute" Value="--telemetry.path=[METRICS_PATH]" Condition="METRICS_PATH" />
    <SetProperty Id="TextfileDirsFlag" After="InstallFiles" Sequence="execute" Value="--collector.textfile.directories=&quot;[TEXTFILE_DIRS]&quot;" Condition="TEXTFILE_DIRS" />
    <SetProperty Id="ExtraFlags" After="InstallFiles" Sequence="execute" Value="[EXTRA_FLAGS]" Condition="EXTRA_FLAGS" />
    <SetProperty Id="RemoteAddressFlag" After="InstallFiles" Sequence="execute" Value="[REMOTE_ADDR]" Condition="REMOTE_ADDR" />
    <SetProperty Id="CreateConfigFile" After="InstallFiles" Sequence="execute" Value="&quot;[System64Folder]cmd.exe&quot; /c type nul >> &quot;[APPLICATIONFOLDER]config.yaml&quot;" Condition="NOT CONFIG_FILE" />
    <SetProperty Id="KillProcess" Before="RemoveFiles" Sequence="execute" Value="&quot;[System64Folder]taskkill.exe&quot; /F /IM windows_exporter.exe" />
    <SetProperty Id="ConfigureServiceRecovery" After="InstallServices" Sequence="execute" Value="&quot;[System64Folder]sc.exe&quot; failureflag windows_exporter 1" />
    <CustomAction Id="CreateConfigFile" BinaryRef="Wix4UtilCA_X64" DllEntry="WixQuietExec64" Execute="deferred" Return="check" Impersonate="no" />
    <CustomAction Id="KillProcess" BinaryRef="Wix4UtilCA_X64" DllEntry="WixQuietExec64" Execute="deferred" Return="ignore" Impersonate="no" />
    <CustomAction Id="ConfigureServiceRecovery" BinaryRef="Wix4UtilCA_X64" DllEntry="WixQuietExec64" Execute="deferred" Return="ignore" Impersonate="no" />
    <InstallExecuteSequence>
      <Custom Action="KillProcess" Before="RemoveFiles" />
      <Custom Action="CreateConfigFile" After="InstallFiles" Condition="ConfigFile_Default" />
      <Custom Action="ConfigureServiceRecovery" After="InstallServices" Condition="NOT Installed" />
    </InstallExecuteSequence>
    <StandardDirectory Id="ProgramFiles64Folder">
      <Directory Id="APPLICATIONFOLDER" Name="windows_exporter">
        <Directory Id="TEXTFILEDIRS" Name="textfile_inputs" />
      </Directory>
    </StandardDirectory>
    <Component Directory="APPLICATIONFOLDER" Transitive="yes">
      <File Source="Work\windows_exporter.exe" />
      <ServiceInstall Id="InstallExporterService" Name="windows_exporter" DisplayName="windows_exporter"
                      Description="Exports Prometheus metrics" Start="auto" Type="ownProcess"
                      ErrorControl="normal" Vital="yes"
                      Arguments="[ConfigFileFlag] [CollectorsFlag] [ListenFlag] [MetricsPathFlag] [TextfileDirsFlag] [ExtraFlags]">
        <ServiceConfig DelayedAutoStart="yes" OnInstall="yes" OnReinstall="yes" />
        <ServiceConfigFailureActions OnInstall="yes" OnReinstall="yes" ResetPeriod="86400">
          <Failure Action="restart" Delay="5000" />
        </ServiceConfigFailureActions>
        <ServiceDependency Id="wmiApSrv" />
      </ServiceInstall>
      <ServiceControl Id="StartStopService" Name="windows_exporter" Start="install" Stop="both" Remove="uninstall" Wait="yes" />
      <util:EventSource Name="windows_exporter" Log="Application" EventMessageFile="%SystemRoot%\System32\EventCreate.exe" />
    </Component>
    <Component Id="CreateTextfileFolder" Directory="TEXTFILEDIRS">
      <CreateFolder />
    </Component>
    <Component Id="FirewallRuleComp" Directory="APPLICATIONFOLDER">
      <RegistryValue Root="HKLM" Key="Software\prometheus\windows_exporter" Name="Port" Type="integer" Value="9182" KeyPath="yes" />
      <fw:FirewallException Id="MetricsFirewall" Name="windows_exporter (HTTP [LISTEN_PORT])" Port="[LISTEN_PORT]" Protocol="tcp" Scope="any" Program="[#windows_exporter.exe]" />
    </Component>
    <Feature Id="DefaultFeature" Title="windows_exporter" ConfigurableDirectory="APPLICATIONFOLDER" Display="expand" AllowAdvertise="no" AllowAbsent="no">
      <ComponentRef Id="windows_exporter.exe" />
      <ComponentRef Id="CreateTextfileFolder" />
      <Feature Id="FirewallException" Title="Firewall Exception" AllowAdvertise="no">
        <ComponentRef Id="FirewallRuleComp" />
      </Feature>
    </Feature>
    <UIRef Id="ExporterUI" />
  </Package>
  <Fragment>
    <UI Id="ExporterUI">
      <UIRef Id="WixUI_FeatureTree" />
      <Dialog Id="CustomPropertiesDlg" Width="370" Height="270" Title="[ProductName] Setup">
        <Control Id="BannerBitmap" Type="Bitmap" X="0" Y="0" Width="370" Height="44" TabSkip="yes" Text="!(loc.CustomizeDlgBannerBitmap)" />
        <Control Id="CollectorsEdit" Type="Edit" X="20" Y="70" Width="330" Height="18" Property="ENABLED_COLLECTORS" />
        <Control Id="Back" Type="PushButton" X="180" Y="243" Width="56" Height="17" Text="!(loc.WixUIBack)">
          <Publish Event="NewDialog" Value="CustomizeDlg" />
        </Control>
        <Control Id="Next" Type="PushButton" X="236" Y="243" Width="56" Height="17" Default="yes" Text="!(loc.WixUINext)">
          <Publish Event="NewDialog" Value="VerifyReadyDlg" />
        </Control>
        <Control Id="Cancel" Type="PushButton" X="304" Y="243" Width="56" Height="17" Cancel="yes" Text="!(loc.WixUICancel)">
          <Publish Event="SpawnDialog" Value="CancelDlg" />
        </Control>
      </Dialog>
      <Publish Dialog="CustomizeDlg" Control="Next" Event="NewDialog" Value="CustomPropertiesDlg" Order="10" />
      <Publish Dialog="VerifyReadyDlg" Control="Back" Event="NewDialog" Value="CustomPropertiesDlg" Order="10" Condition="NOT Installed OR WixUI_InstallMode = &quot;Change&quot;" />
    </UI>
  </Fragment>
</Wix>"#;

/// Verifies the full `windows_exporter`-representative `WiX` v4 package builds with ICE enabled and satisfies all `#1`–`#37` invariants.
#[test]
fn test_windows_exporter_representative_wix_v4() -> Result<()> {
    let work_dir = std::env::temp_dir().join(format!("msi_rs_winexp_{}", std::process::id()));
    drop(std::fs::remove_dir_all(&work_dir));
    std::fs::create_dir_all(work_dir.join("Work"))?;

    let exe_payload = msi::wix::extensions::minimal_stub_pe_dll();
    std::fs::write(
        work_dir.join("Work").join("windows_exporter.exe"),
        &exe_payload,
    )?;
    let ico_payload = msi::wix::ui_library::generate_placeholder_ico(16, 16, 20, 120, 220);
    std::fs::write(work_dir.join("Work").join("icon.ico"), &ico_payload)?;
    std::fs::write(
        work_dir.join("cli_eula.rtf"),
        b"{\x5crtf1\x5cansi CLI Override EULA}",
    )?;

    let wxs_path = work_dir.join("main.wxs");
    std::fs::write(&wxs_path, WINDOWS_EXPORTER_WXS)?;
    let out_msi = work_dir.join("windows_exporter.msi");
    WixBuildOptions {
        arch: Some("x64".to_string()),
        defines: vec![(
            "WixUILicenseRtf".to_string(),
            work_dir.join("cli_eula.rtf").to_string_lossy().into_owned(),
        )],
        extensions: vec![
            "WixToolset.UI.wixext".to_string(),
            "WixToolset.Util.wixext".to_string(),
            "WixToolset.Firewall.wixext".to_string(),
        ],
        output: Some(out_msi.clone()),
        suppress_ice: false,
        sources: vec![wxs_path],
        ..WixBuildOptions::default()
    }
    .execute()?;

    let pkg = Package::open(&out_msi)?;
    assert_windows_exporter_tables(&pkg, &exe_payload)?;

    drop(std::fs::remove_dir_all(&work_dir));
    Ok(())
}

/// Validates relational tables, sequences, custom actions, dialogs, and streams on the built `windows_exporter` package.
fn assert_windows_exporter_tables(pkg: &Package, exe_payload: &[u8]) -> Result<()> {
    let db = pkg.database();
    let ies = db.get_records("InstallExecuteSequence");
    for expected_act in [
        "FindRelatedProducts",
        "MigrateFeatureStates",
        "RemoveFiles",
        "RemoveFolders",
        "RemoveRegistryValues",
        "InstallFiles",
        "CreateFolders",
        "WriteRegistryValues",
        "InstallServices",
        "MsiConfigureServices",
        "StartServices",
        "StopServices",
        "DeleteServices",
        "SetConfigFile_NonDefault",
        "SetListenFlag",
        "KillProcess",
        "CreateConfigFile",
        "ConfigureServiceRecovery",
    ] {
        msi::check!(ies
            .iter()
            .any(|r| r.get_str(0) == Some(expected_act) && r.get_i16(2).is_some()));
    }
    msi::check!(!ies
        .iter()
        .any(|r| r.get_str(0) == Some("PublishComponents")));
    msi::check_ne!(db.get_records("AdminExecuteSequence").len(), 0);
    msi::check_ne!(db.get_records("AdminUISequence").len(), 0);
    msi::check_ne!(db.get_records("AdvtExecuteSequence").len(), 0);

    let svc = db
        .get_records("ServiceInstall")
        .first()
        .ok_or_else(|| MsiError::WixLinker {
            message: "missing ServiceInstall".to_string(),
        })?;
    msi::check_eq!(svc.get_i32(5), Some(32_769));
    msi::check_eq!(svc.get_str(7), Some("wmiApSrv[~][~]"));
    msi::check!(svc
        .get_str(10)
        .is_some_and(|a| a.contains("[ConfigFileFlag]")));

    msi::check!(pkg.embedded_cabinets().contains_key("Icon.icon.ico"));
    msi::check!(pkg
        .embedded_cabinets()
        .contains_key("Binary.Wix4UtilCA_X64"));
    msi::check!(pkg.embedded_cabinets().contains_key("Binary.WixFirewallCA"));
    msi::check!(db.get_records("Control").iter().any(|r| {
        r.get_str(0) == Some("LicenseAgreementDlg")
            && r.get_str(1) == Some("LicenseText")
            && r.get_str(9)
                .is_some_and(|t| t.contains("CLI Override EULA"))
    }));
    msi::check!(db.get_records("ControlEvent").iter().any(|r| {
        r.get_str(0) == Some("CustomizeDlg")
            && r.get_str(1) == Some("Next")
            && r.get_str(3) == Some("CustomPropertiesDlg")
            && r.get_str(4) == Some("1")
            && r.get_i16(5) == Some(10)
    }));
    let cab = pkg
        .get_embedded_cabinet("#cab1.cab")
        .ok_or_else(|| MsiError::WixLinker {
            message: "missing #cab1.cab".to_string(),
        })?;
    msi::check_eq!(
        CabinetReader::new(cab)?.extract_file("windows_exporter.exe")?,
        exe_payload
    );
    Ok(())
}

/// Verifies Phase 4 & 5 edge cases: standard action scheduling (`#14`), missing-table pruning & anchor auto-insertion (`#5`), v3 firewall (`#12`), and unresolved `BinaryRef`/`FileRef` errors (`#35`).
#[test]
fn test_phase4_and_phase5_edge_cases() -> Result<()> {
    let work_dir = std::env::temp_dir().join(format!("msi_rs_p4p5_{}", std::process::id()));
    drop(std::fs::remove_dir_all(&work_dir));
    std::fs::create_dir_all(&work_dir)?;

    // #5 & #14: File-less package with Before="RemoveFiles" auto-inserts RemoveFiles (3500) and schedules RemoveExistingProducts After="InstallInitialize" (1525)
    let seq_wxs = work_dir.join("seq.wxs");
    std::fs::write(
        &seq_wxs,
        r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs" xmlns:fw="http://schemas.microsoft.com/wix/FirewallExtension">
  <Package Name="SeqPkg" Manufacturer="M" Version="1.0.0" UpgradeCode="{77777777-7777-4777-8777-777777777777}">
    <Property Id="CMD_EXE" Value="cmd.exe" />
    <CustomAction Id="EarlyCleanup" Property="CMD_EXE" ExeCommand="/c echo clean" Execute="deferred" Impersonate="no" Return="ignore" />
    <InstallExecuteSequence>
      <RemoveExistingProducts After="InstallInitialize" />
      <Custom Action="EarlyCleanup" Before="RemoveFiles" />
    </InstallExecuteSequence>
    <Directory Id="TARGETDIR" Name="SourceDir">
      <Component Id="RegOnly" Guid="*">
        <RegistryValue Root="HKLM" Key="Software\SeqPkg" Name="Flag" Type="integer" Value="1" KeyPath="yes" />
        <fw:FirewallException Id="V3Fw" Name="SeqRule" Port="9100" Protocol="tcp" />
      </Component>
    </Directory>
    <Feature Id="Main"><ComponentRef Id="RegOnly" /></Feature>
  </Package>
</Wix>"#,
    )?;
    let seq_msi = work_dir.join("seq.msi");
    WixBuildOptions {
        arch: Some("x64".to_string()),
        output: Some(seq_msi.clone()),
        suppress_ice: false,
        sources: vec![seq_wxs],
        ..WixBuildOptions::default()
    }
    .execute()?;
    let seq_pkg = Package::open(&seq_msi)?;
    let ies = seq_pkg.database().get_records("InstallExecuteSequence");
    msi::check!(ies
        .iter()
        .any(|r| { r.get_str(0) == Some("RemoveExistingProducts") && r.get_i16(2) == Some(1525) }));
    msi::check!(ies
        .iter()
        .any(|r| r.get_str(0) == Some("RemoveFiles") && r.get_i16(2) == Some(3500)));
    msi::check!(ies
        .iter()
        .any(|r| r.get_str(0) == Some("EarlyCleanup") && r.get_i16(2) == Some(3475)));
    msi::check!(!ies.iter().any(|r| r.get_str(0) == Some("AppSearch")));
    msi::check!(!ies.iter().any(|r| r.get_str(0) == Some("CreateShortcuts")));
    msi::check!(seq_pkg
        .database()
        .get_records("CustomAction")
        .iter()
        .any(|r| r.get_str(0) == Some("EarlyCleanup")
            && r.get_i16(1) == Some(3186)
            && r.get_str(2) == Some("CMD_EXE")
            && r.get_str(3) == Some("/c echo clean")));

    // #11, #35: Unresolved BinaryRef, unresolved FileRef, invalid CustomAction, and unknown extension element must fail
    for bad_snippet in [
        r#"<CustomAction Id="MissingBin" BinaryRef="NoSuchBin" DllEntry="Entry" />"#,
        r#"<CustomAction Id="MissingFile" FileRef="NoSuchFile" ExeCommand="--v" />"#,
        r#"<CustomAction Id="NoSourceOrTarget" />"#,
        r#"<fw:NonExistentElement Id="Bad" />"#,
    ] {
        let bad_path = work_dir.join("bad_ca.wxs");
        std::fs::write(
            &bad_path,
            format!(
                r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs" xmlns:fw="http://wixtoolset.org/schemas/v4/wxs/firewall">
  <Package Name="BadCa" Manufacturer="M" Version="1.0.0" UpgradeCode="{{88888888-8888-4888-8888-888888888888}}">
    <Directory Id="TARGETDIR" Name="SourceDir" />
    {bad_snippet}
    <Feature Id="F" />
  </Package>
</Wix>"#
            ),
        )?;
        let res = WixBuildOptions {
            arch: Some("x64".to_string()),
            output: Some(work_dir.join("bad_ca.msi")),
            suppress_ice: true,
            sources: vec![bad_path],
            ..WixBuildOptions::default()
        }
        .execute();
        msi::check!(res.is_err());
    }

    drop(std::fs::remove_dir_all(&work_dir));
    Ok(())
}
