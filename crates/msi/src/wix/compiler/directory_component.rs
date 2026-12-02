//! Directory, component, folder, shortcut, file-copy/move/remove, and symlink compilers.

use super::{format_msi_filename, Compiler};
use crate::database::summary_info::{Architecture, ComponentBitnessRule};
use crate::database::tables::core::{ComponentRow, DirectoryRow};
use crate::database::tables::file_mgmt::{CreateFolderRow, RemoveFileRow};
use crate::database::tables::posix::PosixSymlinkRow;
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::types::{
    generate_deterministic_id, ComponentGuid, ComponentName, DirectoryId,
};
use crate::error::{MsiError, Result};
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Reference, SourceSpan, Symbol};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Compiles a `<StandardDirectory>` element (mapping `*6432Folder` aliases per target architecture).
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<StandardDirectory>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when the standard directory reference and child subtree are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` is missing/invalid or child compilation fails.
pub(super) fn compile_standard_directory(
    compiler: &Compiler,
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let raw_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "StandardDirectory".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let mapped_id = match raw_id {
        "ProgramFiles6432Folder" => section_arch.default_program_files_folder_id(),
        "CommonFiles6432Folder" => section_arch.default_common_files_folder_id(),
        other => other,
    };
    let dir_id = DirectoryId::new(mapped_id)?;
    let span = SourceSpan::new(child.line, child.column);
    section.add_reference(Reference::with_span("Directory", dir_id.as_str(), span));
    compiler.compile_element_tree(child, Some(dir_id.as_str()), section, tables, section_arch)
}

/// Compiles a `<Directory>` element and its nested children.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<Directory>` [`XmlNode`].
/// * `parent_id` - Optional parent directory identifier.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when `Directory` row and child subtree are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` is missing/invalid or child compilation fails.
pub(super) fn compile_directory(
    compiler: &Compiler,
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let dir_id_str = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "Directory".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let dir_name = child.attribute("Name").unwrap_or(dir_id_str);
    let dir_id = DirectoryId::new(dir_id_str)?;
    let parent_dir = parent_id.map(DirectoryId::from_validated);

    section.add_symbol(Symbol::new("Directory", dir_id.as_str()));
    if let Some(ref p) = parent_dir {
        section.add_reference(Reference::new("Directory", p.as_str()));
    }

    let default_dir = child
        .attribute("ShortName")
        .map_or_else(|| dir_name.to_string(), |sn| format!("{sn}|{dir_name}"));
    let row = DirectoryRow {
        directory: dir_id,
        directory_parent: parent_dir,
        default_dir,
    };
    tables
        .entry("Directory".to_string())
        .or_insert_with(|| IntermediateTable::new("Directory"))
        .push_record(row.to_record());

    compiler.compile_element_tree(child, Some(dir_id_str), section, tables, section_arch)
}

/// Compiles a `<DirectoryRef>` element and its nested children.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<DirectoryRef>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when the directory reference and child subtree are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` is missing/invalid or child compilation fails.
pub(super) fn compile_directory_ref(
    compiler: &Compiler,
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let dir_id_str = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "DirectoryRef".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let dir_id = DirectoryId::new(dir_id_str)?;
    let span = SourceSpan::new(child.line, child.column);
    section.add_reference(Reference::with_span("Directory", dir_id.as_str(), span));
    compiler.compile_element_tree(child, Some(dir_id.as_str()), section, tables, section_arch)
}

