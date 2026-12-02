//! Physical file payload binding, PE/font metadata harvesting, and embedded/external CAB compression.

use super::binary_inspect::{
    inspect_font_title, inspect_pe_metadata, inspect_pe_version, PeMachineType, PeMetadata,
};
use super::media_layout::{
    collect_disk_compression, collect_disk_to_cab_names, resolve_source_path,
    sort_file_records_by_disk, update_media_last_sequences,
};
use super::Linker;
use crate::cab::folder::CompressionType;
use crate::cab::writer::CabinetWriter;
use crate::database::md5::compute_md5;
use crate::database::memory::LinkedDatabase;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use std::collections::HashMap;

/// Binds physical file payloads from disk into `File` records and compresses them into cabinets.
///
/// # Arguments
///
/// * `linker` - Mutable [`Linker`] receiving generated embedded and external cabinet byte streams.
/// * `db` - Mutable [`LinkedDatabase`] whose `WixFile`, `File`, `FileHash`, and `Font` tables are bound.
///
/// # Returns
///
/// `Ok(())` when all physical payloads have been inspected and packed into cabinets.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] when a configured source file is missing, or [`MsiError::Io`] on read failure.
pub(super) fn bind_files_and_pack_cabinets(
    linker: &mut Linker,
    db: &mut LinkedDatabase,
) -> Result<()> {
    let wix_files = db.tables.remove("WixFile").unwrap_or_default();

    let mut file_sources: HashMap<String, (String, i16)> = HashMap::new();
    for r in &wix_files {
        if let (Some(FieldValue::String(fid)), Some(FieldValue::String(src))) = (r.get(0), r.get(1))
        {
            let disk_id = match r.get(2) {
                Some(FieldValue::Short(d)) => *d,
                _ => 1,
            };
            file_sources.insert(fid.clone(), (src.clone(), disk_id));
        }
    }

    let mut disk_compression = collect_disk_compression(db);
    let mut disk_to_cab = collect_disk_to_cab_names(db);

    let file_disk_records: Vec<Record> = file_sources
        .iter()
        .map(|(fid, (_src, did))| {
            Record::with_fields(vec![
                FieldValue::String(fid.clone()),
                FieldValue::Short(*did),
            ])
        })
        .collect();
    db.tables
        .insert("_FileDiskId".to_string(), file_disk_records);

    let mut cab_writers: HashMap<String, CabinetWriter> = HashMap::new();
    for (disk_id, cab_name) in &disk_to_cab {
        let comp_type = disk_compression
            .get(disk_id)
            .copied()
            .unwrap_or(CompressionType::Mszip);
        if !cab_writers.contains_key(cab_name) {
            cab_writers.insert(cab_name.clone(), CabinetWriter::new(comp_type));
        }
    }

    bind_file_records_into_cabinets(
        linker,
        db,
        &file_sources,
        &mut disk_compression,
        &mut disk_to_cab,
        &mut cab_writers,
    )?;

    for (cab_name, writer) in cab_writers {
        let cab_bytes = writer.build().unwrap_or_default();
        if cab_name.starts_with('#') {
            linker.embedded_cabinets.insert(cab_name, cab_bytes);
        } else {
            linker.external_cabinets.insert(cab_name, cab_bytes);
        }
    }

    Ok(())
}

