//! `WixUtilExtension` backend implementation.
//!
//! Provides parsing and linker support for `http://schemas.microsoft.com/wix/UtilExtension`.

use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::wix::extensions::WixExtension;
use crate::wix::linker::LinkedDatabase;
use crate::wix::wixobj::{IntermediateSection, IntermediateTable};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Namespace URI for `WiX` v3 Util Extension.
pub const WIX_UTIL_EXTENSION_NAMESPACE_V3: &str = "http://schemas.microsoft.com/wix/UtilExtension";

/// Namespace URI for `WiX` v4 Util Extension.
pub const WIX_UTIL_EXTENSION_NAMESPACE_V4: &str = "http://wixtoolset.org/schemas/v4/wxs/util";

/// Namespace URI for `WiX` v5 Util Extension.
pub const WIX_UTIL_EXTENSION_NAMESPACE_V5: &str = "http://wixtoolset.org/schemas/v5/wxs/util";

/// Backend implementation for `WixUtilExtension`.
#[derive(Debug, Default)]
pub struct UtilExtension;

impl UtilExtension {
    /// Creates a new `UtilExtension` instance.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Compiles a `<util:User>` node into intermediate tables.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixCompiler`] if required attributes are missing.
    /// Compiles a `<util:Group>` node.
    ///
    /// # Errors
    /// Returns [`MsiError::WixCompiler`] if required attributes are missing.
    ///
    /// # Arguments
    ///
    /// * `node` - Parsed XML element node being compiled.
    /// * `parent_id` - Optional identifier of the enclosing parent element or component.
    /// * `tables` - Map of intermediate MSI tables being populated during compilation.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    fn compile_group(
        node: &XmlNode,
        parent_id: Option<&str>,
        tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()> {
        let id = node.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
            element: "util:Group".to_string(),
            message: "missing required 'Id' attribute".to_string(),
        })?;

        let name = node
            .attribute("Name")
            .ok_or_else(|| MsiError::WixCompiler {
                element: "util:Group".to_string(),
                message: "missing required 'Name' attribute".to_string(),
            })?;

        let component = parent_id.ok_or_else(|| MsiError::WixCompiler {
            element: "util:Group".to_string(),
            message: "Group element must be nested within a Component".to_string(),
        })?;

        let domain = node.attribute("Domain").unwrap_or("");

        let row = Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            FieldValue::String(component.to_string()),
            FieldValue::String(name.to_string()),
            FieldValue::String(domain.to_string()),
        ]);

        tables
            .entry("_util:Group".to_string())
            .or_insert_with(|| IntermediateTable::new("_util:Group"))
            .push_record(row);

        Ok(())
    }

    /// Compiles a `<util:FileShare>` node.
    ///
    /// # Errors
    /// Returns [`MsiError::WixCompiler`] if required attributes are missing.
    ///
    /// # Arguments
    ///
    /// * `node` - Parsed XML element node being compiled.
    /// * `parent_id` - Optional identifier of the enclosing parent element or component.
    /// * `tables` - Map of intermediate MSI tables being populated during compilation.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    fn compile_file_share(
        node: &XmlNode,
        parent_id: Option<&str>,
        tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()> {
        let id = node.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
            element: "util:FileShare".to_string(),
            message: "missing required 'Id' attribute".to_string(),
        })?;

        let name = node
            .attribute("Name")
            .ok_or_else(|| MsiError::WixCompiler {
                element: "util:FileShare".to_string(),
                message: "missing required 'Name' attribute".to_string(),
            })?;

        let component = parent_id.ok_or_else(|| MsiError::WixCompiler {
            element: "util:FileShare".to_string(),
            message: "FileShare element must be nested within a Component".to_string(),
        })?;

        let description = node.attribute("Description").unwrap_or("");

        let row = Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            FieldValue::String(name.to_string()),
            FieldValue::String(description.to_string()),
            FieldValue::String(component.to_string()),
        ]);

        tables
            .entry("_util:FileShare".to_string())
            .or_insert_with(|| IntermediateTable::new("_util:FileShare"))
            .push_record(row);

        Ok(())
    }

    /// Compiles a `<util:XmlFile>` node.
    ///
    /// # Errors
    /// Returns [`MsiError::WixCompiler`] if required attributes are missing.
    ///
    /// # Arguments
    ///
    /// * `node` - Parsed XML element node being compiled.
    /// * `parent_id` - Optional identifier of the enclosing parent element or component.
    /// * `tables` - Map of intermediate MSI tables being populated during compilation.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    fn compile_xml_file(
        node: &XmlNode,
        parent_id: Option<&str>,
        tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()> {
        let id = node.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
            element: "util:XmlFile".to_string(),
            message: "missing required 'Id' attribute".to_string(),
        })?;

        let file = node
            .attribute("File")
            .ok_or_else(|| MsiError::WixCompiler {
                element: "util:XmlFile".to_string(),
                message: "missing required 'File' attribute".to_string(),
            })?;

        let element_path = node
            .attribute("ElementPath")
            .ok_or_else(|| MsiError::WixCompiler {
                element: "util:XmlFile".to_string(),
                message: "missing required 'ElementPath' attribute".to_string(),
            })?;

        let component = parent_id.ok_or_else(|| MsiError::WixCompiler {
            element: "util:XmlFile".to_string(),
            message: "XmlFile element must be nested within a Component".to_string(),
        })?;

        let value = node.attribute("Value").unwrap_or("");

        let row = Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            FieldValue::String(file.to_string()),
            FieldValue::String(element_path.to_string()),
            FieldValue::String(value.to_string()),
            FieldValue::String(component.to_string()),
        ]);

        tables
            .entry("_util:XmlFile".to_string())
            .or_insert_with(|| IntermediateTable::new("_util:XmlFile"))
            .push_record(row);

        Ok(())
    }

    /// Compiles a `<util:User>` node into `WixUtilUser` table.
    ///
    /// # Arguments
    ///
    /// * `node` - User XML node.
    /// * `parent_id` - Optional enclosing Component identifier.
    /// * `section` - `WiX` section to update.
    /// * `tables` - Intermediate tables.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixCompiler`] on missing ID or Name.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    fn compile_user(
        node: &XmlNode,
        parent_id: Option<&str>,
        tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()> {
        let id = node.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
            element: "util:User".to_string(),
            message: "missing required 'Id' attribute".to_string(),
        })?;

        let name = node
            .attribute("Name")
            .ok_or_else(|| MsiError::WixCompiler {
                element: "util:User".to_string(),
                message: "missing required 'Name' attribute".to_string(),
            })?;

        let component = parent_id.ok_or_else(|| MsiError::WixCompiler {
            element: "util:User".to_string(),
            message: "User element must be nested within a Component".to_string(),
        })?;

        let password = node.attribute("Password").unwrap_or("");
        let domain = node.attribute("Domain").unwrap_or("");

        let update_if_exists = i32::from(node.attribute("UpdateIfExists").unwrap_or("no") == "yes");
        let fail_if_exists = i32::from(node.attribute("FailIfExists").unwrap_or("no") == "yes");
        let create_user = i32::from(node.attribute("CreateUser").unwrap_or("yes") == "yes");
        let remove_on_uninstall =
            i32::from(node.attribute("RemoveOnUninstall").unwrap_or("no") == "yes");
        let password_never_expires =
            i32::from(node.attribute("PasswordNeverExpires").unwrap_or("no") == "yes");

        let flags = (update_if_exists)
            | (fail_if_exists << 1)
            | (create_user << 2)
            | (remove_on_uninstall << 3)
            | (password_never_expires << 4);

        let row = Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            FieldValue::String(component.to_string()),
            FieldValue::String(name.to_string()),
            FieldValue::String(domain.to_string()),
            FieldValue::String(password.to_string()),
            FieldValue::Long(flags),
        ]);

        tables
            .entry("_util:User".to_string())
            .or_insert_with(|| IntermediateTable::new("_util:User"))
            .push_record(row);

        Ok(())
    }

    /// Compiles a `<util:EventSource>` element into standard Windows `EventLog` `Registry` rows.
    ///
    /// # Arguments
    ///
    /// * `node` - `<util:EventSource>` [`XmlNode`].
    /// * `parent_id` - Enclosing component identifier, if any.
    /// * `section` - Active [`IntermediateSection`].
    /// * `tables` - Mutable intermediate table map.
    ///
    /// # Returns
    ///
    /// `Ok(())` when `EventLog` `Registry` rows are emitted.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WixCompiler`] if `Name`, `EventMessageFile`, or enclosing component is missing.
    fn compile_event_source(
        node: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()> {
        use crate::database::tables::types::generate_deterministic_id;
        use crate::wix::wixobj::{Reference, Symbol};

        let name = node
            .attribute("Name")
            .ok_or_else(|| MsiError::WixCompiler {
                element: "util:EventSource".to_string(),
                message: "missing required 'Name' attribute".to_string(),
            })?;
        let msg_file = node
            .attribute("EventMessageFile")
            .ok_or_else(|| MsiError::WixCompiler {
                element: "util:EventSource".to_string(),
                message: "missing required 'EventMessageFile' attribute".to_string(),
            })?;
        let comp = parent_id.ok_or_else(|| MsiError::WixCompiler {
            element: "util:EventSource".to_string(),
            message: "EventSource must be nested inside a Component".to_string(),
        })?;
        let log = node.attribute("Log").unwrap_or("Application");
        let reg_key = format!(r"SYSTEM\CurrentControlSet\Services\EventLog\{log}\{name}");

        let msg_reg_id = generate_deterministic_id("evtsrc", &format!("{comp}_{reg_key}_MsgFile"));
        let types_reg_id = generate_deterministic_id("evtsrc", &format!("{comp}_{reg_key}_Types"));
        section.add_symbol(Symbol::new("Registry", &msg_reg_id));
        section.add_symbol(Symbol::new("Registry", &types_reg_id));
        section.add_reference(Reference::new("Component", comp));

        if node
            .attribute("KeyPath")
            .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
        {
            tables
                .entry("_WixComponentRegistryKeyPath".to_string())
                .or_insert_with(|| IntermediateTable::new("_WixComponentRegistryKeyPath"))
                .push_record(Record::with_fields(vec![
                    FieldValue::String(comp.to_string()),
                    FieldValue::String(msg_reg_id.clone()),
                ]));
        }

        let mut extra_rows: Vec<(String, String, String)> = Vec::new();
        for (attr, val_name, prefix) in [
            ("CategoryMessageFile", "CategoryMessageFile", "#%"),
            ("CategoryCount", "CategoryCount", "#"),
            ("ParameterMessageFile", "ParameterMessageFile", "#%"),
        ] {
            if let Some(v) = node.attribute(attr) {
                let rid =
                    generate_deterministic_id("evtsrc", &format!("{comp}_{reg_key}_{val_name}"));
                section.add_symbol(Symbol::new("Registry", &rid));
                extra_rows.push((rid, val_name.to_string(), format!("{prefix}{v}")));
            }
        }

        let reg_tbl = tables
            .entry("Registry".to_string())
            .or_insert_with(|| IntermediateTable::new("Registry"));
        reg_tbl.push_record(Record::with_fields(vec![
            FieldValue::String(msg_reg_id),
            FieldValue::Short(2),
            FieldValue::String(reg_key.clone()),
            FieldValue::String("EventMessageFile".to_string()),
            FieldValue::String(format!("#%{msg_file}")),
            FieldValue::String(comp.to_string()),
        ]));
        reg_tbl.push_record(Record::with_fields(vec![
            FieldValue::String(types_reg_id),
            FieldValue::Short(2),
            FieldValue::String(reg_key.clone()),
            FieldValue::String("TypesSupported".to_string()),
            FieldValue::String("#7".to_string()),
            FieldValue::String(comp.to_string()),
        ]));
        for (rid, val_name, formatted_val) in extra_rows {
            reg_tbl.push_record(Record::with_fields(vec![
                FieldValue::String(rid),
                FieldValue::Short(2),
                FieldValue::String(reg_key.clone()),
                FieldValue::String(val_name),
                FieldValue::String(formatted_val),
                FieldValue::String(comp.to_string()),
            ]));
        }
        Ok(())
    }
}

