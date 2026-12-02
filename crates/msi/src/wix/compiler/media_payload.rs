//! `<File>`, `<Media>`, `<MediaTemplate>`, `<Binary>`, `<Icon>`, POSIX, and Merge Module element compilers.

use super::directory_component::compile_shortcut;
use super::format_msi_filename;
use crate::database::summary_info::Architecture;
use crate::database::tables::core::{
    FileRow, FontRow, MediaRow, ModuleConfigurationRow, ModuleDependencyRow, ModuleExclusionRow,
    ModuleIgnoreModularizationRow, ModuleSubstitutionRow,
};
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::types::{ComponentName, FileKey, StringPoolId};
use crate::error::{MsiError, Result};
use crate::execution::assembly_types::ProcessorArchitecture;
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Reference, Symbol};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Parses `File.Attributes` bitmask for a `<File>` element.
///
/// # Arguments
///
/// * `child` - `<File>` [`XmlNode`].
///
/// # Returns
///
/// Combined `i16` bitmask for `File.Attributes`.
fn parse_file_attributes(child: &XmlNode) -> i16 {
    let mut file_attrs: i16 = 0x0200;
    if child
        .attribute("Vital")
        .is_some_and(|s| s.eq_ignore_ascii_case("no"))
    {
        file_attrs &= !0x0200;
    }
    for (attr, bit) in [
        ("ReadOnly", 0x0001),
        ("Hidden", 0x0002),
        ("System", 0x0004),
        ("Checksum", 0x0400),
    ] {
        if child
            .attribute(attr)
            .is_some_and(|s| s.eq_ignore_ascii_case("yes"))
        {
            file_attrs |= bit;
        }
    }
    if child
        .attribute("Compressed")
        .is_some_and(|s| s.eq_ignore_ascii_case("yes"))
    {
        file_attrs |= 0x4000;
    } else if child
        .attribute("Compressed")
        .is_some_and(|s| s.eq_ignore_ascii_case("no"))
    {
        file_attrs |= 0x2000;
    }
    file_attrs
}

/// Emits `MsiAssembly` and `MsiAssemblyName` rows when `Assembly="win32"` or `Assembly=".net"`.
///
/// # Arguments
///
/// * `child` - `<File>` [`XmlNode`].
/// * `file_id_str` - `File` primary key string.
/// * `file_name` - Unformatted base file name.
/// * `comp_id_for_asm` - Owning component identifier string.
/// * `section_arch` - Active section [`Architecture`].
/// * `tables` - Mutable intermediate table map.
fn emit_msi_assembly_rows(
    child: &XmlNode,
    file_id_str: &str,
    file_name: &str,
    comp_id_for_asm: &str,
    section_arch: Architecture,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let Some(asm_type) = child.attribute("Assembly") else {
        return;
    };
    let is_win32 = asm_type.eq_ignore_ascii_case("win32");
    if !is_win32 && !asm_type.eq_ignore_ascii_case(".net") {
        return;
    }

    let asm_manifest = child.attribute("AssemblyManifest").unwrap_or(file_id_str);
    let asm_app = child
        .attribute("AssemblyApplication")
        .map_or(FieldValue::Null, |a| FieldValue::String(a.to_string()));
    tables
        .entry("MsiAssembly".to_string())
        .or_insert_with(|| IntermediateTable::new("MsiAssembly"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(comp_id_for_asm.to_string()),
            FieldValue::String("Complete".to_string()),
            FieldValue::String(asm_manifest.to_string()),
            asm_app,
            FieldValue::Short(i16::from(is_win32)),
        ]));

    let default_proc_arch = if !is_win32 && !section_arch.is_64bit() {
        "msil".to_string()
    } else {
        ProcessorArchitecture::from(section_arch).to_string()
    };
    let asm_name_tbl = tables
        .entry("MsiAssemblyName".to_string())
        .or_insert_with(|| IntermediateTable::new("MsiAssemblyName"));
    asm_name_tbl.push_record(Record::with_fields(vec![
        FieldValue::String(comp_id_for_asm.to_string()),
        FieldValue::String("name".to_string()),
        FieldValue::String(file_name.to_string()),
    ]));
    asm_name_tbl.push_record(Record::with_fields(vec![
        FieldValue::String(comp_id_for_asm.to_string()),
        FieldValue::String("processorArchitecture".to_string()),
        FieldValue::String(default_proc_arch),
    ]));
}

