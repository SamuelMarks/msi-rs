//! Symbol graph resolution, fragment reachability, and transitive `ComponentGroup` expansion tests.

use super::super::symbol_resolver::is_special_reference;
use super::super::{LinkedDatabase, Linker};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::wix::compiler::Compiler;
use crate::wix::wixlib::WixLibrary;
use crate::wix::wixobj::{
    IntermediateSection, IntermediateTable, Reference, SectionType, Symbol, WixObject,
};
use crate::wix::xml::XmlParser;
use std::collections::HashMap;

/// Verifies `_Validation` table rows are generated for standard MSI tables during linking.
///
/// # Returns
///
/// `Ok(())` when `_Validation` contains nullable metadata for `Component` columns.
///
/// # Errors
///
/// Returns [`MsiError`] if `.wxs` parsing, compilation, or linking fails.
#[test]
fn test_linker_validation_table_generation() -> Result<()> {
    let wxs = r#"
        <Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
            <Product Id="{11111111-1111-1111-1111-111111111111}" Name="TestApp" Language="1033" Version="1.0.0.0" Manufacturer="Acme" UpgradeCode="{22222222-2222-2222-2222-222222222222}">
                <Directory Id="TARGETDIR" Name="SourceDir">
                    <Directory Id="ProgramFilesFolder">
                        <Directory Id="INSTALLFOLDER" Name="TestApp">
                            <Component Id="MainExecutable" Guid="{33333333-3333-3333-3333-333333333333}">
                                <File Id="AppExe" Name="app.exe" KeyPath="yes" />
                            </Component>
                        </Directory>
                    </Directory>
                </Directory>
                <Feature Id="ProductFeature" Title="TestApp" Level="1">
                    <ComponentRef Id="MainExecutable" />
                </Feature>
            </Product>
        </Wix>
    "#;

    let doc = XmlParser::new().parse(wxs)?;
    let obj = Compiler::new().compile(&doc)?;

    let mut linker = Linker::new();
    linker.add_object(obj);
    let db = linker.link()?;

    let val_records = db.get_records("_Validation");
    crate::check_ne!(val_records.len(), 0);

    let has_component = val_records.iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("Component".to_string()))
            && r.get(1) == Some(&FieldValue::String("Component".to_string()))
            && r.get(2) == Some(&FieldValue::String("N".to_string()))
    });
    crate::check!(has_component);

    let has_component_guid = val_records.iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("Component".to_string()))
            && r.get(1) == Some(&FieldValue::String("ComponentId".to_string()))
            && r.get(2) == Some(&FieldValue::String("Y".to_string()))
    });
    crate::check!(has_component_guid);

    Ok(())
}

/// Verifies cross-fragment linking pulls referenced fragments and skips unreferenced fragments.
///
/// # Returns
///
/// `Ok(())` when `MainComponent` is linked and `UnusedComp` is excluded.
///
/// # Errors
///
/// Returns [`MsiError`] if `.wxs` parsing, compilation, or linking fails.
#[test]
fn test_linker_basic() -> Result<()> {
    let wxs_prod = r#"
    <Wix>
        <Product Id="{11111111-1111-1111-1111-111111111111}" Name="TestApp" Language="1033" Version="1.0.0" Manufacturer="Corp" UpgradeCode="{22222222-2222-2222-2222-222222222222}">
            <Feature Id="MainFeature" Title="Main" Level="1">
                <ComponentRef Id="MainComponent" />
            </Feature>
        </Product>
    </Wix>
    "#;

    let wxs_frag = r#"
    <Wix>
        <Fragment>
            <Directory Id="TARGETDIR" Name="SourceDir">
                <Directory Id="ProgramFilesFolder">
                    <Directory Id="INSTALLFOLDER" Name="TestApp">
                        <Component Id="MainComponent" Guid="{33333333-3333-3333-3333-333333333333}">
                            <File Id="MainExe" Source="app.exe" KeyPath="yes" />
                        </Component>
                    </Directory>
                </Directory>
            </Directory>
        </Fragment>
        <Fragment Id="UnusedFrag">
            <Component Id="UnusedComp" Guid="{44444444-4444-4444-4444-444444444444}" Directory="TARGETDIR" />
        </Fragment>
    </Wix>
    "#;

    let compiler = Compiler::new();
    let obj1 = compiler.compile(&XmlParser::new().parse(wxs_prod)?)?;
    let obj2 = compiler.compile(&XmlParser::new().parse(wxs_frag)?)?;

    let mut linker = Linker::new();
    linker.add_object(obj1);
    linker.add_object(obj2);
    let db = linker.link()?;

    let comps = db.get_records("Component");
    crate::check_eq!(comps.len(), 1);
    crate::check_eq!(
        crate::error::slice_get(comps, 0)?.get(0),
        Some(&FieldValue::String("MainComponent".to_string()))
    );

    let dirs = db.get_records("Directory");
    crate::check!(dirs
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("ProgramFilesFolder".to_string()))));
    crate::check_ne!(db.get_records("InstallExecuteSequence").len(), 0);
    crate::check_eq!(db.get_records("Media").len(), 1);

    Ok(())
}