/// Parses MSI `Component.Attributes` bitflags for `child` per Microsoft's Component Table specification.
///
/// # Arguments
///
/// * `child` - `<Component>` [`XmlNode`].
/// * `is_64bit_comp` - Whether `msidbComponentAttributes64bit` (`0x0100`) is active.
///
/// # Returns
///
/// Combined `i16` bitmask for `Component.Attributes`.
fn parse_component_attributes(child: &XmlNode, is_64bit_comp: bool) -> i16 {
    use crate::database::tables::bitflags::ComponentAttributes;

    let mut comp_attrs = if is_64bit_comp {
        ComponentAttributes::SIXTY_FOUR_BIT.bits()
    } else {
        0
    };
    for (attr, bit) in [
        (
            "SharedDllRefCount",
            ComponentAttributes::SHAREDDLLREFCOUNT.bits(),
        ),
        ("Permanent", ComponentAttributes::PERMANENT.bits()),
        ("Transitive", ComponentAttributes::TRANSITIVE.bits()),
        ("NeverOverwrite", ComponentAttributes::NEVEROVERWRITE.bits()),
        (
            "DisableRegistryReflection",
            ComponentAttributes::DISABLE_REGISTRY_REFLECTION.bits(),
        ),
        (
            "UninstallWhenSuperseded",
            ComponentAttributes::UNINSTALL_ON_SUPERCEDENCE.bits(),
        ),
        ("Shared", ComponentAttributes::SHARED.bits()),
    ] {
        if child
            .attribute(attr)
            .is_some_and(|s| s.eq_ignore_ascii_case("yes"))
        {
            comp_attrs |= bit;
        }
    }
    match child.attribute("Location") {
        Some("source") => comp_attrs |= ComponentAttributes::SOURCEONLY.bits(),
        Some("either") => comp_attrs |= ComponentAttributes::OPTIONAL.bits(),
        _ => {}
    }
    comp_attrs
}

/// Resolves a `<Component>` identifier from explicit `Id`, its key/first `<File>`, or deterministic resource hash.
pub(super) fn resolve_component_id(child: &XmlNode) -> Result<String> {
    if let Some(id) = child.attribute("Id") {
        return Ok(id.to_string());
    }
    if let Some(kp_file) = child
        .children
        .iter()
        .find(|c| {
            c.tag == "File"
                && c.attribute("KeyPath")
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
        })
        .or_else(|| child.children.iter().find(|c| c.tag == "File"))
    {
        return super::media_payload::resolve_file_id(kp_file);
    }
    if let Some(res) = child.children.iter().find(|c| {
        matches!(
            c.tag.as_str(),
            "RegistryValue"
                | "RegistryKey"
                | "CreateFolder"
                | "ServiceInstall"
                | "Environment"
                | "ODBCDataSource"
        )
    }) {
        let seed = format!(
            "{}_{}_{}_{}",
            child.attribute("Directory").unwrap_or("TARGETDIR"),
            res.tag,
            res.attribute("Key")
                .or_else(|| res.attribute("Name"))
                .or_else(|| res.attribute("Id"))
                .unwrap_or(""),
            res.attribute("Value").unwrap_or("")
        );
        return Ok(generate_deterministic_id("cmp", &seed));
    }
    Err(MsiError::WixCompiler {
        element: "Component".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })
}

/// Resolves the `Component.KeyPath` and optional `msidbComponentAttributesRegistryKeyPath` (`0x0004`) bit after child resources are compiled.
fn finalize_component_keypath(
    child: &XmlNode,
    comp_id: &str,
    comp_record_idx: usize,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    if child
        .attribute("KeyPath")
        .is_some_and(|kp| kp.eq_ignore_ascii_case("yes") || kp.eq_ignore_ascii_case("no"))
    {
        return;
    }

    // 1. Explicit KeyPath="yes" on a child File
    if let Some(fid) = child
        .children
        .iter()
        .find(|sub| {
            sub.tag == "File"
                && sub
                    .attribute("KeyPath")
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
        })
        .and_then(|sub| super::media_payload::resolve_file_id(sub).ok())
    {
        set_component_keypath(comp_record_idx, &fid, 0, tables);
        return;
    }

    // 2. Explicit KeyPath="yes" recorded in _WixComponentRegistryKeyPath
    let explicit_reg_kp = tables.get("_WixComponentRegistryKeyPath").and_then(|t| {
        t.records
            .iter()
            .find(|r| r.get_str(0) == Some(comp_id))
            .and_then(|r| Some((r.get_str(1)?.to_string(), r.get_i16(2).unwrap_or(0x0004))))
    });
    if let Some((reg_id, attr_bit)) = explicit_reg_kp {
        set_component_keypath(comp_record_idx, &reg_id, attr_bit, tables);
        return;
    }

    // 3. Default to first File belonging to this component (unless KeyPath="no" on that File)
    let first_eligible_file = child
        .children
        .iter()
        .find(|c| {
            c.tag == "File"
                && !c
                    .attribute("KeyPath")
                    .is_some_and(|v| v.eq_ignore_ascii_case("no"))
        })
        .and_then(|f| super::media_payload::resolve_file_id(f).ok());
    if let Some(fid) = first_eligible_file {
        set_component_keypath(comp_record_idx, &fid, 0, tables);
        return;
    }

    // 4. If component has no File rows and no CreateFolder, use first Registry or ODBCDataSource row as keypath
    let has_create_folder = child.children.iter().any(|c| c.tag == "CreateFolder");
    if !has_create_folder {
        let first_reg = tables.get("Registry").and_then(|t| {
            t.records
                .iter()
                .find(|r| r.get_str(5) == Some(comp_id))
                .and_then(|r| r.get_str(0))
                .map(str::to_string)
        });
        if let Some(reg_id) = first_reg {
            set_component_keypath(comp_record_idx, &reg_id, 0x0004, tables);
            return;
        }
        let first_odbc = tables.get("ODBCDataSource").and_then(|t| {
            t.records
                .iter()
                .find(|r| r.get_str(1) == Some(comp_id))
                .and_then(|r| r.get_str(0))
                .map(str::to_string)
        });
        if let Some(odbc_id) = first_odbc {
            set_component_keypath(comp_record_idx, &odbc_id, 0x0020, tables);
        }
    }
}