/// Resolves a `<File>` identifier from explicit `Id`, or derives a valid MSI identifier from `Name`/`Source`.
pub(super) fn resolve_file_id(child: &XmlNode) -> Result<String> {
    if let Some(id) = child.attribute("Id") {
        return Ok(id.to_string());
    }
    let raw_name = child
        .attribute("Name")
        .or_else(|| {
            child
                .attribute("Source")
                .map(|src| src.rsplit(['/', '\\']).next().unwrap_or(src))
        })
        .filter(|s| !s.is_empty())
        .ok_or_else(|| MsiError::WixCompiler {
            element: "File".to_string(),
            message: "missing required 'Id' attribute".to_string(),
        })?;
    let mut sanitized = String::with_capacity(raw_name.len());
    for ch in raw_name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
            sanitized.push(ch);
        } else {
            sanitized.push('_');
        }
    }
    if sanitized.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        sanitized.insert_str(0, "fil_");
    }
    Ok(sanitized)
}

/// Compiles a `<File>` element and any nested `<Font>` or `<Shortcut>` children.
///
/// # Arguments
///
/// * `child` - `<File>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when `File`, `WixFile`, `MsiAssembly*`, `Font`, and `Shortcut` rows are emitted.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` is missing or fails `FileKey` validation.
pub(super) fn compile_file(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let resolved_id = resolve_file_id(child)?;
    let file_id_str = resolved_id.as_str();
    let file_name = child
        .attribute("Name")
        .or_else(|| {
            child
                .attribute("Source")
                .map(|src| src.rsplit(['/', '\x5c']).next().unwrap_or(src))
        })
        .unwrap_or(file_id_str);
    let file_key = FileKey::new(file_id_str)?;
    let comp_name = parent_id.map_or_else(
        || ComponentName::from_static("DefaultComp"),
        ComponentName::from_validated,
    );

    section.add_symbol(Symbol::new("File", file_key.as_str()));
    section.add_reference(Reference::new("Component", comp_name.as_str()));

    let mut file_size: i32 = child
        .attribute("DefaultSize")
        .or_else(|| child.attribute("Size"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if file_size == 0 {
        if let Some(src) = child.attribute("Source") {
            if let Ok(meta) = std::fs::metadata(src) {
                file_size = i32::try_from(meta.len()).unwrap_or(0);
            }
        }
    }

    let existing_file_names: Vec<String> = tables
        .get("File")
        .map(|t| {
            t.records
                .iter()
                .filter_map(|r| r.get(2).map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let final_file_name = format_msi_filename(
        child.attribute("ShortName"),
        file_name,
        &existing_file_names,
    );

    let comp_id_for_asm = comp_name.as_str().to_string();
    let row = FileRow {
        file: file_key.clone(),
        component: comp_name,
        file_name: final_file_name,
        file_size,
        version: child
            .attribute("DefaultVersion")
            .or_else(|| child.attribute("Version"))
            .map(ToString::to_string),
        language: child
            .attribute("DefaultLanguage")
            .or_else(|| child.attribute("Language"))
            .map(ToString::to_string),
        attributes: Some(parse_file_attributes(child)),
        sequence: 1,
    };
    tables
        .entry("File".to_string())
        .or_insert_with(|| IntermediateTable::new("File"))
        .push_record(row.to_record());

    emit_msi_assembly_rows(
        child,
        file_id_str,
        file_name,
        &comp_id_for_asm,
        section_arch,
        tables,
    );

    let file_disk_id: i16 = child
        .attribute("DiskId")
        .and_then(|d| d.parse().ok())
        .unwrap_or(1);
    if let Some(src) = child.attribute("Source") {
        tables
            .entry("WixFile".to_string())
            .or_insert_with(|| IntermediateTable::new("WixFile"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(file_id_str.to_string()),
                FieldValue::String(src.to_string()),
                FieldValue::Short(file_disk_id),
            ]));
    }

    compile_file_children(child, &file_key, file_id_str, parent_id, section, tables);
    Ok(())
}

/// Compiles nested `<Font>` and `<Shortcut>` children inside a `<File>` element.
///
/// # Arguments
///
/// * `child` - Parent `<File>` [`XmlNode`].
/// * `file_key` - Validated [`FileKey`] for the parent file.
/// * `file_id_str` - Raw file identifier string for `[#FileId]` shortcut target formatting.
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
fn compile_file_children(
    child: &XmlNode,
    file_key: &FileKey,
    file_id_str: &str,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    for sub in &child.children {
        if sub.tag == "Font" {
            let font_row = FontRow {
                file: file_key.clone(),
                font_title: sub.attribute("Title").map(ToString::to_string),
            };
            tables
                .entry("Font".to_string())
                .or_insert_with(|| IntermediateTable::new("Font"))
                .push_record(font_row.to_record());
        } else if sub.tag == "Shortcut" {
            let mut sc_node = sub.clone();
            if sc_node.attribute("Target").is_none() {
                sc_node
                    .attributes
                    .insert("Target".to_string(), format!("[#{file_id_str}]"));
            }
            compile_shortcut(&sc_node, parent_id, section, tables);
        }
    }
}

/// Compiles a `<Media>` element into `Media`, `WixMediaCompression`, and `WixExternalMedia` tables.
///
/// # Arguments
///
/// * `child` - `<Media>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_media(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let disk_id: i16 = child
        .attribute("Id")
        .and_then(|id| id.parse().ok())
        .unwrap_or(1);
    let mut cabinet = child.attribute("Cabinet").map(ToString::to_string);
    if child
        .attribute("EmbedCab")
        .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
    {
        if let Some(ref mut c) = cabinet {
            if !c.starts_with('#') {
                *c = format!("#{c}");
            }
        }
    }

    section.add_symbol(Symbol::new("Media", format!("{disk_id}")));
    let row = MediaRow {
        disk_id,
        last_sequence: 1,
        disk_prompt: child.attribute("DiskPrompt").map(ToString::to_string),
        cabinet,
        volume_label: child.attribute("VolumeLabel").map(ToString::to_string),
        source: child.attribute("Source").map(ToString::to_string),
    };
    tables
        .entry("Media".to_string())
        .or_insert_with(|| IntermediateTable::new("Media"))
        .push_record(row.to_record());

    if let Some(comp_lvl) = child.attribute("CompressionLevel") {
        tables
            .entry("WixMediaCompression".to_string())
            .or_insert_with(|| IntermediateTable::new("WixMediaCompression"))
            .push_record(Record::with_fields(vec![
                FieldValue::Short(disk_id),
                FieldValue::String(comp_lvl.to_string()),
            ]));
    }
    if child
        .attribute("EmbedCab")
        .is_some_and(|v| v.eq_ignore_ascii_case("no"))
    {
        tables
            .entry("WixExternalMedia".to_string())
            .or_insert_with(|| IntermediateTable::new("WixExternalMedia"))
            .push_record(Record::with_fields(vec![FieldValue::Short(disk_id)]));
    }
}

/// Compiles a `<MediaTemplate>` element into `Media` table.
///
/// # Arguments
///
/// * `child` - `<MediaTemplate>` [`XmlNode`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_media_template(
    child: &XmlNode,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let cab_template = child
        .attribute("CabinetTemplate")
        .or_else(|| child.attribute("CabTemplate"))
        .unwrap_or("cab{0}.cab");
    let embed = child
        .attribute("EmbedCab")
        .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
    let first_cab_raw = cab_template.replace("{0}", "1");
    let first_cab = if embed {
        if first_cab_raw.starts_with('#') {
            first_cab_raw
        } else {
            format!("#{first_cab_raw}")
        }
    } else {
        first_cab_raw.trim_start_matches('#').to_string()
    };

    let row = MediaRow {
        disk_id: 1,
        last_sequence: 1,
        disk_prompt: child.attribute("DiskPrompt").map(ToString::to_string),
        cabinet: Some(first_cab),
        volume_label: None,
        source: None,
    };
    tables
        .entry("Media".to_string())
        .or_insert_with(|| IntermediateTable::new("Media"))
        .push_record(row.to_record());

    if !embed {
        tables
            .entry("WixExternalMedia".to_string())
            .or_insert_with(|| IntermediateTable::new("WixExternalMedia"))
            .push_record(Record::with_fields(vec![FieldValue::Short(1)]));
    }
    if let Some(comp_lvl) = child.attribute("CompressionLevel") {
        tables
            .entry("WixMediaCompression".to_string())
            .or_insert_with(|| IntermediateTable::new("WixMediaCompression"))
            .push_record(Record::with_fields(vec![
                FieldValue::Short(1),
                FieldValue::String(comp_lvl.to_string()),
            ]));
    }
    let limit_mb = child
        .attribute("MaximumUncompressedMediaSize")
        .and_then(|s| s.parse::<i32>().ok().filter(|&m| m > 0))
        .unwrap_or(200);
    tables
        .entry("_WixMediaTemplateSplit".to_string())
        .or_insert_with(|| IntermediateTable::new("_WixMediaTemplateSplit"))
        .push_record(Record::with_fields(vec![
            FieldValue::Long(limit_mb),
            FieldValue::String(cab_template.to_string()),
            FieldValue::Short(i16::from(embed)),
        ]));
}

/// Compiles a `<Binary>` element into `Binary` and `WixBinary` staging tables.
///
/// # Arguments
///
/// * `child` - `<Binary>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_binary(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("Binary1");
    section.add_symbol(Symbol::new("Binary", id));
    if !tables.contains_key("Binary") {
        tables.insert("Binary".to_string(), IntermediateTable::new("Binary"));
    }
    if let Some(src) = child.attribute("SourceFile") {
        tables
            .entry("WixBinary".to_string())
            .or_insert_with(|| IntermediateTable::new("WixBinary"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::String(src.to_string()),
            ]));
    }
}

