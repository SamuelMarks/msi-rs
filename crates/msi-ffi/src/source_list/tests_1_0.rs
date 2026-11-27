//! Source list FFI unit tests (part 1.0).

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

/// Verifies `AddSourceEx*`, `ClearAllEx*`, and `ClearSource*` extended endpoints.
#[test]
fn test_source_list_ex_add_and_clear() {
    // SAFETY: Stack buffers `dummy_w` and `dummy_a` are NUL-terminated; NULL pointers are rejected.
    unsafe {
        let dummy_w = [u16::from(b'B'), 0];
        let dummy_a = [i8::from_ne_bytes(*b"B"), 0];
        assert_eq!(
            MsiSourceListAddSourceExW(ptr::null(), ptr::null(), 0, 0, ptr::null(), 0),
            87
        );
        assert_eq!(
            MsiSourceListAddSourceExA(ptr::null(), ptr::null(), 0, 0, ptr::null(), 0),
            87
        );
        assert_eq!(
            MsiSourceListAddSourceExW(dummy_w.as_ptr(), ptr::null(), 0, 0, dummy_w.as_ptr(), 0),
            0
        );
        assert_eq!(
            MsiSourceListAddSourceExA(dummy_a.as_ptr(), ptr::null(), 0, 0, dummy_a.as_ptr(), 0),
            0
        );

        assert_eq!(MsiSourceListClearAllExW(ptr::null(), ptr::null(), 0, 0), 87);
        assert_eq!(MsiSourceListClearAllExA(ptr::null(), ptr::null(), 0, 0), 87);
        assert_eq!(
            MsiSourceListClearAllExW(dummy_w.as_ptr(), ptr::null(), 0, 0),
            0
        );
        assert_eq!(
            MsiSourceListClearAllExA(dummy_a.as_ptr(), ptr::null(), 0, 0),
            0
        );

        assert_eq!(
            MsiSourceListClearSourceW(ptr::null(), ptr::null(), 0, ptr::null()),
            87
        );
        assert_eq!(
            MsiSourceListClearSourceA(ptr::null(), ptr::null(), 0, ptr::null()),
            87
        );
        assert_eq!(
            MsiSourceListClearSourceW(dummy_w.as_ptr(), ptr::null(), 0, dummy_w.as_ptr()),
            0
        );
        assert_eq!(
            MsiSourceListClearSourceA(dummy_a.as_ptr(), ptr::null(), 0, dummy_a.as_ptr()),
            0
        );
    }
}

/// Verifies `EnumMediaDisks*` and `EnumSources*` extended endpoints.
#[test]
fn test_source_list_ex_enum_endpoints() {
    // SAFETY: Stack buffers `dummy_w` and `dummy_a` are NUL-terminated; NULL pointers are rejected.
    unsafe {
        let dummy_w = [u16::from(b'B'), 0];
        let dummy_a = [i8::from_ne_bytes(*b"B"), 0];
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
                dummy_w.as_ptr(),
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
            259
        );
        assert_eq!(
            MsiSourceListEnumMediaDisksA(
                dummy_a.as_ptr(),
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
            259
        );
    }
}

/// Verifies `EnumSources*` extended endpoints.
#[test]
fn test_source_list_ex_enum_sources() {
    // SAFETY: Stack buffers `dummy_w` and `dummy_a` are NUL-terminated; NULL pointers are rejected.
    unsafe {
        let dummy_w = [u16::from(b'B'), 0];
        let dummy_a = [i8::from_ne_bytes(*b"B"), 0];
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
                dummy_w.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            259
        );
        assert_eq!(
            MsiSourceListEnumSourcesA(
                dummy_a.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            259
        );
    }
}

/// Verifies `ForceResolution*` and `SetInfo*` extended endpoints.
#[test]
fn test_source_list_ex_resolution_and_set_info() {
    // SAFETY: Stack buffers `dummy_w` and `dummy_a` are NUL-terminated; NULL pointers are rejected.
    unsafe {
        let dummy_w = [u16::from(b'B'), 0];
        let dummy_a = [i8::from_ne_bytes(*b"B"), 0];
        assert_eq!(
            MsiSourceListForceResolutionW(ptr::null(), ptr::null(), 0),
            87
        );
        assert_eq!(
            MsiSourceListForceResolutionA(ptr::null(), ptr::null(), 0),
            87
        );
        assert_eq!(
            MsiSourceListForceResolutionW(dummy_w.as_ptr(), ptr::null(), 0),
            0
        );
        assert_eq!(
            MsiSourceListForceResolutionA(dummy_a.as_ptr(), ptr::null(), 0),
            0
        );

        assert_eq!(
            MsiSourceListSetInfoW(ptr::null(), ptr::null(), 0, 0, ptr::null(), ptr::null()),
            87
        );
        assert_eq!(
            MsiSourceListSetInfoA(ptr::null(), ptr::null(), 0, 0, ptr::null(), ptr::null()),
            87
        );
        assert_eq!(
            MsiSourceListSetInfoW(
                dummy_w.as_ptr(),
                ptr::null(),
                0,
                0,
                dummy_w.as_ptr(),
                dummy_w.as_ptr()
            ),
            0
        );
        assert_eq!(
            MsiSourceListSetInfoA(
                dummy_a.as_ptr(),
                ptr::null(),
                0,
                0,
                dummy_a.as_ptr(),
                dummy_a.as_ptr()
            ),
            0
        );
    }
}