/// Sets `Component.KeyPath` to `key_path` and ORs `extra_attr_bit` (`0x0004` for `Registry`, `0x0020` for `ODBCDataSource`) into `Component.Attributes`.
fn set_component_keypath(
    comp_record_idx: usize,
    key_path: &str,
    extra_attr_bit: i16,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    for rec in tables
        .get_mut("Component")
        .into_iter()
        .flat_map(|t| t.records.iter_mut().skip(comp_record_idx).take(1))
    {
        if extra_attr_bit != 0 {
            let cur_attrs = rec.get_i16(3).unwrap_or(0);
            crate::error::slice_set(
                rec.fields_mut(),
                3,
                FieldValue::Short(cur_attrs | extra_attr_bit),
            );
        }
        crate::error::slice_set(
            rec.fields_mut(),
            5,
            FieldValue::String(key_path.to_string()),
        );
    }
}

/// Looks up the `Directory_` column of an already-emitted `Component` row by its `Component` ID.
fn lookup_component_directory<'a>(
    tables: &'a HashMap<String, IntermediateTable>,
    comp_id: Option<&'a str>,
) -> Option<&'a str> {
    let cid = comp_id?;
    tables
        .get("Component")?
        .records
        .iter()
        .find(|r| r.get_str(0) == Some(cid))
        .and_then(|r| r.get_str(2))
}

/// Compiles a `<Component>` element and its nested resource children.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<Component>` [`XmlNode`].
/// * `parent_id` - Enclosing directory identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when `Component` row and child resources are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id`, `Guid`, or `Win64`/`Bitness` attributes are invalid.
pub(super) fn compile_component(
    compiler: &Compiler,
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let resolved_comp_id = resolve_component_id(child)?;
    let comp_id_str = resolved_comp_id.as_str();
    let comp_name = ComponentName::new(comp_id_str)?;
    let dir_id = child
        .attribute("Directory")
        .map(DirectoryId::new)
        .transpose()?
        .unwrap_or_else(|| {
            parent_id.map_or_else(
                || DirectoryId::from_static("TARGETDIR"),
                DirectoryId::from_validated,
            )
        });

    let bitness_rule = ComponentBitnessRule::parse_from_attributes(
        "Component",
        child.attribute("Win64"),
        child.attribute("Bitness"),
    )?;
    let is_64bit_comp = bitness_rule.resolve_is_64bit(section_arch);

    let comp_guid = match child.attribute("Guid") {
        Some("") => None,
        None | Some("*" | "?") => {
            let ns_seed = if is_64bit_comp {
                format!("{}_{}", dir_id.as_str(), section_arch.as_wix_str())
            } else {
                dir_id.as_str().to_string()
            };
            Some(ComponentGuid::generate_deterministic(&ns_seed, comp_id_str))
        }
        Some(g) => Some(ComponentGuid::parse(g)?),
    };

    let comp_attrs = parse_component_attributes(child, is_64bit_comp);
    let comp_cond = child
        .children
        .iter()
        .find(|c| c.tag == "Condition")
        .map(|c| c.text.clone())
        .or_else(|| child.attribute("Condition").map(ToString::to_string));

    section.add_symbol(Symbol::new("Component", comp_name.as_str()));
    section.add_reference(Reference::new("Directory", dir_id.as_str()));

    let row = ComponentRow {
        component: comp_name.clone(),
        component_id: comp_guid,
        directory: dir_id,
        attributes: comp_attrs,
        condition: comp_cond,
        key_path: child.attribute("KeyPath").map(ToString::to_string),
    };
    let comp_record_idx = {
        let comp_tbl = tables
            .entry("Component".to_string())
            .or_insert_with(|| IntermediateTable::new("Component"));
        let idx = comp_tbl.records.len();
        comp_tbl.push_record(row.to_record());
        idx
    };

    compiler.compile_element_tree(
        child,
        Some(comp_name.as_str()),
        section,
        tables,
        section_arch,
    )?;

    finalize_component_keypath(child, comp_name.as_str(), comp_record_idx, tables);
    Ok(())
}

