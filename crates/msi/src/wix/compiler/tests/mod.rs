//! Focused unit test suites for the modular `WiX` compiler (`product`, `directory_component`, `feature`, `registry_ini`, `custom_action_seq`, `media_payload`, `upgrade_patch`, `ui_controls`).

mod components_and_files;
mod core_and_sections;
mod errors_and_arch;
mod services_sql_and_com;
mod ui_search_and_sequences;

use crate::error::Result;
use crate::wix::wixobj::{IntermediateSection, IntermediateTable};

/// Shared empty [`IntermediateTable`] fallback for read-only test table lookups.
static EMPTY_TABLE: std::sync::LazyLock<IntermediateTable> =
    std::sync::LazyLock::new(|| IntermediateTable::new(""));

/// Retrieves an [`IntermediateTable`] by `name` from `sec`, returning an empty table if absent.
///
/// # Arguments
///
/// * `sec` - Compiled [`IntermediateSection`] to inspect.
/// * `name` - Target table name.
///
/// # Returns
///
/// Reference to the matching [`IntermediateTable`] or [`EMPTY_TABLE`].
pub(super) fn get_table<'a>(sec: &'a IntermediateSection, name: &str) -> &'a IntermediateTable {
    sec.tables
        .iter()
        .find(|t| t.name == name)
        .unwrap_or(&EMPTY_TABLE)
}

/// Converts a [`Result<T>`] into a 0-or-1 element vector for concise row assertions.
///
/// # Arguments
///
/// * `res` - Fallible parse result.
///
/// # Returns
///
/// Single-element `Vec<T>` when `Ok`, or empty `Vec<T>` when `Err`.
pub(super) fn into_vec<T>(res: Result<T>) -> Vec<T> {
    res.ok().into_iter().collect()
}