/// Assigns `disk_id` under `MediaTemplate` `MaximumUncompressedMediaSize` splitting, emitting new `Media` rows when needed.
///
/// # Arguments
///
/// * `split_cfg` - `(max_bytes, cab_template, embed_cab)` configuration tuple.
/// * `file_id` - Identifier of the current file.
/// * `payload_len` - Uncompressed byte size of the current file.
/// * `split_state` - Mutable `(current_disk_id, current_disk_bytes)` state.
/// * `disk_compression` - Mutable per-disk compression map.
/// * `disk_to_cab` - Mutable per-disk cabinet name map.
/// * `extra_media_records` - Buffer receiving newly allocated `Media` table rows.
/// * `updated_file_disks` - Map recording files reassigned beyond disk 1.
///
/// # Returns
///
/// Assigned `DiskId` (`i16`) for the current file.
#[allow(
    clippy::too_many_arguments,
    reason = "Internal cabinet-packing helper threads per-disk state maps without heap-cloning"
)]
fn resolve_media_split_disk(
    split_cfg: &(usize, String, bool),
    file_id: &str,
    payload_len: usize,
    split_state: &mut (i16, usize),
    disk_compression: &mut HashMap<i16, CompressionType>,
    disk_to_cab: &mut HashMap<i16, String>,
    extra_media_records: &mut Vec<Record>,
    updated_file_disks: &mut HashMap<String, i16>,
) -> i16 {
    let &(max_bytes, ref tmpl, embed_split) = split_cfg;
    if split_state.1 > 0 && split_state.1.saturating_add(payload_len) > max_bytes {
        split_state.0 = split_state.0.saturating_add(1);
        split_state.1 = 0;
        let raw_cab = tmpl.replace("{0}", &split_state.0.to_string());
        let cab_entry = if embed_split {
            if raw_cab.starts_with('#') {
                raw_cab
            } else {
                format!("#{raw_cab}")
            }
        } else {
            raw_cab.trim_start_matches('#').to_string()
        };
        disk_to_cab.insert(split_state.0, cab_entry.clone());
        if let Some(&c) = disk_compression.get(&1) {
            disk_compression.insert(split_state.0, c);
        }
        extra_media_records.push(Record::with_fields(vec![
            FieldValue::Short(split_state.0),
            FieldValue::Short(1),
            FieldValue::Null,
            FieldValue::String(cab_entry),
            FieldValue::Null,
            FieldValue::Null,
        ]));
    }
    split_state.1 = split_state.1.saturating_add(payload_len);
    if split_state.0 != 1 {
        updated_file_disks.insert(file_id.to_string(), split_state.0);
    }
    split_state.0
}
/// Extracts optional `(max_bytes, cab_template, embed_cab)` configuration from `_WixMediaTemplateSplit`.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] from which `_WixMediaTemplateSplit` is removed.
///
/// # Returns
///
/// Optional split configuration tuple.
fn pop_media_split_cfg(db: &mut LinkedDatabase) -> Option<(usize, String, bool)> {
    let mut rows = db.tables.remove("_WixMediaTemplateSplit")?;
    let r = rows.pop()?;
    let max_mb = r.get_i32(0)?;
    let tmpl = r.get_str(1)?.to_string();
    let emb = r.get_i16(2)?;
    Some((
        usize::try_from(max_mb)
            .unwrap_or(200)
            .saturating_mul(1024 * 1024),
        tmpl,
        emb != 0,
    ))
}

/// Applies split `_FileDiskId` overrides, extra `Media` rows, and `LastSequence` updates to `db`.
fn apply_split_media_updates(
    db: &mut LinkedDatabase,
    updated_file_disks: &HashMap<String, i16>,
    extra_media_records: Vec<Record>,
    max_seq_per_disk: &HashMap<i16, i32>,
) {
    if !updated_file_disks.is_empty() {
        for fd_row in db
            .tables
            .entry("_FileDiskId".to_string())
            .or_default()
            .iter_mut()
        {
            if let Some(did) = fd_row
                .get_str(0)
                .and_then(|fid| updated_file_disks.get(fid).copied())
            {
                fd_row.set(1, FieldValue::Short(did));
            }
        }
    }
    if !extra_media_records.is_empty() {
        db.tables
            .entry("Media".to_string())
            .or_default()
            .extend(extra_media_records);
    }
    update_media_last_sequences(db, max_seq_per_disk);
}

/// Flushes accumulated PE, hash, and font rows into `db`.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`].
/// * `bound_pe_arch_records` - `_BoundFilePeArch` staging rows.
/// * `comp_proc_arch_updates` - Component processor architecture map.
/// * `file_hash_records` - `MsiFileHash` rows for unversioned files.
/// * `font_records` - `Font` registration rows.
fn flush_bound_file_metadata(
    db: &mut LinkedDatabase,
    bound_pe_arch_records: Vec<Record>,
    comp_proc_arch_updates: &HashMap<String, String>,
    file_hash_records: Vec<Record>,
    font_records: Vec<Record>,
) {
    if !bound_pe_arch_records.is_empty() {
        db.tables
            .entry("_BoundFilePeArch".to_string())
            .or_default()
            .extend(bound_pe_arch_records);
    }
    if !comp_proc_arch_updates.is_empty() && !db.get_records("MsiAssembly").is_empty() {
        apply_msi_assembly_pe_metadata(db, comp_proc_arch_updates);
    }
    if !file_hash_records.is_empty() {
        db.tables
            .entry("MsiFileHash".to_string())
            .or_default()
            .extend(file_hash_records);
    }
    if !font_records.is_empty() {
        db.tables
            .entry("Font".to_string())
            .or_default()
            .extend(font_records);
    }
}

