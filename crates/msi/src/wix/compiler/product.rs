//! Section, `<Product>`, `<Package>`, `<Module>`, `<Property>`, `<WixVariable>`, `<Launch>`, `<SetProperty>`, and `<SetDirectory>` compilers.

use super::Compiler;
use crate::database::summary_info::Architecture;
use crate::database::tables::core::{ModuleComponentsRow, ModuleSignatureRow, PropertyRow};
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::sequence::SequenceRow;
use crate::database::tables::types::{ComponentGuid, PropertyName};
use crate::error::{MsiError, Result};
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Reference, SectionType, Symbol};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Compiles a top-level section element (`<Product>`, `<Package>`, `<Module>`, `<Fragment>`, `<PatchCreation>`, `<Patch>`).
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance holding default target architecture and extension state.
/// * `node` - Parsed top-level section [`XmlNode`].
/// * `sec_type` - Semantic [`SectionType`] of `node`.
///
/// # Returns
///
/// Populated [`IntermediateSection`] containing symbols, references, and relational tables.
///
/// # Errors
///
/// Returns [`MsiError`] if architecture parsing or any child element compilation fails.
pub(super) fn compile_section(
    compiler: &Compiler,
    node: &XmlNode,
    sec_type: SectionType,
) -> Result<IntermediateSection> {
    let id = node.attribute("Id").map(ToString::to_string);
    let mut section = IntermediateSection::new(sec_type, id.clone());

    let node_platform = node
        .attribute("Platform")
        .or_else(|| node.attribute("Platforms"))
        .or_else(|| node.attribute("InstallerPlatform"));
    let child_pkg_platform = node
        .children
        .iter()
        .find(|c| c.tag == "Package")
        .and_then(|pkg| {
            pkg.attribute("Platform")
                .or_else(|| pkg.attribute("Platforms"))
                .or_else(|| pkg.attribute("InstallerPlatform"))
        });
    let section_arch = match node_platform.or(child_pkg_platform) {
        Some(plt) => Architecture::parse(plt)?,
        None => compiler.target_arch,
    };

    if let Some(ref sec_id) = id {
        section.add_symbol(Symbol::new(format!("{sec_type}"), sec_id));
    }

    let mut tables_map: HashMap<String, IntermediateTable> = HashMap::new();
    if sec_type == SectionType::Product {
        populate_product_properties(
            compiler,
            node,
            node_platform,
            child_pkg_platform,
            section_arch,
            &mut tables_map,
        );
    }
    if sec_type == SectionType::Module {
        populate_module_metadata(compiler, node, node_platform, &mut tables_map);
    }

    compiler.compile_element_tree(node, None, &mut section, &mut tables_map, section_arch)?;

    if sec_type == SectionType::Module {
        attach_module_components(node, &mut tables_map);
    }

    for (_, tbl) in tables_map {
        section.add_table(tbl);
    }

    Ok(section)
}

/// Appends a static-named `Property` record to `prop_table`.
///
/// # Arguments
///
/// * `prop_table` - Mutable `Property` [`IntermediateTable`].
/// * `key` - Static MSI property identifier.
/// * `val` - String property value.
fn push_static_property(prop_table: &mut IntermediateTable, key: &'static str, val: &str) {
    let row = PropertyRow {
        property: PropertyName::from_static(key),
        value: val.to_string(),
    };
    prop_table.push_record(row.to_record());
}

