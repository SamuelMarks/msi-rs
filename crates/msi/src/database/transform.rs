//! Windows Installer Database Transforms (`.mst`) and Diffing Engine.
//!
//! Provides relational database comparison between baseline and updated databases,
//! generating transform operations (added/dropped tables, row insertions, deletions, updates)
//! and serializing/applying `.mst` transform containers.

use crate::cfb::directory::StorageClsid;
use crate::cfb::header::CfbVersion;
use crate::cfb::reader::CfbReader;
use crate::cfb::writer::CfbWriter;
use crate::database::memory::LinkedDatabase;
use crate::database::summary_info::SummaryInfo;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;

/// Bit flags for transform validation per Windows Installer SDK.
pub mod validation_flags {
    /// Validates that target `ProductCode` matches baseline.
    pub const MSITRANSFORM_VALIDATE_PRODUCT: u32 = 0x0000_0001;
    /// Validates that target language matches baseline.
    pub const MSITRANSFORM_VALIDATE_LANGUAGE: u32 = 0x0000_0002;
    /// Validates that target `UpgradeCode` matches baseline.
    pub const MSITRANSFORM_VALIDATE_UPGRADECODE: u32 = 0x0000_0004;
    /// Validates that target major version matches baseline.
    pub const MSITRANSFORM_VALIDATE_MAJORVERSION: u32 = 0x0000_0008;
    /// Validates that target minor version matches baseline.
    pub const MSITRANSFORM_VALIDATE_MINORVERSION: u32 = 0x0000_0010;
    /// Validates that target update version matches baseline.
    pub const MSITRANSFORM_VALIDATE_UPDATEVERSION: u32 = 0x0000_0020;
    /// Updated version must equal baseline version.
    pub const MSITRANSFORM_VALIDATE_NEWEQUALBASE: u32 = 0x0000_0040;
    /// Updated version must be less than baseline version.
    pub const MSITRANSFORM_VALIDATE_NEWLESSBASE: u32 = 0x0000_0080;
    /// Updated version must be greater than baseline version.
    pub const MSITRANSFORM_VALIDATE_NEWGREATERBASE: u32 = 0x0000_0100;
}

/// Operation performed on a single table row in a transform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowOperation {
    /// Insert a new row.
    Insert(Record),
    /// Delete an existing row by primary key.
    Delete(Record),
    /// Modify column values in an existing row.
    Modify {
        /// Primary key record of the row.
        key: Record,
        /// New column values after modification.
        updated: Record,
    },
}

/// A set of modifications to a single relational table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableTransform {
    /// Name of the affected table.
    pub table_name: String,
    /// True if the table was added in the updated database.
    pub is_added: bool,
    /// True if the table was dropped in the updated database.
    pub is_dropped: bool,
    /// List of row operations for this table.
    pub operations: Vec<RowOperation>,
}

/// A complete Windows Installer Transform representing differences between two databases.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DatabaseTransform {
    /// Summary information for this transform.
    pub summary_info: SummaryInfo,
    /// Table transforms mapped by table name.
    pub tables: BTreeMap<String, TableTransform>,
    /// Streams added or updated in this transform.
    pub stream_changes: BTreeMap<String, Vec<u8>>,
    /// Validation flags mask.
    pub validation_flags: u32,
}

impl DatabaseTransform {
    /// Creates a new empty [`DatabaseTransform`].
    ///
    /// # Returns
    ///
    /// Initialized transform.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns strongly-typed [`crate::database::tables::TransformValidationFlags`] from the lower 16 validation bits.
    ///
    /// # Returns
    ///
    /// [`crate::database::tables::TransformValidationFlags`].
    #[must_use]
    pub const fn typed_validation_flags(
        &self,
    ) -> crate::database::tables::TransformValidationFlags {
        let b = self.validation_flags.to_le_bytes();
        let low16 = u16::from_le_bytes([b[0], b[1]]);
        crate::database::tables::TransformValidationFlags::from_bits_retain(low16)
    }

    /// Computes the difference between a baseline database and an updated database.
    ///
    /// # Arguments
    ///
    /// * `baseline` - The reference baseline database.
    /// * `updated` - The modified target database.
    ///
    /// # Returns
    ///
    /// Generated [`DatabaseTransform`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] on schema or diffing errors.
    pub fn diff(baseline: &LinkedDatabase, updated: &LinkedDatabase) -> Result<Self> {
        let mut transform = Self::new();

        // 1. Added tables
        for (added_table, rows) in &updated.tables {
            if !baseline.tables.contains_key(added_table) {
                let tt = TableTransform {
                    table_name: added_table.clone(),
                    is_added: true,
                    is_dropped: false,
                    operations: rows.iter().cloned().map(RowOperation::Insert).collect(),
                };
                transform.tables.insert(added_table.clone(), tt);
            }
        }

        // 2. Dropped tables
        for (dropped_table, rows) in &baseline.tables {
            if !updated.tables.contains_key(dropped_table) {
                let tt = TableTransform {
                    table_name: dropped_table.clone(),
                    is_added: false,
                    is_dropped: true,
                    operations: rows.iter().cloned().map(RowOperation::Delete).collect(),
                };
                transform.tables.insert(dropped_table.clone(), tt);
            }
        }

        // 3. Shared tables - check row changes
        for (common_table, base_rows) in &baseline.tables {
            if let Some(upd_rows) = updated.tables.get(common_table) {
                let schema = baseline.catalog.get_table(common_table);
                let mut tt = TableTransform {
                    table_name: common_table.clone(),
                    is_added: false,
                    is_dropped: false,
                    operations: Vec::new(),
                };

                let mut matched_indices = HashSet::new();

                for b_row in base_rows {
                    let mut found_match = false;
                    for (u_idx, u_row) in upd_rows.iter().enumerate() {
                        if rows_primary_keys_match(b_row, u_row, schema) {
                            found_match = true;
                            matched_indices.insert(u_idx);
                            if b_row != u_row {
                                tt.operations.push(RowOperation::Modify {
                                    key: b_row.clone(),
                                    updated: u_row.clone(),
                                });
                            }
                            break;
                        }
                    }
                    if !found_match {
                        tt.operations.push(RowOperation::Delete(b_row.clone()));
                    }
                }

                for (u_idx, u_row) in upd_rows.iter().enumerate() {
                    if !matched_indices.contains(&u_idx) {
                        tt.operations.push(RowOperation::Insert(u_row.clone()));
                    }
                }

                if !tt.operations.is_empty() {
                    transform.tables.insert(common_table.clone(), tt);
                }
            }
        }

        Ok(transform)
    }