/// Compiles a `<ComponentGroup>` element and its member/nested group references.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<ComponentGroup>` [`XmlNode`].
/// * `parent_id` - Optional inherited directory identifier.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when `_ComponentGroupMember`/`_ComponentGroupNested` rows and children are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id`, `Directory`, or child component identifiers are invalid.
pub(super) fn compile_component_group(
    compiler: &Compiler,
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let group_id_str = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "ComponentGroup".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let span = SourceSpan::new(child.line, child.column);
    section.add_symbol(Symbol::with_span("ComponentGroup", group_id_str, span));
    let comp_dir = child.attribute("Directory").or(parent_id);
    if let Some(dir) = child.attribute("Directory") {
        let dir_id = DirectoryId::new(dir)?;
        section.add_reference(Reference::with_span("Directory", dir_id.as_str(), span));
    }

    for sub in &child.children {
        let sub_span = SourceSpan::new(sub.line, sub.column);
        if sub.tag == "ComponentRef" {
            if let Some(comp_ref_id) = sub.attribute("Id") {
                let comp_name = ComponentName::new(comp_ref_id)?;
                section.add_reference(Reference::with_span(
                    "Component",
                    comp_name.as_str(),
                    sub_span,
                ));
                tables
                    .entry("_ComponentGroupMember".to_string())
                    .or_insert_with(|| IntermediateTable::new("_ComponentGroupMember"))
                    .push_record(Record::with_fields(vec![
                        FieldValue::String(group_id_str.to_string()),
                        FieldValue::String(comp_name.as_str().to_string()),
                    ]));
            }
        } else if sub.tag == "Component" {
            let comp_id = resolve_component_id(sub)?;
            let comp_name = ComponentName::new(&comp_id)?;
            tables
                .entry("_ComponentGroupMember".to_string())
                .or_insert_with(|| IntermediateTable::new("_ComponentGroupMember"))
                .push_record(Record::with_fields(vec![
                    FieldValue::String(group_id_str.to_string()),
                    FieldValue::String(comp_name.as_str().to_string()),
                ]));
        } else if sub.tag == "ComponentGroupRef" {
            let cg_ref_id = sub.attribute("Id").unwrap_or("");
            section.add_reference(Reference::with_span("ComponentGroup", cg_ref_id, sub_span));
            tables
                .entry("_ComponentGroupNested".to_string())
                .or_insert_with(|| IntermediateTable::new("_ComponentGroupNested"))
                .push_record(Record::with_fields(vec![
                    FieldValue::String(group_id_str.to_string()),
                    FieldValue::String(cg_ref_id.to_string()),
                ]));
        }
    }

    compiler.compile_element_tree(child, comp_dir, section, tables, section_arch)
}

/// Compiles a standalone `<ComponentGroupRef>` element.
///
/// # Arguments
///
/// * `child` - `<ComponentGroupRef>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
///
/// # Returns
///
/// `Ok(())` when the `ComponentGroup` reference is recorded.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_component_group_ref(
    child: &XmlNode,
    section: &mut IntermediateSection,
) -> Result<()> {
    let group_ref_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "ComponentGroupRef".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let span = SourceSpan::new(child.line, child.column);
    section.add_reference(Reference::with_span("ComponentGroup", group_ref_id, span));
    Ok(())
}