/// Verifies missing entry sections, multiple entry sections, and duplicate symbols fail with [`MsiError::WixLinker`].
#[test]
fn test_linker_missing_and_duplicate_symbols() {
    let mut empty_linker = Linker::new();
    assert!(matches!(
        empty_linker.link(),
        Err(MsiError::WixLinker { .. })
    ));

    let mut frag_only = Linker::new();
    let mut obj_frag = WixObject::new();
    obj_frag.add_section(IntermediateSection::new(
        SectionType::Fragment,
        Some("F1".to_string()),
    ));
    frag_only.add_object(obj_frag);
    assert!(matches!(frag_only.link(), Err(MsiError::WixLinker { .. })));

    let mut multi_prod = Linker::new();
    let mut obj_p1 = WixObject::new();
    obj_p1.add_section(IntermediateSection::new(
        SectionType::Product,
        Some("P1".to_string()),
    ));
    let mut obj_p2 = WixObject::new();
    obj_p2.add_section(IntermediateSection::new(
        SectionType::Product,
        Some("P2".to_string()),
    ));
    multi_prod.add_object(obj_p1);
    multi_prod.add_object(obj_p2);
    assert!(matches!(multi_prod.link(), Err(MsiError::WixLinker { .. })));

    let mut dup_linker = Linker::new();
    let mut obj_dup = WixObject::new();
    let mut sec1 = IntermediateSection::new(SectionType::Product, Some("P1".to_string()));
    sec1.add_symbol(Symbol::new("Component", "DupComp"));
    sec1.add_symbol(Symbol::new("Property", "SHARED_PROP"));
    sec1.add_symbol(Symbol::new("Property", "SHARED_PROP"));
    let mut sec2 = IntermediateSection::new(SectionType::Fragment, Some("F1".to_string()));
    sec2.add_symbol(Symbol::new("Property", "SHARED_PROP"));
    sec2.add_symbol(Symbol::new("Component", "DupComp"));
    obj_dup.add_section(sec1);
    obj_dup.add_section(sec2);
    dup_linker.add_object(obj_dup);
    assert!(matches!(dup_linker.link(), Err(MsiError::WixLinker { .. })));
}

/// Verifies an unresolved `ComponentRef` returns [`MsiError::WixLinker`] naming the missing symbol.
///
/// # Returns
///
/// `Ok(())` when linking fails with the expected unresolved symbol error.
///
/// # Errors
///
/// Returns [`MsiError`] if `.wxs` parsing or compilation fails.
#[test]
fn test_linker_unresolved_reference() -> Result<()> {
    let wxs_prod = r#"
    <Wix>
        <Product Id="{11111111-1111-1111-1111-111111111111}" Name="TestApp" Language="1033" Version="1.0.0" Manufacturer="Corp" UpgradeCode="{22222222-2222-2222-2222-222222222222}">
            <Feature Id="MainFeature" Title="Main" Level="1">
                <ComponentRef Id="NonExistentComponent" />
            </Feature>
        </Product>
    </Wix>
    "#;
    let obj = Compiler::new().compile(&XmlParser::new().parse(wxs_prod)?)?;
    let mut linker = Linker::new();
    linker.add_object(obj);
    let err = linker.link();
    crate::check!(matches!(
        err,
        Err(MsiError::WixLinker { ref message }) if message.contains("NonExistentComponent")
    ));
    Ok(())
}

