//! Registry, INI file, environment variable, and COM (`ProgId`, `Extension`, `MIME`, `Class`, `TypeLib`, `AppId`) compilers.

use super::{parse_registry_root, Compiler};
use crate::database::summary_info::Architecture;
use crate::database::tables::config::{EnvironmentRow, RegistryRow};
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::types::{generate_deterministic_id, ComponentName};
use crate::error::{MsiError, Result};
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Reference, Symbol};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Compiles a `<RegistryKey>` container element and its nested `<RegistryValue>` children.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<RegistryKey>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when nested registry values and children are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if nested subtree compilation fails.
pub(super) fn compile_registry_key(
    compiler: &Compiler,
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let key = child.attribute("Key").unwrap_or(r"Software\Product");
    let root = child.attribute("Root").unwrap_or("HKLM");
    for sub in &child.children {
        if sub.tag == "RegistryValue" {
            compile_registry_value(sub, parent_id, Some(root), Some(key), section, tables);
        }
    }
    compiler.compile_element_tree(child, parent_id, section, tables, section_arch)
}

/// Formats a `<RegistryValue>` value according to Microsoft's MSI `Registry.Value` type prefix rules.
fn format_registry_value(child: &XmlNode) -> Option<String> {
    let reg_type = child.attribute("Type").unwrap_or("string");
    let raw_val = child
        .attribute("Value")
        .or_else(|| (!child.text.is_empty()).then_some(child.text.as_str()));

    if reg_type.eq_ignore_ascii_case("multiString") {
        let mut parts: Vec<&str> = child
            .children
            .iter()
            .filter(|c| c.tag == "MultiStringValue")
            .map(|c| c.text.as_str())
            .collect();
        if parts.is_empty() {
            if let Some(v) = raw_val {
                parts.push(v);
            }
        }
        let joined = parts.join("[~]");
        return Some(match child.attribute("Action") {
            Some(a) if a.eq_ignore_ascii_case("append") => format!("[~]{joined}"),
            Some(a) if a.eq_ignore_ascii_case("prepend") => format!("{joined}[~]"),
            _ => {
                if joined.is_empty() {
                    "[~]".to_string()
                } else if joined.contains("[~]") {
                    joined
                } else {
                    format!("[~]{joined}[~]")
                }
            }
        });
    }

    let val = raw_val?;
    if reg_type.eq_ignore_ascii_case("expandable") {
        Some(format!("#%{val}"))
    } else if reg_type.eq_ignore_ascii_case("integer") {
        Some(format!("#{val}"))
    } else if reg_type.eq_ignore_ascii_case("binary") {
        Some(format!("#x{val}"))
    } else if val.starts_with('#') {
        Some(format!("#{val}"))
    } else {
        Some(val.to_string())
    }
}

/// Compiles a `<RegistryValue>` element into `Registry` table.
///
/// # Arguments
///
/// * `child` - `<RegistryValue>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `inherited_root` - Optional `Root` inherited from an enclosing `<RegistryKey>`.
/// * `inherited_key` - Optional `Key` inherited from an enclosing `<RegistryKey>`.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_registry_value(
    child: &XmlNode,
    parent_id: Option<&str>,
    inherited_root: Option<&str>,
    inherited_key: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let comp_name = parent_id.unwrap_or("DefaultComp");
    let comp_obj = parent_id.map_or_else(
        || ComponentName::from_static("DefaultComp"),
        ComponentName::from_validated,
    );
    let root_str = child.attribute("Root").or(inherited_root).unwrap_or("HKLM");
    let root = parse_registry_root(root_str);
    let key = child
        .attribute("Key")
        .or(inherited_key)
        .unwrap_or(r"Software\Product");
    let name = child.attribute("Name").map(ToString::to_string);
    let value = format_registry_value(child);

    let reg_id = child.attribute("Id").map_or_else(
        || {
            let seed = format!(
                "{}_{}_{}_{}_{}",
                comp_name,
                root_str,
                key,
                name.as_deref().unwrap_or(""),
                value.as_deref().unwrap_or("")
            );
            generate_deterministic_id("reg", &seed)
        },
        ToString::to_string,
    );

    if child
        .attribute("KeyPath")
        .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
    {
        tables
            .entry("_WixComponentRegistryKeyPath".to_string())
            .or_insert_with(|| IntermediateTable::new("_WixComponentRegistryKeyPath"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(comp_name.to_string()),
                FieldValue::String(reg_id.clone()),
            ]));
    }

    section.add_symbol(Symbol::new("Registry", &reg_id));
    section.add_reference(Reference::new("Component", comp_name));

    let row = RegistryRow {
        registry: reg_id,
        root,
        key: key.to_string(),
        name,
        value,
        component: comp_obj,
    };
    tables
        .entry("Registry".to_string())
        .or_insert_with(|| IntermediateTable::new("Registry"))
        .push_record(row.to_record());
}

