//! `<Upgrade>`, `<MajorUpgrade>`, `<Patch*>`, and `AppSearch` locator (`RegLocator`, `DrLocator`, `Signature`, `IniLocator`, `CompLocator`) compilers.

use super::parse_registry_root;
use crate::database::summary_info::{Architecture, ComponentBitnessRule};
use crate::database::tables::core::PatchPackageRow;
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::types::generate_deterministic_id;
use crate::error::Result;
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Symbol};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Compiles an `<Upgrade>` element and its nested `<UpgradeVersion>` rows.
///
/// # Arguments
///
/// * `child` - `<Upgrade>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_upgrade(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let upg_id = child
        .attribute("Id")
        .unwrap_or("{00000000-0000-0000-0000-000000000000}");
    section.add_symbol(Symbol::new("Upgrade", upg_id));

    for sub in &child.children {
        if sub.tag == "UpgradeVersion" {
            let mut attrs: i32 = 0;
            if sub
                .attribute("IncludeMinimum")
                .is_none_or(|v| v.eq_ignore_ascii_case("yes"))
            {
                attrs |= 0x0000_0100;
            }
            for (attr, bit) in [
                ("IncludeMaximum", 0x0000_0200),
                ("OnlyDetect", 0x0000_0002),
                ("MigrateFeatures", 0x0000_0001),
                ("IgnoreRemoveFailure", 0x0000_0004),
            ] {
                if sub
                    .attribute(attr)
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
                {
                    attrs |= bit;
                }
            }

            tables
                .entry("Upgrade".to_string())
                .or_insert_with(|| IntermediateTable::new("Upgrade"))
                .push_record(Record::with_fields(vec![
                    FieldValue::String(upg_id.to_string()),
                    sub.attribute("Minimum")
                        .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    sub.attribute("Maximum")
                        .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    FieldValue::Null,
                    FieldValue::Long(attrs),
                    FieldValue::Null,
                    FieldValue::String(
                        sub.attribute("Property")
                            .unwrap_or("NEWPRODUCTFOUND")
                            .to_string(),
                    ),
                ]));
        }
    }
}

/// Compiles a `<MajorUpgrade>` syntactic macro into `Upgrade`, `LaunchCondition`, `Property`, and `InstallExecuteSequence` rows.
///
/// # Arguments
///
/// * `child` - `<MajorUpgrade>` [`XmlNode`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_major_upgrade(
    child: &XmlNode,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let schedule = child
        .attribute("Schedule")
        .unwrap_or("afterInstallInitialize");
    let allow_same = child
        .attribute("AllowSameVersionUpgrades")
        .is_some_and(|s| s.eq_ignore_ascii_case("yes"));

    let older_attrs: i32 = if allow_same { 256 | 1 } else { 256 };
    let mut upg_records = vec![Record::with_fields(vec![
        FieldValue::String("{00000000-0000-0000-0000-000000000000}".to_string()),
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Long(older_attrs),
        FieldValue::Null,
        FieldValue::String("WIX_UPGRADE_DETECTED".to_string()),
    ])];

    if let Some(err_msg) = child.attribute("DowngradeErrorMessage") {
        upg_records.push(Record::with_fields(vec![
            FieldValue::String("{00000000-0000-0000-0000-000000000000}".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Long(2),
            FieldValue::Null,
            FieldValue::String("WIX_DOWNGRADE_DETECTED".to_string()),
        ]));
        tables
            .entry("LaunchCondition".to_string())
            .or_insert_with(|| IntermediateTable::new("LaunchCondition"))
            .push_record(Record::with_fields(vec![
                FieldValue::String("NOT WIX_DOWNGRADE_DETECTED".to_string()),
                FieldValue::String(err_msg.to_string()),
            ]));
    }

    let upg_tbl = tables
        .entry("Upgrade".to_string())
        .or_insert_with(|| IntermediateTable::new("Upgrade"));
    for r in upg_records {
        upg_tbl.push_record(r);
    }

    tables
        .entry("Property".to_string())
        .or_insert_with(|| IntermediateTable::new("Property"))
        .push_record(Record::with_fields(vec![
            FieldValue::String("SecureCustomProperties".to_string()),
            FieldValue::String("WIX_UPGRADE_DETECTED;WIX_DOWNGRADE_DETECTED".to_string()),
        ]));

    let rep_seq: i16 = match schedule {
        "afterInstallValidate" => 1400,
        "afterInstallExecute" => 6550,
        "afterInstallFinalize" => 6601,
        _ => 1501,
    };
    let ies_tbl = tables
        .entry("InstallExecuteSequence".to_string())
        .or_insert_with(|| IntermediateTable::new("InstallExecuteSequence"));
    ies_tbl.push_record(Record::with_fields(vec![
        FieldValue::String("RemoveExistingProducts".to_string()),
        FieldValue::Null,
        FieldValue::Short(rep_seq),
    ]));
    ies_tbl.push_record(Record::with_fields(vec![
        FieldValue::String("FindRelatedProducts".to_string()),
        FieldValue::Null,
        FieldValue::Short(200),
    ]));
}

