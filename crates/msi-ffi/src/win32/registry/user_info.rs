//! Registered user metadata and PE file version query Win32 endpoints.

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

/// Extract PE file version (Unicode).
///
/// # Arguments
///
/// * `szFilePath` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szVersionPath` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchVersionPath` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `szLangPath` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchLangPath` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFilePath`, `szVersionPath`, `pcchVersionPath`, `szLangPath`, `pcchLangPath`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFileVersionW(
    szFilePath: Lpcwstr,
    szVersionPath: Lpwstr,
    pcchVersionPath: *mut Dword,
    szLangPath: Lpwstr,
    pcchLangPath: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(path) = lpcwstr_to_string(szFilePath) else {
                return ERROR_INVALID_PARAMETER;
            };
            if let Some((ver, lang)) = std::fs::read(&path)
                .ok()
                .and_then(|bytes| msi::wix::linker::inspect_pe_version(&bytes))
            {
                string_to_lpwstr(&ver, szVersionPath, pcchVersionPath);
                return string_to_lpwstr(&lang, szLangPath, pcchLangPath);
            }
            ERROR_NO_MORE_ITEMS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Extract PE file version (ANSI).
///
/// # Arguments
///
/// * `szFilePath` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szVersionPath` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchVersionPath` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `szLangPath` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchLangPath` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFilePath`, `szVersionPath`, `pcchVersionPath`, `szLangPath`, `pcchLangPath`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFileVersionA(
    szFilePath: Lpcstr,
    szVersionPath: Lpstr,
    pcchVersionPath: *mut Dword,
    szLangPath: Lpstr,
    pcchLangPath: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(path) = lpcstr_to_string(szFilePath) else {
                return ERROR_INVALID_PARAMETER;
            };
            if let Some((ver, lang)) = std::fs::read(&path)
                .ok()
                .and_then(|bytes| msi::wix::linker::inspect_pe_version(&bytes))
            {
                string_to_lpstr(&ver, szVersionPath, pcchVersionPath);
                return string_to_lpstr(&lang, szLangPath, pcchLangPath);
            }
            ERROR_NO_MORE_ITEMS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Obtains user information for a product (Unicode).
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
pub unsafe extern "system" fn MsiCollectUserInfoW(szProduct: Lpcwstr) -> Uint {
    let result = panic::catch_unwind(|| {
        if szProduct.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        ERROR_SUCCESS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Obtains user information for a product (ANSI).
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
pub unsafe extern "system" fn MsiCollectUserInfoA(szProduct: Lpcstr) -> Uint {
    let result = panic::catch_unwind(|| {
        if szProduct.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        ERROR_SUCCESS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieves registered user information (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `lpUserNameBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchUserNameBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `lpOrgNameBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchOrgNameBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `lpSerialBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchSerialBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `lpUserNameBuf`, `pcchUserNameBuf`, `lpOrgNameBuf`, `pcchOrgNameBuf`, `lpSerialBuf`, `pcchSerialBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetUserInfoW(
    szProduct: Lpcwstr,
    lpUserNameBuf: Lpwstr,
    pcchUserNameBuf: *mut Dword,
    lpOrgNameBuf: Lpwstr,
    pcchOrgNameBuf: *mut Dword,
    lpSerialBuf: Lpwstr,
    pcchSerialBuf: *mut Dword,
) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(prod) = lpcwstr_to_string(szProduct) else {
                return INSTALLSTATE_UNKNOWN;
            };
            if let Some((owner, org, serial)) = lookup_user_info_in_registry(&prod) {
                string_to_lpwstr(&owner, lpUserNameBuf, pcchUserNameBuf);
                string_to_lpwstr(&org, lpOrgNameBuf, pcchOrgNameBuf);
                string_to_lpwstr(&serial, lpSerialBuf, pcchSerialBuf);
                return 0; // USERINFOSTATE_PRESENT
            }
            INSTALLSTATE_UNKNOWN
        }
    });
    result.unwrap_or(INSTALLSTATE_UNKNOWN)
}

/// Retrieves registered user information (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `lpUserNameBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchUserNameBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `lpOrgNameBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchOrgNameBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `lpSerialBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchSerialBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `lpUserNameBuf`, `pcchUserNameBuf`, `lpOrgNameBuf`, `pcchOrgNameBuf`, `lpSerialBuf`, `pcchSerialBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetUserInfoA(
    szProduct: Lpcstr,
    lpUserNameBuf: Lpstr,
    pcchUserNameBuf: *mut Dword,
    lpOrgNameBuf: Lpstr,
    pcchOrgNameBuf: *mut Dword,
    lpSerialBuf: Lpstr,
    pcchSerialBuf: *mut Dword,
) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(prod) = lpcstr_to_string(szProduct) else {
                return INSTALLSTATE_UNKNOWN;
            };
            if let Some((owner, org, serial)) = lookup_user_info_in_registry(&prod) {
                string_to_lpstr(&owner, lpUserNameBuf, pcchUserNameBuf);
                string_to_lpstr(&org, lpOrgNameBuf, pcchOrgNameBuf);
                string_to_lpstr(&serial, lpSerialBuf, pcchSerialBuf);
                return 0; // USERINFOSTATE_PRESENT
            }
            INSTALLSTATE_UNKNOWN
        }
    });
    result.unwrap_or(INSTALLSTATE_UNKNOWN)
}
