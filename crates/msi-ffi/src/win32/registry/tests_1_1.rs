//! Win32 registry enumeration and query unit tests (part 1.1).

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

/// Shared GUID, SQUID, registry-key, and string fixtures for populated registry tests.
pub(super) struct PopRegFixture {
    pub(super) prod_squid: String,
    pub(super) hklm_prod_key: String,
    pub(super) install_props_key: String,
    pub(super) hklm_feat_key: String,
    pub(super) hklm_patch_key: String,
    pub(super) hklm_comp_key: String,
    pub(super) hkcr_prod_key: String,
    pub(super) hkcr_feat_key: String,
    pub(super) hkcr_qual_key: String,
    pub(super) hkcr_upg_key: String,
    pub(super) prod_w: Vec<u16>,
    pub(super) prod_a: CString,
    pub(super) adv_prod_w: Vec<u16>,
    pub(super) adv_prod_a: CString,
    pub(super) comp_w: Vec<u16>,
    pub(super) comp_a: CString,
    pub(super) upg_w: Vec<u16>,
    pub(super) upg_a: CString,
}

impl PopRegFixture {
    /// Builds canonical GUIDs, SQUIDs, and registry paths for populated enumeration tests.
    pub(super) fn new() -> Self {
        let prod_guid = "{77777777-7777-7777-7777-777777777777}";
        let adv_prod_guid = "{77777777-7777-7777-7777-888888888888}";
        let comp_guid = "{88888888-8888-8888-8888-888888888888}";
        let patch_guid = "{99999999-9999-9999-9999-999999999999}";
        let upg_guid = "{AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA}";
        let prod_squid = encode_squid(prod_guid).unwrap_or_default();
        let adv_prod_squid = encode_squid(adv_prod_guid).unwrap_or_default();
        let comp_squid = encode_squid(comp_guid).unwrap_or_default();
        let patch_squid = encode_squid(patch_guid).unwrap_or_default();
        let upg_squid = encode_squid(upg_guid).unwrap_or_default();
        let hklm_prod_key = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_squid}"
        );
        Self {
            install_props_key: format!(r"{hklm_prod_key}\InstallProperties"),
            hklm_feat_key: format!(r"{hklm_prod_key}\Features"),
            hklm_patch_key: format!(r"{hklm_prod_key}\Patches\{patch_squid}"),
            hklm_comp_key: format!(
                r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Components\{comp_squid}"
            ),
            hkcr_prod_key: format!(r"Installer\Products\{adv_prod_squid}"),
            hkcr_feat_key: format!(r"Installer\Features\{adv_prod_squid}"),
            hkcr_qual_key: format!(r"Installer\Components\{comp_squid}"),
            hkcr_upg_key: format!(r"Installer\UpgradeCodes\{upg_squid}"),
            hklm_prod_key,
            prod_squid,
            prod_w: prod_guid.encode_utf16().chain(std::iter::once(0)).collect(),
            prod_a: CString::new(prod_guid).unwrap_or_default(),
            adv_prod_w: adv_prod_guid
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect(),
            adv_prod_a: CString::new(adv_prod_guid).unwrap_or_default(),
            comp_w: comp_guid.encode_utf16().chain(std::iter::once(0)).collect(),
            comp_a: CString::new(comp_guid).unwrap_or_default(),
            upg_w: upg_guid.encode_utf16().chain(std::iter::once(0)).collect(),
            upg_a: CString::new(upg_guid).unwrap_or_default(),
        }
    }
}

