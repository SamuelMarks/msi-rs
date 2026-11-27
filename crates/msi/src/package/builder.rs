//! Fluent [`PackageBuilder`] API for authoring validated [`Package`] instances.
//!
//! Supports configuring package identity, processor [`Architecture`], LCIDs,
//! directories, bitness-aware components, features, files, media rows, custom
//! records, and embedded cabinet payloads.

use crate::database::summary_info::{Architecture, ComponentBitnessRule};
use crate::database::tables::core::{
    ComponentRow, DirectoryRow, FeatureRow, FileRow, MediaRow, PropertyRow,
};
use crate::database::tables::record::Record;
use crate::database::tables::types::{ComponentGuid, ComponentName, DirectoryId, PropertyName};
use crate::database::LinkedDatabase;
use crate::error::Result;
use crate::package::metadata::ProductVersion;
use crate::package::validation::{
    build_summary_info, resolve_builder_architecture, validate_builder_metadata,
};
use crate::package::Package;
use std::collections::{HashMap, HashSet};

/// Fluent builder for constructing and validating a [`Package`].
#[derive(Debug, Default, Clone)]
pub struct PackageBuilder {
    /// Staged `ProductName` value.
    product_name: Option<String>,
    /// Staged `Manufacturer` value.
    manufacturer: Option<String>,
    /// Staged `ProductVersion` value.
    version: Option<ProductVersion>,
    /// Staged `ProductCode` GUID string.
    product_code: Option<String>,
    /// Optional `UpgradeCode` GUID string.
    upgrade_code: Option<String>,
    /// Additional public and private `(Property, Value)` pairs.
    properties: Vec<(String, String)>,
    /// Staged `Directory` table rows.
    directories: Vec<DirectoryRow>,
    /// Staged `Component` table rows.
    components: Vec<ComponentRow>,
    /// Staged `Feature` table rows.
    features: Vec<FeatureRow>,
    /// Staged `File` table rows.
    files: Vec<FileRow>,
    /// Staged `Media` table rows.
    media: Vec<MediaRow>,
    /// Optional explicit target processor [`Architecture`].
    platform: Option<Architecture>,
    /// Optional explicit minimum installer schema version (`PID_PAGECOUNT`).
    installer_version: Option<i32>,
    /// Explicit numeric LCIDs for `PID_TEMPLATE`.
    languages: Vec<u16>,
    /// Component identifiers explicitly marked 32-bit via [`ComponentBitnessRule::Always32`].
    explicit_32bit_components: HashSet<String>,
    /// Optional raw `PID_TEMPLATE` summary string override.
    template: Option<String>,
    /// Arbitrary records staged by destination table name.
    custom_records: HashMap<String, Vec<Record>>,
    /// Embedded cabinet archive byte streams keyed by stream name.
    embedded_cabinets: HashMap<String, Vec<u8>>,
}

impl PackageBuilder {
    /// Sets the target processor [`Architecture`] for `PID_TEMPLATE` and component bitness.
    ///
    /// # Arguments
    ///
    /// * `arch` - Target processor [`Architecture`].
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `platform` set to `arch`.
    #[must_use]
    pub const fn platform(mut self, arch: Architecture) -> Self {
        self.platform = Some(arch);
        self
    }

    /// Sets the target processor [`Architecture`] (alias for [`PackageBuilder::platform`]).
    ///
    /// # Arguments
    ///
    /// * `arch` - Target processor [`Architecture`].
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `platform` set to `arch`.
    #[must_use]
    pub const fn architecture(mut self, arch: Architecture) -> Self {
        self.platform = Some(arch);
        self
    }

    /// Sets the minimum Windows Installer schema version (`PID_PAGECOUNT`, e.g. `200` or `500`).
    ///
    /// # Arguments
    ///
    /// * `version` - [`crate::InstallerVersion`] or raw integer schema version.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `installer_version` configured.
    #[must_use]
    pub fn installer_version(mut self, version: impl Into<crate::InstallerVersion>) -> Self {
        self.installer_version = Some(version.into().value());
        self
    }

