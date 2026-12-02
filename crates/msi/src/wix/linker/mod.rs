//! `WiX` Object Linker (`light` equivalent).
//!
//! Resolves symbols and cross-section references across `.wixobj` files,
//! merges relational tables, injects standard directory and action sequences,
//! layouts media sequence numbers, binds payload streams/cabinets, and runs ICE validation.

mod binary_inspect;
mod cabinet_packer;
mod media_layout;
pub(crate) mod section_merger;
mod summary_binder;
mod symbol_resolver;

#[cfg(test)]
mod tests;

pub use crate::database::memory::LinkedDatabase;
use crate::error::{MsiError, Result};
pub use crate::wix::extensions::{ExtensionRegistry, WixExtension};
pub use crate::wix::ice::{
    CubValidator, IceCode, IceDiagnostic, IceDiagnosticType, IceRegistry, IceReport, IceRule,
    IceSeverity, StandardIceRule,
};
use crate::wix::localization::LocalizationCatalog;
pub use crate::wix::merge_module::{modularize_identifier, MergeModule};
pub use crate::wix::standard_defs::{
    StandardActionOrder, StandardDirectory, STANDARD_DIRECTORIES, STANDARD_INSTALL_EXECUTE_ACTIONS,
    STANDARD_INSTALL_UI_ACTIONS,
};
#[cfg(test)]
use crate::wix::wixobj::IntermediateSection;
use crate::wix::wixobj::WixObject;
pub use binary_inspect::{
    inspect_binary_architecture, inspect_pe_metadata, inspect_pe_version, ElfMachineType,
    MachOCpuType, PeMachineType, PeMetadata,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// Relative sequence constraint tuple `(Action, Anchor, Position, Condition)`.
pub(super) type SequenceConstraint = (String, String, String, Option<String>);

/// Diagnostic and ICE warning suppression flags for [`Linker`].
#[derive(Debug, Default, Clone, Copy)]
struct LinkerDiagnosticFlags {
    /// Whether to skip all ICE validation rules (`-sval`).
    suppress_ice: bool,
    /// Whether to elevate non-suppressed ICE warnings into fatal errors (`-wx`).
    warnings_as_errors: bool,
    /// Whether to suppress all ICE warning diagnostics (`-sw`).
    suppress_all_warnings: bool,
}

/// The `WiX` object linker, resolving symbols across `.wixobj` files and producing a [`LinkedDatabase`].
#[derive(Default)]
pub struct Linker {
    /// Loaded intermediate `.wixobj` inputs.
    pub(super) objects: Vec<WixObject>,
    /// Base directories searched when resolving relative payload paths (`-b`).
    pub(super) base_directories: Vec<PathBuf>,
    /// Named bind path mappings (`-bd Id=Path`).
    pub(super) bind_paths: HashMap<String, PathBuf>,
    /// Binder `WixVariable` overrides supplied via `-d Name=Value`.
    pub(super) wix_variables: HashMap<String, String>,
    /// Diagnostic and ICE suppression switches.
    diagnostics: LinkerDiagnosticFlags,
    /// Specific ICE validation rules to exclusively run (`-ice:<ICE>`).
    selected_ice: HashSet<String>,
    /// Specific ICE validation rules to suppress (`-sice:<ICE>`).
    pub(crate) suppressed_ice: HashSet<String>,
    /// Specific warning codes to suppress (`-sw<id>`).
    pub(crate) suppressed_warnings: HashSet<String>,
    /// Whether to enable pedantic validation mode (`-pedantic`).
    pedantic: bool,
    /// Ordered culture priority list (`-cultures:en-us;de-de`).
    pub(super) cultures: Vec<String>,
    /// Localization string catalog loaded from `.wxl` files (`-loc`).
    pub(super) loc_catalog: LocalizationCatalog,
    /// Registered `WiX` extensions participating in database linking.
    pub(super) extension_registry: ExtensionRegistry,
    /// Whether to emit one embedded cabinet archive per component.
    pub(super) cab_per_component: bool,
    /// Generated embedded cabinet and `Binary`/`Icon` streams keyed by stream name.
    pub(super) embedded_cabinets: HashMap<String, Vec<u8>>,
    /// Generated external cabinet archives keyed by external filename.
    pub(super) external_cabinets: HashMap<String, Vec<u8>>,
}

impl std::fmt::Debug for Linker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Linker")
            .field("objects_count", &self.objects.len())
            .field("base_directories", &self.base_directories)
            .field("bind_paths", &self.bind_paths)
            .field("suppress_ice", &self.diagnostics.suppress_ice)
            .field("pedantic", &self.pedantic)
            .field("cultures", &self.cultures)
            .field("cab_per_component", &self.cab_per_component)
            .finish_non_exhaustive()
    }
}

