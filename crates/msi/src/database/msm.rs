//! Merge Module (`.msm`) ingestion, symbol modularization, and database merging.

use crate::database::memory::LinkedDatabase;
use crate::database::standard_defs::STANDARD_DIRECTORIES;
use crate::database::summary_info::Architecture;
use crate::database::tables::record::FieldValue;
use crate::error::Result;
use crate::package::Package;
use std::collections::HashSet;
use std::path::Path;

/// Modularizes an identifier by appending the module GUID, unless excluded.
///
/// # Arguments
///
/// * `ident` - Identifier to modularize.
/// * `module_guid` - Module GUID suffix.
/// * `ignore_set` - Set of identifiers excluded from modularization.
///
/// # Returns
///
/// Modularized string.
#[must_use]
pub fn modularize_identifier<S: ::std::hash::BuildHasher>(
    ident: &str,
    module_guid: &str,
    ignore_set: &HashSet<String, S>,
) -> String {
    if ident.is_empty()
        || ident == "TARGETDIR"
        || STANDARD_DIRECTORIES.iter().any(|d| d.id == ident)
        || ignore_set.contains(ident)
        || ident.ends_with(&format!(".{module_guid}"))
    {
        ident.to_string()
    } else {
        format!("{ident}.{module_guid}")
    }
}

/// An ingested Merge Module (`.msm`) containing modularized installation data.
#[derive(Debug, Clone)]
pub struct MergeModule {
    /// Module identifier (e.g. `MyModule.12345678_1234_1234_1234_1234567890AB`).
    pub id: String,
    /// Default language code.
    pub language: i16,
    /// Module version.
    pub version: String,
    /// Relational database containing module records.
    pub database: LinkedDatabase,
}

impl MergeModule {
    /// Constructs a [`MergeModule`] from an existing [`LinkedDatabase`].
    ///
    /// Inspects the `ModuleSignature` table to determine ID, language, and version.
    ///
    /// # Arguments
    ///
    /// * `database` - In-memory relational database.
    ///
    /// # Returns
    ///
    /// A new [`MergeModule`].
    #[must_use]
    pub fn from_database(database: LinkedDatabase) -> Self {
        let mut id = "Module".to_string();
        let mut language = 1033;
        let mut version = "1.0.0".to_string();

        let sig_records = database.get_records("ModuleSignature");
        if let Some(first) = sig_records.first() {
            if let Some(FieldValue::String(m_id)) = first.get(0) {
                id.clone_from(m_id);
            }
            if let Some(FieldValue::Short(l)) = first.get(1) {
                language = *l;
            }
            if let Some(FieldValue::String(v)) = first.get(2) {
                version.clone_from(v);
            }
        }

        Self {
            id,
            language,
            version,
            database,
        }
    }

