//! Win32 registry enumeration and query unit tests (part 1.2).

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
use super::*;

use super::tests_1_1::*;

/// Exercises `MsiEnumClients*` and `MsiEnumComponentQualifiers*`.
///
/// # Safety
///
/// Invokes Win32 client and component-qualifier enumeration FFI functions with NUL-terminated GUID fixtures and bounded stack buffers.
unsafe fn pop_clients_and_qualifiers() {
    let f = PopRegFixture::new();
    let mut pbuf_w = [0u16; 64];
    let mut pbuf_a = [0i8; 64];
    let mut sbuf_w = [0u16; 64];
    let mut sbuf_a = [0i8; 64];
    let mut ctx_out: Dword = 0;
    let mut cch_w: Dword = 64;
    let mut cch_a: Dword = 64;
    let mut app_len_w: Dword = 64;
    let mut app_len_a: Dword = 64;
    let mut tprod_w = [0u16; 64];
    let mut tprod_a = [0i8; 64];
    std::hint::black_box((
        &f,
        &mut pbuf_w,
        &mut pbuf_a,
        &mut sbuf_w,
        &mut sbuf_a,
        &mut ctx_out,
        &mut cch_w,
        &mut cch_a,
        &mut app_len_w,
        &mut app_len_a,
        &mut tprod_w,
        &mut tprod_a,
    ));
    // SAFETY: Stack buffers and NUL-terminated GUID strings satisfy Win32 contracts.
    unsafe {
        // MsiEnumClients / Ex
        assert_eq!(
            MsiEnumClientsW(f.comp_w.as_ptr(), 0, pbuf_w.as_mut_ptr()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiEnumClientsA(f.comp_a.as_ptr(), 0, pbuf_a.as_mut_ptr()),
            ERROR_SUCCESS
        );
        cch_w = 64;
        assert_eq!(
            MsiEnumClientsExW(
                f.comp_w.as_ptr(),
                ptr::null(),
                0,
                0,
                pbuf_w.as_mut_ptr(),
                &raw mut ctx_out,
                sbuf_w.as_mut_ptr(),
                &raw mut cch_w
            ),
            ERROR_SUCCESS
        );
        cch_a = 64;
        assert_eq!(
            MsiEnumClientsExA(
                f.comp_a.as_ptr(),
                ptr::null(),
                0,
                0,
                pbuf_a.as_mut_ptr(),
                &raw mut ctx_out,
                sbuf_a.as_mut_ptr(),
                &raw mut cch_a
            ),
            ERROR_SUCCESS
        );

        // MsiEnumComponentQualifiers
        cch_w = 64;
        app_len_w = 64;
        assert_eq!(
            MsiEnumComponentQualifiersW(
                f.comp_w.as_ptr(),
                0,
                pbuf_w.as_mut_ptr(),
                &raw mut cch_w,
                sbuf_w.as_mut_ptr(),
                &raw mut app_len_w
            ),
            ERROR_SUCCESS
        );
        cch_a = 64;
        app_len_a = 64;
        assert_eq!(
            MsiEnumComponentQualifiersA(
                f.comp_a.as_ptr(),
                0,
                pbuf_a.as_mut_ptr(),
                &raw mut cch_a,
                sbuf_a.as_mut_ptr(),
                &raw mut app_len_a
            ),
            ERROR_SUCCESS
        );
    }
}

/// Exercises `MsiEnumPatches*` and `MsiEnumRelatedProducts*`.
///
/// # Safety
///
/// Invokes Win32 patch enumeration FFI endpoints with NUL-terminated GUID fixtures and `64`-element stack buffers.
unsafe fn pop_patches_and_related() {
    let f = PopRegFixture::new();
    let mut pbuf_w = [0u16; 64];
    let mut pbuf_a = [0i8; 64];
    let mut sbuf_w = [0u16; 64];
    let mut sbuf_a = [0i8; 64];
    let mut ctx_out: Dword = 0;
    let mut cch_w: Dword;
    let mut cch_a: Dword;
    let mut tprod_w: [u16; 64];
    let mut tprod_a: [i8; 64];
    // SAFETY: Stack buffers and NUL-terminated GUID strings satisfy Win32 contracts.
    unsafe {
        // MsiEnumPatches / Ex
        cch_w = 64;
        assert_eq!(
            MsiEnumPatchesW(
                f.prod_w.as_ptr(),
                0,
                pbuf_w.as_mut_ptr(),
                sbuf_w.as_mut_ptr(),
                &raw mut cch_w
            ),
            ERROR_SUCCESS
        );
        cch_a = 64;
        assert_eq!(
            MsiEnumPatchesA(
                f.prod_a.as_ptr(),
                0,
                pbuf_a.as_mut_ptr(),
                sbuf_a.as_mut_ptr(),
                &raw mut cch_a
            ),
            ERROR_SUCCESS
        );
        cch_w = 64;
        tprod_w = [0u16; 64];
        assert_eq!(resolve_user_sid(None), "S-1-5-18");
        assert_eq!(resolve_user_sid(Some("")), "S-1-5-18");
        assert_eq!(resolve_user_sid(Some("S-1-5-21")), "S-1-5-21");
        assert_eq!(subkey_to_guid("raw_not_squid"), "raw_not_squid");
        assert_eq!(
            MsiEnumPatchesExW(
                f.prod_w.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                pbuf_w.as_mut_ptr(),
                tprod_w.as_mut_ptr(),
                &raw mut ctx_out,
                sbuf_w.as_mut_ptr(),
                &raw mut cch_w
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiEnumPatchesExW(
                f.prod_w.as_ptr(),
                ptr::null(),
                4,
                0,
                0,
                pbuf_w.as_mut_ptr(),
                tprod_w.as_mut_ptr(),
                ptr::null_mut(),
                sbuf_w.as_mut_ptr(),
                &raw mut cch_w
            ),
            ERROR_SUCCESS
        );
        cch_a = 64;
        tprod_a = [0i8; 64];
        assert_eq!(
            MsiEnumPatchesExA(
                f.prod_a.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                pbuf_a.as_mut_ptr(),
                tprod_a.as_mut_ptr(),
                &raw mut ctx_out,
                sbuf_a.as_mut_ptr(),
                &raw mut cch_a
            ),
            ERROR_SUCCESS
        );
        pop_related_products();
    }
}

/// Exercises `MsiEnumRelatedProducts*` on populated upgrade codes.
///
/// # Safety
///
/// Invokes `MsiEnumRelatedProductsW` and `MsiEnumRelatedProductsA` with NUL-terminated upgrade-code GUIDs and `64`-element output buffers.
unsafe fn pop_related_products() {
    let f = PopRegFixture::new();
    let mut pbuf_w = [0u16; 64];
    let mut pbuf_a = [0i8; 64];
    // SAFETY: Stack buffers and NUL-terminated GUID strings satisfy Win32 contracts.
    unsafe {
        // MsiEnumRelatedProducts
        assert_eq!(
            MsiEnumRelatedProductsW(f.upg_w.as_ptr(), 0, 0, pbuf_w.as_mut_ptr()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiEnumRelatedProductsA(f.upg_a.as_ptr(), 0, 0, pbuf_a.as_mut_ptr()),
            ERROR_SUCCESS
        );
    }
}

/// Exercises `MsiGetComponentPath*`, `MsiGetUserInfo*`, and cleans up fixtures.
///
/// # Safety
///
/// Invokes Win32 component-path and patch-enumeration FFI functions with NUL-terminated GUID fixtures and `64`-element stack buffers.
unsafe fn pop_component_paths_user_info_and_cleanup() {
    let f = PopRegFixture::new();
    let mut pbuf_w = [0u16; 64];
    let mut pbuf_a = [0i8; 64];
    let mut sbuf_w = [0u16; 64];
    let mut sbuf_a = [0i8; 64];
    let mut ctx_out: Dword = 0;
    let mut cch_w: Dword = 64;
    let mut cch_a: Dword = 64;
    let mut app_len_w: Dword = 64;
    let mut app_len_a: Dword = 64;
    let mut tprod_w = [0u16; 64];
    let mut tprod_a = [0i8; 64];
    std::hint::black_box((
        &f,
        &mut pbuf_w,
        &mut pbuf_a,
        &mut sbuf_w,
        &mut sbuf_a,
        &mut ctx_out,
        &mut cch_w,
        &mut cch_a,
        &mut app_len_w,
        &mut app_len_a,
        &mut tprod_w,
        &mut tprod_a,
    ));
    // SAFETY: Stack buffers and NUL-terminated GUID strings satisfy Win32 contracts.
    unsafe {
        // MsiGetComponentPath / Ex
        cch_w = 64;
        assert_eq!(
            MsiGetComponentPathW(
                f.prod_w.as_ptr(),
                f.comp_w.as_ptr(),
                pbuf_w.as_mut_ptr(),
                &raw mut cch_w
            ),
            3
        );
        cch_a = 64;
        assert_eq!(
            MsiGetComponentPathA(
                f.prod_a.as_ptr(),
                f.comp_a.as_ptr(),
                pbuf_a.as_mut_ptr(),
                &raw mut cch_a
            ),
            3
        );
        cch_w = 64;
        assert_eq!(
            MsiGetComponentPathExW(
                f.prod_w.as_ptr(),
                f.comp_w.as_ptr(),
                ptr::null(),
                4,
                pbuf_w.as_mut_ptr(),
                &raw mut cch_w
            ),
            3
        );
        cch_a = 64;
        assert_eq!(
            MsiGetComponentPathExA(
                f.prod_a.as_ptr(),
                f.comp_a.as_ptr(),
                ptr::null(),
                4,
                pbuf_a.as_mut_ptr(),
                &raw mut cch_a
            ),
            3
        );

        crate::win32::registry_backend::with_registry(|reg| {
            reg.set_value(
                RegistryRoot::LocalMachine,
                &format!(r"{}\Patches\NO_TRANSFORMS_PATCH", f.hklm_prod_key),
                Some("Other"),
                RegistryValue::Sz("Val".to_string()),
            );
        });
        cch_w = 64;
        MsiEnumPatchesW(
            f.prod_w.as_ptr(),
            1,
            pbuf_w.as_mut_ptr(),
            sbuf_w.as_mut_ptr(),
            &raw mut cch_w,
        );
        pop_user_info_and_cleanup(&f);
    }
}

/// Exercises `MsiGetUserInfo*` and cleans up seeded registry fixtures.
///
/// # Arguments
///
/// * `f` - Populated registry fixture providing NUL-terminated product GUIDs and registry subtree paths.
///
/// # Safety
///
/// `f` must contain valid NUL-terminated UTF-16 and ANSI GUID strings for `MsiGetUserInfoW` and `MsiGetUserInfoA`.
unsafe fn pop_user_info_and_cleanup(f: &PopRegFixture) {
    let mut pbuf_w = [0u16; 64];
    let mut pbuf_a = [0i8; 64];
    let mut sbuf_w = [0u16; 64];
    let mut sbuf_a = [0i8; 64];
    let mut tprod_w = [0u16; 64];
    let mut tprod_a = [0i8; 64];
    let mut cch_w: Dword;
    let mut cch_a: Dword;
    let mut app_len_w: Dword;
    let mut app_len_a: Dword;
    // SAFETY: Stack buffers and NUL-terminated GUID strings satisfy Win32 contracts.
    unsafe {
        // MsiGetUserInfo
        cch_w = 64;
        app_len_w = 64;
        let mut serial_len_w: Dword = 64;
        assert_eq!(
            MsiGetUserInfoW(
                f.prod_w.as_ptr(),
                pbuf_w.as_mut_ptr(),
                &raw mut cch_w,
                sbuf_w.as_mut_ptr(),
                &raw mut app_len_w,
                tprod_w.as_mut_ptr(),
                &raw mut serial_len_w
            ),
            0
        );
        crate::win32::registry_backend::with_registry(|reg| {
            reg.delete_value(
                RegistryRoot::LocalMachine,
                &f.install_props_key,
                Some("RegOwner"),
            );
        });
        cch_a = 64;
        app_len_a = 64;
        let mut serial_len_a: Dword = 64;
        assert_eq!(
            MsiGetUserInfoA(
                f.prod_a.as_ptr(),
                pbuf_a.as_mut_ptr(),
                &raw mut cch_a,
                sbuf_a.as_mut_ptr(),
                &raw mut app_len_a,
                tprod_a.as_mut_ptr(),
                &raw mut serial_len_a
            ),
            0
        );

        pop_default_values_and_feature_nulls(f);

        crate::win32::registry_backend::with_registry(|reg| {
            reg.delete_subtree(RegistryRoot::LocalMachine, &f.hklm_prod_key);
            reg.delete_subtree(RegistryRoot::LocalMachine, &f.hklm_comp_key);
            reg.delete_subtree(RegistryRoot::ClassesRoot, &f.hkcr_prod_key);
            reg.delete_subtree(RegistryRoot::ClassesRoot, &f.hkcr_feat_key);
            reg.delete_subtree(RegistryRoot::ClassesRoot, &f.hkcr_qual_key);
            reg.delete_subtree(RegistryRoot::ClassesRoot, &f.hkcr_upg_key);
        });
    }
}

/// Exercises unnamed registry default values, non-zero context writes, feature null guards, and `Migrate10CachedPackagesA`.
///
/// # Arguments
///
/// * `f` - Populated registry fixture providing NUL-terminated product, component, and upgrade GUIDs.
///
/// # Safety
///
/// `f` must contain valid NUL-terminated UTF-16 and ANSI GUID strings matching the seeded registry keys.
unsafe fn pop_default_values_and_feature_nulls(f: &PopRegFixture) {
    let mut sbuf_w = [0u16; 64];
    let mut tprod_w = [0u16; 64];
    // SAFETY: Stack buffers and NUL-terminated GUID strings satisfy Win32 contracts.
    unsafe {
        crate::win32::registry_backend::with_registry(|reg| {
            reg.set_value(
                RegistryRoot::LocalMachine,
                &f.hklm_comp_key,
                None,
                RegistryValue::Sz("Unnamed".to_string()),
            );
            reg.set_value(
                RegistryRoot::ClassesRoot,
                &f.hkcr_upg_key,
                None,
                RegistryValue::Sz("Unnamed".to_string()),
            );
        });
        let mut ctx_out: Dword = 0;
        let mut sid_cch: Dword = 64;
        assert_eq!(
            MsiEnumProductsExW(
                f.prod_w.as_ptr(),
                ptr::null(),
                2,
                0,
                tprod_w.as_mut_ptr(),
                &raw mut ctx_out,
                sbuf_w.as_mut_ptr(),
                &raw mut sid_cch,
            ),
            0
        );
        assert_eq!(ctx_out, 2);

        let mut client_buf_w = [0_u16; 39];
        assert_eq!(
            MsiEnumClientsW(f.comp_w.as_ptr(), 0, client_buf_w.as_mut_ptr()),
            0
        );
        let mut rel_buf_w = [0_u16; 39];
        assert_eq!(
            MsiEnumRelatedProductsW(f.upg_w.as_ptr(), 0, 0, rel_buf_w.as_mut_ptr()),
            0
        );

        let h_feat_sess = alloc_handle(MsiObject::Database(MsiDatabaseHandle {
            inner: msi::wix::linker::LinkedDatabase::default(),
            state: 0,
        }));
        assert_eq!(
            MsiGetFeatureValidStatesW(h_feat_sess, f.prod_w.as_ptr(), ptr::null_mut()),
            259
        );
        assert_eq!(
            MsiGetFeatureValidStatesA(h_feat_sess, f.prod_a.as_ptr(), ptr::null_mut()),
            259
        );
        assert_eq!(
            MsiGetFeatureCostW(h_feat_sess, f.prod_w.as_ptr(), 0, 0, ptr::null_mut()),
            259
        );
        assert_eq!(
            MsiGetFeatureCostA(h_feat_sess, f.prod_a.as_ptr(), 0, 0, ptr::null_mut()),
            259
        );
        assert!(close_handle(h_feat_sess));

        assert_eq!(
            Migrate10CachedPackagesA(ptr::null(), ptr::null(), ptr::null(), 0),
            1605
        );
    }
}

/// Verifies all registry enumeration and lookup endpoints against populated HKLM/HKCR fixtures.
#[test]
fn test_registry_populated_enumeration() {
    // SAFETY: Sequential fixture seeding, querying, and cleanup.
    unsafe {
        pop_seed_registry();
        pop_enum_products_and_components();
        pop_features_and_product_info();
        pop_clients_and_qualifiers();
        pop_patches_and_related();
        pop_component_paths_user_info_and_cleanup();
    }
}
