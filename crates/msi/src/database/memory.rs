//! In-memory relational database representation (`Database` / `LinkedDatabase`), primary-key
//! `BTreeMap` indexing, typed row views, and view mutation modes.

use crate::database::catalogs::{DatabaseCatalog, TableSchema};
use crate::database::column::{ColumnDef, DataType};
use crate::database::msm::{modularize_identifier, MergeModule};
use crate::database::tables::config::RegistryRow;
use crate::database::tables::core::{
    ComponentRow, DirectoryRow, FeatureRow, FileRow, MediaRow, PropertyRow,
};
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::sequence::{CustomActionRow, SequenceRow};
use crate::database::tables::ui::{ControlRow, DialogRow};
use crate::error::{MsiError, Result};
use crate::execution::script_engine::ScriptDatabase;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Ordered composite primary-key tuple indexing a row inside an MSI relational table.
pub type PrimaryKey = Vec<FieldValue>;

/// Zero-based row slot identifier inside a table's record vector.
pub type RowId = usize;

/// Strongly-typed Windows Installer view modification mode (`MSIMODIFY_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModifyMode {
    /// Refreshes the record using primary keys (`MSIMODIFY_SEEK = -1`).
    Seek = -1,
    /// Refreshes the current record (`MSIMODIFY_REFRESH = 0`).
    Refresh = 0,
    /// Inserts a new record (`MSIMODIFY_INSERT = 1`).
    Insert = 1,
    /// Updates an existing record (`MSIMODIFY_UPDATE = 2`).
    Update = 2,
    /// Inserts or updates a record (`MSIMODIFY_ASSIGN = 3`).
    Assign = 3,
    /// Replaces an existing record or inserts if absent (`MSIMODIFY_REPLACE = 4`).
    Replace = 4,
    /// Merges a record if identical, or fails on conflict (`MSIMODIFY_MERGE = 5`).
    Merge = 5,
    /// Deletes an existing record (`MSIMODIFY_DELETE = 6`).
    Delete = 6,
    /// Inserts a temporary record (`MSIMODIFY_INSERT_TEMPORARY = 7`).
    InsertTemporary = 7,
    /// Validates an existing record against schema constraints (`MSIMODIFY_VALIDATE = 8`).
    Validate = 8,
    /// Validates a new record before insertion (`MSIMODIFY_VALIDATE_NEW = 9`).
    ValidateNew = 9,
    /// Validates fields of an existing record (`MSIMODIFY_VALIDATE_FIELD = 10`).
    ValidateField = 10,
    /// Validates whether a record can be deleted (`MSIMODIFY_VALIDATE_DELETE = 11`).
    ValidateDelete = 11,
}

impl TryFrom<i32> for ModifyMode {
    type Error = MsiError;

    fn try_from(value: i32) -> Result<Self> {
        match value {
            -1 => Ok(Self::Seek),
            0 => Ok(Self::Refresh),
            1 => Ok(Self::Insert),
            2 => Ok(Self::Update),
            3 => Ok(Self::Assign),
            4 => Ok(Self::Replace),
            5 => Ok(Self::Merge),
            6 => Ok(Self::Delete),
            7 => Ok(Self::InsertTemporary),
            8 => Ok(Self::Validate),
            9 => Ok(Self::ValidateNew),
            10 => Ok(Self::ValidateField),
            11 => Ok(Self::ValidateDelete),
            _ => Err(MsiError::WixLinker {
                message: format!("Unsupported modify mode: {value}"),
            }),
        }
    }
}

/// Canonical in-memory MSI relational database holding tables, schemas, streams, and storages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Database {
    /// In-memory table contents mapping table name to list of records.
    pub tables: HashMap<String, Vec<Record>>,
    /// Database catalog describing table schemas.
    pub catalog: DatabaseCatalog,
    /// Embedded sub-storages extracted from the CFB container (`_Storages`, e.g., embedded transforms).
    pub embedded_storages: HashMap<String, Vec<u8>>,
    /// Summary Information stream properties associated with this database.
    pub summary_info: crate::database::summary_info::SummaryInfo,
    /// Canonical embedded binary streams (`_Streams`, including `#cab1.cab` cabinets, icons, and binaries).
    pub embedded_cabinets: HashMap<String, Vec<u8>>,
    /// Optional file path on disk backing this database when opened in write/transact/direct mode.
    pub backing_path: Option<String>,
}

/// Compatibility type alias preserving [`LinkedDatabase`] across `WiX` linker and FFI callers.
pub type LinkedDatabase = Database;

/// Registers supplementary standard MSI table schemas (`MsiAssembly*`, `MsiServiceConfigFailureActions`, `ODBCDataSource`, `LockPermissions`, `PublishComponent`).
fn register_supplementary_schemas(catalog: &mut DatabaseCatalog) {
    for schema in [
        TableSchema::new("MsiAssembly")
            .with_column(
                ColumnDef::new("Component_", DataType::String { max_len: 72 }).primary_key(),
            )
            .with_column(ColumnDef::new("Feature_", DataType::String { max_len: 38 }))
            .with_column(
                ColumnDef::new("File_Manifest", DataType::String { max_len: 72 }).nullable(),
            )
            .with_column(
                ColumnDef::new("File_Application", DataType::String { max_len: 72 }).nullable(),
            )
            .with_column(ColumnDef::new("Attributes", DataType::Short).nullable()),
        TableSchema::new("MsiAssemblyName")
            .with_column(
                ColumnDef::new("Component_", DataType::String { max_len: 72 }).primary_key(),
            )
            .with_column(ColumnDef::new("Name", DataType::String { max_len: 255 }).primary_key())
            .with_column(ColumnDef::new("Value", DataType::String { max_len: 255 })),
        TableSchema::new("MsiServiceConfigFailureActions")
            .with_column(
                ColumnDef::new(
                    "MsiServiceConfigFailureActions",
                    DataType::String { max_len: 72 },
                )
                .primary_key(),
            )
            .with_column(ColumnDef::new("Name", DataType::String { max_len: 255 }))
            .with_column(ColumnDef::new("Event", DataType::Short))
            .with_column(ColumnDef::new("ResetPeriod", DataType::Long).nullable())
            .with_column(
                ColumnDef::new("RebootMessage", DataType::String { max_len: 255 }).nullable(),
            )
            .with_column(ColumnDef::new("Command", DataType::String { max_len: 255 }).nullable())
            .with_column(ColumnDef::new("Actions", DataType::String { max_len: 255 }).nullable())
            .with_column(
                ColumnDef::new("DelayActions", DataType::String { max_len: 255 }).nullable(),
            )
            .with_column(ColumnDef::new(
                "Component_",
                DataType::String { max_len: 72 },
            )),
        TableSchema::new("ODBCDataSource")
            .with_column(
                ColumnDef::new("DataSource", DataType::String { max_len: 72 }).primary_key(),
            )
            .with_column(ColumnDef::new(
                "Component_",
                DataType::String { max_len: 72 },
            ))
            .with_column(ColumnDef::new(
                "Description",
                DataType::String { max_len: 255 },
            ))
            .with_column(ColumnDef::new(
                "DriverDescription",
                DataType::String { max_len: 255 },
            ))
            .with_column(ColumnDef::new("Registration", DataType::Short)),
        TableSchema::new("LockPermissions")
            .with_column(
                ColumnDef::new("LockObject", DataType::String { max_len: 72 }).primary_key(),
            )
            .with_column(ColumnDef::new("Table", DataType::String { max_len: 32 }).primary_key())
            .with_column(
                ColumnDef::new("Domain", DataType::String { max_len: 255 })
                    .primary_key()
                    .nullable(),
            )
            .with_column(ColumnDef::new("User", DataType::String { max_len: 255 }).primary_key())
            .with_column(ColumnDef::new("Permission", DataType::Long).nullable()),
        TableSchema::new("PublishComponent")
            .with_column(
                ColumnDef::new("ComponentId", DataType::String { max_len: 38 }).primary_key(),
            )
            .with_column(
                ColumnDef::new("Qualifier", DataType::String { max_len: 255 }).primary_key(),
            )
            .with_column(ColumnDef::new(
                "Component_",
                DataType::String { max_len: 72 },
            ))
            .with_column(ColumnDef::new("AppData", DataType::String { max_len: 255 }).nullable())
            .with_column(ColumnDef::new("Feature_", DataType::String { max_len: 38 })),
    ] {
        drop(catalog.add_table(schema));
    }
}

