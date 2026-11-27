//! `<CustomAction>`, sequence tables, `<EmbeddedChainer>`, `<ServiceInstall>`, `<ServiceControl>`, SQL, and extension compilers.

use crate::database::summary_info::{Architecture, ComponentBitnessRule};
use crate::database::tables::core::BinaryRow;
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::sequence::SequenceRow;
use crate::database::tables::types::{generate_deterministic_id, StringPoolId};
use crate::error::{MsiError, Result};
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Reference, Symbol};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Compiles a `<CustomAction>` element into `CustomAction` table.
///
/// # Arguments
///
/// * `child` - `<CustomAction>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when `CustomAction` row and target references are emitted.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` is missing or `Win64`/`Bitness` attributes are invalid.
pub(super) fn compile_custom_action(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let ca_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "CustomAction".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let (source, target, mut ca_type) = resolve_custom_action_target(child, section);

    let bitness_rule = ComponentBitnessRule::parse_from_attributes(
        "CustomAction",
        child.attribute("Win64"),
        child.attribute("Bitness"),
    )?;
    let base_script_type = ca_type & 0x0007;
    if (base_script_type == 5 || base_script_type == 6)
        && bitness_rule.resolve_is_64bit(section_arch)
    {
        ca_type |= 0x0020;
    }

    match child.attribute("Execute") {
        Some("deferred") => ca_type |= 0x0400,
        Some("rollback") => ca_type |= 0x0500,
        Some("commit") => ca_type |= 0x0600,
        Some("firstSequence") => ca_type |= 0x0100,
        Some("oncePerProcess") => ca_type |= 0x0200,
        _ => {}
    }
    match child.attribute("Return") {
        Some("ignore") => ca_type |= 0x0040,
        Some("asyncWait") => ca_type |= 0x0080,
        Some("asyncNoWait") => ca_type |= 0x00C0,
        _ => {}
    }
    if child
        .attribute("Impersonate")
        .is_some_and(|s| s.eq_ignore_ascii_case("no"))
    {
        ca_type |= 0x0800;
    }

    section.add_symbol(Symbol::new("CustomAction", ca_id));
    tables
        .entry("CustomAction".to_string())
        .or_insert_with(|| IntermediateTable::new("CustomAction"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(ca_id.to_string()),
            FieldValue::Short(ca_type),
            FieldValue::String(source.to_string()),
            FieldValue::String(target.to_string()),
            FieldValue::Null,
        ]));
    Ok(())
}

/// Resolves `(Source, Target, BaseType)` for a `<CustomAction>` element.
///
/// # Arguments
///
/// * `child` - `<CustomAction>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`] receiving `Binary`/`File`/`Directory` references.
///
/// # Returns
///
/// Tuple `(source, target, base_ca_type)`.
fn resolve_custom_action_target<'a>(
    child: &'a XmlNode,
    section: &mut IntermediateSection,
) -> (&'a str, &'a str, i16) {
    match (
        child.attribute("BinaryKey"),
        child.attribute("FileKey"),
        child.attribute("Property"),
        child.attribute("Directory"),
        child.attribute("Script"),
        child.attribute("Error"),
    ) {
        (Some(bin), _, _, _, _, _) => {
            section.add_reference(Reference::new("Binary", bin));
            match (
                child.attribute("VBScriptCall"),
                child.attribute("JScriptCall"),
                child.attribute("DllEntry"),
                child.attribute("ExeCommand"),
            ) {
                (Some(vbs), _, _, _) => (bin, vbs, 6),
                (None, Some(js), _, _) => (bin, js, 5),
                (None, None, Some(dll), _) => (bin, dll, 1),
                (None, None, None, Some(exe)) => (bin, exe, 2),
                _ => (bin, "", 1),
            }
        }
        (None, Some(file), _, _, _, _) => {
            section.add_reference(Reference::new("File", file));
            (file, child.attribute("ExeCommand").unwrap_or(""), 18)
        }
        (None, None, Some(prop), _, _, _) => (prop, child.attribute("Value").unwrap_or(""), 51),
        (None, None, None, Some(dir), _, _) => {
            section.add_reference(Reference::new("Directory", dir));
            child.attribute("Value").map_or_else(
                || (dir, child.attribute("ExeCommand").unwrap_or(""), 34),
                |val| (dir, val, 35),
            )
        }
        (None, None, None, None, Some("vbscript"), _) => ("", child.text.as_str(), 6),
        (None, None, None, None, Some("jscript"), _) => ("", child.text.as_str(), 5),
        (None, None, None, None, _, Some(err)) => ("", err, 19),
        _ => ("", "", 1),
    }
}

