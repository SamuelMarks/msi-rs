//! Source list FFI unit tests (part 4.0).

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

/// Shared string and buffer fixtures for remaining source-list coverage tests.
pub(super) struct RemFixture {
    pub(super) good_w: Vec<u16>,
    pub(super) good_a: CString,
    pub(super) bad_w: [u16; 2],
    pub(super) bad_a: [u8; 2],
    pub(super) prop_w: Vec<u16>,
    pub(super) prop_a: CString,
    pub(super) prop_last_w: Vec<u16>,
    pub(super) prop_last_a: CString,
    pub(super) iso_str: &'static str,
    pub(super) iso_w: Vec<u16>,
    pub(super) iso_a: CString,
    pub(super) missing_w: Vec<u16>,
    pub(super) missing_a: CString,
}

impl RemFixture {
    /// Constructs standard wide/narrow test strings.
    pub(super) fn new() -> Self {
        let iso_str = "product_isolated_deterministic_cov";
        let missing_str = "product_never_inserted_xyz_999";
        Self {
            good_w: "product_remaining"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect(),
            good_a: CString::new("product_remaining").unwrap_or_default(),
            bad_w: [0xD800u16, 0],
            bad_a: [0xFFu8, 0x00],
            prop_w: "LastUsedSource"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect(),
            prop_a: CString::new("LastUsedSource").unwrap_or_default(),
            prop_last_w: "LastUsedType"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect(),
            prop_last_a: CString::new("LastUsedType").unwrap_or_default(),
            iso_str,
            iso_w: iso_str.encode_utf16().chain(std::iter::once(0)).collect(),
            iso_a: CString::new(iso_str).unwrap_or_default(),
            missing_w: missing_str
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect(),
            missing_a: CString::new(missing_str).unwrap_or_default(),
        }
    }
}

