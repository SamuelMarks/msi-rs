//! `<Feature>`, `<FeatureRef>`, `<FeatureGroup>`, `<FeatureGroupRef>`, `<PackageGroup>`, and `<PackageGroupRef>` compilers.

use super::Compiler;
use crate::database::summary_info::Architecture;
use crate::database::tables::core::{FeatureComponentsRow, FeatureRow};
use crate::database::tables::record::{FieldValue, Record};
use crate::database::tables::types::{ComponentName, DirectoryId, FeatureName};
use crate::error::{MsiError, Result};
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Reference, SourceSpan, Symbol};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Parses `Feature.Attributes` bitmask for a `<Feature>` element.
///
/// # Arguments
///
/// * `child` - `<Feature>` [`XmlNode`].
/// * `schema` - Active [`crate::wix::schema::WixSchemaVersion`], where v4/v5 default `AllowAdvertise` to `"no"`.
///
/// # Returns
///
/// Combined `i16` bitmask for `Feature.Attributes`.
fn parse_feature_attributes(child: &XmlNode, schema: crate::wix::schema::WixSchemaVersion) -> i16 {
    use crate::database::tables::bitflags::FeatureAttributes;
    use crate::wix::schema::WixSchemaVersion;

    let mut feat_attrs: i16 = 0;
    match child.attribute("AllowAdvertise") {
        Some(s) if s.eq_ignore_ascii_case("no") => {
            feat_attrs |= FeatureAttributes::DISALLOWADVERTISE.bits();
        }
        Some(s) if s.eq_ignore_ascii_case("system") => {
            feat_attrs |= FeatureAttributes::NOUNSUPPORTEDADVERTISE.bits();
        }
        None if matches!(schema, WixSchemaVersion::V4 | WixSchemaVersion::V5) => {
            feat_attrs |= FeatureAttributes::DISALLOWADVERTISE.bits();
        }
        _ => {}
    }
    if child
        .attribute("AllowAbsent")
        .is_some_and(|s| s.eq_ignore_ascii_case("no"))
        || child
            .attribute("Absent")
            .is_some_and(|s| s.eq_ignore_ascii_case("disallow"))
    {
        feat_attrs |= FeatureAttributes::UIDISALLOWABSENT.bits();
    }
    match child.attribute("InstallDefault") {
        Some("source") => feat_attrs |= FeatureAttributes::FAVORSOURCE.bits(),
        Some("followParent") => feat_attrs |= FeatureAttributes::FOLLOWPARENT.bits(),
        _ => {}
    }
    if child
        .attribute("TypicalDefault")
        .is_some_and(|s| s.eq_ignore_ascii_case("advertise"))
    {
        feat_attrs |= FeatureAttributes::FAVORADVERTISE.bits();
    }
    feat_attrs
}

/// Computes `Feature.Display` per `WiX` ordering rules (`0` = hidden, odd = expanded, even = collapsed).
///
/// # Arguments
///
/// * `child` - `<Feature>` [`XmlNode`].
/// * `tables` - Intermediate table map inspected for prior `Feature.Display` values.
///
/// # Returns
///
/// Computed `Display` integer, or `None` if an invalid custom string was supplied.
fn compute_feature_display(
    child: &XmlNode,
    tables: &HashMap<String, IntermediateTable>,
) -> Option<i16> {
    let last_display = tables
        .get("Feature")
        .and_then(|t| {
            t.records
                .iter()
                .filter_map(|r| match r.get(4) {
                    Some(&FieldValue::Short(v)) if v > 0 => Some(v),
                    _ => None,
                })
                .max()
        })
        .unwrap_or(0);

    match child.attribute("Display") {
        Some("hidden") => Some(0),
        Some("expand") => {
            let next = if last_display % 2 == 0 {
                last_display.saturating_add(1)
            } else {
                last_display.saturating_add(2)
            };
            Some(next)
        }
        Some("collapse") | None => {
            let next = if last_display % 2 == 0 {
                last_display.saturating_add(2)
            } else {
                last_display.saturating_add(1)
            };
            Some(next)
        }
        Some(s) => s.parse().ok(),
    }
}

