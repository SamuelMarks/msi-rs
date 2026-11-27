//! `WixVariable`, branding bitmap/icon, license RTF, `Binary`/`Icon` stream, and embedded chainer binder.

use super::media_layout::resolve_source_path;
use super::Linker;
use crate::database::memory::LinkedDatabase;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::execution::properties::EvaluationContext;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Resolves `WixVariable` tokens, binds branding bitmaps, and extracts license RTF.
///
/// # Arguments
///
/// * `linker` - Mutable [`Linker`] receiving embedded bitmap and icon streams.
/// * `db` - Mutable [`LinkedDatabase`] whose `!(wix.*)` tokens, `Binary` rows, and `ScrollableText` controls are updated.
pub(super) fn resolve_wix_variables(linker: &mut Linker, db: &mut LinkedDatabase) {
    let wix_vars = db.tables.get("WixVariable").cloned().unwrap_or_default();
    if wix_vars.is_empty() {
        return;
    }

    let mut var_map: HashMap<String, String> = HashMap::new();
    for r in &wix_vars {
        if let (Some(FieldValue::String(k)), Some(FieldValue::String(v))) = (r.get(0), r.get(1)) {
            var_map.insert(k.clone(), v.clone());
        }
    }

    replace_wix_variable_tokens(db, &var_map);
    bind_wix_ui_bitmaps_and_icons(linker, db, &var_map);
    bind_wix_ui_license(linker, db, &var_map);
}

/// Replaces `!(wix.Var)` tokens across all database tables.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose string columns are scanned for `!(wix.*)` tokens.
/// * `var_map` - Map from `WixVariable` identifier to replacement value.
fn replace_wix_variable_tokens(db: &mut LinkedDatabase, var_map: &HashMap<String, String>) {
    for records in db.tables.values_mut() {
        for rec in records.iter_mut() {
            for i in 0..rec.len() {
                if let Some(FieldValue::String(s)) = rec.get(i) {
                    if s.contains("!(wix.") {
                        let mut new_s = s.clone();
                        for (k, v) in var_map {
                            let pat = format!("!(wix.{k})");
                            if new_s.contains(&pat) {
                                new_s = new_s.replace(&pat, v);
                            }
                        }
                        rec.set(i, FieldValue::String(new_s));
                    }
                }
            }
        }
    }
}

/// Binds `WixUIBannerBmp`, `WixUIDialogBmp`, and standard `WixUI*Ico` variables into `Binary` streams.
///
/// # Arguments
///
/// * `linker` - Mutable [`Linker`] receiving embedded `Binary.*` stream bytes.
/// * `db` - Mutable [`LinkedDatabase`] receiving `Binary` table records.
/// * `var_map` - Map of resolved `WixVariable` identifiers to file paths.
fn bind_wix_ui_bitmaps_and_icons(
    linker: &mut Linker,
    db: &mut LinkedDatabase,
    var_map: &HashMap<String, String>,
) {
    for names in [
        ["WixUIBannerBmp", "WixUI_Bmp_Banner"],
        ["WixUIDialogBmp", "WixUI_Bmp_Dialog"],
    ] {
        let var_name = names[0];
        if let Some(bmp_path) = var_map.get(var_name) {
            if let Some(real_path) = resolve_source_path(linker, bmp_path) {
                if let Ok(data) = std::fs::read(&real_path) {
                    for name in names {
                        drop(db.add_or_merge_record(
                            "Binary",
                            Record::with_fields(vec![
                                FieldValue::String(name.to_string()),
                                FieldValue::Stream(
                                    crate::database::tables::types::StringPoolId::new(1),
                                ),
                            ]),
                        ));
                        linker
                            .embedded_cabinets
                            .insert(format!("Binary.{name}"), data.clone());
                        linker
                            .embedded_cabinets
                            .insert(name.to_string(), data.clone());
                    }
                }
            }
        }
    }

    for (idx, icon_var) in [
        "WixUIExclamationIco",
        "WixUIInfoIco",
        "WixUINewIco",
        "WixUIUpIco",
    ]
    .iter()
    .enumerate()
    {
        if let Some(ico_path) = var_map.get(*icon_var) {
            if let Some(real_path) = resolve_source_path(linker, ico_path) {
                if let Ok(data) = std::fs::read(&real_path) {
                    db.add_record(
                        "Binary",
                        Record::with_fields(vec![
                            FieldValue::String((*icon_var).to_string()),
                            FieldValue::Stream(crate::database::tables::types::StringPoolId::new(
                                u32::try_from(idx.saturating_add(3)).unwrap_or(u32::MAX),
                            )),
                        ]),
                    );
                    linker
                        .embedded_cabinets
                        .insert((*icon_var).to_string(), data);
                }
            }
        }
    }
}