/// Populates cache and tests invalid product `GetInfo`/`SetInfo`.
///
/// # Safety
///
/// Accesses the process-global source-list cache and invokes Win32 FFI entry points with stack-allocated NUL-terminated buffers.
pub(super) unsafe fn rem_populate_and_bad_product() {
    let f = RemFixture::new();
    let mut sz: u32 = 100;
    let mut val_w = [0u16; 100];
    let mut val_a = [0u8; 100];
    std::hint::black_box((&mut sz, &mut val_w, &mut val_a));
    // SAFETY: Local stack/heap buffers satisfy all Win32 pointer invariants.
    unsafe {
        // populate
        {
            let mut cache = source_list_cache()
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cache.entry("product_remaining".to_string()).or_default();
        }

        // GetInfo bad product
        MsiSourceListGetInfoW(
            ProductCodeW(f.bad_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            f.prop_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );
        MsiSourceListGetInfoA(
            ProductCodeA(f.bad_a.as_ptr().cast()),
            ptr::null(),
            0,
            ResolutionMode(0),
            f.prop_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );

        // SetInfo bad product
        let value_w = "http://test"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let value_a = CString::new("http://test").unwrap_or_default();
        std::hint::black_box(MsiSourceListSetInfoW(
            f.bad_w.as_ptr(),
            ptr::null(),
            0,
            0,
            f.prop_w.as_ptr(),
            value_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListSetInfoA(
            f.bad_a.as_ptr().cast(),
            ptr::null(),
            0,
            0,
            f.prop_a.as_ptr(),
            value_a.as_ptr(),
        ));
    }
}

/// Exercises `SetInfo` and `GetInfo` for network, media, and URL paths.
///
/// # Safety
///
/// Delegates to `rem_set_info_media_and_url`, which passes stack-allocated NUL-terminated buffers to Win32 FFI endpoints.
pub(super) unsafe fn rem_set_info_source_kinds_w_a() {
    // SAFETY: Helper allocates valid local NUL-terminated buffers.
    unsafe {
        rem_set_info_media_and_url();
    }
}

/// Exercises `SetInfo` and `GetInfo` for network, media, and URL paths.
///
/// # Safety
///
/// Invokes Win32 `MsiSourceListSetInfo*` and `MsiSourceListGetInfo*` functions with valid stack-allocated NUL-terminated buffers.
pub(super) unsafe fn rem_set_info_media_and_url() {
    let f = RemFixture::new();
    let mut sz: u32 = 100;
    let mut val_w = [0u16; 100];
    let mut val_a = [0u8; 100];
    // SAFETY: Local stack/heap buffers satisfy all Win32 pointer invariants.
    unsafe {
        let net_w = r"\\net"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let net_a = CString::new(r"\\net").unwrap_or_default();
        let media_w = r"C:\media"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let media_a = CString::new(r"C:\media").unwrap_or_default();
        let url_w = "http://url"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let url_a = CString::new("http://url").unwrap_or_default();

        std::hint::black_box(MsiSourceListSetInfoW(
            f.good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            f.prop_w.as_ptr(),
            net_w.as_ptr(),
        ));
        MsiSourceListGetInfoW(
            ProductCodeW(f.good_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            f.prop_last_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );

        std::hint::black_box(MsiSourceListSetInfoA(
            f.good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            f.prop_a.as_ptr(),
            net_a.as_ptr(),
        ));
        MsiSourceListGetInfoA(
            ProductCodeA(f.good_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            f.prop_last_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );

        std::hint::black_box(MsiSourceListSetInfoW(
            f.good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            f.prop_w.as_ptr(),
            media_w.as_ptr(),
        ));
        MsiSourceListGetInfoW(
            ProductCodeW(f.good_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            f.prop_last_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );

        std::hint::black_box(MsiSourceListSetInfoA(
            f.good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            f.prop_a.as_ptr(),
            media_a.as_ptr(),
        ));
        MsiSourceListGetInfoA(
            ProductCodeA(f.good_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            f.prop_last_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );
        rem_set_info_url_paths(&f, &url_w, &url_a);
    }
}

/// Exercises `SetInfo` and `GetInfo` for URL paths.
///
/// # Arguments
///
/// * `f` - Shared `RemFixture` holding NUL-terminated wide and narrow product/property strings.
/// * `url_w` - NUL-terminated UTF-16 HTTP URL source path.
/// * `url_a` - ANSI `CString` HTTP URL source path.
///
/// # Safety
///
/// `f` and `url_w` must contain valid NUL-terminated UTF-16 buffers outliving the FFI calls.
unsafe fn rem_set_info_url_paths(f: &RemFixture, url_w: &[u16], url_a: &CString) {
    let mut sz: u32 = 100;
    let mut val_w = [0u16; 100];
    let mut val_a = [0u8; 100];
    // SAFETY: Caller passes valid fixture and URL strings.
    unsafe {
        std::hint::black_box(MsiSourceListSetInfoW(
            f.good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            f.prop_w.as_ptr(),
            url_w.as_ptr(),
        ));
        MsiSourceListGetInfoW(
            ProductCodeW(f.good_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            f.prop_last_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );

        std::hint::black_box(MsiSourceListSetInfoA(
            f.good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            f.prop_a.as_ptr(),
            url_a.as_ptr(),
        ));
        MsiSourceListGetInfoA(
            ProductCodeA(f.good_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            f.prop_last_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );
    }
}

/// Exercises `ClearAll` user names and `AddMediaDisk`/`ClearMediaDisk`.
///
/// # Safety
///
/// Invokes Win32 `MsiSourceListClearAll*`, `MsiSourceListAddMediaDisk*`, and `MsiSourceListClearMediaDisk*` endpoints with NUL-terminated local fixtures.
pub(super) unsafe fn rem_clear_all_and_media_disks() {
    let f = RemFixture::new();
    let mut sz: u32 = 100;
    let mut val_w = [0u16; 100];
    let mut val_a = [0u8; 100];
    std::hint::black_box((&mut sz, &mut val_w, &mut val_a));
    // SAFETY: Local stack/heap buffers satisfy all Win32 pointer invariants.
    unsafe {
        // ClearAll bad product
        std::hint::black_box(MsiSourceListClearAllW(
            ProductCodeW(f.bad_w.as_ptr()),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllA(
            ProductCodeA(f.bad_a.as_ptr().cast()),
            ptr::null(),
            0,
        ));

        // ClearAll user name
        let user_w = "user"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        std::hint::black_box(MsiSourceListClearAllW(
            ProductCodeW(f.good_w.as_ptr()),
            user_w.as_ptr(),
            0,
        ));
        let user_a = CString::new("user").unwrap_or_default();
        std::hint::black_box(MsiSourceListClearAllA(
            ProductCodeA(f.good_a.as_ptr()),
            user_a.as_ptr(),
            0,
        ));

        let bad_user_w = [0xD800, 0];
        let bad_user_a = &[0xFF, 0x00];
        std::hint::black_box(MsiSourceListClearAllW(
            ProductCodeW(f.good_w.as_ptr()),
            bad_user_w.as_ptr(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllA(
            ProductCodeA(f.good_a.as_ptr()),
            bad_user_a.as_ptr().cast(),
            0,
        ));
        rem_media_disks_and_final_clear(&f);
    }
}

/// Exercises `MsiSourceListAddMediaDisk*`, `MsiSourceListClearMediaDisk*`, and valid `MsiSourceListClearAll*` endpoints.
///
/// # Arguments
///
/// * `f` - Shared NUL-terminated ANSI and UTF-16 source-list test fixture.
///
/// # Safety
///
/// Invokes Win32 `MsiSourceList*` FFI exports with valid NUL-terminated buffers owned by `f` and local stack storage.
unsafe fn rem_media_disks_and_final_clear(f: &RemFixture) {
    // SAFETY: Local stack/heap buffers satisfy all Win32 pointer invariants.
    unsafe {
        // AddMediaDisk
        let disk_w = "Disk"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let prompt_w = "Prompt"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let disk_a = CString::new("Disk").unwrap_or_default();
        let prompt_a = CString::new("Prompt").unwrap_or_default();
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(f.good_w.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(1),
            disk_w.as_ptr(),
            prompt_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(f.good_a.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(1),
            disk_a.as_ptr(),
            prompt_a.as_ptr(),
        ));

        // AddMediaDisk bad product
        let unk_w = "unk"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let unk_a = CString::new("unk").unwrap_or_default();
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(unk_w.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(1),
            disk_w.as_ptr(),
            prompt_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(unk_a.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(1),
            disk_a.as_ptr(),
            prompt_a.as_ptr(),
        ));

        // ClearMediaDisks
        std::hint::black_box(MsiSourceListClearMediaDiskW(
            f.good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            1,
        ));
        std::hint::black_box(MsiSourceListClearMediaDiskA(
            f.good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            1,
        ));

        // ClearMediaDisks bad product
        std::hint::black_box(MsiSourceListClearMediaDiskW(
            unk_w.as_ptr(),
            ptr::null(),
            0,
            0,
            1,
        ));
        std::hint::black_box(MsiSourceListClearMediaDiskA(
            unk_a.as_ptr(),
            ptr::null(),
            0,
            0,
            1,
        ));

        // ClearAll valid
        std::hint::black_box(MsiSourceListClearAllW(
            ProductCodeW(f.good_w.as_ptr()),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllA(
            ProductCodeA(f.good_a.as_ptr()),
            ptr::null(),
            0,
        ));

        // ClearAll again for ERROR_NO_MORE_ITEMS (259)
        std::hint::black_box(MsiSourceListClearAllW(
            ProductCodeW(f.good_w.as_ptr()),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllA(
            ProductCodeA(f.good_a.as_ptr()),
            ptr::null(),
            0,
        ));
    }
}
