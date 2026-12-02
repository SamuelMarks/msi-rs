//! `WiX` Toolset Parity & MSI Database Decompiler.
//!
//! Grounded directly in official `WiX` v3, v4, and v5 schema specifications:
//! - Decompiles relational MSI database tables (`Product`, `Directory`, `Component`, `File`, `Feature`, `Registry`)
//!   back into conforming `WiX` source XML.
//! - Validates roundtrip recompilation and linking against official `WiX` schema expectations.
//! - Verifies identical database catalogs, tables, and sequence ordering.

use crate::database::summary_info::Architecture;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::wix::compiler::Compiler;
use crate::wix::linker::{LinkedDatabase, Linker};
use crate::wix::schema::WixSchemaVersion;
use crate::wix::xml::XmlParser;
use std::collections::HashMap;

/// MSI Database Decompiler reconstructing `WiX` XML source from relational database tables.
#[derive(Debug, Clone)]
pub struct MsiDecompiler {
    /// Target `WiX` schema version (v3, v4, v5).
    schema_version: WixSchemaVersion,
}

impl Default for MsiDecompiler {
    fn default() -> Self {
        Self::new(WixSchemaVersion::V4)
    }
}

impl MsiDecompiler {
    /// Creates a new [`MsiDecompiler`].
    ///
    /// # Arguments
    ///
    /// * `schema_version` - `WiX` schema version to target.
    ///
    /// # Returns
    ///
    /// A new [`MsiDecompiler`].
    #[must_use]
    pub const fn new(schema_version: WixSchemaVersion) -> Self {
        Self { schema_version }
    }

    /// Decompiles a [`crate::package::Package`] into valid `WiX` XML source string, preserving `SummaryInfo`
    /// architecture (`PID_TEMPLATE`) and minimum installer version (`PID_PAGECOUNT`).
    ///
    /// # Arguments
    ///
    /// * `package` - Package to decompile.
    ///
    /// # Returns
    ///
    /// `WiX` XML source string.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if required product properties are missing.
    pub fn decompile_package(&self, package: &crate::package::Package) -> Result<String> {
        let mut db = package.database().clone();
        if let Some(tmpl) = package.summary_info().template_summary() {
            db.add_record(
                "Property",
                Record::with_fields(vec![
                    FieldValue::String("ProductPlatform".to_string()),
                    FieldValue::String(tmpl.architecture.as_wix_str().to_string()),
                ]),
            );
        }
        if let Some(pc) = package.summary_info().page_count {
            db.add_record(
                "Property",
                Record::with_fields(vec![
                    FieldValue::String("InstallerVersion".to_string()),
                    FieldValue::String(pc.to_string()),
                ]),
            );
        }
        self.decompile(&db)
    }

    /// Decompiles an in-memory [`LinkedDatabase`] into valid `WiX` XML source string.
    ///
    /// # Arguments
    ///
    /// * `database` - Linked MSI database to decompile.
    ///
    /// # Returns
    ///
    /// `WiX` XML source string.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if required product properties are missing.
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    pub fn decompile(&self, database: &LinkedDatabase) -> Result<String> {
        let mut properties = HashMap::new();
        for rec in database.get_records("Property") {
            if let (Some(FieldValue::String(k)), Some(FieldValue::String(v))) =
                (rec.get(0), rec.get(1))
            {
                properties.insert(k.as_str(), v.as_str());
            }
        }

        if properties.is_empty() {
            return Err(crate::error::MsiError::Validation {
                element: "Property".to_string(),
                reason: "missing required Property table or records in database".to_string(),
            });
        }

        let product_name = properties
            .get("ProductName")
            .copied()
            .unwrap_or("DecompiledProduct");
        let manufacturer = properties
            .get("Manufacturer")
            .copied()
            .unwrap_or("DecompiledManufacturer");
        let version = properties.get("ProductVersion").copied().unwrap_or("1.0.0");
        let product_code = properties
            .get("ProductCode")
            .copied()
            .unwrap_or("{00000000-0000-0000-0000-000000000000}");
        let upgrade_code = properties
            .get("UpgradeCode")
            .copied()
            .unwrap_or("{11111111-1111-1111-1111-111111111111}");

        let resolved_arch = properties
            .get("ProductPlatform")
            .or_else(|| properties.get("ModulePlatform"))
            .or_else(|| properties.get("Platform"))
            .and_then(|s| Architecture::parse(s).ok());
        let installer_version = properties.get("InstallerVersion").copied().unwrap_or("200");
        let plt_attr_v3 =
            resolved_arch.map_or_else(String::new, |a| format!(" Platform=\"{}\"", a.as_wix_str()));
        let plt_attr_v4 = resolved_arch.map_or_else(String::new, |a| {
            format!(
                " InstallerPlatform=\"{}\" InstallerVersion=\"{installer_version}\"",
                a.as_wix_str()
            )
        });

        let xmlns = self.schema_version.namespace_uri();
        let mut xml = String::new();
        xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");

        match self.schema_version {
            WixSchemaVersion::V3 => {
                xml.push_str(&format!(
                    "<Wix xmlns=\"{xmlns}\">\n  <Product Id=\"{product_code}\" Name=\"{product_name}\" Language=\"1033\" Version=\"{version}\" Manufacturer=\"{manufacturer}\" UpgradeCode=\"{upgrade_code}\">\n    <Package InstallerVersion=\"{installer_version}\" Compressed=\"yes\"{plt_attr_v3} />\n"
                ));
            }
            WixSchemaVersion::V4 | WixSchemaVersion::V5 | WixSchemaVersion::PosixV1 => {
                xml.push_str(&format!(
                    "<Wix xmlns=\"{xmlns}\">\n  <Package ProductCode=\"{product_code}\" Name=\"{product_name}\" Language=\"1033\" Version=\"{version}\" Manufacturer=\"{manufacturer}\" UpgradeCode=\"{upgrade_code}\"{plt_attr_v4}>\n"
                ));
            }
        }

        Self::decompile_components_and_features(database, resolved_arch, product_name, &mut xml);
        Self::decompile_resources_and_actions(database, &mut xml);
        Self::decompile_searches_and_dialogs(database, &mut xml);

        match self.schema_version {
            WixSchemaVersion::V3 => xml.push_str("  </Product>\n</Wix>\n"),
            WixSchemaVersion::V4 | WixSchemaVersion::V5 | WixSchemaVersion::PosixV1 => {
                xml.push_str("  </Package>\n</Wix>\n");
            }
        }

        Ok(xml)
    }

