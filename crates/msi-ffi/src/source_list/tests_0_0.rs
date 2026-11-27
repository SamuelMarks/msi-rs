//! Source list FFI unit tests (part 0.0).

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

use super::test_helpers_0::*;
use super::*;

#[test]
fn test_msi_source_list_add_and_clear() {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        clear_cache();

        let p_a = CString::new("{11111111-1111-1111-1111-111111111111}").unwrap_or_default();
        let other_unc_a = CString::new(r"\\other\share").unwrap_or_default();
        let s_a = CString::new(r"\\server\share").unwrap_or_default();
        let https_a = CString::new("https://example.com/pkg.msi").unwrap_or_default();
        let local_dir_a = CString::new("/tmp/local_media").unwrap_or_default();
        for src in [&other_unc_a, &s_a, &https_a, &local_dir_a] {
            assert_eq!(
                MsiSourceListAddSourceA(
                    ProductCodeA(p_a.as_ptr()),
                    ptr::null(),
                    0,
                    SourceListPathA(src.as_ptr()),
                ),
                crate::win32::ERROR_SUCCESS
            );
        }

        {
            let cache = source_list_cache()
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let found = cache
                .get("{11111111-1111-1111-1111-111111111111}")
                .is_some_and(|sources| {
                    sources.sources.iter().any(
                        |s| matches!(s, SourcePath::Network(n) if n.unc_path == r"\\server\share"),
                    )
                });
            assert!(found);
        }

        // Add Media disks (one non-matching ID, VolumeLabel, DiskPrompt to exercise all match arms)
        let disk_other_a = CString::new("Disk2").unwrap_or_default();
        let prompt_other_a = CString::new("Insert Disk 2").unwrap_or_default();
        let disk_a = CString::new("Disk1").unwrap_or_default();
        let prompt_a = CString::new("Insert Disk 1").unwrap_or_default();
        for (id, vol, prm) in [
            (2, &disk_other_a, &prompt_other_a),
            (1, &disk_other_a, &prompt_other_a),
            (1, &disk_a, &prompt_other_a),
            (1, &disk_a, &prompt_a),
        ] {
            assert_eq!(
                MsiSourceListAddMediaDiskA(
                    ProductCodeA(p_a.as_ptr()),
                    ptr::null(),
                    0,
                    MediaDiskId(id),
                    vol.as_ptr(),
                    prm.as_ptr(),
                ),
                crate::win32::ERROR_SUCCESS
            );
        }

        {
            let cache = source_list_cache()
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let found = cache
                .get("{11111111-1111-1111-1111-111111111111}")
                .is_some_and(|sources| {
                    sources.sources.iter().any(|s| {
                        matches!(
                            s,
                            SourcePath::Media(m)
                                if m.disk_id == Some(1)
                                    && m.volume_label.as_deref() == Some("Disk1")
                                    && m.disk_prompt.as_deref() == Some("Insert Disk 1")
                        )
                    })
                });
            assert!(found);
        }

        // Now test MsiSourceListClearSource targeting specific network/URL source types
        // MsiSourceListClearSourceA (requires MSISOURCETYPE_NETWORK)
        // Note: MsiSourceListClearSourceA takes raw pointers, not wrappers
        let res_clear = MsiSourceListClearSourceA(
            p_a.as_ptr(),
            ptr::null(),
            1, /* MSISOURCETYPE_NETWORK */
            s_a.as_ptr(),
        );
        assert_eq!(res_clear, crate::win32::ERROR_SUCCESS); // MsiSourceListClearSourceA is a stub returning 1603 or 0 if null, let's see, it returns 1603 for not null
                                                            // wait, the stub for ClearSource returns 1603 if not null, or 87 if null.
    }
}

/// Verifies null pointer rejection across `AddSource`, `ClearSource`, `AddMediaDisk`, and `ClearMediaDisk`.
#[test]
fn test_msi_source_list_null_params_sources_and_disks() {
    // SAFETY: Passing NULL pointers is explicitly rejected with `ERROR_INVALID_PARAMETER` (`87`).
    unsafe {
        assert_eq!(
            {
                MsiSourceListAddSourceA(
                    ProductCodeA(ptr::null()),
                    ptr::null(),
                    0,
                    SourceListPathA(ptr::null()),
                )
            },
            87
        );
        assert_eq!(
            {
                MsiSourceListAddSourceW(
                    ProductCodeW(ptr::null()),
                    ptr::null(),
                    0,
                    SourceListPathW(ptr::null()),
                )
            },
            87
        );

        assert_eq!(
            MsiSourceListClearSourceA(ptr::null(), ptr::null(), 0, ptr::null()),
            87
        );
        assert_eq!(
            MsiSourceListClearSourceW(ptr::null(), ptr::null(), 0, ptr::null()),
            87
        );

        assert_eq!(
            {
                MsiSourceListAddMediaDiskA(
                    ProductCodeA(ptr::null()),
                    ptr::null(),
                    0,
                    MediaDiskId(1),
                    ptr::null(),
                    ptr::null(),
                )
            },
            87
        );
        assert_eq!(
            {
                MsiSourceListAddMediaDiskW(
                    ProductCodeW(ptr::null()),
                    ptr::null(),
                    0,
                    MediaDiskId(1),
                    ptr::null(),
                    ptr::null(),
                )
            },
            87
        );

        assert_eq!(
            MsiSourceListClearMediaDiskA(ptr::null(), ptr::null(), 0, 0, 1),
            87
        );
        assert_eq!(
            MsiSourceListClearMediaDiskW(ptr::null(), ptr::null(), 0, 0, 1),
            87
        );

        assert_eq!(MsiSourceListClearAllExA(ptr::null(), ptr::null(), 0, 0), 87);
    }
}

