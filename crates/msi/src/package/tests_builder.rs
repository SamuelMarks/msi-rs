//! Unit tests for [`ProductVersion`], [`PackageMetadata`], [`PackageBuilder`], and [`Package::from_database`].

use crate::cfb::{CfbReader, StorageClsid};
use crate::database::summary_info::{Architecture, ComponentBitnessRule};
use crate::database::tables::core::{
    ComponentRow, DirectoryRow, FeatureRow, FileRow, MediaRow, PropertyRow,
};
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::types::{
    ComponentName, DirectoryId, FeatureName, FileKey, PropertyName,
};
use crate::database::LinkedDatabase;
use crate::error::{MsiError, Result};
use crate::package::{Package, PackageMetadata, ProductVersion};
use crate::platform::Guid;
use std::collections::HashMap;
use std::str::FromStr;

/// Verifies [`Package::default`] initializes default metadata, summary title, and empty tables.
#[test]
fn test_package_default() {
    let pkg = Package::default();
    assert_eq!(pkg.metadata().product_name(), "WiX Application");
    assert!(pkg.database().tables.is_empty());
    assert_eq!(
        pkg.summary_info().title.as_deref(),
        Some("Installation Database")
    );
    assert!(pkg.embedded_cabinets().is_empty());
}

/// Verifies [`ProductVersion`] constructors, component getters, and `Display` formatting.
#[test]
fn test_product_version_getters_and_parse() {
    let v = ProductVersion::new(1, 2, 3);
    assert_eq!(v.major(), 1);
    assert_eq!(v.minor(), 2);
    assert_eq!(v.build(), 3);
    assert_eq!(format!("{v}"), "1.2.3");

    assert_eq!(
        ProductVersion::parse("2.5"),
        Ok(ProductVersion::new(2, 5, 0))
    );
    assert_eq!(
        ProductVersion::parse("3.4.500"),
        Ok(ProductVersion::new(3, 4, 500))
    );

    for invalid in [
        "1",
        "1.2.3.4",
        "abc.1.0",
        "1.abc.0",
        "1.2.abc",
        "300.0.0",
        "1.300.0",
        "1.0.70000",
    ] {
        assert!(matches!(
            ProductVersion::parse(invalid),
            Err(MsiError::InvalidArgument { .. })
        ));
    }
}

/// Verifies [`PackageBuilder`] populates tables, cabinets, `product_guid`, `upgrade_guid`, and mutators.
#[test]
fn test_builder_full_authoring_and_guid_setters() -> Result<()> {
    let dir = DirectoryId::new("TARGETDIR")?;
    let comp = ComponentName::new("Comp1")?;
    let feat = FeatureName::new("Feat1")?;
    let file = FileKey::new("File1")?;
    let prod_guid = Guid::from_str("{11111111-2222-3333-4444-555555555555}")?;
    let upg_guid = Guid::from_str("{99999999-9999-9999-9999-999999999999}")?;

    let mut pkg = Package::builder()
        .product_name("Example Product")
        .manufacturer("Example Corp")
        .version(ProductVersion::new(1, 0, 0))
        .product_guid(prod_guid)
        .upgrade_guid(upg_guid)
        .add_property("CUSTOMPROP", "Val1")
        .add_directory(DirectoryRow {
            directory: dir.clone(),
            directory_parent: None,
            default_dir: "SourceDir".to_string(),
        })
        .add_component(ComponentRow {
            component: comp.clone(),
            component_id: None,
            directory: dir,
            attributes: 0,
            condition: None,
            key_path: None,
        })
        .add_feature(FeatureRow {
            feature: feat,
            feature_parent: None,
            title: Some("Title".to_string()),
            description: None,
            display: None,
            level: 1,
            directory: None,
            attributes: 0,
        })
        .add_file(FileRow {
            file,
            component: comp,
            file_name: "test.txt".to_string(),
            file_size: 100,
            version: None,
            language: None,
            attributes: None,
            sequence: 1,
        })
        .add_media(MediaRow {
            disk_id: 1,
            last_sequence: 10,
            disk_prompt: None,
            cabinet: Some("#cab1.cab".to_string()),
            volume_label: None,
            source: None,
        })
        .add_embedded_cabinet("#cab1.cab", vec![1, 2, 3, 4])
        .add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("EXTRAPROP".to_string()),
                FieldValue::String("ExtraVal".to_string()),
            ]),
        )
        .build()?;

    crate::check_eq!(pkg.metadata().product_name(), "Example Product");
    crate::check_eq!(pkg.metadata().manufacturer(), "Example Corp");
    crate::check_eq!(pkg.metadata().version(), ProductVersion::new(1, 0, 0));
    crate::check_eq!(
        pkg.metadata().product_code(),
        "{11111111-2222-3333-4444-555555555555}"
    );
    crate::check_eq!(
        pkg.database().get_property_value("UpgradeCode"),
        Some("{99999999-9999-9999-9999-999999999999}")
    );

    pkg.metadata_mut().product_name = "Mutated Product".to_string();
    crate::check_eq!(pkg.metadata().product_name(), "Mutated Product");
    crate::check_ne!(pkg.database().get_records("Property").len(), 0);
    crate::check_ne!(pkg.database_mut().get_records("Property").len(), 0);

    crate::check_eq!(pkg.summary_info().page_count, Some(500));
    pkg.summary_info_mut().page_count = Some(600);
    crate::check_eq!(pkg.summary_info().page_count, Some(600));

    pkg.add_embedded_cabinet("#runtime.cab", vec![7, 8, 9]);
    crate::check_eq!(
        pkg.get_embedded_cabinet("runtime.cab"),
        Some(&[7, 8, 9][..])
    );
    crate::check_eq!(
        pkg.get_embedded_cabinet("#cab1.cab"),
        Some(&[1, 2, 3, 4][..])
    );
    crate::check_eq!(pkg.get_embedded_cabinet("#nonexistent.cab"), None);
    crate::check_eq!(pkg.embedded_cabinets().len(), 2);
    pkg.embedded_cabinets_mut()
        .insert("cab2.cab".to_string(), vec![5, 6]);
    crate::check_eq!(pkg.get_embedded_cabinet("#cab2.cab"), Some(&[5, 6][..]));
    crate::check_eq!(pkg.embedded_cabinets().len(), 3);
    Ok(())
}

