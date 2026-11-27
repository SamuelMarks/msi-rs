//! Source list FFI unit tests (part 3.0).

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

/// Exercises `MsiSourceListAddSourceW` edge cases.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_add_source_w(good_w: &[u16], good_a: &CString, bad_w: &[u16; 2], bad_a: &[u8; 2]) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        // AddSource
        std::hint::black_box(MsiSourceListAddSourceW(
            ProductCodeW(ptr::null()),
            ptr::null(),
            0,
            SourceListPathW(ptr::null()),
        ));
        std::hint::black_box(MsiSourceListAddSourceW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            SourceListPathW(ptr::null()),
        ));
        std::hint::black_box(MsiSourceListAddSourceW(
            ProductCodeW(ptr::null()),
            ptr::null(),
            0,
            SourceListPathW(good_w.as_ptr()),
        ));
        std::hint::black_box(MsiSourceListAddSourceW(
            ProductCodeW(bad_w.as_ptr()),
            ptr::null(),
            0,
            SourceListPathW(good_w.as_ptr()),
        ));
        std::hint::black_box(MsiSourceListAddSourceW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            SourceListPathW(bad_w.as_ptr()),
        ));
        std::hint::black_box(MsiSourceListAddSourceW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            SourceListPathW(good_w.as_ptr()),
        ));
    }
}

/// Exercises `MsiSourceListAddSourceA` and URL/UNC schemes.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_add_source_a_and_schemes(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        std::hint::black_box(MsiSourceListAddSourceA(
            ProductCodeA(ptr::null()),
            ptr::null(),
            0,
            SourceListPathA(ptr::null()),
        ));
        std::hint::black_box(MsiSourceListAddSourceA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            SourceListPathA(ptr::null()),
        ));
        std::hint::black_box(MsiSourceListAddSourceA(
            ProductCodeA(ptr::null()),
            ptr::null(),
            0,
            SourceListPathA(good_a.as_ptr()),
        ));
        std::hint::black_box(MsiSourceListAddSourceA(
            ProductCodeA(bad_a.as_ptr().cast()),
            ptr::null(),
            0,
            SourceListPathA(good_a.as_ptr()),
        ));
        std::hint::black_box(MsiSourceListAddSourceA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            SourceListPathA(bad_a.as_ptr().cast()),
        ));
        std::hint::black_box(MsiSourceListAddSourceA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            SourceListPathA(good_a.as_ptr()),
        ));

        let url_w = "http://url"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let url_a = CString::new("http://url").unwrap_or_default();
        std::hint::black_box(MsiSourceListAddSourceW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            SourceListPathW(url_w.as_ptr()),
        ));
        std::hint::black_box(MsiSourceListAddSourceA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            SourceListPathA(url_a.as_ptr().cast()),
        ));

        let net_w = "\\\\net"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let net_a = CString::new("\\\\net").unwrap_or_default();
        std::hint::black_box(MsiSourceListAddSourceW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            SourceListPathW(net_w.as_ptr()),
        ));
        std::hint::black_box(MsiSourceListAddSourceA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            SourceListPathA(net_a.as_ptr().cast()),
        ));
    }
}