/// Compiles patch authoring elements (`Patch`, `PatchCreation`, `PatchFamily`, `PatchInformation`, `PatchMetadata`).
///
/// # Arguments
///
/// * `child` - Patch [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_patch_element(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("Patch1");
    section.add_symbol(Symbol::new("Patch", id));
    let row = PatchPackageRow {
        patch_id: id.to_string(),
        media: 1,
    };
    tables
        .entry("PatchPackage".to_string())
        .or_insert_with(|| IntermediateTable::new("PatchPackage"))
        .push_record(row.to_record());
}

/// Compiles `<AppSearch>` element into `AppSearch` table.
///
/// # Arguments
///
/// * `child` - `<AppSearch>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_app_search(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let prop = child.attribute("Property").unwrap_or("PROP");
    let sig = child.attribute("Id").unwrap_or(prop);
    section.add_symbol(Symbol::new("AppSearch", prop));
    tables
        .entry("AppSearch".to_string())
        .or_insert_with(|| IntermediateTable::new("AppSearch"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(prop.to_string()),
            FieldValue::String(sig.to_string()),
        ]));
}

/// Compiles `<RegistrySearch>` element into `RegLocator`, `AppSearch`, and optional `Signature` tables.
///
/// # Arguments
///
/// * `child` - `<RegistrySearch>` [`XmlNode`].
/// * `parent_id` - Enclosing `Property` identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when `RegLocator` and nested `FileSearch` rows are emitted.
///
/// # Errors
///
/// Returns [`MsiError`](crate::error::MsiError) if `Win64`/`Bitness` attributes are invalid.
pub(super) fn compile_registry_search(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let root_str = child.attribute("Root").unwrap_or("HKLM");
    let root = parse_registry_root(root_str);
    let key = child.attribute("Key").unwrap_or("");
    let name = child.attribute("Name").map(ToString::to_string);
    let sig = child.attribute("Id").map_or_else(
        || {
            let seed = format!(
                "{}_{}_{}_{}",
                parent_id.unwrap_or(""),
                root_str,
                key,
                name.as_deref().unwrap_or("")
            );
            generate_deterministic_id("reg_search", &seed)
        },
        ToString::to_string,
    );
    let mut type_num: i16 = match child.attribute("Type").unwrap_or("raw") {
        "directory" => 0,
        "file" => 1,
        _ => 2,
    };

    let bitness_rule = ComponentBitnessRule::parse_from_attributes(
        "RegistrySearch",
        child.attribute("Win64"),
        child.attribute("Bitness"),
    )?;
    if bitness_rule.resolve_is_64bit(section_arch) {
        type_num |= 0x0010;
    }

    let mut nested_file_searches = Vec::new();
    for sub in &child.children {
        if sub.tag == "FileSearch" {
            type_num &= 0x0010;
            let file_name = sub.attribute("Name").unwrap_or("target.exe");
            let file_sig = sub.attribute("Id").map_or_else(
                || generate_deterministic_id("file_search", &format!("{sig}_{file_name}")),
                ToString::to_string,
            );
            nested_file_searches.push((
                file_sig,
                file_name,
                sub.attribute("MinVersion").map(ToString::to_string),
                sub.attribute("MaxVersion").map(ToString::to_string),
            ));
        }
    }

    section.add_symbol(Symbol::new("Signature", &sig));
    if let Some(parent_prop) = parent_id {
        tables
            .entry("AppSearch".to_string())
            .or_insert_with(|| IntermediateTable::new("AppSearch"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(parent_prop.to_string()),
                FieldValue::String(sig.clone()),
            ]));
    }

    tables
        .entry("RegLocator".to_string())
        .or_insert_with(|| IntermediateTable::new("RegLocator"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(sig),
            FieldValue::Short(root),
            FieldValue::String(key.to_string()),
            name.map_or(FieldValue::Null, FieldValue::String),
            FieldValue::Short(type_num),
        ]));

    for (file_sig, file_name, min_ver, max_ver) in nested_file_searches {
        section.add_symbol(Symbol::new("Signature", &file_sig));
        tables
            .entry("Signature".to_string())
            .or_insert_with(|| IntermediateTable::new("Signature"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(file_sig),
                FieldValue::String(file_name.to_string()),
                min_ver.map_or(FieldValue::Null, FieldValue::String),
                max_ver.map_or(FieldValue::Null, FieldValue::String),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
            ]));
    }
    Ok(())
}

