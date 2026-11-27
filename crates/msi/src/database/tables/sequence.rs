//! Sequence tables for Windows Installer action scheduling.
//!
//! Implements schemas and strongly-typed rows for:
//! - `InstallExecuteSequence`
//! - `InstallUISequence`
//! - `AdminExecuteSequence`
//! - `AdminUISequence`
//! - `AdvtExecuteSequence`

use crate::database::catalogs::TableSchema;
use crate::database::column::{ColumnDef, DataType};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};

/// Generic row representing an entry in any standard action sequence table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceRow {
    /// Action name identifier (primary key, max 72 chars).
    pub action: String,
    /// Conditional execution expression (nullable, unbounded formatted string).
    pub condition: Option<String>,
    /// Execution order sequence number (nullable).
    pub sequence: Option<i16>,
}

impl SequenceRow {
    /// Creates a new [`SequenceRow`].
    ///
    /// # Arguments
    ///
    /// * `action` - Action name.
    /// * `condition` - Optional condition expression.
    /// * `sequence` - Optional execution sequence order.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if action name is empty or exceeds 72 characters.
    ///
    /// # Returns
    ///
    /// Validated [`SequenceRow`] entry.
    pub fn new(
        action: impl Into<String>,
        condition: Option<String>,
        sequence: Option<i16>,
    ) -> Result<Self> {
        let a = action.into();
        if a.is_empty() || a.len() > 72 {
            return Err(MsiError::Validation {
                element: "SequenceRow.Action".to_string(),
                reason: format!(
                    "Action name must be between 1 and 72 characters, got {}",
                    a.len()
                ),
            });
        }
        Ok(Self {
            action: a,
            condition,
            sequence,
        })
    }

    /// Converts this sequence entry into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.action.clone()),
            self.condition
                .as_ref()
                .map_or(FieldValue::Null, |c| FieldValue::String(c.clone())),
            self.sequence.map_or(FieldValue::Null, FieldValue::Short),
        ])
    }

    /// Parses a [`SequenceRow`] from a generic [`Record`].
    ///
    /// # Arguments
    ///
    /// * `rec` - Generic record.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] or [`MsiError::RecordLengthMismatch`] on invalid record.
    ///
    /// # Returns
    ///
    /// Parsed [`SequenceRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 3 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 3,
                actual: rec.len(),
            });
        }

        let action = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "Sequence.Action".to_string(),
                    reason: "missing Action primary key".to_string(),
                });
            }
        };

        let condition = match rec.get(1) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let sequence = match rec.get(2) {
            Some(FieldValue::Short(s)) => Some(*s),
            _ => None,
        };

        Self::new(action, condition, sequence)
    }
}