/// Exercises `ClearAll` and `MsiSourceListAddMediaDiskW`.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code and label slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_clear_and_add_media_w(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        // ClearAll
        std::hint::black_box(MsiSourceListClearAllW(
            ProductCodeW(ptr::null()),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllW(
            ProductCodeW(bad_w.as_ptr()),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllA(
            ProductCodeA(ptr::null()),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllA(
            ProductCodeA(bad_a.as_ptr().cast()),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
        ));

        // AddMediaDisk
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(ptr::null()),
            ptr::null(),
            0,
            MediaDiskId(0),
            ptr::null(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            ptr::null(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(bad_w.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            good_w.as_ptr(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            bad_w.as_ptr(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            good_w.as_ptr(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            good_w.as_ptr(),
            bad_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            good_w.as_ptr(),
            good_w.as_ptr(),
        ));
    }
}

/// Exercises `MsiSourceListAddMediaDiskA` and `*Ex` invalid inputs.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code and source path slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_add_media_a_and_ex(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(ptr::null()),
            ptr::null(),
            0,
            MediaDiskId(0),
            ptr::null(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            ptr::null(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(bad_a.as_ptr().cast()),
            ptr::null(),
            0,
            MediaDiskId(0),
            good_a.as_ptr(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            bad_a.as_ptr().cast(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            good_a.as_ptr(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            good_a.as_ptr(),
            bad_a.as_ptr().cast(),
        ));
        std::hint::black_box(MsiSourceListAddMediaDiskA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            MediaDiskId(0),
            good_a.as_ptr(),
            good_a.as_ptr(),
        ));
        cov_clear_source_cases(good_w, good_a, bad_w, bad_a);
        cov_add_source_ex_and_resolution(good_w, good_a, bad_w, bad_a);
    }
}

/// Exercises `MsiSourceListClearSourceW` and `MsiSourceListClearSourceA` validation branches.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code and source slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_clear_source_cases(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        // ClearSource
        std::hint::black_box(MsiSourceListClearSourceW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            good_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListClearSourceW(
            bad_w.as_ptr(),
            ptr::null(),
            0,
            good_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListClearSourceW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            bad_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListClearSourceW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            ptr::null(),
        ));

        std::hint::black_box(MsiSourceListClearSourceA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            good_a.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListClearSourceA(
            bad_a.as_ptr().cast(),
            ptr::null(),
            0,
            good_a.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListClearSourceA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            bad_a.as_ptr().cast(),
        ));
        std::hint::black_box(MsiSourceListClearSourceA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            ptr::null(),
        ));
    }
}

/// Exercises `MsiSourceListAddSourceEx*`, `MsiSourceListClearAllEx*`, and `MsiSourceListForceResolution*` validation branches.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code and source slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_add_source_ex_and_resolution(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        // AddSourceEx
        std::hint::black_box(MsiSourceListAddSourceExW(
            ptr::null(),
            ptr::null(),
            0,
            0,
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListAddSourceExW(
            bad_w.as_ptr(),
            ptr::null(),
            0,
            0,
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListAddSourceExW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            good_w.as_ptr(),
            0,
        ));

        std::hint::black_box(MsiSourceListAddSourceExA(
            ptr::null(),
            ptr::null(),
            0,
            0,
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListAddSourceExA(
            bad_a.as_ptr().cast(),
            ptr::null(),
            0,
            0,
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListAddSourceExA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            good_a.as_ptr(),
            0,
        ));

        // ClearAllEx
        std::hint::black_box(MsiSourceListClearAllExW(ptr::null(), ptr::null(), 0, 0));
        std::hint::black_box(MsiSourceListClearAllExW(bad_w.as_ptr(), ptr::null(), 0, 0));
        std::hint::black_box(MsiSourceListClearAllExW(good_w.as_ptr(), ptr::null(), 0, 0));

        std::hint::black_box(MsiSourceListClearAllExA(ptr::null(), ptr::null(), 0, 0));
        std::hint::black_box(MsiSourceListClearAllExA(
            bad_a.as_ptr().cast(),
            ptr::null(),
            0,
            0,
        ));
        std::hint::black_box(MsiSourceListClearAllExA(good_a.as_ptr(), ptr::null(), 0, 0));

        // ForceResolution
        std::hint::black_box(MsiSourceListForceResolutionW(
            bad_w.as_ptr(),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListForceResolutionW(
            good_w.as_ptr(),
            ptr::null(),
            0,
        ));

        std::hint::black_box(MsiSourceListForceResolutionA(
            bad_a.as_ptr().cast(),
            ptr::null(),
            0,
        ));
        std::hint::black_box(MsiSourceListForceResolutionA(
            good_a.as_ptr(),
            ptr::null(),
            0,
        ));
    }
}

/// Exercises `MsiSourceListSetInfoW` and `MsiSourceListSetInfoA` validation branches.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code and property slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_set_info_validation(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        // SetInfo
        std::hint::black_box(MsiSourceListSetInfoW(
            bad_w.as_ptr(),
            ptr::null(),
            0,
            0,
            good_w.as_ptr(),
            good_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListSetInfoW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            bad_w.as_ptr(),
            good_w.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListSetInfoW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            good_w.as_ptr(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListSetInfoW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            good_w.as_ptr(),
            bad_w.as_ptr(),
        ));

        std::hint::black_box(MsiSourceListSetInfoA(
            bad_a.as_ptr().cast(),
            ptr::null(),
            0,
            0,
            good_a.as_ptr(),
            good_a.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListSetInfoA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            bad_a.as_ptr().cast(),
            good_a.as_ptr(),
        ));
        std::hint::black_box(MsiSourceListSetInfoA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            good_a.as_ptr(),
            ptr::null(),
        ));
        std::hint::black_box(MsiSourceListSetInfoA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            good_a.as_ptr(),
            bad_a.as_ptr().cast(),
        ));

        std::hint::black_box(MsiSourceListClearMediaDiskA(
            bad_a.as_ptr().cast(),
            ptr::null(),
            0,
            0,
            0,
        ));
        std::hint::black_box(MsiSourceListClearMediaDiskW(
            bad_w.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
        ));

        std::hint::black_box(MsiSourceListForceResolutionExA(
            bad_a.as_ptr().cast(),
            ptr::null(),
            0,
            0,
        ));
        std::hint::black_box(MsiSourceListForceResolutionExW(
            bad_w.as_ptr(),
            ptr::null(),
            0,
            0,
        ));
    }
}