/// Verifies cross-fragment `ComponentGroup` resolution and automatic `Media.LastSequence` updates.
///
/// # Returns
///
/// `Ok(())` when both files are sequenced and `Media.LastSequence == 2`.
///
/// # Errors
///
/// Returns [`MsiError`] if `.wxs` parsing, compilation, or linking fails.
#[test]
fn test_linker_cross_fragment_and_media_layout() -> Result<()> {
    let wxs1 = r##"
    <Wix>
        <Product Id="{11111111-1111-1111-1111-111111111111}" Name="App" Language="1033" Version="1.0.0" Manufacturer="Corp" UpgradeCode="{22222222-2222-2222-2222-222222222222}">
            <Media Id="1" Cabinet="#app.cab" />
            <Feature Id="Feat1" Title="Main" Level="1">
                <ComponentGroupRef Id="AppGroup" />
            </Feature>
        </Product>
    </Wix>
    "##;

    let wxs2 = r#"
    <Wix>
        <Fragment>
            <ComponentGroup Id="AppGroup" Directory="INSTALLFOLDER">
                <Component Id="Comp1" Guid="{33333333-3333-3333-3333-333333333333}">
                    <File Id="File1" Source="f1.dll" KeyPath="yes" />
                </Component>
                <Component Id="Comp2" Guid="{44444444-4444-4444-4444-444444444444}">
                    <File Id="File2" Source="f2.dll" KeyPath="yes" />
                </Component>
            </ComponentGroup>
        </Fragment>
        <Fragment>
            <Directory Id="TARGETDIR" Name="SourceDir">
                <Directory Id="ProgramFiles64Folder">
                    <Directory Id="INSTALLFOLDER" Name="App" />
                </Directory>
            </Directory>
        </Fragment>
    </Wix>
    "#;

    let compiler = Compiler::new();
    let obj1 = compiler.compile(&XmlParser::new().parse(wxs1)?)?;
    let obj2 = compiler.compile(&XmlParser::new().parse(wxs2)?)?;

    let mut linker = Linker::new();
    linker.add_object(obj1);
    linker.add_object(obj2);
    let db = linker.link()?;

    let files = db.get_records("File");
    crate::check_eq!(files.len(), 2);
    crate::check_eq!(
        crate::error::slice_get(files, 0)?.get(7),
        Some(&FieldValue::Short(1))
    );
    crate::check_eq!(
        crate::error::slice_get(files, 1)?.get(7),
        Some(&FieldValue::Short(2))
    );

    let media = db.get_records("Media");
    crate::check_eq!(media.len(), 1);
    crate::check_eq!(
        crate::error::slice_get(media, 0)?.get(1),
        Some(&FieldValue::Long(2))
    );
    crate::check_eq!(db.get_records("FeatureComponents").len(), 2);

    Ok(())
}

/// Verifies nested `ComponentGroupRef` hierarchies and standard POSIX directories (`/usr/bin`, `/etc`).
///
/// # Returns
///
/// `Ok(())` when leaf and root components and POSIX directories are linked.
///
/// # Errors
///
/// Returns [`MsiError`] if `.wxs` parsing, compilation, or linking fails.
#[test]
fn test_linker_nested_component_groups_and_posix_dirs() -> Result<()> {
    let mut obj = WixObject::new();
    let mut prod = IntermediateSection::new(SectionType::Product, Some("P1".to_string()));
    prod.add_symbol(Symbol::new("Product", "P1"));

    let mut feat_cg = IntermediateTable::new("_FeatureComponentGroupRef");
    feat_cg.push_record(Record::with_fields(vec![
        FieldValue::String("CoreFeature".to_string()),
        FieldValue::String("CG_A".to_string()),
    ]));
    prod.tables.push(feat_cg);

    let mut cg_mem = IntermediateTable::new("_ComponentGroupMember");
    for (grp, comp) in [("CG_A", "CompA"), ("CG_B", "CompB"), ("CG_C", "CompC")] {
        cg_mem.push_record(Record::with_fields(vec![
            FieldValue::String(grp.to_string()),
            FieldValue::String(comp.to_string()),
        ]));
    }
    prod.tables.push(cg_mem);

    let mut cg_nest = IntermediateTable::new("_ComponentGroupNested");
    for (parent, child) in [("CG_A", "CG_B"), ("CG_B", "CG_C")] {
        cg_nest.push_record(Record::with_fields(vec![
            FieldValue::String(parent.to_string()),
            FieldValue::String(child.to_string()),
        ]));
    }
    prod.tables.push(cg_nest);

    let mut comp_tbl = IntermediateTable::new("Component");
    for (cid, dir) in [
        ("CompA", "/usr/bin"),
        ("CompB", "/etc"),
        ("CompC", "DesktopFolder"),
    ] {
        comp_tbl.push_record(Record::with_fields(vec![
            FieldValue::String(cid.to_string()),
            FieldValue::Null,
            FieldValue::String(dir.to_string()),
            FieldValue::Short(0),
            FieldValue::Null,
            FieldValue::Null,
        ]));
    }
    prod.tables.push(comp_tbl);
    obj.add_section(prod);

    let mut linker = Linker::new();
    linker.set_suppress_ice(true);
    linker.add_object(obj);
    let db = linker.link()?;

    let fc = db.get_records("FeatureComponents");
    crate::check_eq!(fc.len(), 3);
    for expected_comp in ["CompA", "CompB", "CompC"] {
        crate::check!(fc
            .iter()
            .any(|r| r.get(1) == Some(&FieldValue::String(expected_comp.to_string()))));
    }

    let dirs = db.get_records("Directory");
    for expected_dir in ["/usr/bin", "/etc", "DesktopFolder"] {
        crate::check!(dirs
            .iter()
            .any(|d| d.get(0) == Some(&FieldValue::String(expected_dir.to_string()))));
    }
    crate::check!(!db.tables.contains_key("_ComponentGroupMember"));
    crate::check!(!db.tables.contains_key("_ComponentGroupNested"));
    crate::check!(!db.tables.contains_key("_FeatureComponentGroupRef"));

    Ok(())
}