impl Linker {
    /// Creates a new empty [`Linker`].
    ///
    /// # Returns
    ///
    /// Default [`Linker`] instance with no input objects or extensions.
    #[must_use]
    pub fn new() -> Self {
        Self {
            extension_registry: ExtensionRegistry::with_builtin_extensions(),
            ..Self::default()
        }
    }

    /// Creates a new [`Linker`] configured with `registry`.
    ///
    /// # Arguments
    ///
    /// * `registry` - [`ExtensionRegistry`] providing extension link hooks.
    ///
    /// # Returns
    ///
    /// Configured [`Linker`] instance.
    #[must_use]
    pub fn with_extensions(registry: ExtensionRegistry) -> Self {
        Self {
            extension_registry: registry,
            ..Default::default()
        }
    }

    /// Appends an intermediate [`WixObject`] to the linker input queue.
    ///
    /// # Arguments
    ///
    /// * `object` - Compiled `.wixobj` intermediate object to link.
    pub fn add_object(&mut self, object: WixObject) {
        self.objects.push(object);
    }

    /// Appends all intermediate objects contained in `library` to the linker input queue.
    ///
    /// # Arguments
    ///
    /// * `library` - [`crate::wix::wixlib::WixLibrary`] archive whose objects are added.
    pub fn add_library(&mut self, library: crate::wix::wixlib::WixLibrary) {
        for obj in library.objects {
            self.add_object(obj);
        }
    }

    /// Appends a base directory search path for binding payload files (`-b`).
    ///
    /// # Arguments
    ///
    /// * `dir` - Filesystem directory searched when resolving relative file payloads.
    pub fn add_base_dir(&mut self, dir: impl Into<PathBuf>) {
        self.base_directories.push(dir.into());
    }

    /// Registers a named bind path mapping `id` to `dir` (`-bd`).
    ///
    /// # Arguments
    ///
    /// * `id` - Logical bind-path identifier referenced via `!(bindpath.Id)` or `[Id]`.
    /// * `dir` - Filesystem directory bound to `id`.
    pub fn add_bind_path(&mut self, id: impl Into<String>, dir: impl Into<PathBuf>) {
        self.bind_paths.insert(id.into(), dir.into());
    }

    /// Sets or overrides a `WiX` binder variable (`-d Name=Value`, such as `WixUILicenseRtf`).
    ///
    /// # Arguments
    ///
    /// * `name` - Binder variable identifier (`!(wix.Name)` or `WixUI*` asset variable).
    /// * `value` - Replacement value or file path.
    pub fn set_wix_variable(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.wix_variables.insert(name.into(), value.into());
    }

    /// Sets whether to suppress all ICE validation rules (`-sval`).
    ///
    /// # Arguments
    ///
    /// * `suppress` - `true` to skip ICE evaluation during [`Self::link`].
    pub const fn set_suppress_ice(&mut self, suppress: bool) {
        self.diagnostics.suppress_ice = suppress;
    }

    /// Selects a specific ICE rule to run (`-ice:<ICE>`).
    ///
    /// # Arguments
    ///
    /// * `ice` - Canonical ICE rule code such as `"ICE01"`.
    pub fn select_ice(&mut self, ice: impl Into<String>) {
        self.selected_ice.insert(ice.into());
    }

    /// Suppresses a specific ICE rule (`-sice:<ICE>`).
    ///
    /// # Arguments
    ///
    /// * `ice` - Canonical ICE rule code such as `"ICE38"`.
    pub fn suppress_ice(&mut self, ice: impl Into<String>) {
        self.suppressed_ice.insert(ice.into());
    }

    /// Suppresses a specific warning identifier (`-sw<id>`).
    ///
    /// # Arguments
    ///
    /// * `warn_id` - Warning code or ICE rule identifier to ignore.
    pub fn suppress_warning(&mut self, warn_id: impl Into<String>) {
        self.suppressed_warnings.insert(warn_id.into());
    }