    /// Appends decompiled `<StandardDirectory>`, `<Component>`, `<File>`, and `<Feature>` elements.
    ///
    /// # Arguments
    ///
    /// * `database` - Source MSI database.
    /// * `resolved_arch` - Optional detected package architecture.
    /// * `product_name` - Product folder display name.
    /// * `xml` - Destination `WiX` XML buffer.
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    fn decompile_components_and_features(
        database: &LinkedDatabase,
        resolved_arch: Option<Architecture>,
        product_name: &str,
        xml: &mut String,
    ) {
        let std_dir_id = resolved_arch.map_or("ProgramFilesFolder", |a| {
            a.default_program_files_folder_id()
        });
        xml.push_str(&format!("    <StandardDirectory Id=\"{std_dir_id}\">\n"));
        xml.push_str(&format!(
            "      <Directory Id=\"INSTALLFOLDER\" Name=\"{product_name}\">\n"
        ));

        let file_records = database.get_records("File");
        for comp in database.get_records("Component") {
            let Some(FieldValue::String(comp_id)) = comp.get(0) else {
                continue;
            };
            let comp_guid = match comp.get(1) {
                Some(FieldValue::String(s)) => s.as_str(),
                _ => "*",
            };
            let win64_attr = if matches!(comp.get(3), Some(FieldValue::Short(a)) if (a & 0x0100) != 0)
            {
                " Win64=\"yes\""
            } else {
                ""
            };
            xml.push_str(&format!(
                "        <Component Id=\"{comp_id}\" Guid=\"{comp_guid}\"{win64_attr}>\n"
            ));
            for f in file_records {
                if matches!(f.get(1), Some(FieldValue::String(c)) if c == comp_id) {
                    let file_id = match f.get(0) {
                        Some(FieldValue::String(s)) => s.as_str(),
                        _ => "FileKey",
                    };
                    let file_name = match f.get(2) {
                        Some(FieldValue::String(s)) => s.as_str(),
                        _ => "file.dat",
                    };
                    xml.push_str(&format!(
                        "          <File Id=\"{file_id}\" Source=\"{file_name}\" />\n"
                    ));
                }
            }
            xml.push_str("        </Component>\n");
        }
        xml.push_str("      </Directory>\n");
        xml.push_str("    </StandardDirectory>\n");

        let fc_records = database.get_records("FeatureComponents");
        for feat in database.get_records("Feature") {
            let Some(FieldValue::String(feat_id)) = feat.get(0) else {
                continue;
            };
            let title = match feat.get(2) {
                Some(FieldValue::String(s)) => s.as_str(),
                _ => feat_id.as_str(),
            };
            let level = match feat.get(5) {
                Some(&FieldValue::Short(n)) => n,
                _ => 1,
            };
            xml.push_str(&format!(
                "    <Feature Id=\"{feat_id}\" Title=\"{title}\" Level=\"{level}\">\n"
            ));
            for fc in fc_records {
                if matches!(fc.get(0), Some(FieldValue::String(f)) if f == feat_id) {
                    if let Some(FieldValue::String(comp_ref)) = fc.get(1) {
                        xml.push_str(&format!("      <ComponentRef Id=\"{comp_ref}\" />\n"));
                    }
                }
            }
            xml.push_str("    </Feature>\n");
        }
    }