/// Verifies `Linker::add_library` links `.wixlib` merge modules cleanly.
///
/// # Returns
///
/// `Ok(())` when `ModComp` inside the `Module` section is linked.
///
/// # Errors
///
/// Returns [`MsiError`] if `.wxs` parsing, compilation, or linking fails.
#[test]
fn test_linker_add_library_and_module_and_unreferenced_fragments() -> Result<()> {
    let wxs_mod = r#"
    <Wix>
        <Module Id="MyMod" Language="1033" Version="1.0.0">
            <Directory Id="TARGETDIR" Name="SourceDir">
                <Component Id="ModComp" Guid="{33333333-3333-3333-3333-333333333333}">
                    <File Id="ModDll" Source="mod.dll" KeyPath="yes" />
                </Component>
            </Directory>
        </Module>
    </Wix>
    "#;
    let obj_mod = Compiler::new().compile(&XmlParser::new().parse(wxs_mod)?)?;
    let lib = WixLibrary::new(vec![obj_mod]);

    let mut linker = Linker::new();
    crate::check!(format!("{linker:?}").contains("Linker"));
    linker.add_library(lib);

    let db = linker.link()?;
    crate::check_eq!(db.get_records("Component").len(), 1);
    crate::check_eq!(db.get_records("nonexistent_table").len(), 0);

    let mut db_empty = LinkedDatabase::default();
    Linker::resolve_component_groups(&mut db_empty)?;
    Ok(())
}