/// Extracts `<Product>` or `WiX` v4 `<Package>` root attributes into `Property` table rows.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `node` - `<Product>` or `<Package>` [`XmlNode`].
/// * `node_platform` - Explicit platform attribute on `node`, if any.
/// * `child_pkg_platform` - Explicit platform attribute on a child `<Package>`, if any.
/// * `section_arch` - Resolved [`Architecture`] for this section.
/// * `tables_map` - Mutable intermediate table map receiving `Property` rows.
fn populate_product_properties(
    compiler: &Compiler,
    node: &XmlNode,
    node_platform: Option<&str>,
    child_pkg_platform: Option<&str>,
    section_arch: Architecture,
    tables_map: &mut HashMap<String, IntermediateTable>,
) {
    let prop_table = tables_map
        .entry("Property".to_string())
        .or_insert_with(|| IntermediateTable::new("Property"));

    for (attr, prop_key) in [
        ("Version", "ProductVersion"),
        ("Name", "ProductName"),
        ("Manufacturer", "Manufacturer"),
        ("UpgradeCode", "UpgradeCode"),
        ("InstallerVersion", "InstallerVersion"),
        ("Compressed", "ProductCompressed"),
        ("Description", "ProductDescription"),
        ("Comments", "ProductComments"),
        ("Keywords", "ProductKeywords"),
    ] {
        if let Some(val) = node.attribute(attr) {
            push_static_property(prop_table, prop_key, val);
        }
    }

    if let Some(code) = node
        .attribute("ProductCode")
        .or_else(|| node.attribute("Id"))
    {
        let effective_code = if code == "*" || code == "?" {
            let name_seed = node.attribute("Name").unwrap_or("Product");
            let mfg_seed = node.attribute("Manufacturer").unwrap_or("Manufacturer");
            let ver_seed = node.attribute("Version").unwrap_or("1.0.0");
            let seed = format!("{name_seed}_{mfg_seed}_{ver_seed}");
            ComponentGuid::generate_deterministic("ProductCode", &seed).to_string()
        } else {
            code.to_string()
        };
        push_static_property(prop_table, "ProductCode", &effective_code);
    }

    if let Some(lang) = node
        .attribute("Language")
        .or_else(|| node.attribute("Languages"))
    {
        push_static_property(prop_table, "ProductLanguage", lang);
    }
    if let Some(cp) = node
        .attribute("Codepage")
        .or_else(|| node.attribute("SummaryCodepage"))
    {
        push_static_property(prop_table, "ProductCodepage", cp);
    }

    if let Some(plt) = node_platform {
        push_static_property(prop_table, "ProductPlatform", plt);
    } else if child_pkg_platform.is_none() && compiler.target_arch != Architecture::X86 {
        push_static_property(
            prop_table,
            "ProductPlatform",
            compiler.target_arch.as_wix_str(),
        );
    }

    let has_explicit_iv = node.attribute("InstallerVersion").is_some()
        || node
            .children
            .iter()
            .any(|c| c.tag == "Package" && c.attribute("InstallerVersion").is_some());
    if !has_explicit_iv && section_arch.min_installer_version() > 200 {
        push_static_property(
            prop_table,
            "InstallerVersion",
            &section_arch.min_installer_version().to_string(),
        );
    }
}

/// Extracts `<Module>` attributes into `ModuleSignature` and `Property` tables.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `node` - `<Module>` [`XmlNode`].
/// * `node_platform` - Optional explicit `Platform` attribute on `node`.
/// * `tables_map` - Mutable intermediate table map.
fn populate_module_metadata(
    compiler: &Compiler,
    node: &XmlNode,
    node_platform: Option<&str>,
    tables_map: &mut HashMap<String, IntermediateTable>,
) {
    let mod_id = node
        .attribute("Id")
        .or_else(|| node.attribute("Guid"))
        .unwrap_or("Module");
    let lang_val: i16 = node
        .attribute("Language")
        .and_then(|l| l.parse().ok())
        .unwrap_or(1033);
    let ver_val = node.attribute("Version").unwrap_or("1.0.0");

    let sig_row = ModuleSignatureRow {
        module_id: mod_id.to_string(),
        language: lang_val,
        version: ver_val.to_string(),
    };
    tables_map
        .entry("ModuleSignature".to_string())
        .or_insert_with(|| IntermediateTable::new("ModuleSignature"))
        .push_record(sig_row.to_record());

    let prop_table = tables_map
        .entry("Property".to_string())
        .or_insert_with(|| IntermediateTable::new("Property"));

    for (attr, prop_key) in [
        ("Version", "ModuleVersion"),
        ("Language", "ModuleLanguage"),
        ("Manufacturer", "ModuleManufacturer"),
    ] {
        if let Some(val) = node.attribute(attr) {
            push_static_property(prop_table, prop_key, val);
        }
    }
    if let Some(guid) = node.attribute("Guid").or_else(|| node.attribute("Id")) {
        push_static_property(prop_table, "ModuleId", guid);
    }
    if let Some(cp) = node
        .attribute("Codepage")
        .or_else(|| node.attribute("SummaryCodepage"))
    {
        push_static_property(prop_table, "ModuleCodepage", cp);
    }
    if let Some(plt) = node_platform {
        push_static_property(prop_table, "ModulePlatform", plt);
    } else if compiler.target_arch != Architecture::X86 {
        push_static_property(
            prop_table,
            "ModulePlatform",
            compiler.target_arch.as_wix_str(),
        );
    }
}

