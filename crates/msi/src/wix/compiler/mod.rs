//! `WiX` XML-to-`.wixobj` compiler (`candle` equivalent).
//!
//! Parses `<Wix>` v3 and v4 XML authoring documents into intermediate [`WixObject`]
//! sections containing symbols, cross-section references, and relational table records.

pub(crate) mod custom_action_seq;
mod directory_component;
mod feature;
mod media_payload;
mod product;
mod registry_ini;
mod ui_controls;
mod upgrade_patch;

#[cfg(test)]
mod tests;

use crate::database::summary_info::Architecture;
use crate::error::Result;
use crate::wix::extensions::ExtensionRegistry;
use crate::wix::schema::WixSchemaVersion;
use crate::wix::wixobj::{
    IntermediateSection, IntermediateTable, Reference, SectionType, Symbol, WixObject,
};
use crate::wix::xml::XmlNode;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

pub use ui_controls::convert_text_to_rtf;

/// `WiX` compiler translating XML documents into [`WixObject`].
#[derive(Debug, Default)]
pub struct Compiler {
    /// Registry of loaded `WiX` extensions.
    extension_registry: ExtensionRegistry,
    /// Namespace prefixes declared on the root `<Wix>` element.
    prefixes: RefCell<HashMap<String, String>>,
    /// Active `WiX` XML schema version for the document currently being compiled.
    pub(super) schema_version: Cell<WixSchemaVersion>,
    /// Optional source file parent directory for resolving relative paths during compilation.
    pub(super) source_dir: Option<PathBuf>,
    /// Default target processor architecture for sections without an explicit `Platform` attribute.
    pub(super) target_arch: Architecture,
}