/// Compiles an `<Icon>` element into `Icon` and `WixIcon` staging tables.
///
/// # Arguments
///
/// * `child` - `<Icon>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_icon(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("AppIcon");
    section.add_symbol(Symbol::new("Icon", id));
    tables
        .entry("Icon".to_string())
        .or_insert_with(|| IntermediateTable::new("Icon"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            FieldValue::Stream(StringPoolId::new(1)),
        ]));

    if let Some(src) = child
        .attribute("SourceFile")
        .or_else(|| child.attribute("Source"))
    {
        tables
            .entry("WixIcon".to_string())
            .or_insert_with(|| IntermediateTable::new("WixIcon"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::String(src.to_string()),
            ]));
    }
}

/// Compiles cross-platform POSIX extension elements (`PosixFile`, `PosixSymlink`, `PosixDaemon`, `PosixAcl`, `PosixDesktop`).
///
/// # Arguments
///
/// * `child` - POSIX [`XmlNode`].
/// * `parent_id` - Enclosing component or file identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_posix_element(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    match child.tag.as_str() {
        "posix:File" | "PosixFile" => compile_posix_file(child, parent_id, tables),
        "posix:Symlink" | "PosixSymlink" => {
            compile_posix_symlink(child, parent_id, section, tables);
        }
        "posix:Daemon" | "PosixDaemon" => compile_posix_daemon(child, section, tables),
        "posix:Acl" | "PosixAcl" => compile_posix_acl(child, section, tables),
        "posix:Desktop" | "PosixDesktop" => compile_posix_desktop(child, section, tables),
        _ => {}
    }
}