/// Binds each `File` record to its disk payload, populates `MsiFileHash` and `Font` tables, and adds payloads to [`CabinetWriter`].
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] providing base directory and bind-path resolution.
/// * `db` - Mutable [`LinkedDatabase`] containing `File` rows and receiving `MsiFileHash`, `Font`, and `_BoundFilePeArch`.
/// * `file_sources` - Map from `File` identifier to `(source_path, disk_id)`.
/// * `disk_compression` - Mutable per-disk [`CompressionType`] configuration.
/// * `disk_to_cab` - Mutable per-disk cabinet stream or external filename mapping.
/// * `cab_writers` - Mutable map of cabinet names to active [`CabinetWriter`] builders.
///
/// # Returns
///
/// `Ok(())` when all file payloads have been bound.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] when a payload cannot be resolved, or [`MsiError::Io`] on filesystem read failure.
fn bind_file_records_into_cabinets(
    linker: &Linker,
    db: &mut LinkedDatabase,
    file_sources: &HashMap<String, (String, i16)>,
    disk_compression: &mut HashMap<i16, CompressionType>,
    disk_to_cab: &mut HashMap<i16, String>,
    cab_writers: &mut HashMap<String, CabinetWriter>,
) -> Result<()> {
    let mut file_hash_records: Vec<Record> = Vec::new();
    let mut font_records: Vec<Record> = Vec::new();
    let mut bound_pe_arch_records: Vec<Record> = Vec::new();
    let mut comp_proc_arch_updates: HashMap<String, String> = HashMap::new();
    let mut extra_media_records: Vec<Record> = Vec::new();
    let media_split_cfg = pop_media_split_cfg(db);

    if let Some(file_records) = db.tables.get_mut("File") {
        sort_file_records_by_disk(file_records, file_sources);
        let mut max_seq_per_disk: HashMap<i16, i32> = HashMap::new();
        let mut updated_file_disks: HashMap<String, i16> = HashMap::new();
        let mut split_state = (1_i16, 0_usize);

        for (idx, r) in file_records.iter_mut().enumerate() {
            let (Some(FieldValue::String(file_id)), Some(FieldValue::String(comp_id))) =
                (r.get(0).cloned(), r.get(1).cloned())
            else {
                continue;
            };
            let Some((src_path_str, mut disk_id)) =
                file_sources.get(&file_id).map(|(s, d)| (s.clone(), *d))
            else {
                continue;
            };

            let Some(resolved_path) = resolve_source_path(linker, &src_path_str) else {
                if !linker.base_directories.is_empty() || !linker.bind_paths.is_empty() {
                    return Err(MsiError::WixLinker {
                        message: format!(
                            "Source file '{src_path_str}' for File '{file_id}' not found in any base directory"
                        ),
                    });
                }
                continue;
            };

            let data = std::fs::read(&resolved_path)?;
            if let (1, Some(split_cfg)) = (disk_id, media_split_cfg.as_ref()) {
                disk_id = resolve_media_split_disk(
                    split_cfg,
                    &file_id,
                    data.len(),
                    &mut split_state,
                    disk_compression,
                    disk_to_cab,
                    &mut extra_media_records,
                    &mut updated_file_disks,
                );
            }

            r.set(
                3,
                FieldValue::Long(i32::try_from(data.len()).unwrap_or(i32::MAX)),
            );

            if let Some(pe_meta) = inspect_pe_metadata(&data) {
                record_inspected_pe_metadata(
                    &file_id,
                    &comp_id,
                    &pe_meta,
                    &mut bound_pe_arch_records,
                    &mut comp_proc_arch_updates,
                );
            }

            update_file_version_or_hash(r, &file_id, &data, &mut file_hash_records);
            if let Some(font_title) = inspect_font_title(&data) {
                font_records.push(Record::with_fields(vec![
                    FieldValue::String(file_id.clone()),
                    FieldValue::String(font_title),
                ]));
            }

            let seq = i32::try_from(idx.saturating_add(1)).unwrap_or(i32::MAX);
            r.set(7, FieldValue::Short(i16::try_from(seq).unwrap_or(i16::MAX)));
            max_seq_per_disk.insert(disk_id, seq);

            let cab_name = if linker.cab_per_component {
                format!("#comp_{comp_id}.cab")
            } else {
                disk_to_cab
                    .get(&disk_id)
                    .cloned()
                    .unwrap_or_else(|| format!("#cab{disk_id}.cab"))
            };
            let comp_type = disk_compression
                .get(&disk_id)
                .copied()
                .unwrap_or(CompressionType::Mszip);
            cab_writers
                .entry(cab_name)
                .or_insert_with(|| CabinetWriter::new(comp_type))
                .add_file(&file_id, &data)?;
        }

        apply_split_media_updates(
            db,
            &updated_file_disks,
            extra_media_records,
            &max_seq_per_disk,
        );
    }
    flush_bound_file_metadata(
        db,
        bound_pe_arch_records,
        &comp_proc_arch_updates,
        file_hash_records,
        font_records,
    );
    Ok(())
}

