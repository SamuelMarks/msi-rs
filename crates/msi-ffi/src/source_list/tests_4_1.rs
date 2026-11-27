//! Source list FFI unit tests (part 4.1).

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
use msi::execution::source_resiliency::{source_list_cache, SourcePath};
use std::ffi::{c_char, CString};
use std::ptr;

use super::*;

use super::tests_4_0::*;

/// Exercises isolated unknown/invalid product branches.
///
/// # Safety
///
/// Invokes Win32 source-list FFI functions using NUL-terminated buffers owned by a local `RemFixture`.
unsafe fn rem_isolated_unknown_branches() {
    let f = RemFixture::new();
    let mut sz: u32 = 100;
    let mut val_w = [0u16; 100];
    let mut val_a = [0u8; 100];
    std::hint::black_box((&mut sz, &mut val_w, &mut val_a));
    // SAFETY: Local stack/heap buffers satisfy all Win32 pointer invariants.
    unsafe {
        // Unknown and invalid product branches
        assert_eq!(
            MsiSourceListEnumMediaDisksW(
                f.bad_w.as_ptr(),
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
            87
        );
        assert_eq!(
            MsiSourceListEnumMediaDisksA(
                f.bad_a.as_ptr().cast(),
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
            87
        );
        assert_eq!(
            MsiSourceListEnumMediaDisksW(
                f.missing_w.as_ptr(),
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
                f.missing_a.as_ptr(),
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
            MsiSourceListClearMediaDiskW(f.missing_w.as_ptr(), ptr::null(), 0, 0, 1),
            1605
        );
        assert_eq!(
            MsiSourceListClearMediaDiskA(f.missing_a.as_ptr(), ptr::null(), 0, 0, 1),
            1605
        );
        assert_eq!(
            MsiSourceListForceResolutionExW(f.missing_w.as_ptr(), ptr::null(), 0, 0),
            1605
        );
        assert_eq!(
            MsiSourceListForceResolutionExA(f.missing_a.as_ptr(), ptr::null(), 0, 0),
            1605
        );
    }
}

/// Populates isolated media disk and tests valid/null-buffer `EnumMediaDisks`.
///
/// # Safety
///
/// Populates the source-list cache and calls `MsiSourceListEnumMediaDisksW` and `MsiSourceListEnumMediaDisksA` with bounded local buffers.
unsafe fn rem_isolated_enum_media_valid() {
    let f = RemFixture::new();
    let mut sz: u32 = 100;
    let mut val_w = [0u16; 100];
    let mut val_a = [0u8; 100];
    std::hint::black_box((&mut sz, &mut val_w, &mut val_a));
    // SAFETY: Local stack/heap buffers satisfy all Win32 pointer invariants.
    unsafe {
        // Populate isolated product with Network and Media sources
        {
            use msi::execution::source_resiliency::{MediaSource, NetworkSource};
            let mut cache = source_list_cache()
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let list = cache.entry(f.iso_str.to_string()).or_default();
            list.sources.clear();
            list.sources.push(SourcePath::Network(NetworkSource {
                unc_path: r"\\srv\share".to_string(),
            }));
            list.sources.push(SourcePath::Media(MediaSource {
                base_path: std::path::PathBuf::from(r"C:\media"),
                disk_id: Some(7),
                volume_label: Some("Volume7".to_string()),
                disk_prompt: Some("Prompt7".to_string()),
            }));
            list.sources.push(SourcePath::Media(MediaSource {
                base_path: std::path::PathBuf::from(r"C:\media2"),
                disk_id: Some(8),
                volume_label: None,
                disk_prompt: None,
            }));
        }

        let mut disk_id_out = 0u32;
        let mut label_buf_w = vec![0u16; 64];
        let mut prompt_buf_w = vec![0u16; 64];
        let mut label_buf_a = vec![0u8; 64];
        let mut prompt_buf_a = vec![0u8; 64];
        let mut vol_len = 64u32;
        let mut prompt_len = 64u32;

        // Valid index 0 (with buffers, null buffers, and too-small buffers)
        assert_eq!(
            MsiSourceListEnumMediaDisksW(
                f.iso_w.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                &raw mut disk_id_out,
                label_buf_w.as_mut_ptr(),
                &raw mut vol_len,
                prompt_buf_w.as_mut_ptr(),
                &raw mut prompt_len,
            ),
            0
        );
        assert_eq!(disk_id_out, 7);

        vol_len = 64;
        prompt_len = 64;
        assert_eq!(
            MsiSourceListEnumMediaDisksA(
                f.iso_a.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                &raw mut disk_id_out,
                label_buf_a.as_mut_ptr().cast(),
                &raw mut vol_len,
                prompt_buf_a.as_mut_ptr().cast(),
                &raw mut prompt_len,
            ),
            0
        );

        // Null optional out pointers
        assert_eq!(
            MsiSourceListEnumMediaDisksW(
                f.iso_w.as_ptr(),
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
            0
        );
        assert_eq!(
            MsiSourceListEnumMediaDisksA(
                f.iso_a.as_ptr(),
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
            0
        );
    }
}

/// Tests `EnumMediaDisks` `ERROR_MORE_DATA` and out-of-bounds indices.
///
/// # Safety
///
/// Invokes `MsiSourceListEnumMediaDisksW` and `MsiSourceListEnumMediaDisksA` with stack buffers whose capacities match or exceed the advertised character counts.
unsafe fn rem_isolated_enum_media_bounds() {
    let f = RemFixture::new();
    let mut sz: u32 = 100;
    let mut val_w = [0u16; 100];
    let mut val_a = [0u8; 100];
    std::hint::black_box((&mut sz, &mut val_w, &mut val_a));
    // SAFETY: Local stack/heap buffers satisfy all Win32 pointer invariants.
    unsafe {
        let mut disk_id_out = 0u32;
        let mut label_buf_w = [0u16; 64];
        let mut prompt_buf_w = [0u16; 64];
        let mut label_buf_a = [0u8; 64];
        let mut prompt_buf_a = [0u8; 64];
        // Too small buffer for volume label and prompt
        let mut tiny_vol = 2u32;
        let mut tiny_prompt = 2u32;
        assert_eq!(
            MsiSourceListEnumMediaDisksW(
                f.iso_w.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                &raw mut disk_id_out,
                label_buf_w.as_mut_ptr(),
                &raw mut tiny_vol,
                prompt_buf_w.as_mut_ptr(),
                &raw mut tiny_prompt,
            ),
            234
        );
        tiny_vol = 2;
        tiny_prompt = 2;
        assert_eq!(
            MsiSourceListEnumMediaDisksA(
                f.iso_a.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                &raw mut disk_id_out,
                label_buf_a.as_mut_ptr().cast(),
                &raw mut tiny_vol,
                prompt_buf_a.as_mut_ptr().cast(),
                &raw mut tiny_prompt,
            ),
            234
        );

        // Index out of bounds
        assert_eq!(
            MsiSourceListEnumMediaDisksW(
                f.iso_w.as_ptr(),
                ptr::null(),
                0,
                0,
                99,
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
                f.iso_a.as_ptr(),
                ptr::null(),
                0,
                0,
                99,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            ),
            259
        );
    }
}

/// Tests UNC `SetInfo`, `ForceResolutionEx`, and `ClearMediaDisk`.
///
/// # Safety
///
/// Invokes Win32 `MsiSourceListSetInfo*`, `MsiSourceListForceResolutionEx*`, and `MsiSourceListClearMediaDisk*` endpoints with NUL-terminated local buffers.
unsafe fn rem_isolated_unc_and_clear_disk() {
    let f = RemFixture::new();
    let mut sz: u32 = 100;
    let mut val_w = [0u16; 100];
    let mut val_a = [0u8; 100];
    std::hint::black_box((&mut sz, &mut val_w, &mut val_a));
    // SAFETY: Local stack/heap buffers satisfy all Win32 pointer invariants.
    unsafe {
        // SetInfo with true UNC path (r"\\server\share")
        let net_unc_wide = r"\\server\share"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let net_unc_ansi = CString::new(r"\\server\share").unwrap_or_default();
        assert_eq!(
            MsiSourceListSetInfoW(
                f.iso_w.as_ptr(),
                ptr::null(),
                0,
                0,
                f.prop_w.as_ptr(),
                net_unc_wide.as_ptr(),
            ),
            0
        );
        assert_eq!(
            MsiSourceListSetInfoA(
                f.iso_a.as_ptr(),
                ptr::null(),
                0,
                0,
                f.prop_a.as_ptr(),
                net_unc_ansi.as_ptr(),
            ),
            0
        );

        // ForceResolutionEx valid product and invalid UTF-8/UTF-16
        assert_eq!(
            MsiSourceListForceResolutionExW(f.iso_w.as_ptr(), ptr::null(), 0, 0),
            0
        );
        assert_eq!(
            MsiSourceListForceResolutionExA(f.iso_a.as_ptr(), ptr::null(), 0, 0),
            0
        );
        assert_eq!(
            MsiSourceListForceResolutionExW(f.bad_w.as_ptr(), ptr::null(), 0, 0),
            87
        );
        assert_eq!(
            MsiSourceListForceResolutionExA(f.bad_a.as_ptr().cast(), ptr::null(), 0, 0),
            87
        );

        // ClearMediaDisk valid product (matching disk 7, non-matching disk, and invalid UTF-8/UTF-16)
        assert_eq!(
            MsiSourceListClearMediaDiskW(f.bad_w.as_ptr(), ptr::null(), 0, 0, 1),
            87
        );
        assert_eq!(
            MsiSourceListClearMediaDiskA(f.bad_a.as_ptr().cast(), ptr::null(), 0, 0, 1),
            87
        );
        assert_eq!(
            MsiSourceListClearMediaDiskW(f.iso_w.as_ptr(), ptr::null(), 0, 0, 7),
            0
        );
        assert_eq!(
            MsiSourceListClearMediaDiskA(f.iso_a.as_ptr(), ptr::null(), 0, 0, 8),
            0
        );
    }
}

/// Exercises remaining source-list cache, media-disk, and UNC paths.
#[test]
fn test_remaining_cov() {
    // SAFETY: Helper functions allocate valid NUL-terminated fixtures.
    unsafe {
        rem_populate_and_bad_product();
        rem_set_info_source_kinds_w_a();
        rem_clear_all_and_media_disks();
        rem_isolated_unknown_branches();
        rem_isolated_enum_media_valid();
        rem_isolated_enum_media_bounds();
        rem_isolated_unc_and_clear_disk();
    }
}
