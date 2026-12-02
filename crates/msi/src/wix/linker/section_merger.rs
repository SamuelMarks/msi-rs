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
                    drop(crate::wix::ui_library::inject_ui_library(
                        db, set, None, None, None,
                    ));
                    return;
                }
            }
        }
    }
}

/// Returns `true` if a control of `ctype` and `attrs` participates in dialog Tab navigation.
///
/// # Arguments
///
/// * `ctype` - Control `Type` column string.
/// * `attrs` - Control `Attributes` bitmask.
///
/// # Returns
///
/// `true` when visible and focusable.
fn is_tabbable_control_type(ctype: &str, attrs: i32) -> bool {
    (attrs & 1) != 0
        && !matches!(
            ctype,
            "Text"
                | "Line"
                | "Bitmap"
                | "Icon"
                | "GroupBox"
                | "ProgressBar"
                | "Billboard"
                | "VolumeCostList"
        )
}

/// Wires circular `Control.Control_Next` tab-order chains and ensures `Dialog.Control_First` names a focusable control (#19).
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `Dialog` and `Control` tables are updated.
#[allow(
    clippy::redundant_pub_crate,
    reason = "Visibility restricted to crate under workspace -D unreachable-pub"
)]
pub(crate) fn wire_dialog_tab_orders(db: &mut LinkedDatabase) {
    let dialog_names: Vec<String> = db
        .get_records("Dialog")
        .iter()
        .filter_map(|r| r.get_str(0).map(str::to_string))
        .collect();

    let mut resolved_first_by_dlg: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    if let Some(ctrl_rows) = db.tables.get_mut("Control") {
        for dlg in &dialog_names {
            let mut tabbable_indices: Vec<(usize, String)> = Vec::new();
            let mut already_wired = false;
            for (idx, r) in ctrl_rows.iter().enumerate() {
                if r.get_str(0) != Some(dlg.as_str()) {
                    continue;
                }
                if r.get_str(10).is_some_and(|s| !s.is_empty()) {
                    already_wired = true;
                }
                let Some(ctrl_id) = r.get_str(1).map(str::to_string) else {
                    continue;
                };
                let ctype = r.get_str(2).unwrap_or("");
                let attrs = r.get_i32(7).unwrap_or(3);
                let is_error_first = dlg == "ErrorDlg" && ctrl_id == "ErrorText";
                if is_error_first || is_tabbable_control_type(ctype, attrs) {
                    tabbable_indices.push((idx, ctrl_id));
                }
            }

            if let Some((_, first_tab_id)) = tabbable_indices.first() {
                resolved_first_by_dlg.insert(dlg.clone(), first_tab_id.clone());
            }

            if !already_wired && !tabbable_indices.is_empty() {
                let len = tabbable_indices.len();
                for pos in 0..len {
                    let cur_idx = tabbable_indices.get(pos).map_or(0, |t| t.0);
                    let next_pos = if pos.saturating_add(1) == len {
                        0
                    } else {
                        pos.saturating_add(1)
                    };
                    let next_name = tabbable_indices
                        .get(next_pos)
                        .map_or_else(String::new, |t| t.1.clone());
                    for rec in ctrl_rows.iter_mut().skip(cur_idx).take(1) {
                        rec.set(10, FieldValue::String(next_name.clone()));
                    }
                }
            }
        }
    }

    let tabbable_pairs: HashSet<(String, String)> = db
        .get_records("Control")
        .iter()
        .filter_map(|cr| {
            let dlg = cr.get_str(0)?;
            let cid = cr.get_str(1)?;
            cr.get_str(10).filter(|nx| !nx.is_empty())?;
            Some((dlg.to_string(), cid.to_string()))
        })
        .collect();

    let has_files_in_use = db
        .get_records("Dialog")
        .iter()
        .any(|r| r.get_str(0) == Some("FilesInUse"));
    if has_files_in_use {
        db.tables.entry("ListBox".to_string()).or_default();
    }

    if let Some(dlg_rows) = db.tables.get_mut("Dialog") {
        for r in dlg_rows.iter_mut() {
            let Some(dlg_name) = r.get_str(0).map(str::to_string) else {
                continue;
            };
            if let Some(first_tab) = resolved_first_by_dlg.get(&dlg_name) {
                let cur_first = r.get_str(7).unwrap_or("").to_string();
                if !tabbable_pairs.contains(&(dlg_name, cur_first)) {
                    r.set(7, FieldValue::String(first_tab.clone()));
                }
            }
        }
    }
}