/// Compiles `<RemoveRegistryKey>` or `<RemoveRegistryValue>` into `RemoveRegistry` table.
///
/// # Arguments
///
/// * `child` - `<RemoveRegistryKey>` or `<RemoveRegistryValue>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_remove_registry(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("RemoveReg1");
    let root_str = child.attribute("Root").unwrap_or("HKLM");
    let root = parse_registry_root(root_str);
    let key = child.attribute("Key").unwrap_or("");
    let name = child.attribute("Name").map(ToString::to_string);
    let comp = parent_id.unwrap_or("DefaultComp");

    section.add_symbol(Symbol::new("RemoveRegistry", id));
    section.add_reference(Reference::new("Component", comp));

    let rec = Record::with_fields(vec![
        FieldValue::String(id.to_string()),
        FieldValue::Short(root),
        FieldValue::String(key.to_string()),
        name.map_or(FieldValue::Null, FieldValue::String),
        FieldValue::String(comp.to_string()),
    ]);
    tables
        .entry("RemoveRegistry".to_string())
        .or_insert_with(|| IntermediateTable::new("RemoveRegistry"))
        .push_record(rec);
}

/// Compiles an `<IniFile>` element into `IniFile` table.
///
/// # Arguments
///
/// * `child` - `<IniFile>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_ini_file(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("Ini1");
    let file_name = child.attribute("Name").unwrap_or("config.ini");
    let dir = child.attribute("Directory");
    let section_name = child.attribute("Section").unwrap_or("Settings");
    let key = child.attribute("Key").unwrap_or("Key");
    let value = child.attribute("Value").unwrap_or("");
    let action: i16 = match child.attribute("Action").unwrap_or("addLine") {
        "createLine" => 1,
        "replaceLine" => 2,
        "addTag" => 3,
        "removeTag" => 4,
        _ => 0,
    };
    let comp = parent_id.unwrap_or("DefaultComp");

    section.add_symbol(Symbol::new("IniFile", id));
    section.add_reference(Reference::new("Component", comp));

    let rec = Record::with_fields(vec![
        FieldValue::String(id.to_string()),
        FieldValue::String(file_name.to_string()),
        dir.map_or(FieldValue::Null, |d| FieldValue::String(d.to_string())),
        FieldValue::String(section_name.to_string()),
        FieldValue::String(key.to_string()),
        FieldValue::String(value.to_string()),
        FieldValue::Short(action),
        FieldValue::String(comp.to_string()),
    ]);
    tables
        .entry("IniFile".to_string())
        .or_insert_with(|| IntermediateTable::new("IniFile"))
        .push_record(rec);
}

/// Compiles a `<RemoveIniFile>` element into `RemoveIniFile` table.
///
/// # Arguments
///
/// * `child` - `<RemoveIniFile>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_remove_ini_file(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("RemoveIni1");
    let file_name = child.attribute("Name").unwrap_or("config.ini");
    let dir = child.attribute("Directory");
    let section_name = child.attribute("Section").unwrap_or("Settings");
    let key = child.attribute("Key").unwrap_or("Key");
    let value = child.attribute("Value");
    let comp = parent_id.unwrap_or("DefaultComp");

    section.add_symbol(Symbol::new("RemoveIniFile", id));
    section.add_reference(Reference::new("Component", comp));

    let rec = Record::with_fields(vec![
        FieldValue::String(id.to_string()),
        FieldValue::String(file_name.to_string()),
        dir.map_or(FieldValue::Null, |d| FieldValue::String(d.to_string())),
        FieldValue::String(section_name.to_string()),
        FieldValue::String(key.to_string()),
        value.map_or(FieldValue::Null, |v| FieldValue::String(v.to_string())),
        FieldValue::Short(4),
        FieldValue::String(comp.to_string()),
    ]);
    tables
        .entry("RemoveIniFile".to_string())
        .or_insert_with(|| IntermediateTable::new("RemoveIniFile"))
        .push_record(rec);
}