impl Default for Database {
    /// Creates a default empty [`LinkedDatabase`] with all standard schemas pre-populated.
    ///
    /// # Returns
    ///
    /// A default empty [`LinkedDatabase`].
    fn default() -> Self {
        let mut catalog = DatabaseCatalog::new();
        drop(crate::database::tables::populate_standard_tables(
            &mut catalog,
        ));
        register_supplementary_schemas(&mut catalog);
        Self {
            tables: HashMap::new(),
            catalog,
            embedded_storages: HashMap::new(),
            summary_info: crate::database::summary_info::SummaryInfo::default(),
            embedded_cabinets: HashMap::new(),
            backing_path: None,
        }
    }
}

impl Database {
    /// Creates a new empty [`Database`] with all standard schemas pre-populated.
    ///
    /// # Returns
    ///
    /// A new [`Database`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if catalog population fails.
    pub fn new() -> Result<Self> {
        Ok(Self::default())
    }

    /// Returns the 0-based column indices forming the primary key of `table`.
    ///
    /// # Arguments
    ///
    /// * `table` - Target table name.
    ///
    /// # Returns
    ///
    /// Ordered 0-based primary-key column positions (empty if `table` is unregistered).
    #[must_use]
    pub fn primary_key_columns(&self, table: &str) -> Vec<usize> {
        self.catalog
            .get_table(table)
            .map_or_else(Vec::new, |schema| {
                schema
                    .columns
                    .iter()
                    .enumerate()
                    .filter_map(|(i, col)| col.primary_key.then_some(i))
                    .collect()
            })
    }

    /// Extracts the composite [`PrimaryKey`] values from `record` at `pk_cols`.
    ///
    /// # Arguments
    ///
    /// * `pk_cols` - Ordered 0-based primary-key column positions.
    /// * `record` - Source [`Record`].
    ///
    /// # Returns
    ///
    /// Composite [`PrimaryKey`] vector.
    #[must_use]
    pub fn extract_primary_key(pk_cols: &[usize], record: &Record) -> PrimaryKey {
        pk_cols
            .iter()
            .map(|&idx| record.get(idx).cloned().unwrap_or(FieldValue::Null))
            .collect()
    }

    /// Builds an ordered [`BTreeMap<PrimaryKey, RowId>`] primary-key index for `table`.
    ///
    /// Enables `O(log N)` primary-key lookups across SQL joins, `WHERE` filters, mutations,
    /// and ICE foreign-key validations.
    ///
    /// # Arguments
    ///
    /// * `table` - Target table name.
    ///
    /// # Returns
    ///
    /// Ordered [`BTreeMap`] mapping each row's composite [`PrimaryKey`] to its [`RowId`].
    #[must_use]
    pub fn primary_key_index(&self, table: &str) -> BTreeMap<PrimaryKey, RowId> {
        let pk_cols = self.primary_key_columns(table);
        let mut index = BTreeMap::new();
        if pk_cols.is_empty() {
            return index;
        }
        for (row_id, rec) in self.get_records(table).iter().enumerate() {
            index.insert(Self::extract_primary_key(&pk_cols, rec), row_id);
        }
        index
    }

    /// Looks up the [`RowId`] in `table` matching the composite primary key `key`.
    ///
    /// # Arguments
    ///
    /// * `table` - Target table name.
    /// * `key` - Primary-key field values in schema key order.
    ///
    /// # Returns
    ///
    /// Matching [`RowId`] if found, or `None`.
    #[must_use]
    pub fn find_row_id_by_pk(&self, table: &str, key: &[FieldValue]) -> Option<RowId> {
        self.primary_key_index(table).get(key).copied()
    }

    /// Retrieves an immutable reference to the [`Record`] in `table` matching `key`.
    ///
    /// # Arguments
    ///
    /// * `table` - Target table name.
    /// * `key` - Primary-key field values in schema key order.
    ///
    /// # Returns
    ///
    /// Borrowed [`Record`] if found, or `None`.
    #[must_use]
    pub fn get_record_by_pk(&self, table: &str, key: &[FieldValue]) -> Option<&Record> {
        let row_id = self.find_row_id_by_pk(table, key)?;
        self.get_records(table).get(row_id)
    }

