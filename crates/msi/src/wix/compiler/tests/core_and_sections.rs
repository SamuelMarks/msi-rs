//! Core `<Product>`, `<Package>`, `<Module>`, `<Fragment>`, `<Patch>`, and `WiX` extension tests.

use super::super::{convert_text_to_rtf, parse_registry_root, Compiler};
use super::get_table;
use crate::database::tables::record::FieldValue;
use crate::error::{MsiError, Result};
use crate::wix::extensions::{ExtensionRegistry, WixExtension};
use crate::wix::linker::LinkedDatabase;
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Reference, SectionType, Symbol};
use crate::wix::xml::{XmlNode, XmlParser};
use std::collections::HashMap;

/// Synthetic `WixExtension` test fixture that fails during `compile_node`.
#[derive(Debug)]
struct FailingMockExtension;

impl WixExtension for FailingMockExtension {
    fn id(&self) -> &'static str {
        "FailingMockExtension"
    }

    fn supported_namespaces(&self) -> &[&'static str] {
        &["http://fail"]
    }

    fn compile_node(
        &self,
        _node: &XmlNode,
        _parent_id: Option<&str>,
        _section: &mut IntermediateSection,
        _tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()> {
        Err(MsiError::WixExtension {
            extension: "FailingMockExtension".to_string(),
            message: "fail".to_string(),
        })
    }

    fn link_database(&self, _db: &mut LinkedDatabase) -> Result<()> {
        Ok(())
    }
}

/// Verifies `Compiler::with_extensions` delegates `util:` elements and stages unregistered prefixes.
#[test]
fn test_compiler_with_extensions_and_util_namespace() {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"
     xmlns:util="http://schemas.microsoft.com/wix/UtilExtension"
     OtherAttr="ignored">
    <Product Id="{12345678-1234-1234-1234-1234567890AB}" Name="MyApp" Version="2.0.0" Manufacturer="Acme">
        <Package Description="Installer" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="MainComp" Guid="{11111111-1111-1111-1111-111111111111}">
                <util:User Id="usr1" Name="admin" Domain="WORKGROUP" />
            </Component>
        </Directory>
    </Product>
</Wix>
"#;
    let root = XmlParser::new().parse(xml).unwrap_or_default();
    let mut registry = ExtensionRegistry::new();
    registry.register(std::sync::Arc::new(
        crate::wix::extensions::util::UtilExtension::new(),
    ));
    let compiler = Compiler::with_extensions(registry);
    let obj = compiler.compile(&root).unwrap_or_default();
    assert_eq!(obj.sections.len(), 1);
    assert!(obj
        .sections
        .first()
        .cloned()
        .unwrap_or_default()
        .tables
        .iter()
        .any(|t| t.name == "_util:User"));

    let unreg_xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi" xmlns:unreg="http://schemas.microsoft.com/wix/UnregisteredExtension"><Product Id="{12345678-1234-1234-1234-1234567890AB}" Name="MyApp" Version="2.0.0" Manufacturer="Acme"><unreg:UnknownCustomTag Id="c1" /></Product></Wix>"#;
    let unreg_root = XmlParser::new().parse(unreg_xml).unwrap_or_default();
    assert!(compiler.compile(&unreg_root).is_err());
}

