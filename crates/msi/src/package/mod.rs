//! High-level MSI package types, binary CFB serialization/deserialization, and builder.
//!
//! Organizes package management across focused submodules:
//! - [`metadata`]: [`ProductVersion`] and [`PackageMetadata`] plus database metadata extractors.
//! - [`validation`]: Builder identity validation and summary stream synthesis rules.
//! - [`builder`]: Fluent [`PackageBuilder`] API for constructing validated [`Package`]s.
//! - [`reader`]: CFB container and column-major MSI table deserialization (`Package::open`, `Package::from_bytes`).
//! - [`writer`]: CFB container and system catalog serialization (`Package::save`, `Package::to_bytes`).

pub mod builder;
pub mod metadata;
pub mod reader;
pub mod validation;
pub mod writer;

pub use builder::PackageBuilder;
pub use metadata::{PackageMetadata, ProductVersion};

use crate::database::summary_info::SummaryInfo;
use crate::database::{Database, LinkedDatabase};
use crate::error::Result;
use crate::package::metadata::synthesize_from_database;
use crate::package::reader::{open_package_file, read_package_from_bytes};
use crate::package::writer::{save_package_file, write_package_to_bytes};
use std::collections::HashMap;
use std::path::Path;

/// Complete in-memory representation of a Windows Installer (`.msi`) package.
///
/// Encapsulates [`PackageMetadata`], the relational [`Database`] (including canonical
/// `_Streams` cabinets and `_Storages` sub-storages), and OLE [`SummaryInfo`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// High-level package identity metadata.
    pub(crate) metadata: PackageMetadata,
    /// Relational database holding all tables, schemas, canonical streams, and storages.
    pub(crate) database: Database,
    /// OLE `\u{0005}SummaryInformation` property set metadata.
    pub(crate) summary_info: SummaryInfo,
}

impl Package {
    /// Creates a [`Package`] from its component subsystems, merging `embedded_cabinets`
    /// into the canonical [`Database::embedded_cabinets`] stream store.
    ///
    /// # Arguments
    ///
    /// * `metadata` - High-level package identity metadata.
    /// * `database` - Relational database containing tables, schemas, and streams.
    /// * `summary_info` - OLE Summary Information stream properties.
    /// * `embedded_cabinets` - Additional cabinet payloads merged into `database.embedded_cabinets`.
    ///
    /// # Returns
    ///
    /// Constructed [`Package`] instance.
    #[must_use]
    pub fn new(
        metadata: PackageMetadata,
        mut database: LinkedDatabase,
        summary_info: SummaryInfo,
        embedded_cabinets: HashMap<String, Vec<u8>>,
    ) -> Self {
        database.embedded_cabinets.extend(embedded_cabinets);
        Self {
            metadata,
            database,
            summary_info,
        }
    }

    /// Constructs a [`Package`] from a [`LinkedDatabase`] and embedded cabinet map,
    /// synthesizing [`PackageMetadata`] and [`SummaryInfo`] from database properties.
    ///
    /// # Arguments
    ///
    /// * `database` - Relational [`LinkedDatabase`] populated with MSI tables.
    /// * `embedded_cabinets` - Map of cabinet stream names to compressed byte payloads.
    ///
    /// # Returns
    ///
    /// Constructed [`Package`] with synthesized metadata and summary stream.
    #[must_use]
    pub fn from_database(
        mut database: LinkedDatabase,
        embedded_cabinets: HashMap<String, Vec<u8>>,
    ) -> Self {
        let (metadata, summary_info) = synthesize_from_database(&database, &embedded_cabinets);
        if let Some(prop_rows) = database.tables.get_mut("Property") {
            prop_rows.retain(|rec| {
                !matches!(
                    rec.get(0),
                    Some(crate::database::FieldValue::String(k))
                        if matches!(
                            k.as_str(),
                            "ProductPlatform"
                                | "InstallerVersion"
                                | "ProductCompressed"
                                | "ProductDescription"
                                | "ProductComments"
                                | "ProductKeywords"
                                | "ProductCodepage"
                                | "SummaryTemplate"
                                | "SummaryCodepage"
                                | "InstallPrivileges"
                        )
                )
            });
        }
        Self::new(metadata, database, summary_info, embedded_cabinets)
    }

    /// Returns an immutable reference to the package's [`PackageMetadata`].
    ///
    /// # Returns
    ///
    /// Reference to [`PackageMetadata`].
    #[must_use]
    pub const fn metadata(&self) -> &PackageMetadata {
        &self.metadata
    }

    /// Returns a mutable reference to the package's [`PackageMetadata`].
    ///
    /// # Returns
    ///
    /// Mutable reference to [`PackageMetadata`].
    pub const fn metadata_mut(&mut self) -> &mut PackageMetadata {
        &mut self.metadata
    }

    /// Returns an immutable reference to the relational [`LinkedDatabase`].
    ///
    /// # Returns
    ///
    /// Reference to the inner [`LinkedDatabase`].
    #[must_use]
    pub const fn database(&self) -> &LinkedDatabase {
        &self.database
    }