    /// Appends a Windows locale identifier (LCID) to the package's `PID_TEMPLATE` language list.
    ///
    /// # Arguments
    ///
    /// * `lang_id` - [`crate::LanguageId`] or raw `u16` LCID (such as `1033` for `en-US`).
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `lang_id` appended.
    #[must_use]
    pub fn add_language(mut self, lang_id: impl Into<crate::LanguageId>) -> Self {
        self.languages.push(lang_id.into().value());
        self
    }

    /// Replaces the package's `PID_TEMPLATE` language list with `langs`.
    ///
    /// # Arguments
    ///
    /// * `langs` - Ordered list of numeric Windows LCIDs.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `languages` replaced.
    #[must_use]
    pub fn languages(mut self, langs: Vec<u16>) -> Self {
        self.languages = langs;
        self
    }

    /// Sets an explicit raw `PID_TEMPLATE` summary string (for example `"x64;1033"`).
    ///
    /// # Arguments
    ///
    /// * `template` - Raw `PID_TEMPLATE` platform and language string.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `template` override set.
    #[must_use]
    pub fn template(mut self, template: impl Into<String>) -> Self {
        self.template = Some(template.into());
        self
    }

    /// Sets the friendly `ProductName` property.
    ///
    /// # Arguments
    ///
    /// * `name` - Display title of the installed product.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `product_name` set.
    #[must_use]
    pub fn product_name(mut self, name: impl Into<String>) -> Self {
        self.product_name = Some(name.into());
        self
    }

    /// Sets the `Manufacturer` vendor property.
    ///
    /// # Arguments
    ///
    /// * `manufacturer` - Publisher or organization name.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `manufacturer` set.
    #[must_use]
    pub fn manufacturer(mut self, manufacturer: impl Into<String>) -> Self {
        self.manufacturer = Some(manufacturer.into());
        self
    }

    /// Sets the structured `ProductVersion` property.
    ///
    /// # Arguments
    ///
    /// * `version` - Validated [`ProductVersion`] instance.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `version` set.
    #[must_use]
    pub const fn version(mut self, version: ProductVersion) -> Self {
        self.version = Some(version);
        self
    }

    /// Sets the `ProductCode` GUID string.
    ///
    /// # Arguments
    ///
    /// * `code` - Braced `ProductCode` GUID string.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `product_code` set.
    #[must_use]
    pub fn product_code(mut self, code: impl Into<String>) -> Self {
        self.product_code = Some(code.into());
        self
    }

    /// Sets the optional `UpgradeCode` family GUID string.
    ///
    /// # Arguments
    ///
    /// * `code` - Braced `UpgradeCode` GUID string.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `upgrade_code` set.
    #[must_use]
    pub fn upgrade_code(mut self, code: impl Into<String>) -> Self {
        self.upgrade_code = Some(code.into());
        self
    }

    /// Sets `ProductCode` from a strongly-typed [`crate::Guid`].
    ///
    /// # Arguments
    ///
    /// * `guid` - Validated product [`crate::Guid`].
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with canonical braced `product_code`.
    #[must_use]
    pub fn product_guid(mut self, guid: crate::Guid) -> Self {
        self.product_code = Some(guid.to_string());
        self
    }

    /// Sets `UpgradeCode` from a strongly-typed [`crate::Guid`].
    ///
    /// # Arguments
    ///
    /// * `guid` - Validated upgrade family [`crate::Guid`].
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with canonical braced `upgrade_code`.
    #[must_use]
    pub fn upgrade_guid(mut self, guid: crate::Guid) -> Self {
        self.upgrade_code = Some(guid.to_string());
        self
    }

    /// Appends a custom `(Property, Value)` entry to the `Property` table.
    ///
    /// # Arguments
    ///
    /// * `name` - MSI property identifier.
    /// * `value` - String value assigned to `name`.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with the property queued.
    #[must_use]
    pub fn add_property(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.properties.push((name.into(), value.into()));
        self
    }