/// Verifies cyclic `ComponentGroup` graphs, invalid identifiers, and null staging fields are handled safely.
///
/// # Returns
///
/// `Ok(())` when cyclic groups terminate without infinite recursion and invalid identifiers fail validation.
///
/// # Errors
///
/// Returns [`MsiError`] if valid `ComponentGroup` resolution unexpectedly fails.
#[test]
fn test_linker_component_groups_edge_cases() -> Result<()> {
    let mut db_cycle = LinkedDatabase::default();
    db_cycle.add_record(
        "_ComponentGroupNested",
        Record::with_fields(vec![
            FieldValue::String("CG1".to_string()),
            FieldValue::String("CG2".to_string()),
        ]),
    );
    db_cycle.add_record(
        "_ComponentGroupNested",
        Record::with_fields(vec![
            FieldValue::String("CG2".to_string()),
            FieldValue::String("CG1".to_string()),
        ]),
    );
    db_cycle.add_record(
        "_ComponentGroupMember",
        Record::with_fields(vec![
            FieldValue::String("CG1".to_string()),
            FieldValue::String("CompA".to_string()),
        ]),
    );
    db_cycle.add_record(
        "_FeatureComponentGroupRef",
        Record::with_fields(vec![
            FieldValue::String("Feat1".to_string()),
            FieldValue::String("CG1".to_string()),
        ]),
    );
    db_cycle.add_record(
        "_ComponentGroupMember",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );
    db_cycle.add_record(
        "_ComponentGroupNested",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );
    db_cycle.add_record(
        "_FeatureComponentGroupRef",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );

    Linker::resolve_component_groups(&mut db_cycle)?;
    crate::check_eq!(db_cycle.get_records("FeatureComponents").len(), 1);

    let mut db_bad_feat = LinkedDatabase::default();
    db_bad_feat.add_record(
        "_ComponentGroupMember",
        Record::with_fields(vec![
            FieldValue::String("CG1".to_string()),
            FieldValue::String("CompA".to_string()),
        ]),
    );
    db_bad_feat.add_record(
        "_FeatureComponentGroupRef",
        Record::with_fields(vec![
            FieldValue::String(String::new()),
            FieldValue::String("CG1".to_string()),
        ]),
    );
    crate::check!(matches!(
        Linker::resolve_component_groups(&mut db_bad_feat),
        Err(MsiError::Validation { .. })
    ));

    let mut db_bad_comp = LinkedDatabase::default();
    db_bad_comp.add_record(
        "_ComponentGroupMember",
        Record::with_fields(vec![
            FieldValue::String("CG1".to_string()),
            FieldValue::String(String::new()),
        ]),
    );
    db_bad_comp.add_record(
        "_FeatureComponentGroupRef",
        Record::with_fields(vec![
            FieldValue::String("Feat1".to_string()),
            FieldValue::String("CG1".to_string()),
        ]),
    );
    crate::check!(matches!(
        Linker::resolve_component_groups(&mut db_bad_comp),
        Err(MsiError::Validation { .. })
    ));

    Ok(())
}