    /// Sets whether non-suppressed ICE warnings fail linking (`-wx`).
    ///
    /// # Arguments
    ///
    /// * `wx` - `true` to treat ICE warnings as fatal errors.
    pub const fn set_warnings_as_errors(&mut self, wx: bool) {
        self.diagnostics.warnings_as_errors = wx;
    }

    /// Sets whether all warning diagnostics are suppressed (`-sw`).
    ///
    /// # Arguments
    ///
    /// * `suppress` - `true` to ignore all ICE warning diagnostics.
    pub const fn set_suppress_all_warnings(&mut self, suppress: bool) {
        self.diagnostics.suppress_all_warnings = suppress;
    }

    /// Sets whether pedantic validation mode is enabled (`-pedantic`).
    ///
    /// # Arguments
    ///
    /// * `pedantic` - `true` to enable pedantic checks.
    pub const fn set_pedantic(&mut self, pedantic: bool) {
        self.pedantic = pedantic;
    }

    /// Sets the ordered culture fallback list for `!(loc.*)` resolution (`-cultures`).
    ///
    /// # Arguments
    ///
    /// * `cultures` - Ordered list of RFC 4646 culture codes (for example `["en-us"]`).
    pub fn set_cultures(&mut self, cultures: Vec<String>) {
        self.cultures = cultures;
    }

    /// Replaces the localization catalog used to expand `!(loc.StringId)` tokens.
    ///
    /// # Arguments
    ///
    /// * `catalog` - Loaded [`LocalizationCatalog`] containing `.wxl` string tables.
    pub fn set_localization_catalog(&mut self, catalog: LocalizationCatalog) {
        self.loc_catalog = catalog;
    }

    /// Configures per-component cabinet splitting (`#comp_<Id>.cab`).
    ///
    /// # Arguments
    ///
    /// * `cab_per_comp` - `true` to pack each component's files into a dedicated cabinet stream.
    pub const fn set_cab_per_component(&mut self, cab_per_comp: bool) {
        self.cab_per_component = cab_per_comp;
    }

    /// Borrows the embedded cabinet and binary streams produced during linking.
    ///
    /// # Returns
    ///
    /// Reference to the map of embedded stream names to raw bytes.
    #[must_use]
    pub const fn embedded_cabinets(&self) -> &HashMap<String, Vec<u8>> {
        &self.embedded_cabinets
    }

    /// Takes ownership of the embedded cabinet and binary streams produced during linking.
    ///
    /// # Returns
    ///
    /// Owned map of embedded stream names to raw bytes, leaving `self.embedded_cabinets` empty.
    #[must_use]
    pub fn take_embedded_cabinets(&mut self) -> HashMap<String, Vec<u8>> {
        std::mem::take(&mut self.embedded_cabinets)
    }

    /// Borrows the external cabinet archives produced during linking.
    ///
    /// # Returns
    ///
    /// Reference to the map of external `.cab` filenames to raw bytes.
    #[must_use]
    pub const fn external_cabinets(&self) -> &HashMap<String, Vec<u8>> {
        &self.external_cabinets
    }

    /// Takes ownership of the external cabinet archives produced during linking.
    ///
    /// # Returns
    ///
    /// Owned map of external `.cab` filenames to raw bytes, leaving `self.external_cabinets` empty.
    #[must_use]
    pub fn take_external_cabinets(&mut self) -> HashMap<String, Vec<u8>> {
        std::mem::take(&mut self.external_cabinets)
    }