    /// Loads a [`MergeModule`] from raw `.msm` binary bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw `.msm` file bytes (CFB container).
    ///
    /// # Returns
    ///
    /// Parsed [`MergeModule`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] on container parsing or database deserialization failure.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let pkg = Package::from_bytes(bytes)?;
        Ok(Self::from_database(pkg.database().clone()))
    }

    /// Loads a [`MergeModule`] from a filesystem path.
    ///
    /// # Arguments
    ///
    /// * `path` - Filesystem path to the `.msm` file.
    ///
    /// # Returns
    ///
    /// Parsed [`MergeModule`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] on file I/O, container parsing, or database error.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_path(path.as_ref())
    }

    /// Internal non-generic helper for opening a merge module from a path.
    ///
    /// # Arguments
    ///
    /// * `path` - Filesystem path to the `.msm` merge module archive.
    ///
    /// # Returns
    ///
    /// Loaded [`MergeModule`] backed by the opened package database.
    fn open_path(path: &Path) -> Result<Self> {
        let pkg = Package::open(path)?;
        Ok(Self::from_database(pkg.database().clone()))
    }

    /// Extracts the module GUID suffix used for symbol modularization.
    ///
    /// # Returns
    ///
    /// Module GUID string slice.
    #[must_use]
    pub fn guid(&self) -> &str {
        if let Some((_, suffix)) = self.id.rsplit_once('.') {
            suffix
        } else {
            &self.id
        }
    }

    /// Determines the target processor [`Architecture`] declared by this [`MergeModule`], if any.
    ///
    /// Inspects `ModulePlatform` / `Platform` in the `Property` table, or falls back to
    /// checking whether any component in the `Component` table has `msidbComponentAttributes64bit` (`0x0100`) set.
    ///
    /// # Returns
    ///
    /// `Some(Architecture)` if an architecture or 64-bit component bitness is detected; `None` otherwise.
    #[must_use]
    pub fn architecture(&self) -> Option<Architecture> {
        let prop_arch = self.database.get_records("Property").iter().find_map(|r| {
            let k = r.get(0).map_or_else(String::new, ToString::to_string);
            let v = r.get(1).map_or_else(String::new, ToString::to_string);
            (k == "ModulePlatform" || k == "Platform" || k == "ProductPlatform")
                .then(|| Architecture::parse(&v).ok())
                .flatten()
        });
        if prop_arch.is_some() {
            return prop_arch;
        }
        let has_64bit_comp = self
            .database
            .get_records("Component")
            .iter()
            .any(|r| matches!(r.get(3), Some(FieldValue::Short(a)) if (a & 0x0100) != 0));
        has_64bit_comp.then_some(Architecture::X64)
    }
}