    /// Parses and returns all valid [`FileRow`] entries from the `File` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`FileRow`] structs.
    #[must_use]
    pub fn file_rows(&self) -> Vec<FileRow> {
        self.get_records("File")
            .iter()
            .filter_map(|r| FileRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`ComponentRow`] entries from the `Component` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`ComponentRow`] structs.
    #[must_use]
    pub fn component_rows(&self) -> Vec<ComponentRow> {
        self.get_records("Component")
            .iter()
            .filter_map(|r| ComponentRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`DirectoryRow`] entries from the `Directory` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`DirectoryRow`] structs.
    #[must_use]
    pub fn directory_rows(&self) -> Vec<DirectoryRow> {
        self.get_records("Directory")
            .iter()
            .filter_map(|r| DirectoryRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`MediaRow`] entries from the `Media` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`MediaRow`] structs.
    #[must_use]
    pub fn media_rows(&self) -> Vec<MediaRow> {
        self.get_records("Media")
            .iter()
            .filter_map(|r| MediaRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`PropertyRow`] entries from the `Property` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`PropertyRow`] structs.
    #[must_use]
    pub fn property_rows(&self) -> Vec<PropertyRow> {
        self.get_records("Property")
            .iter()
            .filter_map(|r| PropertyRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`FeatureRow`] entries from the `Feature` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`FeatureRow`] structs.
    #[must_use]
    pub fn feature_rows(&self) -> Vec<FeatureRow> {
        self.get_records("Feature")
            .iter()
            .filter_map(|r| FeatureRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`RegistryRow`] entries from the `Registry` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`RegistryRow`] structs.
    #[must_use]
    pub fn registry_rows(&self) -> Vec<RegistryRow> {
        self.get_records("Registry")
            .iter()
            .filter_map(|r| RegistryRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`CustomActionRow`] entries from the `CustomAction` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`CustomActionRow`] structs.
    #[must_use]
    pub fn custom_action_rows(&self) -> Vec<CustomActionRow> {
        self.get_records("CustomAction")
            .iter()
            .filter_map(|r| CustomActionRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`SequenceRow`] entries from `table` (e.g., `InstallExecuteSequence`).
    ///
    /// # Arguments
    ///
    /// * `table` - Sequence table name.
    ///
    /// # Returns
    ///
    /// Vector of typed [`SequenceRow`] structs.
    #[must_use]
    pub fn sequence_rows(&self, table: &str) -> Vec<SequenceRow> {
        self.get_records(table)
            .iter()
            .filter_map(|r| SequenceRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`DialogRow`] entries from the `Dialog` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`DialogRow`] structs.
    #[must_use]
    pub fn dialog_rows(&self) -> Vec<DialogRow> {
        self.get_records("Dialog")
            .iter()
            .filter_map(|r| DialogRow::from_record(r).ok())
            .collect()
    }

    /// Parses and returns all valid [`ControlRow`] entries from the `Control` table.
    ///
    /// # Returns
    ///
    /// Vector of typed [`ControlRow`] structs.
    #[must_use]
    pub fn control_rows(&self) -> Vec<ControlRow> {
        self.get_records("Control")
            .iter()
            .filter_map(|r| ControlRow::from_record(r).ok())
            .collect()
    }

    /// Serializes and flushes this [`LinkedDatabase`], its [`SummaryInfo`](crate::database::summary_info::SummaryInfo),
    /// and any embedded cabinets to the specified `.msi` file path on disk.
    ///
    /// # Arguments
    ///
    /// * `path` - Target filesystem path for the `.msi` Compound File Binary container.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the database is written to disk.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if CFB serialization or file writing fails.
    pub fn commit_to_path(&self, path: impl AsRef<std::path::Path>) -> Result<()> {
        let product_name = self
            .get_property_value("ProductName")
            .or(self.summary_info.subject.as_deref())
            .unwrap_or("Unknown Product")
            .to_string();
        let manufacturer = self
            .get_property_value("Manufacturer")
            .or(self.summary_info.author.as_deref())
            .unwrap_or("Unknown Manufacturer")
            .to_string();
        let product_code = self
            .get_property_value("ProductCode")
            .or(self.summary_info.rev_number.as_deref())
            .unwrap_or("{00000000-0000-0000-0000-000000000000}")
            .to_string();
        let version = self
            .get_property_value("ProductVersion")
            .and_then(|v| crate::package::ProductVersion::parse(v).ok())
            .unwrap_or_else(|| crate::package::ProductVersion::new(1, 0, 0));

        let metadata =
            crate::package::PackageMetadata::new(product_name, manufacturer, version, product_code);
        let pkg = crate::package::Package::new(
            metadata,
            self.clone(),
            self.summary_info.clone(),
            self.embedded_cabinets.clone(),
        );
        pkg.save(path)
    }

    /// Adds a record to the specified table.
    ///
    /// # Arguments
    ///
    /// * `table` - Target table name.
    /// * `record` - Record to append.
    pub fn add_record(&mut self, table: &str, record: Record) {
        self.tables
            .entry(table.to_string())
            .or_default()
            .push(record);
    }

    /// Adds or merges a record into the specified table, resolving primary key collisions
    /// and deduplicating identical records across fragments.
    ///
    /// # Arguments
    ///
    /// * `table` - Target table name.
    /// * `record` - Record to insert or merge.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] on conflicting primary key duplicate records.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    pub fn add_or_merge_record(&mut self, table: &str, record: Record) -> Result<()> {
        let records = self.tables.entry(table.to_string()).or_default();

        if let Some(schema) = self.catalog.get_table(table) {
            let pk_indices: Vec<usize> = schema
                .columns
                .iter()
                .enumerate()
                .filter_map(|(i, col)| col.primary_key.then_some(i))
                .collect();

            if pk_indices.is_empty() {
                if !records.contains(&record) {
                    records.push(record);
                }
                return Ok(());
            }

            let is_seq_table = table.ends_with("Sequence");

            // Check for existing record matching on primary key
            for existing in records.iter_mut() {
                let matches_pk = pk_indices
                    .iter()
                    .all(|&idx| existing.get(idx) == record.get(idx))
                    && (!is_seq_table || existing.get(1) == record.get(1));
                if matches_pk {
                    if table == "Property" || table == "Binary" || table == "Icon" {
                        // Product / later fragments override Property / Binary / Icon value
                        *existing = record;
                        return Ok(());
                    }
                    if existing == &record {
                        // Exactly identical record (e.g. TARGETDIR Directory definition across fragments)
                        return Ok(());
                    }
                    return Err(MsiError::WixLinker {
                        message: format!(
                            "primary key collision in table '{table}': conflicting record definitions for key {:?}",
                            pk_indices.iter().map(|&i| record.get(i)).collect::<Vec<_>>()
                        ),
                    });
                }
            }

            records.push(record);
        } else if !records.contains(&record) {
            // Temporary internal tables (e.g. _ComponentGroupMember)
            records.push(record);
        }

        Ok(())
    }

