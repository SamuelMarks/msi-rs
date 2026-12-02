//! Core packaging tables for Windows Installer database.
//!
//! Implements schemas and strongly-typed rows for:
//! - `Component`
//! - `Feature`
//! - `FeatureComponents`
//! - `Directory`
//! - `File`
//! - `FileHash`
//! - `Media`
//! - `Property`
//! - `Binary`
//! - `Font`
//! - `PatchPackage`
//! - `ModuleConfiguration`
//! - `ModuleSubstitution`
//! - `ModuleIgnoreModularization`
//! - `ModuleSignature`
//! - `ModuleComponents`
//! - `ModuleDependency`
//! - `ModuleExclusion`

use crate::database::catalogs::TableSchema;
use crate::database::column::{ColumnDef, DataType};
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::types::{
    ComponentGuid, ComponentName, DirectoryId, FeatureName, FileKey, PropertyName,
};
use crate::error::{MsiError, Result};

/// Bit flags for `Component.Attributes`.
pub mod component_attributes {
    /// Component cannot be run from source (`0x0001`).
    pub const LOCAL_ONLY: i16 = 0x0001;
    /// Component can only be run from source (`0x0002`).
    pub const SOURCE_ONLY: i16 = 0x0002;
    /// Component can be run locally or from source (`0x0004`).
    pub const OPTIONAL: i16 = 0x0004;
    /// Key path is an entry in the Registry table (`0x0010`).
    pub const REGISTRY_KEY_PATH: i16 = 0x0010;
    /// Component shares DLL reference count (`0x0020`).
    pub const SHARED_DLL_REF_COUNT: i16 = 0x0020;
    /// Component is not removed upon uninstall (`0x0040`).
    pub const PERMANENT: i16 = 0x0040;
    /// Never overwrite an existing keypath file (`0x0080`).
    pub const NEVER_OVERWRITE: i16 = 0x0080;
    /// Component is a 64-bit component (`0x0100`).
    pub const BIT_64: i16 = 0x0100;
}

/// Bit flags for `Feature.Attributes`.
pub mod feature_attributes {
    /// Favor installing locally (`0x0001`).
    pub const FAVOR_LOCAL: i16 = 0x0001;
    /// Favor installing from source (`0x0002`).
    pub const FAVOR_SOURCE: i16 = 0x0002;
    /// Follow parent feature installation state (`0x0004`).
    pub const FOLLOW_PARENT: i16 = 0x0004;
    /// Feature favors advertise state (`0x0008`).
    pub const FAVOR_ADVERTISE: i16 = 0x0008;
    /// Disallow absent state (`0x0010`).
    pub const DISALLOW_ABSENT: i16 = 0x0010;
    /// Expand feature in `SelectionTree` UI (`0x0020`).
    pub const EXPAND: i16 = 0x0020;
}

/// Bit flags for `File.Attributes`.
pub mod file_attributes {
    /// Read-only file (`0x0001`).
    pub const READ_ONLY: i16 = 0x0001;
    /// Hidden file (`0x0002`).
    pub const HIDDEN: i16 = 0x0002;
    /// System file (`0x0004`).
    pub const SYSTEM: i16 = 0x0004;
    /// Vital file (installer fails if installation fails) (`0x0200`).
    pub const VITAL: i16 = 0x0200;
    /// File contains valid checksum (`0x0400`).
    pub const CHECKSUM: i16 = 0x0400;
    /// File added by patch (`0x1000`).
    pub const PATCH_ADDED: i16 = 0x1000;
    /// Non-compressed file (`0x2000`).
    pub const NON_COMPRESSED: i16 = 0x2000;
    /// Compressed file inside cabinet (`0x4000`).
    pub const COMPRESSED: i16 = 0x4000;
}

/// Row in the `Component` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentRow {
    /// Primary key identifying the component.
    pub component: ComponentName,
    /// Component GUID (nullable).
    pub component_id: Option<ComponentGuid>,
    /// Foreign key into Directory table.
    pub directory: DirectoryId,
    /// Component attribute flags.
    pub attributes: i16,
    /// Conditional execution expression.
    pub condition: Option<String>,
    /// Key path identifier (File, Registry, or `ODBCDataSource`).
    pub key_path: Option<String>,
}

impl ComponentRow {
    /// Returns strongly-typed [`crate::database::tables::ComponentAttributes`] for this component.
    ///
    /// # Returns
    ///
    /// [`crate::database::tables::ComponentAttributes`] wrapping `self.attributes`.
    #[must_use]
    pub const fn typed_attributes(&self) -> crate::database::tables::ComponentAttributes {
        crate::database::tables::ComponentAttributes::from_bits_retain(self.attributes)
    }

    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.component.as_str().to_string()),
            self.component_id.as_ref().map_or(FieldValue::Null, |g| {
                FieldValue::String(g.as_str().to_string())
            }),
            FieldValue::String(self.directory.as_str().to_string()),
            FieldValue::Short(self.attributes),
            self.condition
                .as_ref()
                .map_or(FieldValue::Null, |c| FieldValue::String(c.clone())),
            self.key_path
                .as_ref()
                .map_or(FieldValue::Null, |k| FieldValue::String(k.clone())),
        ])
    }

    /// Parses a [`ComponentRow`] from a generic [`Record`].
    ///
    /// # Arguments
    ///
    /// * `rec` - The generic record.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] or [`MsiError::RecordLengthMismatch`] on invalid record.
    ///
    /// # Returns
    ///
    /// Parsed [`ComponentRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 6 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 6,
                actual: rec.len(),
            });
        }

        let component = match rec.get(0) {
            Some(FieldValue::String(s)) => ComponentName::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "Component.Component".to_string(),
                    reason: "missing or invalid Component primary key".to_string(),
                });
            }
        };

        let component_id = match rec.get(1) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(ComponentGuid::parse(s.as_str())?),
            _ => None,
        };

        let directory = match rec.get(2) {
            Some(FieldValue::String(s)) => DirectoryId::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "Component.Directory_".to_string(),
                    reason: "missing or invalid Directory_".to_string(),
                });
            }
        };

        let attributes = match rec.get(3) {
            Some(FieldValue::Short(a)) => *a,
            _ => 0,
        };

        let condition = match rec.get(4) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let key_path = match rec.get(5) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        Ok(Self {
            component,
            component_id,
            directory,
            attributes,
            condition,
            key_path,
        })
    }
}

/// Creates the official MSI SDK schema for the `Component` table.
///
/// # Returns
///
/// [`TableSchema`] for `Component`.
#[must_use]
pub fn component_schema() -> TableSchema {
    TableSchema::new("Component")
        .with_column(ColumnDef::new("Component", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("ComponentId", DataType::String { max_len: 38 }).nullable())
        .with_column(ColumnDef::new(
            "Directory_",
            DataType::String { max_len: 72 },
        ))
        .with_column(ColumnDef::new("Attributes", DataType::Short))
        .with_column(ColumnDef::new("Condition", DataType::String { max_len: 0 }).nullable())
        .with_column(ColumnDef::new("KeyPath", DataType::String { max_len: 72 }).nullable())
}

/// Row in the `Feature` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureRow {
    /// Primary key identifying the feature.
    pub feature: FeatureName,
    /// Parent feature identifier (nullable).
    pub feature_parent: Option<FeatureName>,
    /// Display title for the feature (nullable, localizable).
    pub title: Option<String>,
    /// Long description of the feature (nullable, localizable).
    pub description: Option<String>,
    /// Display order / state numeric value.
    pub display: Option<i16>,
    /// Installation level threshold.
    pub level: i16,
    /// Directory associated with this feature (nullable).
    pub directory: Option<DirectoryId>,
    /// Attribute flags.
    pub attributes: i16,
}

impl FeatureRow {
    /// Returns strongly-typed [`crate::database::tables::FeatureAttributes`] for this feature.
    ///
    /// # Returns
    ///
    /// [`crate::database::tables::FeatureAttributes`] wrapping `self.attributes`.
    #[must_use]
    pub const fn typed_attributes(&self) -> crate::database::tables::FeatureAttributes {
        crate::database::tables::FeatureAttributes::from_bits_retain(self.attributes)
    }

    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.feature.as_str().to_string()),
            self.feature_parent.as_ref().map_or(FieldValue::Null, |p| {
                FieldValue::String(p.as_str().to_string())
            }),
            self.title
                .as_ref()
                .map_or(FieldValue::Null, |t| FieldValue::String(t.clone())),
            self.description
                .as_ref()
                .map_or(FieldValue::Null, |d| FieldValue::String(d.clone())),
            self.display.map_or(FieldValue::Null, FieldValue::Short),
            FieldValue::Short(self.level),
            self.directory.as_ref().map_or(FieldValue::Null, |d| {
                FieldValue::String(d.as_str().to_string())
            }),
            FieldValue::Short(self.attributes),
        ])
    }

    /// Parses a [`FeatureRow`] from a generic [`Record`].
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
    /// Parsed [`FeatureRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 8 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 8,
                actual: rec.len(),
            });
        }

        let feature = match rec.get(0) {
            Some(FieldValue::String(s)) => FeatureName::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "Feature.Feature".to_string(),
                    reason: "missing Feature primary key".to_string(),
                });
            }
        };

        let feature_parent = match rec.get(1) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(FeatureName::new(s.as_str())?),
            _ => None,
        };

        let title = match rec.get(2) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let description = match rec.get(3) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let display = match rec.get(4) {
            Some(FieldValue::Short(d)) => Some(*d),
            _ => None,
        };

        let level = match rec.get(5) {
            Some(FieldValue::Short(l)) => *l,
            _ => 1,
        };

        let directory = match rec.get(6) {
            Some(FieldValue::String(s)) if !s.is_empty() => DirectoryId::new(s.as_str()).ok(),
            _ => None,
        };

        let attributes = match rec.get(7) {
            Some(FieldValue::Short(a)) => *a,
            _ => 0,
        };

        Ok(Self {
            feature,
            feature_parent,
            title,
            description,
            display,
            level,
            directory,
            attributes,
        })
    }
}

/// Creates the official MSI SDK schema for the `Feature` table.
///
/// # Returns
///
/// [`TableSchema`] for `Feature`.
#[must_use]
pub fn feature_schema() -> TableSchema {
    TableSchema::new("Feature")
        .with_column(ColumnDef::new("Feature", DataType::String { max_len: 38 }).primary_key())
        .with_column(ColumnDef::new("Feature_Parent", DataType::String { max_len: 38 }).nullable())
        .with_column(
            ColumnDef::new("Title", DataType::String { max_len: 64 })
                .nullable()
                .localizable(),
        )
        .with_column(
            ColumnDef::new("Description", DataType::String { max_len: 255 })
                .nullable()
                .localizable(),
        )
        .with_column(ColumnDef::new("Display", DataType::Short).nullable())
        .with_column(ColumnDef::new("Level", DataType::Short))
        .with_column(ColumnDef::new("Directory_", DataType::String { max_len: 72 }).nullable())
        .with_column(ColumnDef::new("Attributes", DataType::Short))
}