/// Binds `WixUILicenseRtf` or `WixUILicenseTxt` into `ScrollableText` controls.
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] used to locate external `.rtf` or `.txt` license files.
/// * `db` - Mutable [`LinkedDatabase`] whose `ScrollableText` control `Text` columns are populated.
/// * `var_map` - Map of resolved `WixVariable` values.
fn bind_wix_ui_license(
    linker: &Linker,
    db: &mut LinkedDatabase,
    var_map: &HashMap<String, String>,
) {
    let (is_txt_var, lic_val) = var_map.get("WixUILicenseRtf").map_or_else(
        || (true, var_map.get("WixUILicenseTxt")),
        |v| (false, Some(v)),
    );

    if let Some(lic_val) = lic_val {
        let rtf_content = if lic_val.starts_with("{\x5crtf1") {
            lic_val.clone()
        } else if let Some(real_path) = resolve_source_path(linker, lic_val) {
            std::fs::read_to_string(&real_path).map_or_else(
                |_| lic_val.clone(),
                |content| {
                    if real_path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("rtf"))
                    {
                        content
                    } else {
                        crate::wix::compiler::convert_text_to_rtf(&content)
                    }
                },
            )
        } else if is_txt_var {
            crate::wix::compiler::convert_text_to_rtf(lic_val)
        } else {
            lic_val.clone()
        };

        if let Some(ctrl_records) = db.tables.get_mut("Control") {
            for r in ctrl_records.iter_mut() {
                if r.get(2) == Some(&FieldValue::String("ScrollableText".to_string())) {
                    let should_update = match r.get(9) {
                        None | Some(FieldValue::Null) => true,
                        Some(FieldValue::String(s)) => !s.trim().starts_with("{\x5crtf"),
                        _ => false,
                    };
                    if should_update {
                        r.set(9, FieldValue::String(rtf_content.clone()));
                    }
                }
            }
        }
    }
}

/// Resolves external `.rtf` or `.txt` source file paths referenced on `ScrollableText` controls.
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] providing base directory and bind-path lookup.
/// * `db` - Mutable [`LinkedDatabase`] whose `Control` rows are updated with RTF content.
///
/// # Returns
///
/// `Ok(())` when all referenced text source files have been bound.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] if an explicit or file-like `.rtf`/`.txt` source path is missing or unreadable.
pub(super) fn bind_text_sources(linker: &Linker, db: &mut LinkedDatabase) -> Result<()> {
    let mut updates: Vec<(usize, String)> = Vec::new();
    if let Some(ctrl_records) = db.tables.get("Control") {
        for (idx, r) in ctrl_records.iter().enumerate() {
            if r.get(2) == Some(&FieldValue::String("ScrollableText".to_string())) {
                if let Some(FieldValue::String(text)) = r.get(9) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() && !trimmed.starts_with("{\x5crtf") {
                        let file_ref = trimmed
                            .strip_prefix("!(bindpath.rtf:")
                            .and_then(|s| s.strip_suffix(')'))
                            .unwrap_or(trimmed);
                        let is_explicit_bind = trimmed.starts_with("!(bindpath.rtf:");
                        let looks_like_file_path = is_explicit_bind
                            || Path::new(file_ref).extension().is_some_and(|e| {
                                e.eq_ignore_ascii_case("rtf") || e.eq_ignore_ascii_case("txt")
                            });
                        if let Some(real_path) = resolve_source_path(linker, file_ref) {
                            let content = std::fs::read_to_string(&real_path).map_err(|e| {
                                MsiError::WixLinker {
                                    message: format!(
                                        "failed reading ScrollableText source file '{}': {e}",
                                        real_path.display()
                                    ),
                                }
                            })?;
                            let rtf = if real_path
                                .extension()
                                .is_some_and(|e| e.eq_ignore_ascii_case("rtf"))
                            {
                                content
                            } else {
                                crate::wix::compiler::convert_text_to_rtf(&content)
                            };
                            updates.push((idx, rtf));
                        } else if looks_like_file_path {
                            return Err(MsiError::WixLinker {
                                message: format!(
                                    "unresolved ScrollableText source file '{file_ref}' (not found in any -b bind path)"
                                ),
                            });
                        }
                    }
                }
            }
        }
    }
    if let Some(ctrl_records) = db.tables.get_mut("Control") {
        for (idx, rtf) in updates {
            crate::error::slice_get_mut(ctrl_records, idx)?.set(9, FieldValue::String(rtf));
        }
    }
    Ok(())
}

