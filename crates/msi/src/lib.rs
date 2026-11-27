#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! # msi
//!
//! A comprehensive Rust library for creating, inspecting, and manipulating Windows Installer (`.msi`) packages.
//!
//! ## Quality Standards
//! - Fully typed interface
//! - Unified error enum
//! - 100% documentation coverage
//! - Strict compiler and clippy warnings

pub mod cab;
pub mod cfb;
pub mod database;
pub mod error;
pub mod execution;
pub mod package;
pub mod platform;
pub mod qa;
pub mod ui;
pub mod wim;
pub mod wix;

pub use cab::SafeRelativePath;
pub use database::{
    Architecture, Bitness, CodePage, ColumnName, ComponentAttributes, ComponentBitnessRule,
    ControlAttributes, CustomActionTypeFlags, Database, DialogAttributes, FeatureAttributes,
    Identifier, InstallerVersion, LanguageId, LinkedDatabase, MsiFileAttributes, PrimaryKey,
    PropertyName, RowId, SummarySecurityFlags, SummaryTemplate, TableName, TemplateSummary,
    TransformErrorFlags, TransformValidationFlags,
};
pub use error::{
    btree_get, ensure, ensure_eq, ensure_ne, map_get, slice_copy, slice_fill, slice_get,
    slice_get_mut, slice_set, slice_with_mut, str_slice, CodecDirection, FontStage,
    IntegrityContext, MsiError, Result,
};
pub use execution::{
    ActionMode, AdvertiseScope, EvaluationContext, InstallState, LoggingOptions, MsiExecOptions,
    RepairFlags, UiLevel,
};
pub use package::{Package, PackageBuilder, PackageMetadata, ProductVersion};
pub use platform::{Guid, Squid};

#[cfg(doctest)]
/// Compiles and executes fenced Rust examples inside workspace Markdown documentation.
mod markdown_doctests {
    #[doc = include_str!("../../../USAGE.md")]
    /// Anchor struct binding `USAGE.md` examples to `rustdoc` test execution.
    pub struct UsageGuideDoctests;
}

#[cfg(test)]
/// Unit tests verifying root-level re-exports across `msi` subsystems.
mod tests {
    use super::*;

    /// Verifies package builder, strong domain identifiers, and typed row re-exports.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if any domain parser or package builder invariant fails.
    #[test]
    fn test_package_and_domain_reexports() -> Result<()> {
        let version = ProductVersion::new(1, 0, 0);
        ensure_eq(&version.major(), &1)?;

        let prod_guid = Guid::parse("{00000000-0000-0000-0000-000000000000}")?;
        let upg_guid = Guid::parse("{11111111-2222-3333-4444-555555555555}")?;
        let pkg = Package::builder()
            .product_name("Test")
            .manufacturer("Test")
            .version(version)
            .product_guid(prod_guid)
            .upgrade_guid(upg_guid)
            .installer_version(InstallerVersion::MSI_50)
            .add_language(LanguageId::EN_US)
            .build()?;

        ensure_eq(pkg.metadata().product_name(), "Test")?;
        ensure_eq(pkg.metadata().manufacturer(), "Test")?;
        ensure_eq(&pkg.summary_info().page_count, &Some(500))?;

        let id = Identifier::parse("MainComp_1")?;
        ensure_eq(id.as_str(), "MainComp_1")?;
        ensure_eq(TableName::parse("Component")?.as_str(), "Component")?;
        ensure_eq(ColumnName::parse("ComponentId")?.as_str(), "ComponentId")?;
        ensure(PropertyName::new("PUBLIC_PROP")?.is_public(), "public prop")?;
        let is_private = !PropertyName::new("PrivateProp")?.is_public();
        ensure(is_private, "private prop")?;
        ensure(CodePage::UTF8.is_utf8(), "utf8 codepage")?;

        let comp_row = database::ComponentRow {
            component: database::ComponentName::new("C1")?,
            component_id: None,
            directory: database::DirectoryId::new("TARGETDIR")?,
            attributes: ComponentAttributes::SIXTY_FOUR_BIT.bits(),
            condition: None,
            key_path: None,
        };
        let comp_attrs = comp_row.typed_attributes();
        ensure_eq(&comp_attrs, &ComponentAttributes::SIXTY_FOUR_BIT)?;
        let feat_row = database::FeatureRow {
            feature: database::FeatureName::new("F1")?,
            feature_parent: None,
            title: None,
            description: None,
            display: Some(1),
            level: 1,
            directory: None,
            attributes: FeatureAttributes::UIDISALLOWABSENT.bits(),
        };
        let feat_attrs = feat_row.typed_attributes();
        ensure_eq(&feat_attrs, &FeatureAttributes::UIDISALLOWABSENT)?;
        Ok(())
    }

    /// Verifies bitflag masks, transform flags, and execution option re-exports.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if any bitflag check or CLI option parse fails.
    #[test]
    fn test_bitflags_and_execution_reexports() -> Result<()> {
        let mut xform = database::transform::DatabaseTransform::new();
        xform.validation_flags = u32::from(TransformValidationFlags::PRODUCT.bits());
        let xform_flags = xform.typed_validation_flags();
        ensure_eq(&xform_flags, &TransformValidationFlags::PRODUCT)?;
        let has_vital = MsiFileAttributes::VITAL.contains(MsiFileAttributes::VITAL);
        ensure(has_vital, "vital flag")?;
        let has_visible = DialogAttributes::VISIBLE.contains(DialogAttributes::VISIBLE);
        ensure(has_visible, "visible flag")?;
        let has_enabled = ControlAttributes::ENABLED.contains(ControlAttributes::ENABLED);
        ensure(has_enabled, "enabled flag")?;
        let has_in_script =
            CustomActionTypeFlags::IN_SCRIPT.contains(CustomActionTypeFlags::IN_SCRIPT);
        ensure(has_in_script, "in_script flag")?;
        let has_ro = SummarySecurityFlags::READ_ONLY_ENFORCED
            .contains(SummarySecurityFlags::READ_ONLY_ENFORCED);
        ensure(has_ro, "read_only flag")?;
        let has_vt =
            TransformErrorFlags::VIEW_TRANSFORM.contains(TransformErrorFlags::VIEW_TRANSFORM);
        ensure(has_vt, "view_transform flag")?;

        let scope = AdvertiseScope::Machine;
        ensure_eq(&scope, &AdvertiseScope::Machine)?;
        let mut ctx = EvaluationContext::new();
        ctx.set_property("KEY", "VAL");
        ensure_eq(&ctx.get_property("KEY"), &Some("VAL"))?;

        let state = InstallState::Local;
        ensure_eq(&state, &InstallState::Local)?;

        let log = LoggingOptions::default();
        ensure_eq(&log.log_file.len(), &0)?;

        let opt = MsiExecOptions::parse(["/i", "test.msi"])?;
        ensure_eq(&opt.ui_level, &UiLevel::Full)?;
        let is_install = matches!(opt.action, ActionMode::Install { .. });
        ensure(is_install, "install action")?;

        let repair = RepairFlags::default();
        ensure_eq(&repair.to_string(), "pecmsu")?;

        let err = MsiError::FileNotFound {
            path: "test".to_string(),
        };
        ensure(err.to_string().contains("test"), "error display")?;
        Ok(())
    }
}