/// Verifies `WiX` v4 compiler attribute combinations and validation errors across custom actions, components, features, registry, UI, and upgrades.
#[test]
fn test_v4_issues_compiler_branch_coverage() {
    use crate::wix::compiler::Compiler;
    use crate::wix::extensions::ExtensionRegistry;
    use crate::wix::xml::XmlParser;

    let parser = XmlParser::new();
    let compiler = Compiler::with_extensions(ExtensionRegistry::with_builtin_extensions());
    let rich_wxs = r##"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs" xmlns:util="http://wixtoolset.org/schemas/v4/wxs/util" xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui">
  <Package Name="CovPkg" Manufacturer="Mfg" Version="1.0.0" Scope="perUserOrMachine">
    <MediaTemplate CabinetTemplate="#cab{0}.cab" EmbedCab="yes" />
    <Property Id="UpgradeCode" />
    <MajorUpgrade AllowDowngrades="yes" MigrateFeatures="no" IgnoreRemoveFailure="yes" />
    <SetProperty Id="SP_EXEC" Value="v" Sequence="execute" After="InstallInitialize" />
    <SetProperty Id="SP_UI" Value="1" Sequence="ui">INNER_COND</SetProperty>
    <SetDirectory Id="INSTALLFOLDER" Value="x" Sequence="first" />
    <CustomAction Id="FileVbs" FileRef="F1" VBScriptCall="Main" />
    <CustomAction Id="FileJs" FileRef="F1" JScriptCall="Main" />
    <CustomAction Id="FileDll" FileRef="F1" DllEntry="Entry" />
    <CustomAction Id="PropVbs" Property="P1" VBScriptCall="Main" />
    <CustomAction Id="PropJs" Property="P1" JScriptCall="Main" />
    <CustomAction Id="DirExe" Directory="INSTALLFOLDER" ExeCommand="cmd" />
    <StandardDirectory Id="ProgramFiles64Folder">
      <Directory Id="INSTALLFOLDER" Name="Cov">
        <Component Id="C_ParentDir"><CreateFolder /></Component>
      </Directory>
    </StandardDirectory>
    <Component Directory="INSTALLFOLDER" KeyPath="yes"><CreateFolder /></Component>
    <Component Id="C_OtherKp" Directory="INSTALLFOLDER" KeyPath="custom"><CreateFolder /></Component>
    <Component Directory="INSTALLFOLDER">
      <File Name="1foo-bar.txt" Source="a.txt" KeyPath="yes" />
    </Component>
    <Component Directory="INSTALLFOLDER">
      <File Name=".dotfile" Source="dot.txt" />
    </Component>
    <Component Id="C_SkipNoKpFile" Directory="INSTALLFOLDER">
      <File Id="F1" Source="b.txt" KeyPath="no" />
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="N" Value="V" Type="string" />
    </Component>
    <Component Id="C_OdbcDef" Directory="INSTALLFOLDER">
      <ODBCDataSource Id="DS1" Name="SysDsn" />
    </Component>
    <Component Id="C_OdbcKp" Directory="INSTALLFOLDER">
      <ODBCDataSource Id="DS2" Name="UsrDsn" Scope="user" KeyPath="yes" />
    </Component>
    <Component Directory="INSTALLFOLDER">
      <Environment Id="EnvPerm" Name="COV_ENV" Value="1" Permanent="yes" />
    </Component>
    <Component Id="C_SvcAndMultiReg" Directory="INSTALLFOLDER">
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="M1" Type="multiString" Value="one" Action="append" />
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="M2" Type="multiString" Value="two" Action="prepend" />
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="M3" Type="multiString" Value="solo" Action="write" />
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="M4" Type="multiString" />
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="M5" Type="multiString">
        <MultiStringValue>a</MultiStringValue>
        <MultiStringValue>b</MultiStringValue>
      </RegistryValue>
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="R_Exp" Type="expandable" Value="%PATH%" />
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="R_Bin" Type="binary" Value="0102" />
      <RegistryValue Root="HKLM" Key="Software\Cov" Name="R_Hash" Type="string" Value="#lit" />
      <ServiceConfig ServiceName="StandaloneSvc" DelayedAutoStart="1" FailureActionsWhen="yes" FirstFailureActionType="reboot" SecondFailureActionType="runCommand" ThirdFailureActionType="none" ResetPeriodInDays="1" RestartServiceDelayInSeconds="5" />
      <ServiceConfig ServiceName="StandaloneSvc2" FailureActionsWhen="1" />
      <ServiceConfigFailureActions ServiceName="StandaloneSvc3">
        <Failure Action="run_command" />
        <Note />
      </ServiceConfigFailureActions>
      <ServiceConfigFailureActions ServiceName="StandaloneSvc4" OnInstall="yes" OnUninstall="yes" OnReinstall="yes" ResetPeriod="86400" />
      <ServiceInstall Id="SvcPre" Name="PreTermSvc" Dependencies="Tcpip[~][~]" />
      <ServiceInstall Id="Svc1" Name="CovSvc" Vital="yes">
        <ServiceDependency Id="Grp1" Group="yes" />
        <ServiceDependency Id="Dep1" />
        <ServiceDependency />
        <util:ServiceConfig OnUninstall="yes" DelayedAutoStart="no" FailureActionsWhen="failedToStopOrReturnedNonZero" ServiceSid="unrestricted" PreshutdownTimeout="5000" />
        <ServiceConfig DelayedAutoStart="yes" FailureActionsWhen="no" ServiceSid="restricted" />
        <ServiceConfig ServiceSid="none" />
        <ServiceConfigFailureActions />
      </ServiceInstall>
    </Component>
    <Feature Id="F1" AllowAdvertise="system" InstallDefault="followParent" Display="expand">
      <Condition Level="2">A=1</Condition>
      <Condition Level="0" Condition="" />
      <Level Value="3" />
      <Level Level="4">B=1</Level>
      <Component Id="NestedFeatComp" Directory="INSTALLFOLDER"><CreateFolder /></Component>
    </Feature>
    <Feature Id="F2" AllowAdvertise="yes" AllowAbsent="no" Display="expand" />
    <Feature Id="F3" />
    <FeatureRef Id="F1">
      <Component Id="CompInFeatRef" Directory="INSTALLFOLDER"><CreateFolder /></Component>
    </FeatureRef>
  </Package>
</Wix>"##;
    assert!(parser
        .parse(rich_wxs)
        .and_then(|root| compiler.compile(&root))
        .is_ok());
}