/// Row in the `FeatureComponents` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureComponentsRow {
    /// Foreign key to Feature table.
    pub feature: FeatureName,
    /// Foreign key to Component table.
    pub component: ComponentName,
}

impl FeatureComponentsRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.feature.as_str().to_string()),
            FieldValue::String(self.component.as_str().to_string()),
        ])
    }

    /// Parses a [`FeatureComponentsRow`] from a generic [`Record`].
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
    /// Parsed [`FeatureComponentsRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 2 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 2,
                actual: rec.len(),
            });
        }

        let feature = match rec.get(0) {
            Some(FieldValue::String(s)) => FeatureName::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "FeatureComponents.Feature_".to_string(),
                    reason: "missing Feature_".to_string(),
                });
            }
        };

        let component = match rec.get(1) {
            Some(FieldValue::String(s)) => ComponentName::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "FeatureComponents.Component_".to_string(),
                    reason: "missing Component_".to_string(),
                });
            }
        };

        Ok(Self { feature, component })
    }
}

/// Creates the official MSI SDK schema for the `FeatureComponents` table.
///
/// # Returns
///
/// [`TableSchema`] for `FeatureComponents`.
#[must_use]
pub fn feature_components_schema() -> TableSchema {
    TableSchema::new("FeatureComponents")
        .with_column(ColumnDef::new("Feature_", DataType::String { max_len: 38 }).primary_key())
        .with_column(ColumnDef::new("Component_", DataType::String { max_len: 72 }).primary_key())
}

/// Row in the `Directory` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryRow {
    /// Primary key identifier of directory.
    pub directory: DirectoryId,
    /// Parent directory identifier (nullable).
    pub directory_parent: Option<DirectoryId>,
    /// Default directory specification (localizable, e.g. `.:PROGRAMF|Program Files`).
    pub default_dir: String,
}

impl DirectoryRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.directory.as_str().to_string()),
            self.directory_parent
                .as_ref()
                .map_or(FieldValue::Null, |p| {
                    FieldValue::String(p.as_str().to_string())
                }),
            FieldValue::String(self.default_dir.clone()),
        ])
    }

    /// Parses a [`DirectoryRow`] from a generic [`Record`].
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
    /// Parsed [`DirectoryRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 3 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 3,
                actual: rec.len(),
            });
        }

        let directory = match rec.get(0) {
            Some(FieldValue::String(s)) => DirectoryId::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "Directory.Directory".to_string(),
                    reason: "missing Directory primary key".to_string(),
                });
            }
        };

        let directory_parent = match rec.get(1) {
            Some(FieldValue::String(s)) if !s.is_empty() => DirectoryId::new(s.as_str()).ok(),
            _ => None,
        };

        let default_dir = match rec.get(2) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => ".".to_string(),
        };

        Ok(Self {
            directory,
            directory_parent,
            default_dir,
        })
    }
}

/// Creates the official MSI SDK schema for the `Directory` table.
///
/// # Returns
///
/// [`TableSchema`] for `Directory`.
#[must_use]
pub fn directory_schema() -> TableSchema {
    TableSchema::new("Directory")
        .with_column(ColumnDef::new("Directory", DataType::String { max_len: 72 }).primary_key())
        .with_column(
            ColumnDef::new("Directory_Parent", DataType::String { max_len: 72 }).nullable(),
        )
        .with_column(ColumnDef::new("DefaultDir", DataType::String { max_len: 255 }).localizable())
}

/// Row in the `File` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    /// Primary key identifying this file.
    pub file: FileKey,
    /// Foreign key to Component table.
    pub component: ComponentName,
    /// Short/long filename (e.g. `FILE.TXT|File.txt`).
    pub file_name: String,
    /// Uncompressed file size in bytes.
    pub file_size: i32,
    /// File version string (nullable).
    pub version: Option<String>,
    /// Language ID or comma-separated list of IDs (nullable).
    pub language: Option<String>,
    /// File attribute flags (nullable).
    pub attributes: Option<i16>,
    /// Sequence number of the file in the installation media.
    pub sequence: i16,
}

impl FileRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.file.as_str().to_string()),
            FieldValue::String(self.component.as_str().to_string()),
            FieldValue::String(self.file_name.clone()),
            FieldValue::Long(self.file_size),
            self.version
                .as_ref()
                .map_or(FieldValue::Null, |v| FieldValue::String(v.clone())),
            self.language
                .as_ref()
                .map_or(FieldValue::Null, |l| FieldValue::String(l.clone())),
            self.attributes.map_or(FieldValue::Null, FieldValue::Short),
            FieldValue::Short(self.sequence),
        ])
    }

    /// Parses a [`FileRow`] from a generic [`Record`].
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
    /// Parsed [`FileRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 8 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 8,
                actual: rec.len(),
            });
        }

        let file = match rec.get(0) {
            Some(FieldValue::String(s)) => FileKey::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "File.File".to_string(),
                    reason: "missing File primary key".to_string(),
                });
            }
        };

        let component = match rec.get(1) {
            Some(FieldValue::String(s)) => ComponentName::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "File.Component_".to_string(),
                    reason: "missing Component_".to_string(),
                });
            }
        };

        let file_name = match rec.get(2) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "File.FileName".to_string(),
                    reason: "missing FileName".to_string(),
                });
            }
        };

        let file_size = match rec.get(3) {
            Some(FieldValue::Long(sz)) => *sz,
            _ => 0,
        };

        let version = match rec.get(4) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let language = match rec.get(5) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let attributes = match rec.get(6) {
            Some(FieldValue::Short(a)) => Some(*a),
            _ => None,
        };

        let sequence = match rec.get(7) {
            Some(FieldValue::Short(s)) => *s,
            _ => 1,
        };

        Ok(Self {
            file,
            component,
            file_name,
            file_size,
            version,
            language,
            attributes,
            sequence,
        })
    }
}

/// Creates the official MSI SDK schema for the `File` table.
///
/// # Returns
///
/// [`TableSchema`] for `File`.
#[must_use]
pub fn file_schema() -> TableSchema {
    TableSchema::new("File")
        .with_column(ColumnDef::new("File", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new(
            "Component_",
            DataType::String { max_len: 72 },
        ))
        .with_column(ColumnDef::new("FileName", DataType::String { max_len: 255 }).localizable())
        .with_column(ColumnDef::new("FileSize", DataType::Long))
        .with_column(ColumnDef::new("Version", DataType::String { max_len: 72 }).nullable())
        .with_column(ColumnDef::new("Language", DataType::String { max_len: 20 }).nullable())
        .with_column(ColumnDef::new("Attributes", DataType::Short).nullable())
        .with_column(ColumnDef::new("Sequence", DataType::Short))
}

/// Row in the `FileHash` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHashRow {
    /// Foreign key to File table.
    pub file: FileKey,
    /// Hash options bitmask (must be 0 in standard MSI).
    pub options: i16,
    /// MD5 hash part 1 (lower 32 bits).
    pub hash_part1: i32,
    /// MD5 hash part 2.
    pub hash_part2: i32,
    /// MD5 hash part 3.
    pub hash_part3: i32,
    /// MD5 hash part 4 (upper 32 bits).
    pub hash_part4: i32,
}

impl FileHashRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.file.as_str().to_string()),
            FieldValue::Short(self.options),
            FieldValue::Long(self.hash_part1),
            FieldValue::Long(self.hash_part2),
            FieldValue::Long(self.hash_part3),
            FieldValue::Long(self.hash_part4),
        ])
    }

    /// Parses a [`FileHashRow`] from a generic [`Record`].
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
    /// Parsed [`FileHashRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 6 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 6,
                actual: rec.len(),
            });
        }

        let file = match rec.get(0) {
            Some(FieldValue::String(s)) => FileKey::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "FileHash.File_".to_string(),
                    reason: "missing File_ foreign key".to_string(),
                });
            }
        };

        let options = match rec.get(1) {
            Some(FieldValue::Short(o)) => *o,
            _ => 0,
        };

        let hash_part1 = match rec.get(2) {
            Some(FieldValue::Long(h)) => *h,
            _ => 0,
        };

        let hash_part2 = match rec.get(3) {
            Some(FieldValue::Long(h)) => *h,
            _ => 0,
        };

        let hash_part3 = match rec.get(4) {
            Some(FieldValue::Long(h)) => *h,
            _ => 0,
        };

        let hash_part4 = match rec.get(5) {
            Some(FieldValue::Long(h)) => *h,
            _ => 0,
        };

        Ok(Self {
            file,
            options,
            hash_part1,
            hash_part2,
            hash_part3,
            hash_part4,
        })
    }
}

/// Creates the official MSI SDK schema for the `MsiFileHash` table.
///
/// # Returns
///
/// [`TableSchema`] for `MsiFileHash`.
#[must_use]
pub fn file_hash_schema() -> TableSchema {
    TableSchema::new("MsiFileHash")
        .with_column(ColumnDef::new("File_", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Options", DataType::Short))
        .with_column(ColumnDef::new("HashPart1", DataType::Long))
        .with_column(ColumnDef::new("HashPart2", DataType::Long))
        .with_column(ColumnDef::new("HashPart3", DataType::Long))
        .with_column(ColumnDef::new("HashPart4", DataType::Long))
}

/// Row in the `Media` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaRow {
    /// Disk identifier (primary key).
    pub disk_id: i16,
    /// Last sequence number of file on this disk.
    pub last_sequence: i32,
    /// Disk prompt displayed to user during multi-disk prompt (nullable).
    pub disk_prompt: Option<String>,
    /// Cabinet name containing files (e.g. `#cab1.cab` or `Data1.cab`, nullable).
    pub cabinet: Option<String>,
    /// Volume label of the disk (nullable).
    pub volume_label: Option<String>,
    /// Source property path (nullable).
    pub source: Option<String>,
}

impl MediaRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::Short(self.disk_id),
            FieldValue::Long(self.last_sequence),
            self.disk_prompt
                .as_ref()
                .map_or(FieldValue::Null, |p| FieldValue::String(p.clone())),
            self.cabinet
                .as_ref()
                .map_or(FieldValue::Null, |c| FieldValue::String(c.clone())),
            self.volume_label
                .as_ref()
                .map_or(FieldValue::Null, |v| FieldValue::String(v.clone())),
            self.source
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
        ])
    }

    /// Parses a [`MediaRow`] from a generic [`Record`].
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
    /// Parsed [`MediaRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 6 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 6,
                actual: rec.len(),
            });
        }

        let disk_id = match rec.get(0) {
            Some(FieldValue::Short(id)) => *id,
            _ => {
                return Err(MsiError::Validation {
                    element: "Media.DiskId".to_string(),
                    reason: "missing DiskId primary key".to_string(),
                });
            }
        };

        let last_sequence = match rec.get(1) {
            Some(FieldValue::Long(seq)) => *seq,
            _ => 0,
        };

        let disk_prompt = match rec.get(2) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let cabinet = match rec.get(3) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let volume_label = match rec.get(4) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let source = match rec.get(5) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        Ok(Self {
            disk_id,
            last_sequence,
            disk_prompt,
            cabinet,
            volume_label,
            source,
        })
    }
}