/// Compiles a sequence table container (`InstallExecuteSequence`, `InstallUISequence`, etc.).
///
/// # Arguments
///
/// * `child` - Sequence container [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when all child action rows and relative constraints are emitted.
///
/// # Errors
///
/// Returns [`MsiError`] if an action identifier fails `SequenceRow` validation.
pub(super) fn compile_sequence_table(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let table_name = &child.tag;
    for sub in &child.children {
        let action_name = sub
            .attribute("Action")
            .or_else(|| sub.attribute("Dialog"))
            .or_else(|| sub.attribute("Id"))
            .unwrap_or(&sub.tag);
        let cond = sub
            .attribute("Condition")
            .map(ToString::to_string)
            .or_else(|| {
                if sub.text.is_empty() {
                    None
                } else {
                    Some(sub.text.clone())
                }
            });
        let seq: Option<i16> = sub.attribute("Sequence").and_then(|s| s.parse().ok());
        section.add_reference(Reference::new("Action", action_name));

        let cond_field = cond.clone().map_or(FieldValue::Null, FieldValue::String);
        let rel_pos = sub
            .attribute("After")
            .map(|a| (a, "After"))
            .or_else(|| sub.attribute("Before").map(|b| (b, "Before")))
            .or_else(|| sub.attribute("OnExit").map(|o| (o, "OnExit")));
        if let Some((anchor, pos)) = rel_pos {
            tables
                .entry("_WixSequenceRelative".to_string())
                .or_insert_with(|| IntermediateTable::new("_WixSequenceRelative"))
                .push_record(Record::with_fields(vec![
                    FieldValue::String(table_name.clone()),
                    FieldValue::String(action_name.to_string()),
                    FieldValue::String(anchor.to_string()),
                    FieldValue::String(pos.to_string()),
                    cond_field,
                ]));
        }

        let seq_row = SequenceRow::new(action_name, cond, seq)?;
        tables
            .entry(table_name.clone())
            .or_insert_with(|| IntermediateTable::new(table_name))
            .push_record(seq_row.to_record());
    }
    Ok(())
}

/// Compiles an `<EmbeddedChainer>` element into `MsiEmbeddedChainer` table.
///
/// # Arguments
///
/// * `child` - `<EmbeddedChainer>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `MsiEmbeddedChainer` (and optional `Binary`/`WixBinary`) rows are emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_embedded_chainer(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "EmbeddedChainer".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;

    let (source, chainer_type) = if let Some(bin) = child.attribute("BinaryKey") {
        section.add_reference(Reference::new("Binary", bin));
        (bin.to_string(), 1)
    } else if let Some(file) = child.attribute("FileKey") {
        section.add_reference(Reference::new("File", file));
        (file.to_string(), 2)
    } else if let Some(src) = child.attribute("SourceFile") {
        let auto_bin = format!("{id}_Binary");
        section.add_symbol(Symbol::new("Binary", &auto_bin));
        let bin_row = BinaryRow {
            name: auto_bin.clone(),
            data: StringPoolId::new(1),
        };
        tables
            .entry("Binary".to_string())
            .or_insert_with(|| IntermediateTable::new("Binary"))
            .push_record(bin_row.to_record());
        tables
            .entry("WixBinary".to_string())
            .or_insert_with(|| IntermediateTable::new("WixBinary"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(auto_bin.clone()),
                FieldValue::String(src.to_string()),
            ]));
        (auto_bin, 1)
    } else {
        let def_bin = format!("{id}_Binary");
        section.add_reference(Reference::new("Binary", &def_bin));
        (def_bin, 1)
    };

    section.add_symbol(Symbol::new("EmbeddedChainer", id));
    tables
        .entry("MsiEmbeddedChainer".to_string())
        .or_insert_with(|| IntermediateTable::new("MsiEmbeddedChainer"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            child
                .attribute("Condition")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            child
                .attribute("CommandLine")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::String(source),
            FieldValue::Long(chainer_type),
        ]));
    Ok(())
}

