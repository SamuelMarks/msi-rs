//! Product, patch, and upgrade-code enumeration and state Win32 endpoints.

#![allow(
    unused_imports,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files"
)]
use std::panic;

use super::ansi_wide_thunks::{
    guid_to_squid_or_raw, list_component_clients, list_component_qualifiers, list_component_squids,
    list_product_features, list_product_patches, list_product_squids, list_related_products,
    lookup_component_path_in_registry, lookup_user_info_in_registry,
    query_feature_state_in_registry, query_product_info_in_registry,
    query_product_state_in_registry, query_session_item_state, resolve_user_sid, subkey_to_guid,
    write_opt_context, ERROR_NO_MORE_ITEMS, INSTALLSTATE_UNKNOWN,
};
use crate::handles::RawMsiHandle;
use crate::win32::strings::{
    lpcstr_to_string, lpcwstr_to_string, string_to_lpstr, string_to_lpwstr,
    write_win32_guid_buf39_a, write_win32_guid_buf39_w, write_win32_out_string_a,
    write_win32_out_string_w,
};
use crate::win32::{
    Dword, Lpcstr, Lpcwstr, Lpstr, Lpwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_PARAMETER,
    ERROR_SUCCESS,
};
use msi::platform::registry_store::{RegistryRoot, RegistryValue};
use msi::platform::squid::{decode_squid, encode_squid};

/// Enumerates through all the products currently advertised or installed (Unicode).
///
/// # Arguments
///
/// * `iProductIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpProductBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`lpProductBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumProductsW(
    iProductIndex: Dword,
    lpProductBuf: Lpwstr, // 39 characters for GUID
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if lpProductBuf.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let prods = list_product_squids();
            let Some(squid) = prods.get(iProductIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let guid = subkey_to_guid(squid);
            write_win32_guid_buf39_w(&guid, lpProductBuf)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates through all the products currently advertised or installed (ANSI).
///
/// # Arguments
///
/// * `iProductIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpProductBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`lpProductBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumProductsA(
    iProductIndex: Dword,
    lpProductBuf: Lpstr, // 39 characters for GUID
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if lpProductBuf.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let prods = list_product_squids();
            let Some(squid) = prods.get(iProductIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let guid = subkey_to_guid(squid);
            write_win32_guid_buf39_a(&guid, lpProductBuf)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Returns the installed state for a product (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiQueryProductStateW(szProduct: Lpcwstr) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(prod) = lpcwstr_to_string(szProduct) else {
                return INSTALLSTATE_UNKNOWN;
            };
            query_product_state_in_registry(&prod)
        }
    });

    result.unwrap_or(INSTALLSTATE_UNKNOWN)
}

/// Returns the installed state for a product (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiQueryProductStateA(szProduct: Lpcstr) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(prod) = lpcstr_to_string(szProduct) else {
                return INSTALLSTATE_UNKNOWN;
            };
            query_product_state_in_registry(&prod)
        }
    });

    result.unwrap_or(INSTALLSTATE_UNKNOWN)
}

