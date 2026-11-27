//! Core types and shared UTF-8 source-list cache helpers.

use std::ffi::c_char;

/// Represents a source list path string (wide).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceListPathW(pub *const u16);

/// Represents a source list path string (narrow).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceListPathA(pub *const c_char);

/// Represents a media disk ID integer.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaDiskId(pub u32);

/// Represents a resolution mode flags integer.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolutionMode(pub u32);

/// Shared implementation for `MsiSourceListAddSourceA/W`.
pub(super) fn source_list_add_source_inner(
    product_code: Option<String>,
    source_path: Option<String>,
) -> u32 {
    let (Some(product_code), Some(source_path)) = (product_code, source_path) else {
        return 87; // ERROR_INVALID_PARAMETER
    };
    let mut cache = msi::execution::source_resiliency::source_list_cache()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let list = cache.entry(product_code).or_default();
    let path = if source_path.starts_with("http://") || source_path.starts_with("https://") {
        msi::execution::source_resiliency::SourcePath::Url(
            msi::execution::source_resiliency::UrlSource { url: source_path },
        )
    } else if source_path.starts_with(r"\\") {
        msi::execution::source_resiliency::SourcePath::Network(
            msi::execution::source_resiliency::NetworkSource {
                unc_path: source_path,
            },
        )
    } else {
        msi::execution::source_resiliency::SourcePath::Media(
            msi::execution::source_resiliency::MediaSource {
                base_path: std::path::PathBuf::from(source_path),
                disk_id: None,
                volume_label: None,
                disk_prompt: None,
            },
        )
    };
    list.sources.push(path);
    0 // ERROR_SUCCESS
}

/// Shared implementation for `MsiSourceListClearAllA/W`.
pub(super) fn source_list_clear_all_inner(product_code: Option<String>) -> u32 {
    let Some(product_code) = product_code else {
        return 87;
    };
    let mut cache = msi::execution::source_resiliency::source_list_cache()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.remove(&product_code);
    0
}

/// Shared implementation for `MsiSourceListAddMediaDiskA/W`.
pub(super) fn source_list_add_media_disk_inner(
    product_code: Option<String>,
    dw_disk_id: MediaDiskId,
    volume_label: Option<String>,
    disk_prompt: Option<String>,
) -> u32 {
    let (Some(product_code), Some(volume_label)) = (product_code, volume_label) else {
        return 87;
    };
    let mut cache = msi::execution::source_resiliency::source_list_cache()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let list = cache.entry(product_code).or_default();
    list.sources
        .push(msi::execution::source_resiliency::SourcePath::Media(
            msi::execution::source_resiliency::MediaSource {
                base_path: std::path::PathBuf::new(),
                disk_id: Some(dw_disk_id.0),
                volume_label: Some(volume_label),
                disk_prompt,
            },
        ));
    0
}

/// Shared implementation retrieving a source list property value for `MsiSourceListGetInfoA/W`.
pub(super) fn source_list_get_info_value(
    product_code: Option<String>,
    property: Option<String>,
) -> Result<String, u32> {
    let (Some(product_code), Some(property)) = (product_code, property) else {
        return Err(87);
    };
    let cache = msi::execution::source_resiliency::source_list_cache()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(list) = cache.get(&product_code) else {
        return Err(1610);
    };
    let value = match property.as_str() {
        "LastUsedSource" => list
            .last_used
            .as_ref()
            .map_or_else(String::new, |last_used| match last_used {
                msi::execution::source_resiliency::SourcePath::Media(m) => {
                    m.base_path.to_string_lossy().into_owned()
                }
                msi::execution::source_resiliency::SourcePath::Network(n) => n.unc_path.clone(),
                msi::execution::source_resiliency::SourcePath::Url(u) => u.url.clone(),
            }),
        "LastUsedType" => list
            .last_used
            .as_ref()
            .map_or_else(String::new, |last_used| match last_used {
                msi::execution::source_resiliency::SourcePath::Media(_) => "m".to_string(),
                msi::execution::source_resiliency::SourcePath::Network(_) => "n".to_string(),
                msi::execution::source_resiliency::SourcePath::Url(_) => "u".to_string(),
            }),
        _ => String::new(),
    };
    Ok(value)
}

/// Shared UTF-8 implementation for `MsiSourceListSetInfoA/W`.
pub(super) fn source_list_set_info_inner(
    product_code: Option<String>,
    property: Option<String>,
    value: Option<String>,
) -> u32 {
    let (Some(product_code), Some(property), Some(value)) = (product_code, property, value) else {
        return 87;
    };
    let mut cache = msi::execution::source_resiliency::source_list_cache()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let list = cache.entry(product_code).or_default();
    if property == "LastUsedSource" {
        let path = if value.starts_with("http://") || value.starts_with("https://") {
            msi::execution::source_resiliency::SourcePath::Url(
                msi::execution::source_resiliency::UrlSource { url: value },
            )
        } else if value.starts_with(r"\\") {
            msi::execution::source_resiliency::SourcePath::Network(
                msi::execution::source_resiliency::NetworkSource { unc_path: value },
            )
        } else {
            msi::execution::source_resiliency::SourcePath::Media(
                msi::execution::source_resiliency::MediaSource {
                    base_path: std::path::PathBuf::from(value),
                    disk_id: None,
                    volume_label: None,
                    disk_prompt: None,
                },
            )
        };
        list.last_used = Some(path);
    }
    0
}

/// Shared lookup for `MsiSourceListEnumMediaDisksA/W`, returning `(disk_id, volume_label, disk_prompt)`.
pub(super) fn source_list_enum_media_disk_at(
    product_code: Option<String>,
    index: u32,
) -> Result<(u32, String, String), u32> {
    let Some(product_code) = product_code else {
        return Err(87);
    };
    let cache = msi::execution::source_resiliency::source_list_cache()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(list) = cache.get(&product_code) else {
        return Err(259);
    };
    let media_sources: Vec<_> = list
        .sources
        .iter()
        .filter_map(|s| match s {
            msi::execution::source_resiliency::SourcePath::Media(m) => Some(m),
            _ => None,
        })
        .collect();
    let Some(media) = media_sources.get(index as usize) else {
        return Err(259);
    };
    Ok((
        media.disk_id.unwrap_or(0),
        media.volume_label.clone().unwrap_or_default(),
        media.disk_prompt.clone().unwrap_or_default(),
    ))
}