/// Seeds HKLM and HKCR installer registry fixtures.
pub(super) fn pop_seed_registry() {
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
    crate::win32::registry_backend::with_registry(|reg| {
        reg.set_value(
            RegistryRoot::LocalMachine,
            &f.install_props_key,
            Some("DisplayName"),
            RegistryValue::Sz("TestProduct".to_string()),
        );
        reg.set_value(
            RegistryRoot::LocalMachine,
            &f.install_props_key,
            Some("RegOwner"),
            RegistryValue::Sz("Jane Doe".to_string()),
        );
        reg.set_value(
            RegistryRoot::LocalMachine,
            &f.install_props_key,
            Some("RegCompany"),
            RegistryValue::Sz("Acme Corp".to_string()),
        );
        reg.set_value(
            RegistryRoot::LocalMachine,
            &f.install_props_key,
            Some("ProductID"),
            RegistryValue::Sz("12345-OEM".to_string()),
        );
        reg.set_value(
            RegistryRoot::LocalMachine,
            &f.hklm_feat_key,
            Some("MainFeature"),
            RegistryValue::Sz(String::new()),
        );
        reg.set_value(
            RegistryRoot::LocalMachine,
            &f.hklm_patch_key,
            Some("Transforms"),
            RegistryValue::Sz(":PatchTransform".to_string()),
        );
        reg.set_value(
            RegistryRoot::LocalMachine,
            &f.hklm_comp_key,
            Some(&f.prod_squid),
            RegistryValue::Sz("C:\\Program Files\\Test\\app.exe".to_string()),
        );
        reg.set_value(
            RegistryRoot::ClassesRoot,
            &f.hkcr_prod_key,
            Some("ProductName"),
            RegistryValue::Sz("AdvertisedProduct".to_string()),
        );
        reg.set_value(
            RegistryRoot::ClassesRoot,
            &f.hkcr_feat_key,
            Some("AdvFeature"),
            RegistryValue::Sz("RootFeature".to_string()),
        );
        reg.set_value(
            RegistryRoot::ClassesRoot,
            &f.hkcr_qual_key,
            Some("1033\\word.dot"),
            RegistryValue::Sz("WordTemplate".to_string()),
        );
        reg.set_value(
            RegistryRoot::ClassesRoot,
            &f.hkcr_upg_key,
            Some(&f.prod_squid),
            RegistryValue::Sz(String::new()),
        );
    });
}