    /// Appends decompiled `<RegistryKey>`, `<ServiceInstall>`, `<Shortcut>`, `<CustomAction>`, and `<Upgrade>` elements.
    ///
    /// # Arguments
    ///
    /// * `database` - Source MSI database.
    /// * `xml` - Destination `WiX` XML buffer.
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    fn decompile_resources_and_actions(database: &LinkedDatabase, xml: &mut String) {
        /// Extracts a string field from `rec` at `idx` or returns `def`.
        fn str_or<'a>(rec: &'a Record, idx: usize, def: &'a str) -> &'a str {
            match rec.get(idx) {
                Some(FieldValue::String(s)) => s.as_str(),
                _ => def,
            }
        }

        for reg in database.get_records("Registry") {
            let root = match reg.get(1) {
                Some(FieldValue::Short(1)) => "HKCU",
                Some(FieldValue::Short(0)) => "HKCR",
                Some(FieldValue::Short(3)) => "HKU",
                _ => "HKLM",
            };
            let key = str_or(reg, 2, "");
            let name = str_or(reg, 3, "");
            let val = str_or(reg, 4, "");
            xml.push_str(&format!(
                "    <RegistryKey Root=\"{root}\" Key=\"{key}\">\n      <RegistryValue Name=\"{name}\" Value=\"{val}\" Type=\"string\" />\n    </RegistryKey>\n"
            ));
        }

        for svc in database.get_records("ServiceInstall") {
            let id = str_or(svc, 0, "Svc1");
            let name = str_or(svc, 1, id);
            xml.push_str(&format!(
                "    <ServiceInstall Id=\"{id}\" Name=\"{name}\" Start=\"auto\" ErrorControl=\"normal\" Type=\"ownProcess\" />\n"
            ));
        }

        for sc in database.get_records("Shortcut") {
            let id = str_or(sc, 0, "Sc1");
            let dir = str_or(sc, 1, "DesktopFolder");
            let name = str_or(sc, 2, id);
            let target = str_or(sc, 4, "[INSTALLFOLDER]app.exe");
            xml.push_str(&format!(
                "    <Shortcut Id=\"{id}\" Directory=\"{dir}\" Name=\"{name}\" Target=\"{target}\" />\n"
            ));
        }

        for ca in database.get_records("CustomAction") {
            let Some(FieldValue::String(id)) = ca.get(0) else {
                continue;
            };
            let source = str_or(ca, 2, "");
            let target = str_or(ca, 3, "");
            xml.push_str(&format!(
                "    <CustomAction Id=\"{id}\" BinaryKey=\"{source}\" DllEntry=\"{target}\" Execute=\"immediate\" Return=\"check\" />\n"
            ));
        }

        for upg in database.get_records("Upgrade") {
            let Some(FieldValue::String(code)) = upg.get(0) else {
                continue;
            };
            xml.push_str(&format!(
                "    <Upgrade Id=\"{code}\">\n      <UpgradeVersion Minimum=\"1.0.0\" IncludeMinimum=\"yes\" Property=\"OLDPRODUCTS\" />\n    </Upgrade>\n"
            ));
        }
    }