/// Compiles `<DirectorySearch>` element into `DrLocator` table.
///
/// # Arguments
///
/// * `child` - `<DirectorySearch>` [`XmlNode`].
/// * `parent_id` - Enclosing parent signature or property identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_directory_search(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let path = child.attribute("Path").map(ToString::to_string);
    let depth: Option<i16> = child.attribute("Depth").and_then(|d| d.parse().ok());
    let parent = child.attribute("Parent").or(parent_id);
    let sig = child.attribute("Id").map_or_else(
        || {
            let seed = format!("{}_{}", parent.unwrap_or(""), path.as_deref().unwrap_or(""));
            generate_deterministic_id("dir_search", &seed)
        },
        ToString::to_string,
    );

    section.add_symbol(Symbol::new("Signature", &sig));
    tables
        .entry("DrLocator".to_string())
        .or_insert_with(|| IntermediateTable::new("DrLocator"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(sig),
            parent.map_or(FieldValue::Null, |p| FieldValue::String(p.to_string())),
            path.map_or(FieldValue::Null, FieldValue::String),
            depth.map_or(FieldValue::Null, FieldValue::Short),
        ]));
}

/// Compiles `<FileSearch>` element into `Signature` and `AppSearch` tables.
///
/// # Arguments
///
/// * `child` - `<FileSearch>` [`XmlNode`].
/// * `parent_id` - Enclosing property identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_file_search(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let name = child.attribute("Name").unwrap_or("target.exe");
    let sig = child.attribute("Id").map_or_else(
        || {
            let seed = format!("{}_{}", parent_id.unwrap_or(""), name);
            generate_deterministic_id("file_search", &seed)
        },
        ToString::to_string,
    );
    section.add_symbol(Symbol::new("Signature", &sig));

    tables
        .entry("Signature".to_string())
        .or_insert_with(|| IntermediateTable::new("Signature"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(sig.clone()),
            FieldValue::String(name.to_string()),
            child
                .attribute("MinVersion")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            child
                .attribute("MaxVersion")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]));

    if let Some(prop) = parent_id {
        tables
            .entry("AppSearch".to_string())
            .or_insert_with(|| IntermediateTable::new("AppSearch"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(prop.to_string()),
                FieldValue::String(sig),
            ]));
    }
}

/// Compiles `<IniFileSearch>` element into `IniLocator` and `AppSearch` tables.
///
/// # Arguments
///
/// * `child` - `<IniFileSearch>` [`XmlNode`].
/// * `parent_id` - Enclosing property identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_ini_file_search(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let file = child
        .attribute("Name")
        .or_else(|| child.attribute("FileName"))
        .unwrap_or("app.ini");
    let section_name = child.attribute("Section").unwrap_or("Config");
    let key = child.attribute("Key").unwrap_or("Key");
    let sig = child.attribute("Id").map_or_else(
        || {
            let seed = format!(
                "{}_{}_{}_{}",
                parent_id.unwrap_or(""),
                file,
                section_name,
                key
            );
            generate_deterministic_id("ini_search", &seed)
        },
        ToString::to_string,
    );
    let field: Option<i16> = child.attribute("Field").and_then(|f| f.parse().ok());
    let type_num: Option<i16> = child.attribute("Type").and_then(|t| t.parse().ok());

    section.add_symbol(Symbol::new("Signature", &sig));
    tables
        .entry("IniLocator".to_string())
        .or_insert_with(|| IntermediateTable::new("IniLocator"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(sig.clone()),
            FieldValue::String(file.to_string()),
            FieldValue::String(section_name.to_string()),
            FieldValue::String(key.to_string()),
            field.map_or(FieldValue::Null, FieldValue::Short),
            type_num.map_or(FieldValue::Null, FieldValue::Short),
        ]));

    if let Some(prop) = parent_id {
        tables
            .entry("AppSearch".to_string())
            .or_insert_with(|| IntermediateTable::new("AppSearch"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(prop.to_string()),
                FieldValue::String(sig),
            ]));
    }
}

/// Compiles `<ComponentSearch>` element into `CompLocator` and `AppSearch` tables.
///
/// # Arguments
///
/// * `child` - `<ComponentSearch>` [`XmlNode`].
/// * `parent_id` - Enclosing property identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_component_search(
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let guid = child
        .attribute("Guid")
        .unwrap_or("{00000000-0000-0000-0000-000000000000}");
    let sig = child.attribute("Id").map_or_else(
        || {
            let seed = format!("{}_{}", parent_id.unwrap_or(""), guid);
            generate_deterministic_id("comp_search", &seed)
        },
        ToString::to_string,
    );
    let type_num: Option<i16> = child.attribute("Type").and_then(|t| t.parse().ok());

    section.add_symbol(Symbol::new("Signature", &sig));
    tables
        .entry("CompLocator".to_string())
        .or_insert_with(|| IntermediateTable::new("CompLocator"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(sig.clone()),
            FieldValue::String(guid.to_string()),
            type_num.map_or(FieldValue::Null, FieldValue::Short),
        ]));

    if let Some(prop) = parent_id {
        tables
            .entry("AppSearch".to_string())
            .or_insert_with(|| IntermediateTable::new("AppSearch"))
            .push_record(Record::with_fields(vec![
                FieldValue::String(prop.to_string()),
                FieldValue::String(sig),
            ]));
    }
}