/// Verifies `WiX` v3/v4 package install scopes, UI/fragment authoring, and negative compiler validation diagnostics.
#[test]
fn test_v4_issues_compiler_scopes_and_errors() {
    use crate::wix::compiler::Compiler;
    use crate::wix::extensions::ExtensionRegistry;
    use crate::wix::xml::XmlParser;

    let parser = XmlParser::new();
    let compiler = Compiler::with_extensions(ExtensionRegistry::with_builtin_extensions());

    let ui_frag_wxs = r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs" xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui">
  <Package Name="UIP" Manufacturer="M" Version="1.0.0">
    <ui:WixUI Id="WixUI_FeatureTree" />
    <WixUI Id="WixUI_Minimal" />
    <UI Id="U1">
      <Dialog Id="D1" Width="200" Height="150" Title="">
        <Control Id="Skip1" Type="PushButton" X="1" Y="1" Width="20" Height="10" TabSkip="yes" />
        <Control Id="B1" Type="PushButton" X="1" Y="1" Width="20" Height="10">
          <Condition Action="show">X=1</Condition>
          <Condition Action="default">Y=1</Condition>
          <Publish Event="DoAction" Value="FileDll" Condition="Z=1" />
          <Publish Event="DoAction" Value="FileDll" Condition="" />
        </Control>
      </Dialog>
    </UI>
  </Package>
  <Fragment>
    <WixUI Id="WixUI_InstallDir" InstallDirectory="INSTALLFOLDER" />
    <MediaTemplate EmbedCab="yes" CompressionLevel="high" />
    <CreateFolder />
  </Fragment>
  <Fragment>
    <SummaryInformation Description="FragDesc" />
    <Property Id="FRAG_SEC" Value="1" Secure="yes" />
    <Property Id="FRAG_HID" Value="secret" Hidden="yes" />
    <Component Directory="TARGETDIR">
      <File Name="plain_name.txt" Source="p.txt" />
      <ServiceConfig ServiceName="S2" SecondFailureActionType="restart" />
      <ServiceConfig ServiceName="S3" ThirdFailureActionType="reboot" />
    </Component>
  </Fragment>
</Wix>"#;
    assert!(parser
        .parse(ui_frag_wxs)
        .and_then(|root| compiler.compile(&root))
        .is_ok());

    let per_user_wxs = r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
  <Package Name="PU" Manufacturer="M" Version="1.0.0" Scope="perUser" />
</Wix>"#;
    assert!(parser
        .parse(per_user_wxs)
        .and_then(|root| compiler.compile(&root))
        .is_ok());

    let v3_scope_wxs = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="V3P" Language="1033" Version="1.0.0" Manufacturer="M">
    <Package InstallScope="perUserOrMachine" />
  </Product>
</Wix>"#;
    assert!(parser
        .parse(v3_scope_wxs)
        .and_then(|root| compiler.compile(&root))
        .is_ok());

    for bad_snippet in [
        r#"<CustomAction Id="BadBin" BinaryRef="B1" />"#,
        r#"<CustomAction Id="BadFile" FileRef="F1" />"#,
        r#"<CustomAction Id="BadProp" Property="P1" />"#,
        r#"<CustomAction Id="BadDir" Directory="INSTALLFOLDER" />"#,
        r#"<Component Directory="TARGETDIR" />"#,
        r#"<SetProperty Id="BadSeq" Value="1" Sequence="invalid" />"#,
        r#"<ODBCDataSource Name="NoId" />"#,
        r#"<ODBCDataSource Id="NoName" />"#,
    ] {
        let bad_xml = format!(
            r#"<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="E" Manufacturer="M" Version="1.0.0">{bad_snippet}</Package></Wix>"#
        );
        assert!(parser
            .parse(&bad_xml)
            .and_then(|root| compiler.compile(&root))
            .is_err());
    }
}