/// Records inspected [`PeMetadata`] into `_BoundFilePeArch` and component `processorArchitecture` updates.
///
/// # Arguments
///
/// * `file_id` - `File` table primary key identifier.
/// * `comp_id` - Owning `Component` identifier.
/// * `pe_meta` - Inspected [`PeMetadata`] from the binary image.
/// * `bound_pe_arch_records` - Output accumulator for `_BoundFilePeArch` rows.
/// * `comp_proc_arch_updates` - Output map from `Component` identifier to `processorArchitecture` string.
fn record_inspected_pe_metadata(
    file_id: &str,
    comp_id: &str,
    pe_meta: &PeMetadata,
    bound_pe_arch_records: &mut Vec<Record>,
    comp_proc_arch_updates: &mut HashMap<String, String>,
) {
    if let Some(arch) = pe_meta.architecture {
        bound_pe_arch_records.push(Record::with_fields(vec![
            FieldValue::String(file_id.to_string()),
            FieldValue::String(comp_id.to_string()),
            FieldValue::String(arch.as_wix_str().to_string()),
            FieldValue::Short(i16::from(pe_meta.is_clr_assembly)),
        ]));
    }
    let proc_arch = if pe_meta.is_clr_assembly && pe_meta.machine == PeMachineType::I386 {
        "msil".to_string()
    } else {
        pe_meta.machine.processor_architecture_str().to_string()
    };
    comp_proc_arch_updates.insert(comp_id.to_string(), proc_arch);
}

/// Applies inspected PE `processorArchitecture` metadata to `MsiAssemblyName` rows.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] containing `MsiAssemblyName` rows.
/// * `comp_proc_arch_updates` - Map from `Component` identifier to resolved `processorArchitecture` value.
fn apply_msi_assembly_pe_metadata(
    db: &mut LinkedDatabase,
    comp_proc_arch_updates: &HashMap<String, String>,
) {
    for row in db.tables.entry("MsiAssemblyName".to_string()).or_default() {
        let comp_id = row.get(0).map_or_else(String::new, ToString::to_string);
        let attr_name = row.get(1).map_or_else(String::new, ToString::to_string);
        if let Some(proc_arch) = comp_proc_arch_updates
            .get(&comp_id)
            .filter(|_| attr_name == "processorArchitecture")
        {
            row.set(2, FieldValue::String(proc_arch.clone()));
        }
    }
}

/// Populates PE version/language on `r` or appends an MD5 `FileHash` record.
///
/// # Arguments
///
/// * `r` - Mutable `File` table record being bound.
/// * `file_id` - `File` primary key identifier.
/// * `data` - Raw file payload bytes.
/// * `file_hash_records` - Output accumulator for MD5 `FileHash` rows on unversioned files.
fn update_file_version_or_hash(
    r: &mut Record,
    file_id: &str,
    data: &[u8],
    file_hash_records: &mut Vec<Record>,
) {
    let is_unversioned = match r.get(4) {
        Some(FieldValue::String(s)) => s.is_empty(),
        _ => true,
    };
    if is_unversioned {
        if let Some((pe_ver, pe_lang)) = inspect_pe_version(data) {
            r.set(4, FieldValue::String(pe_ver));
            r.set(5, FieldValue::String(pe_lang));
        } else {
            let digest = compute_md5(data);
            let h1 = i32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]);
            let h2 = i32::from_le_bytes([digest[4], digest[5], digest[6], digest[7]]);
            let h3 = i32::from_le_bytes([digest[8], digest[9], digest[10], digest[11]]);
            let h4 = i32::from_le_bytes([digest[12], digest[13], digest[14], digest[15]]);
            file_hash_records.push(Record::with_fields(vec![
                FieldValue::String(file_id.to_string()),
                FieldValue::Short(0),
                FieldValue::Long(h1),
                FieldValue::Long(h2),
                FieldValue::Long(h3),
                FieldValue::Long(h4),
            ]));
        }
    }
}