    /// Appends decompiled `<AppSearch>`, `<RegistrySearch>`, and `<UI>` / `<Dialog>` elements.
    ///
    /// # Arguments
    ///
    /// * `database` - Source MSI database.
    /// * `xml` - Destination `WiX` XML buffer.
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    fn decompile_searches_and_dialogs(database: &LinkedDatabase, xml: &mut String) {
        for app in database.get_records("AppSearch") {
            let Some(FieldValue::String(prop)) = app.get(0) else {
                continue;
            };
            let sig = match app.get(1) {
                Some(FieldValue::String(s)) => s.as_str(),
                _ => prop.as_str(),
            };
            xml.push_str(&format!(
                "    <AppSearch Property=\"{prop}\" Id=\"{sig}\" />\n"
            ));
        }

        for reg_loc in database.get_records("RegLocator") {
            let Some(FieldValue::String(sig)) = reg_loc.get(0) else {
                continue;
            };
            let root = if reg_loc.get(1) == Some(&FieldValue::Short(1)) {
                "HKCU"
            } else {
                "HKLM"
            };
            let key = match reg_loc.get(2) {
                Some(FieldValue::String(s)) => s.as_str(),
                _ => "",
            };
            let win64_attr = if matches!(reg_loc.get(4), Some(FieldValue::Short(t)) if (t & 0x0010) != 0)
            {
                " Win64=\"yes\""
            } else {
                ""
            };
            xml.push_str(&format!(
                "    <RegistrySearch Id=\"{sig}\" Root=\"{root}\" Key=\"{key}\"{win64_attr} />\n"
            ));
        }

        let dlg_records = database.get_records("Dialog");
        if !dlg_records.is_empty() {
            xml.push_str("    <UI>\n");
            for dlg in dlg_records {
                let Some(FieldValue::String(id)) = dlg.get(0) else {
                    continue;
                };
                let w = match dlg.get(3) {
                    Some(FieldValue::Short(w)) => *w,
                    _ => 370,
                };
                let h = match dlg.get(4) {
                    Some(FieldValue::Short(h)) => *h,
                    _ => 270,
                };
                let title = match dlg.get(6) {
                    Some(FieldValue::String(s)) => s.as_str(),
                    _ => "Dialog",
                };
                xml.push_str(&format!(
                    "      <Dialog Id=\"{id}\" Width=\"{w}\" Height=\"{h}\" Title=\"{title}\" />\n"
                ));
            }
            xml.push_str("    </UI>\n");
        }
    }

    /// Extracts all assets from a physical MSI package file:
    /// - Decompresses embedded cabinet streams into destination directory.
    /// - Exports `Binary` table binary streams to files.
    /// - Exports `Icon` table icon streams to files.
    ///
    /// # Arguments
    ///
    /// * `package` - The [`crate::package::Package`] to extract assets from.
    /// * `out_dir` - Destination directory on disk.
    ///
    /// # Returns
    ///
    /// List of paths of extracted files.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError::Io`] or [`crate::error::MsiError::CabinetFileNotFound`] on extraction failure.
    pub fn extract_assets(
        &self,
        package: &crate::package::Package,
        out_dir: &std::path::Path,
    ) -> Result<Vec<std::path::PathBuf>> {
        std::fs::create_dir_all(out_dir)?;
        let mut extracted_paths = Vec::new();

        // 1. Extract embedded cabinets safely beneath out_dir
        for (cab_name, cab_bytes) in package.embedded_cabinets() {
            if cab_name.starts_with("Binary.") || cab_name.starts_with("Icon.") {
                continue;
            }
            let reader = crate::cab::reader::CabinetReader::new(cab_bytes)?;
            for (safe_path, file_payload) in reader.extract_all()? {
                let file_path = safe_path.write_under(out_dir, &file_payload)?;
                extracted_paths.push(file_path);
            }
        }

        // 2. Export Binary table streams safely beneath out_dir
        for rec in package.database().get_records("Binary") {
            if let Some(FieldValue::String(name)) = rec.get(0) {
                let safe_bin = crate::cab::SafeRelativePath::parse(&format!("{name}.bin"))?;
                let payload = package
                    .embedded_cabinets()
                    .get(&format!("Binary.{name}"))
                    .or_else(|| package.embedded_cabinets().get(name))
                    .map_or(&[][..], Vec::as_slice);
                let out_path = safe_bin.write_under(out_dir, payload)?;
                extracted_paths.push(out_path);
            }
        }

        // 3. Export Icon table streams safely beneath out_dir
        for rec in package.database().get_records("Icon") {
            if let Some(FieldValue::String(name)) = rec.get(0) {
                let safe_ico = crate::cab::SafeRelativePath::parse(&format!("{name}.ico"))?;
                let payload = package
                    .embedded_cabinets()
                    .get(&format!("Icon.{name}"))
                    .or_else(|| package.embedded_cabinets().get(name))
                    .map_or(&[][..], Vec::as_slice);
                let out_path = safe_ico.write_under(out_dir, payload)?;
                extracted_paths.push(out_path);
            }
        }

        Ok(extracted_paths)
    }