/// Exercises `MsiSourceListGetInfoW` and `MsiSourceListGetInfoA` and unknown-product paths.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_get_info_and_unknown_product(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        let mut sz = 100;
        let mut val_w = vec![0u16; 100];
        let mut val_a = vec![0u8; 100];
        let unknown_w = "Unknown"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let unknown_a = CString::new("Unknown").unwrap_or_default();
        MsiSourceListGetInfoW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            unknown_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );
        MsiSourceListGetInfoA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            unknown_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );

        MsiSourceListGetInfoW(
            ProductCodeW(good_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            bad_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );
        MsiSourceListGetInfoA(
            ProductCodeA(good_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            bad_a.as_ptr().cast(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );

        // Unknown product
        let unk_prod_w = "unknown_product_does_not_exist_at_all"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let unk_prod_a = CString::new("unknown_product_does_not_exist_at_all").unwrap_or_default();

        let last_source_w = "LastUsedSource"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let last_source_a = CString::new("LastUsedSource").unwrap_or_default();

        MsiSourceListGetInfoW(
            ProductCodeW(unk_prod_w.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            last_source_w.as_ptr(),
            val_w.as_mut_ptr(),
            &raw mut sz,
        );
        MsiSourceListGetInfoA(
            ProductCodeA(unk_prod_a.as_ptr()),
            ptr::null(),
            0,
            ResolutionMode(0),
            last_source_a.as_ptr(),
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
        );
    }
}

/// Exercises empty cache and network `EnumSources` branches.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_enum_empty_and_network_w(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        let unk_prod_w: Vec<u16> = "unknown_product_does_not_exist_at_all"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let unk_prod_a = CString::new("unknown_product_does_not_exist_at_all").unwrap_or_default();
        let mut val_w = vec![0u16; 100];
        // EnumMediaDisks and EnumSources missing None cache hit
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
        );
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
        );
        MsiSourceListEnumSourcesW(
            unk_prod_w.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
        );
        MsiSourceListEnumSourcesA(
            unk_prod_a.as_ptr().cast(),
            ptr::null(),
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
        );

        // EnumSources for Network sources
        let mut sz_val = 100;
        let mut cache = source_list_cache()
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let list = cache
            .entry("product_test_coverage_edge_cases".to_string())
            .or_default();
        list.sources.clear();
        list.sources.push(SourcePath::Network(NetworkSource {
            unc_path: "\\\\net".to_string(),
        }));
        list.sources.push(SourcePath::Media(MediaSource {
            base_path: std::path::PathBuf::from("C:\\media"),
            disk_id: Some(42),
            volume_label: Some("Label".to_string()),
            disk_prompt: Some("Prompt".to_string()),
        }));
        drop(cache);
        MsiSourceListEnumSourcesW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            val_w.as_mut_ptr(),
            &raw mut sz_val,
        );
    }
}

/// Exercises ANSI network `EnumSources` and `ClearMediaDisk` match.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_enum_network_a_and_clear_disk(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    let mut val_w = vec![0u16; 100];
    let mut val_a = vec![0u8; 100];
    let mut val_w2 = vec![0u16; 100];
    let mut buf_a2 = vec![0u8; 100];
    let mut sz_val = 100u32;
    let mut id = 0u32;
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        MsiSourceListEnumSourcesA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            val_a.as_mut_ptr().cast(),
            &raw mut sz_val,
        );
        MsiSourceListEnumMediaDisksW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            &raw mut id,
            val_w.as_mut_ptr(),
            &raw mut sz_val,
            val_w2.as_mut_ptr(),
            &raw mut sz_val,
        );
        MsiSourceListEnumMediaDisksA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            &raw mut id,
            val_a.as_mut_ptr().cast(),
            &raw mut sz_val,
            buf_a2.as_mut_ptr().cast(),
            &raw mut sz_val,
        );
        MsiSourceListEnumMediaDisksW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            100,
            &raw mut id,
            val_w.as_mut_ptr(),
            &raw mut sz_val,
            val_w2.as_mut_ptr(),
            &raw mut sz_val,
        );

        // ClearMediaDisk that actually removes a disk (id == dwDiskId)
        {
            let mut cache_w = source_list_cache()
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let list_w = cache_w
                .entry("product_test_coverage_edge_cases".to_string())
                .or_default();
            list_w.sources.clear();
            list_w.sources.push(SourcePath::Media(MediaSource {
                base_path: std::path::PathBuf::from("C:\\media"),
                disk_id: Some(42),
                volume_label: None,
                disk_prompt: None,
            }));
        }
        std::hint::black_box(MsiSourceListClearMediaDiskW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            42,
        ));

        {
            let mut cache_a = source_list_cache()
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let list_a = cache_a
                .entry("product_test_coverage_edge_cases".to_string())
                .or_default();
            list_a.sources.clear();
            list_a.sources.push(SourcePath::Media(MediaSource {
                base_path: std::path::PathBuf::from("C:\\media"),
                disk_id: Some(42),
                volume_label: None,
                disk_prompt: None,
            }));
        }
        std::hint::black_box(MsiSourceListClearMediaDiskA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            42,
        ));
    }
}