/// Compiles `<posix:File>` into `PosixFile` table.
///
/// # Arguments
///
/// * `child` - `<posix:File>` [`XmlNode`].
/// * `parent_id` - Enclosing file identifier, if any.
/// * `tables` - Mutable intermediate table map.
fn compile_posix_file(
    child: &XmlNode,
    parent_id: Option<&str>,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let file_key = child.attribute("File").or(parent_id).unwrap_or("AppFile");
    let mode: i32 = child
        .attribute("Mode")
        .and_then(|m| i32::from_str_radix(m.trim_start_matches("0o"), 8).ok())
        .unwrap_or(0o755);
    tables
        .entry("PosixFile".to_string())
        .or_insert_with(|| IntermediateTable::new("PosixFile"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(file_key.to_string()),
            FieldValue::Long(mode),
            child
                .attribute("Owner")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            child
                .attribute("Group")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::Null,
        ]));
}

/// Compiles `<posix:Symlink>` into `PosixSymlink` table.
///
/// # Arguments
///
/// * `child` - `<posix:Symlink>` [`XmlNode`].
/// * `parent_id` - Enclosing component identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
fn compile_posix_symlink(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let sym_id = child.attribute("Id").unwrap_or("Symlink1");
    let comp = parent_id.unwrap_or("DefaultComp");
    section.add_symbol(Symbol::new("PosixSymlink", sym_id));
    section.add_reference(Reference::new("Component", comp));

    tables
        .entry("PosixSymlink".to_string())
        .or_insert_with(|| IntermediateTable::new("PosixSymlink"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(sym_id.to_string()),
            FieldValue::String(child.attribute("Target").unwrap_or("").to_string()),
            FieldValue::String(
                child
                    .attribute("LinkDirectory")
                    .unwrap_or("TARGETDIR")
                    .to_string(),
            ),
            FieldValue::String(child.attribute("LinkName").unwrap_or(sym_id).to_string()),
            FieldValue::String(comp.to_string()),
        ]));
}

