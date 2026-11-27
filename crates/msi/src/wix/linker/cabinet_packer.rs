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

    let disk_compression = collect_disk_compression(db);
    let disk_to_cab = collect_disk_to_cab_names(db);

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
        &disk_compression,
        &disk_to_cab,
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

/// Binds each `File` record to its disk payload, populates `FileHash` and `Font` tables, and adds payloads to [`CabinetWriter`].
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] providing base directory and bind-path resolution.
/// * `db` - Mutable [`LinkedDatabase`] containing `File` rows and receiving `FileHash`, `Font`, and `_BoundFilePeArch`.
/// * `file_sources` - Map from `File` identifier to `(source_path, disk_id)`.
/// * `disk_compression` - Per-disk [`CompressionType`] configuration.
/// * `disk_to_cab` - Per-disk cabinet stream or external filename mapping.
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
    disk_compression: &HashMap<i16, CompressionType>,
    disk_to_cab: &HashMap<i16, String>,
    cab_writers: &mut HashMap<String, CabinetWriter>,
) -> Result<()> {
    let mut file_hash_records: Vec<Record> = Vec::new();
    let mut font_records: Vec<Record> = Vec::new();
    let mut bound_pe_arch_records: Vec<Record> = Vec::new();
    let mut comp_proc_arch_updates: HashMap<String, String> = HashMap::new();

    if let Some(file_records) = db.tables.get_mut("File") {
        sort_file_records_by_disk(file_records, file_sources);
        let mut max_seq_per_disk: HashMap<i16, i32> = HashMap::new();

        for (idx, r) in file_records.iter_mut().enumerate() {
            let Some(FieldValue::String(file_id)) = r.get(0).cloned() else {
                continue;
            };
            let Some(FieldValue::String(comp_id)) = r.get(1).cloned() else {
                continue;
            };
            let Some((src_path_str, disk_id)) =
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
            let writer = cab_writers
                .entry(cab_name)
                .or_insert_with(|| CabinetWriter::new(comp_type));
            writer.add_file(&file_id, &data)?;
        }

        update_media_last_sequences(db, &max_seq_per_disk);
    }

    if !bound_pe_arch_records.is_empty() {
        db.tables
            .entry("_BoundFilePeArch".to_string())
            .or_default()
            .extend(bound_pe_arch_records);
    }
    if !comp_proc_arch_updates.is_empty() && !db.get_records("MsiAssembly").is_empty() {
        apply_msi_assembly_pe_metadata(db, &comp_proc_arch_updates);
    }
    if !file_hash_records.is_empty() {
        db.tables
            .entry("FileHash".to_string())
            .or_default()
            .extend(file_hash_records);
    }
    if !font_records.is_empty() {
        db.tables
            .entry("Font".to_string())
            .or_default()
            .extend(font_records);
    }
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