impl Compiler {
    /// Creates a new [`Compiler`] preloaded with built-in `WiX` extensions.
    ///
    /// # Returns
    ///
    /// Default [`Compiler`] targeting [`Architecture::X86`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            extension_registry: ExtensionRegistry::with_builtin_extensions(),
            prefixes: RefCell::new(HashMap::new()),
            schema_version: Cell::new(WixSchemaVersion::V3),
            source_dir: None,
            target_arch: Architecture::X86,
        }
    }

    /// Creates a new [`Compiler`] configured with `registry`.
    ///
    /// # Arguments
    ///
    /// * `registry` - [`ExtensionRegistry`] used to compile extension namespace elements.
    ///
    /// # Returns
    ///
    /// Newly constructed [`Compiler`].
    #[must_use]
    pub fn with_extensions(registry: ExtensionRegistry) -> Self {
        Self {
            extension_registry: registry,
            prefixes: RefCell::new(HashMap::new()),
            schema_version: Cell::new(WixSchemaVersion::V3),
            source_dir: None,
            target_arch: Architecture::X86,
        }
    }

    /// Sets the target processor [`Architecture`] for compilation (`-arch`).
    ///
    /// # Arguments
    ///
    /// * `arch` - Target processor [`Architecture`].
    ///
    /// # Returns
    ///
    /// Updated [`Compiler`] instance.
    #[must_use]
    pub const fn with_architecture(mut self, arch: Architecture) -> Self {
        self.target_arch = arch;
        self
    }

    /// Updates the target processor [`Architecture`] on this [`Compiler`].
    ///
    /// # Arguments
    ///
    /// * `arch` - Target processor [`Architecture`].
    pub const fn set_architecture(&mut self, arch: Architecture) {
        self.target_arch = arch;
    }

    /// Returns the configured target processor [`Architecture`].
    ///
    /// # Returns
    ///
    /// Configured [`Architecture`].
    #[must_use]
    pub const fn architecture(&self) -> Architecture {
        self.target_arch
    }

    /// Sets the source file's parent directory for resolving relative paths.
    ///
    /// # Arguments
    ///
    /// * `dir` - Parent directory path.
    ///
    /// # Returns
    ///
    /// Updated [`Compiler`] instance.
    #[must_use]
    pub fn with_source_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.source_dir = Some(dir.into());
        self
    }

    /// Compiles a root `<Wix>` XML document into a [`WixObject`].
    ///
    /// # Arguments
    ///
    /// * `root` - Root [`XmlNode`] representing the `<Wix>` document.
    ///
    /// # Returns
    ///
    /// Compiled [`WixObject`] containing sections, symbols, references, and table records.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if the root namespace URI or any section element is invalid.
    pub fn compile(&self, root: &XmlNode) -> Result<WixObject> {
        let mut obj = WixObject::new();
        self.prefixes.borrow_mut().clear();
        self.schema_version.set(WixSchemaVersion::V3);

        for (k, v) in &root.attributes {
            if k == "xmlns" {
                let schema = WixSchemaVersion::from_uri(v)?;
                self.schema_version.set(schema);
            } else if let Some(prefix) = k.strip_prefix("xmlns:") {
                self.prefixes
                    .borrow_mut()
                    .insert(prefix.to_string(), v.clone());
            }
        }

        for child in &root.children {
            let sec_type = match child.tag.as_str() {
                "Product" | "Package" => Some(SectionType::Product),
                "Module" => Some(SectionType::Module),
                "Fragment" => Some(SectionType::Fragment),
                "PatchCreation" => Some(SectionType::PatchCreation),
                "Patch" => Some(SectionType::Patch),
                _ => None,
            };
            if let Some(st) = sec_type {
                obj.add_section(product::compile_section(self, child, st)?);
            }
        }

        Ok(obj)
    }

    /// Recursively compiles all child elements under `node`.
    ///
    /// # Arguments
    ///
    /// * `node` - Enclosing [`XmlNode`] whose `children` are visited.
    /// * `parent_id` - Optional identifier inherited from the enclosing element.
    /// * `section` - Active [`IntermediateSection`] receiving symbols and references.
    /// * `tables` - Mutable intermediate table map receiving compiled rows.
    /// * `section_arch` - Resolved [`Architecture`] for the active section.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all child elements have been compiled.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if any child element fails validation or extension compilation.
    pub(super) fn compile_element_tree(
        &self,
        node: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
        section_arch: Architecture,
    ) -> Result<()> {
        for child in &node.children {
            if self.dispatch_structural_element(
                node,
                child,
                parent_id,
                section,
                tables,
                section_arch,
            )? {
                continue;
            }
            if self.dispatch_payload_or_registry_element(
                node,
                child,
                parent_id,
                section,
                tables,
                section_arch,
            )? {
                continue;
            }
            self.dispatch_action_ui_or_extension(child, parent_id, section, tables, section_arch)?;
        }
        Ok(())
    }

    /// Dispatches directory, component, feature, group, and package/property elements.
    ///
    /// # Arguments
    ///
    /// * `node` - Enclosing parent [`XmlNode`].
    /// * `child` - Current child [`XmlNode`].
    /// * `parent_id` - Enclosing element identifier, if any.
    /// * `section` - Active [`IntermediateSection`].
    /// * `tables` - Mutable intermediate table map.
    /// * `section_arch` - Active section [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Ok(true)` if `child` matched a structural tag; `Ok(false)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if the matched element is invalid.
    fn dispatch_structural_element(
        &self,
        node: &XmlNode,
        child: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
        section_arch: Architecture,
    ) -> Result<bool> {
        match child.tag.as_str() {
            "StandardDirectory" => {
                directory_component::compile_standard_directory(
                    self,
                    child,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "Directory" => {
                directory_component::compile_directory(
                    self,
                    child,
                    parent_id,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "DirectoryRef" => {
                directory_component::compile_directory_ref(
                    self,
                    child,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "Component" => {
                let comp_parent_dir = if node.tag == "Feature" || node.tag == "FeatureRef" {
                    node.attribute("ConfigurableDirectory")
                } else {
                    parent_id
                };
                directory_component::compile_component(
                    self,
                    child,
                    comp_parent_dir,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "ComponentGroup" => {
                directory_component::compile_component_group(
                    self,
                    child,
                    parent_id,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "ComponentGroupRef" => {
                directory_component::compile_component_group_ref(child, section)?;
            }
            "CreateFolder" => directory_component::compile_create_folder(child, parent_id, tables)?,
            "RemoveFolder" => directory_component::compile_remove_folder(child, parent_id, tables)?,
            "Environment" => registry_ini::compile_environment(child, parent_id, tables)?,
            "Shortcut" => directory_component::compile_shortcut(child, parent_id, section, tables),
            "CopyFile" => directory_component::compile_copy_file(child, parent_id, section, tables),
            "MoveFile" => directory_component::compile_move_file(child, parent_id, section, tables),
            "RemoveFile" => {
                directory_component::compile_remove_file(child, parent_id, section, tables);
            }
            "SymbolicLink" | "Hardlink" => {
                directory_component::compile_symlink(child, parent_id, section, tables)?;
            }
            "ODBCDataSource" => {
                directory_component::compile_odbc_data_source(child, parent_id, section, tables)?;
            }
            "UI" => {
                if let Some(uid) = child.attribute("Id") {
                    section.add_symbol(Symbol::new("UI", uid));
                }
                self.compile_element_tree(child, parent_id, section, tables, section_arch)?;
            }
            "WixUI" => ui_controls::compile_wix_ui_element(child, section, tables),
            "UIRef" => ui_controls::compile_ui_ref(child, section),
            _ => {
                return self.dispatch_feature_and_product_element(
                    node,
                    child,
                    parent_id,
                    section,
                    tables,
                    section_arch,
                );
            }
        }
        Ok(true)
    }

    /// Dispatches feature, group, package, property, variable, and launch-condition tags.
    ///
    /// # Arguments
    ///
    /// * `node` - Enclosing parent [`XmlNode`].
    /// * `child` - Current child [`XmlNode`].
    /// * `parent_id` - Enclosing element identifier, if any.
    /// * `section` - Active [`IntermediateSection`].
    /// * `tables` - Mutable intermediate table map.
    /// * `section_arch` - Active section [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Ok(true)` if `child` matched a feature or product-property tag; `Ok(false)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if the matched element is invalid.
    fn dispatch_feature_and_product_element(
        &self,
        node: &XmlNode,
        child: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
        section_arch: Architecture,
    ) -> Result<bool> {
        match child.tag.as_str() {
            "Feature" => {
                feature::compile_feature(self, child, parent_id, section, tables, section_arch)?;
            }
            "FeatureRef" => {
                feature::compile_feature_ref(self, child, section, tables, section_arch)?;
            }
            "PackageGroup" | "FeatureGroup" => {
                let group_tag = if child.tag == "PackageGroup" {
                    "PackageGroup"
                } else {
                    "FeatureGroup"
                };
                feature::compile_named_group(
                    self,
                    child,
                    group_tag,
                    parent_id,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "PackageGroupRef" => {
                feature::compile_named_group_ref(
                    child,
                    "PackageGroupRef",
                    "PackageGroup",
                    section,
                )?;
            }
            "FeatureGroupRef" => {
                feature::compile_named_group_ref(
                    child,
                    "FeatureGroupRef",
                    "FeatureGroup",
                    section,
                )?;
            }
            "Package" => {
                product::compile_package_element(
                    self,
                    child,
                    parent_id,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "SummaryInformation" => product::compile_summary_information(child, tables),
            "Property" => product::compile_property(self, child, section, tables, section_arch)?,
            "WixVariable" => product::compile_wix_variable(child, section, tables)?,
            "SetProperty" => product::compile_set_property(child, section, tables)?,
            "SetDirectory" => product::compile_set_directory(child, section, tables)?,
            "Launch" => product::compile_launch_condition(child, tables),
            "Condition" => {
                if matches!(node.tag.as_str(), "Product" | "Package" | "Fragment") {
                    product::compile_launch_condition(child, tables);
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Dispatches file/media/POSIX/module payload tags and registry/INI/COM tags.
    ///
    /// # Arguments
    ///
    /// * `node` - Enclosing parent [`XmlNode`].
    /// * `child` - Current child [`XmlNode`].
    /// * `parent_id` - Enclosing element identifier, if any.
    /// * `section` - Active [`IntermediateSection`].
    /// * `tables` - Mutable intermediate table map.
    /// * `section_arch` - Active section [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Ok(true)` if `child` matched a payload or registry/COM tag; `Ok(false)` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if the matched element is invalid.
    fn dispatch_payload_or_registry_element(
        &self,
        node: &XmlNode,
        child: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
        section_arch: Architecture,
    ) -> Result<bool> {
        match child.tag.as_str() {
            "File" => {
                media_payload::compile_file(child, parent_id, section, tables, section_arch)?;
            }
            "Media" => media_payload::compile_media(child, section, tables),
            "MediaTemplate" => media_payload::compile_media_template(child, tables),
            "Binary" => media_payload::compile_binary(child, section, tables),
            "Icon" => media_payload::compile_icon(child, section, tables),
            "posix:File" | "PosixFile" | "posix:Symlink" | "PosixSymlink" | "posix:Daemon"
            | "PosixDaemon" | "posix:Acl" | "PosixAcl" | "posix:Desktop" | "PosixDesktop" => {
                media_payload::compile_posix_element(child, parent_id, section, tables);
            }
            "Configuration"
            | "Substitution"
            | "IgnoreModularization"
            | "Dependency"
            | "ModuleDependency"
            | "Exclusion"
            | "ModuleExclusion" => media_payload::compile_merge_module_element(child, tables),
            "Symbol" | "PublishSymbol" => {
                let sym_name = child
                    .attribute("Name")
                    .or_else(|| child.attribute("Id"))
                    .or_else(|| child.attribute("Path"))
                    .unwrap_or("Symbol1");
                let sym_ns = child.attribute("Namespace").unwrap_or("Symbol");
                section.add_symbol(Symbol::new(sym_ns, sym_name));
            }
            "PropertyRef" => {
                if let Some(prop_ref) = child.attribute("Id") {
                    section.add_reference(Reference::new("Property", prop_ref));
                }
            }
            "Merge" | "MergeRef" => {
                if let Some(m_id) = child.attribute("Id") {
                    section.add_reference(Reference::new("Module", m_id));
                }
            }
            "RegistryKey" => {
                registry_ini::compile_registry_key(
                    self,
                    child,
                    parent_id,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "RegistryValue" => {
                if node.tag != "RegistryKey" {
                    registry_ini::compile_registry_value(
                        child, parent_id, None, None, section, tables,
                    );
                }
            }
            "RemoveRegistryKey" | "RemoveRegistryValue" => {
                registry_ini::compile_remove_registry(child, parent_id, section, tables);
            }
            "IniFile" => registry_ini::compile_ini_file(child, parent_id, section, tables),
            "RemoveIniFile" => {
                registry_ini::compile_remove_ini_file(child, parent_id, section, tables);
            }
            "ProgId" => registry_ini::compile_prog_id(child, parent_id, section, tables),
            "Extension" => registry_ini::compile_extension(child, parent_id, section, tables),
            "MIME" => registry_ini::compile_mime(child, section, tables),
            "Class" => registry_ini::compile_class(child, parent_id, section, tables),
            "TypeLib" => registry_ini::compile_type_lib(child, parent_id, section, tables),
            "AppId" => registry_ini::compile_app_id(child, section, tables),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Dispatches custom actions, sequences, services, SQL, upgrades/searches, UI controls, and extensions.
    ///
    /// # Arguments
    ///
    /// * `child` - Current child [`XmlNode`].
    /// * `parent_id` - Enclosing element identifier, if any.
    /// * `section` - Active [`IntermediateSection`].
    /// * `tables` - Mutable intermediate table map.
    /// * `section_arch` - Active section [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Ok(())` when `child` and any recursive subtree are compiled.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if the element or extension handler fails.
    fn dispatch_action_ui_or_extension(
        &self,
        child: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
        section_arch: Architecture,
    ) -> Result<()> {
        match child.tag.as_str() {
            "ServiceInstall" => {
                custom_action_seq::compile_service_install(child, parent_id, section, tables);
            }
            "ServiceConfig" => {
                let comp = parent_id.unwrap_or("DefaultComp");
                custom_action_seq::compile_service_config_element(child, None, comp, tables);
            }
            "ServiceConfigFailureActions" => {
                let comp = parent_id.unwrap_or("DefaultComp");
                custom_action_seq::compile_service_config_failure_actions(
                    child, None, comp, tables,
                );
            }
            "ServiceControl" => {
                custom_action_seq::compile_service_control(child, parent_id, section, tables);
            }
            "EmbeddedChainer" => {
                custom_action_seq::compile_embedded_chainer(child, section, tables)?;
            }
            "sql:SqlDatabase" | "SqlDatabase" => {
                custom_action_seq::compile_sql_database(child, parent_id, section, tables)?;
                self.compile_element_tree(
                    child,
                    child.attribute("Id"),
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "sql:SqlString" | "SqlString" => {
                custom_action_seq::compile_sql_string(child, parent_id, section, tables)?;
            }
            "sql:SqlScript" | "SqlScript" => {
                custom_action_seq::compile_sql_script(child, parent_id, section, tables)?;
            }
            "CustomAction" => {
                custom_action_seq::compile_custom_action(child, section, tables, section_arch)?;
            }
            "CustomActionRef" => {
                if let Some(ca_ref) = child.attribute("Id") {
                    section.add_reference(Reference::new("CustomAction", ca_ref));
                }
            }
            "InstallExecuteSequence"
            | "InstallUISequence"
            | "AdminExecuteSequence"
            | "AdminUISequence"
            | "AdvtExecuteSequence" => {
                custom_action_seq::compile_sequence_table(child, section, tables)?;
            }
            "Upgrade" => upgrade_patch::compile_upgrade(child, section, tables),
            "MajorUpgrade" => upgrade_patch::compile_major_upgrade(child, tables),
            "PatchCreation" | "PatchInformation" | "PatchMetadata" | "PatchFamily" | "Patch" => {
                upgrade_patch::compile_patch_element(child, section, tables);
            }
            "AppSearch" => upgrade_patch::compile_app_search(child, section, tables),
            "RegistrySearch" => {
                upgrade_patch::compile_registry_search(
                    child,
                    parent_id,
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "DirectorySearch" => {
                upgrade_patch::compile_directory_search(child, parent_id, section, tables);
            }
            "FileSearch" => upgrade_patch::compile_file_search(child, parent_id, section, tables),
            "IniFileSearch" => {
                upgrade_patch::compile_ini_file_search(child, parent_id, section, tables);
            }
            "ComponentSearch" => {
                upgrade_patch::compile_component_search(child, parent_id, section, tables);
            }
            _ => self.dispatch_ui_or_extension(child, parent_id, section, tables, section_arch)?,
        }
        Ok(())
    }

    /// Dispatches dialog/UI control elements or delegates to [`Self::dispatch_extension_or_container`].
    fn dispatch_ui_or_extension(
        &self,
        child: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
        section_arch: Architecture,
    ) -> Result<()> {
        match child.tag.as_str() {
            "Dialog" => {
                ui_controls::compile_dialog(child, section, tables)?;
                self.compile_element_tree(
                    child,
                    child.attribute("Id"),
                    section,
                    tables,
                    section_arch,
                )?;
            }
            "Control" => ui_controls::compile_control(self, child, parent_id, section, tables)?,
            "TextStyle" => ui_controls::compile_text_style(child, section, tables),
            "ControlEvent" | "Publish" => {
                ui_controls::compile_control_event(child, parent_id, tables);
            }
            "ControlCondition" => ui_controls::compile_control_condition(child, parent_id, tables),
            "Subscribe" => ui_controls::compile_subscribe(child, parent_id, tables),
            "Billboard" | "BillboardControl" => {
                ui_controls::compile_billboard(child, section, tables);
            }
            "ProgressText" => ui_controls::compile_progress_text(child, tables),
            "Error" => ui_controls::compile_error(child, tables),
            _ => self.dispatch_extension_or_container(
                child,
                parent_id,
                section,
                tables,
                section_arch,
            )?,
        }
        Ok(())
    }

    /// Dispatches namespace-prefixed extension elements or recurses into generic container elements.
    ///
    /// # Arguments
    ///
    /// * `child` - Unmatched [`XmlNode`].
    /// * `parent_id` - Enclosing element identifier, if any.
    /// * `section` - Active [`IntermediateSection`].
    /// * `tables` - Mutable intermediate table map.
    /// * `section_arch` - Active section [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Ok(())` when extension compilation or container recursion finishes.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if a registered extension handler fails or child compilation fails.
    fn dispatch_extension_or_container(
        &self,
        child: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
        section_arch: Architecture,
    ) -> Result<()> {
        if let Some((prefix, local_name)) = child.tag.split_once(':') {
            if local_name == "WixUI" {
                ui_controls::compile_wix_ui_element(child, section, tables);
                return Ok(());
            }
            let ext_opt = self
                .prefixes
                .borrow()
                .get(prefix)
                .and_then(|ns| self.extension_registry.get_by_namespace(ns));
            if let Some(ext) = ext_opt {
                ext.compile_node(child, parent_id, section, tables)?;
            } else {
                return Err(crate::error::MsiError::WixCompiler {
                    element: child.tag.clone(),
                    message: format!(
                        "unrecognized or unregistered extension element '{}'",
                        child.tag
                    ),
                });
            }
        } else {
            self.compile_element_tree(child, parent_id, section, tables, section_arch)?;
        }
        Ok(())
    }
}

/// Formats an MSI `Filename` column value (`ShortName|LongName` or `Name`) with 8.3 sanitization
/// and collision disambiguation (`~1`, `~2`, ...).
///
/// # Arguments
///
/// * `short_name` - Optional explicit 8.3 short name override.
/// * `long_name` - Long file or shortcut name.
/// * `existing` - Existing formatted `Filename` entries in the table/directory for collision tracking.
///
/// # Returns
///
/// Formatted MSI `Filename` string.
#[must_use]
pub fn format_msi_filename(
    short_name: Option<&str>,
    long_name: &str,
    existing: &[String],
) -> String {
    if let Some(sn) = short_name {
        return format!("{sn}|{long_name}");
    }
    if long_name.contains('|') {
        return long_name.to_string();
    }

    let is_invalid_83_char = |c: char| -> bool {
        matches!(
            c,
            '+' | '='
                | '['
                | ']'
                | ';'
                | ','
                | '/'
                | '\x5c'
                | ':'
                | '*'
                | '?'
                | '"'
                | '<'
                | '>'
                | '|'
                | '.'
                | ' '
        ) || !c.is_ascii()
    };

    let (raw_base, raw_ext) = match long_name.rsplit_once('.') {
        Some((b, e)) if !b.is_empty() => (b, e),
        _ => (long_name, ""),
    };

    let needs_short = long_name.len() > 12
        || raw_base.len() > 8
        || raw_ext.len() > 3
        || raw_base.chars().any(is_invalid_83_char)
        || raw_ext.chars().any(is_invalid_83_char);

    if !needs_short {
        return long_name.to_string();
    }

    let clean_base: String = raw_base
        .chars()
        .filter(|&c| !is_invalid_83_char(c))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let clean_ext: String = raw_ext
        .chars()
        .filter(|&c| !is_invalid_83_char(c))
        .take(3)
        .map(|c| c.to_ascii_uppercase())
        .collect();

    let base_prefix = if clean_base.is_empty() {
        "FILE".to_string()
    } else if clean_base.len() > 6 {
        clean_base[..6].to_string()
    } else {
        clean_base
    };

    let mut idx = 1usize;
    loop {
        let suffix = format!("~{idx}");
        let max_prefix = 8usize.saturating_sub(suffix.len()).min(base_prefix.len());
        let pfx = &base_prefix[..max_prefix];
        let candidate_short = if clean_ext.is_empty() {
            format!("{pfx}{suffix}")
        } else {
            format!("{pfx}{suffix}.{clean_ext}")
        };
        let collides = existing.iter().any(|ex| {
            let ex_short = ex.split('|').next().unwrap_or(ex);
            ex_short.eq_ignore_ascii_case(&candidate_short)
        });
        if !collides {
            return format!("{candidate_short}|{long_name}");
        }
        idx = idx.saturating_add(1);
    }
}

/// Parses a `WiX` registry root string into its MSI `Registry.Root` integer code.
///
/// # Arguments
///
/// * `root_str` - Case-insensitive registry root token (`HKCR`, `HKCU`, `HKLM`, `HKU`, or full hive name).
///
/// # Returns
///
/// MSI `Registry.Root` code (`0` = `HKCR`, `1` = `HKCU`, `2` = `HKLM`, `3` = `HKU`).
pub(super) fn parse_registry_root(root_str: &str) -> i16 {
    match root_str.to_ascii_uppercase().as_str() {
        "HKCR" | "HKEY_CLASSES_ROOT" => 0,
        "HKCU" | "HKEY_CURRENT_USER" => 1,
        "HKU" | "HKEY_USERS" => 3,
        _ => 2,
    }
}