/// Creates the official MSI SDK schema for the `Media` table.
///
/// # Returns
///
/// [`TableSchema`] for `Media`.
#[must_use]
pub fn media_schema() -> TableSchema {
    TableSchema::new("Media")
        .with_column(ColumnDef::new("DiskId", DataType::Short).primary_key())
        .with_column(ColumnDef::new("LastSequence", DataType::Long))
        .with_column(
            ColumnDef::new("DiskPrompt", DataType::String { max_len: 64 })
                .nullable()
                .localizable(),
        )
        .with_column(ColumnDef::new("Cabinet", DataType::String { max_len: 255 }).nullable())
        .with_column(ColumnDef::new("VolumeLabel", DataType::String { max_len: 32 }).nullable())
        .with_column(ColumnDef::new("Source", DataType::String { max_len: 72 }).nullable())
}

/// Row in the `Property` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyRow {
    /// Property identifier (primary key).
    pub property: PropertyName,
    /// Property string value.
    pub value: String,
}

impl PropertyRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.property.as_str().to_string()),
            FieldValue::String(self.value.clone()),
        ])
    }

    /// Parses a [`PropertyRow`] from a generic [`Record`].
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
    /// Parsed [`PropertyRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 2 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 2,
                actual: rec.len(),
            });
        }

        let property = match rec.get(0) {
            Some(FieldValue::String(s)) => PropertyName::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "Property.Property".to_string(),
                    reason: "missing Property primary key".to_string(),
                });
            }
        };

        let value = match rec.get(1) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => String::new(),
        };

        Ok(Self { property, value })
    }
}

/// Creates the official MSI SDK schema for the `Property` table.
///
/// # Returns
///
/// [`TableSchema`] for `Property`.
#[must_use]
pub fn property_schema() -> TableSchema {
    TableSchema::new("Property")
        .with_column(ColumnDef::new("Property", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 0 }).localizable())
}

/// Row in the `Binary` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryRow {
    /// Binary stream identifier (primary key).
    pub name: String,
    /// Stream identifier pointing to raw binary data in the string pool / stream catalog.
    pub data: crate::database::tables::types::StringPoolId,
}

impl BinaryRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.name.clone()),
            FieldValue::Stream(self.data),
        ])
    }

    /// Parses a [`BinaryRow`] from a generic [`Record`].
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
    /// Parsed [`BinaryRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 2 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 2,
                actual: rec.len(),
            });
        }

        let name = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "Binary.Name".to_string(),
                    reason: "missing Name primary key".to_string(),
                });
            }
        };

        let data = match rec.get(1) {
            Some(FieldValue::Stream(id)) => *id,
            _ => crate::database::tables::types::StringPoolId::new(0),
        };

        Ok(Self { name, data })
    }
}

/// Creates the official MSI SDK schema for the `Binary` table.
///
/// # Returns
///
/// [`TableSchema`] for `Binary`.
#[must_use]
pub fn binary_schema() -> TableSchema {
    TableSchema::new("Binary")
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Data", DataType::Stream))
}

/// Creates the Windows Installer virtual table schema for `_Streams`.
///
/// # Returns
///
/// [`TableSchema`] for `_Streams` (`Name` primary key string, `Data` binary stream).
#[must_use]
pub fn streams_schema() -> TableSchema {
    TableSchema::new("_Streams")
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 62 }).primary_key())
        .with_column(ColumnDef::new("Data", DataType::Stream))
}

/// Creates the Windows Installer virtual table schema for `_Storages`.
///
/// # Returns
///
/// [`TableSchema`] for `_Storages` (`Name` primary key string, `Data` binary stream).
#[must_use]
pub fn storages_schema() -> TableSchema {
    TableSchema::new("_Storages")
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 62 }).primary_key())
        .with_column(ColumnDef::new("Data", DataType::Stream))
}

/// Row in the `Font` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontRow {
    /// Foreign key to File table (primary key).
    pub file: FileKey,
    /// Registered font title description.
    pub font_title: Option<String>,
}

impl FontRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.file.as_str().to_string()),
            self.font_title
                .as_ref()
                .map_or(FieldValue::Null, |t| FieldValue::String(t.clone())),
        ])
    }

    /// Parses a [`FontRow`] from a generic [`Record`].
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
    /// Parsed [`FontRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 2 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 2,
                actual: rec.len(),
            });
        }

        let file = match rec.get(0) {
            Some(FieldValue::String(s)) => FileKey::new(s.as_str())?,
            _ => {
                return Err(MsiError::Validation {
                    element: "Font.File_".to_string(),
                    reason: "missing File_ primary key".to_string(),
                });
            }
        };

        let font_title = match rec.get(1) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        Ok(Self { file, font_title })
    }
}

/// Creates the official MSI SDK schema for the `Font` table.
///
/// # Returns
///
/// [`TableSchema`] for `Font`.
#[must_use]
pub fn font_schema() -> TableSchema {
    TableSchema::new("Font")
        .with_column(ColumnDef::new("File_", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("FontTitle", DataType::String { max_len: 128 }).nullable())
}

/// Row in the `PatchPackage` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchPackageRow {
    /// Unique identifier for the patch (primary key).
    pub patch_id: String,
    /// `DiskId` in Media table identifying the disk containing the patch (primary key).
    pub media: i16,
}

impl PatchPackageRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.patch_id.clone()),
            FieldValue::Short(self.media),
        ])
    }

    /// Parses a [`PatchPackageRow`] from a generic [`Record`].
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
    /// Parsed [`PatchPackageRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 2 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 2,
                actual: rec.len(),
            });
        }

        let patch_id = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "PatchPackage.PatchId".to_string(),
                    reason: "missing PatchId primary key".to_string(),
                });
            }
        };

        let media = match rec.get(1) {
            Some(FieldValue::Short(m)) => *m,
            _ => 1,
        };

        Ok(Self { patch_id, media })
    }
}

/// Creates the official MSI SDK schema for the `PatchPackage` table.
///
/// # Returns
///
/// [`TableSchema`] for `PatchPackage`.
#[must_use]
pub fn patch_package_schema() -> TableSchema {
    TableSchema::new("PatchPackage")
        .with_column(ColumnDef::new("PatchId", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Media_", DataType::Short).primary_key())
}

/// Row in the `ModuleConfiguration` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleConfigurationRow {
    /// Name of the configurable parameter (primary key).
    pub name: String,
    /// Format type enumeration (integer code).
    pub format: i32,
    /// Type descriptor for the configurable item.
    pub type_: Option<String>,
    /// Context data for custom configuration.
    pub context_data: Option<String>,
    /// Default value for parameter.
    pub default_value: Option<String>,
    /// Attribute bitmask flags.
    pub attributes: Option<i32>,
    /// User-visible display name.
    pub display_name: Option<String>,
    /// Description of the configuration parameter.
    pub description: Option<String>,
    /// Help keyword identifier.
    pub help_keyword: Option<String>,
}

impl ModuleConfigurationRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.name.clone()),
            FieldValue::Long(self.format),
            self.type_
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
            self.context_data
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
            self.default_value
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
            self.attributes.map_or(FieldValue::Null, FieldValue::Long),
            self.display_name
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
            self.description
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
            self.help_keyword
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
        ])
    }

    /// Parses a [`ModuleConfigurationRow`] from a generic [`Record`].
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
    /// Parsed [`ModuleConfigurationRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 2 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 2,
                actual: rec.len(),
            });
        }

        let name = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleConfiguration.Name".to_string(),
                    reason: "missing Name primary key".to_string(),
                });
            }
        };

        let format = match rec.get(1) {
            Some(FieldValue::Long(f)) => *f,
            _ => 0,
        };

        let type_ = match rec.get(2) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let context_data = match rec.get(3) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let default_value = match rec.get(4) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let attributes = match rec.get(5) {
            Some(FieldValue::Long(a)) => Some(*a),
            _ => None,
        };

        let display_name = match rec.get(6) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let description = match rec.get(7) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let help_keyword = match rec.get(8) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        Ok(Self {
            name,
            format,
            type_,
            context_data,
            default_value,
            attributes,
            display_name,
            description,
            help_keyword,
        })
    }
}

/// Creates official schema for `ModuleConfiguration` table.
///
/// # Returns
///
/// [`TableSchema`] for `ModuleConfiguration`.
#[must_use]
pub fn module_configuration_schema() -> TableSchema {
    TableSchema::new("ModuleConfiguration")
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Format", DataType::Long))
        .with_column(ColumnDef::new("Type", DataType::String { max_len: 64 }).nullable())
        .with_column(ColumnDef::new("ContextData", DataType::String { max_len: 255 }).nullable())
        .with_column(ColumnDef::new("DefaultValue", DataType::String { max_len: 255 }).nullable())
        .with_column(ColumnDef::new("Attributes", DataType::Long).nullable())
        .with_column(
            ColumnDef::new("DisplayName", DataType::String { max_len: 128 })
                .nullable()
                .localizable(),
        )
        .with_column(
            ColumnDef::new("Description", DataType::String { max_len: 255 })
                .nullable()
                .localizable(),
        )
        .with_column(ColumnDef::new("HelpKeyword", DataType::String { max_len: 32 }).nullable())
}

/// Row in the `ModuleSubstitution` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSubstitutionRow {
    /// Target database table name (primary key).
    pub table: String,
    /// Primary key value of target row (primary key).
    pub row: String,
    /// Target column name (primary key).
    pub column: String,
    /// Substitution template string value.
    pub value: Option<String>,
}

impl ModuleSubstitutionRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.table.clone()),
            FieldValue::String(self.row.clone()),
            FieldValue::String(self.column.clone()),
            self.value
                .as_ref()
                .map_or(FieldValue::Null, |s| FieldValue::String(s.clone())),
        ])
    }

    /// Parses a [`ModuleSubstitutionRow`] from a generic [`Record`].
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
    /// Parsed [`ModuleSubstitutionRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 3 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 3,
                actual: rec.len(),
            });
        }

        let table = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleSubstitution.Table".to_string(),
                    reason: "missing Table primary key".to_string(),
                });
            }
        };

        let row = match rec.get(1) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleSubstitution.Row".to_string(),
                    reason: "missing Row primary key".to_string(),
                });
            }
        };

        let column = match rec.get(2) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleSubstitution.Column".to_string(),
                    reason: "missing Column primary key".to_string(),
                });
            }
        };

        let value = match rec.get(3) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        Ok(Self {
            table,
            row,
            column,
            value,
        })
    }
}