/// Helper to generate a [`TableSchema`] for standard action sequence tables.
///
/// # Arguments
///
/// * `name` - Standard sequence table name (e.g. `InstallExecuteSequence`).
///
/// # Returns
///
/// Official MSI [`TableSchema`] with `Action`, `Condition`, and `Sequence` columns.
fn create_sequence_schema(name: &'static str) -> TableSchema {
    TableSchema::new(name)
        .with_column(ColumnDef::new("Action", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Condition", DataType::String { max_len: 0 }).nullable())
        .with_column(ColumnDef::new("Sequence", DataType::Short).nullable())
}

/// Creates the official MSI SDK schema for `InstallExecuteSequence`.
///
/// # Returns
///
/// [`TableSchema`] for `InstallExecuteSequence`.
#[must_use]
pub fn install_execute_sequence_schema() -> TableSchema {
    create_sequence_schema("InstallExecuteSequence")
}

/// Creates the official MSI SDK schema for `InstallUISequence`.
///
/// # Returns
///
/// [`TableSchema`] for `InstallUISequence`.
#[must_use]
pub fn install_ui_sequence_schema() -> TableSchema {
    create_sequence_schema("InstallUISequence")
}

/// Creates the official MSI SDK schema for `AdminExecuteSequence`.
///
/// # Returns
///
/// [`TableSchema`] for `AdminExecuteSequence`.
#[must_use]
pub fn admin_execute_sequence_schema() -> TableSchema {
    create_sequence_schema("AdminExecuteSequence")
}

/// Creates the official MSI SDK schema for `AdminUISequence`.
///
/// # Returns
///
/// [`TableSchema`] for `AdminUISequence`.
#[must_use]
pub fn admin_ui_sequence_schema() -> TableSchema {
    create_sequence_schema("AdminUISequence")
}

/// Creates the official MSI SDK schema for `AdvtExecuteSequence`.
///
/// # Returns
///
/// [`TableSchema`] for `AdvtExecuteSequence`.
#[must_use]
pub fn advt_execute_sequence_schema() -> TableSchema {
    create_sequence_schema("AdvtExecuteSequence")
}

/// Strongly-typed row representing an entry in the `CustomAction` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomActionRow {
    /// Custom action identifier (`Action`, primary key, max 72 characters).
    pub action: String,
    /// Base 16-bit custom action type bitmask (`Type`).
    pub action_type: i16,
    /// Optional binary/file/directory/property source identifier (`Source`, max 72 characters).
    pub source: Option<String>,
    /// Optional entry-point, command line, script body, or formatted value (`Target`).
    pub target: Option<String>,
    /// Optional extended type flags (`ExtendedType`, e.g., `msidbCustomActionTypePatchUninstall`).
    pub extended_type: Option<i32>,
}

impl CustomActionRow {
    /// Creates a new [`CustomActionRow`].
    ///
    /// # Arguments
    ///
    /// * `action` - Custom action primary key (`1..=72` characters).
    /// * `action_type` - 16-bit custom action type flags.
    /// * `source` - Optional `Source` column identifier.
    /// * `target` - Optional `Target` column payload.
    ///
    /// # Returns
    ///
    /// Validated [`CustomActionRow`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `action` is empty or exceeds 72 characters, or if
    /// `source` exceeds 72 characters.
    pub fn new(
        action: impl Into<String>,
        action_type: i16,
        source: Option<String>,
        target: Option<String>,
    ) -> Result<Self> {
        Self::new_inner(action.into(), action_type, source, target)
    }

    /// Non-generic constructor validating [`CustomActionRow`] schema constraints.
    fn new_inner(
        action_str: String,
        action_type: i16,
        source: Option<String>,
        target: Option<String>,
    ) -> Result<Self> {
        if action_str.is_empty() || action_str.len() > 72 {
            return Err(MsiError::Validation {
                element: "CustomAction.Action".to_string(),
                reason: format!(
                    "Action identifier must be 1..=72 characters, got {}",
                    action_str.len()
                ),
            });
        }
        if let Some(ref src) = source {
            if src.len() > 72 {
                return Err(MsiError::Validation {
                    element: "CustomAction.Source".to_string(),
                    reason: format!(
                        "Source identifier must not exceed 72 characters, got {}",
                        src.len()
                    ),
                });
            }
        }
        Ok(Self {
            action: action_str,
            action_type,
            source,
            target,
            extended_type: None,
        })
    }

    /// Sets the optional `ExtendedType` bitmask on this [`CustomActionRow`].
    ///
    /// # Arguments
    ///
    /// * `extended_type` - Extended 32-bit custom action flags.
    ///
    /// # Returns
    ///
    /// Updated [`CustomActionRow`].
    #[must_use]
    pub const fn with_extended_type(mut self, extended_type: i32) -> Self {
        self.extended_type = Some(extended_type);
        self
    }

    /// Converts this [`CustomActionRow`] into a generic 5-column [`Record`].
    ///
    /// # Returns
    ///
    /// [`Record`] conforming to [`custom_action_schema`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.action.clone()),
            FieldValue::Short(self.action_type),
            self.source
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
            self.target
                .as_ref()
                .map_or(FieldValue::Null, |t| FieldValue::String(t.clone())),
            self.extended_type
                .map_or(FieldValue::Null, FieldValue::Long),
        ])
    }

    /// Parses a [`CustomActionRow`] from a generic [`Record`] (4- or 5-column `CustomAction` layout).
    ///
    /// # Arguments
    ///
    /// * `rec` - Source [`Record`] from the `CustomAction` table.
    ///
    /// # Returns
    ///
    /// Parsed [`CustomActionRow`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RecordLengthMismatch`] if `rec.len() < 4` or [`MsiError::Validation`]
    /// if `Action` or `Type` is missing or invalid.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 4 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 4,
                actual: rec.len(),
            });
        }
        let action = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "CustomAction.Action".to_string(),
                    reason: "missing Action primary key".to_string(),
                });
            }
        };
        let action_type = match rec.get(1) {
            Some(FieldValue::Short(t)) => *t,
            Some(FieldValue::Long(t)) => i16::try_from(*t).unwrap_or(0),
            _ => {
                return Err(MsiError::Validation {
                    element: "CustomAction.Type".to_string(),
                    reason: "missing numeric Type column".to_string(),
                });
            }
        };
        let source = match rec.get(2) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let target = match rec.get(3) {
            Some(FieldValue::String(t)) if !t.is_empty() => Some(t.clone()),
            _ => None,
        };
        let extended_type = match rec.get(4) {
            Some(FieldValue::Long(ext)) => Some(*ext),
            Some(FieldValue::Short(ext)) => Some(i32::from(*ext)),
            _ => None,
        };
        let mut row = Self::new(action, action_type, source, target)?;
        row.extended_type = extended_type;
        Ok(row)
    }
}

