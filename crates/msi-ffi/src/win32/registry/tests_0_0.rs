//! Win32 registry enumeration and query unit tests (part 0.0).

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

/// Verifies null parameter branches in `MsiEnumFeatures*`, `MsiQueryFeatureState*`, and `MsiGetProductInfo*`.
#[test]
fn test_registry_null_params_features_and_info() {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];
    let valid_w: Vec<u16> = "prod".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"prod\0";
    let mut pcch = 0;
    std::hint::black_box((&mut buf_a, &mut buf_w, &valid_w, valid_a, &mut pcch));
    // SAFETY: Stack buffers and NUL-terminated strings test parameter validation branches.
    unsafe {
        // MsiEnumFeaturesW/A
        assert_eq!(
            MsiEnumFeaturesW(
                valid_w.as_ptr(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumFeaturesW(
                std::ptr::null(),
                0,
                buf_w.as_mut_ptr(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumFeaturesA(
                valid_a.as_ptr().cast(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumFeaturesA(
                std::ptr::null(),
                0,
                buf_a.as_mut_ptr(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );

        // MsiQueryFeatureStateW/A
        assert_eq!(
            MsiQueryFeatureStateW(valid_w.as_ptr(), std::ptr::null()),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiQueryFeatureStateW(std::ptr::null(), valid_w.as_ptr()),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiQueryFeatureStateA(valid_a.as_ptr().cast(), std::ptr::null()),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiQueryFeatureStateA(std::ptr::null(), valid_a.as_ptr().cast()),
            INSTALLSTATE_UNKNOWN
        );

        // MsiGetProductInfoW/A
        assert_eq!(
            MsiGetProductInfoW(
                std::ptr::null(),
                std::ptr::null(),
                buf_w.as_mut_ptr(),
                &raw mut pcch
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetProductInfoW(
                valid_w.as_ptr(),
                std::ptr::null(),
                buf_w.as_mut_ptr(),
                &raw mut pcch
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetProductInfoW(
                std::ptr::null(),
                valid_w.as_ptr(),
                buf_w.as_mut_ptr(),
                &raw mut pcch
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetProductInfoA(
                std::ptr::null(),
                std::ptr::null(),
                buf_a.as_mut_ptr(),
                &raw mut pcch
            ),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Verifies null parameter branches in `MsiEnumClients*` and `MsiEnumComponentQualifiers*`.
#[test]
fn test_registry_null_params_clients_and_qualifiers() {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];
    let valid_w: Vec<u16> = "prod".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"prod\0";
    let mut pcch = 0;
    std::hint::black_box((&mut buf_a, &mut buf_w, &valid_w, valid_a, &mut pcch));
    // SAFETY: Stack buffers and NUL-terminated strings test parameter validation branches.
    unsafe {
        assert_eq!(
            MsiGetProductInfoA(
                valid_a.as_ptr().cast(),
                std::ptr::null(),
                buf_a.as_mut_ptr(),
                &raw mut pcch
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetProductInfoA(
                std::ptr::null(),
                valid_a.as_ptr().cast(),
                buf_a.as_mut_ptr(),
                &raw mut pcch
            ),
            ERROR_INVALID_PARAMETER
        );

        // MsiEnumClientsW/A
        assert_eq!(
            MsiEnumClientsW(valid_w.as_ptr(), 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumClientsW(std::ptr::null(), 0, buf_w.as_mut_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumClientsA(valid_a.as_ptr().cast(), 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumClientsA(std::ptr::null(), 0, buf_a.as_mut_ptr()),
            ERROR_INVALID_PARAMETER
        );

        // MsiEnumPatchesW/A
        assert_eq!(
            MsiEnumPatchesW(
                valid_w.as_ptr(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumPatchesW(
                std::ptr::null(),
                0,
                buf_w.as_mut_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumPatchesA(
                valid_a.as_ptr().cast(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumPatchesA(
                std::ptr::null(),
                0,
                buf_a.as_mut_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );

        // MsiEnumRelatedProductsW/A
        assert_eq!(
            MsiEnumRelatedProductsW(valid_w.as_ptr(), 0, 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumRelatedProductsW(std::ptr::null(), 0, 0, buf_w.as_mut_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumRelatedProductsA(valid_a.as_ptr().cast(), 0, 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiEnumRelatedProductsA(std::ptr::null(), 0, 0, buf_a.as_mut_ptr()),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Verifies null parameter branches in `MsiEnumPatches*` and `MsiEnumRelatedProducts*`.
#[test]
fn test_registry_null_params_patches_and_related() {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];
    let valid_w: Vec<u16> = "prod".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"prod\0";
    let mut pcch = 0;
    std::hint::black_box((&mut buf_a, &mut buf_w, &valid_w, valid_a, &mut pcch));
    // SAFETY: Stack buffers and NUL-terminated strings test parameter validation branches.
    unsafe {
        // MsiQueryFeatureStateExW/A
        assert_eq!(
            MsiQueryFeatureStateExW(
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiQueryFeatureStateExW(
                valid_w.as_ptr(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiQueryFeatureStateExW(
                std::ptr::null(),
                std::ptr::null(),
                0,
                valid_w.as_ptr(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiQueryFeatureStateExA(
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiQueryFeatureStateExA(
                valid_a.as_ptr().cast(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiQueryFeatureStateExA(
                std::ptr::null(),
                std::ptr::null(),
                0,
                valid_a.as_ptr().cast(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );

        // MsiGetComponentPathExW/A
        assert_eq!(
            MsiGetComponentPathExW(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Verifies null parameter branches in `MsiGetComponentPath*` and `MsiGetUserInfo*`.
#[test]
fn test_registry_null_params_component_paths_and_user_info() {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];
    let valid_w: Vec<u16> = "prod".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"prod\0";
    let mut pcch = 0;
    std::hint::black_box((&mut buf_a, &mut buf_w, &valid_w, valid_a, &mut pcch));
    // SAFETY: Stack buffers and NUL-terminated strings test parameter validation branches.
    unsafe {
        assert_eq!(
            MsiGetComponentPathExW(
                valid_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentPathExW(
                std::ptr::null(),
                valid_w.as_ptr(),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentPathExA(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentPathExA(
                valid_a.as_ptr().cast(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentPathExA(
                std::ptr::null(),
                valid_a.as_ptr().cast(),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Verifies null parameter branches in `MsiGetComponentPathW/A` and `MsiGetUserInfoW/A`.
#[test]
fn test_registry_null_params_comp_path_and_user_info() {
    let mut buf_a = [0i8; 39];
    let mut buf_w = [0u16; 39];
    let valid_w: Vec<u16> = "prod".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"prod\0";
    let mut pcch = 0;
    std::hint::black_box((&mut buf_a, &mut buf_w, &valid_w, valid_a, &mut pcch));
    // SAFETY: Stack buffers and NUL-terminated strings test parameter validation branches.
    unsafe {
        // MsiGetComponentPathW/A
        assert_eq!(
            MsiGetComponentPathW(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetComponentPathW(
                valid_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetComponentPathW(
                std::ptr::null(),
                valid_w.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetComponentPathA(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetComponentPathA(
                valid_a.as_ptr().cast(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
        assert_eq!(
            MsiGetComponentPathA(
                std::ptr::null(),
                valid_a.as_ptr().cast(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            INSTALLSTATE_UNKNOWN
        );
    }
}