/// Compiles a `<CreateFolder>` element into `CreateFolder` table.
///
/// # Arguments
///
/// * `child` - `<CreateFolder>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `CreateFolder` row is emitted.
///
/// # Errors
///
/// Returns [`MsiError`] if `Directory` fails identifier validation.
pub(super) fn compile_create_folder(
    child: &XmlNode,
    parent_id: Option<&str>,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let dir_id_str = child
        .attribute("Directory")
        .map(ToString::to_string)
        .or_else(|| lookup_component_directory(tables, parent_id).map(ToString::to_string))
        .unwrap_or_else(|| parent_id.unwrap_or("TARGETDIR").to_string());
    let comp_name = parent_id.map_or_else(
        || ComponentName::from_static("DefaultComp"),
        ComponentName::from_validated,
    );
    let row = CreateFolderRow {
        directory: DirectoryId::new(&dir_id_str)?,
        component: comp_name,
    };
    tables
        .entry("CreateFolder".to_string())
        .or_insert_with(|| IntermediateTable::new("CreateFolder"))
        .push_record(row.to_record());
    Ok(())
}

/// Compiles a `<RemoveFolder>` element into `RemoveFile` table.
///
/// # Arguments
///
/// * `child` - `<RemoveFolder>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `RemoveFile` folder-removal row is emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_remove_folder(
    child: &XmlNode,
    parent_id: Option<&str>,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let rem_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "RemoveFolder".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let dir_prop = child
        .attribute("Directory")
        .or_else(|| child.attribute("Property"))
        .map(ToString::to_string)
        .or_else(|| lookup_component_directory(tables, parent_id).map(ToString::to_string))
        .unwrap_or_else(|| parent_id.unwrap_or("TARGETDIR").to_string());
    let comp_name = parent_id.map_or_else(
        || ComponentName::from_static("DefaultComp"),
        ComponentName::from_validated,
    );
    let on_mode = match child.attribute("On") {
        Some("install") => 2,
        Some("uninstall") => 1,
        _ => 3,
    };
    let row = RemoveFileRow {
        file_key: rem_id.to_string(),
        component: comp_name,
        file_name: None,
        dir_property: dir_prop,
        install_mode: on_mode,
    };
    tables
        .entry("RemoveFile".to_string())
        .or_insert_with(|| IntermediateTable::new("RemoveFile"))
        .push_record(row.to_record());
    Ok(())
}