/// Compiles a `<ServiceInstall>` element into `ServiceInstall` and optional `MsiServiceConfig` tables.
///
/// # Arguments
///
/// * `child` - `<ServiceInstall>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_service_install(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let svc_id = child
        .attribute("Id")
        .or_else(|| child.attribute("Name"))
        .unwrap_or("Service1");
    let svc_name = child.attribute("Name").unwrap_or(svc_id);
    let comp_name = parent_id.unwrap_or("DefaultComp");
    let svc_type = match child.attribute("Type").unwrap_or("ownProcess") {
        "shareProcess" => 32,
        "kernelDriver" => 1,
        "systemDriver" => 2,
        _ => 16,
    };
    let start_type = match child.attribute("Start").unwrap_or("auto") {
        "boot" => 0,
        "system" => 1,
        "demand" | "manual" => 3,
        "disabled" => 4,
        _ => 2,
    };
    let error_control = match child.attribute("ErrorControl").unwrap_or("normal") {
        "ignore" => 0,
        "severe" => 2,
        "critical" => 3,
        _ => 1,
    };
    let account = child
        .attribute("Account")
        .or_else(|| child.attribute("StartName"))
        .map(ToString::to_string);

    section.add_symbol(Symbol::new("ServiceInstall", svc_id));
    section.add_reference(Reference::new("Component", comp_name));

    tables
        .entry("ServiceInstall".to_string())
        .or_insert_with(|| IntermediateTable::new("ServiceInstall"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(svc_id.to_string()),
            FieldValue::String(svc_name.to_string()),
            child
                .attribute("DisplayName")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::Long(svc_type),
            FieldValue::Long(start_type),
            FieldValue::Long(error_control),
            child
                .attribute("LoadOrderGroup")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            child
                .attribute("Dependencies")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            account.map_or(FieldValue::Null, FieldValue::String),
            child
                .attribute("Password")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::String(comp_name.to_string()),
        ]));

    if let Some(desc) = child.attribute("Description") {
        tables
            .entry("MsiServiceConfig".to_string())
            .or_insert_with(|| IntermediateTable::new("MsiServiceConfig"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(format!("{svc_id}_Config")),
                FieldValue::String(svc_name.to_string()),
                FieldValue::Long(1),
                FieldValue::Long(1),
                FieldValue::String(desc.to_string()),
                FieldValue::String(comp_name.to_string()),
            ]));
    }
}

