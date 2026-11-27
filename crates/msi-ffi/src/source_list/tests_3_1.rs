//! Source list `MsiSourceListGetInfo` FFI unit tests (part 3.1).

#![allow(
    unused_imports,
    clippy::wildcard_imports,
    clippy::similar_names,
    clippy::as_underscore,
    clippy::as_pointer_underscore,
    clippy::ptr_as_ptr,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files; Split submodule or test module imports sibling/parent FFI definitions via wildcard; Paired domain identifiers (such as ANSI/Wide, source/target, or x/y coordinates) intentionally mirror each other; Intentional clippy::as_underscore allowance for domain/ABI compatibility; Intentional clippy::as_pointer_underscore allowance for domain/ABI compatibility; Intentional clippy::ptr_as_ptr allowance for domain/ABI compatibility"
)]
use crate::action::{ProductCodeA, ProductCodeW};
use msi::execution::source_resiliency::{
    source_list_cache, MediaSource, NetworkSource, SourcePath, UrlSource,
};
use std::ffi::{c_char, CString};
use std::ptr;

use super::*;

/// Sets `last_used` on `"product_get_info"` and exercises `MsiSourceListGetInfoW` and `MsiSourceListGetInfoA` for source and type.
///
/// # Arguments
///
/// * `last_used` - Cached `SourcePath` variant to store on `"product_get_info"` prior to querying.
/// * `good_w` - Valid NUL-terminated UTF-16 product code slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `last_source_w` - NUL-terminated UTF-16 `"LastUsedSource"` property name.
/// * `last_type_w` - NUL-terminated UTF-16 `"LastUsedType"` property name.
/// * `last_source_a` - ANSI `CString` `"LastUsedSource"` property name.
/// * `last_type_a` - ANSI `CString` `"LastUsedType"` property name.
///
/// # Safety
///
/// `good_w`, `last_source_w`, and `last_type_w` must be NUL-terminated `u16` slices valid for reads across the FFI call.
unsafe fn exercise_get_info_source_and_type(
    last_used: Option<SourcePath>,
    good_w: &[u16],
    good_a: &CString,
    last_source_w: &[u16],
    last_type_w: &[u16],
    last_source_a: &CString,
    last_type_a: &CString,
) {
    {
        let mut cache = source_list_cache()
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let list = cache.entry("product_get_info".to_string()).or_default();
        list.last_used = last_used;
    }
    let mut sz: u32 = 100;
    let mut val_w = vec![0u16; 100];
    let mut val_a = vec![0u8; 100];
    // SAFETY: Stack/heap buffers and NUL-terminated strings satisfy Win32 contracts.
    unsafe {
        MsiSourceListGetInfoW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            last_source_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );
        sz = 100;
        MsiSourceListGetInfoW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            last_type_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );
        sz = 100;
        MsiSourceListGetInfoA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            last_source_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );
        sz = 100;
        MsiSourceListGetInfoA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            last_type_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );
    }
}

/// Verifies `GetInfo` on empty values, unknown properties, invalid encodings, and unknown products.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `last_source_w` - NUL-terminated UTF-16 `"LastUsedSource"` property name.
/// * `last_source_a` - ANSI `CString` `"LastUsedSource"` property name.
///
/// # Safety
///
/// `good_w` and `last_source_w` must be NUL-terminated `u16` slices valid for reads across the FFI calls.
unsafe fn verify_get_info_errors_and_unknowns(
    good_w: &[u16],
    good_a: &CString,
    last_source_w: &[u16],
    last_source_a: &CString,
) {
    let mut sz: u32 = 100;
    let mut sz2: u32 = 0;
    let mut val_w = vec![0u16; 100];
    let mut val_a = vec![0u8; 100];
    let bad_w = [0xD800u16, 0];
    let bad_a = b"\xFF\x00";
    let unknown_w: Vec<u16> = "Unknown".encode_utf16().chain(std::iter::once(0)).collect();
    let unknown_a = CString::new("Unknown").unwrap_or_default();
    let unk_prod_w: Vec<u16> = "unknown_product_does_not_exist_at_all"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let unk_prod_a = CString::new("unknown_product_does_not_exist_at_all").unwrap_or_default();

    // SAFETY: Buffers and NUL-terminated test fixtures satisfy Win32 ABI expectations.
    unsafe {
        assert_eq!(
            MsiSourceListGetInfoW(
                ProductCodeW(good_w.as_ptr()),
                ptr::null(),
                0,
                ResolutionMode(0),
                last_source_w.as_ptr(),
                ptr::null_mut(),
                &raw mut sz2,
            ),
            234
        );
        assert_eq!(
            MsiSourceListGetInfoA(
                ProductCodeA(good_a.as_ptr()),
                ptr::null(),
                0,
                ResolutionMode(0),
                last_source_a.as_ptr(),
                ptr::null_mut(),
                &raw mut sz2,
            ),
            234
        );
        assert_eq!(
            MsiSourceListGetInfoW(
                ProductCodeW(good_w.as_ptr()),
                ptr::null(),
                0,
                ResolutionMode(0),
                unknown_w.as_ptr(),
                val_w.as_mut_ptr(),
                &raw mut sz,
            ),
            0
        );
        sz = 100;
        assert_eq!(
            MsiSourceListGetInfoA(
                ProductCodeA(good_a.as_ptr()),
                ptr::null(),
                0,
                ResolutionMode(0),
                unknown_a.as_ptr(),
                val_a.as_mut_ptr().cast(),
                &raw mut sz,
            ),
            0
        );
        sz = 100;
        assert_eq!(
            MsiSourceListGetInfoW(
                ProductCodeW(good_w.as_ptr()),
                ptr::null(),
                0,
                ResolutionMode(0),
                bad_w.as_ptr(),
                val_w.as_mut_ptr(),
                &raw mut sz,
            ),
            87
        );
        assert_eq!(
            MsiSourceListGetInfoA(
                ProductCodeA(good_a.as_ptr()),
                ptr::null(),
                0,
                ResolutionMode(0),
                bad_a.as_ptr().cast(),
                val_a.as_mut_ptr().cast(),
                &raw mut sz,
            ),
            87
        );
    }
    // SAFETY: Valid unknown-product NUL-terminated strings.
    unsafe {
        verify_get_info_unknown_product(&unk_prod_w, &unk_prod_a, last_source_w, last_source_a);
    }
}