/// Compiles `<posix:Daemon>` into `PosixDaemon` table.
///
/// # Arguments
///
/// * `child` - `<posix:Daemon>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
fn compile_posix_daemon(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let svc = child.attribute("Service").unwrap_or("Service1");
    let sup_code: i32 = match child
        .attribute("SupervisorType")
        .unwrap_or("Systemd")
        .to_ascii_lowercase()
        .as_str()
    {
        "launchd" => 1,
        "rcd" | "rc.d" => 2,
        "smf" => 3,
        _ => 0,
    };
    let restart: i32 = match child.attribute("RestartPolicy").unwrap_or("always") {
        "on-failure" => 1,
        "no" => 2,
        _ => 0,
    };
    section.add_symbol(Symbol::new("PosixDaemon", svc));
    tables
        .entry("PosixDaemon".to_string())
        .or_insert_with(|| IntermediateTable::new("PosixDaemon"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(svc.to_string()),
            FieldValue::Long(sup_code),
            FieldValue::Null,
            FieldValue::Long(restart),
            child
                .attribute("RunAsUser")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
        ]));
}

/// Compiles `<posix:Acl>` into `PosixAcl` table.
///
/// # Arguments
///
/// * `child` - `<posix:Acl>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
fn compile_posix_acl(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let acl_id = child.attribute("Id").unwrap_or("Acl1");
    let perms: i32 = child
        .attribute("Permissions")
        .and_then(|p| p.parse().ok())
        .unwrap_or(7);
    section.add_symbol(Symbol::new("PosixAcl", acl_id));
    tables
        .entry("PosixAcl".to_string())
        .or_insert_with(|| IntermediateTable::new("PosixAcl"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(acl_id.to_string()),
            FieldValue::String(child.attribute("File").unwrap_or("File1").to_string()),
            FieldValue::String(
                child
                    .attribute("PrincipalType")
                    .unwrap_or("user")
                    .to_string(),
            ),
            FieldValue::String(
                child
                    .attribute("PrincipalName")
                    .unwrap_or("root")
                    .to_string(),
            ),
            FieldValue::Long(perms),
            FieldValue::Long(0),
        ]));
}

/// Compiles `<posix:Desktop>` into `PosixDesktop` table.
///
/// # Arguments
///
/// * `child` - `<posix:Desktop>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
fn compile_posix_desktop(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let sc = child.attribute("Shortcut").unwrap_or("Shortcut1");
    let term: i16 = i16::from(
        child
            .attribute("Terminal")
            .is_some_and(|v| v == "yes" || v == "true"),
    );
    section.add_symbol(Symbol::new("PosixDesktop", sc));
    tables
        .entry("PosixDesktop".to_string())
        .or_insert_with(|| IntermediateTable::new("PosixDesktop"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(sc.to_string()),
            child
                .attribute("Categories")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            child
                .attribute("MimeTypes")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::Null,
            FieldValue::Short(term),
        ]));
}