/// Verifies `Debug` formatting on [`PackageMetadata`] and [`PackageBuilder`] and string `upgrade_code`.
#[test]
fn test_package_metadata_and_builder_debug_and_upgrade_code() -> Result<()> {
    let meta = PackageMetadata::new(
        "Name",
        "Manufacturer",
        ProductVersion::new(1, 0, 0),
        "{00000000-0000-0000-0000-000000000000}",
    );
    crate::check!(format!("{meta:?}").contains("Manufacturer"));

    let pb = Package::builder().upgrade_code("{88888888-8888-8888-8888-888888888888}");
    crate::check!(format!("{pb:?}").contains("88888888"));

    let pkg = pb
        .product_name("Name")
        .manufacturer("Manufacturer")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{00000000-0000-0000-0000-000000000000}")
        .build()?;
    crate::check_eq!(
        pkg.database().get_property_value("UpgradeCode"),
        Some("{88888888-8888-8888-8888-888888888888}")
    );
    Ok(())
}

/// Verifies [`PackageBuilder::build`] returns exact [`MsiError::Validation`] diagnostics on missing or whitespace identity fields.
#[test]
fn test_builder_validation_errors() {
    assert_eq!(
        Package::builder()
            .manufacturer("Example Corp")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{GUID}")
            .build(),
        Err(MsiError::Validation {
            element: "ProductName".to_string(),
            reason: "Product name must not be empty".to_string(),
        })
    );
    assert_eq!(
        Package::builder()
            .product_name("   ")
            .manufacturer("Example Corp")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{GUID}")
            .build(),
        Err(MsiError::Validation {
            element: "ProductName".to_string(),
            reason: "Product name must not be empty".to_string(),
        })
    );
    assert_eq!(
        Package::builder()
            .product_name("Product")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{GUID}")
            .build(),
        Err(MsiError::Validation {
            element: "Manufacturer".to_string(),
            reason: "Manufacturer must not be empty".to_string(),
        })
    );
    assert_eq!(
        Package::builder()
            .product_name("Product")
            .manufacturer(" ")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{GUID}")
            .build(),
        Err(MsiError::Validation {
            element: "Manufacturer".to_string(),
            reason: "Manufacturer must not be empty".to_string(),
        })
    );
    assert_eq!(
        Package::builder()
            .product_name("Product")
            .manufacturer("Corp")
            .product_code("{GUID}")
            .build(),
        Err(MsiError::Validation {
            element: "ProductVersion".to_string(),
            reason: "Product version must be specified".to_string(),
        })
    );
    assert_eq!(
        Package::builder()
            .product_name("Product")
            .manufacturer("Corp")
            .version(ProductVersion::new(1, 0, 0))
            .build(),
        Err(MsiError::Validation {
            element: "ProductCode".to_string(),
            reason: "Product code must not be empty".to_string(),
        })
    );
    assert_eq!(
        Package::builder()
            .product_name("Product")
            .manufacturer("Corp")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("   ")
            .build(),
        Err(MsiError::Validation {
            element: "ProductCode".to_string(),
            reason: "Product code must not be empty".to_string(),
        })
    );
    assert!(matches!(
        Package::builder()
            .product_name("Product")
            .manufacturer("Corp")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{11111111-2222-3333-4444-555555555555}")
            .add_property("", "val")
            .build(),
        Err(MsiError::Validation { .. })
    ));
}

