//! Win32 registry enumeration and query unit tests (part 0.1).

#![allow(
    unused_imports,
    clippy::wildcard_imports,
    clippy::similar_names,
    clippy::as_underscore,
    clippy::as_pointer_underscore,
    clippy::ptr_as_ptr,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files; Split submodule or test module imports sibling/parent FFI definitions via wildcard; Paired domain identifiers (such as ANSI/Wide, source/target, or x/y coordinates) intentionally mirror each other; Intentional clippy::as_underscore allowance for domain/ABI compatibility; Intentional clippy::as_pointer_underscore allowance for domain/ABI compatibility; Intentional clippy::ptr_as_ptr allowance for domain/ABI compatibility"
)]
use crate::handles::{alloc_handle, close_handle, MsiObject, RawMsiHandle};
use crate::types::MsiDatabaseHandle;
use crate::win32::{
    Dword, Lpcstr, Lpcwstr, Lpstr, Lpwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_HANDLE,
    ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_SUCCESS,
};
use msi::platform::registry_store::{RegistryRoot, RegistryValue};
use msi::platform::squid::{decode_squid, encode_squid};
use std::ffi::CString;
use std::ptr;

use super::ansi_wide_thunks::*;
use super::test_helpers_0::*;
use super::*;

use crate::locator::{MsiGetShortcutTargetA, MsiGetShortcutTargetW};