impl Default for MergeModule {
    /// Creates a default empty [`MergeModule`].
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    fn default() -> Self {
        Self::from_database(LinkedDatabase::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::tables::record::Record;
    use crate::package::ProductVersion;
    use std::collections::HashMap;

    /// Populates `Directory`, `CustomAction`, `Component`, `File`, and `Property` rows in `source_msm_db`.
    fn populate_source_msm_entities(source_msm_db: &mut LinkedDatabase) {
        source_msm_db.add_record(
            "ModuleSignature",
            Record::with_fields(vec![
                FieldValue::String("ModuleA.GUID_ABC".to_string()),
                FieldValue::Short(1033),
                FieldValue::String("1.0.0".to_string()),
            ]),
        );
        for (dir_id, parent, default_dir) in [
            (Some("TARGETDIR"), None, "SourceDir"),
            (None, None, "BothNull"),
            (Some("ModuleDir"), Some("TARGETDIR"), "ModSubDir"),
            (Some("SubModDir"), Some("ModuleDir"), "Sub"),
            (Some("NullParentDir"), None, "NullDir"),
            (Some("EmptyParentDir"), Some(""), "Empty"),
            (Some("AlreadyTargetParentDir"), Some("INSTALLFOLDER"), "Atp"),
        ] {
            source_msm_db.add_record(
                "Directory",
                Record::with_fields(vec![
                    dir_id.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    parent.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    FieldValue::String(default_dir.to_string()),
                ]),
            );
        }
        source_msm_db.add_record(
            "CustomAction",
            Record::with_fields(vec![
                FieldValue::String("ModCA".to_string()),
                FieldValue::Short(1),
                FieldValue::String("Target".to_string()),
                FieldValue::Null,
            ]),
        );
        source_msm_db.add_record(
            "CustomAction",
            Record::with_fields(vec![
                FieldValue::Null,
                FieldValue::Short(1),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        source_msm_db.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("ModComp".to_string()),
                FieldValue::String("{11111111-1111-1111-1111-111111111111}".to_string()),
                FieldValue::String("ModuleDir".to_string()),
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::String("ModFile".to_string()),
            ]),
        );
        source_msm_db.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        source_msm_db.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String("ModFile".to_string()),
                FieldValue::String("ModComp".to_string()),
                FieldValue::String("modfile.dll".to_string()),
                FieldValue::Long(1024),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(1),
            ]),
        );
        source_msm_db.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Long(0),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(1),
            ]),
        );
    }

    /// Populates `Property`, `ModuleConfiguration`, `ModuleSubstitution`, and `ModuleIgnoreModularization` rows.
    fn populate_source_msm_substitutions(source_msm_db: &mut LinkedDatabase) {
        for (prop, val) in [
            ("SERVICE_PORT", "DEFAULT_PORT"),
            ("OTHER_PORT", "DEF_OTHER"),
            ("DEF_PORT", "NO_DEF"),
        ] {
            source_msm_db.add_record(
                "Property",
                Record::with_fields(vec![
                    FieldValue::String(prop.to_string()),
                    FieldValue::String(val.to_string()),
                ]),
            );
        }
        source_msm_db.add_record(
            "ModuleInstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String("MyModAction".to_string()),
                FieldValue::Short(100),
                FieldValue::String("BaseAction".to_string()),
                FieldValue::Short(1),
                FieldValue::String("MOD_COND".to_string()),
            ]),
        );
        source_msm_db.add_record(
            "ModuleConfiguration",
            Record::with_fields(vec![
                FieldValue::String("DEFAULT_PORT".to_string()),
                FieldValue::String("Text".to_string()),
                FieldValue::String("Integer".to_string()),
                FieldValue::Null,
                FieldValue::String("8080".to_string()),
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        for (tbl, row_key, col, val) in [
            (
                Some("Property"),
                Some("DEF_PORT"),
                Some("Value"),
                Some("[=DEFAULT_PORT]"),
            ),
            (
                Some("Property"),
                Some("SERVICE_PORT"),
                Some("Value"),
                Some("[=CONFIG_PORT]"),
            ),
            (
                Some("Property"),
                Some("OTHER_PORT"),
                Some("Value"),
                Some("[CONFIG_PORT]"),
            ),
            (Some("Property"), Some("NULL_PORT"), Some("Value"), None),
            (
                Some("Property"),
                Some("KEY"),
                Some("NoSuchCol"),
                Some("VAL"),
            ),
            (Some("Feature"), Some("KEY"), Some("Feature"), Some("VAL")),
            (Some("NoSuchTable"), Some("KEY"), Some("Value"), Some("VAL")),
            (None, None, None, None),
        ] {
            source_msm_db.add_record(
                "ModuleSubstitution",
                Record::with_fields(vec![
                    tbl.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    row_key.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    col.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    val.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                ]),
            );
        }
        source_msm_db.add_record(
            "ModuleIgnoreModularization",
            Record::with_fields(vec![
                FieldValue::String("SERVICE_PORT".to_string()),
                FieldValue::Short(1),
            ]),
        );
        source_msm_db.add_record(
            "ModuleIgnoreModularization",
            Record::with_fields(vec![FieldValue::Null, FieldValue::Short(1)]),
        );
    }

    /// Exercises `modularize_identifier` and `MergeModule` construction/loading from memory and disk.
    fn assert_merge_module_identifiers_and_io() {
        let mut ignore_set = HashSet::new();
        ignore_set.insert("IgnoredComp".to_string());
        assert_eq!(
            modularize_identifier("Comp1", "GUID1", &ignore_set),
            "Comp1.GUID1"
        );
        assert_eq!(modularize_identifier("", "GUID1", &ignore_set), "");
        assert_eq!(
            modularize_identifier("TARGETDIR", "GUID1", &ignore_set),
            "TARGETDIR"
        );
        assert_eq!(
            modularize_identifier("ProgramFilesFolder", "GUID1", &ignore_set),
            "ProgramFilesFolder"
        );
        assert_eq!(
            modularize_identifier("IgnoredComp", "GUID1", &ignore_set),
            "IgnoredComp"
        );
        assert_eq!(
            modularize_identifier("Already.GUID1", "GUID1", &ignore_set),
            "Already.GUID1"
        );

        let mut mod_db = LinkedDatabase::default();
        mod_db.add_record(
            "ModuleSignature",
            Record::with_fields(vec![
                FieldValue::String("MyModule.12345678_1234_1234_1234_1234567890AB".to_string()),
                FieldValue::Short(1033),
                FieldValue::String("2.1.0".to_string()),
            ]),
        );
        let msm = MergeModule::from_database(mod_db);
        assert_eq!(msm.id, "MyModule.12345678_1234_1234_1234_1234567890AB");
        assert_eq!(msm.language, 1033);
        assert_eq!(msm.version, "2.1.0");
        assert_eq!(msm.guid(), "12345678_1234_1234_1234_1234567890AB");

        let def_msm = MergeModule::from_database(LinkedDatabase::default());
        assert_eq!(def_msm.id, "Module");
        assert_eq!(def_msm.guid(), "Module");

        let pkg = Package::builder()
            .product_name("MsmTest")
            .manufacturer("Acme")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{88888888-8888-8888-8888-888888888888}")
            .build()
            .unwrap_or_default();
        let pkg_bytes = pkg.to_bytes().unwrap_or_default();
        assert_eq!(
            MergeModule::from_bytes(&pkg_bytes).unwrap_or_default().id,
            "Module"
        );

        let temp_msm = std::env::temp_dir().join(format!("test_merge_{}.msm", std::process::id()));
        assert!(std::fs::write(&temp_msm, &pkg_bytes).is_ok());
        assert_eq!(
            MergeModule::open(&temp_msm).unwrap_or_default().id,
            "Module"
        );
        assert!(std::fs::remove_file(&temp_msm).is_ok());
        assert!(MergeModule::from_bytes(&[]).is_err());
        assert!(MergeModule::open("non_existent_msm_file.msm").is_err());
    }

    /// Tests `.msm` merge module ingestion, identifier modularization, substitutions, and linking.
    #[test]
    fn test_merge_module_ingestion_and_linking() {
        assert_merge_module_identifiers_and_io();

        let mut target_db = LinkedDatabase::default();
        target_db.add_record(
            "Feature",
            Record::with_fields(vec![
                FieldValue::String("MainFeature".to_string()),
                FieldValue::Null,
                FieldValue::String("Main Feature".to_string()),
                FieldValue::Null,
                FieldValue::Short(1),
                FieldValue::Short(1),
                FieldValue::Null,
                FieldValue::Short(0),
            ]),
        );
        target_db.add_record(
            "Directory",
            Record::with_fields(vec![
                FieldValue::String("INSTALLFOLDER".to_string()),
                FieldValue::String("ProgramFilesFolder".to_string()),
                FieldValue::String("MyApp".to_string()),
            ]),
        );
        for (feat, comp) in [
            (Some("OtherFeature"), Some("OtherComp")),
            (Some("MainFeature"), Some("DifferentComp")),
            (None, None),
        ] {
            target_db.add_record(
                "FeatureComponents",
                Record::with_fields(vec![
                    feat.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    comp.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                ]),
            );
        }
        target_db.add_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String("BaseAction".to_string()),
                FieldValue::Null,
                FieldValue::Short(500),
            ]),
        );

        let mut source_msm_db = LinkedDatabase::default();
        populate_source_msm_entities(&mut source_msm_db);
        populate_source_msm_substitutions(&mut source_msm_db);
        let merge_mod = MergeModule::from_database(source_msm_db);

        let mut substitutions = HashMap::new();
        substitutions.insert("CONFIG_PORT".to_string(), "8080".to_string());
        assert!(target_db
            .merge_module(&merge_mod, "MainFeature", "INSTALLFOLDER", &substitutions)
            .is_ok());
        assert!(target_db
            .merge_module(&merge_mod, "MainFeature", "INSTALLFOLDER", &substitutions)
            .is_ok());

        let retargeted = target_db
            .get_records("Directory")
            .iter()
            .find(|r| matches!(r.get(0), Some(FieldValue::String(d)) if d == "ModuleDir.GUID_ABC"));
        assert_eq!(
            retargeted.and_then(|r| r.get(1)),
            Some(&FieldValue::String("INSTALLFOLDER".to_string()))
        );
        assert!(target_db
            .get_records("Component")
            .iter()
            .any(|r| r.get(0) == Some(&FieldValue::String("ModComp.GUID_ABC".to_string()))));
        assert!(target_db
            .get_records("File")
            .iter()
            .any(|r| r.get(0) == Some(&FieldValue::String("ModFile.GUID_ABC".to_string()))));
        let port_prop = target_db
            .get_records("Property")
            .iter()
            .find(|r| r.get(0) == Some(&FieldValue::String("SERVICE_PORT".to_string())));
        assert_eq!(
            port_prop.and_then(|r| r.get(1)),
            Some(&FieldValue::String("8080".to_string()))
        );
        assert!(target_db.get_records("FeatureComponents").iter().any(|r| {
            r.get(0) == Some(&FieldValue::String("MainFeature".to_string()))
                && r.get(1) == Some(&FieldValue::String("ModComp.GUID_ABC".to_string()))
        }));
    }

    #[test]
    fn test_merge_module_defaults_and_file_loading() -> Result<()> {
        let mut target_db = LinkedDatabase::default();
        // Test MergeModule default construction without ModuleSignature
        let empty_mod_db = LinkedDatabase::default();
        let def_mod = MergeModule::from_database(empty_mod_db);
        crate::check_eq!(def_mod.id, "Module");
        crate::check_eq!(def_mod.language, 1033);
        crate::check_eq!(def_mod.version, "1.0.0");
        crate::check_eq!(def_mod.guid(), "Module");

        // Test MergeModule with all-null ModuleSignature
        let mut null_sig_db = LinkedDatabase::default();
        null_sig_db.add_record(
            "ModuleSignature",
            Record::with_fields(vec![FieldValue::Null, FieldValue::Null, FieldValue::Null]),
        );
        let null_sig_mod = MergeModule::from_database(null_sig_db);
        crate::check_eq!(null_sig_mod.id, "Module");
        crate::check_eq!(null_sig_mod.language, 1033);
        crate::check_eq!(null_sig_mod.version, "1.0.0");

        // Test module without Directory and Component tables
        let mut no_dir_comp_db = LinkedDatabase::default();
        no_dir_comp_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("PROP_A".to_string()),
                FieldValue::String("VAL_A".to_string()),
            ]),
        );
        let no_dir_comp_mod = MergeModule::from_database(no_dir_comp_db);
        crate::check!(target_db
            .merge_module(
                &no_dir_comp_mod,
                "MainFeature",
                "INSTALLFOLDER",
                &HashMap::new(),
            )
            .is_ok());

        // Test MergeModule from_bytes and open
        let msm_pkg_builder = Package::builder()
            .product_name("MergeModPkg")
            .manufacturer("Acme")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{88888888-8888-8888-8888-888888888888}");
        let msm_pkg = msm_pkg_builder.build().unwrap_or_default();
        let msm_bytes = msm_pkg.to_bytes().unwrap_or_default();
        let msm_bytes_opened = MergeModule::from_bytes(&msm_bytes).unwrap_or_default();
        crate::check_eq!(msm_bytes_opened.guid(), "Module");

        let temp_open_dir = std::env::temp_dir();
        let temp_open_msm = temp_open_dir.join(format!("test_msm_{}.msm", std::process::id()));
        drop(std::fs::write(&temp_open_msm, &msm_bytes));
        let msm_opened_from_file = MergeModule::open(&temp_open_msm)?;
        crate::check_eq!(msm_opened_from_file.guid(), "Module");
        drop(std::fs::remove_file(&temp_open_msm));
        Ok(())
    }

    #[test]
    fn test_merge_module_cross_architecture() -> Result<()> {
        let def_mod = MergeModule::default();
        // Test MergeModule::architecture() and cross-architecture merge compatibility
        crate::check_eq!(def_mod.architecture(), None);

        let mut mod64_db = LinkedDatabase::default();
        mod64_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ModuleVersion".to_string()),
                FieldValue::String("1.0.0".to_string()),
            ]),
        );
        mod64_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ModulePlatform".to_string()),
                FieldValue::String("x64".to_string()),
            ]),
        );
        mod64_db.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("ModComp64".to_string()),
                FieldValue::Null,
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        let mod64 = MergeModule::from_database(mod64_db);
        crate::check_eq!(mod64.architecture(), Some(Architecture::X64));

        // Fallback detection via 64-bit Component attribute when ModulePlatform is absent
        let mut mod_comp64_db = LinkedDatabase::default();
        mod_comp64_db.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("ModCompAttr64".to_string()),
                FieldValue::Null,
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Short(0x0100),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        let mod_comp64 = MergeModule::from_database(mod_comp64_db);
        crate::check_eq!(mod_comp64.architecture(), Some(Architecture::X64));

        // Merging a 64-bit module into a 32-bit target database fails with ArchitectureMismatch
        let mut target_32_db = LinkedDatabase::default();
        target_32_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductPlatform".to_string()),
                FieldValue::String("x86".to_string()),
            ]),
        );
        crate::check!(target_32_db
            .merge_module(&mod64, "MainFeature", "INSTALLFOLDER", &HashMap::new())
            .is_err());

        // Merging an x64 module into an arm64 target database fails with ArchitectureMismatch
        let mut target_arm64_db = LinkedDatabase::default();
        target_arm64_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductPlatform".to_string()),
                FieldValue::String("arm64".to_string()),
            ]),
        );
        crate::check!(target_arm64_db
            .merge_module(&mod64, "MainFeature", "INSTALLFOLDER", &HashMap::new())
            .is_err());

        // Merging an x64 module into an x64 target database succeeds and sets 0x0100 on Component
        let mut target_x64_db = LinkedDatabase::default();
        target_x64_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductPlatform".to_string()),
                FieldValue::String("x64".to_string()),
            ]),
        );
        target_x64_db.merge_module(&mod64, "MainFeature", "INSTALLFOLDER", &HashMap::new())?;
        let merged_comps = target_x64_db.get_records("Component");
        crate::check_eq!(merged_comps.len(), 1);
        crate::check_eq!(
            crate::error::slice_get(merged_comps, 0)?.get(3),
            Some(&FieldValue::Short(0x0100))
        );
        Ok(())
    }

    /// Verifies `MergeModule::architecture` via `Platform`/`ProductPlatform` and `x64` vs `arm64` mismatch rejection.
    #[test]
    fn test_merge_module_platform_properties_and_arm64_mismatch() {
        let mut arm64_mod_db = LinkedDatabase::default();
        arm64_mod_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("Platform".to_string()),
                FieldValue::String("arm64".to_string()),
            ]),
        );
        let mod_arm64 = MergeModule::from_database(arm64_mod_db);
        assert_eq!(mod_arm64.architecture(), Some(Architecture::Arm64));

        let mut prod_plat_db = LinkedDatabase::default();
        prod_plat_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductPlatform".to_string()),
                FieldValue::String("x64".to_string()),
            ]),
        );
        let mod_prod_plat = MergeModule::from_database(prod_plat_db);
        assert_eq!(mod_prod_plat.architecture(), Some(Architecture::X64));

        let mut target_x64_db = LinkedDatabase::default();
        target_x64_db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("Platform".to_string()),
                FieldValue::String("x64".to_string()),
            ]),
        );
        assert!(matches!(
            target_x64_db.merge_module(&mod_arm64, "MainFeature", "INSTALLFOLDER", &HashMap::new()),
            Err(crate::MsiError::ArchitectureMismatch { .. })
        ));
        assert!(target_x64_db
            .merge_module(
                &mod_prod_plat,
                "MainFeature",
                "INSTALLFOLDER",
                &HashMap::new()
            )
            .is_ok());
    }
}