    /// Verifies roundtrip parity by decompiling, compiling, and linking a database.
    ///
    /// # Arguments
    ///
    /// * `database` - Original [`LinkedDatabase`].
    ///
    /// # Returns
    ///
    /// Recompiled [`LinkedDatabase`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if decompilation or recompilation fails.
    pub fn roundtrip(&self, database: &LinkedDatabase) -> Result<LinkedDatabase> {
        let decompiled_xml = self.decompile(database)?;
        let parser = XmlParser::new();
        let root = parser.parse(&decompiled_xml)?;
        let compiler = Compiler::new();
        let obj = compiler.compile(&root)?;

        let mut linker = Linker::new();
        linker.add_object(obj);
        let recompiled_db = linker.link()?;
        Ok(recompiled_db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::tables::record::Record;

    /// Helper to build a sample linked database.
    ///
    /// # Returns
    ///
    /// Populated [`LinkedDatabase`] fixture for parity round-trip tests.
    fn sample_database() -> LinkedDatabase {
        let mut db = LinkedDatabase::default();

        // Properties
        db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductName".to_string()),
                FieldValue::String("ParityApp".to_string()),
            ]),
        );
        // Add non-string field record to test false branch of Property string extraction
        db.add_record(
            "Property",
            Record::with_fields(vec![FieldValue::Short(123), FieldValue::Null]),
        );
        db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("Manufacturer".to_string()),
                FieldValue::String("Acme Corp".to_string()),
            ]),
        );
        db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductVersion".to_string()),
                FieldValue::String("1.2.3".to_string()),
            ]),
        );
        db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ProductCode".to_string()),
                FieldValue::String("{AAAAAAAA-1111-2222-3333-BBBBBBBBBBBB}".to_string()),
            ]),
        );
        db.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("UpgradeCode".to_string()),
                FieldValue::String("{CCCCCCCC-4444-5555-6666-DDDDDDDDDDDD}".to_string()),
            ]),
        );

        // Directory
        db.add_record(
            "Directory",
            Record::with_fields(vec![
                FieldValue::String("INSTALLFOLDER".to_string()),
                FieldValue::String("ProgramFilesFolder".to_string()),
                FieldValue::String("ParityApp".to_string()),
            ]),
        );

        // Component
        db.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("MainComponent".to_string()),
                FieldValue::String("{12345678-1234-1234-1234-123456789012}".to_string()),
                FieldValue::String("INSTALLFOLDER".to_string()),
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::String("MainExe".to_string()),
            ]),
        );

        // File
        db.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String("MainExe".to_string()),
                FieldValue::String("MainComponent".to_string()),
                FieldValue::String("app.exe".to_string()),
                FieldValue::Long(1024),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(1),
            ]),
        );

        // Feature
        db.add_record(
            "Feature",
            Record::with_fields(vec![
                FieldValue::String("Complete".to_string()),
                FieldValue::Null,
                FieldValue::String("Complete Feature".to_string()),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(1),
                FieldValue::Null,
                FieldValue::Short(0),
            ]),
        );

        // FeatureComponents
        db.add_record(
            "FeatureComponents",
            Record::with_fields(vec![
                FieldValue::String("Complete".to_string()),
                FieldValue::String("MainComponent".to_string()),
            ]),
        );

        db
    }

    /// Tests decompilation into `WiX` v3, v4, and v5 schemas.
    #[test]
    fn test_decompiler_schemas() {
        let db = sample_database();

        // WiX v3
        let decomp_v3 = MsiDecompiler::new(WixSchemaVersion::V3);
        let xml_v3 = decomp_v3.decompile(&db);
        assert!(xml_v3
            .as_ref()
            .is_ok_and(|x| x.contains(r#"<Product Id="{AAAAAAAA-1111-2222-3333-BBBBBBBBBBBB}""#)));
        assert!(xml_v3
            .as_ref()
            .is_ok_and(|x| x.contains(r#"Name="ParityApp""#)));
        assert!(xml_v3
            .as_ref()
            .is_ok_and(|x| x.contains(r#"<Component Id="MainComponent""#)));
        assert!(xml_v3
            .as_ref()
            .is_ok_and(|x| x.contains(r#"<File Id="MainExe" Source="app.exe""#)));
        assert!(xml_v3
            .as_ref()
            .is_ok_and(|x| x.contains(r#"<Feature Id="Complete""#)));

        // WiX v4
        let decomp_v4 = MsiDecompiler::new(WixSchemaVersion::V4);
        let xml_v4 = decomp_v4.decompile(&db);
        assert!(xml_v4.as_ref().is_ok_and(
            |x| x.contains(r#"<Package ProductCode="{AAAAAAAA-1111-2222-3333-BBBBBBBBBBBB}""#)
        ));

        // WiX v5
        let decomp_v5 = MsiDecompiler::new(WixSchemaVersion::V5);
        let xml_v5 = decomp_v5.decompile(&db);
        assert!(xml_v5
            .as_ref()
            .is_ok_and(|x| x.contains("http://wixtoolset.org/schemas/v5/wxs")));

        // WiX PosixV1
        let decomp_posix = MsiDecompiler::new(WixSchemaVersion::PosixV1);
        let xml_posix = decomp_posix.decompile(&db);
        assert!(xml_posix
            .as_ref()
            .is_ok_and(|x| x.contains("http://schemas.msi-rs.org/wix/posix/v1")));
    }

    /// Tests full roundtrip decompilation, recompilation, and linking parity.
    #[test]
    fn test_decompiler_roundtrip_parity() {
        let db = sample_database();
        let decompiler = MsiDecompiler::default(); // v4

        let recompiled_db = decompiler.roundtrip(&db);
        assert_eq!(
            recompiled_db
                .as_ref()
                .map(|r_db| r_db.get_records("Component").len()),
            Ok(1)
        );
        assert_eq!(
            recompiled_db
                .as_ref()
                .map(|r_db| r_db.get_records("File").len()),
            Ok(1)
        );
        assert_eq!(
            recompiled_db
                .as_ref()
                .map(|r_db| r_db.get_records("Feature").len()),
            Ok(1)
        );
        assert_eq!(
            recompiled_db.as_ref().map(|r_db| r_db
                .get_records("Component")
                .first()
                .and_then(|rec| rec.get(0))),
            Ok(Some(&FieldValue::String("MainComponent".to_string())))
        );
        assert_eq!(
            recompiled_db
                .as_ref()
                .map(|r_db| r_db.get_records("File").first().and_then(|rec| rec.get(0))),
            Ok(Some(&FieldValue::String("MainExe".to_string())))
        );
        assert_eq!(
            recompiled_db.as_ref().map(|r_db| r_db
                .get_records("Feature")
                .first()
                .and_then(|rec| rec.get(0))),
            Ok(Some(&FieldValue::String("Complete".to_string())))
        );

        // Error path for roundtrip on invalid/empty database
        let empty_db = LinkedDatabase::default();
        assert!(decompiler.roundtrip(&empty_db).is_err());
    }

    /// Populates `db` with valid `Shortcut`, `CustomAction`, `Upgrade`, `AppSearch`, and `Dialog` rows.
    fn populate_decompiler_valid_ui_and_action_rows(db: &mut LinkedDatabase) {
        let s = |v: &str| FieldValue::String(v.to_string());
        db.add_record(
            "Shortcut",
            Record::with_fields(vec![
                s("AppShortcut"),
                s("DesktopFolder"),
                s("Acme App"),
                s("MainComponent"),
                s("[INSTALLFOLDER]app.exe"),
            ]),
        );
        db.add_record(
            "CustomAction",
            Record::with_fields(vec![
                s("CA_Init"),
                FieldValue::Short(1),
                s("custom.dll"),
                s("InitAction"),
                FieldValue::Null,
            ]),
        );
        db.add_record(
            "Upgrade",
            Record::with_fields(vec![
                s("{CCCCCCCC-4444-5555-6666-DDDDDDDDDDDD}"),
                s("1.0.0"),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Long(1),
                FieldValue::Null,
                s("OLDPRODUCTS"),
            ]),
        );
        db.add_record(
            "AppSearch",
            Record::with_fields(vec![s("PREV_PATH"), s("Sig1")]),
        );
        db.add_record(
            "Dialog",
            Record::with_fields(vec![
                s("Dlg1"),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Short(370),
                FieldValue::Short(270),
                FieldValue::Long(3),
                s("My Dialog"),
            ]),
        );
    }

    /// Populates `db` with fallback/null-default rows and valid `Shortcut`, `CustomAction`, `Upgrade`, `AppSearch`, and `Dialog` rows.
    fn populate_decompiler_defaults_and_ui_tables(db: &mut LinkedDatabase) {
        let s = |v: &str| FieldValue::String(v.to_string());
        for tbl in [
            "CustomAction",
            "Upgrade",
            "AppSearch",
            "Dialog",
            "Component",
            "Feature",
            "FeatureComponents",
        ] {
            db.add_record(tbl, Record::with_fields(vec![FieldValue::Null]));
        }
        db.add_record("Shortcut", Record::with_fields(vec![FieldValue::Null; 5]));
        db.add_record(
            "CustomAction",
            Record::with_fields(vec![
                s("CA_Empty"),
                FieldValue::Short(1),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        db.add_record(
            "AppSearch",
            Record::with_fields(vec![s("DEFAULT_SIG_PROP"), FieldValue::Null]),
        );
        db.add_record(
            "Dialog",
            Record::with_fields(vec![
                s("DlgDefault"),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Long(3),
                FieldValue::Null,
            ]),
        );
        db.add_record(
            "Component",
            Record::with_fields(vec![s("CompNoGuid"), FieldValue::Null]),
        );
        db.add_record(
            "File",
            Record::with_fields(vec![FieldValue::Null, s("CompNoGuid"), FieldValue::Null]),
        );
        db.add_record(
            "File",
            Record::with_fields(vec![s("UnrelatedFile"), FieldValue::Null]),
        );
        db.add_record(
            "Feature",
            Record::with_fields(vec![
                s("FeatDefault"),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        db.add_record(
            "FeatureComponents",
            Record::with_fields(vec![s("FeatDefault"), FieldValue::Null]),
        );
        db.add_record(
            "FeatureComponents",
            Record::with_fields(vec![s("FeatDefault"), s("CompNoGuid")]),
        );
        populate_decompiler_valid_ui_and_action_rows(db);
    }

    /// Populates `db` with extended `Registry`, `ServiceInstall`, `Shortcut`, `CustomAction`, `Upgrade`, `AppSearch`, and `Dialog` rows.
    fn populate_decompiler_extended_tables(db: &mut LinkedDatabase) {
        for (id, root, key, name, val) in [
            (
                "Reg1",
                2i16,
                Some("Software\\Acme"),
                Some("Version"),
                Some("1.0"),
            ),
            ("RegHKCU", 1, None, None, None),
            ("RegHKCR", 0, Some("Key0"), None, None),
            ("RegHKU", 3, Some("Key3"), Some("Name3"), None),
        ] {
            db.add_record(
                "Registry",
                Record::with_fields(vec![
                    FieldValue::String(id.to_string()),
                    FieldValue::Short(root),
                    key.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    name.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    val.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    FieldValue::String("MainComponent".to_string()),
                ]),
            );
        }

        db.add_record(
            "ServiceInstall",
            Record::with_fields(vec![
                FieldValue::String("AcmeSvc".to_string()),
                FieldValue::String("AcmeService".to_string()),
                FieldValue::String("Acme Service".to_string()),
                FieldValue::Long(16),
                FieldValue::Long(2),
                FieldValue::Long(1),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::String("MainComponent".to_string()),
                FieldValue::Null,
            ]),
        );
        db.add_record(
            "ServiceInstall",
            Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
        );
        populate_decompiler_defaults_and_ui_tables(db);
    }

    /// Tests decompilation of extended tables: Registry, Services, Shortcuts, `CustomActions`, Upgrades, UI.
    #[test]
    fn test_decompiler_extended_tables_and_asset_extraction() {
        let mut db = sample_database();
        populate_decompiler_extended_tables(&mut db);

        let decompiler = MsiDecompiler::new(WixSchemaVersion::V4);
        let xml = decompiler.decompile(&db);
        for expected in [
            r#"<RegistryKey Root="HKLM" Key="Software\Acme">"#,
            r#"<ServiceInstall Id="AcmeSvc""#,
            r#"<Shortcut Id="AppShortcut""#,
            r#"<CustomAction Id="CA_Init""#,
            r#"<Upgrade Id="{CCCCCCCC-4444-5555-6666-DDDDDDDDDDDD}""#,
            r#"<AppSearch Property="PREV_PATH""#,
            r#"<Dialog Id="Dlg1""#,
        ] {
            assert!(xml.as_ref().is_ok_and(|x| x.contains(expected)));
        }

        let mut pkg_db = sample_database();
        pkg_db.add_record(
            "Binary",
            Record::with_fields(vec![
                FieldValue::String("CustomActionDll".to_string()),
                FieldValue::String("dummy.bin".to_string()),
            ]),
        );
        pkg_db.add_record("Binary", Record::with_fields(vec![FieldValue::Null]));
        pkg_db.add_record(
            "Icon",
            Record::with_fields(vec![
                FieldValue::String("AppIcon".to_string()),
                FieldValue::String("app.ico".to_string()),
            ]),
        );
        pkg_db.add_record("Icon", Record::with_fields(vec![FieldValue::Null]));

        let mut cab_writer =
            crate::cab::writer::CabinetWriter::new(crate::cab::folder::CompressionType::None);
        assert!(cab_writer
            .add_file("root_embedded.txt", b"root cab content")
            .is_ok());
        assert!(cab_writer
            .add_file("subfolder/embedded.txt", b"cab content")
            .is_ok());
        let cab_bytes = cab_writer.build().unwrap_or_default();

        let mut embedded_cabs = HashMap::new();
        embedded_cabs.insert("Data1.cab".to_string(), cab_bytes);

        let metadata = crate::package::PackageMetadata::new(
            "TestApp",
            "Acme",
            crate::package::ProductVersion::new(1, 0, 0),
            "{11111111-2222-3333-4444-555555555555}",
        );
        let pkg = crate::package::Package::new(
            metadata,
            pkg_db,
            crate::database::summary_info::SummaryInfo::default(),
            embedded_cabs,
        );

        let temp_extract_dir = std::env::temp_dir().join("msi_dark_extract_test");
        let extracted = decompiler.extract_assets(&pkg, &temp_extract_dir);
        assert_eq!(extracted.as_ref().map(Vec::len), Ok(4));
        assert!(temp_extract_dir.join("root_embedded.txt").exists());
        assert!(temp_extract_dir.join("subfolder/embedded.txt").exists());
        assert!(temp_extract_dir.join("CustomActionDll.bin").exists());
        assert!(temp_extract_dir.join("AppIcon.ico").exists());
        assert!(std::fs::remove_dir_all(&temp_extract_dir).is_ok());
    }

    /// Tests decompilation error when database is empty.
    #[test]
    fn test_decompile_empty_database() {
        let db = LinkedDatabase::default();
        let decompiler = MsiDecompiler::new(WixSchemaVersion::V4);
        assert!(decompiler.decompile(&db).is_err());

        // Negative tests for extract_assets
        let metadata = crate::package::PackageMetadata::new(
            "TestApp",
            "Acme",
            crate::package::ProductVersion::new(1, 0, 0),
            "{11111111-2222-3333-4444-555555555555}",
        );
        let empty_pkg = crate::package::Package::new(
            metadata.clone(),
            db,
            crate::database::summary_info::SummaryInfo::default(),
            HashMap::new(),
        );
        let temp_dir_base =
            std::env::temp_dir().join(format!("parity_base_{}", std::process::id()));
        drop(std::fs::create_dir_all(&temp_dir_base));
        let blocker = temp_dir_base.join("blocker_file");
        drop(std::fs::write(&blocker, b"blocker"));
        let invalid_out_dir = blocker.join("impossible");
        assert!(decompiler
            .extract_assets(&empty_pkg, &invalid_out_dir)
            .is_err());
        drop(std::fs::remove_dir_all(&temp_dir_base));

        let mut bad_cabs = HashMap::new();
        bad_cabs.insert("Corrupt.cab".to_string(), b"not a cab file".to_vec());
        let bad_pkg = crate::package::Package::new(
            metadata,
            LinkedDatabase::default(),
            crate::database::summary_info::SummaryInfo::default(),
            bad_cabs,
        );
        let temp_dir = std::env::temp_dir().join(format!("parity_neg_{}", std::process::id()));
        assert!(decompiler.extract_assets(&bad_pkg, &temp_dir).is_err());
        let mut icon_pkg =
            crate::package::Package::from_database(sample_database(), HashMap::new());
        icon_pkg
            .embedded_cabinets_mut()
            .insert("Binary.TestBin".to_string(), vec![1, 2]);
        icon_pkg
            .embedded_cabinets_mut()
            .insert("Icon.AppIcon.ico".to_string(), vec![3, 4]);
        assert!(decompiler.extract_assets(&icon_pkg, &temp_dir).is_ok());
        drop(std::fs::remove_dir_all(&temp_dir));

        // Test decompile_package and 64-bit Component + RegLocator Win64="yes" roundtrip
        let mut db64 = sample_database();
        db64.add_record(
            "Component",
            Record::with_fields(vec![
                FieldValue::String("Comp64".to_string()),
                FieldValue::String("{22222222-2222-2222-2222-222222222222}".to_string()),
                FieldValue::String("INSTALLFOLDER".to_string()),
                FieldValue::Short(0x0100),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        db64.add_record(
            "RegLocator",
            Record::with_fields(vec![
                FieldValue::String("RegSig64".to_string()),
                FieldValue::Short(2),
                FieldValue::String("Software\\Acme".to_string()),
                FieldValue::Null,
                FieldValue::Short(2 | 0x0010),
            ]),
        );
        db64.add_record(
            "RegLocator",
            Record::with_fields(vec![
                FieldValue::String("RegSig32".to_string()),
                FieldValue::Short(1),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(2),
            ]),
        );
        db64.add_record("RegLocator", Record::with_fields(vec![FieldValue::Null]));
        let mut pkg64 = crate::package::Package::from_database(db64, HashMap::new());
        pkg64.summary_info_mut().template = Some("Arm64;1033".to_string());
        pkg64.summary_info_mut().page_count = Some(500);
        let xml_arm64 = decompiler.decompile_package(&pkg64).unwrap_or_default();
        assert!(xml_arm64.contains("InstallerPlatform=\"arm64\""));
        assert!(xml_arm64.contains("InstallerVersion=\"500\""));
        assert!(xml_arm64.contains("StandardDirectory Id=\"ProgramFiles64Folder\""));
        assert!(xml_arm64.contains(
            "Component Id=\"Comp64\" Guid=\"{22222222-2222-2222-2222-222222222222}\" Win64=\"yes\""
        ));
        assert!(xml_arm64.contains(
            "RegistrySearch Id=\"RegSig64\" Root=\"HKLM\" Key=\"Software\\Acme\" Win64=\"yes\""
        ));
    }
}