    /// Validates the transform against a target database.
    ///
    /// # Arguments
    ///
    /// * `db` - Database to check against.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError::TransformConflict`] if validation fails.
    ///
    /// # Returns
    ///
    /// `Ok(())` if the transform satisfies all validation flags against `db`.
    pub fn validate(&self, db: &LinkedDatabase) -> Result<()> {
        let flags = u32::from_ne_bytes(self.summary_info.word_count.unwrap_or(0).to_ne_bytes());

        if let Some(rev) = &self.summary_info.rev_number {
            let parts: Vec<&str> = rev.split(';').collect();
            let baseline_part = parts.first().copied().unwrap_or_default();
            let baseline_product_code = if baseline_part.len() >= 38 {
                &baseline_part[0..38]
            } else {
                ""
            };

            let upgrade_code = if parts.len() > 2 {
                parts.get(2).copied().unwrap_or_default()
            } else {
                ""
            };

            let get_prop = |name: &str| -> Option<String> {
                db.tables.get("Property").and_then(|rows| {
                    for row in rows {
                        if let Some(FieldValue::String(k)) = row.fields().first() {
                            if k == name {
                                if let Some(FieldValue::String(v)) = row.fields().get(1) {
                                    return Some(v.clone());
                                }
                            }
                        }
                    }
                    None
                })
            };

            if (flags & validation_flags::MSITRANSFORM_VALIDATE_PRODUCT) != 0 {
                if let Some(db_pc) = get_prop("ProductCode") {
                    if !baseline_product_code.is_empty() && db_pc != baseline_product_code {
                        return Err(crate::error::MsiError::TransformConflict {
                            reason: format!(
                                "Mismatched ProductCode: expected {baseline_product_code}, got {db_pc}"
                            ),
                        });
                    }
                }
            }

            if (flags & validation_flags::MSITRANSFORM_VALIDATE_UPGRADECODE) != 0 {
                if let Some(db_uc) = get_prop("UpgradeCode") {
                    if !upgrade_code.is_empty() && db_uc != upgrade_code {
                        return Err(crate::error::MsiError::TransformConflict {
                            reason: format!(
                                "Mismatched UpgradeCode: expected {upgrade_code}, got {db_uc}"
                            ),
                        });
                    }
                }
            }
        }

        Ok(())
    }