/// Compiles a `<Shortcut>` element into `Shortcut` table.
///
/// # Arguments
///
/// * `child` - `<Shortcut>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_shortcut(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let comp_name = parent_id.unwrap_or("DefaultComp");
    let sc_name_attr = child.attribute("Name");
    let sc_target = child.attribute("Target").unwrap_or("");
    let sc_dir = child.attribute("Directory").unwrap_or("ProgramMenuFolder");
    let sc_id = child.attribute("Id").map_or_else(
        || {
            let seed = format!(
                "{}_{}_{}_{}",
                comp_name,
                sc_dir,
                sc_name_attr.unwrap_or(""),
                sc_target
            );
            generate_deterministic_id("sc", &seed)
        },
        ToString::to_string,
    );
    let sc_name = sc_name_attr.unwrap_or(&sc_id);
    let sc_desc = child.attribute("Description").map(ToString::to_string);
    let sc_args = child.attribute("Arguments").map(ToString::to_string);
    let sc_icon = child.attribute("Icon").map(ToString::to_string);
    let sc_icon_index = child
        .attribute("IconIndex")
        .and_then(|v| v.parse::<i16>().ok());
    let sc_show = match child
        .attribute("Show")
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("minimized") => Some(7i16),
        Some("maximized") => Some(3i16),
        Some("normal") => Some(1i16),
        _ => None,
    };
    let sc_wkdir = child
        .attribute("WorkingDirectory")
        .or_else(|| child.attribute("WkDir"))
        .map(ToString::to_string);

    section.add_symbol(Symbol::new("Shortcut", &sc_id));
    section.add_reference(Reference::new("Component", comp_name));
    section.add_reference(Reference::new("Directory", sc_dir));
    if let Some(ref wd) = sc_wkdir {
        section.add_reference(Reference::new("Directory", wd));
    }
    if let Some(ref ic) = sc_icon {
        section.add_reference(Reference::new("Icon", ic));
    }

    let existing_sc_names: Vec<String> = tables
        .get("Shortcut")
        .map(|t| {
            t.records
                .iter()
                .filter(|r| r.get(1) == Some(&FieldValue::String(sc_dir.to_string())))
                .filter_map(|r| r.get(2).map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let sc_name_str =
        format_msi_filename(child.attribute("ShortName"), sc_name, &existing_sc_names);
    let rec = Record::with_fields(vec![
        FieldValue::String(sc_id),
        FieldValue::String(sc_dir.to_string()),
        FieldValue::String(sc_name_str),
        FieldValue::String(comp_name.to_string()),
        FieldValue::String(sc_target.to_string()),
        sc_args.map_or(FieldValue::Null, FieldValue::String),
        sc_desc.map_or(FieldValue::Null, FieldValue::String),
        FieldValue::Null,
        sc_icon.map_or(FieldValue::Null, FieldValue::String),
        sc_icon_index.map_or(FieldValue::Null, FieldValue::Short),
        sc_show.map_or(FieldValue::Null, FieldValue::Short),
        sc_wkdir.map_or(FieldValue::Null, FieldValue::String),
    ]);
    tables
        .entry("Shortcut".to_string())
        .or_insert_with(|| IntermediateTable::new("Shortcut"))
        .push_record(rec);
}

/// Compiles a `<CopyFile>` element into `DuplicateFile` or `MoveFile` table.
///
/// # Arguments
///
/// * `child` - `<CopyFile>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_copy_file(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("CopyFile1");
    let comp = parent_id.unwrap_or("DefaultComp");
    section.add_symbol(Symbol::new("CopyFile", id));
    section.add_reference(Reference::new("Component", comp));

    if let Some(file_id) = child.attribute("FileId") {
        let dest_name = child.attribute("DestinationName");
        let dest_folder = child
            .attribute("DestinationDirectory")
            .or_else(|| child.attribute("DestinationProperty"));
        let rec = Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            FieldValue::String(comp.to_string()),
            FieldValue::String(file_id.to_string()),
            dest_name.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            dest_folder.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
        ]);
        tables
            .entry("DuplicateFile".to_string())
            .or_insert_with(|| IntermediateTable::new("DuplicateFile"))
            .push_record(rec);
    } else {
        let src_name = child.attribute("SourceName").unwrap_or("*");
        let dest_name = child.attribute("DestinationName").unwrap_or(src_name);
        let src_folder = child
            .attribute("SourceDirectory")
            .or_else(|| child.attribute("SourceProperty"))
            .unwrap_or("TARGETDIR");
        let dest_folder = child
            .attribute("DestinationDirectory")
            .or_else(|| child.attribute("DestinationProperty"))
            .unwrap_or("TARGETDIR");
        let delete = child
            .attribute("Delete")
            .is_some_and(|s| s.eq_ignore_ascii_case("yes"));
        let rec = Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            FieldValue::String(comp.to_string()),
            FieldValue::String(src_name.to_string()),
            FieldValue::String(dest_name.to_string()),
            FieldValue::String(src_folder.to_string()),
            FieldValue::String(dest_folder.to_string()),
            FieldValue::Short(i16::from(delete)),
        ]);
        tables
            .entry("MoveFile".to_string())
            .or_insert_with(|| IntermediateTable::new("MoveFile"))
            .push_record(rec);
    }
}

/// Compiles a `<MoveFile>` element into `MoveFile` table.
///
/// # Arguments
///
/// * `child` - `<MoveFile>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_move_file(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("MoveFile1");
    let comp = parent_id.unwrap_or("DefaultComp");
    let src_name = child.attribute("SourceName").unwrap_or("*");
    let dest_name = child.attribute("DestName").unwrap_or(src_name);
    let src_folder = child.attribute("SourceFolder").unwrap_or("TARGETDIR");
    let dest_folder = child.attribute("DestFolder").unwrap_or("TARGETDIR");

    section.add_symbol(Symbol::new("MoveFile", id));
    section.add_reference(Reference::new("Component", comp));

    let rec = Record::with_fields(vec![
        FieldValue::String(id.to_string()),
        FieldValue::String(comp.to_string()),
        FieldValue::String(src_name.to_string()),
        FieldValue::String(dest_name.to_string()),
        FieldValue::String(src_folder.to_string()),
        FieldValue::String(dest_folder.to_string()),
        FieldValue::Short(1),
    ]);
    tables
        .entry("MoveFile".to_string())
        .or_insert_with(|| IntermediateTable::new("MoveFile"))
        .push_record(rec);
}