/// Verifies `<Product>`, `<Package>`, `<Media>`, `<Directory>`, `<Component>`, `<File>`, and `<Feature>` compilation.
#[test]
fn test_compiler_basic() {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{12345678-1234-1234-1234-1234567890AB}" Name="MyApp" Version="2.0.0" Manufacturer="Acme">
        <Package Description="Installer" InstallScope="perMachine" InstallPrivileges="limited" />
        <Media Id="1" Cabinet="Data1.cab" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Directory Id="ProgramFilesFolder" Name="PFiles">
                <Component Id="MainComp" Guid="{11111111-1111-1111-1111-111111111111}">
                    <File Id="AppExe" Source="app.exe" />
                </Component>
            </Directory>
        </Directory>
        <Feature Id="MainFeature" Title="Complete" Level="1">
            <ComponentRef Id="MainComp" />
        </Feature>
        <Property Id="CUSTOM_PROP" Value="Hello" />
    </Product>
</Wix>
"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler
        .compile(&parser.parse(xml).unwrap_or_default())
        .unwrap_or_default();
    assert_eq!(obj.sections.len(), 1);
    let sec = &obj.sections.first().cloned().unwrap_or_default();
    assert_eq!(sec.section_type, SectionType::Product);

    for (ns, id) in [
        ("Product", "{12345678-1234-1234-1234-1234567890AB}"),
        ("Directory", "TARGETDIR"),
        ("Directory", "ProgramFilesFolder"),
        ("Component", "MainComp"),
        ("File", "AppExe"),
        ("Feature", "MainFeature"),
        ("Media", "1"),
        ("Property", "CUSTOM_PROP"),
    ] {
        assert!(sec.symbols.contains(&Symbol::new(ns, id)));
    }
    assert!(sec
        .references
        .contains(&Reference::new("Directory", "TARGETDIR")));
    assert!(sec
        .references
        .contains(&Reference::new("Component", "MainComp")));

    for expected_tbl in [
        "Directory",
        "Component",
        "File",
        "Feature",
        "FeatureComponents",
        "Property",
        "Media",
    ] {
        assert!(sec.tables.iter().any(|t| t.name == expected_tbl));
    }

    let prop_tbl = get_table(sec, "Property");
    assert!(prop_tbl.records.iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("ALLUSERS".to_string()))
            && r.get(1) == Some(&FieldValue::String("1".to_string()))
    }));
    assert!(prop_tbl.records.iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("InstallPrivileges".to_string()))
            && r.get(1) == Some(&FieldValue::String("limited".to_string()))
    }));
}

/// Verifies `InstallScope="perUser"` emits `MSIINSTALLPERUSER=1` without `ALLUSERS` and `Id="?"` synthesizes `ProductCode`.
///
/// # Returns
///
/// `Ok(())` when `MSIINSTALLPERUSER` and `ProductCode` properties behave as expected.
///
/// # Errors
///
/// Returns [`MsiError`] if XML parsing or compilation fails.
#[test]
fn test_compile_product_per_user_scope_and_question_mark_id() -> Result<()> {
    let xml = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="?" Name="TestPerUser" Version="2.0.0" Manufacturer="TestMfg" UpgradeCode="{22222222-2222-2222-2222-222222222222}">
        <Package Description="Test" InstallScope="perUser" />
    </Product>
</Wix>"#;
    let parser = XmlParser::new();
    let compiler = Compiler::new();
    let obj = compiler.compile(&parser.parse(xml)?)?;
    let prop_tbl = get_table(crate::error::slice_get(&obj.sections, 0)?, "Property");
    crate::check!(prop_tbl.records.iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("MSIINSTALLPERUSER".to_string()))
            && r.get(1) == Some(&FieldValue::String("1".to_string()))
    }));
    crate::check!(!prop_tbl
        .records
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("ALLUSERS".to_string()))));
    crate::check!(prop_tbl
        .records
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("ProductCode".to_string()))));

    let xml_other_scope = r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="*" Name="OtherScope" Version="1.0.0" Manufacturer="TestMfg">
        <Package Description="Test" InstallScope="customScope" />
    </Product>
</Wix>"#;
    let obj_other = compiler.compile(&parser.parse(xml_other_scope)?)?;
    let other_props = get_table(crate::error::slice_get(&obj_other.sections, 0)?, "Property");
    crate::check!(!other_props
        .records
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("MSIINSTALLPERUSER".to_string()))));
    Ok(())
}