/// Verifies [`PackageBuilder`] platform, template, language, and root `MsiPackage` CLSID emission.
#[test]
fn test_package_builder_platform_and_root_clsid() -> Result<()> {
    let v = ProductVersion::new(1, 0, 0);

    let pkg_x64 = Package::builder()
        .product_name("X64 App")
        .manufacturer("Acme")
        .version(v)
        .product_code("{00000000-0000-0000-0000-000000000001}")
        .platform(Architecture::X64)
        .build()?;
    crate::check_eq!(pkg_x64.summary_info().template.as_deref(), Some("x64;1033"));

    let bytes = pkg_x64.to_bytes()?;
    let reader = CfbReader::new(&bytes)?;
    crate::check_eq!(reader.root_clsid(), StorageClsid::MsiPackage);
    crate::check!(reader.root_clsid().is_msi_package());

    let pkg_custom = Package::builder()
        .product_name("Custom App")
        .manufacturer("Acme")
        .version(v)
        .product_code("{00000000-0000-0000-0000-000000000002}")
        .template("Arm64;1033,1036")
        .build()?;
    crate::check_eq!(
        pkg_custom.summary_info().template.as_deref(),
        Some("Arm64;1033,1036")
    );

    for (prop_key, prop_val, extra, expected_tmpl) in [
        ("Platform", "x64", None, "x64;1033"),
        ("SummaryTemplate", "x64;1033,1036", None, "x64;1033,1036"),
        ("ProductLanguage", "1036", None, "Intel;1036"),
        (
            "ProductPlatform",
            "ia64",
            Some(("Languages", "1033")),
            "Intel64;1033",
        ),
        (
            "ModulePlatform",
            "x64",
            Some(("ModuleLanguage", "1031")),
            "x64;1031",
        ),
        ("Language", "1041", None, "Intel;1041"),
    ] {
        let mut b = Package::builder()
            .product_name("Prop App")
            .manufacturer("Acme")
            .version(v)
            .product_code("{00000000-0000-0000-0000-000000000003}")
            .add_property(prop_key, prop_val);
        if let Some((ek, ev)) = extra {
            b = b.add_property(ek, ev);
        }
        let pkg = b.build()?;
        crate::check_eq!(pkg.summary_info().template.as_deref(), Some(expected_tmpl));
    }
    Ok(())
}

/// Verifies cross-architecture component bitness rules (`Default`, `Always32`, `Always64`) and validation errors.
#[test]
fn test_package_builder_cross_architecture_and_bitness() -> Result<()> {
    let v = ProductVersion::new(2, 0, 0);

    let mut builder = Package::builder()
        .product_name("Arm64 Product")
        .manufacturer("Acme")
        .version(v)
        .product_code("{11111111-1111-1111-1111-111111111111}")
        .architecture(Architecture::Arm64)
        .installer_version(200)
        .languages(vec![1033])
        .add_language(1036)
        .add_component(ComponentRow {
            component: ComponentName::from_static("AutoComp64"),
            component_id: None,
            directory: DirectoryId::from_static("TARGETDIR"),
            attributes: 0,
            condition: None,
            key_path: None,
        });
    for (id, guid, bitness, attrs, cond, kp) in [
        (
            "CompDefault",
            "*",
            ComponentBitnessRule::Default,
            0,
            Some("VersionNT64"),
            Some("file1"),
        ),
        (
            "CompAlways32",
            "?",
            ComponentBitnessRule::Always32,
            0x0100,
            None,
            None,
        ),
        (
            "CompAlways64",
            "",
            ComponentBitnessRule::Always64,
            0,
            None,
            None,
        ),
        (
            "CompExplicitGuid",
            "{22222222-2222-2222-2222-222222222222}",
            ComponentBitnessRule::Default,
            0,
            None,
            None,
        ),
    ] {
        builder =
            builder.add_component_with_bitness(id, guid, "TARGETDIR", bitness, attrs, cond, kp)?;
    }
    let pkg_arm64 = builder.build()?;

    crate::check_eq!(
        pkg_arm64.summary_info().template.as_deref(),
        Some("Arm64;1033,1036")
    );
    crate::check_eq!(pkg_arm64.summary_info().page_count, Some(500));

    let comps = pkg_arm64.database().get_records("Component");
    crate::check_eq!(comps.len(), 5);
    crate::check_eq!(
        crate::error::slice_get(comps, 0)?.get(3),
        Some(&FieldValue::Short(0x0100))
    );
    crate::check_eq!(
        crate::error::slice_get(comps, 1)?.get(3),
        Some(&FieldValue::Short(0x0100))
    );
    crate::check_eq!(
        crate::error::slice_get(comps, 2)?.get(3),
        Some(&FieldValue::Short(0))
    );
    crate::check_eq!(
        crate::error::slice_get(comps, 3)?.get(3),
        Some(&FieldValue::Short(0x0100))
    );
    Ok(())
}