/// Compiles a `<ProgId>` element into `ProgId` table.
///
/// # Arguments
///
/// * `child` - `<ProgId>` [`XmlNode`].
/// * `parent_id` - Enclosing `Class` identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_prog_id(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("App.Document");
    let desc = child.attribute("Description").map(ToString::to_string);
    let icon = child.attribute("Icon").map(ToString::to_string);
    let icon_idx: Option<i16> = child.attribute("IconIndex").and_then(|i| i.parse().ok());
    let class_id = parent_id.map(ToString::to_string);

    section.add_symbol(Symbol::new("ProgId", id));

    let rec = Record::with_fields(vec![
        FieldValue::String(id.to_string()),
        FieldValue::Null,
        class_id.map_or(FieldValue::Null, FieldValue::String),
        desc.map_or(FieldValue::Null, FieldValue::String),
        icon.map_or(FieldValue::Null, FieldValue::String),
        icon_idx.map_or(FieldValue::Null, FieldValue::Short),
    ]);
    tables
        .entry("ProgId".to_string())
        .or_insert_with(|| IntermediateTable::new("ProgId"))
        .push_record(rec);
}

/// Compiles an `<Extension>` element into `Extension` and `Verb` tables.
///
/// # Arguments
///
/// * `child` - `<Extension>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_extension(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let ext = child.attribute("Id").unwrap_or("txt");
    let comp = parent_id.unwrap_or("DefaultComp");
    let prog_id = child.attribute("ProgId");
    let mime = child
        .attribute("MIME")
        .or_else(|| child.attribute("ContentType"));

    section.add_symbol(Symbol::new("Extension", ext));
    section.add_reference(Reference::new("Component", comp));

    let rec = Record::with_fields(vec![
        FieldValue::String(ext.to_string()),
        FieldValue::String(comp.to_string()),
        prog_id.map_or(FieldValue::Null, |p| FieldValue::String(p.to_string())),
        mime.map_or(FieldValue::Null, |m| FieldValue::String(m.to_string())),
        FieldValue::Null,
    ]);
    tables
        .entry("Extension".to_string())
        .or_insert_with(|| IntermediateTable::new("Extension"))
        .push_record(rec);

    for sub in &child.children {
        if sub.tag == "Verb" {
            let verb_id = sub.attribute("Id").unwrap_or("open");
            let cmd = sub.attribute("Command").map(ToString::to_string);
            let arg = sub.attribute("Argument").map(ToString::to_string);
            let seq: Option<i16> = sub.attribute("Sequence").and_then(|s| s.parse().ok());

            let verb_rec = Record::with_fields(vec![
                FieldValue::String(ext.to_string()),
                FieldValue::String(verb_id.to_string()),
                seq.map_or(FieldValue::Null, FieldValue::Short),
                cmd.map_or(FieldValue::Null, FieldValue::String),
                arg.map_or(FieldValue::Null, FieldValue::String),
            ]);
            tables
                .entry("Verb".to_string())
                .or_insert_with(|| IntermediateTable::new("Verb"))
                .push_record(verb_rec);
        }
    }
}

/// Compiles a `<MIME>` element into `MIME` table.
///
/// # Arguments
///
/// * `child` - `<MIME>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_mime(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let content_type = child
        .attribute("ContentType")
        .unwrap_or("application/octet-stream");
    let ext = child
        .attribute("DefaultExtension")
        .or_else(|| child.attribute("Extension"))
        .unwrap_or("");
    let clsid = child
        .attribute("CLSID")
        .or_else(|| child.attribute("Class"));

    section.add_symbol(Symbol::new("MIME", content_type));

    let rec = Record::with_fields(vec![
        FieldValue::String(content_type.to_string()),
        FieldValue::String(ext.to_string()),
        clsid.map_or(FieldValue::Null, |c| FieldValue::String(c.to_string())),
    ]);
    tables
        .entry("MIME".to_string())
        .or_insert_with(|| IntermediateTable::new("MIME"))
        .push_record(rec);
}