/// Populates `ModuleComponents` rows for all components compiled inside a `<Module>` section.
///
/// # Arguments
///
/// * `node` - `<Module>` [`XmlNode`].
/// * `tables_map` - Mutable intermediate table map containing `Component` rows.
fn attach_module_components(node: &XmlNode, tables_map: &mut HashMap<String, IntermediateTable>) {
    let mod_id = node
        .attribute("Id")
        .or_else(|| node.attribute("Guid"))
        .unwrap_or("Module");
    let lang_val: i16 = node
        .attribute("Language")
        .and_then(|l| l.parse().ok())
        .unwrap_or(1033);

    if let Some(comp_table) = tables_map.get("Component") {
        let comp_names: Vec<String> = comp_table
            .records
            .iter()
            .map(|r| {
                r.fields()
                    .first()
                    .cloned()
                    .unwrap_or_default()
                    .to_string()
                    .trim_matches('\x27')
                    .to_string()
            })
            .collect();
        let mod_comp_table = tables_map
            .entry("ModuleComponents".to_string())
            .or_insert_with(|| IntermediateTable::new("ModuleComponents"));
        for c_name in comp_names {
            let mc_row = ModuleComponentsRow {
                component: c_name,
                module_id: mod_id.to_string(),
                language: lang_val,
            };
            mod_comp_table.push_record(mc_row.to_record());
        }
    }
}

/// Compiles a nested `<Package>` metadata element inside `<Product>` or `<Module>`.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<Package>` [`XmlNode`].
/// * `parent_id` - Enclosing parent identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when package metadata and children have been compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Platform` is invalid or child element compilation fails.
pub(super) fn compile_package_element(
    compiler: &Compiler,
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let prop_table = tables
        .entry("Property".to_string())
        .or_insert_with(|| IntermediateTable::new("Property"));

    for (attr, prop_key) in [
        ("InstallerVersion", "InstallerVersion"),
        ("Compressed", "ProductCompressed"),
        ("Description", "ProductDescription"),
        ("Comments", "ProductComments"),
        ("Keywords", "ProductKeywords"),
        ("Manufacturer", "Manufacturer"),
        ("InstallPrivileges", "InstallPrivileges"),
    ] {
        if let Some(val) = child.attribute(attr) {
            push_static_property(prop_table, prop_key, val);
        }
    }
    if let Some(lang) = child
        .attribute("Languages")
        .or_else(|| child.attribute("Language"))
    {
        push_static_property(prop_table, "ProductLanguage", lang);
    }
    if let Some(plt) = child
        .attribute("Platform")
        .or_else(|| child.attribute("Platforms"))
        .or_else(|| child.attribute("InstallerPlatform"))
    {
        let _arch = Architecture::parse(plt)?;
        push_static_property(prop_table, "ProductPlatform", plt);
    }
    if let Some(cp) = child
        .attribute("SummaryCodepage")
        .or_else(|| child.attribute("Codepage"))
    {
        push_static_property(prop_table, "ProductCodepage", cp);
    }
    if let Some(scope) = child.attribute("InstallScope") {
        if scope.eq_ignore_ascii_case("perMachine") {
            push_static_property(prop_table, "ALLUSERS", "1");
        } else if scope.eq_ignore_ascii_case("perUser") {
            push_static_property(prop_table, "MSIINSTALLPERUSER", "1");
        }
    }

    compiler.compile_element_tree(child, parent_id, section, tables, section_arch)
}

/// Compiles a `<Property>` element and any nested `AppSearch` locator children.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<Property>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when the property and nested search elements are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` is missing/invalid or nested search compilation fails.
pub(super) fn compile_property(
    compiler: &Compiler,
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let prop_id_str = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "Property".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let prop_val = child.attribute("Value").unwrap_or("");
    let prop_name = PropertyName::new(prop_id_str)?;
    section.add_symbol(Symbol::new("Property", prop_id_str));

    let has_search_children = child.children.iter().any(|c| {
        matches!(
            c.tag.as_str(),
            "RegistrySearch"
                | "DirectorySearch"
                | "FileSearch"
                | "IniFileSearch"
                | "ComponentSearch"
        )
    });

    if !prop_val.is_empty() || !has_search_children {
        let row = PropertyRow {
            property: prop_name,
            value: prop_val.to_string(),
        };
        tables
            .entry("Property".to_string())
            .or_insert_with(|| IntermediateTable::new("Property"))
            .push_record(row.to_record());
    }

    compiler.compile_element_tree(child, Some(prop_id_str), section, tables, section_arch)
}

/// Compiles a `<WixVariable>` element into `WixVariable` table.
///
/// # Arguments
///
/// * `child` - `<WixVariable>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when the variable row is emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_wix_variable(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let var_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "WixVariable".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let val = child.attribute("Value").unwrap_or(child.text.as_str());
    let overridable = child
        .attribute("Overridable")
        .is_some_and(|v| v.eq_ignore_ascii_case("yes"));

    section.add_symbol(Symbol::new("WixVariable", var_id));

    let rec = Record::with_fields(vec![
        FieldValue::String(var_id.to_string()),
        FieldValue::String(val.to_string()),
        FieldValue::Short(i16::from(overridable)),
    ]);
    tables
        .entry("WixVariable".to_string())
        .or_insert_with(|| IntermediateTable::new("WixVariable"))
        .push_record(rec);
    Ok(())
}