/// Compiles a `<Feature>` element and its child component/group/condition/merge references.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<Feature>` [`XmlNode`].
/// * `parent_id` - Optional parent feature identifier.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when `Feature`, `FeatureComponents`, `Condition`, and child features are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` or referenced component identifiers are invalid.
pub(super) fn compile_feature(
    compiler: &Compiler,
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let feat_id_str = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "Feature".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let level: i16 = child
        .attribute("Level")
        .and_then(|l| l.parse().ok())
        .unwrap_or(1);
    let display: Option<i16> = compute_feature_display(child, tables);

    let feat_name = FeatureName::new(feat_id_str)?;
    section.add_symbol(Symbol::new("Feature", feat_id_str));
    if let Some(p) = parent_id {
        section.add_reference(Reference::new("Feature", p));
    }

    let row = FeatureRow {
        feature: feat_name.clone(),
        feature_parent: parent_id.map(FeatureName::from_validated),
        title: child.attribute("Title").map(ToString::to_string),
        description: child.attribute("Description").map(ToString::to_string),
        display,
        level,
        directory: child
            .attribute("ConfigurableDirectory")
            .and_then(|d| DirectoryId::new(d).ok()),
        attributes: parse_feature_attributes(child, compiler.schema_version.get()),
    };
    tables
        .entry("Feature".to_string())
        .or_insert_with(|| IntermediateTable::new("Feature"))
        .push_record(row.to_record());

    compile_feature_children(child, feat_id_str, &feat_name, section, tables)?;
    compiler.compile_element_tree(child, Some(feat_id_str), section, tables, section_arch)
}