/// Exercises `MsiEnumProducts*`, `MsiQueryProductState*`, and `MsiQueryFeatureState*` guards.
fn assert_registry_product_and_feature_state_guards(valid_w: &[u16], valid_a_ptr: *const i8) {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];
    let feat_w: Vec<u16> = "feat".encode_utf16().chain(std::iter::once(0)).collect();
    let feat_a = b"feat\0";
    let feat_a_ptr = feat_a.as_ptr().cast::<i8>();

    // SAFETY: Null pointers and valid NUL-terminated buffers passed to FFI entry points.
    unsafe {
        assert_eq!(
            MsiEnumProductsW(0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumProductsA(0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(MsiEnumProductsW(0, buf_w.as_mut_ptr()), ERROR_NO_MORE_ITEMS);
        assert_eq!(MsiEnumProductsA(0, buf_a.as_mut_ptr()), ERROR_NO_MORE_ITEMS);

        assert_eq!(MsiQueryProductStateW(ptr::null()), INSTALLSTATE_UNKNOWN);
        assert_eq!(MsiQueryProductStateA(ptr::null()), INSTALLSTATE_UNKNOWN);
        assert_eq!(
            MsiQueryProductStateW(valid_w.as_ptr()),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(MsiQueryProductStateA(valid_a_ptr), INSTALLSTATE_UNKNOWN);

        assert_eq!(
            MsiQueryFeatureStateW(ptr::null(), ptr::null()),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiQueryFeatureStateW(valid_w.as_ptr(), feat_w.as_ptr()),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiQueryFeatureStateA(valid_a_ptr, feat_a_ptr),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiQueryFeatureStateA(ptr::null(), feat_a_ptr),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiQueryFeatureStateA(valid_a_ptr, ptr::null()),
            INSTALLSTATE_UNKNOWN
        );
    }
}

/// Exercises `MsiGetProductInfo*`, `MsiEnumFeatures*`, and `MsiEnumComponents*` guards.
fn assert_registry_product_info_and_feature_enums(valid_w: &[u16], valid_a_ptr: *const i8) {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];
    let feat_w: Vec<u16> = "feat".encode_utf16().chain(std::iter::once(0)).collect();
    let feat_a = b"feat\0";
    let feat_a_ptr = feat_a.as_ptr().cast::<i8>();
    let mut pcch = 0;

    // SAFETY: Null pointers and valid NUL-terminated buffers passed to FFI entry points.
    unsafe {
        assert_eq!(
            MsiGetProductInfoW(ptr::null(), ptr::null(), ptr::null_mut(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetProductInfoW(
                valid_w.as_ptr(),
                feat_w.as_ptr(),
                buf_w.as_mut_ptr(),
                &raw mut pcch
            ),
            crate::win32::ERROR_INVALID_DATA
        );
        assert_eq!(
            MsiGetProductInfoA(valid_a_ptr, feat_a_ptr, buf_a.as_mut_ptr(), &raw mut pcch),
            crate::win32::ERROR_INVALID_DATA
        );
        assert_eq!(
            MsiGetProductInfoA(ptr::null(), feat_a_ptr, buf_a.as_mut_ptr(), &raw mut pcch),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetProductInfoA(valid_a_ptr, ptr::null(), buf_a.as_mut_ptr(), &raw mut pcch),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiEnumFeaturesW(valid_w.as_ptr(), 0, buf_w.as_mut_ptr(), ptr::null_mut()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumFeaturesA(valid_a_ptr, 0, buf_a.as_mut_ptr(), ptr::null_mut()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumFeaturesW(ptr::null(), 0, buf_w.as_mut_ptr(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumFeaturesW(valid_w.as_ptr(), 0, ptr::null_mut(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumFeaturesA(ptr::null(), 0, buf_a.as_mut_ptr(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumFeaturesA(valid_a_ptr, 0, ptr::null_mut(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiEnumComponentsW(0, buf_w.as_mut_ptr()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumComponentsA(0, buf_a.as_mut_ptr()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumComponentsW(0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumComponentsA(0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Exercises `MsiEnumPatches*` and `MsiEnumRelatedProducts*` null guards.
fn assert_registry_patches_and_related_nulls(valid_w: &[u16], valid_a_ptr: *const i8) {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];
    // SAFETY: Null pointers and valid NUL-terminated buffers passed to FFI entry points.
    unsafe {
        for (pw, pa) in [(ptr::null(), ptr::null()), (valid_w.as_ptr(), valid_a_ptr)] {
            assert_eq!(
                MsiEnumPatchesW(pw, 0, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiEnumPatchesA(pa, 0, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
        }
        assert_eq!(
            MsiEnumPatchesExW(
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
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumPatchesExA(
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
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumRelatedProductsW(ptr::null(), 0, 0, buf_w.as_mut_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumRelatedProductsA(ptr::null(), 0, 0, buf_a.as_mut_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumRelatedProductsW(valid_w.as_ptr(), 0, 0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumRelatedProductsA(valid_a_ptr, 0, 0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Exercises `MsiEnumClients*`, `MsiEnumComponentQualifiers*`, `MsiEnumPatches*`, and `MsiEnumRelatedProducts*` null guards.
fn assert_registry_clients_patches_and_related_nulls(valid_w: &[u16], valid_a_ptr: *const i8) {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];

    // SAFETY: Null pointers and valid NUL-terminated buffers passed to FFI entry points.
    unsafe {
        assert_eq!(
            MsiEnumClientsW(ptr::null(), 0, buf_w.as_mut_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumClientsA(ptr::null(), 0, buf_a.as_mut_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumClientsW(valid_w.as_ptr(), 0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumClientsA(valid_a_ptr, 0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumClientsExW(
                ptr::null(),
                ptr::null(),
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumClientsExA(
                ptr::null(),
                ptr::null(),
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumComponentQualifiersW(
                ptr::null(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumComponentQualifiersA(
                ptr::null(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
    }
    assert_registry_patches_and_related_nulls(valid_w, valid_a_ptr);
}

/// Exercises shortcut, descriptor, and file-version null guards.
fn assert_registry_shortcut_descriptor_and_version_nulls() {
    // SAFETY: Null pointers passed to FFI entry points are rejected with `ERROR_INVALID_PARAMETER`.
    unsafe {
        assert_eq!(
            MsiGetShortcutTargetW(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetShortcutTargetA(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiDecomposeDescriptorW(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiDecomposeDescriptorA(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFileVersionW(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFileVersionA(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Exercises feature valid-state, cost, shortcut, descriptor, and file-version null guards.
fn assert_registry_cost_shortcut_and_version_nulls() {
    // SAFETY: Null pointers passed to FFI entry points are rejected with `ERROR_INVALID_PARAMETER`.
    unsafe {
        assert_eq!(
            MsiGetFeatureValidStatesW(RawMsiHandle::NULL, ptr::null(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFeatureValidStatesA(RawMsiHandle::NULL, ptr::null(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFeatureCostW(RawMsiHandle::NULL, ptr::null(), 0, 0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFeatureCostA(RawMsiHandle::NULL, ptr::null(), 0, 0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumComponentCostsW(
                RawMsiHandle::NULL,
                ptr::null(),
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumComponentCostsA(
                RawMsiHandle::NULL,
                ptr::null(),
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
    }
    assert_registry_shortcut_descriptor_and_version_nulls();
}

/// Exercises `MsiGetComponentPath*` and `MsiGetComponentPathEx*` null and unpopulated guards.
fn assert_registry_component_path_guards(valid_w: &[u16], valid_a_ptr: *const i8) {
    // SAFETY: Null pointers and valid NUL-terminated buffers passed to FFI entry points.
    unsafe {
        assert_eq!(
            MsiGetComponentPathExW(
                ptr::null(),
                ptr::null(),
                ptr::null(),
                0,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentPathExA(
                ptr::null(),
                ptr::null(),
                ptr::null(),
                0,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentPathExW(
                valid_w.as_ptr(),
                valid_w.as_ptr(),
                ptr::null(),
                0,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetComponentPathExA(
                valid_a_ptr,
                valid_a_ptr,
                ptr::null(),
                0,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetComponentPathW(ptr::null(), ptr::null(), ptr::null_mut(), ptr::null_mut()),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetComponentPathA(ptr::null(), ptr::null(), ptr::null_mut(), ptr::null_mut()),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetComponentPathW(
                valid_w.as_ptr(),
                valid_w.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            1
        );
        assert_eq!(
            MsiGetComponentPathA(valid_a_ptr, valid_a_ptr, ptr::null_mut(), ptr::null_mut()),
            1
        );
    }
}

/// Exercises component-state, feature-state, component-path, cost, shortcut, and file-version null guards.
fn assert_registry_component_cost_and_descriptor_nulls(valid_w: &[u16], valid_a_ptr: *const i8) {
    // SAFETY: Null pointers passed to FFI entry points are rejected with `ERROR_INVALID_PARAMETER`.
    unsafe {
        assert_eq!(
            MsiQueryFeatureStateExW(ptr::null(), ptr::null(), 0, ptr::null(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiQueryFeatureStateExA(ptr::null(), ptr::null(), 0, ptr::null(), ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentStateW(
                RawMsiHandle::NULL,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentStateA(
                RawMsiHandle::NULL,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFeatureStateW(
                RawMsiHandle::NULL,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFeatureStateA(
                RawMsiHandle::NULL,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
    }
    assert_registry_component_path_guards(valid_w, valid_a_ptr);
    assert_registry_cost_shortcut_and_version_nulls();
}

/// Exercises wide `MsiEnum*ExW` `ERROR_NO_MORE_ITEMS` across null and stack output buffers.
fn assert_registry_wide_ex_no_more_items(valid_w: &[u16]) {
    let mut buf_w = [0_u16; 39];
    // SAFETY: Valid NUL-terminated UTF-16 buffer and 39-element output buffer passed to FFI functions.
    unsafe {
        for out_w in [ptr::null_mut(), buf_w.as_mut_ptr()] {
            assert_eq!(
                MsiEnumClientsExW(
                    valid_w.as_ptr(),
                    ptr::null(),
                    0,
                    0,
                    out_w,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumComponentCostsW(
                    RawMsiHandle::NULL,
                    valid_w.as_ptr(),
                    0,
                    0,
                    out_w,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumComponentQualifiersW(
                    valid_w.as_ptr(),
                    0,
                    out_w,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumComponentsExW(
                    ptr::null(),
                    0,
                    0,
                    out_w,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumPatchesExW(
                    valid_w.as_ptr(),
                    ptr::null(),
                    0,
                    0,
                    0,
                    out_w,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumProductsExW(
                    ptr::null(),
                    ptr::null(),
                    0,
                    0,
                    out_w,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
        }
    }
}

/// Exercises legacy `MsiGetFileVersion*`, `MsiEnumClients*`, `MsiEnumPatches*`, and `MsiEnumRelatedProducts*` `ERROR_NO_MORE_ITEMS`.
fn assert_registry_legacy_no_more_items(valid_w: &[u16], valid_a_ptr: *const i8) {
    let mut buf_w = [0_u16; 39];
    let mut buf_a = [0_i8; 39];
    // SAFETY: Valid NUL-terminated UTF-16/ANSI buffers and 39-element output buffers passed to FFI functions.
    unsafe {
        assert_eq!(
            MsiGetFileVersionW(
                valid_w.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetFileVersionA(
                valid_a_ptr,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumClientsW(valid_w.as_ptr(), 0, buf_w.as_mut_ptr()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumClientsA(valid_a_ptr, 0, buf_a.as_mut_ptr()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumPatchesW(
                valid_w.as_ptr(),
                0,
                buf_w.as_mut_ptr(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumPatchesA(
                valid_a_ptr,
                0,
                buf_a.as_mut_ptr(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumRelatedProductsW(valid_w.as_ptr(), 0, 0, buf_w.as_mut_ptr()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiEnumRelatedProductsA(valid_a_ptr, 0, 0, buf_a.as_mut_ptr()),
            ERROR_NO_MORE_ITEMS
        );
    }
}

/// Exercises ANSI `MsiEnum*ExA` and legacy `MsiEnum*` `ERROR_NO_MORE_ITEMS` on empty registry state.
fn assert_registry_ansi_ex_and_legacy_no_more_items(valid_w: &[u16], valid_a_ptr: *const i8) {
    let mut buf_a = [0_i8; 39];
    // SAFETY: Valid NUL-terminated ANSI buffer and 39-element output buffer passed to FFI functions.
    unsafe {
        for out_a in [ptr::null_mut(), buf_a.as_mut_ptr()] {
            assert_eq!(
                MsiEnumClientsExA(
                    valid_a_ptr,
                    ptr::null(),
                    0,
                    0,
                    out_a,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumComponentCostsA(
                    RawMsiHandle::NULL,
                    valid_a_ptr,
                    0,
                    0,
                    out_a,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumComponentQualifiersA(
                    valid_a_ptr,
                    0,
                    out_a,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumComponentsExA(
                    ptr::null(),
                    0,
                    0,
                    out_a,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumPatchesExA(
                    valid_a_ptr,
                    ptr::null(),
                    0,
                    0,
                    0,
                    out_a,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiEnumProductsExA(
                    ptr::null(),
                    ptr::null(),
                    0,
                    0,
                    out_a,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_NO_MORE_ITEMS
            );
        }
    }
    assert_registry_legacy_no_more_items(valid_w, valid_a_ptr);
}

/// Exercises `MsiCollectUserInfo*`, `MsiGetUserInfo*`, and `Migrate10CachedPackagesW` stubs.
fn assert_registry_user_info_and_migration(valid_w: &[u16], valid_a_ptr: *const i8) {
    // SAFETY: Valid NUL-terminated UTF-16/ANSI inputs and null output pointers passed to FFI functions.
    unsafe {
        assert_eq!(MsiCollectUserInfoW(ptr::null()), ERROR_INVALID_PARAMETER);
        assert_eq!(MsiCollectUserInfoA(ptr::null()), ERROR_INVALID_PARAMETER);
        assert_eq!(MsiCollectUserInfoW(valid_w.as_ptr()), ERROR_SUCCESS);
        assert_eq!(MsiCollectUserInfoA(valid_a_ptr), ERROR_SUCCESS);

        assert_eq!(
            MsiGetUserInfoW(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetUserInfoA(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetUserInfoW(
                valid_w.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetUserInfoA(
                valid_a_ptr,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );

        assert_eq!(
            Migrate10CachedPackagesW(ptr::null(), ptr::null(), ptr::null(), 0),
            ERROR_SUCCESS
        );
    }
}

/// Tests Win32 registry enumeration, state query, user info, and migration FFI exports.
#[test]
fn test_registry_stubs() {
    let valid_w: Vec<u16> = "prod".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"prod\0";
    let valid_a_ptr = valid_a.as_ptr().cast::<i8>();

    assert_registry_product_and_feature_state_guards(&valid_w, valid_a_ptr);
    assert_registry_product_info_and_feature_enums(&valid_w, valid_a_ptr);
    assert_registry_clients_patches_and_related_nulls(&valid_w, valid_a_ptr);
    assert_registry_component_cost_and_descriptor_nulls(&valid_w, valid_a_ptr);
    assert_registry_wide_ex_no_more_items(&valid_w);
    assert_registry_ansi_ex_and_legacy_no_more_items(&valid_w, valid_a_ptr);

    // SAFETY: Valid NUL-terminated UTF-16/ANSI inputs and null output pointers passed to FFI functions.
    unsafe {
        assert_eq!(
            MsiQueryFeatureStateExW(
                valid_w.as_ptr(),
                ptr::null(),
                0,
                valid_w.as_ptr(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiQueryFeatureStateExA(valid_a_ptr, ptr::null(), 0, valid_a_ptr, ptr::null_mut()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetComponentStateW(
                RawMsiHandle::NULL,
                valid_w.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetComponentStateA(
                RawMsiHandle::NULL,
                valid_a_ptr,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetFeatureStateW(
                RawMsiHandle::NULL,
                valid_w.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetFeatureStateA(
                RawMsiHandle::NULL,
                valid_a_ptr,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetFeatureValidStatesW(RawMsiHandle::NULL, valid_w.as_ptr(), ptr::null_mut()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetFeatureValidStatesA(RawMsiHandle::NULL, valid_a_ptr, ptr::null_mut()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetFeatureCostW(RawMsiHandle::NULL, valid_w.as_ptr(), 0, 0, ptr::null_mut()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiGetFeatureCostA(RawMsiHandle::NULL, valid_a_ptr, 0, 0, ptr::null_mut()),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiDecomposeDescriptorW(
                valid_w.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiDecomposeDescriptorA(
                valid_a_ptr,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            ERROR_NO_MORE_ITEMS
        );
    }

    assert_registry_user_info_and_migration(&valid_w, valid_a_ptr);
}