/// Verifies `<Module>`, `<Fragment>`, `<PatchCreation>`, and `<Patch>` section types.
#[test]
fn test_compiler_sections_variety() {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Module Id="Mod1" Version="1.0" />
    <Fragment Id="Frag1" />
    <PatchCreation Id="PC1" />
    <Patch Id="P1" />
</Wix>
"#;
    let root = XmlParser::new().parse(xml).unwrap_or_default();
    let obj = Compiler::new().compile(&root).unwrap_or_default();
    assert_eq!(obj.sections.len(), 4);
    assert_eq!(
        obj.sections
            .first()
            .cloned()
            .unwrap_or_default()
            .section_type,
        SectionType::Module
    );
    assert_eq!(
        obj.sections
            .get(1)
            .cloned()
            .unwrap_or_default()
            .section_type,
        SectionType::Fragment
    );
    assert_eq!(
        obj.sections
            .get(2)
            .cloned()
            .unwrap_or_default()
            .section_type,
        SectionType::PatchCreation
    );
    assert_eq!(
        obj.sections
            .get(3)
            .cloned()
            .unwrap_or_default()
            .section_type,
        SectionType::Patch
    );
}

/// Verifies `<Module>` metadata, `ModuleSignature`, `ModuleComponents`, `Dependency`, `Exclusion`, `Configuration`, and `Substitution`.
#[test]
fn test_compiler_module_attributes() {
    let mod_xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Module Id="TestMod" Version="2.3.4" Language="1033" Manufacturer="ModMfg" Guid="{11111111-2222-3333-4444-555555555555}" Codepage="65001">
        <Component Id="ModComp1" Guid="{22222222-3333-4444-5555-666666666666}" />
        <Dependency RequiredId="OtherMod" RequiredLanguage="1033" RequiredVersion="1.0.0" />
        <Dependency Id="OtherMod2" Language="1033" Version="2.0.0" ModuleLanguage="1033" />
        <Exclusion ExcludedId="BadMod" ExcludedLanguage="1033" ExcludedVersionMin="0.1.0" ExcludedVersionMax="0.9.0" />
        <Exclusion Id="BadMod2" Language="1033" VersionMin="1.0.0" VersionMax="2.0.0" ModuleLanguage="1033" />
        <Configuration Name="ParamA" Format="0" Type="string" DefaultValue="default" Description="Config param" DisplayName="Param A" Attributes="1" />
        <Substitution Table="Property" Row="ParamA" Column="Value" Value="[=PARAM_A]" />
        <IgnoreModularization Name="StandardSym" Type="1" />
    </Module>
</Wix>
"#;
    let root = XmlParser::new().parse(mod_xml).unwrap_or_default();
    let mod_obj = Compiler::new().compile(&root).unwrap_or_default();
    assert_eq!(mod_obj.sections.len(), 1);
    let table_names: Vec<&str> = mod_obj
        .sections
        .first()
        .into_iter()
        .flat_map(|s| &s.tables)
        .map(|t| t.name.as_str())
        .collect();
    for expected in [
        "Property",
        "ModuleSignature",
        "ModuleComponents",
        "ModuleDependency",
        "ModuleExclusion",
        "ModuleConfiguration",
        "ModuleSubstitution",
        "ModuleIgnoreModularization",
    ] {
        assert!(table_names.contains(&expected));
    }
}

/// Verifies `WixExtension::compile_node` failures and child errors under unregistered prefixes propagate cleanly.
///
/// # Returns
///
/// `Ok(())` when extension and unregistered-prefix child failures return `Err`.
///
/// # Errors
///
/// Returns [`MsiError`] if `FailingMockExtension::link_database` fails.
#[test]
fn test_compiler_extension_and_unregistered_prefix_failures() -> Result<()> {
    let xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi" xmlns:fail="http://fail">
    <Product Id="*" Name="P" Version="1" Language="1033" Manufacturer="M" UpgradeCode="12345678-1234-1234-1234-123456789012">
        <fail:Element />
    </Product>
</Wix>
"#;
    let parser = XmlParser::new();
    let mut registry = ExtensionRegistry::new();
    registry.register(std::sync::Arc::new(FailingMockExtension));
    let compiler = Compiler::with_extensions(registry);
    crate::check!(compiler.compile(&parser.parse(xml)?).is_err());

    let ext = FailingMockExtension;
    crate::check_eq!(ext.id(), "FailingMockExtension");
    crate::check_eq!(ext.supported_namespaces(), &["http://fail"]);
    let mut db = LinkedDatabase::default();
    ext.link_database(&mut db)?;

    let unreg_xml = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi" xmlns:unknown="http://unknown">
    <Product Id="*" Name="P" Version="1" Language="1033" Manufacturer="M" UpgradeCode="12345678-1234-1234-1234-123456789012">
        <unknown:Element>
            <Component />
        </unknown:Element>
    </Product>
</Wix>
"#;
    crate::check!(Compiler::new().compile(&parser.parse(unreg_xml)?).is_err());
    Ok(())
}