/// Creates the official MSI SDK schema for `CustomAction`.
///
/// # Returns
///
/// [`TableSchema`] for `CustomAction`.
#[must_use]
pub fn custom_action_schema() -> TableSchema {
    TableSchema::new("CustomAction")
        .with_column(ColumnDef::new("Action", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Type", DataType::Short))
        .with_column(ColumnDef::new("Source", DataType::String { max_len: 72 }).nullable())
        .with_column(ColumnDef::new("Target", DataType::String { max_len: 0 }).nullable())
        .with_column(ColumnDef::new("ExtendedType", DataType::Long).nullable())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper to construct [`SequenceRow`] for testing.
    ///
    /// # Arguments
    ///
    /// * `action` - Action identifier.
    /// * `condition` - Optional condition.
    /// * `sequence` - Optional sequence number.
    ///
    /// # Returns
    ///
    /// Vector containing [`SequenceRow`] on success, or empty vector on failure.
    fn make_sequence_rows(
        action: &str,
        condition: Option<String>,
        sequence: Option<i16>,
    ) -> Vec<SequenceRow> {
        let Ok(row) = SequenceRow::new(action, condition, sequence) else {
            return Vec::new();
        };
        vec![row]
    }

    /// Tests serialization and deserialization roundtrip for sequence rows.
    #[test]
    fn test_sequence_row_roundtrip() {
        assert_eq!(make_sequence_rows("", None, None).len(), 0);

        for r in make_sequence_rows("CostInitialize", None, Some(800)) {
            let rec = r.to_record();
            assert_eq!(rec.len(), 3);
            let parsed = SequenceRow::from_record(&rec);
            assert_eq!(parsed, Ok(r));
        }

        for cond_r in make_sequence_rows(
            "InstallFiles",
            Some("NOT Installed".to_string()),
            Some(4000),
        ) {
            let cond_rec = cond_r.to_record();
            let cond_parsed = SequenceRow::from_record(&cond_rec);
            assert_eq!(cond_parsed, Ok(cond_r));
        }

        // Test with None sequence
        for no_seq_r in make_sequence_rows("CostFinalize", None, None) {
            let no_seq_rec = no_seq_r.to_record();
            assert_eq!(SequenceRow::from_record(&no_seq_rec), Ok(no_seq_r));
        }

        // Test with &String action and None condition
        let action_string = "CustomAction".to_string();
        assert!(SequenceRow::new(&action_string, None, None).is_ok());

        // Test with empty condition string in Record (falls through guard to None)
        let empty_cond_rec = Record::with_fields(vec![
            FieldValue::String("CostFinalize".to_string()),
            FieldValue::String(String::new()),
            FieldValue::Short(1000),
        ]);
        assert_eq!(
            SequenceRow::from_record(&empty_cond_rec),
            Ok(SequenceRow {
                action: "CostFinalize".to_string(),
                condition: None,
                sequence: Some(1000),
            })
        );
    }

    /// Tests sequence row validation error handling and long condition support.
    #[test]
    fn test_sequence_validation_errors() {
        // &str parameter
        assert!(SequenceRow::new("", None, None).is_err());
        let long_str = "a".repeat(73);
        assert!(SequenceRow::new(long_str.as_str(), None, None).is_err());
        assert!(SequenceRow::new("Action", Some("c".to_string()), None).is_ok());
        assert!(SequenceRow::new("Action", None, None).is_ok());

        // String parameter
        assert!(SequenceRow::new(String::new(), None, None).is_err());
        assert!(SequenceRow::new("a".repeat(73), None, None).is_err());
        assert!(SequenceRow::new("Action".to_string(), Some("c".to_string()), None).is_ok());
        assert!(SequenceRow::new("Action".to_string(), None, None).is_ok());

        // Long conditions (400+, 1000+, 4000+ chars) must succeed without error
        let cond_431 = "NOT Installed AND NOT (AGREE_ALL_LICENSES=\"1\") AND NOT (LICENSE_ACCEPTED=\"1\" AND NOT (LICENSE_ACCEPTED_mysql=\"1\") AND NOT (LICENSE_ACCEPTED_redis=\"1\") AND NOT (LICENSE_ACCEPTED_mongodb=\"1\") AND NOT (LICENSE_ACCEPTED_python=\"1\") AND NOT (LICENSE_ACCEPTED_nodejs=\"1\") AND NOT (LICENSE_ACCEPTED_meilisearch=\"1\") AND NOT (LICENSE_ACCEPTED_gunicorn=\"1\") AND NOT (LICENSE_ACCEPTED_hmailserver=\"1\") AND NOT (LICENSE_ACCEPTED_nodeenv=\"1\"))".to_string();
        for row_431 in make_sequence_rows("CA_AbortNoLicense", Some(cond_431.clone()), Some(1001)) {
            assert_eq!(row_431.condition.as_deref(), Some(cond_431.as_str()));
            let schema = install_execute_sequence_schema();
            assert!(row_431
                .to_record()
                .validate("InstallExecuteSequence", schema.columns())
                .is_ok());
        }

        let cond_1000 = "A".repeat(1000);
        for row_1000 in make_sequence_rows("Action1000", Some(cond_1000.clone()), Some(1002)) {
            assert_eq!(row_1000.condition.as_deref(), Some(cond_1000.as_str()));
            let schema = install_execute_sequence_schema();
            assert!(row_1000
                .to_record()
                .validate("InstallExecuteSequence", schema.columns())
                .is_ok());
        }

        let cond_4000 = "B".repeat(4000);
        for row_4000 in make_sequence_rows("Action4000", Some(cond_4000.clone()), Some(1003)) {
            assert_eq!(row_4000.condition.as_deref(), Some(cond_4000.as_str()));
            let schema = install_execute_sequence_schema();
            assert!(row_4000
                .to_record()
                .validate("InstallExecuteSequence", schema.columns())
                .is_ok());
        }

        // Validate CustomAction with long Target (> 700 chars)
        let ca_schema = custom_action_schema();
        let long_target = "cmd.exe /c \"[INSTALLFOLDER]libscript\\libscript.cmd\" install stacks/cms/openedx --admin-user=\"[PROP_OPENEDX_ADMIN_USERNAME]\" --admin-password=\"[PROP_OPENEDX_ADMIN_PASSWORD]\" --admin-email=\"[PROP_OPENEDX_ADMIN_EMAIL]\" --theme=\"[PROP_OPENEDX_THEME]\" --theme-repo-url=\"[PROP_OPENEDX_THEME_REPO_URL]\" --db-host=\"[PROP_MYSQL_HOST]\" --db-port=\"[PROP_MYSQL_PORT]\" --redis-host=\"[PROP_REDIS_HOST]\" --redis-port=\"[PROP_REDIS_PORT]\"".to_string();
        let ca_rec = Record::with_fields(vec![
            FieldValue::String("InstallOpenEdXService".to_string()),
            FieldValue::Short(3122),
            FieldValue::String("INSTALLFOLDER".to_string()),
            FieldValue::String(long_target),
            FieldValue::Null,
        ]);
        assert!(ca_rec.validate("CustomAction", ca_schema.columns()).is_ok());

        assert!(SequenceRow::from_record(&Record::new()).is_err());
        let bad_rec =
            Record::with_fields(vec![FieldValue::Null, FieldValue::Null, FieldValue::Null]);
        assert!(SequenceRow::from_record(&bad_rec).is_err());
    }

    /// Tests standard sequence table schemas.
    #[test]
    fn test_sequence_schemas() {
        let ies = install_execute_sequence_schema();
        assert_eq!(ies.name, "InstallExecuteSequence");
        assert_eq!(ies.columns.len(), 3);

        let ius = install_ui_sequence_schema();
        assert_eq!(ius.name, "InstallUISequence");

        let aes = admin_execute_sequence_schema();
        assert_eq!(aes.name, "AdminExecuteSequence");

        let aus = admin_ui_sequence_schema();
        assert_eq!(aus.name, "AdminUISequence");

        let adv = advt_execute_sequence_schema();
        assert_eq!(adv.name, "AdvtExecuteSequence");

        let ca = custom_action_schema();
        assert_eq!(ca.name, "CustomAction");
        assert_eq!(ca.columns.len(), 5);
    }

    /// Verifies `CustomActionRow` construction, serialization, 4/5-column parsing, and error branches.
    #[test]
    fn test_custom_action_row_roundtrip_and_errors() -> Result<()> {
        let row = CustomActionRow::new(
            "CA_Configure",
            51,
            Some("INSTALLDIR".to_string()),
            Some("[ProgramFilesFolder]App".to_string()),
        )?
        .with_extended_type(0x0000_8000);
        let rec = row.to_record();
        crate::check_eq!(CustomActionRow::from_record(&rec)?, row);

        let minimal = CustomActionRow::new("CA_Min", 1, None, None)?;
        crate::check_eq!(CustomActionRow::from_record(&minimal.to_record())?, minimal);

        let rec_long_type_and_short_ext = Record::with_fields(vec![
            FieldValue::String("CA_Four".to_string()),
            FieldValue::Long(65),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Short(7),
        ]);
        let parsed = CustomActionRow::from_record(&rec_long_type_and_short_ext)?;
        crate::check_eq!(parsed.action_type, 65);
        crate::check_eq!(parsed.source, None);
        crate::check_eq!(parsed.target, None);
        crate::check_eq!(parsed.extended_type, Some(7));

        crate::check!(CustomActionRow::new("", 1, None, None).is_err());
        crate::check!(CustomActionRow::new("A".repeat(73), 1, None, None).is_err());
        crate::check!(CustomActionRow::new("CA_Ok", 1, Some("S".repeat(73)), None).is_err());
        crate::check!(CustomActionRow::from_record(&Record::new()).is_err());
        crate::check!(CustomActionRow::from_record(&Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::Short(1),
            FieldValue::Null,
            FieldValue::Null,
        ]))
        .is_err());
        crate::check!(CustomActionRow::from_record(&Record::with_fields(vec![
            FieldValue::String("CA_NoType".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]))
        .is_err());
        Ok(())
    }
}
