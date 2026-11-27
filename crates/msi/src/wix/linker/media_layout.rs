//! Media table layout, disk-ID file sorting, compression-level mapping, and source path resolution.

use super::Linker;
use crate::cab::folder::CompressionType;
use crate::database::memory::LinkedDatabase;
use crate::database::tables::record::{FieldValue, Record};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Parses a `WiX` compression level string into a [`CompressionType`].
///
/// Supports `none`, `mszip`, `high`, `lzx`, `lzx15`..=`lzx21`, and `quantum`.
///
/// # Arguments
///
/// * `lvl` - Raw `WiX` `Media` or `MediaTemplate` compression level attribute string.
///
/// # Returns
///
/// Resolved cabinet [`CompressionType`].
pub(super) fn parse_media_compression_level(lvl: &str) -> CompressionType {
    let lower = lvl.trim().to_ascii_lowercase();
    if lower == "none" {
        CompressionType::None
    } else if lower == "high" {
        CompressionType::Lzx { window_bits: 21 }
    } else if let Some(lzx_part) = lower.strip_prefix("lzx") {
        let clean = lzx_part.trim_start_matches([':', '-', '_']);
        let bits = clean.parse::<u8>().unwrap_or(21).clamp(15, 21);
        CompressionType::Lzx { window_bits: bits }
    } else if lower == "quantum" {
        CompressionType::Quantum
    } else {
        CompressionType::Mszip
    }
}

/// Resolves a source file path against configured base directories and named bind paths.
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] containing `base_directories` (`-b`) and `bind_paths` (`-bd`).
/// * `src_path` - Raw source path or `[BindId]/...` / `!(bindpath.BindId)/...` reference.
///
/// # Returns
///
/// `Some(PathBuf)` pointing to an existing file on disk; `None` if unresolved.
pub(super) fn resolve_source_path(linker: &Linker, src_path: &str) -> Option<PathBuf> {
    const BACKSLASH: char = 92 as char;

    let p = Path::new(src_path);
    if p.is_absolute() && p.exists() {
        return Some(p.to_path_buf());
    }

    for (id, bind_dir) in &linker.bind_paths {
        let prefix_bracket = format!("[{id}]");
        if src_path.starts_with(&prefix_bracket) {
            let rest = src_path[prefix_bracket.len()..].trim_start_matches(['/', BACKSLASH]);
            let cand = bind_dir.join(rest);
            if cand.exists() {
                return Some(cand);
            }
        }
        let prefix_wix = format!("!(bindpath.{id})");
        if src_path.starts_with(&prefix_wix) {
            let rest = src_path[prefix_wix.len()..].trim_start_matches(['/', BACKSLASH]);
            let cand = bind_dir.join(rest);
            if cand.exists() {
                return Some(cand);
            }
        }
    }

    for base_dir in &linker.base_directories {
        let cand = base_dir.join(p);
        if cand.exists() {
            return Some(cand);
        }
    }

    if p.exists() {
        return Some(p.to_path_buf());
    }

    None
}

/// Collects compression settings per `Media.DiskId`.
///
/// # Arguments
///
/// * `db` - [`LinkedDatabase`] containing optional `WixMediaCompression` rows.
///
/// # Returns
///
/// Map from `DiskId` (`i16`) to configured [`CompressionType`].
pub(super) fn collect_disk_compression(db: &LinkedDatabase) -> HashMap<i16, CompressionType> {
    let mut disk_compression = HashMap::new();
    for r in db.get_records("WixMediaCompression") {
        if let (Some(FieldValue::Short(did)), Some(FieldValue::String(lvl))) = (r.get(0), r.get(1))
        {
            disk_compression.insert(*did, parse_media_compression_level(lvl));
        }
    }
    disk_compression
}

/// Collects cabinet stream (`#cabN.cab`) or external filename (`cabN.cab`) per `Media.DiskId`.
///
/// # Arguments
///
/// * `db` - [`LinkedDatabase`] containing `Media` and optional `WixExternalMedia` rows.
///
/// # Returns
///
/// Map from `DiskId` (`i16`) to cabinet stream or external cabinet filename.
pub(super) fn collect_disk_to_cab_names(db: &LinkedDatabase) -> HashMap<i16, String> {
    let external_media_disks: HashSet<i16> = db
        .get_records("WixExternalMedia")
        .iter()
        .filter_map(|r| match r.get(0) {
            Some(FieldValue::Short(did)) => Some(*did),
            _ => None,
        })
        .collect();

    let mut disk_to_cab = HashMap::new();
    for r in db.get_records("Media") {
        if let Some(FieldValue::Short(did)) = r.get(0) {
            let is_ext = external_media_disks.contains(did);
            let cab_name = match r.get(3) {
                Some(FieldValue::String(c)) if !c.is_empty() => {
                    if is_ext {
                        c.trim_start_matches('#').to_string()
                    } else if c.starts_with('#') {
                        c.clone()
                    } else {
                        format!("#{c}")
                    }
                }
                _ => {
                    if is_ext {
                        format!("cab{did}.cab")
                    } else {
                        format!("#cab{did}.cab")
                    }
                }
            };
            disk_to_cab.insert(*did, cab_name);
        }
    }
    disk_to_cab
}

/// Sorts `File` table records in ascending order of their assigned `DiskId`.
///
/// # Arguments
///
/// * `file_records` - Mutable slice of `File` records to sort by `DiskId`.
/// * `file_sources` - Map from `File` identifier to `(source_path, disk_id)`.
pub(super) fn sort_file_records_by_disk(
    file_records: &mut [Record],
    file_sources: &HashMap<String, (String, i16)>,
) {
    file_records.sort_by(|a, b| {
        let fid_a = match a.get(0) {
            Some(FieldValue::String(s)) => s.as_str(),
            _ => "",
        };
        let fid_b = match b.get(0) {
            Some(FieldValue::String(s)) => s.as_str(),
            _ => "",
        };
        let disk_a = file_sources.get(fid_a).map_or(1, |(_, d)| *d);
        let disk_b = file_sources.get(fid_b).map_or(1, |(_, d)| *d);
        disk_a.cmp(&disk_b)
    });
}