/// Compiles direct children (`ComponentRef`, `ComponentGroupRef`, `Condition`, `Merge`, `MergeRef`) of `<Feature>`.
///
/// # Arguments
///
/// * `child` - `<Feature>` [`XmlNode`].
/// * `feat_id_str` - Raw feature identifier string.
/// * `feat_name` - Validated [`FeatureName`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when all direct feature children have been recorded.
///
/// # Errors
///
/// Returns [`MsiError`] if a `ComponentRef` identifier is invalid.
fn compile_feature_children(
    child: &XmlNode,
    feat_id_str: &str,
    feat_name: &FeatureName,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    for sub in &child.children {
        let sub_span = SourceSpan::new(sub.line, sub.column);
        match sub.tag.as_str() {
            "ComponentRef" => {
                if let Some(comp_ref_id) = sub.attribute("Id") {
                    let comp_name = ComponentName::new(comp_ref_id)?;
                    section.add_reference(Reference::with_span(
                        "Component",
                        comp_name.as_str(),
                        sub_span,
                    ));
                    let fc_row = FeatureComponentsRow {
                        feature: feat_name.clone(),
                        component: comp_name,
                    };
                    tables
                        .entry("FeatureComponents".to_string())
                        .or_insert_with(|| IntermediateTable::new("FeatureComponents"))
                        .push_record(fc_row.to_record());
                }
            }
            "ComponentGroupRef" => {
                let cg_ref_id = sub.attribute("Id").unwrap_or("");
                section.add_reference(Reference::with_span("ComponentGroup", cg_ref_id, sub_span));
                tables
                    .entry("_FeatureComponentGroupRef".to_string())
                    .or_insert_with(|| IntermediateTable::new("_FeatureComponentGroupRef"))
                    .push_record(Record::with_fields(vec![
                        FieldValue::String(feat_id_str.to_string()),
                        FieldValue::String(cg_ref_id.to_string()),
                    ]));
            }
            "Condition" => {
                let cond_level: i16 = sub
                    .attribute("Level")
                    .and_then(|l| l.parse().ok())
                    .unwrap_or(0);
                let cond_text = sub
                    .attribute("Condition")
                    .filter(|s| !s.is_empty())
                    .unwrap_or(if sub.text.is_empty() { "1" } else { &sub.text });
                tables
                    .entry("Condition".to_string())
                    .or_insert_with(|| IntermediateTable::new("Condition"))
                    .push_record(Record::with_fields(vec![
                        FieldValue::String(feat_id_str.to_string()),
                        FieldValue::Short(cond_level),
                        FieldValue::String(cond_text.to_string()),
                    ]));
            }
            "Level" => {
                let cond_level: i16 = sub
                    .attribute("Value")
                    .or_else(|| sub.attribute("Level"))
                    .and_then(|l| l.parse().ok())
                    .unwrap_or(0);
                let cond_text = sub
                    .attribute("Condition")
                    .filter(|s| !s.is_empty())
                    .unwrap_or(if sub.text.is_empty() { "1" } else { &sub.text });
                tables
                    .entry("Condition".to_string())
                    .or_insert_with(|| IntermediateTable::new("Condition"))
                    .push_record(Record::with_fields(vec![
                        FieldValue::String(feat_id_str.to_string()),
                        FieldValue::Short(cond_level),
                        FieldValue::String(cond_text.to_string()),
                    ]));
            }
            "Component" => {
                let cid = super::directory_component::resolve_component_id(sub)?;
                let comp_name = ComponentName::new(&cid)?;
                let fc_row = FeatureComponentsRow {
                    feature: feat_name.clone(),
                    component: comp_name,
                };
                tables
                    .entry("FeatureComponents".to_string())
                    .or_insert_with(|| IntermediateTable::new("FeatureComponents"))
                    .push_record(fc_row.to_record());
            }
            "Merge" | "MergeRef" => {
                if let Some(m_id) = sub.attribute("Id") {
                    section.add_reference(Reference::with_span("Module", m_id, sub_span));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Compiles a `<FeatureRef>` element and its child component/group extensions.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<FeatureRef>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when `FeatureComponents`/`_FeatureComponentGroupRef` rows and nested features are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` or referenced component identifiers are invalid.
pub(super) fn compile_feature_ref(
    compiler: &Compiler,
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let feat_ref_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "FeatureRef".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let feat_name = FeatureName::new(feat_ref_id)?;
    let feat_span = SourceSpan::new(child.line, child.column);
    section.add_reference(Reference::with_span("Feature", feat_ref_id, feat_span));

    compile_feature_children(child, feat_ref_id, &feat_name, section, tables)?;
    compiler.compile_element_tree(child, Some(feat_ref_id), section, tables, section_arch)
}

/// Compiles a `<FeatureGroup>` or `<PackageGroup>` container element.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance.
/// * `child` - `<FeatureGroup>` or `<PackageGroup>` [`XmlNode`].
/// * `namespace` - Symbol namespace (`"FeatureGroup"` or `"PackageGroup"`).
/// * `parent_id` - Enclosing parent identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
/// * `section_arch` - Active section [`Architecture`].
///
/// # Returns
///
/// `Ok(())` when group symbol and child subtree are compiled.
///
/// # Errors
///
/// Returns [`MsiError`] if `Id` is missing or child compilation fails.
pub(super) fn compile_named_group(
    compiler: &Compiler,
    child: &XmlNode,
    namespace: &'static str,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
    section_arch: Architecture,
) -> Result<()> {
    let group_id_str = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: namespace.to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let span = SourceSpan::new(child.line, child.column);
    section.add_symbol(Symbol::with_span(namespace, group_id_str, span));
    compiler.compile_element_tree(child, parent_id, section, tables, section_arch)
}

/// Compiles a `<FeatureGroupRef>` or `<PackageGroupRef>` reference element.
///
/// # Arguments
///
/// * `child` - `<FeatureGroupRef>` or `<PackageGroupRef>` [`XmlNode`].
/// * `element_name` - XML tag name reported in diagnostic messages.
/// * `namespace` - Target symbol namespace (`"FeatureGroup"` or `"PackageGroup"`).
/// * `section` - Active [`IntermediateSection`].
///
/// # Returns
///
/// `Ok(())` when the group reference is added.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_named_group_ref(
    child: &XmlNode,
    element_name: &'static str,
    namespace: &'static str,
    section: &mut IntermediateSection,
) -> Result<()> {
    let group_ref_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: element_name.to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let span = SourceSpan::new(child.line, child.column);
    section.add_reference(Reference::with_span(namespace, group_ref_id, span));
    Ok(())
}