/// Creates official schema for `ModuleSubstitution` table.
///
/// # Returns
///
/// [`TableSchema`] for `ModuleSubstitution`.
#[must_use]
pub fn module_substitution_schema() -> TableSchema {
    TableSchema::new("ModuleSubstitution")
        .with_column(ColumnDef::new("Table", DataType::String { max_len: 32 }).primary_key())
        .with_column(ColumnDef::new("Row", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Column", DataType::String { max_len: 32 }).primary_key())
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 255 }).nullable())
}

/// Row in the `ModuleIgnoreModularization` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleIgnoreModularizationRow {
    /// Name of item to exclude from modularization GUID appending (primary key).
    pub name: String,
    /// Numeric type flag.
    pub type_: Option<i16>,
}

impl ModuleIgnoreModularizationRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.name.clone()),
            self.type_.map_or(FieldValue::Null, FieldValue::Short),
        ])
    }

    /// Parses a [`ModuleIgnoreModularizationRow`] from a generic [`Record`].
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
    /// Parsed [`ModuleIgnoreModularizationRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.is_empty() {
            return Err(MsiError::RecordLengthMismatch {
                expected: 1,
                actual: 0,
            });
        }

        let name = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleIgnoreModularization.Name".to_string(),
                    reason: "missing Name primary key".to_string(),
                });
            }
        };

        let type_ = match rec.get(1) {
            Some(FieldValue::Short(t)) => Some(*t),
            _ => None,
        };

        Ok(Self { name, type_ })
    }
}

/// Creates official schema for `ModuleIgnoreModularization` table.
///
/// # Returns
///
/// [`TableSchema`] for `ModuleIgnoreModularization`.
#[must_use]
pub fn module_ignore_modularization_schema() -> TableSchema {
    TableSchema::new("ModuleIgnoreModularization")
        .with_column(ColumnDef::new("Name", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Type", DataType::Short).nullable())
}

/// Row in the `ModuleSignature` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSignatureRow {
    /// Identifier for this merge module (primary key).
    pub module_id: String,
    /// Language identifier (primary key).
    pub language: i16,
    /// Module version string.
    pub version: String,
}

impl ModuleSignatureRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.module_id.clone()),
            FieldValue::Short(self.language),
            FieldValue::String(self.version.clone()),
        ])
    }

    /// Parses a [`ModuleSignatureRow`] from a generic [`Record`].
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
    /// Parsed [`ModuleSignatureRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 3 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 3,
                actual: rec.len(),
            });
        }

        let module_id = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleSignature.ModuleID".to_string(),
                    reason: "missing ModuleID primary key".to_string(),
                });
            }
        };

        let language = match rec.get(1) {
            Some(FieldValue::Short(l)) => *l,
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleSignature.Language".to_string(),
                    reason: "missing Language primary key".to_string(),
                });
            }
        };

        let version = match rec.get(2) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleSignature.Version".to_string(),
                    reason: "missing Version field".to_string(),
                });
            }
        };

        Ok(Self {
            module_id,
            language,
            version,
        })
    }
}

/// Creates official schema for `ModuleSignature` table.
///
/// # Returns
///
/// [`TableSchema`] for `ModuleSignature`.
#[must_use]
pub fn module_signature_schema() -> TableSchema {
    TableSchema::new("ModuleSignature")
        .with_column(ColumnDef::new("ModuleID", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Language", DataType::Short).primary_key())
        .with_column(ColumnDef::new("Version", DataType::String { max_len: 32 }))
}

/// Row in the `ModuleComponents` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleComponentsRow {
    /// Component identifier (primary key).
    pub component: String,
    /// Module identifier (primary key).
    pub module_id: String,
    /// Language identifier (primary key).
    pub language: i16,
}

impl ModuleComponentsRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.component.clone()),
            FieldValue::String(self.module_id.clone()),
            FieldValue::Short(self.language),
        ])
    }

    /// Parses a [`ModuleComponentsRow`] from a generic [`Record`].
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
    /// Parsed [`ModuleComponentsRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 3 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 3,
                actual: rec.len(),
            });
        }

        let component = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleComponents.Component".to_string(),
                    reason: "missing Component primary key".to_string(),
                });
            }
        };

        let module_id = match rec.get(1) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleComponents.ModuleID".to_string(),
                    reason: "missing ModuleID primary key".to_string(),
                });
            }
        };

        let language = match rec.get(2) {
            Some(FieldValue::Short(l)) => *l,
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleComponents.Language".to_string(),
                    reason: "missing Language primary key".to_string(),
                });
            }
        };

        Ok(Self {
            component,
            module_id,
            language,
        })
    }
}

/// Creates official schema for `ModuleComponents` table.
///
/// # Returns
///
/// [`TableSchema`] for `ModuleComponents`.
#[must_use]
pub fn module_components_schema() -> TableSchema {
    TableSchema::new("ModuleComponents")
        .with_column(ColumnDef::new("Component", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("ModuleID", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Language", DataType::Short).primary_key())
}

/// Row in the `ModuleDependency` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleDependencyRow {
    /// Module identifier (primary key).
    pub module_id: String,
    /// Module language (primary key).
    pub module_language: i16,
    /// Required module identifier (primary key).
    pub required_id: String,
    /// Required module language (primary key).
    pub required_language: i16,
    /// Optional required version.
    pub required_version: Option<String>,
}

impl ModuleDependencyRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.module_id.clone()),
            FieldValue::Short(self.module_language),
            FieldValue::String(self.required_id.clone()),
            FieldValue::Short(self.required_language),
            self.required_version
                .as_ref()
                .map_or(FieldValue::Null, |v| FieldValue::String(v.clone())),
        ])
    }

    /// Parses a [`ModuleDependencyRow`] from a generic [`Record`].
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
    /// Parsed [`ModuleDependencyRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 4 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 4,
                actual: rec.len(),
            });
        }

        let module_id = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleDependency.ModuleID".to_string(),
                    reason: "missing ModuleID primary key".to_string(),
                });
            }
        };

        let module_language = match rec.get(1) {
            Some(FieldValue::Short(l)) => *l,
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleDependency.ModuleLanguage".to_string(),
                    reason: "missing ModuleLanguage primary key".to_string(),
                });
            }
        };

        let required_id = match rec.get(2) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleDependency.RequiredID".to_string(),
                    reason: "missing RequiredID primary key".to_string(),
                });
            }
        };

        let required_language = match rec.get(3) {
            Some(FieldValue::Short(l)) => *l,
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleDependency.RequiredLanguage".to_string(),
                    reason: "missing RequiredLanguage primary key".to_string(),
                });
            }
        };

        let required_version = match rec.get(4) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        };

        Ok(Self {
            module_id,
            module_language,
            required_id,
            required_language,
            required_version,
        })
    }
}

/// Creates official schema for `ModuleDependency` table.
///
/// # Returns
///
/// [`TableSchema`] for `ModuleDependency`.
#[must_use]
pub fn module_dependency_schema() -> TableSchema {
    TableSchema::new("ModuleDependency")
        .with_column(ColumnDef::new("ModuleID", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("ModuleLanguage", DataType::Short).primary_key())
        .with_column(ColumnDef::new("RequiredID", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("RequiredLanguage", DataType::Short).primary_key())
        .with_column(ColumnDef::new("RequiredVersion", DataType::String { max_len: 32 }).nullable())
}

/// Row in the `ModuleExclusion` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleExclusionRow {
    /// Module identifier (primary key).
    pub module_id: String,
    /// Module language (primary key).
    pub module_language: i16,
    /// Excluded module identifier (primary key).
    pub excluded_id: String,
    /// Excluded module language (primary key).
    pub excluded_language: i16,
    /// Optional minimum version excluded.
    pub excluded_version_min: Option<String>,
    /// Optional maximum version excluded.
    pub excluded_version_max: Option<String>,
}

impl ModuleExclusionRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.module_id.clone()),
            FieldValue::Short(self.module_language),
            FieldValue::String(self.excluded_id.clone()),
            FieldValue::Short(self.excluded_language),
            self.excluded_version_min
                .as_ref()
                .map_or(FieldValue::Null, |v| FieldValue::String(v.clone())),
            self.excluded_version_max
                .as_ref()
                .map_or(FieldValue::Null, |v| FieldValue::String(v.clone())),
        ])
    }

    /// Parses a [`ModuleExclusionRow`] from a generic [`Record`].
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
    /// Parsed [`ModuleExclusionRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 4 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 4,
                actual: rec.len(),
            });
        }

        let module_id = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleExclusion.ModuleID".to_string(),
                    reason: "missing ModuleID primary key".to_string(),
                });
            }
        };

        let module_language = match rec.get(1) {
            Some(FieldValue::Short(l)) => *l,
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleExclusion.ModuleLanguage".to_string(),
                    reason: "missing ModuleLanguage primary key".to_string(),
                });
            }
        };

        let excluded_id = match rec.get(2) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleExclusion.ExcludedID".to_string(),
                    reason: "missing ExcludedID primary key".to_string(),
                });
            }
        };

        let excluded_language = match rec.get(3) {
            Some(FieldValue::Short(l)) => *l,
            _ => {
                return Err(MsiError::Validation {
                    element: "ModuleExclusion.ExcludedLanguage".to_string(),
                    reason: "missing ExcludedLanguage primary key".to_string(),
                });
            }
        };

        let excluded_version_min = match rec.get(4) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        };

        let excluded_version_max = match rec.get(5) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        };

        Ok(Self {
            module_id,
            module_language,
            excluded_id,
            excluded_language,
            excluded_version_min,
            excluded_version_max,
        })
    }
}