/// Compiles a `<RemoveFile>` element into `RemoveFile` table.
///
/// # Arguments
///
/// * `child` - `<RemoveFile>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_remove_file(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("RemoveFile1");
    let comp = parent_id.unwrap_or("DefaultComp");
    let comp_obj = parent_id.map_or_else(
        || ComponentName::from_static("DefaultComp"),
        ComponentName::from_validated,
    );
    let dir = child
        .attribute("Directory")
        .or_else(|| child.attribute("Property"))
        .unwrap_or("TARGETDIR");
    let mode: i16 = match child.attribute("On").unwrap_or("uninstall") {
        "install" => 1,
        "both" => 3,
        _ => 2,
    };

    section.add_symbol(Symbol::new("RemoveFile", id));
    section.add_reference(Reference::new("Component", comp));

    let row = RemoveFileRow {
        file_key: id.to_string(),
        component: comp_obj,
        file_name: child.attribute("Name").map(ToString::to_string),
        dir_property: dir.to_string(),
        install_mode: mode,
    };
    tables
        .entry("RemoveFile".to_string())
        .or_insert_with(|| IntermediateTable::new("RemoveFile"))
        .push_record(row.to_record());
}

/// Compiles a `<SymbolicLink>` or `<Hardlink>` element into `PosixSymlink` table.
///
/// # Arguments
///
/// * `child` - `<SymbolicLink>` or `<Hardlink>` [`XmlNode`].
/// * `parent_id` - Enclosing component or directory identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `PosixSymlink` row is emitted.
///
/// # Errors
///
/// Returns [`MsiError`] if `Directory` fails identifier validation.
pub(super) fn compile_symlink(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let id = child.attribute("Id").unwrap_or("Symlink1");
    let target = child
        .attribute("Target")
        .or_else(|| child.attribute("TargetPath"))
        .unwrap_or("");
    let dir = child
        .attribute("Directory")
        .or(parent_id)
        .unwrap_or("TARGETDIR");
    let name = child.attribute("Name").unwrap_or(id);
    let comp = parent_id.unwrap_or("DefaultComp");
    let comp_obj = parent_id.map_or_else(
        || ComponentName::from_static("DefaultComp"),
        ComponentName::from_validated,
    );

    section.add_symbol(Symbol::new("SymbolicLink", id));
    section.add_reference(Reference::new("Component", comp));

    let row = PosixSymlinkRow {
        symlink_key: id.to_string(),
        target_path: target.to_string(),
        link_directory: DirectoryId::new(dir)?,
        link_name: name.to_string(),
        component: comp_obj,
    };
    tables
        .entry("PosixSymlink".to_string())
        .or_insert_with(|| IntermediateTable::new("PosixSymlink"))
        .push_record(row.to_record());
    Ok(())
}

/// Compiles an `<ODBCDataSource>` element into `ODBCDataSource` table and optional component keypath metadata.
///
/// # Arguments
///
/// * `child` - `<ODBCDataSource>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `ODBCDataSource` row is emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` or `Name` is missing.
pub(super) fn compile_odbc_data_source(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let ds_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "ODBCDataSource".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let ds_name = child
        .attribute("Name")
        .ok_or_else(|| MsiError::WixCompiler {
            element: "ODBCDataSource".to_string(),
            message: "missing required 'Name' attribute".to_string(),
        })?;
    let driver = child.attribute("DriverName").unwrap_or("ODBC Driver");
    let comp = parent_id.unwrap_or("DefaultComp");
    let reg_scope: i16 = i16::from(
        child
            .attribute("Scope")
            .is_some_and(|s| s.eq_ignore_ascii_case("user")),
    );

    if child
        .attribute("KeyPath")
        .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
    {
        tables
            .entry("_WixComponentRegistryKeyPath".to_string())
            .or_insert_with(|| IntermediateTable::new("_WixComponentRegistryKeyPath"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(comp.to_string()),
                FieldValue::String(ds_id.to_string()),
                FieldValue::Short(0x0020),
            ]));
    }

    section.add_symbol(Symbol::new("ODBCDataSource", ds_id));
    section.add_reference(Reference::new("Component", comp));
    tables
        .entry("ODBCDataSource".to_string())
        .or_insert_with(|| IntermediateTable::new("ODBCDataSource"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(ds_id.to_string()),
            FieldValue::String(comp.to_string()),
            FieldValue::String(ds_name.to_string()),
            FieldValue::String(driver.to_string()),
            FieldValue::Short(reg_scope),
        ]));
    Ok(())
}