/// Exercises `MsiEnumProducts*` and `MsiEnumComponents*` on populated keys.
///
/// # Safety
///
/// Invokes Win32 product and component enumeration FFI functions with stack-allocated output buffers of sufficient capacity (`64` code units).
pub(super) unsafe fn pop_enum_products_and_components() {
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
        // MsiEnumProducts / Ex
        assert_eq!(MsiEnumProductsW(0, pbuf_w.as_mut_ptr()), ERROR_SUCCESS);
        assert_eq!(MsiEnumProductsA(0, pbuf_a.as_mut_ptr()), ERROR_SUCCESS);
        cch_w = 64;
        assert_eq!(
            MsiEnumProductsExW(
                std::ptr::null(),
                std::ptr::null(),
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
            MsiEnumProductsExA(
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                pbuf_a.as_mut_ptr(),
                &raw mut ctx_out,
                sbuf_a.as_mut_ptr(),
                &raw mut cch_a
            ),
            ERROR_SUCCESS
        );

        // MsiEnumComponents / Ex
        assert_eq!(MsiEnumComponentsW(0, pbuf_w.as_mut_ptr()), ERROR_SUCCESS);
        assert_eq!(MsiEnumComponentsA(0, pbuf_a.as_mut_ptr()), ERROR_SUCCESS);
        cch_w = 64;
        assert_eq!(
            MsiEnumComponentsExW(
                std::ptr::null(),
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
            MsiEnumComponentsExA(
                std::ptr::null(),
                0,
                0,
                pbuf_a.as_mut_ptr(),
                &raw mut ctx_out,
                sbuf_a.as_mut_ptr(),
                &raw mut cch_a
            ),
            ERROR_SUCCESS
        );
    }
}

/// Exercises `MsiEnumFeatures*`, `MsiQueryFeatureState*`, and `MsiGetProductInfo*`.
///
/// # Safety
///
/// Invokes Win32 feature enumeration and product-state FFI functions with NUL-terminated GUID fixtures and `64`-element stack buffers.
pub(super) unsafe fn pop_features_and_product_info() {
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
        // MsiEnumFeatures
        assert_eq!(
            MsiEnumFeaturesW(
                f.prod_w.as_ptr(),
                0,
                pbuf_w.as_mut_ptr(),
                sbuf_w.as_mut_ptr()
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiEnumFeaturesA(
                f.adv_prod_a.as_ptr(),
                0,
                pbuf_a.as_mut_ptr(),
                sbuf_a.as_mut_ptr()
            ),
            ERROR_SUCCESS
        );

        // MsiQueryProductState & MsiQueryFeatureState / Ex
        assert_eq!(MsiQueryProductStateW(f.prod_w.as_ptr()), 5);
        assert_eq!(MsiQueryProductStateA(f.prod_a.as_ptr()), 5);
        assert_eq!(MsiQueryProductStateW(f.adv_prod_w.as_ptr()), 1);
        assert_eq!(MsiQueryProductStateA(f.adv_prod_a.as_ptr()), 1);
        pop_feature_state_and_info(&f);
    }
}

/// Exercises `MsiQueryFeatureState*` and `MsiGetProductInfo*` on populated keys.
///
/// # Arguments
///
/// * `f` - Populated registry fixture providing NUL-terminated wide and narrow product GUIDs.
///
/// # Safety
///
/// `f` must hold valid NUL-terminated UTF-16 and ANSI GUID strings matching the seeded registry keys.
unsafe fn pop_feature_state_and_info(f: &PopRegFixture) {
    let mut pbuf_w = [0u16; 64];
    let mut pbuf_a = [0i8; 64];
    let mut cch_w: Dword;
    let mut cch_a: Dword;
    // SAFETY: Stack buffers and NUL-terminated GUID strings satisfy Win32 contracts.
    unsafe {
        let main_feat_w: Vec<u16> = "MainFeature\0".encode_utf16().collect();
        let main_feat_a = CString::new("MainFeature").unwrap_or_default();
        let adv_feat_w: Vec<u16> = "AdvFeature\0".encode_utf16().collect();
        assert_eq!(
            MsiQueryFeatureStateW(f.prod_w.as_ptr(), main_feat_w.as_ptr()),
            3
        );
        assert_eq!(
            MsiQueryFeatureStateA(f.prod_a.as_ptr(), main_feat_a.as_ptr()),
            3
        );
        assert_eq!(
            MsiQueryFeatureStateW(f.adv_prod_w.as_ptr(), adv_feat_w.as_ptr()),
            1
        );
        let mut fstate_ex: Dword = 0;
        assert_eq!(
            MsiQueryFeatureStateExW(
                f.prod_w.as_ptr(),
                std::ptr::null(),
                4,
                main_feat_w.as_ptr(),
                &raw mut fstate_ex
            ),
            ERROR_SUCCESS
        );
        assert_eq!(fstate_ex, 3);
        assert_eq!(
            MsiQueryFeatureStateExA(
                f.prod_a.as_ptr(),
                std::ptr::null(),
                4,
                main_feat_a.as_ptr(),
                &raw mut fstate_ex
            ),
            ERROR_SUCCESS
        );

        // MsiGetProductInfo
        let dname_w: Vec<u16> = "DisplayName\0".encode_utf16().collect();
        let pname_a = CString::new("ProductName").unwrap_or_default();
        cch_w = 64;
        assert_eq!(
            MsiGetProductInfoW(
                f.prod_w.as_ptr(),
                dname_w.as_ptr(),
                pbuf_w.as_mut_ptr(),
                &raw mut cch_w
            ),
            ERROR_SUCCESS
        );
        cch_a = 64;
        assert_eq!(
            MsiGetProductInfoA(
                f.adv_prod_a.as_ptr(),
                pname_a.as_ptr(),
                pbuf_a.as_mut_ptr(),
                &raw mut cch_a
            ),
            ERROR_SUCCESS
        );
    }
}