/// Binds physical `WixBinary` and `WixIcon` payloads from disk into embedded streams.
///
/// # Arguments
///
/// * `linker` - Mutable [`Linker`] receiving `Binary.*` and `Icon.*` embedded stream payloads.
/// * `db` - Mutable [`LinkedDatabase`] whose `WixBinary` and `WixIcon` staging tables are consumed.
///
/// # Returns
///
/// `Ok(())` when all resolved binary and icon files have been read.
///
/// # Errors
///
/// Returns [`MsiError::Io`] if a resolved binary or icon file cannot be read from disk.
pub(super) fn bind_binaries(linker: &mut Linker, db: &mut LinkedDatabase) -> Result<()> {
    let wix_binaries = db.tables.remove("WixBinary").unwrap_or_default();
    for r in &wix_binaries {
        if let (Some(FieldValue::String(bin_id)), Some(FieldValue::String(src))) =
            (r.get(0), r.get(1))
        {
            if let Some(path) = resolve_source_path(linker, src) {
                let bytes = std::fs::read(&path)?;
                drop(db.add_or_merge_record(
                    "Binary",
                    Record::with_fields(vec![
                        FieldValue::String(bin_id.clone()),
                        FieldValue::Stream(crate::database::tables::types::StringPoolId::new(1)),
                    ]),
                ));
                linker
                    .embedded_cabinets
                    .insert(format!("Binary.{bin_id}"), bytes.clone());
                linker.embedded_cabinets.insert(bin_id.clone(), bytes);
            }
        }
    }
    let wix_icons = db.tables.remove("WixIcon").unwrap_or_default();
    for r in &wix_icons {
        if let (Some(FieldValue::String(icon_id)), Some(FieldValue::String(src))) =
            (r.get(0), r.get(1))
        {
            if let Some(path) = resolve_source_path(linker, src) {
                let bytes = std::fs::read(&path)?;
                linker
                    .embedded_cabinets
                    .insert(format!("Icon.{icon_id}"), bytes.clone());
                linker.embedded_cabinets.insert(icon_id.clone(), bytes);
            }
        }
    }
    Ok(())
}

/// Validates `MsiEmbeddedChainer` table records to ensure referenced binary or file streams exist.
///
/// # Arguments
///
/// * `db` - [`LinkedDatabase`] containing `MsiEmbeddedChainer`, `Binary`, and `File` tables.
///
/// # Returns
///
/// `Ok(())` when all `MsiEmbeddedChainer` rows have valid conditions, types, and target references.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] if a chainer condition is syntactically invalid, `Type` is not `1` or `2`, or the target `Binary`/`File` row does not exist.
pub(super) fn validate_embedded_chainers(db: &LinkedDatabase) -> Result<()> {
    let chainers = db.get_records("MsiEmbeddedChainer");
    if chainers.is_empty() {
        return Ok(());
    }

    let existing_binaries: HashSet<String> = db
        .get_records("Binary")
        .iter()
        .filter_map(|r| match r.get(0) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();

    let existing_files: HashSet<String> = db
        .get_records("File")
        .iter()
        .filter_map(|r| match r.get(0) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();

    let eval_ctx = EvaluationContext::new();

    for rec in chainers {
        let Some(FieldValue::String(chainer_id)) = rec.get(0) else {
            continue;
        };

        if let Some(cond) = rec.get(1).and_then(|f| match f {
            FieldValue::String(s) if !s.trim().is_empty() => Some(s.as_str()),
            _ => None,
        }) {
            if let Err(e) = eval_ctx.evaluate_condition(cond.trim()) {
                return Err(MsiError::WixLinker {
                    message: format!(
                        "invalid Condition syntax '{cond}' in EmbeddedChainer '{chainer_id}': {e}"
                    ),
                });
            }
        }

        let Some(FieldValue::String(source)) = rec.get(3) else {
            continue;
        };
        let chainer_type = match rec.get(4) {
            Some(FieldValue::Long(v)) => *v,
            Some(FieldValue::Short(v)) => i32::from(*v),
            _ => 1,
        };

        if chainer_type == 1 {
            if !existing_binaries.contains(source) {
                return Err(MsiError::WixLinker {
                    message: format!(
                        "unresolved binary reference '{source}' for EmbeddedChainer '{chainer_id}'"
                    ),
                });
            }
        } else if chainer_type == 2 {
            if !existing_files.contains(source) {
                return Err(MsiError::WixLinker {
                    message: format!(
                        "unresolved file reference '{source}' for EmbeddedChainer '{chainer_id}'"
                    ),
                });
            }
        } else {
            return Err(MsiError::WixLinker {
                message: format!(
                    "invalid Type '{chainer_type}' for EmbeddedChainer '{chainer_id}': expected 1 (Binary) or 2 (File)"
                ),
            });
        }
    }

    Ok(())
}