/// Verifies top-level `<Wix>` unknown children, minimal `<Product>`/`<Module>`, and alternate language/codepage attributes.
#[test]
fn test_compiler_top_level_and_section_variations() {
    let parser = XmlParser::new();
    let compiler = Compiler::new();

    let obj_unknown = compiler
        .compile(
            &parser
                .parse(r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><UnknownRootChild Tag="Ignored" /></Wix>"#)
                .unwrap_or_default(),
        )
        .unwrap_or_default();
    assert_eq!(obj_unknown.sections.len(), 0);

    let obj_min_prod = compiler
        .compile(
            &parser
                .parse(r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product /></Wix>"#)
                .unwrap_or_default(),
        )
        .unwrap_or_default();
    assert_eq!(obj_min_prod.sections.len(), 1);
    assert_eq!(
        obj_min_prod
            .sections
            .first()
            .cloned()
            .unwrap_or_default()
            .id,
        None
    );

    let xml_full_prod = r#"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{11111111-1111-1111-1111-111111111111}"
             ProductCode="{22222222-2222-2222-2222-222222222222}"
             Name="FullApp" Version="1.2.3" Manufacturer="Acme Inc"
             UpgradeCode="{33333333-3333-3333-3333-333333333333}"
             Language="1033" Codepage="1252" InstallerVersion="500"
             Compressed="yes" Description="Full Application"
             Comments="Package Comments" Keywords="App, Installer" Platform="x64">
        <Package InstallerVersion="500" Compressed="yes" Description="Pkg Description"
                 Comments="Pkg Comments" Keywords="Pkg, Tags" Languages="1033"
                 Manufacturer="Pkg Mfg" Platform="x64" SummaryCodepage="1252" />
    </Product>
</Wix>
"#;
    assert_eq!(
        compiler
            .compile(&parser.parse(xml_full_prod).unwrap_or_default())
            .unwrap_or_default()
            .sections
            .len(),
        1
    );

    for alt_xml in [
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Id="{44444444-4444-4444-4444-444444444444}" Languages="1031" SummaryCodepage="65001"><Package Language="1031" Codepage="65001" /></Product></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Module /></Wix>"#,
        r#"<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Module Guid="{55555555-5555-5555-5555-555555555555}" SummaryCodepage="1252" /></Wix>"#,
    ] {
        assert_eq!(
            compiler
                .compile(&parser.parse(alt_xml).unwrap_or_default())
                .unwrap_or_default()
                .sections
                .len(),
            1
        );
    }
}

/// Verifies `convert_text_to_rtf` and `parse_registry_root` helper behavior across ASCII, CRLF, braces, and Unicode.
#[test]
fn test_convert_text_to_rtf_and_parse_registry_root() {
    let plain = "Line 1\r\nLine 2 with {braces} and \\backslashes\\ and non-ascii: ä and emoji: 🦀";
    let rtf = convert_text_to_rtf(plain);
    assert!(rtf.starts_with(r"{\rtf1"));
    assert!(rtf.contains(r"\par "));
    assert!(rtf.contains(r"\{braces\}"));
    assert!(rtf.contains(r"\\backslashes\\"));
    assert!(rtf.contains(r"\u"));

    let already = r"{\rtf1\ansi Some text}";
    assert_eq!(convert_text_to_rtf(already), already);

    for (raw, code) in [
        ("HKEY_CLASSES_ROOT", 0),
        ("HKCR", 0),
        ("HKEY_CURRENT_USER", 1),
        ("HKCU", 1),
        ("HKEY_USERS", 3),
        ("HKU", 3),
        ("HKLM", 2),
        ("HKEY_LOCAL_MACHINE", 2),
        ("UNKNOWN", 2),
    ] {
        assert_eq!(parse_registry_root(raw), code);
    }
}