    /// Links all queued `.wixobj` inputs into a validated [`LinkedDatabase`].
    ///
    /// # Returns
    ///
    /// Fully resolved, bound, sequenced, and ICE-validated [`LinkedDatabase`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`], [`MsiError::IceValidation`], or [`MsiError::Io`] if any stage fails.
    pub fn link(&mut self) -> Result<LinkedDatabase> {
        let active_sections = symbol_resolver::solve_symbol_graph(self)?;
        let mut db = section_merger::merge_active_sections(self, &active_sections)?;
        symbol_resolver::resolve_component_groups(&mut db)?;
        section_merger::resolve_standard_directories(&mut db);
        section_merger::ingest_referenced_ui(&active_sections, &mut db);
        section_merger::wire_dialog_tab_orders(&mut db);
        section_merger::finalize_property_lists(&mut db);
        section_merger::sequence_standard_actions(&mut db);
        symbol_resolver::solve_relative_sequences(&mut db)?;
        section_merger::expand_localization_tokens(self, &mut db)?;
        summary_binder::resolve_wix_variables(self, &mut db)?;
        summary_binder::bind_text_sources(self, &mut db)?;
        section_merger::ensure_default_text_styles(&mut db);
        summary_binder::bind_binaries(self, &mut db)?;
        summary_binder::validate_embedded_chainers(&db)?;
        cabinet_packer::bind_files_and_pack_cabinets(self, &mut db)?;
        media_layout::layout_media_and_files(&mut db);
        drop(db.tables.remove("WixMediaCompression"));
        drop(db.tables.remove("WixExternalMedia"));
        drop(db.tables.remove("_WixMediaTemplateSplit"));

        let bound_pe_arch = db.tables.remove("_BoundFilePeArch");
        section_merger::normalize_custom_action_schema(&mut db);
        section_merger::generate_validation_table(&mut db);
        if let Some(recs) = bound_pe_arch {
            db.tables.insert("_BoundFilePeArch".to_string(), recs);
        }

        let ice_res = self.run_filtered_ice_validations(&db);
        drop(db.tables.remove("_BoundFilePeArch"));
        ice_res?;

        Ok(db)
    }

    /// Evaluates ICE validation rules according to [`Self`] suppression and selection flags.
    ///
    /// # Arguments
    ///
    /// * `db` - [`LinkedDatabase`] to evaluate against standard ICE rules.
    ///
    /// # Returns
    ///
    /// `Ok(())` when no fatal or `-wx`-promoted ICE diagnostic is triggered.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::IceValidation`] when an ICE error or `-wx` warning fires.
    pub(crate) fn run_filtered_ice_validations(&self, db: &LinkedDatabase) -> Result<()> {
        if self.diagnostics.suppress_ice {
            return Ok(());
        }

        let selected: Vec<String> = self.selected_ice.iter().cloned().collect();
        let suppressed: Vec<String> = self.suppressed_ice.iter().cloned().collect();
        let warnings = IceRegistry::with_standard_rules().evaluate_filtered(
            db,
            &selected,
            &suppressed,
            true,
        )?;

        for rep in warnings {
            if self.diagnostics.suppress_all_warnings || self.suppressed_warnings.contains(&rep.ice)
            {
                continue;
            }
            if self.diagnostics.warnings_as_errors {
                return Err(MsiError::IceValidation {
                    ice: rep.ice,
                    message: format!("warning treated as error: {}", rep.message),
                });
            }
        }

        Ok(())
    }

    /// Runs all 105 standard ICE validation rules against `db`.
    ///
    /// # Arguments
    ///
    /// * `db` - Relational [`LinkedDatabase`] to validate.
    ///
    /// # Returns
    ///
    /// `Ok(())` when zero fatal ICE errors are detected.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::IceValidation`] on the first fatal ICE rule violation.
    pub fn run_ice_validations(db: &LinkedDatabase) -> Result<()> {
        Self::run_ice_validations_filtered(db, &[], &[])?;
        Ok(())
    }

    /// Runs standard ICE validation rules filtered by `selected` whitelist and `suppressed` blacklist.
    ///
    /// # Arguments
    ///
    /// * `db` - Relational [`LinkedDatabase`] to validate.
    /// * `selected` - Optional ICE code whitelist (`empty` evaluates all 105 rules).
    /// * `suppressed` - ICE codes to skip.
    ///
    /// # Returns
    ///
    /// Vector of non-fatal [`IceReport`] warnings when no fatal ICE violation occurs.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::IceValidation`] on the first fatal ICE rule violation.
    pub fn run_ice_validations_filtered(
        db: &LinkedDatabase,
        selected: &[String],
        suppressed: &[String],
    ) -> Result<Vec<IceReport>> {
        IceRegistry::with_standard_rules().evaluate_filtered(db, selected, suppressed, false)
    }

    /// Solves the symbol graph across all queued `.wixobj` inputs (unit-test helper).
    ///
    /// # Returns
    ///
    /// Ordered vector of reachable [`IntermediateSection`] instances.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] on missing/multiple entry sections, duplicate symbols, or unresolved references.
    #[cfg(test)]
    pub(super) fn solve_symbol_graph(&self) -> Result<Vec<IntermediateSection>> {
        symbol_resolver::solve_symbol_graph(self)
    }