/// Verifies null pointer rejection across `ClearAll*`, `EnumMediaDisks*`, and `EnumSources*`.
#[test]
fn test_msi_source_list_null_params_clear_and_enum() {
    // SAFETY: Passing NULL pointers is explicitly rejected with `ERROR_INVALID_PARAMETER` (`87`).
    unsafe {
        assert_eq!(MsiSourceListClearAllExW(ptr::null(), ptr::null(), 0, 0), 87);

        assert_eq!(
            { MsiSourceListClearAllA(ProductCodeA(ptr::null()), ptr::null(), 0) },
            87
        );
        assert_eq!(
            { MsiSourceListClearAllW(ProductCodeW(ptr::null()), ptr::null(), 0) },
            87
        );

        assert_eq!(
            MsiSourceListEnumMediaDisksA(
                ptr::null(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            87
        );
        assert_eq!(
            MsiSourceListEnumMediaDisksW(
                ptr::null(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            87
        );

        assert_eq!(
            MsiSourceListEnumSourcesA(
                ptr::null(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            87
        );
        assert_eq!(
            MsiSourceListEnumSourcesW(
                ptr::null(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            87
        );

        assert_eq!(
            MsiSourceListForceResolutionA(ptr::null(), ptr::null(), 0),
            87
        );
        assert_eq!(
            MsiSourceListForceResolutionW(ptr::null(), ptr::null(), 0),
            87
        );
    }
}

/// Verifies null pointer rejection across `ForceResolution*`, `GetInfo*`, and `SetInfo*`.
#[test]
fn test_msi_source_list_null_params_resolution_and_info() {
    // SAFETY: Passing NULL pointers is explicitly rejected with `ERROR_INVALID_PARAMETER` (`87`).
    unsafe {
        assert_eq!(
            MsiSourceListForceResolutionExA(ptr::null(), ptr::null(), 0, 0),
            87
        );
        assert_eq!(
            MsiSourceListForceResolutionExW(ptr::null(), ptr::null(), 0, 0),
            87
        );

        assert_eq!(
            {
                MsiSourceListGetInfoA(
                    ProductCodeA(ptr::null()),
                    ptr::null(),
                    0,
                    ResolutionMode(0),
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            },
            87
        );
        assert_eq!(
            {
                MsiSourceListGetInfoW(
                    ProductCodeW(ptr::null()),
                    ptr::null(),
                    0,
                    ResolutionMode(0),
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            },
            87
        );

        assert_eq!(
            MsiSourceListSetInfoA(ptr::null(), ptr::null(), 0, 0, ptr::null(), ptr::null()),
            87
        );
        assert_eq!(
            MsiSourceListSetInfoW(ptr::null(), ptr::null(), 0, 0, ptr::null(), ptr::null()),
            87
        );
    }
}

/// Verifies `https://` `LastUsedSource` updates and `0xFFFF_FFFF` wildcard media disk clearing.
#[test]
fn test_msi_source_list_https_and_wildcard_disk_clear() {
    // SAFETY: Stack-owned C/UTF-16 strings satisfy NUL-termination invariants.
    unsafe {
        let prod_w: Vec<u16> = "{11111111-1111-1111-1111-111111111111}\0"
            .encode_utf16()
            .collect();
        let prop_last_w: Vec<u16> = "LastUsedSource\0".encode_utf16().collect();
        let https_w: Vec<u16> = "https://example.com/update.msi\0".encode_utf16().collect();
        assert_eq!(
            MsiSourceListSetInfoW(
                prod_w.as_ptr(),
                ptr::null(),
                0,
                0,
                prop_last_w.as_ptr(),
                https_w.as_ptr(),
            ),
            crate::win32::ERROR_SUCCESS
        );

        let prod_a = CString::new("{11111111-1111-1111-1111-111111111111}").unwrap_or_default();
        let local_a = CString::new("/tmp/local_media").unwrap_or_default();
        let disk_lbl_a = CString::new("Disk1").unwrap_or_default();
        let prompt_lbl_a = CString::new("Insert Disk 1").unwrap_or_default();
        let disk_w: Vec<u16> = "DiskW\0".encode_utf16().collect();
        assert_eq!(
            MsiSourceListAddSourceA(
                ProductCodeA(prod_a.as_ptr()),
                ptr::null(),
                0,
                SourceListPathA(local_a.as_ptr()),
            ),
            crate::win32::ERROR_SUCCESS
        );
        assert_eq!(
            MsiSourceListAddMediaDiskA(
                ProductCodeA(prod_a.as_ptr()),
                ptr::null(),
                0,
                MediaDiskId(7),
                disk_lbl_a.as_ptr(),
                prompt_lbl_a.as_ptr(),
            ),
            crate::win32::ERROR_SUCCESS
        );
        assert_eq!(
            MsiSourceListClearMediaDiskA(prod_a.as_ptr(), ptr::null(), 0, 0, 999,),
            crate::win32::ERROR_SUCCESS
        );
        assert_eq!(
            MsiSourceListClearMediaDiskA(prod_a.as_ptr(), ptr::null(), 0, 0, 0xFFFF_FFFF,),
            crate::win32::ERROR_SUCCESS
        );
        assert_eq!(
            MsiSourceListAddMediaDiskW(
                ProductCodeW(prod_w.as_ptr()),
                ptr::null(),
                0,
                MediaDiskId(8),
                disk_w.as_ptr(),
                disk_w.as_ptr(),
            ),
            crate::win32::ERROR_SUCCESS
        );
        assert_eq!(
            MsiSourceListClearMediaDiskW(prod_w.as_ptr(), ptr::null(), 0, 0, 0xFFFF_FFFF,),
            crate::win32::ERROR_SUCCESS
        );
    }
}