    /// Executes a dynamic database mutation (Insert, Update, Delete, Validate) from FFI.
    ///
    /// # Arguments
    ///
    /// * `table` - Target table name.
    /// * `record` - Record containing values.
    /// * `modify_mode` - Numeric `MSIMODIFY_*` mode code (`-1..=11`).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] if a primary key conflict, schema validation error, or unsupported mode occurs.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the mutation or validation succeeds.
    pub fn execute_mutation(
        &mut self,
        table: &str,
        record: &mut Record,
        modify_mode: i32,
    ) -> Result<()> {
        let mode = ModifyMode::try_from(modify_mode)?;
        let schema_opt = self.catalog.get_table(table).cloned();
        let pk_indices = self.primary_key_columns(table);
        let pk_map = self.primary_key_index(table);
        let target_pk = Self::extract_primary_key(&pk_indices, record);
        let existing_idx = (!pk_indices.is_empty())
            .then(|| pk_map.get(&target_pk).copied())
            .flatten();
        let records = self.tables.entry(table.to_string()).or_default();

        match mode {
            ModifyMode::Seek | ModifyMode::Refresh => {
                if let Some(idx) = existing_idx {
                    *record = crate::error::slice_get(records, idx)?.clone();
                } else {
                    return Err(MsiError::WixLinker {
                        message: format!("MSIMODIFY_REFRESH: record not found in table '{table}'"),
                    });
                }
            }
            ModifyMode::Insert | ModifyMode::InsertTemporary => {
                if existing_idx.is_some() {
                    return Err(MsiError::WixLinker {
                        message: format!(
                            "MSIMODIFY_INSERT: primary key collision in table '{table}'"
                        ),
                    });
                }
                records.push(record.clone());
            }
            ModifyMode::Update => {
                if let Some(idx) = existing_idx {
                    crate::error::slice_set(records.as_mut(), idx, record.clone());
                } else {
                    return Err(MsiError::WixLinker {
                        message: format!("MSIMODIFY_UPDATE: record not found in table '{table}'"),
                    });
                }
            }
            ModifyMode::Assign | ModifyMode::Replace => {
                if let Some(idx) = existing_idx {
                    crate::error::slice_set(records.as_mut(), idx, record.clone());
                } else {
                    records.push(record.clone());
                }
            }
            ModifyMode::Merge => {
                if let Some(idx) = existing_idx {
                    if crate::error::slice_get(records, idx)?.clone() != *record {
                        return Err(MsiError::WixLinker {
                            message: format!("MSIMODIFY_MERGE: record mismatch in table '{table}'"),
                        });
                    }
                } else {
                    records.push(record.clone());
                }
            }
            ModifyMode::Delete => {
                if let Some(idx) = existing_idx {
                    records.remove(idx);
                } else {
                    return Err(MsiError::WixLinker {
                        message: format!("MSIMODIFY_DELETE: record not found in table '{table}'"),
                    });
                }
            }
            ModifyMode::Validate
            | ModifyMode::ValidateNew
            | ModifyMode::ValidateField
            | ModifyMode::ValidateDelete => {
                if let Some(schema) = schema_opt {
                    for (idx, col) in schema.columns.iter().enumerate() {
                        if !col.nullable && matches!(record.get(idx), Some(FieldValue::Null)) {
                            return Err(MsiError::WixLinker {
                                message: format!(
                                    "MSIMODIFY_VALIDATE: non-nullable column '{}' is null in table '{table}'",
                                    col.name
                                ),
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Returns a slice of records for the given table, or an empty slice if the table does not exist.
    ///
    /// # Arguments
    ///
    /// * `table` - Table name.
    ///
    /// # Returns
    ///
    /// Slice of [`Record`].
    #[must_use]
    pub fn get_records(&self, table: &str) -> &[Record] {
        self.tables.get(table).map_or(&[], Vec::as_slice)
    }

    /// Returns an optional slice of records for the given table, or `None` if the table does not exist.
    ///
    /// # Arguments
    ///
    /// * `name` - Table name.
    ///
    /// # Returns
    ///
    /// Optional slice of [`Record`].
    #[must_use]
    pub fn get_table(&self, name: &str) -> Option<&[Record]> {
        self.tables.get(name).map(Vec::as_slice)
    }

    /// Extracts a string field from a record at the specified column index.
    ///
    /// # Arguments
    ///
    /// * `record` - Target record.
    /// * `col` - 0-based column index.
    ///
    /// # Returns
    ///
    /// Optional borrowed string slice if column exists and contains a string.
    #[must_use]
    pub fn get_string_field<'a>(&self, record: &'a Record, col: usize) -> Option<&'a str> {
        match record.get(col) {
            Some(FieldValue::String(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Extracts an integer field from a record at the specified column index.
    ///
    /// # Arguments
    ///
    /// * `record` - Target record.
    /// * `col` - 0-based column index.
    ///
    /// # Returns
    ///
    /// Optional 32-bit signed integer if column exists and contains an integer.
    #[must_use]
    pub fn get_int_field(&self, record: &Record, col: usize) -> Option<i32> {
        match record.get(col) {
            Some(FieldValue::Short(s)) => Some(i32::from(*s)),
            Some(FieldValue::Long(l)) => Some(*l),
            _ => None,
        }
    }

    /// Returns the primary key column names for the specified table.
    ///
    /// # Arguments
    ///
    /// * `table` - Target table name.
    ///
    /// # Returns
    ///
    /// Vector of primary key column names.
    #[must_use]
    pub fn get_primary_keys(&self, table: &str) -> Vec<String> {
        self.catalog
            .get_table(table)
            .map_or_else(Vec::new, |schema| {
                schema
                    .columns
                    .iter()
                    .filter(|c| c.primary_key)
                    .map(|c| c.name.clone())
                    .collect()
            })
    }

    /// Retrieves a property value from the `Property` table.
    ///
    /// # Arguments
    ///
    /// * `name` - Property identifier.
    ///
    /// # Returns
    ///
    /// Optional property value string.
    #[must_use]
    pub fn get_property_value(&self, name: &str) -> Option<&str> {
        self.get_records("Property")
            .iter()
            .find_map(|rec| match (rec.get(0), rec.get(1)) {
                (Some(FieldValue::String(k)), Some(FieldValue::String(v))) if k == name => {
                    Some(v.as_str())
                }
                _ => None,
            })
    }

    /// Sets or removes a property value in the `Property` table.
    ///
    /// Passing an empty `value` removes the property row, matching Windows Installer semantics.
    ///
    /// # Arguments
    ///
    /// * `name` - Property identifier.
    /// * `value` - New property value, or empty string to delete the property.
    pub fn set_property_value(&mut self, name: &str, value: &str) {
        let rows = self.tables.entry("Property".to_string()).or_default();
        if value.is_empty() {
            rows.retain(|r| !matches!(r.get(0), Some(FieldValue::String(k)) if k == name));
            return;
        }
        for rec in rows.iter_mut() {
            if matches!(rec.get(0), Some(FieldValue::String(k)) if k == name) {
                rec.set(1, FieldValue::String(value.to_string()));
                return;
            }
        }
        rows.push(Record::with_fields(vec![
            FieldValue::String(name.to_string()),
            FieldValue::String(value.to_string()),
        ]));
    }

    /// Builds an [`crate::execution::EvaluationContext`] populated with all `Property` rows in this database.
    ///
    /// # Returns
    ///
    /// Populated [`crate::execution::EvaluationContext`].
    #[must_use]
    pub fn to_evaluation_context(&self) -> crate::execution::EvaluationContext {
        let mut ctx = crate::execution::EvaluationContext::new();
        for rec in self.get_records("Property") {
            if let (Some(FieldValue::String(k)), Some(FieldValue::String(v))) =
                (rec.get(0), rec.get(1))
            {
                ctx.set_property(k, v);
            }
        }
        ctx
    }

    /// Synchronizes all properties from an [`crate::execution::EvaluationContext`] back into the `Property` table.
    ///
    /// # Arguments
    ///
    /// * `ctx` - Source [`crate::execution::EvaluationContext`].
    pub fn sync_from_evaluation_context(&mut self, ctx: &crate::execution::EvaluationContext) {
        for (k, v) in ctx.properties() {
            self.set_property_value(k, v);
        }
    }

    /// Converts this [`LinkedDatabase`] into an automation [`ScriptDatabase`].
    ///
    /// Maps all table records and columns to string representations suitable for
    /// script engine inspection.
    ///
    /// # Returns
    ///
    /// A populated [`ScriptDatabase`].
    #[must_use]
    pub fn to_script_database(&self) -> ScriptDatabase {
        let mut script_db = ScriptDatabase::new(Some(self.catalog.clone()));
        for (table_name, records) in &self.tables {
            let col_names: Vec<String> = self
                .catalog
                .get_table(table_name)
                .map_or_else(Vec::new, |tbl| {
                    tbl.columns.iter().map(|c| c.name.clone()).collect()
                });
            for record in records {
                let mut row = HashMap::new();
                for (col_idx, field) in record.fields().iter().enumerate() {
                    let col_name = if col_idx < col_names.len() {
                        col_names.get(col_idx).cloned().unwrap_or_default()
                    } else {
                        format!("Col{col_idx}")
                    };
                    let val_str = match field {
                        FieldValue::Short(v) => v.to_string(),
                        FieldValue::Long(v) => v.to_string(),
                        FieldValue::String(s) => s.clone(),
                        FieldValue::Stream(id) => id.to_string(),
                        FieldValue::Null => String::new(),
                    };
                    row.insert(col_name, val_str);
                }
                script_db.insert_row(table_name, row);
            }
        }
        script_db
    }

    /// Merges an ingested [`MergeModule`] into this target database.
    ///
    /// Executes the complete merge module ingestion lifecycle:
    /// 1. Module parameter substitution via `ModuleSubstitution`.
    /// 2. Directory retargeting: attaching module root directory to `target_directory`.
    /// 3. Symbol modularization appending `.<ModuleGuid>`.
    /// 4. Merging table rows into destination tables.
    /// 5. Feature attachment: associating module components with `target_feature`.
    ///
    /// # Arguments
    ///
    /// * `module` - The [`MergeModule`] to merge.
    /// * `target_feature` - Feature to which the module's components are attached.
    /// * `target_directory` - Target directory to which the module's directory root is attached.
    /// * `substitutions` - Configuration parameter substitution map (`PARAM_NAME -> VALUE`).
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError::ArchitectureMismatch`] when the target database and merge module
    /// architectures are incompatible.
    pub fn merge_module(
        &mut self,
        module: &MergeModule,
        target_feature: &str,
        target_directory: &str,
        substitutions: &HashMap<String, String>,
    ) -> Result<()> {
        use crate::database::summary_info::Architecture;

        let module_arch = self.validate_merge_architecture(module)?;
        let mut mod_db = module.database.clone();
        let module_guid = module.guid();

        let ignore_set = Self::apply_module_substitutions(&mut mod_db, substitutions);
        let comp_names = Self::retarget_and_collect_module_components(
            &mut mod_db,
            target_directory,
            module_guid,
            &ignore_set,
        );

        let is_64bit = module_arch.is_some_and(Architecture::is_64bit);
        let mod_tables = std::mem::take(&mut mod_db.tables);
        for (table_name, rows) in mod_tables {
            let is_sequence = matches!(
                table_name.as_str(),
                "ModuleInstallExecuteSequence"
                    | "ModuleInstallUISequence"
                    | "ModuleAdminExecuteSequence"
                    | "ModuleAdminUISequence"
                    | "ModuleAdvtExecuteSequence"
                    | "ModuleAdvtUISequence"
            );
            if !is_sequence && table_name.starts_with("Module") {
                continue;
            }
            let target_table_name = if is_sequence {
                table_name
                    .strip_prefix("Module")
                    .unwrap_or(&table_name)
                    .to_string()
            } else {
                table_name.clone()
            };

            let dest_rows = self.tables.entry(target_table_name).or_default();
            for record in rows {
                let transformed = if is_sequence {
                    Self::modularize_sequence_record(record, dest_rows, module_guid, &ignore_set)
                } else {
                    Self::modularize_entity_record(
                        &table_name,
                        record,
                        target_directory,
                        module_guid,
                        &ignore_set,
                        is_64bit,
                    )
                };
                if !dest_rows
                    .iter()
                    .any(|existing| existing.get(0) == transformed.get(0))
                {
                    dest_rows.push(transformed);
                }
            }
        }

        self.attach_merged_components(target_feature, comp_names);
        Ok(())
    }

    /// Validates target database vs. [`MergeModule`] CPU architecture compatibility.
    ///
    /// # Arguments
    ///
    /// * `module` - Merge module being integrated into `self`.
    ///
    /// # Returns
    ///
    /// Optional [`crate::database::summary_info::Architecture`] declared by `module`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ArchitectureMismatch`] if 32-bit/64-bit or `x64`/`arm64` targets conflict.
    fn validate_merge_architecture(
        &self,
        module: &MergeModule,
    ) -> Result<Option<crate::database::summary_info::Architecture>> {
        use crate::database::summary_info::Architecture;

        let target_arch: Option<Architecture> =
            self.get_records("Property")
                .iter()
                .find_map(|r| match (r.get(0), r.get(1)) {
                    (Some(FieldValue::String(k)), Some(FieldValue::String(v)))
                        if k == "ProductPlatform" || k == "Platform" =>
                    {
                        Architecture::parse(v).ok()
                    }
                    _ => None,
                });
        let module_arch = module.architecture();

        if let (Some(t_arch), Some(m_arch)) = (target_arch, module_arch) {
            let incompatible = (t_arch.is_32bit() && m_arch.is_64bit())
                || (t_arch == Architecture::X64 && m_arch == Architecture::Arm64)
                || (t_arch == Architecture::Arm64 && m_arch == Architecture::X64);
            if incompatible {
                return Err(MsiError::ArchitectureMismatch {
                    expected: t_arch.as_wix_str().to_string(),
                    actual: m_arch.as_wix_str().to_string(),
                    context: format!("MergeModule '{}'", module.id),
                });
            }
        }
        Ok(module_arch)
    }

    /// Resolves `ModuleConfiguration` defaults, applies `ModuleSubstitution` templates, and collects `ModuleIgnoreModularization` symbols.
    ///
    /// # Arguments
    ///
    /// * `mod_db` - Cloned merge module database mutated in place.
    /// * `substitutions` - Caller-supplied configuration parameter map.
    ///
    /// # Returns
    ///
    /// Set of symbol identifiers exempt from GUID modularization.
    fn apply_module_substitutions(
        mod_db: &mut Self,
        substitutions: &HashMap<String, String>,
    ) -> HashSet<String> {
        let mut ignore_set = HashSet::new();
        for r in mod_db.get_records("ModuleIgnoreModularization") {
            if let Some(FieldValue::String(name)) = r.get(0) {
                ignore_set.insert(name.clone());
            }
        }

        let mut final_substitutions = substitutions.clone();
        for r in mod_db.get_records("ModuleConfiguration") {
            if let (Some(FieldValue::String(name)), Some(FieldValue::String(default_val))) =
                (r.get(0), r.get(4))
            {
                final_substitutions
                    .entry(name.clone())
                    .or_insert_with(|| default_val.clone());
            }
        }

        let subst_records: Vec<(String, String, String, Option<String>)> = mod_db
            .get_records("ModuleSubstitution")
            .iter()
            .filter_map(|r| {
                if let (
                    Some(FieldValue::String(tbl)),
                    Some(FieldValue::String(row)),
                    Some(FieldValue::String(col)),
                ) = (r.get(0), r.get(1), r.get(2))
                {
                    let val = match r.get(3) {
                        Some(FieldValue::String(v)) => Some(v.clone()),
                        _ => None,
                    };
                    Some((tbl.clone(), row.clone(), col.clone(), val))
                } else {
                    None
                }
            })
            .collect();

        for (table_name, row_key, col_name, tmpl_val) in subst_records {
            if let Some(tmpl) = tmpl_val {
                let mut replaced = tmpl;
                for (param, val) in &final_substitutions {
                    let pattern1 = format!("[={param}]");
                    let pattern2 = format!("[{param}]");
                    replaced = replaced.replace(&pattern1, val).replace(&pattern2, val);
                }
                if let Some(col_idx) = mod_db
                    .catalog
                    .get_table(&table_name)
                    .and_then(|t| t.columns.iter().position(|c| c.name == col_name))
                {
                    if let Some(rows) = mod_db.tables.get_mut(&table_name) {
                        for r in rows {
                            if matches!(r.get(0), Some(FieldValue::String(k)) if k == &row_key) {
                                r.set(col_idx, FieldValue::String(replaced.clone()));
                            }
                        }
                    }
                }
            }
        }
        ignore_set
    }

    /// Retargets root `Directory` entries in `mod_db` and gathers modularized `Component` identifiers.
    ///
    /// # Arguments
    ///
    /// * `mod_db` - Merge module database mutated in place.
    /// * `target_directory` - Destination directory identifier in the host database.
    /// * `module_guid` - Module GUID suffix used for identifier modularization.
    /// * `ignore_set` - Identifiers excluded from GUID modularization.
    ///
    /// # Returns
    ///
    /// Ordered list of modularized `Component` primary keys to attach to the target feature.
    fn retarget_and_collect_module_components(
        mod_db: &mut Self,
        target_directory: &str,
        module_guid: &str,
        ignore_set: &HashSet<String>,
    ) -> Vec<String> {
        if let Some(dir_rows) = mod_db.tables.get_mut("Directory") {
            for r in dir_rows {
                let is_root = match r.get(1) {
                    Some(FieldValue::Null) => true,
                    Some(FieldValue::String(p)) if p.is_empty() || p == "TARGETDIR" => true,
                    _ => false,
                };
                if is_root && r.get(0) != Some(&FieldValue::String("TARGETDIR".to_string())) {
                    r.set(1, FieldValue::String(target_directory.to_string()));
                }
            }
        }

        let mut comp_names = Vec::new();
        if let Some(comp_rows) = mod_db.tables.get("Component") {
            for r in comp_rows {
                if let Some(FieldValue::String(c_name)) = r.get(0) {
                    comp_names.push(modularize_identifier(c_name, module_guid, ignore_set));
                }
            }
        }
        comp_names
    }

    /// Converts a `Module*Sequence` row into a host sequence [`Record`] with relative action numbering.
    ///
    /// # Arguments
    ///
    /// * `record` - Source `Module*Sequence` row.
    /// * `dest_rows` - Existing rows in the destination sequence table.
    /// * `module_guid` - Module GUID suffix for custom action modularization.
    /// * `ignore_set` - Identifiers excluded from GUID modularization.
    ///
    /// # Returns
    ///
    /// Three-column `(Action, Condition, Sequence)` [`Record`].
    fn modularize_sequence_record(
        mut record: Record,
        dest_rows: &[Record],
        module_guid: &str,
        ignore_set: &HashSet<String>,
    ) -> Record {
        if let Some(FieldValue::String(ref s)) = record.get(0) {
            let m = modularize_identifier(s, module_guid, ignore_set);
            record.set(0, FieldValue::String(m));
        }

        let base_action = match record.get(2) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => String::new(),
        };
        let after = match record.get(3) {
            Some(&FieldValue::Short(a)) => a != 0,
            _ => false,
        };

        if !base_action.is_empty() {
            let mut base_seq = None;
            for dr in dest_rows {
                if dr.get(0) == Some(&FieldValue::String(base_action.clone())) {
                    if let Some(&FieldValue::Short(s)) = dr.get(2) {
                        base_seq = Some(s);
                    }
                    break;
                }
            }
            if let Some(s) = base_seq {
                let new_seq = if after {
                    s.saturating_add(1)
                } else {
                    s.saturating_sub(1)
                };
                record.set(1, FieldValue::Short(new_seq));
            }
        }

        let action = record.get(0).cloned().unwrap_or(FieldValue::Null);
        let condition = record.get(4).cloned().unwrap_or(FieldValue::Null);
        let sequence = record.get(1).cloned().unwrap_or(FieldValue::Short(1));
        Record::with_fields(vec![action, condition, sequence])
    }

    /// Modularizes foreign keys and primary keys on a non-sequence merge module row.
    ///
    /// # Arguments
    ///
    /// * `table_name` - Source merge module table name.
    /// * `record` - Row from `table_name` to modularize.
    /// * `target_directory` - Host directory root preserved without modularization.
    /// * `module_guid` - Module GUID suffix for identifier modularization.
    /// * `ignore_set` - Identifiers excluded from GUID modularization.
    /// * `is_64bit` - Whether to set `msidbComponentAttributes64bit` (`0x0100`) on `Component` rows.
    ///
    /// # Returns
    ///
    /// Modularized [`Record`] ready for insertion into the host table.
    fn modularize_entity_record(
        table_name: &str,
        mut record: Record,
        target_directory: &str,
        module_guid: &str,
        ignore_set: &HashSet<String>,
        is_64bit: bool,
    ) -> Record {
        match table_name {
            "Component" => {
                for col in [0usize, 2, 5] {
                    if let Some(FieldValue::String(ref s)) = record.get(col) {
                        let m = modularize_identifier(s, module_guid, ignore_set);
                        record.set(col, FieldValue::String(m));
                    }
                }
                if is_64bit {
                    let mut attrs = 0x0100i16;
                    if let Some(FieldValue::Short(a)) = record.get(3) {
                        attrs |= *a;
                    }
                    record.set(3, FieldValue::Short(attrs));
                }
            }
            "File" => {
                for col in [0usize, 1] {
                    if let Some(FieldValue::String(ref s)) = record.get(col) {
                        let m = modularize_identifier(s, module_guid, ignore_set);
                        record.set(col, FieldValue::String(m));
                    }
                }
            }
            "Directory" => {
                if let Some(FieldValue::String(ref s)) = record.get(0) {
                    let m = modularize_identifier(s, module_guid, ignore_set);
                    record.set(0, FieldValue::String(m));
                }
                if let Some(FieldValue::String(ref s)) = record.get(1) {
                    if s != target_directory {
                        let m = modularize_identifier(s, module_guid, ignore_set);
                        record.set(1, FieldValue::String(m));
                    }
                }
            }
            "CustomAction" => {
                if let Some(FieldValue::String(ref s)) = record.get(0) {
                    let m = modularize_identifier(s, module_guid, ignore_set);
                    record.set(0, FieldValue::String(m));
                }
            }
            _ => {}
        }
        record
    }

    /// Appends deduplicated `(Feature_, Component_)` links into `FeatureComponents`.
    ///
    /// # Arguments
    ///
    /// * `target_feature` - Host feature identifier receiving the merged components.
    /// * `comp_names` - Modularized component identifiers to link.
    fn attach_merged_components(&mut self, target_feature: &str, comp_names: Vec<String>) {
        let fc_rows = self
            .tables
            .entry("FeatureComponents".to_string())
            .or_default();

        for comp_name in comp_names {
            let exists = fc_rows.iter().any(|r| {
                matches!(
                    (r.get(0), r.get(1)),
                    (Some(FieldValue::String(f)), Some(FieldValue::String(c)))
                        if f == target_feature && c == &comp_name
                )
            });
            if !exists {
                fc_rows.push(Record::with_fields(vec![
                    FieldValue::String(target_feature.to_string()),
                    FieldValue::String(comp_name),
                ]));
            }
        }
    }

    /// Merges another database into this one.
    ///
    /// # Arguments
    ///
    /// * `other` - The database to merge into this one.
    /// * `config` - Configuration for the merge operation.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DatabaseMerge`] if a schema mismatch or primary key collision occurs.
    pub fn merge(&mut self, other: &Self, config: &super::merge::MergeConfig) -> Result<()> {
        super::merge::merge_databases(self, other, config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_execute_mutation_error_branches_2() -> Result<()> {
        let mut db = LinkedDatabase::new()?;
        db.tables.insert(
            "Feature".to_string(),
            vec![Record::with_fields(vec![
                FieldValue::String("PK".to_string()),
                FieldValue::String("Val1".to_string()),
            ])],
        );
        let mut rec1 = Record::with_fields(vec![
            FieldValue::String("PK2".to_string()),
            FieldValue::String("Val2".to_string()),
        ]);
        drop(db.execute_mutation("Feature", &mut rec1, 0));

        let mut rec2 = Record::with_fields(vec![
            FieldValue::String("PK".to_string()),
            FieldValue::String("Val2".to_string()),
        ]);
        drop(db.execute_mutation("Feature", &mut rec2, 5));
        let mut rec3 = Record::with_fields(vec![
            FieldValue::String("PK".to_string()),
            FieldValue::String("Val2".to_string()),
        ]);
        drop(db.execute_mutation("Feature", &mut rec3, 8));
        Ok(())
    }

    #[test]
    fn test_execute_mutation_refresh_found() -> Result<()> {
        let mut db = LinkedDatabase::new()?;
        db.tables.insert(
            "Feature".to_string(),
            vec![Record::with_fields(vec![
                FieldValue::String("PK".to_string()),
                FieldValue::String("Val1".to_string()),
            ])],
        );
        let mut rec1 = Record::with_fields(vec![
            FieldValue::String("PK".to_string()),
            FieldValue::String("Val2".to_string()),
        ]);
        drop(db.execute_mutation("Feature", &mut rec1, 0));
        crate::check_eq!(rec1.get(1), Some(&FieldValue::String("Val1".to_string())));
        Ok(())
    }

    #[test]
    fn test_execute_mutation_comprehensive() -> Result<()> {
        use crate::database::Record;
        let mut db = LinkedDatabase::new()?;

        let mut rec1 = Record::with_fields(vec![
            FieldValue::String("A".to_string()),
            FieldValue::String("Val1".to_string()),
        ]);
        let mut rec2 = Record::with_fields(vec![
            FieldValue::String("B".to_string()),
            FieldValue::String("Val2".to_string()),
        ]);
        let mut rec1_update = Record::with_fields(vec![
            FieldValue::String("A".to_string()),
            FieldValue::String("Val3".to_string()),
        ]);

        // INSERT
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 1)
            .is_ok());
        // INSERT fail duplicate
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 1)
            .is_err());

        // UPDATE
        crate::check!(db.execute_mutation("Property", &mut rec1_update, 2).is_ok());
        // UPDATE fail missing
        crate::check!(db
            .execute_mutation("Property", &mut rec2.clone(), 2)
            .is_err());

        // REPLACE (exists -> updates)
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 4)
            .is_ok());
        // REPLACE (missing -> inserts)
        crate::check!(db.execute_mutation("Property", &mut rec2, 4).is_ok());

        let mut rec3 = Record::with_fields(vec![
            FieldValue::String("C".to_string()),
            FieldValue::String("Val3".to_string()),
        ]);

        // MERGE (exists -> updates)
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 5)
            .is_ok());
        // MERGE (missing -> inserts)
        crate::check!(db
            .execute_mutation("Property", &mut rec3.clone(), 5)
            .is_ok());

        // DELETE
        crate::check!(db
            .execute_mutation("Property", &mut rec3.clone(), 6)
            .is_ok());
        // DELETE fail missing
        crate::check!(db.execute_mutation("Property", &mut rec3, 6).is_err());

        // SEEK (-1), ASSIGN (3), INSERT_TEMPORARY (7)
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), -1)
            .is_ok());
        crate::check!(db
            .execute_mutation("Property", &mut rec3.clone(), -1)
            .is_err());
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 3)
            .is_ok());
        crate::check!(db
            .execute_mutation("Property", &mut rec3.clone(), 7)
            .is_ok());
        crate::check!(db
            .execute_mutation("Property", &mut rec3.clone(), 7)
            .is_err());

        // VALIDATE (8..=11): valid record and null non-nullable column failure
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 8)
            .is_ok());
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 9)
            .is_ok());
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 10)
            .is_ok());
        crate::check!(db
            .execute_mutation("Property", &mut rec1.clone(), 11)
            .is_ok());
        let mut rec_null_pk = Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::String("Val".to_string()),
        ]);
        crate::check!(db
            .execute_mutation("Property", &mut rec_null_pk, 8)
            .is_err());

        // INVALID mode
        crate::check!(db.execute_mutation("Property", &mut rec1, 99).is_err());

        // No primary keys defined (e.g. some internal table)
        db.tables.insert("NoPKTable".to_string(), vec![]);
        let mut rec_nopk = Record::with_fields(vec![FieldValue::String("X".to_string())]);
        crate::check!(db
            .execute_mutation("NoPKTable", &mut rec_nopk.clone(), 1)
            .is_ok());
        crate::check!(db
            .execute_mutation("NoPKTable", &mut rec_nopk.clone(), 8)
            .is_ok());
        crate::check!(db.execute_mutation("NoPKTable", &mut rec_nopk, 2).is_err());
        Ok(())
    }

    #[test]
    fn test_merge_module_sequence_edge_cases() -> Result<()> {
        use crate::database::Record;
        let mut db = LinkedDatabase::new()?;
        let mut module_db = LinkedDatabase::default();

        db.tables.insert(
            "InstallExecuteSequence".to_string(),
            vec![Record::with_fields(vec![
                FieldValue::String("ExistingAction".to_string()),
                FieldValue::Null,
                FieldValue::String("NotAShort".to_string()), // index 2 is NOT a short!
                FieldValue::Null,
            ])],
        );

        module_db.tables.insert(
            "ModuleInstallExecuteSequence".to_string(),
            vec![
                Record::with_fields(vec![
                    FieldValue::String("Action1".to_string()),
                    FieldValue::String("Cond".to_string()),
                    FieldValue::Null,
                    FieldValue::Null,
                ]),
                // Case 1: base_action exists, but its sequence is not a short (covers line 1050)
                Record::with_fields(vec![
                    FieldValue::String("Action2".to_string()),
                    FieldValue::Null,
                    FieldValue::String("ExistingAction".to_string()),
                    FieldValue::Short(1),
                    FieldValue::Null,
                ]),
                // Case 2: base_action does not exist (covers line 1055)
                Record::with_fields(vec![
                    FieldValue::String("Action3".to_string()),
                    FieldValue::Null,
                    FieldValue::String("NonExistentAction".to_string()),
                    FieldValue::Short(1),
                    FieldValue::Null,
                ]),
            ],
        );

        module_db.tables.insert(
            "ModuleConfiguration".to_string(),
            vec![Record::with_fields(vec![
                FieldValue::String("NO_DEFAULT_PARAM".to_string()),
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
            ])],
        );

        let module = MergeModule {
            id: "Mod.Guid".to_string(),
            language: 1033,
            version: "1.0.0.0".to_string(),
            database: module_db,
        };

        crate::check!(db
            .merge_module(&module, "Feature1", "TARGETDIR", &HashMap::new())
            .is_ok());
        Ok(())
    }

    #[test]
    fn test_commit_to_path_roundtrip() -> Result<()> {
        let mut db = LinkedDatabase::default();
        db.summary_info.title = Some("Committed Database".to_string());
        db.summary_info.subject = Some("Subject Product".to_string());
        db.summary_info.author = Some("Subject Author".to_string());
        db.summary_info.rev_number = Some("{11111111-1111-1111-1111-111111111111}".to_string());

        let tmp_path = std::env::temp_dir().join("test_commit_to_path_1.msi");
        db.commit_to_path(&tmp_path)?;

        let pkg = crate::package::Package::open(&tmp_path)?;
        crate::check_eq!(
            pkg.summary_info().title.as_deref(),
            Some("Committed Database")
        );
        crate::check_eq!(pkg.metadata().product_name(), "Subject Product");
        drop(std::fs::remove_file(&tmp_path));

        // Also test fallback defaults when Property and SummaryInfo are empty
        let empty_db = LinkedDatabase::default();
        let tmp_path2 = std::env::temp_dir().join("test_commit_to_path_2.msi");
        empty_db.commit_to_path(&tmp_path2)?;
        let pkg2 = crate::package::Package::open(&tmp_path2)?;
        crate::check_eq!(pkg2.metadata().product_name(), "Unknown Product");
        drop(std::fs::remove_file(&tmp_path2));

        // Test with explicit Property table rows
        let mut prop_db = LinkedDatabase::default();
        prop_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductName".to_string()),
                FieldValue::String("PropProduct".to_string()),
            ]),
        );
        prop_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("Manufacturer".to_string()),
                FieldValue::String("PropMfr".to_string()),
            ]),
        );
        prop_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductCode".to_string()),
                FieldValue::String("{22222222-2222-2222-2222-222222222222}".to_string()),
            ]),
        );
        prop_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductVersion".to_string()),
                FieldValue::String("2.3.4".to_string()),
            ]),
        );
        let tmp_path3 = std::env::temp_dir().join("test_commit_to_path_3.msi");
        prop_db.commit_to_path(&tmp_path3)?;
        let pkg3 = crate::package::Package::open(&tmp_path3)?;
        crate::check_eq!(pkg3.metadata().product_name(), "PropProduct");
        crate::check_eq!(pkg3.metadata().manufacturer(), "PropMfr");
        drop(std::fs::remove_file(&tmp_path3));

        // Cover non-String Property row in to_evaluation_context and Null fields in merge_module
        prop_db.add_record(
            "Property",
            Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
        );
        let eval_ctx = prop_db.to_evaluation_context();
        crate::check_eq!(eval_ctx.get_property("ProductName"), Some("PropProduct"));

        let mut msm_db = LinkedDatabase::default();
        msm_db.set_property_value("ModulePlatform", "x64");
        msm_db.add_record(
            "ModuleInstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::Null,
                FieldValue::Short(100),
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Null,
            ]),
        );
        msm_db.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("CompNullAttr".to_string()),
                FieldValue::Null,
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        let msm_module = MergeModule {
            id: "Mod64.Guid".to_string(),
            language: 1033,
            version: "1.0.0.0".to_string(),
            database: msm_db,
        };
        let mut target_db = LinkedDatabase::default();
        target_db.merge_module(&msm_module, "Feature1", "TARGETDIR", &HashMap::new())?;
        crate::check_eq!(
            crate::error::slice_get(target_db.get_records("Component"), 0)?.get(3),
            Some(&FieldValue::Short(0x0100))
        );

        Ok(())
    }

    /// Verifies `BTreeMap<PrimaryKey, RowId>` indexing and core table row view accessors.
    #[test]
    fn test_primary_key_btree_index_and_core_row_views() -> Result<()> {
        use crate::database::tables::types::{
            ComponentGuid, ComponentName, DirectoryId, FeatureName, FileKey,
        };

        let mut db = Database::default();
        crate::check_eq!(db.primary_key_columns("NonExistentTable").len(), 0);
        crate::check!(db.primary_key_index("NonExistentTable").is_empty());
        crate::check!(db
            .get_record_by_pk("Property", &[FieldValue::String("Missing".to_string())])
            .is_none());

        db.set_property_value("ProductName", "IndexedApp");
        let rec = db
            .get_record_by_pk("Property", &[FieldValue::String("ProductName".to_string())])
            .cloned();
        crate::check_eq!(
            rec.as_ref().and_then(|r| r.get(1)),
            Some(&FieldValue::String("IndexedApp".to_string()))
        );
        crate::check_eq!(db.property_rows().len(), 1);

        db.add_record(
            "Directory",
            DirectoryRow {
                directory: DirectoryId::new("TARGETDIR")?,
                directory_parent: None,
                default_dir: "SourceDir".to_string(),
            }
            .to_record(),
        );
        db.add_record(
            "Component",
            ComponentRow {
                component: ComponentName::new("MainComp")?,
                component_id: Some(ComponentGuid::parse(
                    "{11111111-1111-1111-1111-111111111111}",
                )?),
                directory: DirectoryId::new("TARGETDIR")?,
                attributes: 0,
                condition: None,
                key_path: Some("MainFile".to_string()),
            }
            .to_record(),
        );
        db.add_record(
            "File",
            FileRow {
                file: FileKey::new("MainFile")?,
                component: ComponentName::new("MainComp")?,
                file_name: "app.exe".to_string(),
                file_size: 128,
                version: None,
                language: None,
                attributes: Some(0),
                sequence: 1,
            }
            .to_record(),
        );
        db.add_record(
            "Media",
            MediaRow {
                disk_id: 1,
                last_sequence: 1,
                disk_prompt: None,
                cabinet: Some("#cab1.cab".to_string()),
                volume_label: None,
                source: None,
            }
            .to_record(),
        );
        db.add_record(
            "Feature",
            FeatureRow {
                feature: FeatureName::new("MainFeat")?,
                feature_parent: None,
                title: Some("Title".to_string()),
                description: None,
                display: Some(2),
                level: 1,
                directory: None,
                attributes: 0,
            }
            .to_record(),
        );

        crate::check_eq!(db.directory_rows().len(), 1);
        crate::check_eq!(db.component_rows().len(), 1);
        crate::check_eq!(db.file_rows().len(), 1);
        crate::check_eq!(db.media_rows().len(), 1);
        crate::check_eq!(db.feature_rows().len(), 1);
        Ok(())
    }

    /// Verifies `RegistryRow`, `CustomActionRow`, `SequenceRow`, `DialogRow`, `ControlRow` views and composite PK lookup.
    #[test]
    fn test_config_sequence_and_ui_row_views() -> Result<()> {
        use crate::database::tables::types::ComponentName;

        let mut db = Database::default();
        db.add_record(
            "Registry",
            RegistryRow {
                registry: "Reg1".to_string(),
                root: 2,
                key: r"Software\IndexedApp".to_string(),
                name: Some("InstallDir".to_string()),
                value: Some("[TARGETDIR]".to_string()),
                component: ComponentName::new("MainComp")?,
            }
            .to_record(),
        );
        db.add_record(
            "CustomAction",
            CustomActionRow::new(
                "CA_Init",
                51,
                Some("PROP".to_string()),
                Some("1".to_string()),
            )?
            .to_record(),
        );
        db.add_record(
            "InstallExecuteSequence",
            SequenceRow::new("InstallInitialize", None, Some(1500))?.to_record(),
        );
        db.add_record(
            "Dialog",
            DialogRow {
                dialog: "WelcomeDlg".to_string(),
                h_centering: 50,
                v_centering: 50,
                width: 370,
                height: 270,
                attributes: 3,
                title: None,
                control_first: "Next".to_string(),
                control_default: None,
                control_cancel: None,
            }
            .to_record(),
        );
        db.add_record(
            "Control",
            ControlRow::new("WelcomeDlg", "Next", "PushButton", (236, 243, 56, 17))?.to_record(),
        );

        crate::check_eq!(db.registry_rows().len(), 1);
        crate::check_eq!(db.custom_action_rows().len(), 1);
        crate::check_eq!(db.sequence_rows("InstallExecuteSequence").len(), 1);
        crate::check_eq!(db.dialog_rows().len(), 1);
        crate::check_eq!(db.control_rows().len(), 1);
        crate::check_eq!(
            db.find_row_id_by_pk(
                "Control",
                &[
                    FieldValue::String("WelcomeDlg".to_string()),
                    FieldValue::String("Next".to_string()),
                ]
            ),
            Some(0)
        );

        db.set_property_value("INSTALLDIR", "C:\\App");
        crate::check_eq!(db.get_property_value("INSTALLDIR"), Some("C:\\App"));
        db.set_property_value("OTHER_PROP", "Keep");
        db.set_property_value("INSTALLDIR", "C:\\Updated");
        crate::check_eq!(db.get_property_value("INSTALLDIR"), Some("C:\\Updated"));
        db.add_record(
            "Property",
            Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
        );
        db.set_property_value("INSTALLDIR", "");
        crate::check_eq!(db.get_property_value("INSTALLDIR"), None);
        crate::check_eq!(db.get_property_value("OTHER_PROP"), Some("Keep"));

        for tbl in ["Binary", "Icon"] {
            let r1 = Record::with_fields(vec![
                FieldValue::String("Key1".to_string()),
                FieldValue::String("DataA".to_string()),
            ]);
            let r2 = Record::with_fields(vec![
                FieldValue::String("Key1".to_string()),
                FieldValue::String("DataB".to_string()),
            ]);
            db.add_or_merge_record(tbl, r1)?;
            db.add_or_merge_record(tbl, r2)?;
        }
        Ok(())
    }

    /// Verifies `get_string_field`, `get_int_field`, `get_primary_keys`, sequence PK checks, and `MergeModule` sequence tables.
    #[test]
    fn test_field_accessors_primary_keys_and_merge_sequences() -> Result<()> {
        let mut db = Database::new()?;
        let rec = Record::with_fields(vec![
            FieldValue::String("str".to_string()),
            FieldValue::Short(12),
            FieldValue::Long(345),
            FieldValue::Null,
        ]);
        crate::check_eq!(db.get_string_field(&rec, 0), Some("str"));
        crate::check_eq!(db.get_string_field(&rec, 1), None);
        crate::check_eq!(db.get_int_field(&rec, 1), Some(12));
        crate::check_eq!(db.get_int_field(&rec, 2), Some(345));
        crate::check_eq!(db.get_int_field(&rec, 3), None);
        crate::check_eq!(
            db.get_primary_keys("Property"),
            vec!["Property".to_string()]
        );
        crate::check_eq!(db.get_primary_keys("NonExistentTable").len(), 0);

        let seq_a =
            SequenceRow::new("CustomSeq", Some("CondA".to_string()), Some(100))?.to_record();
        let seq_b =
            SequenceRow::new("CustomSeq", Some("CondB".to_string()), Some(101))?.to_record();
        db.add_or_merge_record("InstallExecuteSequence", seq_a.clone())?;
        db.add_or_merge_record("InstallExecuteSequence", seq_a)?;
        db.add_or_merge_record("InstallExecuteSequence", seq_b)?;
        crate::check_eq!(db.sequence_rows("InstallExecuteSequence").len(), 2);

        let temp_rec = Record::with_fields(vec![FieldValue::String("Member1".to_string())]);
        db.add_or_merge_record("_TempUncataloged", temp_rec.clone())?;
        db.add_or_merge_record("_TempUncataloged", temp_rec)?;
        crate::check_eq!(db.get_records("_TempUncataloged").len(), 1);

        let mut x86_db = Database::new()?;
        x86_db.set_property_value("Platform", "x86");
        let mut x86_mod_db = Database::new()?;
        x86_mod_db.set_property_value("ModulePlatform", "x86");
        let x86_msm = MergeModule::from_database(x86_mod_db);
        x86_db.merge_module(&x86_msm, "MainFeature", "TARGETDIR", &HashMap::new())?;

        db.set_property_value("Platform", "arm64");
        db.add_record(
            "InstallUISequence",
            SequenceRow::new("CostFinalize", None, Some(1000))?.to_record(),
        );
        let mut mod_db = Database::new()?;
        mod_db.set_property_value("ModulePlatform", "arm64");
        mod_db.add_record(
            "ModuleSignature",
            Record::with_fields(vec![
                FieldValue::String("Mod.11111111_2222_3333_4444_555555555555".to_string()),
                FieldValue::Short(1033),
                FieldValue::String("1.0.0".to_string()),
            ]),
        );
        for seq_tbl in [
            "ModuleInstallUISequence",
            "ModuleAdminExecuteSequence",
            "ModuleAdminUISequence",
            "ModuleAdvtExecuteSequence",
            "ModuleAdvtUISequence",
        ] {
            mod_db.add_record(
                seq_tbl,
                Record::with_fields(vec![
                    FieldValue::String("ModAct".to_string()),
                    FieldValue::Short(500),
                    FieldValue::String("CostFinalize".to_string()),
                    FieldValue::Short(0),
                    FieldValue::Null,
                ]),
            );
        }
        let msm = MergeModule::from_database(mod_db);
        db.merge_module(&msm, "MainFeature", "TARGETDIR", &HashMap::new())?;
        let ui_rows = db.sequence_rows("InstallUISequence");
        crate::check!(ui_rows.iter().any(|r| r.sequence == Some(999)));
        Ok(())
    }
}