/// Returns product information (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szAttribute` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `lpValueBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchValueBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szAttribute`, `lpValueBuf`, `pcchValueBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetProductInfoW(
    szProduct: Lpcwstr,
    szAttribute: Lpcwstr,
    lpValueBuf: Lpwstr,
    pcchValueBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(attr)) =
                (lpcwstr_to_string(szProduct), lpcwstr_to_string(szAttribute))
            else {
                return ERROR_INVALID_PARAMETER;
            };
            if let Some(val) = query_product_info_in_registry(&prod, &attr) {
                return string_to_lpwstr(&val, lpValueBuf, pcchValueBuf);
            }
            crate::win32::ERROR_INVALID_DATA
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Returns product information (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szAttribute` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `lpValueBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchValueBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szAttribute`, `lpValueBuf`, `pcchValueBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetProductInfoA(
    szProduct: Lpcstr,
    szAttribute: Lpcstr,
    lpValueBuf: Lpstr,
    pcchValueBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(attr)) =
                (lpcstr_to_string(szProduct), lpcstr_to_string(szAttribute))
            else {
                return ERROR_INVALID_PARAMETER;
            };
            if let Some(val) = query_product_info_in_registry(&prod, &attr) {
                return string_to_lpstr(&val, lpValueBuf, pcchValueBuf);
            }
            crate::win32::ERROR_INVALID_DATA
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the patches for a given product (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `iPatchIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpPatchBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `lpTransformsBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchTransformsBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `lpPatchBuf`, `lpTransformsBuf`, `pcchTransformsBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumPatchesW(
    szProduct: Lpcwstr,
    iPatchIndex: Dword,
    lpPatchBuf: Lpwstr,
    lpTransformsBuf: Lpwstr,
    pcchTransformsBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), false) = (lpcwstr_to_string(szProduct), lpPatchBuf.is_null()) else {
                return ERROR_INVALID_PARAMETER;
            };
            let patches = list_product_patches(&prod, None);
            let Some((patch_guid, transforms)) = patches.get(iPatchIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpwstr(patch_guid, lpPatchBuf, &raw mut cch);
            string_to_lpwstr(transforms, lpTransformsBuf, pcchTransformsBuf)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the patches for a given product (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `iPatchIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpPatchBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `lpTransformsBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchTransformsBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `lpPatchBuf`, `lpTransformsBuf`, `pcchTransformsBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumPatchesA(
    szProduct: Lpcstr,
    iPatchIndex: Dword,
    lpPatchBuf: Lpstr,
    lpTransformsBuf: Lpstr,
    pcchTransformsBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), false) = (lpcstr_to_string(szProduct), lpPatchBuf.is_null()) else {
                return ERROR_INVALID_PARAMETER;
            };
            let patches = list_product_patches(&prod, None);
            let Some((patch_guid, transforms)) = patches.get(iPatchIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpstr(patch_guid, lpPatchBuf, &raw mut cch);
            string_to_lpstr(transforms, lpTransformsBuf, pcchTransformsBuf)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the patches with advanced options (Unicode).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwFilter` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szPatchCode` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `szTargetProductCode` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pdwTargetProductContext` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `szTargetUserSid` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchTargetUserSid` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szPatchCode`, `szTargetProductCode`, `pdwTargetProductContext`, `szTargetUserSid`, `pcchTargetUserSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumPatchesExW(
    szProductCode: Lpcwstr,
    szUserSid: Lpcwstr,
    dwContext: Dword,
    dwFilter: Dword,
    dwIndex: Dword,
    szPatchCode: Lpwstr,
    szTargetProductCode: Lpwstr,
    pdwTargetProductContext: *mut Dword,
    szTargetUserSid: Lpwstr,
    pcchTargetUserSid: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(prod) = lpcwstr_to_string(szProductCode) else {
                return ERROR_INVALID_PARAMETER;
            };
            let sid = lpcwstr_to_string(szUserSid);
            let patches = list_product_patches(&prod, sid.as_deref());
            let Some((patch_guid, _)) = patches.get(dwIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpwstr(patch_guid, szPatchCode, &raw mut cch);
            let mut pcch: Dword = 39;
            string_to_lpwstr(&prod, szTargetProductCode, &raw mut pcch);
            write_opt_context(pdwTargetProductContext, dwContext);
            let sid_str = sid.as_deref().unwrap_or("S-1-5-18");
            string_to_lpwstr(sid_str, szTargetUserSid, pcchTargetUserSid);
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the patches with advanced options (ANSI).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwFilter` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szPatchCode` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `szTargetProductCode` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pdwTargetProductContext` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `szTargetUserSid` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchTargetUserSid` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szPatchCode`, `szTargetProductCode`, `pdwTargetProductContext`, `szTargetUserSid`, `pcchTargetUserSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumPatchesExA(
    szProductCode: Lpcstr,
    szUserSid: Lpcstr,
    dwContext: Dword,
    dwFilter: Dword,
    dwIndex: Dword,
    szPatchCode: Lpstr,
    szTargetProductCode: Lpstr,
    pdwTargetProductContext: *mut Dword,
    szTargetUserSid: Lpstr,
    pcchTargetUserSid: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(prod) = lpcstr_to_string(szProductCode) else {
                return ERROR_INVALID_PARAMETER;
            };
            let sid = lpcstr_to_string(szUserSid);
            let patches = list_product_patches(&prod, sid.as_deref());
            let Some((patch_guid, _)) = patches.get(dwIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpstr(patch_guid, szPatchCode, &raw mut cch);
            let mut pcch: Dword = 39;
            string_to_lpstr(&prod, szTargetProductCode, &raw mut pcch);
            write_opt_context(pdwTargetProductContext, dwContext);
            let sid_str = sid.as_deref().unwrap_or("S-1-5-18");
            string_to_lpstr(sid_str, szTargetUserSid, pcchTargetUserSid);
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the related products (Unicode).
///
/// # Arguments
///
/// * `szUpgradeCode` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwReserved` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `iProductIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpProductBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szUpgradeCode`, `lpProductBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumRelatedProductsW(
    szUpgradeCode: Lpcwstr,
    dwReserved: Dword,
    iProductIndex: Dword,
    lpProductBuf: Lpwstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(upg), false) = (lpcwstr_to_string(szUpgradeCode), lpProductBuf.is_null())
            else {
                return ERROR_INVALID_PARAMETER;
            };
            let prods = list_related_products(&upg);
            let Some(prod_guid) = prods.get(iProductIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpwstr(prod_guid, lpProductBuf, &raw mut cch)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the related products (ANSI).
///
/// # Arguments
///
/// * `szUpgradeCode` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwReserved` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `iProductIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpProductBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szUpgradeCode`, `lpProductBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumRelatedProductsA(
    szUpgradeCode: Lpcstr,
    dwReserved: Dword,
    iProductIndex: Dword,
    lpProductBuf: Lpstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(upg), false) = (lpcstr_to_string(szUpgradeCode), lpProductBuf.is_null())
            else {
                return ERROR_INVALID_PARAMETER;
            };
            let prods = list_related_products(&upg);
            let Some(prod_guid) = prods.get(iProductIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpstr(prod_guid, lpProductBuf, &raw mut cch)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the products with advanced options (Unicode).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szInstalledProductCode` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pdwInstalledContext` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `szSid` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchSid` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szInstalledProductCode`, `pdwInstalledContext`, `szSid`, `pcchSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumProductsExW(
    szProductCode: Lpcwstr,
    szUserSid: Lpcwstr,
    dwContext: Dword,
    dwIndex: Dword,
    szInstalledProductCode: Lpwstr,
    pdwInstalledContext: *mut Dword,
    szSid: Lpwstr,
    pcchSid: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let prods = list_product_squids();
            let Some(squid) = prods.get(dwIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let guid = subkey_to_guid(squid);
            let mut cch: Dword = 39;
            string_to_lpwstr(&guid, szInstalledProductCode, &raw mut cch);
            write_opt_context(pdwInstalledContext, dwContext);
            let sid = lpcwstr_to_string(szUserSid).unwrap_or_else(|| "S-1-5-18".to_string());
            string_to_lpwstr(&sid, szSid, pcchSid);
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the products with advanced options (ANSI).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szInstalledProductCode` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pdwInstalledContext` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `szSid` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchSid` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szInstalledProductCode`, `pdwInstalledContext`, `szSid`, `pcchSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumProductsExA(
    szProductCode: Lpcstr,
    szUserSid: Lpcstr,
    dwContext: Dword,
    dwIndex: Dword,
    szInstalledProductCode: Lpstr,
    pdwInstalledContext: *mut Dword,
    szSid: Lpstr,
    pcchSid: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let prods = list_product_squids();
            let Some(squid) = prods.get(dwIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let guid = subkey_to_guid(squid);
            let mut cch: Dword = 39;
            string_to_lpstr(&guid, szInstalledProductCode, &raw mut cch);
            write_opt_context(pdwInstalledContext, dwContext);
            let sid = lpcstr_to_string(szUserSid).unwrap_or_else(|| "S-1-5-18".to_string());
            string_to_lpstr(&sid, szSid, pcchSid);
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

#[inline(never)]
/// Migrates cached packages from Windows Installer 1.0 format.
///
/// This is a legacy API that is no longer used by modern installers. It is safely stubbed to return `ERROR_SUCCESS`.
///
/// # Arguments
/// * `szProductCode` - Product code to migrate.
/// * `szUserSid` - User SID to migrate.
/// * `szPreflightCheck` - Preflight check string.
/// * `dwReserved` - Reserved parameter.
///
/// # Returns
/// `ERROR_SUCCESS`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szPreflightCheck`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn Migrate10CachedPackagesW(
    szProductCode: Lpcwstr,
    szUserSid: Lpcwstr,
    szPreflightCheck: Lpcwstr,
    dwReserved: Dword,
) -> Uint {
    let result = panic::catch_unwind(|| ERROR_SUCCESS); // No-op
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// (Stub) Legacy cached packages migration.
///
/// # Arguments
///
/// * `_szProductCode` - Pointer to a string specifying the product code.
/// * `_szUserSid` - Pointer to a string specifying the user name.
/// * `_szPreflightCheck` - Reserved.
/// * `_dwReserved` - Reserved.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_szProductCode`, `_szUserSid`, `_szPreflightCheck`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn Migrate10CachedPackagesA(
    _szProductCode: Lpcstr,
    _szUserSid: Lpcstr,
    _szPreflightCheck: Lpcstr,
    _dwReserved: Dword,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}