/// Verifies late 64-bit component promotion via `Platform` property and `add_component_with_bitness` errors.
#[test]
fn test_package_builder_late_64bit_promotion_and_bitness_errors() -> Result<()> {
    let v = ProductVersion::new(2, 0, 0);
    let pkg_late_64 = Package::builder()
        .product_name("Late64")
        .manufacturer("Acme")
        .version(v)
        .product_code("{11111111-1111-1111-1111-111111111111}")
        .add_component(ComponentRow {
            component: ComponentName::from_static("CompLate"),
            component_id: None,
            directory: DirectoryId::from_static("TARGETDIR"),
            attributes: 0,
            condition: None,
            key_path: None,
        })
        .add_property("Platform", "x64")
        .build()?;
    crate::check_eq!(
        crate::error::slice_get(pkg_late_64.database().get_records("Component"), 0)?.get(3),
        Some(&FieldValue::Short(0x0100))
    );

    crate::check!(Package::builder()
        .add_component_with_bitness(
            "",
            "*",
            "TARGETDIR",
            ComponentBitnessRule::Default,
            0,
            None,
            None
        )
        .is_err());
    crate::check!(Package::builder()
        .add_component_with_bitness(
            "ValidComp",
            "*",
            "",
            ComponentBitnessRule::Default,
            0,
            None,
            None
        )
        .is_err());
    crate::check!(Package::builder()
        .add_component_with_bitness(
            "ValidComp",
            "bad-guid",
            "TARGETDIR",
            ComponentBitnessRule::Default,
            0,
            None,
            None
        )
        .is_err());
    Ok(())
}

/// Verifies [`Package::from_database`] synthesis across explicit properties, privileges, wildcards, and codepages.
#[test]
fn test_package_from_database_properties_and_privileges() -> Result<()> {
    let mut db = LinkedDatabase::default();
    for (k, v) in [
        ("ProductName", "TestApp"),
        ("Manufacturer", "TestAuthor"),
        ("ProductVersion", "2.5.1"),
        ("ProductCode", "{12345678-1234-1234-1234-123456789012}"),
        ("ProductCodepage", "65001"),
    ] {
        db.add_record(
            "Property",
            PropertyRow {
                property: PropertyName::new(k)?,
                value: v.to_string(),
            }
            .to_record(),
        );
    }
    let mut cabs = HashMap::new();
    cabs.insert("#cab1.cab".to_string(), vec![1, 2, 3]);
    let pkg1 = Package::from_database(db, cabs);
    crate::check_eq!(pkg1.metadata().product_name(), "TestApp");
    crate::check_eq!(pkg1.metadata().manufacturer(), "TestAuthor");
    crate::check_eq!(pkg1.metadata().version(), ProductVersion::new(2, 5, 1));
    crate::check_eq!(pkg1.summary_info().word_count, Some(2));
    crate::check_eq!(pkg1.summary_info().codepage, Some(65001));

    for (code_marker, priv_mode, expected_wc) in [("*", "limited", 8), ("?", "elevated", 0)] {
        let mut db_var = LinkedDatabase::default();
        db_var.add_record(
            "Property",
            PropertyRow {
                property: PropertyName::from_static("ProductCode"),
                value: code_marker.to_string(),
            }
            .to_record(),
        );
        db_var.add_record(
            "Property",
            PropertyRow {
                property: PropertyName::from_static("InstallPrivileges"),
                value: priv_mode.to_string(),
            }
            .to_record(),
        );
        db_var.add_record(
            "Property",
            PropertyRow {
                property: PropertyName::from_static("SummaryCodepage"),
                value: "1252".to_string(),
            }
            .to_record(),
        );
        let pkg_var = Package::from_database(db_var, HashMap::new());
        crate::check_eq!(pkg_var.metadata().product_code().len(), 38);
        crate::check_eq!(pkg_var.summary_info().word_count, Some(expected_wc));
        crate::check_eq!(pkg_var.summary_info().codepage, Some(1252));
    }
    Ok(())
}