/// Exercises `MsiSourceListEnumMediaDisksW` and `MsiSourceListEnumMediaDisksA` `ERROR_MORE_DATA` sizing.
///
/// # Arguments
///
/// * `good_w` - Valid NUL-terminated UTF-16 product code slice.
/// * `good_a` - Valid NUL-terminated ANSI product code `CString`.
/// * `bad_w` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `bad_a` - Invalid UTF-8 byte sequence terminated by NUL.
///
/// # Safety
///
/// `good_w` and `bad_w` must contain a trailing `0` code unit, and `bad_a` must end with a NUL byte so Win32 string readers remain within bounds.
unsafe fn cov_enum_media_more_data(
    good_w: &[u16],
    good_a: &CString,
    bad_w: &[u16; 2],
    bad_a: &[u8; 2],
) {
    use msi::execution::source_resiliency::*;
    std::hint::black_box((good_w, good_a, bad_w, bad_a));
    // SAFETY: Caller passes valid NUL-terminated / intentional bad-UTF test fixtures.
    unsafe {
        // EnumMediaDisks missing MORE_DATA
        {
            let mut cache_m = source_list_cache()
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let list_m = cache_m
                .entry("product_test_coverage_edge_cases".to_string())
                .or_default();
            list_m.sources.clear();
            list_m.sources.push(SourcePath::Media(MediaSource {
                base_path: std::path::PathBuf::from("C:\\media"),
                disk_id: Some(42),
                volume_label: Some("Label".to_string()),
                disk_prompt: Some("Prompt".to_string()),
            }));
        }

        let mut small_sz = 1u32;
        let mut sz = 100u32;
        let mut id = 0u32;
        let mut val_w = vec![0u16; 100];
        let mut val_a = vec![0u8; 100];
        let mut val_w2 = vec![0u16; 100];
        let mut buf_a2 = vec![0u8; 100];
        let mut sz2 = 100;
        MsiSourceListEnumMediaDisksW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            &raw mut id,
            val_w.as_mut_ptr(),
            &raw mut small_sz,
            val_w2.as_mut_ptr(),
            &raw mut sz2,
        );
        MsiSourceListEnumMediaDisksA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            &raw mut id,
            val_a.as_mut_ptr().cast(),
            &raw mut small_sz,
            buf_a2.as_mut_ptr().cast(),
            &raw mut sz2,
        );
        let mut small_sz2 = 1;
        MsiSourceListEnumMediaDisksW(
            good_w.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            &raw mut id,
            val_w.as_mut_ptr(),
            &raw mut sz,
            val_w2.as_mut_ptr(),
            &raw mut small_sz2,
        );
        MsiSourceListEnumMediaDisksA(
            good_a.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            &raw mut id,
            val_a.as_mut_ptr().cast(),
            &raw mut sz,
            buf_a2.as_mut_ptr().cast(),
            &raw mut small_sz2,
        );
    }
}

/// Runs the comprehensive source-list edge-case matrix sequentially.
#[test]
fn test_coverage_edge_cases() {
    let good_w: Vec<u16> = "product_test_coverage_edge_cases"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let good_a = CString::new("product_test_coverage_edge_cases").unwrap_or_default();
    let bad_w = [0xD800u16, 0];
    let bad_a = b"\xFF\x00";
    // SAFETY: Test arrays are stack/heap allocated with trailing NUL terminators.
    unsafe {
        cov_add_source_w(&good_w, &good_a, &bad_w, bad_a);
        cov_add_source_a_and_schemes(&good_w, &good_a, &bad_w, bad_a);
        cov_clear_and_add_media_w(&good_w, &good_a, &bad_w, bad_a);
        cov_add_media_a_and_ex(&good_w, &good_a, &bad_w, bad_a);
        cov_set_info_validation(&good_w, &good_a, &bad_w, bad_a);
        cov_get_info_and_unknown_product(&good_w, &good_a, &bad_w, bad_a);
        cov_enum_empty_and_network_w(&good_w, &good_a, &bad_w, bad_a);
        cov_enum_network_a_and_clear_disk(&good_w, &good_a, &bad_w, bad_a);
        cov_enum_media_more_data(&good_w, &good_a, &bad_w, bad_a);
    }
}