/// Verifies `solve_symbol_graph` and `is_special_reference` across `Directory`, `Action`, `UI`, and `Property` namespaces.
///
/// # Returns
///
/// `Ok(())` when special references and cross-namespace `Action` symbols resolve cleanly.
///
/// # Errors
///
/// Returns [`MsiError`] if `solve_symbol_graph` fails on valid sections.
#[test]
fn test_solve_symbol_graph_and_special_reference_namespaces() -> Result<()> {
    let mut sym_obj = WixObject::new();
    let mut prod_sec = IntermediateSection::new(
        SectionType::Product,
        Some("{33333333-3333-3333-3333-333333333333}".to_string()),
    );
    prod_sec.add_symbol(Symbol::new(
        "Product",
        "{33333333-3333-3333-3333-333333333333}",
    ));
    prod_sec.add_symbol(Symbol::new("CustomAction", "MyCustomAction"));
    prod_sec.add_symbol(Symbol::new("Dialog", "MyDialogAction"));
    prod_sec.add_reference(Reference::new("Action", "ExecuteAction"));
    prod_sec.add_reference(Reference::new("Action", "MyCustomAction"));
    prod_sec.add_reference(Reference::new("Action", "MyDialogAction"));
    prod_sec.add_reference(Reference::new("UI", "WixUI"));
    sym_obj.add_section(prod_sec);

    let mut frag_ui_sec =
        IntermediateSection::new(SectionType::Fragment, Some("WixUIFrag".to_string()));
    frag_ui_sec.add_symbol(Symbol::new("UI", "WixUI"));
    frag_ui_sec.add_reference(Reference::new("UI", "WixUI"));
    sym_obj.add_section(frag_ui_sec);

    let mut sym_linker = Linker::new();
    sym_linker.add_object(sym_obj);
    let solved = sym_linker.solve_symbol_graph()?;
    crate::check_eq!(solved.len(), 2);

    let mut test_syms = HashMap::new();
    test_syms.insert(Symbol::new("Dialog", "MyDialog"), vec![0]);
    test_syms.insert(Symbol::new("CustomAction", "MyCA"), vec![1]);

    crate::check!(is_special_reference(
        &Reference::new("Directory", "TARGETDIR"),
        &test_syms
    ));
    crate::check!(!is_special_reference(
        &Reference::new("Directory", "NonStandardDir"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("Action", "CostInitialize"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("Action", "ExecuteAction"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("Action", "MyDialog"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("Action", "MyCA"),
        &test_syms
    ));
    crate::check!(!is_special_reference(
        &Reference::new("Action", "UnknownAction"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("UI", "WixUI_InstallDir"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("UI", "WixUI"),
        &test_syms
    ));
    crate::check!(!is_special_reference(
        &Reference::new("UI", "CustomUI"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("Property", "WIXUI_INSTALLDIR"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("Property", "ARPNOREPAIR"),
        &test_syms
    ));
    crate::check!(is_special_reference(
        &Reference::new("Property", "ALLUSERS"),
        &test_syms
    ));
    crate::check!(!is_special_reference(
        &Reference::new("Property", "CUSTOM_PROPERTY"),
        &test_syms
    ));
    crate::check!(!is_special_reference(
        &Reference::new("Component", "MyComp"),
        &test_syms
    ));

    Ok(())
}

/// Verifies `FeatureRef` fragment extenders and `Action` -> `Dialog` cross-section resolution.
///
/// # Returns
///
/// `Ok(())` when `Frag1`, `Frag2`, and `Frag5` are pulled into the active graph while unreferenced fragments are excluded.
///
/// # Errors
///
/// Returns [`MsiError`] if `solve_symbol_graph` fails.
#[test]
fn test_solve_symbol_graph_feature_extenders_and_dialog_action() -> Result<()> {
    let mut obj = WixObject::new();

    let mut prod = IntermediateSection::new(SectionType::Product, Some("Prod".to_string()));
    prod.add_symbol(Symbol::new("Product", "P1"));
    prod.add_symbol(Symbol::new("Feature", "MainFeat"));
    prod.add_symbol(Symbol::new("Feature", "UnextendedFeat"));
    prod.add_reference(Reference::new("Action", "WelcomeDialog"));

    let mut frag1 = IntermediateSection::new(SectionType::Fragment, Some("Frag1".to_string()));
    frag1.add_reference(Reference::new("Feature", "MainFeat"));
    let mut fc_tbl = IntermediateTable::new("FeatureComponents");
    fc_tbl.push_record(Record::with_fields(vec![
        FieldValue::String("MainFeat".to_string()),
        FieldValue::String("CompInFrag1".to_string()),
    ]));
    frag1.tables.push(fc_tbl);

    let mut frag2 = IntermediateSection::new(SectionType::Fragment, Some("Frag2".to_string()));
    frag2.add_reference(Reference::new("Feature", "MainFeat"));
    let mut group_ref_tbl = IntermediateTable::new("_FeatureComponentGroupRef");
    group_ref_tbl.push_record(Record::with_fields(vec![
        FieldValue::String("MainFeat".to_string()),
        FieldValue::String("CG1".to_string()),
    ]));
    frag2.tables.push(group_ref_tbl);

    let mut frag3 = IntermediateSection::new(SectionType::Fragment, Some("Frag3".to_string()));
    frag3.add_reference(Reference::new("Feature", "MainFeat"));

    let mut frag4 = IntermediateSection::new(SectionType::Fragment, Some("Frag4".to_string()));
    frag4.add_reference(Reference::new("Feature", "MainFeat"));
    let mut fc_other = IntermediateTable::new("FeatureComponents");
    fc_other.push_record(Record::with_fields(vec![
        FieldValue::String("OtherFeat".to_string()),
        FieldValue::String("CompOther".to_string()),
    ]));
    frag4.tables.push(fc_other);

    let mut frag5 = IntermediateSection::new(SectionType::Fragment, Some("Frag5".to_string()));
    frag5.add_symbol(Symbol::new("Dialog", "WelcomeDialog"));

    obj.add_section(prod);
    obj.add_section(frag1);
    obj.add_section(frag2);
    obj.add_section(frag3);
    obj.add_section(frag4);
    obj.add_section(frag5);

    let mut linker = Linker::new();
    linker.add_object(obj);
    let sections = linker.solve_symbol_graph()?;
    crate::check!(sections.iter().any(|s| s.id.as_deref() == Some("Prod")));
    crate::check!(sections.iter().any(|s| s.id.as_deref() == Some("Frag1")));
    crate::check!(sections.iter().any(|s| s.id.as_deref() == Some("Frag2")));
    crate::check!(!sections.iter().any(|s| s.id.as_deref() == Some("Frag3")));
    crate::check!(!sections.iter().any(|s| s.id.as_deref() == Some("Frag4")));
    crate::check!(sections.iter().any(|s| s.id.as_deref() == Some("Frag5")));
    Ok(())
}