/// Compiles a `<ServiceControl>` element into `ServiceControl` table.
///
/// # Arguments
///
/// * `child` - `<ServiceControl>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_service_control(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let comp_name = parent_id.unwrap_or("DefaultComp");
    let ctrl_name_attr = child.attribute("Name");
    let mut event: i16 = 0;

    if let Some(s) = child.attribute("Start") {
        match s.to_ascii_lowercase().as_str() {
            "install" | "yes" => event |= 0x0001,
            "uninstall" => event |= 0x0010,
            "both" => event |= 0x0011,
            _ => {}
        }
    }
    if let Some(s) = child.attribute("Stop") {
        match s.to_ascii_lowercase().as_str() {
            "install" => event |= 0x0002,
            "uninstall" => event |= 0x0020,
            "both" | "yes" => event |= 0x0022,
            _ => {}
        }
    }
    if let Some(s) = child.attribute("Remove") {
        match s.to_ascii_lowercase().as_str() {
            "install" => event |= 0x0008,
            "uninstall" | "yes" => event |= 0x0080,
            "both" => event |= 0x0088,
            _ => {}
        }
    }

    let ctrl_id = child.attribute("Id").map_or_else(
        || {
            let seed = format!("{comp_name}_{}_{event}", ctrl_name_attr.unwrap_or(""));
            generate_deterministic_id("svc_ctrl", &seed)
        },
        ToString::to_string,
    );
    let ctrl_name_str = ctrl_name_attr.unwrap_or(&ctrl_id).to_string();
    let wait = match child
        .attribute("Wait")
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("yes" | "1") => Some(1i16),
        Some("no" | "0") => Some(0i16),
        _ => None,
    };

    section.add_symbol(Symbol::new("ServiceControl", &ctrl_id));
    section.add_reference(Reference::new("Component", comp_name));

    tables
        .entry("ServiceControl".to_string())
        .or_insert_with(|| IntermediateTable::new("ServiceControl"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(ctrl_id),
            FieldValue::String(ctrl_name_str),
            FieldValue::Short(event),
            child
                .attribute("Arguments")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            wait.map_or(FieldValue::Null, FieldValue::Short),
            FieldValue::String(comp_name.to_string()),
        ]));
}

/// Compiles a `<SqlDatabase>` or `<sql:SqlDatabase>` element into `SqlDatabase` table.
///
/// # Arguments
///
/// * `child` - `<SqlDatabase>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `SqlDatabase` row is emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_sql_database(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let db_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "SqlDatabase".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let server = child.attribute("Server").unwrap_or("127.0.0.1");
    let database = child.attribute("Database").unwrap_or(db_id);
    let comp_name = parent_id.unwrap_or("DefaultComp");

    let mut attrs: i32 = 0;
    for (attr, bit) in [
        ("CreateOnInstall", 0x0001),
        ("DropOnUninstall", 0x0002),
        ("ContinueOnError", 0x0004),
        ("DropOnInstall", 0x0008),
        ("CreateOnUninstall", 0x0010),
    ] {
        if child.attribute(attr) == Some("yes") {
            attrs |= bit;
        }
    }

    section.add_symbol(Symbol::new("SqlDatabase", db_id));
    section.add_reference(Reference::new("Component", comp_name));

    tables
        .entry("SqlDatabase".to_string())
        .or_insert_with(|| IntermediateTable::new("SqlDatabase"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(db_id.to_string()),
            FieldValue::String(server.to_string()),
            child
                .attribute("Instance")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::String(database.to_string()),
            FieldValue::String(comp_name.to_string()),
            child
                .attribute("User")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::Long(attrs),
        ]));
    Ok(())
}

/// Parses common `SqlString`/`SqlScript` execution attribute bitflags.
///
/// # Arguments
///
/// * `child` - `<SqlString>` or `<SqlScript>` [`XmlNode`].
///
/// # Returns
///
/// Combined `i32` attribute bitmask.
fn parse_sql_execution_attrs(child: &XmlNode) -> i32 {
    let mut attrs: i32 = 0;
    if child.attribute("ExecuteOnInstall") == Some("yes")
        || child.attribute("ExecuteOnInstall").is_none()
    {
        attrs |= 0x0001;
    }
    for (attr, bit) in [
        ("ExecuteOnUninstall", 0x0002),
        ("Rollback", 0x0004),
        ("ContinueOnError", 0x0008),
    ] {
        if child.attribute(attr) == Some("yes") {
            attrs |= bit;
        }
    }
    attrs
}