/// Verifies [`Package::from_database`] and x86 [`PackageBuilder`] language, platform, and template fallbacks.
#[test]
fn test_package_from_database_platform_and_template_fallbacks() -> Result<()> {
    let def_bitness = ComponentBitnessRule::Default;
    let x86_b = Package::builder()
        .product_name("X86 Product")
        .manufacturer("Acme")
        .version(ProductVersion::new(2, 0, 0))
        .product_code("{11111111-1111-1111-1111-111111111111}")
        .architecture(Architecture::X86)
        .add_property("ProductLanguage", "invalid_lcid")
        .add_property("InstallerVersion", "200");
    let x86_b = x86_b.add_component_with_bitness(
        "CompX86",
        "*",
        "TARGETDIR",
        def_bitness,
        0,
        None,
        None,
    )?;
    let pkg_x86 = x86_b.build()?;
    crate::check_eq!(
        pkg_x86.summary_info().template.as_deref(),
        Some("Intel;1033")
    );
    crate::check_eq!(pkg_x86.summary_info().page_count, Some(200));

    let mut db_mod = LinkedDatabase::default();
    for (k, v) in [
        ("ModulePlatform", "arm64"),
        ("ModuleLanguage", "invalid_lang"),
        ("InstallerVersion", "300"),
    ] {
        db_mod.add_record(
            "Property",
            PropertyRow {
                property: PropertyName::from_static(k),
                value: v.to_string(),
            }
            .to_record(),
        );
    }
    let pkg_mod = Package::from_database(db_mod, HashMap::new());
    crate::check_eq!(
        pkg_mod.summary_info().template.as_deref(),
        Some("Arm64;1033")
    );
    crate::check_eq!(pkg_mod.summary_info().page_count, Some(500));

    for (plat_k, plat_v, lang_k, lang_v, expected) in [
        (
            "ProductPlatform",
            "x64",
            "Languages",
            "1033,1036",
            "x64;1033,1036",
        ),
        ("Platform", "arm64", "Language", "1040", "Arm64;1040"),
    ] {
        let mut db_pl = LinkedDatabase::default();
        db_pl.add_record(
            "Property",
            PropertyRow {
                property: PropertyName::from_static(plat_k),
                value: plat_v.to_string(),
            }
            .to_record(),
        );
        db_pl.add_record(
            "Property",
            PropertyRow {
                property: PropertyName::from_static(lang_k),
                value: lang_v.to_string(),
            }
            .to_record(),
        );
        crate::check_eq!(
            Package::from_database(db_pl, HashMap::new())
                .summary_info()
                .template
                .as_deref(),
            Some(expected)
        );
    }

    let mut db_tmpl = LinkedDatabase::default();
    db_tmpl.add_record(
        "Property",
        PropertyRow {
            property: PropertyName::from_static("SummaryTemplate"),
            value: "Intel;1033".to_string(),
        }
        .to_record(),
    );
    crate::check_eq!(
        Package::from_database(db_tmpl, HashMap::new())
            .summary_info()
            .template
            .as_deref(),
        Some("Intel;1033")
    );
    Ok(())
}

/// Verifies `Package::from_database` sets `PID_WORDCOUNT` bit 1 (`2`) when `Database::embedded_cabinets` or `Media.Cabinet` is populated.
#[test]
fn test_package_from_database_media_and_db_cabinet_word_count() {
    let mut db_with_cab = LinkedDatabase::default();
    db_with_cab
        .embedded_cabinets
        .insert("#db_cab.cab".to_string(), vec![1]);
    assert_eq!(
        Package::from_database(db_with_cab, HashMap::new())
            .summary_info()
            .word_count,
        Some(2)
    );

    let mut db_with_media = LinkedDatabase::default();
    db_with_media.add_record(
        "Media",
        MediaRow {
            disk_id: 1,
            last_sequence: 1,
            disk_prompt: None,
            cabinet: Some("#media.cab".to_string()),
            volume_label: None,
            source: None,
        }
        .to_record(),
    );
    assert_eq!(
        Package::from_database(db_with_media, HashMap::new())
            .summary_info()
            .word_count,
        Some(2)
    );
}