    /// Appends a [`DirectoryRow`] to the `Directory` table.
    ///
    /// # Arguments
    ///
    /// * `directory` - Validated [`DirectoryRow`] definition.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `directory` queued.
    #[must_use]
    pub fn add_directory(mut self, directory: DirectoryRow) -> Self {
        self.directories.push(directory);
        self
    }

    /// Appends a [`ComponentRow`] to the `Component` table.
    ///
    /// Automatically sets `msidbComponentAttributes64bit` (`0x0100`) when a 64-bit
    /// [`Architecture`] is already configured on the builder.
    ///
    /// # Arguments
    ///
    /// * `component` - Validated [`ComponentRow`] definition.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `component` queued.
    #[must_use]
    pub fn add_component(mut self, mut component: ComponentRow) -> Self {
        if self.platform.is_some_and(Architecture::is_64bit) {
            component.attributes |= 0x0100;
        }
        self.components.push(component);
        self
    }

    /// Appends a validated component definition governed by an explicit [`ComponentBitnessRule`].
    ///
    /// # Arguments
    ///
    /// * `id` - Component primary key identifier.
    /// * `guid` - Component GUID (`""` for unmanaged, `"*"` / `"?"` for deterministic v5 GUID, or braced GUID).
    /// * `directory` - Destination directory identifier in the `Directory` table.
    /// * `bitness` - Bitness policy ([`ComponentBitnessRule::Default`], [`ComponentBitnessRule::Always32`], or [`ComponentBitnessRule::Always64`]).
    /// * `attributes` - Base `Component.Attributes` bitmask prior to bitness adjustment.
    /// * `condition` - Optional conditional expression gating component installation.
    /// * `key_path` - Optional keypath file or registry identifier.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with the constructed [`ComponentRow`] queued.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError::Validation`] if `id`, `directory`, or `guid` is malformed.
    #[allow(
        clippy::too_many_arguments,
        reason = "Function signature mirrors multi-column MSI table schema or Win32/C-ABI export contract"
    )]
    pub fn add_component_with_bitness(
        mut self,
        id: &str,
        guid: &str,
        directory: &str,
        bitness: ComponentBitnessRule,
        attributes: i16,
        condition: Option<&str>,
        key_path: Option<&str>,
    ) -> Result<Self> {
        let comp_name = ComponentName::new(id)?;
        let dir_id = DirectoryId::new(directory)?;
        let effective_arch = self.platform.unwrap_or(Architecture::X86);
        let is_64 = bitness.resolve_is_64bit(effective_arch);
        let comp_guid = match guid {
            "" => None,
            "*" | "?" => {
                let seed = if is_64 {
                    format!("{}_{}", dir_id.as_str(), effective_arch.as_wix_str())
                } else {
                    dir_id.as_str().to_string()
                };
                Some(ComponentGuid::generate_deterministic(&seed, id))
            }
            g => Some(ComponentGuid::parse(g)?),
        };
        let mut final_attrs = attributes;
        match bitness {
            ComponentBitnessRule::Always64 => {
                final_attrs |= 0x0100;
            }
            ComponentBitnessRule::Always32 => {
                final_attrs &= !0x0100;
                self.explicit_32bit_components.insert(id.to_string());
            }
            ComponentBitnessRule::Default => {
                if is_64 {
                    final_attrs |= 0x0100;
                }
            }
        }
        self.components.push(ComponentRow {
            component: comp_name,
            component_id: comp_guid,
            directory: dir_id,
            attributes: final_attrs,
            condition: condition.map(ToString::to_string),
            key_path: key_path.map(ToString::to_string),
        });
        Ok(self)
    }

    /// Appends a [`FeatureRow`] to the `Feature` table.
    ///
    /// # Arguments
    ///
    /// * `feature` - Validated [`FeatureRow`] definition.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `feature` queued.
    #[must_use]
    pub fn add_feature(mut self, feature: FeatureRow) -> Self {
        self.features.push(feature);
        self
    }

    /// Appends a [`FileRow`] to the `File` table.
    ///
    /// # Arguments
    ///
    /// * `file` - Validated [`FileRow`] definition.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `file` queued.
    #[must_use]
    pub fn add_file(mut self, file: FileRow) -> Self {
        self.files.push(file);
        self
    }

    /// Appends a [`MediaRow`] to the `Media` table.
    ///
    /// # Arguments
    ///
    /// * `media` - Validated [`MediaRow`] definition.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `media` queued.
    #[must_use]
    pub fn add_media(mut self, media: MediaRow) -> Self {
        self.media.push(media);
        self
    }

    /// Embeds a raw cabinet archive stream (such as `#cab1.cab`) into the package.
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream identifier.
    /// * `data` - Compressed cabinet archive byte payload.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with the cabinet payload staged.
    #[must_use]
    pub fn add_embedded_cabinet(mut self, name: impl Into<String>, data: Vec<u8>) -> Self {
        self.embedded_cabinets.insert(name.into(), data);
        self
    }

    /// Appends an arbitrary [`Record`] to the specified database table.
    ///
    /// # Arguments
    ///
    /// * `table` - Destination MSI table name.
    /// * `record` - Row [`Record`] matching the destination table schema.
    ///
    /// # Returns
    ///
    /// Updated [`PackageBuilder`] with `record` staged under `table`.
    #[must_use]
    pub fn add_record(mut self, table: impl Into<String>, record: Record) -> Self {
        self.custom_records
            .entry(table.into())
            .or_default()
            .push(record);
        self
    }

    /// Validates all required identity fields and constructs the in-memory [`Package`].
    ///
    /// # Returns
    ///
    /// Validated [`Package`] populated with tables, summary info, and embedded cabinets.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError::Validation`] if `ProductName`, `Manufacturer`,
    /// `ProductVersion`, `ProductCode`, or any staged `PropertyName` is missing or invalid.
    pub fn build(self) -> Result<Package> {
        let metadata = validate_builder_metadata(
            self.product_name.as_deref(),
            self.manufacturer.as_deref(),
            self.version,
            self.product_code.as_deref(),
        )?;

        let mut properties = vec![
            (
                "ProductName".to_string(),
                metadata.product_name().to_string(),
            ),
            (
                "Manufacturer".to_string(),
                metadata.manufacturer().to_string(),
            ),
            ("ProductVersion".to_string(), metadata.version().to_string()),
            (
                "ProductCode".to_string(),
                metadata.product_code().to_string(),
            ),
        ];
        if let Some(upg) = self.upgrade_code {
            properties.push(("UpgradeCode".to_string(), upg));
        }
        properties.extend(self.properties);

        let arch = resolve_builder_architecture(self.platform, &properties);
        let mut database = LinkedDatabase::default();

        for (k, v) in &properties {
            let prop = PropertyName::new(k.clone())?;
            database.add_record(
                "Property",
                PropertyRow {
                    property: prop,
                    value: v.clone(),
                }
                .to_record(),
            );
        }

        for dir in self.directories {
            database.add_record("Directory", dir.to_record());
        }
        for mut comp in self.components {
            if arch.is_64bit()
                && !self
                    .explicit_32bit_components
                    .contains(comp.component.as_str())
            {
                comp.attributes |= 0x0100;
            }
            database.add_record("Component", comp.to_record());
        }
        for feat in self.features {
            database.add_record("Feature", feat.to_record());
        }
        for file in self.files {
            database.add_record("File", file.to_record());
        }
        for media_row in self.media {
            database.add_record("Media", media_row.to_record());
        }
        for (tbl, recs) in self.custom_records {
            for rec in recs {
                database.add_record(&tbl, rec);
            }
        }

        let summary_info = build_summary_info(
            &metadata,
            arch,
            self.languages,
            self.template,
            self.installer_version,
            &properties,
        );

        Ok(Package::new(
            metadata,
            database,
            summary_info,
            self.embedded_cabinets,
        ))
    }
}