/// Compiles a `<Class>` element into `Class` table.
///
/// # Arguments
///
/// * `child` - `<Class>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_class(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let clsid = child
        .attribute("Id")
        .unwrap_or("{00000000-0000-0000-0000-000000000000}");
    let context = child.attribute("Context").unwrap_or("InprocServer32");
    let comp = parent_id.unwrap_or("DefaultComp");
    let desc = child.attribute("Description").map(ToString::to_string);
    let prog_id = child.attribute("ProgId");
    let app_id = child.attribute("AppId");

    section.add_symbol(Symbol::new("Class", clsid));
    section.add_reference(Reference::new("Component", comp));

    let rec = Record::with_fields(vec![
        FieldValue::String(clsid.to_string()),
        FieldValue::String(context.to_string()),
        FieldValue::String(comp.to_string()),
        prog_id.map_or(FieldValue::Null, |p| FieldValue::String(p.to_string())),
        desc.map_or(FieldValue::Null, FieldValue::String),
        app_id.map_or(FieldValue::Null, |a| FieldValue::String(a.to_string())),
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Null,
    ]);
    tables
        .entry("Class".to_string())
        .or_insert_with(|| IntermediateTable::new("Class"))
        .push_record(rec);
}

/// Compiles a `<TypeLib>` element into `TypeLib` table.
///
/// # Arguments
///
/// * `child` - `<TypeLib>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_type_lib(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let lib_id = child
        .attribute("Id")
        .unwrap_or("{00000000-0000-0000-0000-000000000000}");
    let lang: i16 = child
        .attribute("Language")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0);
    let comp = parent_id.unwrap_or("DefaultComp");
    let desc = child.attribute("Description").map(ToString::to_string);
    let dir = child.attribute("Directory");

    section.add_symbol(Symbol::new("TypeLib", lib_id));
    section.add_reference(Reference::new("Component", comp));

    let rec = Record::with_fields(vec![
        FieldValue::String(lib_id.to_string()),
        FieldValue::Short(lang),
        FieldValue::String(comp.to_string()),
        FieldValue::Null,
        desc.map_or(FieldValue::Null, FieldValue::String),
        dir.map_or(FieldValue::Null, |d| FieldValue::String(d.to_string())),
        FieldValue::Null,
        FieldValue::Null,
    ]);
    tables
        .entry("TypeLib".to_string())
        .or_insert_with(|| IntermediateTable::new("TypeLib"))
        .push_record(rec);
}

/// Compiles an `<AppId>` element into `AppId` table.
///
/// # Arguments
///
/// * `child` - `<AppId>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_app_id(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let app_id = child
        .attribute("Id")
        .unwrap_or("{00000000-0000-0000-0000-000000000000}");
    let remote_server = child.attribute("RemoteServerName").map(ToString::to_string);
    let local_service = child.attribute("LocalService").map(ToString::to_string);

    section.add_symbol(Symbol::new("AppId", app_id));

    let rec = Record::with_fields(vec![
        FieldValue::String(app_id.to_string()),
        remote_server.map_or(FieldValue::Null, FieldValue::String),
        local_service.map_or(FieldValue::Null, FieldValue::String),
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Null,
    ]);
    tables
        .entry("AppId".to_string())
        .or_insert_with(|| IntermediateTable::new("AppId"))
        .push_record(rec);
}

/// Compiles an `<Environment>` element into `Environment` table.
///
/// # Arguments
///
/// * `child` - `<Environment>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `Environment` row is emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_environment(
    child: &XmlNode,
    parent_id: Option<&str>,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let env_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "Environment".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let raw_name = child.attribute("Name").unwrap_or("");
    let value = child.attribute("Value").unwrap_or("");
    let comp_name = parent_id.map_or_else(
        || ComponentName::from_static("DefaultComp"),
        ComponentName::from_validated,
    );

    let mut prefix = String::new();
    match child.attribute("Action") {
        Some("create") => prefix.push('+'),
        Some("remove") => prefix.push('!'),
        _ => prefix.push('='),
    }
    if !child
        .attribute("Permanent")
        .is_some_and(|s| s.eq_ignore_ascii_case("yes"))
    {
        prefix.push('-');
    }
    if child
        .attribute("System")
        .is_some_and(|s| s.eq_ignore_ascii_case("yes"))
    {
        prefix.push('*');
    }
    let formatted_name = format!("{prefix}{raw_name}");

    let part = child.attribute("Part").unwrap_or("all");
    let mut val_str = value.to_string();
    if part.eq_ignore_ascii_case("last") && !val_str.contains("[~]") {
        val_str = format!("[~];{val_str}");
    } else if part.eq_ignore_ascii_case("first") && !val_str.contains("[~]") {
        val_str = format!("{val_str};[~]");
    }

    let row = EnvironmentRow {
        environment: env_id.to_string(),
        name: formatted_name,
        value: val_str,
        component: comp_name,
    };
    tables
        .entry("Environment".to_string())
        .or_insert_with(|| IntermediateTable::new("Environment"))
        .push_record(row.to_record());
    Ok(())
}