/// Compiles a `<Launch>` or top-level `<Condition>` element into `LaunchCondition` table.
///
/// # Arguments
///
/// * `child` - `<Launch>` or `<Condition>` [`XmlNode`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_launch_condition(
    child: &XmlNode,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let message = child
        .attribute("Message")
        .unwrap_or("System requirements not met.");
    let trimmed_text = child.text.trim();
    let condition = child
        .attribute("Condition")
        .unwrap_or(if trimmed_text.is_empty() {
            "1"
        } else {
            trimmed_text
        });
    let rec = Record::with_fields(vec![
        FieldValue::String(condition.to_string()),
        FieldValue::String(message.to_string()),
    ]);
    tables
        .entry("LaunchCondition".to_string())
        .or_insert_with(|| IntermediateTable::new("LaunchCondition"))
        .push_record(rec);
}

/// Compiles a `<SetProperty>` syntactic-sugar element into Type 51 `CustomAction` + `InstallExecuteSequence`.
///
/// # Arguments
///
/// * `child` - `<SetProperty>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `CustomAction` and `InstallExecuteSequence` rows are emitted.
///
/// # Errors
///
/// Returns [`MsiError`] if the synthesized action name fails `SequenceRow` validation.
pub(super) fn compile_set_property(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let prop = child
        .attribute("Id")
        .or_else(|| child.attribute("Property"))
        .unwrap_or("PROP");
    let val = child.attribute("Value").unwrap_or("");
    let action_name = child
        .attribute("Action")
        .map_or_else(|| format!("Set_{prop}"), ToString::to_string);

    section.add_symbol(Symbol::new("CustomAction", &action_name));

    let ca_rec = Record::with_fields(vec![
        FieldValue::String(action_name.clone()),
        FieldValue::Short(51),
        FieldValue::String(prop.to_string()),
        FieldValue::String(val.to_string()),
        FieldValue::Null,
    ]);
    tables
        .entry("CustomAction".to_string())
        .or_insert_with(|| IntermediateTable::new("CustomAction"))
        .push_record(ca_rec);

    let seq_num = child.attribute("Sequence").and_then(|s| s.parse().ok());
    let cond = child
        .children
        .iter()
        .find(|c| c.tag == "Condition")
        .map(|c| c.text.clone())
        .or_else(|| child.attribute("Condition").map(ToString::to_string));
    let seq_row = SequenceRow::new(&action_name, cond, seq_num)?;
    tables
        .entry("InstallExecuteSequence".to_string())
        .or_insert_with(|| IntermediateTable::new("InstallExecuteSequence"))
        .push_record(seq_row.to_record());
    Ok(())
}

/// Compiles a `<SetDirectory>` syntactic-sugar element into Type 35 `CustomAction` + `InstallExecuteSequence`.
///
/// # Arguments
///
/// * `child` - `<SetDirectory>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `CustomAction` and `InstallExecuteSequence` rows are emitted.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` is missing or sequence row creation fails.
pub(super) fn compile_set_directory(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let dir_id_str = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "SetDirectory".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let value = child.attribute("Value").unwrap_or("");
    let action_name = child
        .attribute("Action")
        .map_or_else(|| format!("SetDirectory_{dir_id_str}"), ToString::to_string);

    section.add_symbol(Symbol::new("CustomAction", &action_name));
    section.add_reference(Reference::new("Directory", dir_id_str));

    let rec = Record::with_fields(vec![
        FieldValue::String(action_name.clone()),
        FieldValue::Short(35),
        FieldValue::String(dir_id_str.to_string()),
        FieldValue::String(value.to_string()),
        FieldValue::Null,
    ]);
    tables
        .entry("CustomAction".to_string())
        .or_insert_with(|| IntermediateTable::new("CustomAction"))
        .push_record(rec);

    let seq_num: Option<i16> = child.attribute("Sequence").and_then(|s| s.parse().ok());
    let cond = child
        .children
        .iter()
        .find(|c| c.tag == "Condition")
        .map(|c| c.text.clone())
        .or_else(|| child.attribute("Condition").map(ToString::to_string));
    let seq_row = SequenceRow::new(&action_name, cond, seq_num)?;
    tables
        .entry("InstallExecuteSequence".to_string())
        .or_insert_with(|| IntermediateTable::new("InstallExecuteSequence"))
        .push_record(seq_row.to_record());
    Ok(())
}