/// Compiles Merge Module metadata tags (`Configuration`, `Substitution`, `IgnoreModularization`, `Dependency`, `Exclusion`).
///
/// # Arguments
///
/// * `child` - Merge module metadata [`XmlNode`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_merge_module_element(
    child: &XmlNode,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    match child.tag.as_str() {
        "Configuration" => {
            let row = ModuleConfigurationRow {
                name: child.attribute("Name").unwrap_or("Param1").to_string(),
                format: child
                    .attribute("Format")
                    .and_then(|f| f.parse().ok())
                    .unwrap_or(0),
                type_: child.attribute("Type").map(ToString::to_string),
                context_data: child.attribute("ContextData").map(ToString::to_string),
                default_value: child.attribute("DefaultValue").map(ToString::to_string),
                attributes: child.attribute("Attributes").and_then(|a| a.parse().ok()),
                display_name: child.attribute("DisplayName").map(ToString::to_string),
                description: child.attribute("Description").map(ToString::to_string),
                help_keyword: child.attribute("HelpKeyword").map(ToString::to_string),
            };
            tables
                .entry("ModuleConfiguration".to_string())
                .or_insert_with(|| IntermediateTable::new("ModuleConfiguration"))
                .push_record(row.to_record());
        }
        "Substitution" => {
            let row = ModuleSubstitutionRow {
                table: child.attribute("Table").unwrap_or("Property").to_string(),
                row: child.attribute("Row").unwrap_or("").to_string(),
                column: child.attribute("Column").unwrap_or("Value").to_string(),
                value: child.attribute("Value").map(ToString::to_string),
            };
            tables
                .entry("ModuleSubstitution".to_string())
                .or_insert_with(|| IntermediateTable::new("ModuleSubstitution"))
                .push_record(row.to_record());
        }
        "IgnoreModularization" => {
            let row = ModuleIgnoreModularizationRow {
                name: child.attribute("Name").unwrap_or("").to_string(),
                type_: child.attribute("Type").and_then(|t| t.parse().ok()),
            };
            tables
                .entry("ModuleIgnoreModularization".to_string())
                .or_insert_with(|| IntermediateTable::new("ModuleIgnoreModularization"))
                .push_record(row.to_record());
        }
        _ => compile_module_dependency_or_exclusion(child, tables),
    }
}

/// Compiles `Dependency`/`ModuleDependency` or `Exclusion`/`ModuleExclusion` merge module tags.
///
/// # Arguments
///
/// * `child` - Merge module dependency or exclusion [`XmlNode`].
/// * `tables` - Mutable intermediate table map.
fn compile_module_dependency_or_exclusion(
    child: &XmlNode,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    if matches!(child.tag.as_str(), "Dependency" | "ModuleDependency") {
        let row = ModuleDependencyRow {
            module_id: child.attribute("ModuleId").unwrap_or("Module").to_string(),
            module_language: child
                .attribute("ModuleLanguage")
                .and_then(|l| l.parse().ok())
                .unwrap_or(1033),
            required_id: child
                .attribute("RequiredId")
                .or_else(|| child.attribute("Id"))
                .unwrap_or("")
                .to_string(),
            required_language: child
                .attribute("RequiredLanguage")
                .or_else(|| child.attribute("Language"))
                .and_then(|l| l.parse().ok())
                .unwrap_or(1033),
            required_version: child
                .attribute("RequiredVersion")
                .or_else(|| child.attribute("Version"))
                .map(ToString::to_string),
        };
        tables
            .entry("ModuleDependency".to_string())
            .or_insert_with(|| IntermediateTable::new("ModuleDependency"))
            .push_record(row.to_record());
    } else {
        let row = ModuleExclusionRow {
            module_id: child.attribute("ModuleId").unwrap_or("Module").to_string(),
            module_language: child
                .attribute("ModuleLanguage")
                .and_then(|l| l.parse().ok())
                .unwrap_or(1033),
            excluded_id: child
                .attribute("ExcludedId")
                .or_else(|| child.attribute("Id"))
                .unwrap_or("")
                .to_string(),
            excluded_language: child
                .attribute("ExcludedLanguage")
                .or_else(|| child.attribute("Language"))
                .and_then(|l| l.parse().ok())
                .unwrap_or(1033),
            excluded_version_min: child
                .attribute("ExcludedVersionMin")
                .or_else(|| child.attribute("VersionMin"))
                .map(ToString::to_string),
            excluded_version_max: child
                .attribute("ExcludedVersionMax")
                .or_else(|| child.attribute("VersionMax"))
                .map(ToString::to_string),
        };
        tables
            .entry("ModuleExclusion".to_string())
            .or_insert_with(|| IntermediateTable::new("ModuleExclusion"))
            .push_record(row.to_record());
    }
}
