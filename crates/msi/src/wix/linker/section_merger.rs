//! Active section table merger, standard directory/action injection, localization, and `_Validation` generation.

use super::{
    Linker, STANDARD_DIRECTORIES, STANDARD_INSTALL_EXECUTE_ACTIONS, STANDARD_INSTALL_UI_ACTIONS,
};
use crate::database::memory::LinkedDatabase;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::wix::wixobj::IntermediateSection;
use std::collections::HashSet;

/// Merges `active_sections` into a new [`LinkedDatabase`] and runs registered `WixExtension` link hooks.
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] holding registered `WiX` extensions.
/// * `active_sections` - Reachable intermediate sections resolved from the symbol graph.
///
/// # Returns
///
/// Newly merged [`LinkedDatabase`] populated with all active section records.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] if duplicate primary-key merging or extension linking fails.
pub(super) fn merge_active_sections(
    linker: &Linker,
    active_sections: &[IntermediateSection],
) -> Result<LinkedDatabase> {
    let mut db = LinkedDatabase::default();
    for sec in active_sections {
        for tbl in &sec.tables {
            for rec in &tbl.records {
                db.add_or_merge_record(&tbl.name, rec.clone())?;
            }
        }
    }

    for ext in linker.extension_registry.clone().iter() {
        ext.link_database(&mut db)?;
    }
    Ok(db)
}