    /// Resolves nested `ComponentGroup` memberships into `FeatureComponents` (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    ///
    /// # Returns
    ///
    /// `Ok(())` on valid component/feature identifiers.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if an identifier is invalid.
    #[cfg(test)]
    pub(super) fn resolve_component_groups(db: &mut LinkedDatabase) -> Result<()> {
        symbol_resolver::resolve_component_groups(db)
    }

    /// Injects `TARGETDIR` and referenced standard directories into `Directory` (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    #[cfg(test)]
    pub(super) fn resolve_standard_directories(db: &mut LinkedDatabase) {
        section_merger::resolve_standard_directories(db);
    }

    /// Injects standard execute and UI actions into sequence tables (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    #[cfg(test)]
    pub(super) fn sequence_standard_actions(db: &mut LinkedDatabase) {
        section_merger::sequence_standard_actions(db);
    }

    /// Solves `_WixSequenceRelative` constraints (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    ///
    /// # Returns
    ///
    /// `Ok(())` when constraints are acyclic.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] on cyclic relative constraints.
    #[cfg(test)]
    pub(super) fn solve_relative_sequences(db: &mut LinkedDatabase) -> Result<()> {
        symbol_resolver::solve_relative_sequences(db)
    }

    /// Expands `!(loc.*)` tokens across `db` (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all tokens resolve.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLocalization`] on missing localization keys.
    #[cfg(test)]
    pub(super) fn expand_localization_tokens(&self, db: &mut LinkedDatabase) -> Result<()> {
        section_merger::expand_localization_tokens(self, db)
    }

    /// Resolves `WixVariable` entries, branding bitmaps/icons, and EULA controls (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    #[cfg(test)]
    pub(super) fn resolve_wix_variables(&mut self, db: &mut LinkedDatabase) -> Result<()> {
        summary_binder::resolve_wix_variables(self, db)
    }

    /// Resolves `ScrollableText` `.rtf`/`.txt` source file references (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all referenced text files are bound.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] on missing or unreadable source paths.
    #[cfg(test)]
    pub(super) fn bind_text_sources(&self, db: &mut LinkedDatabase) -> Result<()> {
        summary_binder::bind_text_sources(self, db)
    }

    /// Resolves a relative or bind-prefixed source path (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `src_path` - Source path expression to resolve.
    ///
    /// # Returns
    ///
    /// `Some(PathBuf)` when found on disk; `None` otherwise.
    #[cfg(test)]
    pub(super) fn resolve_source_path(&self, src_path: &str) -> Option<PathBuf> {
        media_layout::resolve_source_path(self, src_path)
    }

    /// Binds `WixBinary` and `WixIcon` streams from disk (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all existing binary/icon payloads are read.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] on read failure.
    #[cfg(test)]
    pub(super) fn bind_binaries(&mut self, db: &mut LinkedDatabase) -> Result<()> {
        summary_binder::bind_binaries(self, db)
    }

    /// Validates `MsiEmbeddedChainer` rows against `Binary` and `File` tables (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - [`LinkedDatabase`] to inspect.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all chainer entries are valid.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] on invalid conditions, types, or unresolved targets.
    #[cfg(test)]
    pub(super) fn validate_embedded_chainers(db: &LinkedDatabase) -> Result<()> {
        summary_binder::validate_embedded_chainers(db)
    }

    /// Binds `WixFile` payloads into `File` records and packs cabinets (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all payloads are packed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixLinker`] or [`MsiError::Io`] on missing or unreadable payloads.
    #[cfg(test)]
    pub(super) fn bind_files_and_pack_cabinets(&mut self, db: &mut LinkedDatabase) -> Result<()> {
        cabinet_packer::bind_files_and_pack_cabinets(self, db)
    }

    /// Resequences `File` rows and aligns `Media.LastSequence` across disks (unit-test helper).
    ///
    /// # Arguments
    ///
    /// * `db` - Mutable [`LinkedDatabase`] to update.
    #[cfg(test)]
    pub(super) fn layout_media_and_files(db: &mut LinkedDatabase) {
        media_layout::layout_media_and_files(db);
    }
}
