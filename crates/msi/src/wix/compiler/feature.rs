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
///
/// # Returns
///
/// Combined `i16` bitmask for `Feature.Attributes`.
fn parse_feature_attributes(child: &XmlNode) -> i16 {
    let mut feat_attrs: i16 = 0;
    if child
        .attribute("AllowAdvertise")
        .is_some_and(|s| s.eq_ignore_ascii_case("no"))
        || child
            .attribute("Absent")
            .is_some_and(|s| s.eq_ignore_ascii_case("disallow"))
    {
        feat_attrs |= 0x0010;
    }
    match child.attribute("InstallDefault") {
        Some("local") => feat_attrs |= 0x0001,
        Some("source") => feat_attrs |= 0x0002,
        Some("followParent") => feat_attrs |= 0x0004,
        _ => {}
    }
    if child
        .attribute("TypicalDefault")
        .is_some_and(|s| s.eq_ignore_ascii_case("advertise"))
    {
        feat_attrs |= 0x0008;
    }
    feat_attrs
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
    let display: Option<i16> = match child.attribute("Display") {
        Some("hidden") => Some(0),
        Some("collapse") => Some(1),
        Some("expand") => Some(2),
        Some(s) => s.parse().ok(),
        None => None,
    };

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
        attributes: parse_feature_attributes(child),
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
                let cond_text = if sub.text.is_empty() { "1" } else { &sub.text };
                tables
                    .entry("Condition".to_string())
                    .or_insert_with(|| IntermediateTable::new("Condition"))
                    .push_record(Record::with_fields(vec![
                        FieldValue::String(feat_id_str.to_string()),
                        FieldValue::Short(cond_level),
                        FieldValue::String(cond_text.to_string()),
                    ]));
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

    for sub in &child.children {
        let sub_span = SourceSpan::new(sub.line, sub.column);
        if sub.tag == "ComponentRef" {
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
        } else if sub.tag == "ComponentGroupRef" {
            let cg_ref_id = sub.attribute("Id").unwrap_or("");
            section.add_reference(Reference::with_span("ComponentGroup", cg_ref_id, sub_span));
            tables
                .entry("_FeatureComponentGroupRef".to_string())
                .or_insert_with(|| IntermediateTable::new("_FeatureComponentGroupRef"))
                .push_record(Record::with_fields(vec![
                    FieldValue::String(feat_ref_id.to_string()),
                    FieldValue::String(cg_ref_id.to_string()),
                ]));
        }
    }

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