/// Expands `!(loc.StringId)` tokens in all string fields across all database tables.
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] owning the localization catalog and culture list.
/// * `db` - Mutable [`LinkedDatabase`] whose string fields are expanded in place.
///
/// # Returns
///
/// `Ok(())` when all localization tokens have been resolved.
///
/// # Errors
///
/// Returns [`crate::error::MsiError::WixLinker`] if a referenced `!(loc.*)` string identifier is missing.
pub(super) fn expand_localization_tokens(linker: &Linker, db: &mut LinkedDatabase) -> Result<()> {
    for records in db.tables.values_mut() {
        for rec in records {
            for field in rec.fields_mut() {
                if let FieldValue::String(ref mut s) = field {
                    if s.contains("!(loc.") {
                        *s = linker.loc_catalog.expand_loc_tokens(s, &linker.cultures)?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Injects standard `WixUiDialogSet` tables when a `UIRef` references a built-in dialog set.
///
/// # Arguments
///
/// * `active_sections` - Reachable intermediate sections inspected for `UI` symbol references.
/// * `db` - Target [`LinkedDatabase`] receiving dialog, control, and event rows when `Dialog` is empty.
pub(super) fn ingest_referenced_ui(
    active_sections: &[IntermediateSection],
    db: &mut LinkedDatabase,
) {
    for sec in active_sections {
        for rf in &sec.references {
            if rf.namespace == "UI" {
                if let Ok(set) = rf.id.parse::<crate::wix::ui_library::WixUiDialogSet>() {
                    if db.get_records("Dialog").is_empty() {
                        drop(crate::wix::ui_library::inject_ui_library(
                            db, set, None, None, None,
                        ));
                        break;
                    }
                }
            }
        }
    }
}

/// Populates default `WixUI_Font_*` rows in `TextStyle` when no `TextStyle` table exists.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`] receiving standard Tahoma `TextStyle` rows.
pub(super) fn ensure_default_text_styles(db: &mut LinkedDatabase) {
    if db.get_records("TextStyle").is_empty() {
        let text_styles = [
            ("WixUI_Font_Normal", "Tahoma", 8, 0, 0),
            ("WixUI_Font_Bigger", "Tahoma", 12, 0, 1),
            ("WixUI_Font_Title", "Tahoma", 9, 0, 1),
            ("WixUI_Font_Bold", "Tahoma", 8, 0, 1),
        ];
        for (name, face, sz, color, bits) in text_styles {
            db.add_record(
                "TextStyle",
                Record::with_fields(vec![
                    FieldValue::String(name.to_string()),
                    FieldValue::String(face.to_string()),
                    FieldValue::Short(sz),
                    FieldValue::Long(color),
                    FieldValue::Short(bits),
                ]),
            );
        }
    }
}

/// Resolves standard directory hierarchy rooted at `TARGETDIR`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `Directory` table is augmented with `TARGETDIR` and referenced standard folders.
pub(super) fn resolve_standard_directories(db: &mut LinkedDatabase) {
    let existing_dirs: HashSet<String> = db
        .get_records("Directory")
        .iter()
        .filter_map(|r| match r.get(0) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();

    if !existing_dirs.contains("TARGETDIR") {
        let target_dir_rec = Record::with_fields(vec![
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Null,
            FieldValue::String("SourceDir".to_string()),
        ]);
        db.add_record("Directory", target_dir_rec);
    }

    let mut needed_dirs: HashSet<String> = db
        .get_records("Component")
        .iter()
        .filter_map(|r| match r.get(2) {
            Some(FieldValue::String(d)) => Some(d.clone()),
            _ => None,
        })
        .collect();
    for r in db.get_records("Directory") {
        if let Some(FieldValue::String(parent_d)) = r.get(1) {
            if !parent_d.is_empty() {
                needed_dirs.insert(parent_d.clone());
            }
        }
    }

    for needed in needed_dirs {
        if !existing_dirs.contains(&needed) {
            if let Some(std_dir) = STANDARD_DIRECTORIES
                .iter()
                .find(|d| d.id == needed.as_str())
            {
                let parent = std_dir
                    .parent_id
                    .map_or(FieldValue::Null, |p| FieldValue::String(p.to_string()));
                let rec = Record::with_fields(vec![
                    FieldValue::String(std_dir.id.to_string()),
                    parent,
                    FieldValue::String(std_dir.default_dir.to_string()),
                ]);
                db.add_record("Directory", rec);
            }
        }
    }
}

/// Injects standard action sequences into `InstallExecuteSequence` and `InstallUISequence`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] receiving missing standard execute and UI actions.
pub(super) fn sequence_standard_actions(db: &mut LinkedDatabase) {
    let existing_actions: HashSet<String> = db
        .get_records("InstallExecuteSequence")
        .iter()
        .filter_map(|r| match r.get(0) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();

    let has_services = !db.get_records("ServiceInstall").is_empty()
        || !db.get_records("ServiceControl").is_empty();
    let has_env = !db.get_records("Environment").is_empty();
    let has_create_folders = !db.get_records("CreateFolder").is_empty();
    let has_remove_folders = !db.get_records("RemoveFolder").is_empty();
    let has_remove_files = !db.get_records("RemoveFile").is_empty();
    let has_shortcuts = !db.get_records("Shortcut").is_empty();
    let has_move_files =
        !db.get_records("MoveFile").is_empty() || !db.get_records("DuplicateFile").is_empty();
    let has_ini =
        !db.get_records("IniFile").is_empty() || !db.get_records("RemoveIniFile").is_empty();

    for std_action in STANDARD_INSTALL_EXECUTE_ACTIONS {
        let should_include = match std_action.name {
            "StopServices" | "DeleteServices" | "InstallServices" | "StartServices" => has_services,
            "WriteEnvironmentStrings" => has_env,
            "CreateFolders" => has_create_folders,
            "RemoveFolders" => has_remove_folders,
            "RemoveFiles" => has_remove_files,
            "RemoveShortcuts" => has_shortcuts,
            "MoveFiles" => has_move_files,
            "WriteIniValues" => has_ini,
            _ => true,
        };

        if should_include && !existing_actions.contains(std_action.name) {
            let rec = Record::with_fields(vec![
                FieldValue::String(std_action.name.to_string()),
                std_action
                    .condition
                    .map_or(FieldValue::Null, |c| FieldValue::String(c.to_string())),
                FieldValue::Short(std_action.sequence),
            ]);
            db.add_record("InstallExecuteSequence", rec);
        }
    }

    if !db.get_records("InstallUISequence").is_empty() || !db.get_records("Dialog").is_empty() {
        let existing_ui_actions: HashSet<String> = db
            .get_records("InstallUISequence")
            .iter()
            .filter_map(|r| match r.get(0) {
                Some(FieldValue::String(s)) => Some(s.clone()),
                _ => None,
            })
            .collect();

        for std_ui_action in STANDARD_INSTALL_UI_ACTIONS {
            if !existing_ui_actions.contains(std_ui_action.name) {
                let rec = Record::with_fields(vec![
                    FieldValue::String(std_ui_action.name.to_string()),
                    FieldValue::Null,
                    FieldValue::Short(std_ui_action.sequence),
                ]);
                db.add_record("InstallUISequence", rec);
            }
        }
    }
}

/// Generates the standard `_Validation` table for all core MSI SDK tables.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] receiving `_Validation` column metadata rows.
pub(super) fn generate_validation_table(db: &mut LinkedDatabase) {
    let core_tables = [
        "ActionText",
        "AdminExecuteSequence",
        "AdminUISequence",
        "AdvtExecuteSequence",
        "Component",
        "CreateFolder",
        "CustomAction",
        "Directory",
        "Feature",
        "FeatureComponents",
        "File",
        "InstallExecuteSequence",
        "InstallUISequence",
        "LaunchCondition",
        "Media",
        "MsiFileHash",
        "Property",
        "Registry",
        "Upgrade",
    ];

    let mut validation_records = Vec::new();
    for tbl in &core_tables {
        if let Some(schema) = db.catalog.get_table(tbl) {
            for col in schema.columns() {
                let nullable = if col.nullable { "Y" } else { "N" };
                validation_records.push(Record::with_fields(vec![
                    FieldValue::String((*tbl).to_string()),
                    FieldValue::String(col.name.clone()),
                    FieldValue::String(nullable.to_string()),
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                ]));
            }
        }
    }

    for rec in validation_records {
        db.add_record("_Validation", rec);
    }
}