/// Populates default `WixUI_Font_*` rows in `TextStyle` without duplicating existing `TextStyle` primary keys.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`] receiving missing standard Tahoma `TextStyle` rows.
pub(super) fn ensure_default_text_styles(db: &mut LinkedDatabase) {
    if db.get_records("Dialog").is_empty() && db.get_records("TextStyle").is_empty() {
        return;
    }
    let existing: HashSet<String> = db
        .get_records("TextStyle")
        .iter()
        .filter_map(|r| r.get_str(0).map(str::to_string))
        .collect();
    let text_styles = [
        ("WixUI_Font_Normal", "Tahoma", 8, 0, 0),
        ("WixUI_Font_Bigger", "Tahoma", 12, 0, 1),
        ("WixUI_Font_Title", "Tahoma", 9, 0, 1),
        ("WixUI_Font_Bold", "Tahoma", 8, 0, 1),
    ];
    for (name, face, sz, color, bits) in text_styles {
        if !existing.contains(name) {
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

/// Resolves standard directory hierarchy rooted at `TARGETDIR` without duplicating existing `Directory` rows.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `Directory` table is augmented with `TARGETDIR` and referenced standard folders.
pub(super) fn resolve_standard_directories(db: &mut LinkedDatabase) {
    if let Some(dir_rows) = db.tables.get_mut("Directory") {
        let mut seen_ids = HashSet::new();
        dir_rows.retain(|r| match r.get(0) {
            Some(FieldValue::String(s)) => seen_ids.insert(s.clone()),
            _ => true,
        });
    }

    let mut existing_dirs: HashSet<String> = db
        .get_records("Directory")
        .iter()
        .filter_map(|r| match r.get(0) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();

    if existing_dirs.insert("TARGETDIR".to_string()) {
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
        if existing_dirs.insert(needed.clone()) {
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

/// Injects standard action sequences into `InstallExecuteSequence`, `InstallUISequence`, `AdminExecuteSequence`, `AdminUISequence`, and `AdvtExecuteSequence`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] receiving missing standard execute, UI, admin, and advertise actions.
pub(super) fn sequence_standard_actions(db: &mut LinkedDatabase) {
    backfill_major_upgrade_rows(db);
    drop(db.tables.remove("_WixComponentRegistryKeyPath"));

    let has_upgrade = !db.get_records("Upgrade").is_empty();
    let has_appsearch = !db.get_records("AppSearch").is_empty();
    let has_launch_cond = !db.get_records("LaunchCondition").is_empty();
    let has_services = !db.get_records("ServiceInstall").is_empty()
        || !db.get_records("ServiceControl").is_empty();
    let has_svc_config = !db.get_records("MsiServiceConfig").is_empty()
        || !db.get_records("MsiServiceConfigFailureActions").is_empty();
    let has_env = !db.get_records("Environment").is_empty();
    let has_create_folders =
        !db.get_records("CreateFolder").is_empty() || !db.get_records("LockPermissions").is_empty();
    let has_files = !db.get_records("File").is_empty()
        || !db.get_records("RemoveFile").is_empty()
        || !db.get_records("MoveFile").is_empty()
        || !db.get_records("DuplicateFile").is_empty();
    let is_bare_db = db.get_records("Component").is_empty() && db.get_records("Feature").is_empty();
    let has_shortcuts = !db.get_records("Shortcut").is_empty();
    let has_move_files = !db.get_records("MoveFile").is_empty();
    let has_dup_files = !db.get_records("DuplicateFile").is_empty();
    let has_registry =
        !db.get_records("Registry").is_empty() || !db.get_records("RemoveRegistry").is_empty();
    let has_ini =
        !db.get_records("IniFile").is_empty() || !db.get_records("RemoveIniFile").is_empty();
    let has_pub_comp = !db.get_records("PublishComponent").is_empty();

    let existing_actions: HashSet<String> = db
        .get_records("InstallExecuteSequence")
        .iter()
        .filter_map(|r| r.get_str(0).map(str::to_string))
        .collect();

    for std_action in STANDARD_INSTALL_EXECUTE_ACTIONS {
        let should_include = match std_action.name {
            "FindRelatedProducts" | "MigrateFeatureStates" => has_upgrade,
            "AppSearch" => has_appsearch,
            "LaunchConditions" => has_launch_cond,
            "StopServices" | "DeleteServices" | "InstallServices" | "StartServices" => has_services,
            "MsiConfigureServices" => has_svc_config,
            "WriteEnvironmentStrings" | "RemoveEnvironmentStrings" => has_env,
            "CreateFolders" | "RemoveFolders" => has_create_folders,
            "InstallFiles" | "RemoveFiles" => has_files || is_bare_db,
            "CreateShortcuts" | "RemoveShortcuts" => has_shortcuts,
            "MoveFiles" => has_move_files,
            "DuplicateFiles" | "RemoveDuplicateFiles" => has_dup_files,
            "WriteRegistryValues" | "RemoveRegistryValues" => has_registry,
            "WriteIniValues" | "RemoveIniValues" => has_ini,
            "PublishComponents" | "UnpublishComponents" => has_pub_comp,
            _ => true,
        };

        if should_include && !existing_actions.contains(std_action.name) {
            db.add_record("InstallExecuteSequence", std_action_record(std_action));
        }
    }

    let want_ui_seq = !db.get_records("InstallUISequence").is_empty()
        || !db.get_records("Dialog").is_empty()
        || has_upgrade
        || has_appsearch
        || has_launch_cond;
    if want_ui_seq {
        let existing_ui_actions: HashSet<String> = db
            .get_records("InstallUISequence")
            .iter()
            .filter_map(|r| r.get_str(0).map(str::to_string))
            .collect();

        for std_ui_action in STANDARD_INSTALL_UI_ACTIONS {
            let should_include = match std_ui_action.name {
                "FindRelatedProducts" | "MigrateFeatureStates" => has_upgrade,
                "AppSearch" => has_appsearch,
                "LaunchConditions" => has_launch_cond,
                _ => true,
            };
            if should_include && !existing_ui_actions.contains(std_ui_action.name) {
                db.add_record("InstallUISequence", std_action_record(std_ui_action));
            }
        }
    }

    populate_admin_advt_and_backfill_sequences(db, is_bare_db);
}

/// Converts a [`crate::wix::standard_defs::StandardActionOrder`] specification into a 3-column sequence table [`Record`].
///
/// # Arguments
///
/// * `act` - Standard action definition containing action name, optional condition, and default sequence.
///
/// # Returns
///
/// A 3-field `(Action, Condition, Sequence)` [`Record`].
pub(super) fn std_action_record(act: &crate::wix::standard_defs::StandardActionOrder) -> Record {
    Record::with_fields(vec![
        FieldValue::String(act.name.to_string()),
        act.condition
            .map_or(FieldValue::Null, |c| FieldValue::String(c.to_string())),
        FieldValue::Short(act.sequence),
    ])
}

/// Populates `AdminExecuteSequence`, `AdminUISequence`, `AdvtExecuteSequence`, and backfills unsequenced standard actions.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose sequence tables are updated.
/// * `is_bare_db` - Whether `db` has neither `Component` nor `Feature` rows.
fn populate_admin_advt_and_backfill_sequences(db: &mut LinkedDatabase, is_bare_db: bool) {
    use crate::database::standard_defs::{
        KNOWN_EXTRA_STANDARD_ACTIONS, STANDARD_ADMIN_EXECUTE_ACTIONS, STANDARD_ADMIN_UI_ACTIONS,
        STANDARD_ADVT_EXECUTE_ACTIONS,
    };

    if !is_bare_db {
        for (tbl_name, defs) in [
            ("AdminExecuteSequence", STANDARD_ADMIN_EXECUTE_ACTIONS),
            ("AdminUISequence", STANDARD_ADMIN_UI_ACTIONS),
            ("AdvtExecuteSequence", STANDARD_ADVT_EXECUTE_ACTIONS),
        ] {
            let existing: HashSet<String> = db
                .get_records(tbl_name)
                .iter()
                .filter_map(|r| r.get_str(0).map(str::to_string))
                .collect();
            for act in defs {
                if !existing.contains(act.name) {
                    db.add_record(tbl_name, std_action_record(act));
                }
            }
        }
    }

    // Backfill default sequence number on explicitly authored standard actions lacking Before/After/Sequence
    let relative_actions: HashSet<(String, String)> = db
        .get_records("_WixSequenceRelative")
        .iter()
        .filter_map(|r| Some((r.get_str(0)?.to_string(), r.get_str(1)?.to_string())))
        .collect();
    for seq_tbl in [
        "InstallExecuteSequence",
        "InstallUISequence",
        "AdminExecuteSequence",
        "AdminUISequence",
        "AdvtExecuteSequence",
    ] {
        if let Some(rows) = db.tables.get_mut(seq_tbl) {
            for row in rows.iter_mut() {
                if row.get(2) == Some(&FieldValue::Null) {
                    let act_name = row.get_str(0).unwrap_or("").to_string();
                    if !relative_actions.contains(&(seq_tbl.to_string(), act_name.clone())) {
                        if let Some(def_seq) = STANDARD_INSTALL_EXECUTE_ACTIONS
                            .iter()
                            .chain(STANDARD_INSTALL_UI_ACTIONS.iter())
                            .chain(KNOWN_EXTRA_STANDARD_ACTIONS.iter())
                            .find(|a| a.name == act_name)
                            .map(|a| a.sequence)
                        {
                            row.set(2, FieldValue::Short(def_seq));
                        }
                    }
                }
            }
        }
    }
}

/// Backfills `UpgradeCode` and `ProductVersion` on `<MajorUpgrade>` rows authored in separate fragments (#4).
fn backfill_major_upgrade_rows(db: &mut LinkedDatabase) {
    let upg_code = db.get_property_value("UpgradeCode").map(str::to_string);
    let prod_ver = db.get_property_value("ProductVersion").map(str::to_string);
    if let Some(upg_rows) = db.tables.get_mut("Upgrade") {
        for r in upg_rows.iter_mut() {
            if r.get_str(0) == Some("{00000000-0000-0000-0000-000000000000}") {
                if let Some(ref uc) = upg_code {
                    r.set(0, FieldValue::String(uc.clone()));
                }
            }
            if let Some(ref pv) = prod_ver {
                if r.get_str(6) == Some("WIX_UPGRADE_DETECTED")
                    && r.get(2) == Some(&FieldValue::Null)
                {
                    r.set(2, FieldValue::String(pv.clone()));
                } else if r.get_str(6) == Some("WIX_DOWNGRADE_DETECTED")
                    && r.get(1) == Some(&FieldValue::Null)
                {
                    r.set(1, FieldValue::String(pv.clone()));
                }
            }
        }
    }
}

/// Synthesizes `SecureCustomProperties` and `MsiHiddenProperties` from `_WixSecureProperty` and `_WixHiddenProperty` staging rows.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `Property` table is updated.
pub(super) fn finalize_property_lists(db: &mut LinkedDatabase) {
    for (staging_tbl, target_prop) in [
        ("_WixSecureProperty", "SecureCustomProperties"),
        ("_WixHiddenProperty", "MsiHiddenProperties"),
    ] {
        let staged = db.tables.remove(staging_tbl).unwrap_or_default();
        let mut items: Vec<String> = staged
            .iter()
            .filter_map(|r| r.get_str(0).filter(|s| !s.is_empty()).map(str::to_string))
            .collect();

        if let Some(prop_rows) = db.tables.get_mut("Property") {
            let mut rest = Vec::new();
            for row in prop_rows.drain(..) {
                if row.get(0) == Some(&FieldValue::String(target_prop.to_string())) {
                    if let Some(FieldValue::String(existing)) = row.get(1) {
                        for part in existing.split(';') {
                            let trimmed = part.trim();
                            if !trimmed.is_empty() {
                                items.push(trimmed.to_string());
                            }
                        }
                    }
                } else {
                    rest.push(row);
                }
            }
            *prop_rows = rest;
        }

        items.sort_unstable();
        items.dedup();
        if !items.is_empty() {
            db.add_record(
                "Property",
                Record::with_fields(vec![
                    FieldValue::String(target_prop.to_string()),
                    FieldValue::String(items.join(";")),
                ]),
            );
        }
    }
}

/// Normalizes `CustomAction` to the standard 4-column MSI schema (`Action`, `Type`, `Source`, `Target`)
/// whenever no `CustomAction` row specifies an `ExtendedType` bitmask, ensuring `Database.Merge`
/// compatibility with Windows SDK `.cub` ICE validation databases (`#18`).
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `CustomAction` schema and rows are normalized.
pub(super) fn normalize_custom_action_schema(db: &mut LinkedDatabase) {
    use crate::database::catalogs::TableSchema;
    use crate::database::column::{ColumnDef, DataType};

    let has_extended = db
        .get_records("CustomAction")
        .iter()
        .any(|r| matches!(r.get(4), Some(FieldValue::Long(_) | FieldValue::Short(_))));
    if !has_extended {
        if let Some(rows) = db.tables.get_mut("CustomAction") {
            for r in rows.iter_mut() {
                if r.len() > 4 {
                    let trimmed = r.fields().get(..4).unwrap_or_default().to_vec();
                    *r = Record::with_fields(trimmed);
                }
            }
        }
        let four_col = TableSchema::new("CustomAction")
            .with_column(ColumnDef::new("Action", DataType::String { max_len: 72 }).primary_key())
            .with_column(ColumnDef::new("Type", DataType::Short))
            .with_column(ColumnDef::new("Source", DataType::String { max_len: 64 }).nullable())
            .with_column(ColumnDef::new("Target", DataType::String { max_len: 255 }).nullable());
        db.catalog.upsert_table(four_col);
    }
}

/// Canonical Windows SDK (`darice.cub`) `_Validation` column specification.
#[derive(Debug, Clone, Copy)]
struct CubColumnSpec {
    /// Target table name (`_Validation`, `Binary`, or `CustomAction`).
    table: &'static str,
    /// Target column name.
    column: &'static str,
    /// Nullable flag (`"Y"` or `"N"`).
    nullable: &'static str,
    /// Optional minimum integer value.
    min_val: Option<i32>,
    /// Optional maximum integer value.
    max_val: Option<i32>,
    /// Optional `Category` identifier.
    category: Option<&'static str>,
    /// Optional `Set` enumeration string.
    set_vals: Option<&'static str>,
    /// Column description matching `darice.cub`.
    description: &'static str,
}

/// Static table of `darice.cub` `_Validation` rows for tables shared between the MSI and `darice.cub`.
const CUB_COLUMN_SPECS: &[CubColumnSpec] = &[
    CubColumnSpec {
        table: "_Validation",
        column: "Table",
        nullable: "N",
        min_val: None,
        max_val: None,
        category: Some("Identifier"),
        set_vals: None,
        description: "Name of table",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "Column",
        nullable: "N",
        min_val: None,
        max_val: None,
        category: Some("Identifier"),
        set_vals: None,
        description: "Name of column",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "Nullable",
        nullable: "N",
        min_val: None,
        max_val: None,
        category: None,
        set_vals: Some("Y;N;@"),
        description: "Whether the column is nullable",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "MinValue",
        nullable: "Y",
        min_val: Some(-2_147_483_647),
        max_val: Some(2_147_483_647),
        category: None,
        set_vals: None,
        description: "Minimum value allowed",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "MaxValue",
        nullable: "Y",
        min_val: Some(-2_147_483_647),
        max_val: Some(2_147_483_647),
        category: None,
        set_vals: None,
        description: "Maximum value allowed",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "KeyTable",
        nullable: "Y",
        min_val: None,
        max_val: None,
        category: Some("Identifier"),
        set_vals: None,
        description: "For foreign key, Name of table to which data must link",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "KeyColumn",
        nullable: "Y",
        min_val: Some(1),
        max_val: Some(32),
        category: None,
        set_vals: None,
        description: "Column to which foreign key connects",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "Category",
        nullable: "Y",
        min_val: None,
        max_val: None,
        category: None,
        set_vals: Some("Text;Formatted;Template;Condition;Guid;Path;Version;Language;Identifier;Binary;UpperCase;LowerCase;Filename;Paths;AnyPath;WildCardFilename;RegPath;KeyFormatted;CustomSource;Property;Cabinet;Shortcut;URL"),
        description: "String category",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "Set",
        nullable: "Y",
        min_val: None,
        max_val: None,
        category: Some("Text"),
        set_vals: None,
        description: "Set of values that are permitted",
    },
    CubColumnSpec {
        table: "_Validation",
        column: "Description",
        nullable: "Y",
        min_val: None,
        max_val: None,
        category: Some("Text"),
        set_vals: None,
        description: "Description of column",
    },
    CubColumnSpec {
        table: "Binary",
        column: "Name",
        nullable: "N",
        min_val: None,
        max_val: None,
        category: Some("Identifier"),
        set_vals: None,
        description: "Unique key identifying the binary data.",
    },
    CubColumnSpec {
        table: "Binary",
        column: "Data",
        nullable: "N",
        min_val: None,
        max_val: None,
        category: Some("Binary"),
        set_vals: None,
        description: "The unformatted binary data.",
    },
    CubColumnSpec {
        table: "CustomAction",
        column: "Action",
        nullable: "N",
        min_val: None,
        max_val: None,
        category: Some("Identifier"),
        set_vals: None,
        description: "Primary key, name of action, normally appears in sequence table unless private use.",
    },
    CubColumnSpec {
        table: "CustomAction",
        column: "Type",
        nullable: "N",
        min_val: Some(1),
        max_val: Some(32_767),
        category: None,
        set_vals: None,
        description: "The numeric custom action type, consisting of source location, code type, entry, option flags.",
    },
    CubColumnSpec {
        table: "CustomAction",
        column: "Source",
        nullable: "Y",
        min_val: None,
        max_val: None,
        category: Some("CustomSource"),
        set_vals: None,
        description: "The table reference of the source of the code.",
    },
    CubColumnSpec {
        table: "CustomAction",
        column: "Target",
        nullable: "Y",
        min_val: None,
        max_val: None,
        category: Some("Formatted"),
        set_vals: None,
        description: "Excecution parameter, depends on the type of custom action",
    },
    CubColumnSpec {
        table: "CustomAction",
        column: "ExtendedType",
        nullable: "Y",
        min_val: Some(0),
        max_val: Some(2_147_483_647),
        category: None,
        set_vals: None,
        description: "A numeric custom action type that extends code type or option flags of the Type column.",
    },
];

/// Returns the canonical Windows SDK (`darice.cub`) `_Validation` row when `(table, column)` is one of
/// `_Validation`, `Binary`, or `CustomAction` so `MsiDatabaseMerge` produces zero `_Validation` conflicts.
fn cub_exact_validation_row(table: &str, column: &str) -> Option<Record> {
    let spec = CUB_COLUMN_SPECS
        .iter()
        .find(|entry| entry.table == table && entry.column == column)?;

    Some(Record::with_fields(vec![
        FieldValue::String(table.to_string()),
        FieldValue::String(column.to_string()),
        FieldValue::String(spec.nullable.to_string()),
        spec.min_val.map_or(FieldValue::Null, FieldValue::Long),
        spec.max_val.map_or(FieldValue::Null, FieldValue::Long),
        FieldValue::Null,
        FieldValue::Null,
        spec.category
            .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
        spec.set_vals
            .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
        FieldValue::String(spec.description.to_string()),
    ]))
}

/// Generates the standard `_Validation` table for `_Validation`, all core MSI SDK tables, and every table present in `db`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] receiving deduplicated `_Validation` column metadata rows.
#[allow(
    clippy::redundant_pub_crate,
    reason = "Visibility restricted to crate under workspace -D unreachable-pub"
)]
pub(crate) fn generate_validation_table(db: &mut LinkedDatabase) {
    let core_tables = [
        "_Validation",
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

    let mut target_tables: Vec<String> = core_tables.iter().map(|s| (*s).to_string()).collect();
    for tbl_name in db.tables.keys() {
        if !tbl_name.starts_with('_') || tbl_name == "_Validation" {
            target_tables.push(tbl_name.clone());
        }
    }
    target_tables.sort_unstable();
    target_tables.dedup();

    let mut existing_pairs: HashSet<(String, String)> = db
        .get_records("_Validation")
        .iter()
        .filter_map(|r| Some((r.get_str(0)?.to_string(), r.get_str(1)?.to_string())))
        .collect();

    let mut validation_records = Vec::new();
    for tbl in &target_tables {
        if let Some(schema) = db.catalog.get_table(tbl) {
            for col in schema.columns() {
                if !existing_pairs.insert((tbl.clone(), col.name.clone())) {
                    continue;
                }
                if let Some(exact_row) = cub_exact_validation_row(tbl, &col.name) {
                    validation_records.push(exact_row);
                    continue;
                }
                let nullable = if col.nullable { "Y" } else { "N" };
                let (min_val, max_val, category, set_vals) =
                    infer_validation_constraints(tbl, &col.name, col.data_type);
                validation_records.push(Record::with_fields(vec![
                    FieldValue::String(tbl.clone()),
                    FieldValue::String(col.name.clone()),
                    FieldValue::String(nullable.to_string()),
                    min_val,
                    max_val,
                    FieldValue::Null,
                    FieldValue::Null,
                    category,
                    set_vals,
                    FieldValue::String(format!("{} column of {} table", col.name, tbl)),
                ]));
            }
        }
    }

    for rec in validation_records {
        db.add_record("_Validation", rec);
    }
}

/// Infers standard MSI `_Validation` `MinValue`, `MaxValue`, `Category`, and `Set` metadata for `(table, column)`.
fn infer_validation_constraints(
    table: &str,
    column: &str,
    data_type: crate::database::column::DataType,
) -> (FieldValue, FieldValue, FieldValue, FieldValue) {
    use crate::database::column::DataType;

    match data_type {
        DataType::Short => (
            FieldValue::Long(-32_767),
            FieldValue::Long(32_767),
            FieldValue::Null,
            FieldValue::Null,
        ),
        DataType::Long => {
            if table == "MsiFileHash" {
                (
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                )
            } else {
                (
                    FieldValue::Long(-2_147_483_647),
                    FieldValue::Long(2_147_483_647),
                    FieldValue::Null,
                    FieldValue::Null,
                )
            }
        }
        DataType::Stream => (
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("Binary".to_string()),
            FieldValue::Null,
        ),
        DataType::String { .. } => {
            let cat = if column == "Condition" {
                "Condition"
            } else if matches!(column, "ComponentId" | "UpgradeCode") {
                "Guid"
            } else {
                "Text"
            };
            (
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::String(cat.to_string()),
                FieldValue::Null,
            )
        }
    }
}