/// Compiles a `<SqlString>` or `<sql:SqlString>` element into `SqlString` table.
///
/// # Arguments
///
/// * `child` - `<SqlString>` [`XmlNode`].
/// * `parent_id` - Enclosing `SqlDatabase` identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `SqlString` row is emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` or SQL text is missing.
pub(super) fn compile_sql_string(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let str_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "SqlString".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let sql_db = child
        .attribute("SqlDb")
        .or(parent_id)
        .unwrap_or("DefaultSqlDb");
    let sql_text = if child.text.trim().is_empty() {
        child
            .attribute("SQL")
            .map(ToString::to_string)
            .unwrap_or_default()
    } else {
        child.text.trim().to_string()
    };
    if sql_text.is_empty() {
        return Err(MsiError::WixCompiler {
            element: "SqlString".to_string(),
            message: format!("missing SQL statement text in SqlString '{str_id}'"),
        });
    }

    let sequence = child
        .attribute("Sequence")
        .and_then(|s| s.parse::<i32>().ok());
    section.add_symbol(Symbol::new("SqlString", str_id));
    section.add_reference(Reference::new("SqlDatabase", sql_db));

    tables
        .entry("SqlString".to_string())
        .or_insert_with(|| IntermediateTable::new("SqlString"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(str_id.to_string()),
            FieldValue::String(sql_db.to_string()),
            FieldValue::String(sql_text),
            child
                .attribute("User")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::Long(parse_sql_execution_attrs(child)),
            sequence.map_or(FieldValue::Null, FieldValue::Long),
        ]));
    Ok(())
}

/// Compiles a `<SqlScript>` or `<sql:SqlScript>` element into `SqlScript` table.
///
/// # Arguments
///
/// * `child` - `<SqlScript>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `SqlScript` row is emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_sql_script(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let script_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "SqlScript".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let sql_db = child.attribute("SqlDb").unwrap_or("DefaultSqlDb");
    let script_file = child
        .attribute("ScriptFile")
        .or_else(|| child.attribute("BinaryKey"))
        .unwrap_or("script.sql");
    let comp_name = parent_id.unwrap_or("DefaultComp");
    let sequence = child
        .attribute("Sequence")
        .and_then(|s| s.parse::<i32>().ok());

    section.add_symbol(Symbol::new("SqlScript", script_id));
    section.add_reference(Reference::new("SqlDatabase", sql_db));
    section.add_reference(Reference::new("Component", comp_name));

    tables
        .entry("SqlScript".to_string())
        .or_insert_with(|| IntermediateTable::new("SqlScript"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(script_id.to_string()),
            FieldValue::String(sql_db.to_string()),
            FieldValue::String(comp_name.to_string()),
            FieldValue::String(script_file.to_string()),
            child
                .attribute("User")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::Long(parse_sql_execution_attrs(child)),
            sequence.map_or(FieldValue::Null, FieldValue::Long),
        ]));
    Ok(())
}

/// Compiles unrecognized prefixed `WiX` extension elements into `_<prefix:Tag>` staging tables.
///
/// # Arguments
///
/// * `child` - Prefixed extension [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_extension_element(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("ExtensionItem");
    section.add_symbol(Symbol::new("Extension", id));
    if let Some(parent) = parent_id {
        section.add_reference(Reference::new("Component", parent));
    }

    let tag = &child.tag;
    let mut fields = vec![
        FieldValue::String(id.to_string()),
        FieldValue::String(tag.clone()),
    ];
    if let Some(val) = child
        .attribute("Value")
        .or_else(|| child.attribute("Name"))
        .or_else(|| child.attribute("Target"))
    {
        fields.push(FieldValue::String(val.to_string()));
    }
    tables
        .entry(format!("_{tag}"))
        .or_insert_with(|| IntermediateTable::new(format!("_{tag}")))
        .push_record(Record::with_fields(fields));
}