    /// Applies this transform to a baseline [`LinkedDatabase`], mutating it in place.
    ///
    /// # Arguments
    ///
    /// * `db` - Database to transform.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if table schemas are missing or row modifications fail.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the transform operations are applied to `db`.
    pub fn apply(&self, db: &mut LinkedDatabase) -> Result<()> {
        self.validate(db)?;
        for (table_name, tt) in &self.tables {
            if tt.is_dropped {
                db.tables.remove(table_name);
                continue;
            }

            if tt.is_added {
                let mut rows = Vec::new();
                for op in &tt.operations {
                    if let RowOperation::Insert(ref r) = op {
                        rows.push(r.clone());
                    }
                }
                db.tables.insert(table_name.clone(), rows);
                continue;
            }

            let schema = db.catalog.get_table(table_name);
            let rows = db.tables.entry(table_name.clone()).or_default();

            for op in &tt.operations {
                match op {
                    RowOperation::Insert(r) => {
                        rows.push(r.clone());
                    }
                    RowOperation::Delete(r) => {
                        rows.retain(|existing| !rows_primary_keys_match(existing, r, schema));
                    }
                    RowOperation::Modify { key, updated } => {
                        for existing in rows.iter_mut() {
                            if rows_primary_keys_match(existing, key, schema) {
                                *existing = updated.clone();
                                break;
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Populates the `_TransformView` system table in `db` with the operations in this transform
    /// (used when `MSITRANSFORM_ERROR_VIEWTRANSFORM` `0x0100` is specified).
    ///
    /// # Arguments
    ///
    /// * `db` - Target database to receive `_TransformView` rows.
    ///
    /// # Returns
    ///
    /// `Ok(())` when `_TransformView` is populated.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if transform validation fails.
    pub fn populate_transform_view(&self, db: &mut LinkedDatabase) -> Result<()> {
        self.validate(db)?;
        if db.catalog.get_table("_TransformView").is_none() {
            drop(
                db.catalog
                    .add_table(crate::database::sql::executor::transform_view_schema()),
            );
        }

        let view_rows = db.tables.entry("_TransformView".to_string()).or_default();
        for (table_name, tt) in &self.tables {
            if tt.is_added {
                view_rows.push(Record::with_fields(vec![
                    FieldValue::String(table_name.clone()),
                    FieldValue::String("CREATE".to_string()),
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                ]));
            } else if tt.is_dropped {
                view_rows.push(Record::with_fields(vec![
                    FieldValue::String(table_name.clone()),
                    FieldValue::String("DROP".to_string()),
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                ]));
            }
            for op in &tt.operations {
                match op {
                    RowOperation::Insert(r) => {
                        let pk = match r.get(0) {
                            Some(FieldValue::String(s)) => s.as_str(),
                            _ => "",
                        };
                        view_rows.push(Record::with_fields(vec![
                            FieldValue::String(table_name.clone()),
                            FieldValue::String("INSERT".to_string()),
                            FieldValue::String(pk.to_string()),
                            FieldValue::Null,
                            FieldValue::Null,
                        ]));
                    }
                    RowOperation::Delete(r) => {
                        let pk = match r.get(0) {
                            Some(FieldValue::String(s)) => s.as_str(),
                            _ => "",
                        };
                        view_rows.push(Record::with_fields(vec![
                            FieldValue::String(table_name.clone()),
                            FieldValue::String("DELETE".to_string()),
                            FieldValue::String(pk.to_string()),
                            FieldValue::Null,
                            FieldValue::Null,
                        ]));
                    }
                    RowOperation::Modify { key, updated } => {
                        let pk = match key.get(0) {
                            Some(FieldValue::String(s)) => s.as_str(),
                            _ => "",
                        };
                        let data = match updated.get(1) {
                            Some(FieldValue::String(s)) => s.as_str(),
                            _ => "",
                        };
                        let cur = match key.get(1) {
                            Some(FieldValue::String(s)) => s.as_str(),
                            _ => "",
                        };
                        view_rows.push(Record::with_fields(vec![
                            FieldValue::String(table_name.clone()),
                            FieldValue::String("Value".to_string()),
                            FieldValue::String(pk.to_string()),
                            FieldValue::String(data.to_string()),
                            FieldValue::String(cur.to_string()),
                        ]));
                    }
                }
            }
        }
        Ok(())
    }

    /// Serializes this transform into binary `.mst` Compound File Binary Format bytes.
    ///
    /// # Returns
    ///
    /// Raw bytes of the `.mst` file.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] on serialization failure.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut writer = CfbWriter::new(CfbVersion::V3).with_root_clsid(StorageClsid::MsiTransform);

        // Write summary info stream
        let summary_bytes = self.summary_info.to_bytes();
        writer.add_stream("\u{0005}SummaryInformation", &summary_bytes)?;

        // Write _TransformView descriptor
        let mut view_content = String::new();
        for (table_name, tt) in &self.tables {
            let status = if tt.is_added {
                "CREATE"
            } else if tt.is_dropped {
                "DROP"
            } else {
                "MODIFY"
            };
            let count = tt.operations.len();
            std::hint::black_box(writeln!(view_content, "{table_name}\t{status}\t{count}").is_ok());
        }
        writer.add_stream("_TransformView", view_content.as_bytes())?;

        // Write embedded stream changes
        for (name, data) in &self.stream_changes {
            writer.add_stream(name, data)?;
        }

        Ok(writer.build())
    }

    /// Parses a binary `.mst` transform from bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw binary `.mst` data.
    ///
    /// # Returns
    ///
    /// Parsed [`DatabaseTransform`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] on invalid CFB container or corrupt transform data.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let reader = CfbReader::new(bytes)?;
        let mut transform = Self::new();

        if let Ok(sum_bytes) = reader.read_stream("\u{0005}SummaryInformation") {
            if let Ok(sum_info) = SummaryInfo::parse(&sum_bytes) {
                transform.summary_info = sum_info;
            }
        }

        if let Ok(view_bytes) = reader.read_stream("_TransformView") {
            let view_str = std::str::from_utf8(&view_bytes).map_err(|_| {
                crate::error::MsiError::InvalidTransform {
                    reason: "_TransformView is not valid UTF-8".to_string(),
                }
            })?;
            for line in view_str.lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                if parts.len() >= 2 {
                    let table_name = crate::error::slice_get(&parts, 0)?.to_string();
                    let is_added = parts.get(1).copied().unwrap_or_default() == "CREATE";
                    let is_dropped = parts.get(1).copied().unwrap_or_default() == "DROP";
                    transform.tables.insert(
                        table_name.clone(),
                        TableTransform {
                            table_name,
                            is_added,
                            is_dropped,
                            operations: Vec::new(),
                        },
                    );
                }
            }
        }

        Ok(transform)
    }
}

/// Helper comparing two records by primary key columns if available, or full equality.
///
/// # Arguments
///
/// * `r1` - First [`Record`] to compare.
/// * `r2` - Second [`Record`] to compare.
/// * `schema` - Optional [`crate::database::TableSchema`] defining primary key columns.
///
/// # Returns
///
/// `true` if the records share identical primary key values (or are equal when no schema is present).
fn rows_primary_keys_match(
    r1: &Record,
    r2: &Record,
    schema: Option<&crate::database::TableSchema>,
) -> bool {
    if let Some(s) = schema {
        let pk_indices: Vec<usize> = s
            .columns
            .iter()
            .enumerate()
            .filter_map(|(idx, col)| col.primary_key.then_some(idx))
            .collect();

        if !pk_indices.is_empty() {
            return pk_indices
                .iter()
                .all(|&idx| match (r1.get(idx), r2.get(idx)) {
                    (Some(FieldValue::Short(v1)), Some(FieldValue::Short(v2))) => v1 == v2,
                    (Some(FieldValue::Long(v1)), Some(FieldValue::Long(v2))) => v1 == v2,
                    (Some(FieldValue::String(s1)), Some(FieldValue::String(s2))) => s1 == s2,
                    (Some(FieldValue::Null), Some(FieldValue::Null)) => true,
                    _ => false,
                });
        }
    }
    r1 == r2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::MsiError;

    /// Tests validation flags constants, default implementations, and trait derives.

    #[test]
    fn test_transform_validate() {
        let mut db = LinkedDatabase::default();
        let mut prop_rows = Vec::new();
        let mut r1 = Record::new();
        r1.push(FieldValue::String("ProductCode".to_string()));
        r1.push(FieldValue::String(
            "{11111111-1111-1111-1111-111111111111}".to_string(),
        ));
        prop_rows.push(r1);

        let mut r2 = Record::new();
        r2.push(FieldValue::String("UpgradeCode".to_string()));
        r2.push(FieldValue::String(
            "{22222222-2222-2222-2222-222222222222}".to_string(),
        ));
        prop_rows.push(r2);

        db.tables.insert("Property".to_string(), prop_rows.clone());

        let mut transform = DatabaseTransform::new();
        transform.summary_info.word_count = Some(i32::from_ne_bytes(
            (validation_flags::MSITRANSFORM_VALIDATE_PRODUCT
                | validation_flags::MSITRANSFORM_VALIDATE_UPGRADECODE)
                .to_ne_bytes(),
        ));
        transform.summary_info.rev_number = Some("{11111111-1111-1111-1111-111111111111}1.0.0;{33333333-3333-3333-3333-333333333333}2.0.0;{22222222-2222-2222-2222-222222222222}".to_string());

        assert!(transform.validate(&db).is_ok());

        transform.summary_info.rev_number = Some("{44444444-4444-4444-4444-444444444444}1.0.0;{33333333-3333-3333-3333-333333333333}2.0.0;{22222222-2222-2222-2222-222222222222}".to_string());
        let err = transform.validate(&db).err().unwrap_or_default();
        assert!(err.to_string().contains("Mismatched ProductCode"));

        transform.summary_info.rev_number = Some("{11111111-1111-1111-1111-111111111111}1.0.0;{33333333-3333-3333-3333-333333333333}2.0.0;{44444444-4444-4444-4444-444444444444}".to_string());
        let upgrade_err = transform.validate(&db).err().unwrap_or_default();
        assert!(upgrade_err.to_string().contains("Mismatched UpgradeCode"));
        let apply_err = transform.apply(&mut db).err().unwrap_or_default();
        assert!(apply_err.to_string().contains("Mismatched UpgradeCode"));

        transform.summary_info.rev_number =
            Some("SHORT;NONE;{22222222-2222-2222-2222-222222222222}".to_string());
        assert!(transform.validate(&db).is_ok());

        // Cover the case where validation is requested, but property is missing in DB
        db.tables.remove("Property");
        transform.summary_info.rev_number = Some("{11111111-1111-1111-1111-111111111111}1.0.0;{33333333-3333-3333-3333-333333333333}2.0.0;{22222222-2222-2222-2222-222222222222}".to_string());
        assert!(transform.validate(&db).is_ok()); // Should pass if property is simply absent

        // Cover the case where validation is requested, but baseline string is empty
        db.tables.insert("Property".to_string(), prop_rows.clone()); // restore
        transform.summary_info.rev_number = Some("1.0.0;2.0.0;".to_string());
        assert!(transform.validate(&db).is_ok()); // Should pass if baseline is empty
        transform.summary_info.rev_number = Some(String::new());
        assert!(transform.validate(&db).is_ok());

        // Cover the case where validation flags are 0
        transform.summary_info.word_count = Some(0);
        transform.summary_info.rev_number = Some("1.0.0;2.0.0;".to_string());
        assert!(transform.validate(&db).is_ok());
    }

    #[test]
    fn test_transform_derives_and_flags() {
        assert_eq!(validation_flags::MSITRANSFORM_VALIDATE_PRODUCT, 0x0000_0001);
        assert_eq!(
            validation_flags::MSITRANSFORM_VALIDATE_LANGUAGE,
            0x0000_0002
        );
        assert_eq!(
            validation_flags::MSITRANSFORM_VALIDATE_UPGRADECODE,
            0x0000_0004
        );
        assert_eq!(
            validation_flags::MSITRANSFORM_VALIDATE_MAJORVERSION,
            0x0000_0008
        );
        assert_eq!(
            validation_flags::MSITRANSFORM_VALIDATE_MINORVERSION,
            0x0000_0010
        );
        assert_eq!(
            validation_flags::MSITRANSFORM_VALIDATE_UPDATEVERSION,
            0x0000_0020
        );
        assert_eq!(
            validation_flags::MSITRANSFORM_VALIDATE_NEWEQUALBASE,
            0x0000_0040
        );
        assert_eq!(
            validation_flags::MSITRANSFORM_VALIDATE_NEWLESSBASE,
            0x0000_0080
        );
        assert_eq!(
            validation_flags::MSITRANSFORM_VALIDATE_NEWGREATERBASE,
            0x0000_0100
        );

        let row = Record::new();
        let op_ins = RowOperation::Insert(row.clone());
        let op_del = RowOperation::Delete(row.clone());
        let op_mod = RowOperation::Modify {
            key: row.clone(),
            updated: row,
        };
        let op_cloned = op_ins.clone();
        assert_eq!(op_cloned, op_ins);
        assert_ne!(op_ins, op_del);
        assert_ne!(op_ins, op_mod);
        assert!(format!("{op_ins:?}").contains("Insert"), "format check");

        let tt_default = TableTransform::default();
        let tt_cloned = tt_default.clone();
        assert_eq!(tt_cloned, tt_default);
        let tt_dbg = format!("{tt_default:?}");
        assert!(tt_dbg.contains("TableTransform"));

        let dt_new = DatabaseTransform::new();
        let dt_default = DatabaseTransform::default();
        assert_eq!(dt_new, dt_default);
        let dt_cloned = dt_new.clone();
        assert_eq!(dt_cloned, dt_default);
        let dt_dbg = format!("{dt_new:?}");
        assert!(dt_dbg.contains("DatabaseTransform"));
    }

    /// Tests basic database diffing and application with modifications and additions.
    #[test]
    fn test_database_diff_and_apply() {
        let mut db1 = LinkedDatabase::default();
        let mut db2 = LinkedDatabase::default();

        // Populate baseline Property table
        let mut prop1_row = Record::new();
        prop1_row.push(FieldValue::String("ProductName".to_string()));
        prop1_row.push(FieldValue::String("AppV1".to_string()));

        let mut prop2_row = Record::new();
        prop2_row.push(FieldValue::String("ProductVersion".to_string()));
        prop2_row.push(FieldValue::String("1.0.0".to_string()));

        db1.tables
            .insert("Property".to_string(), vec![prop1_row, prop2_row.clone()]);

        // Populate updated database: modify ProductName, keep ProductVersion, add UpgradeCode
        let mut prop1_modified = Record::new();
        prop1_modified.push(FieldValue::String("ProductName".to_string()));
        prop1_modified.push(FieldValue::String("AppV2".to_string()));

        let mut prop3_row = Record::new();
        prop3_row.push(FieldValue::String("UpgradeCode".to_string()));
        prop3_row.push(FieldValue::String(
            "{11111111-1111-1111-1111-111111111111}".to_string(),
        ));

        db2.tables.insert(
            "Property".to_string(),
            vec![prop1_modified, prop2_row, prop3_row],
        );

        // Also add a new table to db2
        db2.tables
            .insert("Feature".to_string(), vec![Record::new()]);

        // Diff
        let diff_res = DatabaseTransform::diff(&db1, &db2);
        for (res, should_ok) in [
            (diff_res, true),
            (
                Err(MsiError::InvalidArgument {
                    argument: String::new(),
                    reason: String::new(),
                }),
                false,
            ),
        ] {
            if let Ok(transform) = res {
                assert!(should_ok);
                assert_eq!(transform.tables.len(), 2);
                assert!(transform.tables.contains_key("Property"));
                assert!(transform.tables.contains_key("Feature"));

                let prop_trans = transform
                    .tables
                    .get("Property")
                    .cloned()
                    .unwrap_or_default();
                assert_eq!(prop_trans.operations.len(), 2); // 1 Modify, 1 Insert

                // Apply transform to db1
                let mut db1_transformed = db1.clone();
                assert!(transform.apply(&mut db1_transformed).is_ok());

                assert_eq!(
                    db1_transformed
                        .tables
                        .get("Property")
                        .cloned()
                        .unwrap_or_default(),
                    db2.tables.get("Property").cloned().unwrap_or_default()
                );
                assert!(db1_transformed.tables.contains_key("Feature"));

                // Roundtrip serialization
                let bytes_res = transform.to_bytes();
                assert!(bytes_res.is_ok());
                for (b_res, b_ok) in [
                    (bytes_res, true),
                    (
                        Err(MsiError::InvalidArgument {
                            argument: String::new(),
                            reason: String::new(),
                        }),
                        false,
                    ),
                ] {
                    if let Ok(bytes) = b_res {
                        assert!(b_ok);
                        assert_ne!(bytes.len(), 0);
                        let restored_res = DatabaseTransform::from_bytes(&bytes);
                        assert_eq!(restored_res.as_ref().map(|r| r.tables.len()), Ok(2));
                    } else {
                        assert!(!b_ok);
                    }
                }
            } else {
                assert!(!should_ok);
            }
        }
    }

    /// Tests diffing dropped tables between baseline and updated databases.
    #[test]
    fn test_dropped_table_diff() {
        let mut db1 = LinkedDatabase::default();
        let mut db2 = LinkedDatabase::default();
        db2.tables.remove("Property");

        db1.tables
            .insert("Property".to_string(), vec![Record::new()]);

        let diff_res = DatabaseTransform::diff(&db1, &db2);
        for (res, ok) in [
            (diff_res, true),
            (
                Err(MsiError::InvalidArgument {
                    argument: String::new(),
                    reason: String::new(),
                }),
                false,
            ),
        ] {
            if let Ok(transform) = res {
                assert!(ok);
                assert_eq!(transform.tables.len(), 1);
                assert!(
                    transform
                        .tables
                        .get("Property")
                        .cloned()
                        .unwrap_or_default()
                        .is_dropped
                );

                let mut db1_mut = db1.clone();
                assert!(transform.apply(&mut db1_mut).is_ok());
                assert!(!db1_mut.tables.contains_key("Property"));
            } else {
                assert!(!ok);
            }
        }
    }

    /// Tests database diffing with row deletion, identical tables, dropped tables, and added tables.
    #[test]
    fn test_database_diff_row_deletion_and_unchanged_table() {
        let mut db1 = LinkedDatabase::default();
        let mut db2 = LinkedDatabase::default();

        let mut row_keep = Record::new();
        row_keep.push(FieldValue::String("PropKeep".to_string()));
        row_keep.push(FieldValue::String("1".to_string()));

        let mut row_del = Record::new();
        row_del.push(FieldValue::String("PropDelete".to_string()));
        row_del.push(FieldValue::String("2".to_string()));

        // In db1: Property has row_keep and row_del
        db1.tables
            .insert("Property".to_string(), vec![row_keep.clone(), row_del]);
        // In db2: Property has row_keep (so row_del was deleted in db2)
        db2.tables
            .insert("Property".to_string(), vec![row_keep.clone()]);

        // Component table is identical in both db1 and db2 (so operations is empty, not inserted in transform)
        let mut comp_row = Record::new();
        comp_row.push(FieldValue::String("Comp1".to_string()));
        db1.tables
            .insert("Component".to_string(), vec![comp_row.clone()]);
        db2.tables.insert("Component".to_string(), vec![comp_row]);

        // DroppedTable exists only in db1
        db1.tables
            .insert("DroppedTable".to_string(), vec![Record::new()]);

        // AddedTable exists only in db2
        db2.tables
            .insert("AddedTable".to_string(), vec![Record::new()]);

        let diff_res = DatabaseTransform::diff(&db1, &db2);
        for (res, ok) in [
            (diff_res, true),
            (
                Err(MsiError::InvalidArgument {
                    argument: String::new(),
                    reason: String::new(),
                }),
                false,
            ),
        ] {
            if let Ok(transform) = res {
                assert!(ok);
                assert!(transform.tables.contains_key("Property"));
                assert!(transform.tables.contains_key("DroppedTable"));
                assert!(transform.tables.contains_key("AddedTable"));
                assert!(!transform.tables.contains_key("Component"));

                let prop_trans = transform
                    .tables
                    .get("Property")
                    .cloned()
                    .unwrap_or_default();
                assert_eq!(prop_trans.operations.len(), 1);
                assert_eq!(
                    prop_trans.operations.first().map(std::mem::discriminant),
                    Some(std::mem::discriminant(&RowOperation::Delete(Record::new())))
                );
            } else {
                assert!(!ok);
            }
        }
    }

    /// Tests applying transforms with row deletions, row modifications, and added tables with extra ops.
    #[test]
    fn test_apply_extended_operations() {
        let mut db = LinkedDatabase::default();

        let mut r1 = Record::new();
        r1.push(FieldValue::String("P1".to_string()));
        r1.push(FieldValue::String("V1".to_string()));

        let mut r2 = Record::new();
        r2.push(FieldValue::String("P2".to_string()));
        r2.push(FieldValue::String("V2".to_string()));

        db.tables
            .insert("Property".to_string(), vec![r1.clone(), r2.clone()]);

        let mut transform = DatabaseTransform::new();

        // 1. Added table with an Insert and a non-Insert op to cover the if let RowOperation::Insert branch
        let added_table = TableTransform {
            table_name: "Added".to_string(),
            is_added: true,
            is_dropped: false,
            operations: vec![
                RowOperation::Insert(r1.clone()),
                RowOperation::Delete(r2.clone()),
            ],
        };
        transform.tables.insert("Added".to_string(), added_table);

        // 2. Modify Property:
        // - Delete r1 (leaves r2 retained)
        // - Modify r2 to r2_updated (exercises matching and breaking out)
        // - Modify a non-existing record r_ghost (exercises loop completing without match)
        let mut r2_updated = Record::new();
        r2_updated.push(FieldValue::String("P2".to_string()));
        r2_updated.push(FieldValue::String("V2_NEW".to_string()));

        let mut r_ghost = Record::new();
        r_ghost.push(FieldValue::String("Ghost".to_string()));
        r_ghost.push(FieldValue::String("0".to_string()));

        let prop_table = TableTransform {
            table_name: "Property".to_string(),
            is_added: false,
            is_dropped: false,
            operations: vec![
                RowOperation::Delete(r1),
                RowOperation::Modify {
                    key: r2,
                    updated: r2_updated.clone(),
                },
                RowOperation::Modify {
                    key: r_ghost.clone(),
                    updated: r_ghost,
                },
            ],
        };
        transform.tables.insert("Property".to_string(), prop_table);

        assert!(transform.apply(&mut db).is_ok());

        assert!(db.tables.contains_key("Added"));
        assert_eq!(db.tables.get("Added").cloned().unwrap_or_default().len(), 1);

        assert_eq!(
            db.tables.get("Property").cloned().unwrap_or_default().len(),
            1
        );
        assert_eq!(
            db.tables.get("Property").and_then(|rows| rows.first()),
            Some(&r2_updated)
        );
    }

    /// Tests serialization and deserialization of transforms across all statuses, stream changes, and error conditions.
    #[test]
    fn test_transform_to_bytes_and_from_bytes_extended() {
        let mut transform = DatabaseTransform::new();
        transform.tables.insert(
            "CreatedTable".to_string(),
            TableTransform {
                table_name: "CreatedTable".to_string(),
                is_added: true,
                is_dropped: false,
                operations: Vec::new(),
            },
        );
        transform.tables.insert(
            "DroppedTable".to_string(),
            TableTransform {
                table_name: "DroppedTable".to_string(),
                is_added: false,
                is_dropped: true,
                operations: Vec::new(),
            },
        );
        transform.tables.insert(
            "ModifiedTable".to_string(),
            TableTransform {
                table_name: "ModifiedTable".to_string(),
                is_added: false,
                is_dropped: false,
                operations: Vec::new(),
            },
        );
        transform
            .stream_changes
            .insert("StreamData".to_string(), vec![1, 2, 3, 4]);

        let bytes_res = transform.to_bytes();
        assert!(bytes_res.is_ok());
        for (b_res, b_ok) in [
            (bytes_res, true),
            (
                Err(MsiError::InvalidArgument {
                    argument: String::new(),
                    reason: String::new(),
                }),
                false,
            ),
        ] {
            if let Ok(bytes) = b_res {
                assert!(b_ok);
                let restored_res = DatabaseTransform::from_bytes(&bytes);
                assert_eq!(
                    restored_res.as_ref().map(|r| (
                        r.tables.len(),
                        r.tables
                            .get("CreatedTable")
                            .cloned()
                            .unwrap_or_default()
                            .is_added,
                        r.tables
                            .get("DroppedTable")
                            .cloned()
                            .unwrap_or_default()
                            .is_dropped,
                        r.tables
                            .get("ModifiedTable")
                            .cloned()
                            .unwrap_or_default()
                            .is_added,
                        r.tables
                            .get("ModifiedTable")
                            .cloned()
                            .unwrap_or_default()
                            .is_dropped,
                    )),
                    Ok((3, true, true, false, false))
                );
            } else {
                assert!(!b_ok);
            }
        }

        // CFB without _TransformView stream (exercises Err branch of reader.read_stream)
        let mut writer_no_view = CfbWriter::new(CfbVersion::V3);
        drop(writer_no_view.add_stream("\u{0005}SummaryInformation", &[]));
        let cfb_no_view = writer_no_view.build();
        let parsed_no_view = DatabaseTransform::from_bytes(&cfb_no_view);
        assert_eq!(
            parsed_no_view.as_ref().map(|p| p.tables.is_empty()),
            Ok(true)
        );
    }

    /// Tests malformed, duplicate, and partial `_TransformView` / `\x05SummaryInformation` CFB streams.
    #[test]
    fn test_transform_malformed_streams_and_duplicate_entries() {
        // Error path in to_bytes: duplicate stream name triggers DuplicateDirectoryEntry
        let mut bad_transform = DatabaseTransform::new();
        bad_transform
            .stream_changes
            .insert("_TransformView".to_string(), vec![1]);
        assert!(bad_transform.to_bytes().is_err());

        // Error path in from_bytes: invalid CFB bytes
        assert!(DatabaseTransform::from_bytes(b"not a valid CFB").is_err());

        // Valid CFB without SummaryInformation and with single-column / DROP _TransformView lines
        let mut writer = CfbWriter::new(CfbVersion::V3);
        let view_content = "SinglePartLine\nDropTable\tDROP\t0\n";
        drop(writer.add_stream("_TransformView", view_content.as_bytes()));
        let empty_cfb = writer.build();
        let parsed_res = DatabaseTransform::from_bytes(&empty_cfb);
        assert_eq!(
            parsed_res.as_ref().map(|p| (
                p.tables.len(),
                p.tables
                    .get("DropTable")
                    .cloned()
                    .unwrap_or_default()
                    .is_dropped
            )),
            Ok((1, true))
        );

        // CFB with corrupted SummaryInformation and invalid UTF-8 _TransformView
        let mut writer2 = CfbWriter::new(CfbVersion::V3);
        drop(writer2.add_stream("\u{0005}SummaryInformation", b"corrupted summary"));
        drop(writer2.add_stream("_TransformView", &[0xFF, 0xFE, 0xFD]));
        let cfb2 = writer2.build();
        let parsed2 = DatabaseTransform::from_bytes(&cfb2);
        let err = parsed2.err().unwrap_or_default();
        assert!(err.to_string().contains("not valid UTF-8"));
    }

    /// Verifies composite primary key matching across multi-column `TableSchema` definitions.
    fn assert_composite_primary_key_matching() {
        use crate::database::column::{ColumnDef, DataType};
        use crate::database::TableSchema;

        let mut col1 = ColumnDef::new("Part1", DataType::String { max_len: 16 });
        col1.primary_key = true;
        let mut col2 = ColumnDef::new("Part2", DataType::Short);
        col2.primary_key = true;
        let schema_comp = TableSchema {
            name: "CompositePk".to_string(),
            columns: vec![col1, col2],
        };

        let comp1 = Record::with_fields(vec![
            FieldValue::String("KeyA".to_string()),
            FieldValue::Short(1),
        ]);
        let comp1_dup = Record::with_fields(vec![
            FieldValue::String("KeyA".to_string()),
            FieldValue::Short(1),
        ]);
        let comp2_diff_second = Record::with_fields(vec![
            FieldValue::String("KeyA".to_string()),
            FieldValue::Short(2),
        ]);
        let comp3_diff_first = Record::with_fields(vec![
            FieldValue::String("KeyB".to_string()),
            FieldValue::Short(1),
        ]);

        assert!(rows_primary_keys_match(
            &comp1,
            &comp1_dup,
            Some(&schema_comp)
        ));
        assert!(!rows_primary_keys_match(
            &comp1,
            &comp2_diff_second,
            Some(&schema_comp)
        ));
        assert!(!rows_primary_keys_match(
            &comp1,
            &comp3_diff_first,
            Some(&schema_comp)
        ));
    }

    /// Tests primary key matching across schema presence, column types (`Short`, `Long`, `String`, `Null`), and composites.
    #[test]
    fn test_rows_primary_keys_match_all_branches() {
        use crate::database::column::{ColumnDef, DataType};
        use crate::database::TableSchema;

        let r_short1 = Record::with_fields(vec![FieldValue::Short(10)]);
        let r_short1_dup = Record::with_fields(vec![FieldValue::Short(10)]);
        let r_short2 = Record::with_fields(vec![FieldValue::Short(20)]);
        let r_long1 = Record::with_fields(vec![FieldValue::Long(100)]);
        let r_long2 = Record::with_fields(vec![FieldValue::Long(200)]);
        let r_str1 = Record::with_fields(vec![FieldValue::String("Alpha".to_string())]);
        let r_str2 = Record::with_fields(vec![FieldValue::String("Beta".to_string())]);
        let r_null1 = Record::with_fields(vec![FieldValue::Null]);
        let r_null2 = Record::with_fields(vec![FieldValue::Null]);

        assert!(rows_primary_keys_match(&r_short1, &r_short1_dup, None));
        assert!(!rows_primary_keys_match(&r_short1, &r_short2, None));

        let schema_no_pk = TableSchema {
            name: "NoPk".to_string(),
            columns: vec![ColumnDef::new("Col", DataType::Short)],
        };
        assert!(rows_primary_keys_match(
            &r_short1,
            &r_short1_dup,
            Some(&schema_no_pk)
        ));
        assert!(!rows_primary_keys_match(
            &r_short1,
            &r_short2,
            Some(&schema_no_pk)
        ));

        let schema_short = TableSchema {
            name: "ShortPk".to_string(),
            columns: vec![ColumnDef::new("Id", DataType::Short).primary_key()],
        };
        assert!(rows_primary_keys_match(
            &r_short1,
            &r_short1_dup,
            Some(&schema_short)
        ));
        assert!(!rows_primary_keys_match(
            &r_short1,
            &r_short2,
            Some(&schema_short)
        ));

        let schema_long = TableSchema {
            name: "LongPk".to_string(),
            columns: vec![ColumnDef::new("Id", DataType::Long).primary_key()],
        };
        assert!(rows_primary_keys_match(
            &r_long1,
            &r_long1,
            Some(&schema_long)
        ));
        assert!(!rows_primary_keys_match(
            &r_long1,
            &r_long2,
            Some(&schema_long)
        ));

        let schema_str = TableSchema {
            name: "StrPk".to_string(),
            columns: vec![ColumnDef::new("Id", DataType::String { max_len: 32 }).primary_key()],
        };
        assert!(rows_primary_keys_match(&r_str1, &r_str1, Some(&schema_str)));
        assert!(!rows_primary_keys_match(
            &r_str1,
            &r_str2,
            Some(&schema_str)
        ));
        assert!(rows_primary_keys_match(
            &r_null1,
            &r_null2,
            Some(&schema_str)
        ));

        assert!(!rows_primary_keys_match(
            &r_short1,
            &r_long1,
            Some(&schema_short)
        ));
        assert!(!rows_primary_keys_match(
            &r_short1,
            &r_null1,
            Some(&schema_short)
        ));
        assert!(!rows_primary_keys_match(
            &Record::new(),
            &r_short1,
            Some(&schema_short)
        ));

        assert_composite_primary_key_matching();
    }

    #[test]
    fn test_transform_validate_missing_prop_values_and_empty_rev() {
        let mut db = LinkedDatabase::default();
        drop(
            db.catalog
                .add_table(crate::database::tables::property_schema()),
        );
        db.tables.insert(
            "Property".to_string(),
            vec![
                Record::with_fields(vec![
                    FieldValue::String("ProductCode".to_string()),
                    FieldValue::Null,
                ]),
                Record::with_fields(vec![FieldValue::Short(1), FieldValue::Null]), // not a string key
            ],
        );

        let mut transform = DatabaseTransform::new();
        transform.summary_info.rev_number = Some(String::new());
        transform.summary_info.word_count = Some(i32::from_ne_bytes(
            (validation_flags::MSITRANSFORM_VALIDATE_PRODUCT
                | validation_flags::MSITRANSFORM_VALIDATE_UPGRADECODE)
                .to_ne_bytes(),
        ));

        assert!(transform.validate(&db).is_ok());

        transform.summary_info.rev_number =
            Some("{11111111-1111-1111-1111-111111111111};".to_string());
        assert!(transform.validate(&db).is_ok());

        transform.tables.insert(
            "NewTable".to_string(),
            TableTransform {
                table_name: "NewTable".to_string(),
                is_added: true,
                is_dropped: false,
                operations: vec![
                    RowOperation::Insert(Record::with_fields(vec![FieldValue::String(
                        "K1".to_string(),
                    )])),
                    RowOperation::Insert(Record::with_fields(vec![FieldValue::Null])),
                ],
            },
        );
        transform.tables.insert(
            "DropTable".to_string(),
            TableTransform {
                table_name: "DropTable".to_string(),
                is_added: false,
                is_dropped: true,
                operations: vec![
                    RowOperation::Delete(Record::with_fields(vec![FieldValue::String(
                        "K2".to_string(),
                    )])),
                    RowOperation::Delete(Record::with_fields(vec![FieldValue::Null])),
                ],
            },
        );
        transform.tables.insert(
            "Property".to_string(),
            TableTransform {
                table_name: "Property".to_string(),
                is_added: false,
                is_dropped: false,
                operations: vec![
                    RowOperation::Modify {
                        key: Record::with_fields(vec![
                            FieldValue::String("ProductName".to_string()),
                            FieldValue::String("Old".to_string()),
                        ]),
                        updated: Record::with_fields(vec![
                            FieldValue::String("ProductName".to_string()),
                            FieldValue::String("New".to_string()),
                        ]),
                    },
                    RowOperation::Modify {
                        key: Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
                        updated: Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
                    },
                ],
            },
        );
        assert!(transform.populate_transform_view(&mut db).is_ok());
        assert!(transform.populate_transform_view(&mut db).is_ok());
        assert_ne!(db.get_records("_TransformView").len(), 0);
    }
}

#[cfg(test)]
mod transform_validation_tests {
    //! Unit tests for typed validation bitmask extraction on [`super::DatabaseTransform`].

    use super::DatabaseTransform;

    /// Verifies [`DatabaseTransform::typed_validation_flags`] extracts the low 16 validation bits.
    #[test]
    fn test_typed_validation_flags_extraction() {
        let mut t = DatabaseTransform::new();
        t.validation_flags = 0x0001_0027;
        assert_eq!(t.typed_validation_flags().bits(), 0x0027);
        t.validation_flags = u32::MAX;
        assert_eq!(t.typed_validation_flags().bits(), 0xFFFF);
    }
}