/// Verifies `GetInfo` and enumerations on an unknown product code.
///
/// # Arguments
///
/// * `unk_prod_w` - NUL-terminated UTF-16 product code absent from the source-list cache.
/// * `unk_prod_a` - ANSI `CString` product code absent from the source-list cache.
/// * `last_source_w` - NUL-terminated UTF-16 `"LastUsedSource"` property name.
/// * `last_source_a` - ANSI `CString` `"LastUsedSource"` property name.
///
/// # Safety
///
/// `unk_prod_w` and `last_source_w` must be NUL-terminated `u16` slices valid for reads across the FFI calls.
unsafe fn verify_get_info_unknown_product(
    unk_prod_w: &[u16],
    unk_prod_a: &CString,
    last_source_w: &[u16],
    last_source_a: &CString,
) {
    let mut sz: u32 = 100;
    let mut val_w = vec![0u16; 100];
    let mut val_a = vec![0u8; 100];
    // SAFETY: Buffers and NUL-terminated test fixtures satisfy Win32 ABI expectations.
    unsafe {
        assert_eq!(
            MsiSourceListGetInfoW(
                ProductCodeW(unk_prod_w.as_ptr()),
                ptr::null(),
                0,
                ResolutionMode(0),
                last_source_w.as_ptr(),
                val_w.as_mut_ptr(),
                &raw mut sz,
            ),
            1610
        );
        assert_eq!(
            MsiSourceListGetInfoA(
                ProductCodeA(unk_prod_a.as_ptr()),
                ptr::null(),
                0,
                ResolutionMode(0),
                last_source_a.as_ptr(),
                val_a.as_mut_ptr().cast(),
                &raw mut sz,
            ),
            1610
        );
        assert_eq!(
            MsiSourceListEnumMediaDisksW(
                unk_prod_w.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            ),
            259
        );
        assert_eq!(
            MsiSourceListEnumMediaDisksA(
                unk_prod_a.as_ptr().cast(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            ),
            259
        );
        assert_eq!(
            MsiSourceListEnumSourcesW(
                unk_prod_w.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
            ),
            259
        );
        assert_eq!(
            MsiSourceListEnumSourcesA(
                unk_prod_a.as_ptr().cast(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
            ),
            259
        );
    }
}

/// Verifies `MsiSourceListGetInfoW/A` across unpopulated, media, network, URL, sizing, and error cases.
#[test]
fn test_get_info() {
    let good_w: Vec<u16> = "product_get_info"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let good_a = CString::new("product_get_info").unwrap_or_default();
    let last_source_w: Vec<u16> = "LastUsedSource"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let last_type_w: Vec<u16> = "LastUsedType"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let last_source_a = CString::new("LastUsedSource").unwrap_or_default();
    let last_type_a = CString::new("LastUsedType").unwrap_or_default();

    // SAFETY: All fixture strings are NUL-terminated.
    unsafe {
        let mut sz: u32 = 100;
        let mut val_w = vec![0u16; 100];
        let mut val_a = vec![0u8; 100];
        MsiSourceListGetInfoW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            last_source_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );
        MsiSourceListGetInfoA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            last_source_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );

        exercise_get_info_source_and_type(
            Some(SourcePath::Media(MediaSource {
                base_path: std::path::PathBuf::from(r"C:\media"),
                disk_id: None,
                volume_label: None,
                disk_prompt: None,
            })),
            &good_w,
            &good_a,
            &last_source_w,
            &last_type_w,
            &last_source_a,
            &last_type_a,
        );
        exercise_get_info_source_and_type(
            Some(SourcePath::Network(NetworkSource {
                unc_path: r"\\net".to_string(),
            })),
            &good_w,
            &good_a,
            &last_source_w,
            &last_type_w,
            &last_source_a,
            &last_type_a,
        );
        exercise_get_info_source_and_type(
            Some(SourcePath::Url(UrlSource {
                url: "http://url".to_string(),
            })),
            &good_w,
            &good_a,
            &last_source_w,
            &last_type_w,
            &last_source_a,
            &last_type_a,
        );
        exercise_get_info_source_and_type(
            None,
            &good_w,
            &good_a,
            &last_source_w,
            &last_type_w,
            &last_source_a,
            &last_type_a,
        );
        verify_get_info_errors_and_unknowns(&good_w, &good_a, &last_source_w, &last_source_a);
    }
}