impl WixExtension for UtilExtension {
    fn id(&self) -> &'static str {
        "WixUtilExtension"
    }

    fn supported_namespaces(&self) -> &[&'static str] {
        &[
            WIX_UTIL_EXTENSION_NAMESPACE_V3,
            WIX_UTIL_EXTENSION_NAMESPACE_V4,
            WIX_UTIL_EXTENSION_NAMESPACE_V5,
        ]
    }

    fn compile_node(
        &self,
        node: &XmlNode,
        parent_id: Option<&str>,
        section: &mut IntermediateSection,
        tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()> {
        let tag_name = node.tag.split(':').next_back().unwrap_or(&node.tag);

        match tag_name {
            "User" => Self::compile_user(node, parent_id, tables),
            "Group" => Self::compile_group(node, parent_id, tables),
            "FileShare" => Self::compile_file_share(node, parent_id, tables),
            "XmlFile" => Self::compile_xml_file(node, parent_id, tables),
            "EventSource" => Self::compile_event_source(node, parent_id, section, tables),
            "ServiceConfig" => {
                let comp = parent_id.unwrap_or("DefaultComp");
                crate::wix::compiler::custom_action_seq::compile_service_config_element(
                    node, None, comp, tables,
                );
                Ok(())
            }
            "ServiceConfigFailureActions" => {
                let comp = parent_id.unwrap_or("DefaultComp");
                crate::wix::compiler::custom_action_seq::compile_service_config_failure_actions(
                    node, None, comp, tables,
                );
                Ok(())
            }
            _ => Err(MsiError::WixExtension {
                extension: self.id().to_string(),
                message: format!("unsupported element: '{tag_name}'"),
            }),
        }
    }

    fn link_database(&self, db: &mut LinkedDatabase) -> Result<()> {
        use crate::database::catalogs::TableSchema;
        use crate::database::column::{ColumnDef, DataType};
        use crate::database::tables::types::StringPoolId;

        let needed_util_bins: Vec<String> = db
            .get_records("CustomAction")
            .iter()
            .filter_map(|r| match r.get(2) {
                Some(FieldValue::String(src))
                    if matches!(
                        src.as_str(),
                        "Wix4UtilCA_X86"
                            | "Wix4UtilCA_X64"
                            | "Wix4UtilCA_A64"
                            | "WixCA"
                            | "WixUtilCA"
                    ) =>
                {
                    Some(src.clone())
                }
                _ => None,
            })
            .collect();
        for bin_id in needed_util_bins {
            let machine: u16 = if bin_id.ends_with("_X86") {
                0x014C
            } else if bin_id.ends_with("_A64") {
                0xAA64
            } else {
                0x8664
            };
            db.add_or_merge_record(
                "Binary",
                Record::with_fields(vec![
                    FieldValue::String(bin_id.clone()),
                    FieldValue::Stream(StringPoolId::new(1)),
                ]),
            )?;
            db.embedded_cabinets
                .entry(format!("Binary.{bin_id}"))
                .or_insert_with(|| super::minimal_stub_pe_dll_for_machine(machine));
        }

        let user_tbl = db.tables.remove("_util:User").unwrap_or_default();
        if user_tbl.is_empty() {
            return Ok(());
        }

        db.catalog.upsert_table(
            TableSchema::new("WixUtilUser")
                .with_column(ColumnDef::new("User", DataType::String { max_len: 72 }).primary_key())
                .with_column(ColumnDef::new(
                    "Component_",
                    DataType::String { max_len: 72 },
                ))
                .with_column(ColumnDef::new("Name", DataType::String { max_len: 255 }))
                .with_column(ColumnDef::new("Domain", DataType::String { max_len: 255 }).nullable())
                .with_column(
                    ColumnDef::new("Password", DataType::String { max_len: 255 }).nullable(),
                )
                .with_column(ColumnDef::new("Attributes", DataType::Long)),
        );

        let ca_name = "WixUtilExecUsers".to_string();
        db.add_or_merge_record(
            "Binary",
            Record::with_fields(vec![
                FieldValue::String("WixUtilCA".to_string()),
                FieldValue::Stream(StringPoolId::new(1)),
            ]),
        )?;
        db.embedded_cabinets
            .entry("Binary.WixUtilCA".to_string())
            .or_insert_with(super::minimal_stub_pe_dll);

        db.add_or_merge_record(
            "CustomAction",
            Record::with_fields(vec![
                FieldValue::String(ca_name.clone()),
                FieldValue::Short(1),
                FieldValue::String("WixUtilCA".to_string()),
                FieldValue::String(ca_name.clone()),
                FieldValue::Null,
            ]),
        )?;

        db.add_or_merge_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String(ca_name),
                FieldValue::Null,
                FieldValue::Short(4550),
            ]),
        )?;

        for rec in user_tbl {
            drop(db.add_or_merge_record("WixUtilUser", rec));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wix::wixobj::SectionType;

    #[test]
    fn test_util_extension_id_and_namespaces() {
        let ext = UtilExtension::new();
        assert_eq!(ext.id(), "WixUtilExtension");
        assert_eq!(
            ext.supported_namespaces(),
            &[
                WIX_UTIL_EXTENSION_NAMESPACE_V3,
                WIX_UTIL_EXTENSION_NAMESPACE_V4,
                WIX_UTIL_EXTENSION_NAMESPACE_V5,
            ]
        );
    }

    #[test]
    fn test_compile_user_success() {
        let ext = UtilExtension::new();
        let xml = r#"<util:User Id="usr1" Name="admin" Domain="WORKGROUP" UpdateIfExists="yes" />"#;
        let parser = crate::wix::xml::XmlParser::new();
        let node = parser.parse(xml).unwrap_or_default();

        let mut section = IntermediateSection::new(SectionType::Product, Some("prod".to_string()));
        let mut tables = HashMap::new();

        ext.compile_node(&node, Some("cmp1"), &mut section, &mut tables)
            .unwrap_or_default();

        assert!(tables.contains_key("_util:User"));
        let table = tables.get("_util:User").cloned().unwrap_or_default();
        assert_eq!(table.records.len(), 1);

        let fields = table.records.first().map_or(&[][..], |r| r.fields());
        assert_eq!(
            fields.first().cloned().unwrap_or_default(),
            FieldValue::String("usr1".to_string())
        );
        assert_eq!(
            fields.get(1).cloned().unwrap_or_default(),
            FieldValue::String("cmp1".to_string())
        ); // parent_id
        assert_eq!(
            fields.get(2).cloned().unwrap_or_default(),
            FieldValue::String("admin".to_string())
        );
        assert_eq!(
            fields.get(3).cloned().unwrap_or_default(),
            FieldValue::String("WORKGROUP".to_string())
        ); // domain
        assert_eq!(
            fields.get(4).cloned().unwrap_or_default(),
            FieldValue::String(String::new())
        ); // password

        // update_if_exists=yes (1), fail_if_exists=no(0), create_user=yes (4), remove_on_uninstall=no(0), password_never_expires=no(0)
        // flags = 1 | 0 | 4 | 0 | 0 = 5
        assert_eq!(
            fields.get(5).cloned().unwrap_or_default(),
            FieldValue::Long(5)
        );
    }

    #[test]
    fn test_compile_user_missing_id() {
        let ext = UtilExtension::new();
        let xml = r#"<util:User Name="admin" />"#;
        let parser = crate::wix::xml::XmlParser::new();
        let node = parser.parse(xml).unwrap_or_default();

        let mut section = IntermediateSection::new(SectionType::Product, None);
        let mut tables = HashMap::new();

        let res = ext.compile_node(&node, Some("cmp1"), &mut section, &mut tables);
        assert!(matches!(res, Err(MsiError::WixCompiler { .. })));
    }

    #[test]
    fn test_compile_user_missing_name() {
        let ext = UtilExtension::new();
        let xml = r#"<util:User Id="usr1" />"#;
        let parser = crate::wix::xml::XmlParser::new();
        let node = parser.parse(xml).unwrap_or_default();

        let mut section = IntermediateSection::new(SectionType::Product, None);
        let mut tables = HashMap::new();

        let res = ext.compile_node(&node, Some("cmp1"), &mut section, &mut tables);
        assert!(matches!(res, Err(MsiError::WixCompiler { .. })));
    }

    #[test]
    fn test_compile_user_missing_parent() {
        let ext = UtilExtension::new();
        let xml = r#"<util:User Id="usr1" Name="admin" />"#;
        let parser = crate::wix::xml::XmlParser::new();
        let node = parser.parse(xml).unwrap_or_default();

        let mut section = IntermediateSection::new(SectionType::Product, None);
        let mut tables = HashMap::new();

        let res = ext.compile_node(&node, None, &mut section, &mut tables);
        assert!(matches!(res, Err(MsiError::WixCompiler { .. })));
    }

    #[test]
    fn test_compile_group_success() {
        let ext = UtilExtension::new();
        let xml = r#"<util:Group Id="grp1" Name="Admins" Domain="WORKGROUP" />"#;
        let parser = crate::wix::xml::XmlParser::new();
        let node = parser.parse(xml).unwrap_or_default();

        let mut section = IntermediateSection::new(SectionType::Product, Some("prod".to_string()));
        let mut tables = HashMap::new();

        ext.compile_node(&node, Some("cmp1"), &mut section, &mut tables)
            .unwrap_or_default();

        let fields = tables
            .get("_util:Group")
            .and_then(|t| t.records.first())
            .map_or(&[][..], |r| r.fields());
        assert_eq!(
            fields.first().cloned().unwrap_or_default(),
            FieldValue::String("grp1".to_string())
        );
        assert_eq!(
            fields.get(1).cloned().unwrap_or_default(),
            FieldValue::String("cmp1".to_string())
        );
        assert_eq!(
            fields.get(2).cloned().unwrap_or_default(),
            FieldValue::String("Admins".to_string())
        );
        assert_eq!(
            fields.get(3).cloned().unwrap_or_default(),
            FieldValue::String("WORKGROUP".to_string())
        );
    }

    #[test]
    fn test_compile_group_errors() {
        let ext = UtilExtension::new();
        let parser = crate::wix::xml::XmlParser::new();
        let mut section = IntermediateSection::new(SectionType::Product, None);

        let node_no_id = parser
            .parse(r#"<util:Group Name="A" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_no_id, Some("c"), &mut section, &mut HashMap::new())
            .is_err());

        let node_no_name = parser.parse(r#"<util:Group Id="g" />"#).unwrap_or_default();
        assert!(ext
            .compile_node(&node_no_name, Some("c"), &mut section, &mut HashMap::new())
            .is_err());

        let node_ok = parser
            .parse(r#"<util:Group Id="g" Name="A" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_ok, None, &mut section, &mut HashMap::new())
            .is_err());
    }

    #[test]
    fn test_compile_file_share_success() {
        let ext = UtilExtension::new();
        let xml = r#"<util:FileShare Id="fs1" Name="Share" Description="Desc" />"#;
        let parser = crate::wix::xml::XmlParser::new();
        let node = parser.parse(xml).unwrap_or_default();

        let mut section = IntermediateSection::new(SectionType::Product, Some("prod".to_string()));
        let mut tables = HashMap::new();

        ext.compile_node(&node, Some("cmp1"), &mut section, &mut tables)
            .unwrap_or_default();

        let fields = tables
            .get("_util:FileShare")
            .and_then(|t| t.records.first())
            .map_or(&[][..], |r| r.fields());
        assert_eq!(
            fields.first().cloned().unwrap_or_default(),
            FieldValue::String("fs1".to_string())
        );
        assert_eq!(
            fields.get(1).cloned().unwrap_or_default(),
            FieldValue::String("Share".to_string())
        );
        assert_eq!(
            fields.get(2).cloned().unwrap_or_default(),
            FieldValue::String("Desc".to_string())
        );
        assert_eq!(
            fields.get(3).cloned().unwrap_or_default(),
            FieldValue::String("cmp1".to_string())
        );
    }

    #[test]
    fn test_compile_file_share_errors() {
        let ext = UtilExtension::new();
        let parser = crate::wix::xml::XmlParser::new();
        let mut section = IntermediateSection::new(SectionType::Product, None);

        let node_no_id = parser
            .parse(r#"<util:FileShare Name="A" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_no_id, Some("c"), &mut section, &mut HashMap::new())
            .is_err());

        let node_no_name = parser
            .parse(r#"<util:FileShare Id="f" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_no_name, Some("c"), &mut section, &mut HashMap::new())
            .is_err());

        let node_ok = parser
            .parse(r#"<util:FileShare Id="f" Name="A" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_ok, None, &mut section, &mut HashMap::new())
            .is_err());
    }

    #[test]
    fn test_compile_xml_file_success() {
        let ext = UtilExtension::new();
        let xml =
            r#"<util:XmlFile Id="x1" File="app.config" ElementPath="//appSettings" Value="val" />"#;
        let parser = crate::wix::xml::XmlParser::new();
        let node = parser.parse(xml).unwrap_or_default();

        let mut section = IntermediateSection::new(SectionType::Product, Some("prod".to_string()));
        let mut tables = HashMap::new();

        ext.compile_node(&node, Some("cmp1"), &mut section, &mut tables)
            .unwrap_or_default();

        let fields = tables
            .get("_util:XmlFile")
            .and_then(|t| t.records.first())
            .map_or(&[][..], |r| r.fields());
        assert_eq!(
            fields.first().cloned().unwrap_or_default(),
            FieldValue::String("x1".to_string())
        );
        assert_eq!(
            fields.get(1).cloned().unwrap_or_default(),
            FieldValue::String("app.config".to_string())
        );
        assert_eq!(
            fields.get(2).cloned().unwrap_or_default(),
            FieldValue::String("//appSettings".to_string())
        );
        assert_eq!(
            fields.get(3).cloned().unwrap_or_default(),
            FieldValue::String("val".to_string())
        );
        assert_eq!(
            fields.get(4).cloned().unwrap_or_default(),
            FieldValue::String("cmp1".to_string())
        );
    }

    #[test]
    fn test_compile_xml_file_errors() {
        let ext = UtilExtension::new();
        let parser = crate::wix::xml::XmlParser::new();
        let mut section = IntermediateSection::new(SectionType::Product, None);

        let node_no_id = parser
            .parse(r#"<util:XmlFile File="a" ElementPath="b" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_no_id, Some("c"), &mut section, &mut HashMap::new())
            .is_err());

        let node_no_file = parser
            .parse(r#"<util:XmlFile Id="x" ElementPath="b" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_no_file, Some("c"), &mut section, &mut HashMap::new())
            .is_err());

        let node_no_path = parser
            .parse(r#"<util:XmlFile Id="x" File="a" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_no_path, Some("c"), &mut section, &mut HashMap::new())
            .is_err());

        let node_ok = parser
            .parse(r#"<util:XmlFile Id="x" File="a" ElementPath="b" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&node_ok, None, &mut section, &mut HashMap::new())
            .is_err());
    }

    #[test]
    fn test_unsupported_element() {
        let ext = UtilExtension::new();
        let xml = "<util:Unsupported />";
        let parser = crate::wix::xml::XmlParser::new();
        let node = parser.parse(xml).unwrap_or_default();

        let mut section = IntermediateSection::new(SectionType::Product, None);
        let mut tables = HashMap::new();

        let res = ext.compile_node(&node, Some("cmp1"), &mut section, &mut tables);
        assert!(matches!(res, Err(MsiError::WixExtension { .. })));
    }

    #[test]
    fn test_link_database_stub() {
        let ext = UtilExtension::new();
        let mut db = LinkedDatabase::new().unwrap_or_default();

        // Empty table test
        db.tables.insert("_util:User".to_string(), Vec::new());
        assert!(ext.link_database(&mut db).is_ok());

        // Setup dummy _util:User table with record
        let row = Record::with_fields(vec![
            FieldValue::String("usr1".to_string()),
            FieldValue::String("cmp1".to_string()),
            FieldValue::String("admin".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Long(5),
        ]);
        db.add_or_merge_record("_util:User", row)
            .unwrap_or_default();

        assert!(ext.link_database(&mut db).is_ok());

        // Verify WixUtilUser table was created
        assert!(db.tables.contains_key("WixUtilUser"));
        let util_user_tbl = db.tables.get("WixUtilUser").cloned().unwrap_or_default();
        assert_eq!(util_user_tbl.len(), 1);

        // Verify CustomAction was injected
        assert!(db.tables.contains_key("CustomAction"));
        let ca_tbl = db.tables.get("CustomAction").cloned().unwrap_or_default();
        assert!(ca_tbl
            .iter()
            .any(|r| r.fields().first().cloned().unwrap_or_default()
                == FieldValue::String("WixUtilExecUsers".to_string())));

        // Verify InstallExecuteSequence was injected
        assert!(db.tables.contains_key("InstallExecuteSequence"));
        let ies_tbl = db
            .tables
            .get("InstallExecuteSequence")
            .cloned()
            .unwrap_or_default();
        assert!(ies_tbl
            .iter()
            .any(|r| r.fields().first().cloned().unwrap_or_default()
                == FieldValue::String("WixUtilExecUsers".to_string())));
    }

    #[test]
    fn test_link_database_duplicate_ca_failure() {
        let ext = UtilExtension::new();
        let mut db = LinkedDatabase::new().unwrap_or_default();

        let row = Record::with_fields(vec![
            FieldValue::String("usr1".to_string()),
            FieldValue::String("cmp1".to_string()),
            FieldValue::String("admin".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Long(5),
        ]);
        db.add_or_merge_record("_util:User", row)
            .unwrap_or_default();

        // Add a conflicting CustomAction
        db.add_or_merge_record(
            "CustomAction",
            Record::with_fields(vec![
                FieldValue::String("WixUtilExecUsers".to_string()),
                FieldValue::Long(1), // Different type
                FieldValue::String(String::new()),
                FieldValue::String("Different".to_string()),
            ]),
        )
        .unwrap_or_default();

        assert!(ext.link_database(&mut db).is_err());
    }

    #[test]
    fn test_link_database_duplicate_sequence_failure() {
        let ext = UtilExtension::new();
        let mut empty_user_db = LinkedDatabase::new().unwrap_or_default();
        empty_user_db
            .tables
            .insert("_util:User".to_string(), Vec::new());
        assert!(ext.link_database(&mut empty_user_db).is_ok());

        let mut db = LinkedDatabase::new().unwrap_or_default();

        let row = Record::with_fields(vec![
            FieldValue::String("usr1".to_string()),
            FieldValue::String("cmp1".to_string()),
            FieldValue::String("admin".to_string()),
            FieldValue::String(String::new()),
            FieldValue::String(String::new()),
            FieldValue::Long(5),
        ]);
        db.add_or_merge_record("_util:User", row)
            .unwrap_or_default();

        // Add a conflicting InstallExecuteSequence
        db.add_or_merge_record(
            "InstallExecuteSequence",
            Record::with_fields(vec![
                FieldValue::String("WixUtilExecUsers".to_string()),
                FieldValue::Null,
                FieldValue::Short(9999), // Different sequence
            ]),
        )
        .unwrap_or_default();

        assert!(ext.link_database(&mut db).is_err());

        // Exercise util:EventSource missing Name, missing EventMessageFile, missing parent Component, KeyPath, extra attributes, ServiceConfigFailureActions, and X86/A64 stub DLLs
        let parser = crate::wix::xml::XmlParser::new();
        let mut sec = IntermediateSection::new(SectionType::Fragment, Some("frag".to_string()));
        let mut tbls = HashMap::new();
        let n_no_name = parser.parse("<util:EventSource />").unwrap_or_default();
        assert!(ext
            .compile_node(&n_no_name, Some("C1"), &mut sec, &mut tbls)
            .is_err());

        let n_no_msg = parser
            .parse(r#"<util:EventSource Name="Evt" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&n_no_msg, Some("C1"), &mut sec, &mut tbls)
            .is_err());

        let n_valid = parser
            .parse(r#"<util:EventSource Name="Evt" EventMessageFile="msg.dll" KeyPath="yes" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&n_valid, None, &mut sec, &mut tbls)
            .is_err());
        assert!(ext
            .compile_node(&n_valid, Some("C1"), &mut sec, &mut tbls)
            .is_ok());
        assert!(tbls.contains_key("_WixComponentRegistryKeyPath"));

        let n_extra = parser
            .parse(r#"<util:EventSource Name="Evt2" EventMessageFile="msg.dll" KeyPath="no" CategoryMessageFile="cat.dll" CategoryCount="3" ParameterMessageFile="prm.dll" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&n_extra, Some("C1"), &mut sec, &mut tbls)
            .is_ok());

        let n_svc_fa = parser
            .parse(r#"<util:ServiceConfigFailureActions ServiceName="Svc1" ResetPeriod="60" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&n_svc_fa, Some("C1"), &mut sec, &mut tbls)
            .is_ok());

        let n_svc_cfg = parser
            .parse(r#"<util:ServiceConfig ServiceName="Svc1" DelayedAutoStart="yes" />"#)
            .unwrap_or_default();
        assert!(ext
            .compile_node(&n_svc_cfg, Some("C1"), &mut sec, &mut tbls)
            .is_ok());

        let mut db_arch = LinkedDatabase::default();
        for ca_src in ["Wix4UtilCA_X86", "Wix4UtilCA_A64", "Wix4UtilCA_X64"] {
            db_arch.add_record(
                "CustomAction",
                Record::with_fields(vec![
                    FieldValue::String(format!("CA_{ca_src}")),
                    FieldValue::Short(1),
                    FieldValue::String(ca_src.to_string()),
                    FieldValue::String("WixQuietExec".to_string()),
                ]),
            );
        }
        assert!(ext.link_database(&mut db_arch).is_ok());
        assert!(db_arch
            .embedded_cabinets
            .contains_key("Binary.Wix4UtilCA_X86"));
        assert!(db_arch
            .embedded_cabinets
            .contains_key("Binary.Wix4UtilCA_A64"));
        assert!(db_arch
            .embedded_cabinets
            .contains_key("Binary.Wix4UtilCA_X64"));
    }
}