    /// Returns a mutable reference to the relational [`LinkedDatabase`].
    ///
    /// # Returns
    ///
    /// Mutable reference to the inner [`LinkedDatabase`].
    pub const fn database_mut(&mut self) -> &mut LinkedDatabase {
        &mut self.database
    }

    /// Returns an immutable reference to the OLE [`SummaryInfo`] properties.
    ///
    /// # Returns
    ///
    /// Reference to [`SummaryInfo`].
    #[must_use]
    pub const fn summary_info(&self) -> &SummaryInfo {
        &self.summary_info
    }

    /// Returns a mutable reference to the OLE [`SummaryInfo`] properties.
    ///
    /// # Returns
    ///
    /// Mutable reference to [`SummaryInfo`].
    pub const fn summary_info_mut(&mut self) -> &mut SummaryInfo {
        &mut self.summary_info
    }

    /// Returns an immutable reference to the canonical embedded cabinet stream map.
    ///
    /// # Returns
    ///
    /// Reference to `Database::embedded_cabinets`.
    #[must_use]
    pub const fn embedded_cabinets(&self) -> &HashMap<String, Vec<u8>> {
        &self.database.embedded_cabinets
    }

    /// Returns a mutable reference to the canonical embedded cabinet stream map.
    ///
    /// # Returns
    ///
    /// Mutable reference to `Database::embedded_cabinets`.
    pub const fn embedded_cabinets_mut(&mut self) -> &mut HashMap<String, Vec<u8>> {
        &mut self.database.embedded_cabinets
    }

    /// Inserts or replaces an embedded cabinet stream in `Database::embedded_cabinets`.
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream name (such as `#cab1.cab` or `cab1.cab`).
    /// * `data` - Compressed cabinet archive bytes.
    pub fn add_embedded_cabinet(&mut self, name: impl Into<String>, data: Vec<u8>) {
        self.database.embedded_cabinets.insert(name.into(), data);
    }

    /// Looks up an embedded cabinet stream by name, tolerating optional `#` prefixes.
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream name with or without a leading `#`.
    ///
    /// # Returns
    ///
    /// `Some(&[u8])` slice when present in `Database::embedded_cabinets`, or `None` if absent.
    #[must_use]
    pub fn get_embedded_cabinet(&self, name: &str) -> Option<&[u8]> {
        if let Some(cab) = self.database.embedded_cabinets.get(name) {
            return Some(cab.as_slice());
        }
        let stripped = name.strip_prefix('#').unwrap_or(name);
        if let Some(cab) = self.database.embedded_cabinets.get(stripped) {
            return Some(cab.as_slice());
        }
        let prefixed = format!("#{stripped}");
        self.database
            .embedded_cabinets
            .get(&prefixed)
            .map(Vec::as_slice)
    }

    /// Creates a default [`PackageBuilder`] for authoring a new MSI package.
    ///
    /// # Returns
    ///
    /// Empty [`PackageBuilder`] instance.
    #[must_use]
    pub fn builder() -> PackageBuilder {
        PackageBuilder::default()
    }

    /// Deserializes an MSI [`Package`] from an in-memory byte slice containing a CFB container.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw Compound File Binary container bytes of the `.msi` package.
    ///
    /// # Returns
    ///
    /// Parsed in-memory [`Package`] containing tables, summary info, and embedded streams.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if the CFB container header/FAT, `_StringPool`, or `_Columns` catalog is corrupt.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        read_package_from_bytes(bytes)
    }

    /// Loads and parses an MSI [`Package`] from a file on disk.
    ///
    /// # Arguments
    ///
    /// * `path` - Filesystem path to the `.msi` package file.
    ///
    /// # Returns
    ///
    /// Parsed [`Package`] loaded from `path`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError::Io`] on filesystem read failure or CFB/database [`crate::MsiError`] variants on corrupt data.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        open_package_file(path.as_ref())
    }

    /// Serializes the entire [`Package`] into an in-memory Version 4 CFB binary container.
    ///
    /// # Returns
    ///
    /// Raw byte vector representing a valid Windows Installer `.msi` file.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if record serialization, MSI stream name encoding, or CFB sibling staging fails.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        write_package_to_bytes(self)
    }

    /// Serializes and writes the [`Package`] to a destination `.msi` file on disk.
    ///
    /// # Arguments
    ///
    /// * `path` - Destination filesystem path for the serialized `.msi` file.
    ///
    /// # Returns
    ///
    /// `Ok(())` when serialization and disk write complete cleanly.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] on table/CFB serialization failure or [`crate::MsiError::Io`] on write failure.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        save_package_file(self, path.as_ref())
    }
}

impl Default for Package {
    /// Creates a default empty [`Package`] backed by [`LinkedDatabase::default`].
    ///
    /// # Returns
    ///
    /// Empty [`Package`] with default synthesized metadata and summary info.
    fn default() -> Self {
        Self::from_database(LinkedDatabase::default(), HashMap::new())
    }
}

#[cfg(test)]
mod tests_builder;
#[cfg(test)]
mod tests_catalog;
#[cfg(test)]
mod tests_io;