/// Updates `Media.LastSequence` across all `Media` table entries.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `Media` table rows are updated in ascending `DiskId` order.
/// * `max_seq_per_disk` - Map from `DiskId` (`i16`) to highest sequence number assigned on that disk.
pub(super) fn update_media_last_sequences(
    db: &mut LinkedDatabase,
    max_seq_per_disk: &HashMap<i16, i32>,
) {
    if let Some(media_records) = db.tables.get_mut("Media") {
        media_records.sort_by(|a, b| {
            let did_a = match a.get(0) {
                Some(FieldValue::Short(d)) => *d,
                _ => 0,
            };
            let did_b = match b.get(0) {
                Some(FieldValue::Short(d)) => *d,
                _ => 0,
            };
            did_a.cmp(&did_b)
        });

        let mut cumulative_last_seq = 0;
        for mr in media_records.iter_mut() {
            if let Some(FieldValue::Short(did)) = mr.get(0) {
                if let Some(&max_seq) = max_seq_per_disk.get(did) {
                    cumulative_last_seq = cumulative_last_seq.max(max_seq);
                }
                mr.set(1, FieldValue::Long(cumulative_last_seq));
            }
        }
    }
}

/// Sequences file numbers and aligns `Media.LastSequence` across partitioned disks.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `File` sequence column and `Media` table are normalized.
pub(super) fn layout_media_and_files(db: &mut LinkedDatabase) {
    let file_disk_mapping = db.tables.remove("_FileDiskId").unwrap_or_default();
    let mut file_to_disk: HashMap<String, i16> = HashMap::new();
    for r in &file_disk_mapping {
        if let (Some(FieldValue::String(fid)), Some(FieldValue::Short(d))) = (r.get(0), r.get(1)) {
            file_to_disk.insert(fid.clone(), *d);
        }
    }

    let file_records = db.get_records("File").to_vec();
    let file_count = file_records.len();
    if file_count == 0 {
        return;
    }

    let mut sorted_files = file_records;
    sorted_files.sort_by_key(|r| {
        let fid = match r.get(0) {
            Some(FieldValue::String(s)) => s.as_str(),
            _ => "",
        };
        file_to_disk.get(fid).copied().unwrap_or(1)
    });

    let mut resequenced_files: Vec<Record> = Vec::with_capacity(file_count);
    let mut disk_max_seq: HashMap<i16, i32> = HashMap::new();

    for (i, r) in sorted_files.iter().enumerate() {
        let mut fields = r.fields().to_vec();
        let seq = i16::try_from(i.saturating_add(1)).unwrap_or(i16::MAX);
        if fields.len() >= 8 {
            crate::error::slice_set(fields.as_mut(), 7, FieldValue::Short(seq));
        }
        let fid = match fields.first() {
            Some(FieldValue::String(s)) => s.as_str(),
            _ => "",
        };
        let disk_id = file_to_disk.get(fid).copied().unwrap_or(1);
        disk_max_seq.insert(disk_id, i32::from(seq));
        resequenced_files.push(Record::with_fields(fields));
    }
    db.tables.insert("File".to_string(), resequenced_files);

    let is_multi_cab = !file_disk_mapping.is_empty();
    let file_count_i32 = i32::try_from(file_count).unwrap_or(i32::MAX);

    let media_records = db.get_records("Media");
    if media_records.is_empty() {
        let default_media = Record::with_fields(vec![
            FieldValue::Short(1),
            FieldValue::Long(file_count_i32),
            FieldValue::Null,
            FieldValue::String("#cab1.cab".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ]);
        db.add_record("Media", default_media);
    } else if !is_multi_cab {
        let mut updated_media = media_records.to_vec();
        let last_idx = updated_media.len().saturating_sub(1);
        let mut fields = updated_media
            .get(last_idx)
            .cloned()
            .unwrap_or_default()
            .fields()
            .to_vec();
        if let Some(FieldValue::Long(last_seq)) = fields.get(1) {
            if *last_seq < file_count_i32 {
                crate::error::slice_set(fields.as_mut(), 1, FieldValue::Long(file_count_i32));
                crate::error::slice_set(
                    updated_media.as_mut(),
                    last_idx,
                    Record::with_fields(fields),
                );
                db.tables.insert("Media".to_string(), updated_media);
            }
        }
    } else {
        let mut updated_media = media_records.to_vec();
        updated_media.sort_by_key(|r| match r.get(0) {
            Some(FieldValue::Short(d)) => *d,
            _ => 1,
        });
        let mut running_last_seq = 0;
        for r in &mut updated_media {
            let mut fields = r.fields().to_vec();
            if let Some(FieldValue::Short(did)) = fields.first() {
                if let Some(&max_seq) = disk_max_seq.get(did) {
                    running_last_seq = running_last_seq.max(max_seq);
                }
                let existing_last = match fields.get(1) {
                    Some(FieldValue::Long(l)) => *l,
                    _ => 0,
                };
                running_last_seq = running_last_seq.max(existing_last);
                if running_last_seq > 0 {
                    crate::error::slice_set(fields.as_mut(), 1, FieldValue::Long(running_last_seq));
                }
                *r = Record::with_fields(fields);
            }
        }
        db.tables.insert("Media".to_string(), updated_media);
    }
}