/// Creates official schema for `ModuleExclusion` table.
///
/// # Returns
///
/// [`TableSchema`] for `ModuleExclusion`.
#[must_use]
pub fn module_exclusion_schema() -> TableSchema {
    TableSchema::new("ModuleExclusion")
        .with_column(ColumnDef::new("ModuleID", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("ModuleLanguage", DataType::Short).primary_key())
        .with_column(ColumnDef::new("ExcludedID", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("ExcludedLanguage", DataType::Short).primary_key())
        .with_column(
            ColumnDef::new("ExcludedVersionMin", DataType::String { max_len: 32 }).nullable(),
        )
        .with_column(
            ColumnDef::new("ExcludedVersionMax", DataType::String { max_len: 32 }).nullable(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests [`ComponentRow`] roundtrip serialization and official schema definition.
    #[test]
    fn test_component_row_roundtrip() {
        let schema = component_schema();
        assert_eq!(schema.name, "Component");
        assert_eq!(schema.columns.len(), 6);

        let rec = Record::with_fields(vec![
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("{12345678-1234-1234-1234-1234567890AB}".to_string()),
            FieldValue::String("INSTALLDIR".to_string()),
            FieldValue::Short(component_attributes::LOCAL_ONLY | component_attributes::BIT_64),
            FieldValue::String("VersionNT > 600".to_string()),
            FieldValue::String("file1.exe".to_string()),
        ]);
        assert_eq!(rec.len(), 6);
        let parsed = ComponentRow::from_record(&rec);
        assert_eq!(parsed.as_ref().map(ComponentRow::to_record), Ok(rec));
        assert_eq!(parsed.as_ref().map(|r| r.component.as_str()), Ok("Comp1"));
        assert_eq!(
            parsed
                .as_ref()
                .map(|r| r.component_id.as_ref().map(ComponentGuid::as_str)),
            Ok(Some("{12345678-1234-1234-1234-1234567890AB}"))
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.directory.as_str()),
            Ok("INSTALLDIR")
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.attributes),
            Ok(component_attributes::LOCAL_ONLY | component_attributes::BIT_64)
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.condition.as_deref()),
            Ok(Some("VersionNT > 600"))
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.key_path.as_deref()),
            Ok(Some("file1.exe"))
        );
    }

    /// Tests [`FeatureRow`] roundtrip serialization and official schema definition.
    #[test]
    fn test_feature_row_roundtrip() {
        let schema = feature_schema();
        assert_eq!(schema.name, "Feature");
        assert_eq!(schema.columns.len(), 8);

        let rec = Record::with_fields(vec![
            FieldValue::String("Feat1".to_string()),
            FieldValue::String("FeatParent".to_string()),
            FieldValue::String("Main Feature".to_string()),
            FieldValue::String("Description of feature".to_string()),
            FieldValue::Short(2),
            FieldValue::Short(1),
            FieldValue::String("INSTALLDIR".to_string()),
            FieldValue::Short(feature_attributes::FAVOR_LOCAL),
        ]);
        let parsed = FeatureRow::from_record(&rec);
        assert_eq!(parsed.as_ref().map(FeatureRow::to_record), Ok(rec));
        assert_eq!(parsed.as_ref().map(|r| r.feature.as_str()), Ok("Feat1"));
        assert_eq!(
            parsed
                .as_ref()
                .map(|r| r.feature_parent.as_ref().map(FeatureName::as_str)),
            Ok(Some("FeatParent"))
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.title.as_deref()),
            Ok(Some("Main Feature"))
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.description.as_deref()),
            Ok(Some("Description of feature"))
        );
        assert_eq!(parsed.as_ref().map(|r| r.display), Ok(Some(2)));
        assert_eq!(parsed.as_ref().map(|r| r.level), Ok(1));
        assert_eq!(
            parsed
                .as_ref()
                .map(|r| r.directory.as_ref().map(DirectoryId::as_str)),
            Ok(Some("INSTALLDIR"))
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.attributes),
            Ok(feature_attributes::FAVOR_LOCAL)
        );
    }

    /// Tests [`FeatureComponentsRow`] roundtrip serialization and official schema definition.
    #[test]
    fn test_feature_components_row_roundtrip() {
        let schema = feature_components_schema();
        assert_eq!(schema.name, "FeatureComponents");

        let rec = Record::with_fields(vec![
            FieldValue::String("Feat1".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]);
        let parsed = FeatureComponentsRow::from_record(&rec);
        assert_eq!(
            parsed.as_ref().map(FeatureComponentsRow::to_record),
            Ok(rec)
        );
        assert_eq!(parsed.as_ref().map(|r| r.feature.as_str()), Ok("Feat1"));
        assert_eq!(parsed.as_ref().map(|r| r.component.as_str()), Ok("Comp1"));
    }

    /// Tests [`DirectoryRow`] roundtrip serialization and official schema definition.
    #[test]
    fn test_directory_row_roundtrip() {
        let schema = directory_schema();
        assert_eq!(schema.name, "Directory");

        let rec = Record::with_fields(vec![
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Null,
            FieldValue::String("SourceDir".to_string()),
        ]);
        let parsed = DirectoryRow::from_record(&rec);
        assert_eq!(parsed.as_ref().map(DirectoryRow::to_record), Ok(rec));
        assert_eq!(
            parsed.as_ref().map(|r| r.directory.as_str()),
            Ok("TARGETDIR")
        );
        assert_eq!(
            parsed
                .as_ref()
                .map(|r| r.directory_parent.as_ref().map(DirectoryId::as_str)),
            Ok(None)
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.default_dir.as_str()),
            Ok("SourceDir")
        );
    }

    /// Tests [`FileRow`] roundtrip serialization and official schema definition.
    #[test]
    fn test_file_row_roundtrip() {
        let schema = file_schema();
        assert_eq!(schema.name, "File");

        let rec = Record::with_fields(vec![
            FieldValue::String("file_1".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("test.txt".to_string()),
            FieldValue::Long(1024),
            FieldValue::String("1.0.0.0".to_string()),
            FieldValue::String("1033".to_string()),
            FieldValue::Short(file_attributes::VITAL | file_attributes::COMPRESSED),
            FieldValue::Short(1),
        ]);
        let parsed = FileRow::from_record(&rec);
        assert_eq!(parsed.as_ref().map(FileRow::to_record), Ok(rec));
        assert_eq!(parsed.as_ref().map(|r| r.file.as_str()), Ok("file_1"));
        assert_eq!(parsed.as_ref().map(|r| r.component.as_str()), Ok("Comp1"));
        assert_eq!(
            parsed.as_ref().map(|r| r.file_name.as_str()),
            Ok("test.txt")
        );
        assert_eq!(parsed.as_ref().map(|r| r.file_size), Ok(1024));
        assert_eq!(
            parsed.as_ref().map(|r| r.version.as_deref()),
            Ok(Some("1.0.0.0"))
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.language.as_deref()),
            Ok(Some("1033"))
        );
        assert_eq!(
            parsed.as_ref().map(|r| r.attributes),
            Ok(Some(file_attributes::VITAL | file_attributes::COMPRESSED))
        );
        assert_eq!(parsed.as_ref().map(|r| r.sequence), Ok(1));
    }

    /// Tests [`FileHashRow`] roundtrip serialization and official schema definition.
    #[test]
    fn test_file_hash_row_roundtrip() {
        let schema = file_hash_schema();
        assert_eq!(schema.name, "MsiFileHash");

        let rec = Record::with_fields(vec![
            FieldValue::String("file_1".to_string()),
            FieldValue::Short(0),
            FieldValue::Long(111),
            FieldValue::Long(222),
            FieldValue::Long(333),
            FieldValue::Long(444),
        ]);
        let parsed = FileHashRow::from_record(&rec);
        assert_eq!(parsed.as_ref().map(FileHashRow::to_record), Ok(rec));
        assert_eq!(parsed.as_ref().map(|r| r.file.as_str()), Ok("file_1"));
        assert_eq!(parsed.as_ref().map(|r| r.options), Ok(0));
        assert_eq!(parsed.as_ref().map(|r| r.hash_part1), Ok(111));
        assert_eq!(parsed.as_ref().map(|r| r.hash_part2), Ok(222));
        assert_eq!(parsed.as_ref().map(|r| r.hash_part3), Ok(333));
        assert_eq!(parsed.as_ref().map(|r| r.hash_part4), Ok(444));
    }

    /// Tests [`MediaRow`] roundtrip serialization and official schema definition.
    #[test]
    fn test_media_row_roundtrip() {
        let schema = media_schema();
        assert_eq!(schema.name, "Media");

        let row = MediaRow {
            disk_id: 1,
            last_sequence: 50,
            disk_prompt: Some("Disk 1".to_string()),
            cabinet: Some("#cab1.cab".to_string()),
            volume_label: Some("DISK1".to_string()),
            source: Some("src_path".to_string()),
        };

        let rec = row.to_record();
        let parsed = MediaRow::from_record(&rec);
        assert_eq!(parsed, Ok(row));
    }

    /// Tests [`PropertyRow`] roundtrip serialization and official schema definition.
    #[test]
    fn test_property_row_roundtrip() {
        let schema = property_schema();
        assert_eq!(schema.name, "Property");

        let rec = Record::with_fields(vec![
            FieldValue::String("ProductName".to_string()),
            FieldValue::String("My Product".to_string()),
        ]);
        let parsed = PropertyRow::from_record(&rec);
        assert_eq!(parsed.as_ref().map(PropertyRow::to_record), Ok(rec));
        assert_eq!(
            parsed.as_ref().map(|r| r.property.as_str()),
            Ok("ProductName")
        );
        assert_eq!(parsed.as_ref().map(|r| r.value.as_str()), Ok("My Product"));
    }

    /// Verifies empty-string-to-`None` normalization on `MediaRow`, `FontRow`, `ModuleConfigurationRow`, and `ModuleSubstitutionRow`.
    fn assert_media_font_and_module_empty_strings() {
        let rec_media = Record::with_fields(vec![
            FieldValue::Short(1),
            FieldValue::Long(1),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Null,
        ]);
        let parsed_media = MediaRow::from_record(&rec_media);
        assert_eq!(
            parsed_media.as_ref().map(|m| m.disk_prompt.is_none()),
            Ok(true)
        );
        assert_eq!(parsed_media.as_ref().map(|m| m.cabinet.is_none()), Ok(true));
        assert_eq!(
            parsed_media.as_ref().map(|m| m.volume_label.is_none()),
            Ok(true)
        );

        let rec_font = Record::with_fields(vec![
            FieldValue::String("FontEmpty".to_string()),
            FieldValue::String(String::new()),
        ]);
        assert_eq!(
            FontRow::from_record(&rec_font).map(|f| f.font_title.is_none()),
            Ok(true)
        );

        let rec_mod_cfg = Record::with_fields(vec![
            FieldValue::String("MC_EMPTY".to_string()),
            FieldValue::Long(0),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Null,
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
        ]);
        let parsed_mc = ModuleConfigurationRow::from_record(&rec_mod_cfg);
        assert_eq!(parsed_mc.as_ref().map(|m| m.type_.is_none()), Ok(true));
        assert_eq!(
            parsed_mc.as_ref().map(|m| m.context_data.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc.as_ref().map(|m| m.default_value.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc.as_ref().map(|m| m.display_name.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc.as_ref().map(|m| m.description.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc.as_ref().map(|m| m.help_keyword.is_none()),
            Ok(true)
        );

        let rec_subst = Record::with_fields(vec![
            FieldValue::String("Table".to_string()),
            FieldValue::String("Row".to_string()),
            FieldValue::String("Column".to_string()),
            FieldValue::String(String::new()),
        ]);
        assert_eq!(
            ModuleSubstitutionRow::from_record(&rec_subst).map(|m| m.value.is_none()),
            Ok(true)
        );
    }

    /// Tests handling of empty string fields across all core tables.
    #[test]
    fn test_core_empty_string_fields() {
        let rec_comp = Record::with_fields(vec![
            FieldValue::String("CompEmpty".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(0),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
        ]);
        let parsed_comp = ComponentRow::from_record(&rec_comp);
        assert_eq!(
            parsed_comp.as_ref().map(|c| c.component_id.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_comp.as_ref().map(|c| c.condition.is_none()),
            Ok(true)
        );
        assert_eq!(parsed_comp.as_ref().map(|c| c.key_path.is_none()), Ok(true));

        let rec_feat = Record::with_fields(vec![
            FieldValue::String("FeatEmpty".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Null,
            FieldValue::Short(1),
            FieldValue::String(String::new()),
            FieldValue::Short(0),
        ]);
        let parsed_feat = FeatureRow::from_record(&rec_feat);
        assert_eq!(
            parsed_feat.as_ref().map(|f| f.feature_parent.is_none()),
            Ok(true)
        );
        assert_eq!(parsed_feat.as_ref().map(|f| f.title.is_none()), Ok(true));
        assert_eq!(
            parsed_feat.as_ref().map(|f| f.description.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_feat.as_ref().map(|f| f.directory.is_none()),
            Ok(true)
        );

        let rec_dir = Record::with_fields(vec![
            FieldValue::String("DirEmpty".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String(".".to_string()),
        ]);
        assert_eq!(
            DirectoryRow::from_record(&rec_dir).map(|d| d.directory_parent.is_none()),
            Ok(true)
        );

        let rec_file = Record::with_fields(vec![
            FieldValue::String("file_empty".to_string()),
            FieldValue::String("CompEmpty".to_string()),
            FieldValue::String("empty.txt".to_string()),
            FieldValue::Long(0),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Null,
            FieldValue::Short(1),
        ]);
        let parsed_file = FileRow::from_record(&rec_file);
        assert_eq!(parsed_file.as_ref().map(|f| f.version.is_none()), Ok(true));
        assert_eq!(parsed_file.as_ref().map(|f| f.language.is_none()), Ok(true));

        assert_media_font_and_module_empty_strings();
    }

    /// Verifies typed identifier and GUID validation failures across `ComponentRow`, `FeatureRow`, `FileRow`, and `FontRow`.
    fn assert_core_typed_identifier_parsing_errors() {
        for (comp, guid, dir) in [
            ("", None, "TARGETDIR"),
            ("Comp", Some("not-a-guid"), "TARGETDIR"),
            ("Comp", None, ""),
        ] {
            assert!(ComponentRow::from_record(&Record::with_fields(vec![
                FieldValue::String(comp.to_string()),
                guid.map_or(FieldValue::Null, |g| FieldValue::String(g.to_string())),
                FieldValue::String(dir.to_string()),
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::Null,
            ]))
            .is_err());
        }

        for (feat, parent) in [
            (String::new(), None),
            ("Feat".to_string(), Some("A".repeat(40))),
        ] {
            assert!(FeatureRow::from_record(&Record::with_fields(vec![
                FieldValue::String(feat),
                parent.map_or(FieldValue::Null, FieldValue::String),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(1),
                FieldValue::Null,
                FieldValue::Short(0),
            ]))
            .is_err());
        }

        for (feat, comp) in [("", "Comp"), ("Feat", "")] {
            assert!(FeatureComponentsRow::from_record(&Record::with_fields(vec![
                FieldValue::String(feat.to_string()),
                FieldValue::String(comp.to_string()),
            ]))
            .is_err());
        }

        assert!(DirectoryRow::from_record(&Record::with_fields(vec![
            FieldValue::String(String::new()),
            FieldValue::Null,
            FieldValue::String(".".to_string()),
        ]))
        .is_err());

        for (fk, comp) in [("", "Comp"), ("File", "")] {
            assert!(FileRow::from_record(&Record::with_fields(vec![
                FieldValue::String(fk.to_string()),
                FieldValue::String(comp.to_string()),
                FieldValue::String("file.txt".to_string()),
                FieldValue::Long(0),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(1),
            ]))
            .is_err());
        }

        assert!(FileHashRow::from_record(&Record::with_fields(vec![
            FieldValue::String(String::new()),
            FieldValue::Short(0),
            FieldValue::Long(0),
            FieldValue::Long(0),
            FieldValue::Long(0),
            FieldValue::Long(0),
        ]))
        .is_err());
        assert!(FontRow::from_record(&Record::with_fields(vec![
            FieldValue::String(String::new()),
            FieldValue::Null,
        ]))
        .is_err());
    }

    /// Tests invalid inputs, field type mismatches, and schema validation failures across all core tables.
    #[test]
    fn test_core_parsing_errors() {
        for rec in [
            Record::new(),
            Record::with_fields(vec![FieldValue::Null; 8]),
        ] {
            assert!(ComponentRow::from_record(&rec).is_err());
            assert!(FeatureRow::from_record(&rec).is_err());
            assert!(FeatureComponentsRow::from_record(&rec).is_err());
            assert!(DirectoryRow::from_record(&rec).is_err());
            assert!(FileRow::from_record(&rec).is_err());
            assert!(FileHashRow::from_record(&rec).is_err());
            assert!(MediaRow::from_record(&rec).is_err());
            assert!(PropertyRow::from_record(&rec).is_err());
        }

        assert!(PropertyRow::from_record(&Record::with_fields(vec![
            FieldValue::String(String::new()),
            FieldValue::String("Value".to_string()),
        ]))
        .is_err());
        assert!(ComponentRow::from_record(&Record::with_fields(vec![
            FieldValue::String("Comp".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::Null,
            FieldValue::Null,
        ]))
        .is_err());
        assert!(FeatureComponentsRow::from_record(&Record::with_fields(vec![
            FieldValue::String("Feat".to_string()),
            FieldValue::Null,
        ]))
        .is_err());
        assert!(FileRow::from_record(&Record::with_fields(vec![
            FieldValue::String("File".to_string()),
            FieldValue::Null,
            FieldValue::String("file.txt".to_string()),
            FieldValue::Long(0),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
        ]))
        .is_err());
        assert!(FileRow::from_record(&Record::with_fields(vec![
            FieldValue::String("File".to_string()),
            FieldValue::String("Comp".to_string()),
            FieldValue::Null,
            FieldValue::Long(0),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
        ]))
        .is_err());

        assert_core_typed_identifier_parsing_errors();
    }

    /// Tests minimal construction and roundtrip serialization for all core table rows.
    #[test]
    fn test_core_minimal_rows_roundtrip() {
        // ComponentRow minimal
        let rec_comp = Record::with_fields(vec![
            FieldValue::String("CompMin".to_string()),
            FieldValue::Null,
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Short(0),
            FieldValue::Null,
            FieldValue::Null,
        ]);
        let parsed_comp = ComponentRow::from_record(&rec_comp);
        assert_eq!(
            parsed_comp.as_ref().map(ComponentRow::to_record),
            Ok(rec_comp)
        );

        // FeatureRow minimal
        let rec_feat = Record::with_fields(vec![
            FieldValue::String("FeatMin".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
            FieldValue::Null,
            FieldValue::Short(0),
        ]);
        let parsed_feat = FeatureRow::from_record(&rec_feat);
        assert_eq!(
            parsed_feat.as_ref().map(FeatureRow::to_record),
            Ok(rec_feat)
        );

        // FileRow minimal
        let rec_file = Record::with_fields(vec![
            FieldValue::String("file_min".to_string()),
            FieldValue::String("CompMin".to_string()),
            FieldValue::String("min.txt".to_string()),
            FieldValue::Long(0),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
        ]);
        let parsed_file = FileRow::from_record(&rec_file);
        assert_eq!(parsed_file.as_ref().map(FileRow::to_record), Ok(rec_file));

        // DirectoryRow minimal
        let rec_dir = Record::with_fields(vec![
            FieldValue::String("DIRMIN".to_string()),
            FieldValue::Null,
            FieldValue::String(".".to_string()),
        ]);
        let parsed_dir = DirectoryRow::from_record(&rec_dir);
        assert_eq!(
            parsed_dir.as_ref().map(DirectoryRow::to_record),
            Ok(rec_dir)
        );

        // MediaRow minimal
        let rec_media = Record::with_fields(vec![
            FieldValue::Short(1),
            FieldValue::Long(1),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]);
        let parsed_media = MediaRow::from_record(&rec_media);
        assert_eq!(
            parsed_media.as_ref().map(MediaRow::to_record),
            Ok(rec_media)
        );
    }

    /// Tests fallback value parsing for [`ComponentRow`], [`FeatureRow`], [`FileRow`], [`DirectoryRow`], [`MediaRow`], and [`FileHashRow`].
    #[test]
    fn test_core_fallback_rows_roundtrip() {
        // ComponentRow non-short attributes fallback to 0
        let rec_comp_fallback = Record::with_fields(vec![
            FieldValue::String("CompFallback".to_string()),
            FieldValue::Null,
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Null, // non-short -> 0
            FieldValue::Null,
            FieldValue::Null,
        ]);
        let parsed_comp_fb = ComponentRow::from_record(&rec_comp_fallback);
        assert_eq!(parsed_comp_fb.as_ref().map(|c| c.attributes), Ok(0));

        // FeatureRow non-short level and attributes fallback
        let rec_feat_fallback = Record::with_fields(vec![
            FieldValue::String("FeatFallback".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null, // non-short level -> 1
            FieldValue::Null,
            FieldValue::Null, // non-short attributes -> 0
        ]);
        let parsed_feat_fb = FeatureRow::from_record(&rec_feat_fallback);
        assert_eq!(parsed_feat_fb.as_ref().map(|f| f.level), Ok(1));
        assert_eq!(parsed_feat_fb.as_ref().map(|f| f.attributes), Ok(0));

        // FileRow non-long file_size fallback to 0, non-short sequence fallback to 1
        let rec_file_fallback = Record::with_fields(vec![
            FieldValue::String("file_fb".to_string()),
            FieldValue::String("CompMin".to_string()),
            FieldValue::String("file_fb.txt".to_string()),
            FieldValue::Null, // non-long file_size -> 0
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null, // non-short sequence -> 1
        ]);
        let parsed_file_fb = FileRow::from_record(&rec_file_fallback);
        assert_eq!(parsed_file_fb.as_ref().map(|f| f.file_size), Ok(0));
        assert_eq!(parsed_file_fb.as_ref().map(|f| f.sequence), Ok(1));

        // DirectoryRow with parent and fallback default_dir
        let rec_dir_parent_fallback = Record::with_fields(vec![
            FieldValue::String("SUBDIR".to_string()),
            FieldValue::String("TARGETDIR".to_string()),
            FieldValue::Null, // non-string default_dir -> "."
        ]);
        let parsed_dir_fb = DirectoryRow::from_record(&rec_dir_parent_fallback);
        assert_eq!(
            parsed_dir_fb
                .as_ref()
                .map(|d| d.directory_parent.as_ref().map(DirectoryId::as_str)),
            Ok(Some("TARGETDIR"))
        );
        assert_eq!(
            parsed_dir_fb.as_ref().map(|d| d.default_dir.as_str()),
            Ok(".")
        );

        // MediaRow fallback for last_sequence and empty source string
        let rec_media_fallback = Record::with_fields(vec![
            FieldValue::Short(1),
            FieldValue::Null, // non-long last_sequence -> 0
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String(String::new()), // empty source string -> None
        ]);
        let parsed_media_fb = MediaRow::from_record(&rec_media_fallback);
        assert_eq!(parsed_media_fb.as_ref().map(|m| m.last_sequence), Ok(0));
        assert_eq!(
            parsed_media_fb.as_ref().map(|m| m.source.is_none()),
            Ok(true)
        );

        // FileHashRow fallback fields
        let rec_filehash_fallback = Record::with_fields(vec![
            FieldValue::String("file_h".to_string()),
            FieldValue::Null, // non-short options -> 0
            FieldValue::Null, // non-long hash_part1 -> 0
            FieldValue::Null, // non-long hash_part2 -> 0
            FieldValue::Null, // non-long hash_part3 -> 0
            FieldValue::Null, // non-long hash_part4 -> 0
        ]);
        let parsed_fh_fb = FileHashRow::from_record(&rec_filehash_fallback);
        assert_eq!(parsed_fh_fb.as_ref().map(|h| h.options), Ok(0));
        assert_eq!(parsed_fh_fb.as_ref().map(|h| h.hash_part1), Ok(0));
        assert_eq!(parsed_fh_fb.as_ref().map(|h| h.hash_part2), Ok(0));
        assert_eq!(parsed_fh_fb.as_ref().map(|h| h.hash_part3), Ok(0));
        assert_eq!(parsed_fh_fb.as_ref().map(|h| h.hash_part4), Ok(0));
    }

    /// Tests fallback value parsing for remaining core and merge module tables.
    #[test]
    fn test_core_fallback_rows_part2() {
        // PropertyRow non-string value fallback
        let rec_prop_fallback = Record::with_fields(vec![
            FieldValue::String("PROP_FB".to_string()),
            FieldValue::Null, // non-string value -> empty string
        ]);
        let parsed_prop_fb = PropertyRow::from_record(&rec_prop_fallback);
        assert_eq!(parsed_prop_fb.as_ref().map(|p| p.value.as_str()), Ok(""));

        // BinaryRow non-stream data fallback
        let rec_bin_fallback = Record::with_fields(vec![
            FieldValue::String("BIN_FB".to_string()),
            FieldValue::Null, // non-stream data -> pool id 0
        ]);
        let parsed_bin_fb = BinaryRow::from_record(&rec_bin_fallback);
        assert_eq!(
            parsed_bin_fb.as_ref().map(|b| b.data),
            Ok(crate::database::tables::types::StringPoolId::new(0))
        );

        // FontRow non-string font_title fallback
        let rec_font_fallback = Record::with_fields(vec![
            FieldValue::String("FontKey".to_string()),
            FieldValue::Null, // non-string title -> None
        ]);
        let parsed_font_fb = FontRow::from_record(&rec_font_fallback);
        assert_eq!(
            parsed_font_fb.as_ref().map(|f| f.font_title.is_none()),
            Ok(true)
        );

        // PatchPackageRow non-short media fallback
        let rec_patch_fallback = Record::with_fields(vec![
            FieldValue::String("{22222222-3333-4444-5555-666666666666}".to_string()),
            FieldValue::Null, // non-short media -> 1
        ]);
        let parsed_patch_fb = PatchPackageRow::from_record(&rec_patch_fallback);
        assert_eq!(parsed_patch_fb.as_ref().map(|p| p.media), Ok(1));

        // ModuleConfigurationRow non-long format and non-string/non-long optional fields fallback
        let rec_cfg_fallback = Record::with_fields(vec![
            FieldValue::String("MC_FB".to_string()),
            FieldValue::Null, // non-long format -> 0
            FieldValue::Null, // type -> None
            FieldValue::Null, // context_data -> None
            FieldValue::Null, // default_value -> None
            FieldValue::Null, // attributes -> None
            FieldValue::Null, // display_name -> None
            FieldValue::Null, // description -> None
            FieldValue::Null, // help_keyword -> None
        ]);
        let parsed_mc_fb = ModuleConfigurationRow::from_record(&rec_cfg_fallback);
        assert_eq!(parsed_mc_fb.as_ref().map(|m| m.format), Ok(0));
        assert_eq!(parsed_mc_fb.as_ref().map(|m| m.type_.is_none()), Ok(true));
        assert_eq!(
            parsed_mc_fb.as_ref().map(|m| m.context_data.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc_fb.as_ref().map(|m| m.default_value.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc_fb.as_ref().map(|m| m.attributes.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc_fb.as_ref().map(|m| m.display_name.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc_fb.as_ref().map(|m| m.description.is_none()),
            Ok(true)
        );
        assert_eq!(
            parsed_mc_fb.as_ref().map(|m| m.help_keyword.is_none()),
            Ok(true)
        );

        // ModuleSubstitutionRow non-string value fallback
        let rec_sub_fallback = Record::with_fields(vec![
            FieldValue::String("Table".to_string()),
            FieldValue::String("Row".to_string()),
            FieldValue::String("Column".to_string()),
            FieldValue::Null, // value -> None
        ]);
        let parsed_ms_fb = ModuleSubstitutionRow::from_record(&rec_sub_fallback);
        assert_eq!(parsed_ms_fb.as_ref().map(|m| m.value.is_none()), Ok(true));

        // ModuleIgnoreModularizationRow non-short type fallback
        let rec_mim_fallback = Record::with_fields(vec![
            FieldValue::String("IgnoreName".to_string()),
            FieldValue::Null, // type -> None
        ]);
        let parsed_mim_fb = ModuleIgnoreModularizationRow::from_record(&rec_mim_fallback);
        assert_eq!(parsed_mim_fb.as_ref().map(|m| m.type_.is_none()), Ok(true));
    }

    /// Tests [`BinaryRow`] roundtrip serialization and schema verification.
    #[test]
    fn test_binary_row_roundtrip() {
        let schema = binary_schema();
        assert_eq!(schema.name, "Binary");
        assert_eq!(schema.columns.len(), 2);

        let row = BinaryRow {
            name: "CustomActionDll".to_string(),
            data: crate::database::tables::types::StringPoolId::new(42),
        };
        let rec = row.to_record();
        let parsed = BinaryRow::from_record(&rec);
        assert_eq!(parsed, Ok(row));

        assert!(BinaryRow::from_record(&Record::new()).is_err());
        let rec_bad_pk = Record::with_fields(vec![FieldValue::Short(1), FieldValue::Null]);
        assert!(BinaryRow::from_record(&rec_bad_pk).is_err());
    }

    /// Tests [`FontRow`] roundtrip serialization and schema verification.
    #[test]
    fn test_font_row_roundtrip() {
        let schema = font_schema();
        assert_eq!(schema.name, "Font");
        assert_eq!(schema.columns.len(), 2);

        let rec = Record::with_fields(vec![
            FieldValue::String("ArialFont".to_string()),
            FieldValue::String("Arial Regular".to_string()),
        ]);
        let parsed = FontRow::from_record(&rec);
        assert_eq!(parsed.as_ref().map(FontRow::to_record), Ok(rec));
        assert_eq!(parsed.as_ref().map(|f| f.file.as_str()), Ok("ArialFont"));
        assert_eq!(
            parsed.as_ref().map(|f| f.font_title.as_deref()),
            Ok(Some("Arial Regular"))
        );

        assert!(FontRow::from_record(&Record::new()).is_err());
        let rec_bad_pk = Record::with_fields(vec![FieldValue::Short(1), FieldValue::Null]);
        assert!(FontRow::from_record(&rec_bad_pk).is_err());
    }

    /// Tests [`PatchPackageRow`] roundtrip serialization and schema verification.
    #[test]
    fn test_patch_package_row_roundtrip() {
        let schema = patch_package_schema();
        assert_eq!(schema.name, "PatchPackage");
        assert_eq!(schema.columns.len(), 2);

        let row = PatchPackageRow {
            patch_id: "{11111111-2222-3333-4444-555555555555}".to_string(),
            media: 1,
        };
        let rec = row.to_record();
        let parsed = PatchPackageRow::from_record(&rec);
        assert_eq!(parsed, Ok(row));

        assert!(PatchPackageRow::from_record(&Record::new()).is_err());
        let rec_bad_pk = Record::with_fields(vec![FieldValue::Short(1), FieldValue::Null]);
        assert!(PatchPackageRow::from_record(&rec_bad_pk).is_err());
    }

    /// Tests [`ModuleConfigurationRow`] roundtrip serialization and schema verification.
    #[test]
    fn test_module_configuration_row_roundtrip() {
        let schema = module_configuration_schema();
        assert_eq!(schema.name, "ModuleConfiguration");
        assert_eq!(schema.columns.len(), 9);

        let row = ModuleConfigurationRow {
            name: "PORT_PARAM".to_string(),
            format: 0,
            type_: Some("Integer".to_string()),
            context_data: Some("80;443;8080".to_string()),
            default_value: Some("8080".to_string()),
            attributes: Some(1),
            display_name: Some("Server Port".to_string()),
            description: Some("Target TCP port".to_string()),
            help_keyword: Some("port_help".to_string()),
        };
        let rec = row.to_record();
        let parsed = ModuleConfigurationRow::from_record(&rec);
        assert_eq!(parsed, Ok(row));

        assert!(ModuleConfigurationRow::from_record(&Record::new()).is_err());
        let rec_bad_pk = Record::with_fields(vec![FieldValue::Short(1), FieldValue::Null]);
        assert!(ModuleConfigurationRow::from_record(&rec_bad_pk).is_err());
    }

    /// Tests [`ModuleSubstitutionRow`] roundtrip serialization and schema verification.
    #[test]
    fn test_module_substitution_row_roundtrip() {
        let schema = module_substitution_schema();
        assert_eq!(schema.name, "ModuleSubstitution");
        assert_eq!(schema.columns.len(), 4);

        let row = ModuleSubstitutionRow {
            table: "Property".to_string(),
            row: "PORT".to_string(),
            column: "Value".to_string(),
            value: Some("[=PORT_PARAM]".to_string()),
        };
        let rec = row.to_record();
        let parsed = ModuleSubstitutionRow::from_record(&rec);
        assert_eq!(parsed, Ok(row));

        assert!(ModuleSubstitutionRow::from_record(&Record::new()).is_err());
        let rec_bad_table = Record::with_fields(vec![
            FieldValue::Short(1),
            FieldValue::String("row".to_string()),
            FieldValue::String("col".to_string()),
        ]);
        assert!(ModuleSubstitutionRow::from_record(&rec_bad_table).is_err());
        let rec_bad_row = Record::with_fields(vec![
            FieldValue::String("tbl".to_string()),
            FieldValue::Short(1),
            FieldValue::String("col".to_string()),
        ]);
        assert!(ModuleSubstitutionRow::from_record(&rec_bad_row).is_err());
        let rec_bad_col = Record::with_fields(vec![
            FieldValue::String("tbl".to_string()),
            FieldValue::String("row".to_string()),
            FieldValue::Short(1),
        ]);
        assert!(ModuleSubstitutionRow::from_record(&rec_bad_col).is_err());
    }

    /// Tests [`ModuleIgnoreModularizationRow`] roundtrip serialization and schema verification.
    #[test]
    fn test_module_ignore_modularization_row_roundtrip() {
        let schema = module_ignore_modularization_schema();
        assert_eq!(schema.name, "ModuleIgnoreModularization");
        assert_eq!(schema.columns.len(), 2);

        let row = ModuleIgnoreModularizationRow {
            name: "AppSearch".to_string(),
            type_: Some(1),
        };
        let rec = row.to_record();
        let parsed = ModuleIgnoreModularizationRow::from_record(&rec);
        assert_eq!(parsed, Ok(row));

        assert!(ModuleIgnoreModularizationRow::from_record(&Record::new()).is_err());
        let rec_bad_pk = Record::with_fields(vec![FieldValue::Short(1)]);
        assert!(ModuleIgnoreModularizationRow::from_record(&rec_bad_pk).is_err());
    }

    /// Verifies `ModuleDependency` and `ModuleExclusion` schema definitions, roundtrips, and validation errors.
    fn assert_module_dependency_and_exclusion_roundtrip() {
        let dep_schema = module_dependency_schema();
        assert_eq!(dep_schema.name, "ModuleDependency");
        assert_eq!(dep_schema.columns.len(), 5);
        for req_ver in [Some("2.0.0".to_string()), None] {
            let dep_row = ModuleDependencyRow {
                module_id: "SampleModule.GUID".to_string(),
                module_language: 1033,
                required_id: "ReqModule.GUID".to_string(),
                required_language: 1033,
                required_version: req_ver,
            };
            assert_eq!(
                ModuleDependencyRow::from_record(&dep_row.to_record()),
                Ok(dep_row)
            );
        }
        assert!(ModuleDependencyRow::from_record(&Record::new()).is_err());
        for bad in [
            vec![
                FieldValue::Short(1),
                FieldValue::Short(1033),
                FieldValue::String("Req".to_string()),
                FieldValue::Short(1033),
            ],
            vec![
                FieldValue::String("Mod".to_string()),
                FieldValue::String("BadLang".to_string()),
                FieldValue::String("Req".to_string()),
                FieldValue::Short(1033),
            ],
            vec![
                FieldValue::String("Mod".to_string()),
                FieldValue::Short(1033),
                FieldValue::Short(1),
                FieldValue::Short(1033),
            ],
            vec![
                FieldValue::String("Mod".to_string()),
                FieldValue::Short(1033),
                FieldValue::String("Req".to_string()),
                FieldValue::String("BadLang".to_string()),
            ],
        ] {
            assert!(ModuleDependencyRow::from_record(&Record::with_fields(bad)).is_err());
        }

        let excl_schema = module_exclusion_schema();
        assert_eq!(excl_schema.name, "ModuleExclusion");
        assert_eq!(excl_schema.columns.len(), 6);
        for (vmin, vmax) in [
            (Some("1.0.0".to_string()), Some("2.0.0".to_string())),
            (None, None),
        ] {
            let excl_row = ModuleExclusionRow {
                module_id: "SampleModule.GUID".to_string(),
                module_language: 1033,
                excluded_id: "ExclModule.GUID".to_string(),
                excluded_language: 1033,
                excluded_version_min: vmin,
                excluded_version_max: vmax,
            };
            assert_eq!(
                ModuleExclusionRow::from_record(&excl_row.to_record()),
                Ok(excl_row)
            );
        }
        assert!(ModuleExclusionRow::from_record(&Record::new()).is_err());
        for bad in [
            vec![
                FieldValue::Short(1),
                FieldValue::Short(1033),
                FieldValue::String("Excl".to_string()),
                FieldValue::Short(1033),
            ],
            vec![
                FieldValue::String("Mod".to_string()),
                FieldValue::String("BadLang".to_string()),
                FieldValue::String("Excl".to_string()),
                FieldValue::Short(1033),
            ],
            vec![
                FieldValue::String("Mod".to_string()),
                FieldValue::Short(1033),
                FieldValue::Short(1),
                FieldValue::Short(1033),
            ],
            vec![
                FieldValue::String("Mod".to_string()),
                FieldValue::Short(1033),
                FieldValue::String("Excl".to_string()),
                FieldValue::String("BadLang".to_string()),
            ],
        ] {
            assert!(ModuleExclusionRow::from_record(&Record::with_fields(bad)).is_err());
        }
    }

    /// Tests roundtrip serialization and schema verification for merge module system tables.
    #[test]
    fn test_merge_module_system_tables_roundtrip() {
        let sig_schema = module_signature_schema();
        assert_eq!(sig_schema.name, "ModuleSignature");
        assert_eq!(sig_schema.columns.len(), 3);
        let sig_row = ModuleSignatureRow {
            module_id: "SampleModule.GUID".to_string(),
            language: 1033,
            version: "1.2.3".to_string(),
        };
        assert_eq!(
            ModuleSignatureRow::from_record(&sig_row.to_record()),
            Ok(sig_row)
        );
        assert!(ModuleSignatureRow::from_record(&Record::new()).is_err());
        for bad in [
            vec![
                FieldValue::Short(1),
                FieldValue::Short(1033),
                FieldValue::String("1.0".to_string()),
            ],
            vec![
                FieldValue::String("Mod".to_string()),
                FieldValue::String("BadLang".to_string()),
                FieldValue::String("1.0".to_string()),
            ],
            vec![
                FieldValue::String("Mod".to_string()),
                FieldValue::Short(1033),
                FieldValue::Short(1),
            ],
        ] {
            assert!(ModuleSignatureRow::from_record(&Record::with_fields(bad)).is_err());
        }

        let comp_schema = module_components_schema();
        assert_eq!(comp_schema.name, "ModuleComponents");
        assert_eq!(comp_schema.columns.len(), 3);
        let comp_row = ModuleComponentsRow {
            component: "Comp1.GUID".to_string(),
            module_id: "SampleModule.GUID".to_string(),
            language: 1033,
        };
        assert_eq!(
            ModuleComponentsRow::from_record(&comp_row.to_record()),
            Ok(comp_row)
        );
        assert!(ModuleComponentsRow::from_record(&Record::new()).is_err());
        for bad in [
            vec![
                FieldValue::Short(1),
                FieldValue::String("Mod".to_string()),
                FieldValue::Short(1033),
            ],
            vec![
                FieldValue::String("Comp".to_string()),
                FieldValue::Short(1),
                FieldValue::Short(1033),
            ],
            vec![
                FieldValue::String("Comp".to_string()),
                FieldValue::String("Mod".to_string()),
                FieldValue::String("BadLang".to_string()),
            ],
        ] {
            assert!(ModuleComponentsRow::from_record(&Record::with_fields(bad)).is_err());
        }

        assert_module_dependency_and_exclusion_roundtrip();
    }

    #[test]
    fn test_core_fallback_rows_part3() {
        use crate::database::tables::record::FieldValue;

        let rec = Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]);

        assert!(matches!(
            ComponentRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            FeatureComponentsRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            DirectoryRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            FileRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            FileHashRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            MediaRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            BinaryRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            FontRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            PatchPackageRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            ModuleConfigurationRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            FeatureRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            ModuleSubstitutionRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            ModuleIgnoreModularizationRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            ModuleSignatureRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            ModuleComponentsRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            ModuleDependencyRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
        assert!(matches!(
            ModuleExclusionRow::from_record(&rec),
            Err(MsiError::Validation { .. })
        ));
    }

    #[test]
    fn test_virtual_streams_and_storages_schemas() {
        let streams = streams_schema();
        assert_eq!(streams.name, "_Streams");
        assert_eq!(streams.columns.len(), 2);
        assert_eq!(
            streams.columns.first().map(|v| v.name.as_str()),
            Some("Name")
        );
        assert!(streams.columns.first().is_some_and(|v| v.primary_key));
        assert_eq!(
            streams.columns.get(1).map(|v| v.name.as_str()),
            Some("Data")
        );
        assert_eq!(
            streams.columns.get(1).map(|v| &v.data_type),
            Some(&(DataType::Stream))
        );

        let storages = storages_schema();
        assert_eq!(storages.name, "_Storages");
        assert_eq!(storages.columns.len(), 2);
        assert_eq!(
            storages.columns.first().map(|v| v.name.as_str()),
            Some("Name")
        );
        assert!(storages.columns.first().is_some_and(|v| v.primary_key));
        assert_eq!(
            storages.columns.get(1).map(|v| v.name.as_str()),
            Some("Data")
        );
        assert_eq!(
            storages.columns.get(1).map(|v| &v.data_type),
            Some(&(DataType::Stream))
        );

        let comp = ComponentRow {
            component: ComponentName::from_static("CompTyped"),
            component_id: None,
            directory: DirectoryId::from_static("TARGETDIR"),
            attributes: 0x0100,
            condition: None,
            key_path: None,
        };
        assert_eq!(comp.typed_attributes().bits(), 0x0100);

        let feat = FeatureRow {
            feature: FeatureName::from_static("FeatTyped"),
            feature_parent: None,
            title: None,
            description: None,
            display: None,
            level: 1,
            directory: None,
            attributes: 0x0008,
        };
        assert_eq!(feat.typed_attributes().bits(), 0x0008);
    }
}
