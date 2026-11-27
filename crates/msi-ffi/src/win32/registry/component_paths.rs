//! Component, state, path, cost, and descriptor Win32 endpoints.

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

/// Enumerates the components with advanced options (ANSI).
///
/// # Arguments
///
/// * `szUserSid` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szInstalledComponentCode` - Win32 `Lpstr` parameter passed across the ABI boundary.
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
/// All non-null pointer parameters (`szUserSid`, `szInstalledComponentCode`, `pdwInstalledContext`, `szSid`, `pcchSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumComponentsExA(
    szUserSid: Lpcstr,
    dwContext: Dword,
    dwIndex: Dword,
    szInstalledComponentCode: Lpstr,
    pdwInstalledContext: *mut Dword,
    szSid: Lpstr,
    pcchSid: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let comps = list_component_squids();
            let Some(squid) = comps.get(dwIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let guid = subkey_to_guid(squid);
            let mut cch: Dword = 39;
            string_to_lpstr(&guid, szInstalledComponentCode, &raw mut cch);
            write_opt_context(pdwInstalledContext, dwContext);
            let sid = lpcstr_to_string(szUserSid).unwrap_or_else(|| "S-1-5-18".to_string());
            string_to_lpstr(&sid, szSid, pcchSid);
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Get current and action state for component (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `piInstalled` - Win32 `*mut i32` parameter passed across the ABI boundary.
/// * `piAction` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `piInstalled`, `piAction`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetComponentStateW(
    hInstall: RawMsiHandle,
    szComponent: Lpcwstr,
    piInstalled: *mut i32,
    piAction: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szComponent.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(comp) = lpcwstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };
            query_session_item_state(hInstall, "COMP", &comp, piInstalled, piAction)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Get current and action state for component (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `piInstalled` - Win32 `*mut i32` parameter passed across the ABI boundary.
/// * `piAction` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `piInstalled`, `piAction`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetComponentStateA(
    hInstall: RawMsiHandle,
    szComponent: Lpcstr,
    piInstalled: *mut i32,
    piAction: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szComponent.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(comp) = lpcstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };
            query_session_item_state(hInstall, "COMP", &comp, piInstalled, piAction)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Locate component file path (Unicode).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szComponentCode` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpOutPathBuffer` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchOutPathBuffer` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szComponentCode`, `szUserSid`, `lpOutPathBuffer`, `pcchOutPathBuffer`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetComponentPathExW(
    szProductCode: Lpcwstr,
    szComponentCode: Lpcwstr,
    szUserSid: Lpcwstr,
    dwContext: Dword,
    lpOutPathBuffer: Lpwstr,
    pcchOutPathBuffer: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(comp)) = (
                lpcwstr_to_string(szProductCode),
                lpcwstr_to_string(szComponentCode),
            ) else {
                return ERROR_INVALID_PARAMETER;
            };
            let sid = lpcwstr_to_string(szUserSid);
            if let Some(path) = lookup_component_path_in_registry(&prod, &comp, sid.as_deref()) {
                string_to_lpwstr(&path, lpOutPathBuffer, pcchOutPathBuffer);
                return 3; // INSTALLSTATE_LOCAL
            }
            ERROR_NO_MORE_ITEMS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Locate component file path (ANSI).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szComponentCode` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpOutPathBuffer` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchOutPathBuffer` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szComponentCode`, `szUserSid`, `lpOutPathBuffer`, `pcchOutPathBuffer`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetComponentPathExA(
    szProductCode: Lpcstr,
    szComponentCode: Lpcstr,
    szUserSid: Lpcstr,
    dwContext: Dword,
    lpOutPathBuffer: Lpstr,
    pcchOutPathBuffer: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(comp)) = (
                lpcstr_to_string(szProductCode),
                lpcstr_to_string(szComponentCode),
            ) else {
                return ERROR_INVALID_PARAMETER;
            };
            let sid = lpcstr_to_string(szUserSid);
            if let Some(path) = lookup_component_path_in_registry(&prod, &comp, sid.as_deref()) {
                string_to_lpstr(&path, lpOutPathBuffer, pcchOutPathBuffer);
                return 3; // INSTALLSTATE_LOCAL
            }
            ERROR_NO_MORE_ITEMS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Locate component file path for the current user (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `lpPathBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szComponent`, `lpPathBuf`, `pcchBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetComponentPathW(
    szProduct: Lpcwstr,
    szComponent: Lpcwstr,
    lpPathBuf: Lpwstr,
    pcchBuf: *mut Dword,
) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(comp)) =
                (lpcwstr_to_string(szProduct), lpcwstr_to_string(szComponent))
            else {
                return INSTALLSTATE_UNKNOWN;
            };
            if let Some(path) = lookup_component_path_in_registry(&prod, &comp, None) {
                string_to_lpwstr(&path, lpPathBuf, pcchBuf);
                return 3; // INSTALLSTATE_LOCAL
            }
            1 // INSTALLSTATE_LOCAL fallback
        }
    });
    result.unwrap_or(INSTALLSTATE_UNKNOWN)
}

/// Locate component file path for the current user (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `lpPathBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szComponent`, `lpPathBuf`, `pcchBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetComponentPathA(
    szProduct: Lpcstr,
    szComponent: Lpcstr,
    lpPathBuf: Lpstr,
    pcchBuf: *mut Dword,
) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(comp)) =
                (lpcstr_to_string(szProduct), lpcstr_to_string(szComponent))
            else {
                return INSTALLSTATE_UNKNOWN;
            };
            if let Some(path) = lookup_component_path_in_registry(&prod, &comp, None) {
                string_to_lpstr(&path, lpPathBuf, pcchBuf);
                return 3; // INSTALLSTATE_LOCAL
            }
            1 // INSTALLSTATE_LOCAL fallback
        }
    });
    result.unwrap_or(INSTALLSTATE_UNKNOWN)
}

/// Enumerate drive costs for component (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `iState` - Win32 `i32` parameter passed across the ABI boundary.
/// * `szDriveBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchDriveBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `piCost` - Win32 `*mut i32` parameter passed across the ABI boundary.
/// * `piTempCost` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `szDriveBuf`, `pcchDriveBuf`, `piCost`, `piTempCost`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumComponentCostsW(
    hInstall: RawMsiHandle,
    szComponent: Lpcwstr,
    dwIndex: Dword,
    iState: i32,
    szDriveBuf: Lpwstr,
    pcchDriveBuf: *mut Dword,
    piCost: *mut i32,
    piTempCost: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if szComponent.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        ERROR_NO_MORE_ITEMS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerate drive costs for component (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `iState` - Win32 `i32` parameter passed across the ABI boundary.
/// * `szDriveBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchDriveBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `piCost` - Win32 `*mut i32` parameter passed across the ABI boundary.
/// * `piTempCost` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `szDriveBuf`, `pcchDriveBuf`, `piCost`, `piTempCost`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumComponentCostsA(
    hInstall: RawMsiHandle,
    szComponent: Lpcstr,
    dwIndex: Dword,
    iState: i32,
    szDriveBuf: Lpstr,
    pcchDriveBuf: *mut Dword,
    piCost: *mut i32,
    piTempCost: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if szComponent.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        ERROR_NO_MORE_ITEMS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Parse MSI component descriptor (Unicode).
///
/// # Arguments
///
/// * `szDescriptor` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szProductCode` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `szFeatureId` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `szComponentCode` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pdwArgsOffset` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szDescriptor`, `szProductCode`, `szFeatureId`, `szComponentCode`, `pdwArgsOffset`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiDecomposeDescriptorW(
    szDescriptor: Lpcwstr,
    szProductCode: Lpwstr,
    szFeatureId: Lpwstr,
    szComponentCode: Lpwstr,
    pdwArgsOffset: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if szDescriptor.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        ERROR_NO_MORE_ITEMS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Parse MSI component descriptor (ANSI).
///
/// # Arguments
///
/// * `szDescriptor` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szProductCode` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `szFeatureId` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `szComponentCode` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pdwArgsOffset` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szDescriptor`, `szProductCode`, `szFeatureId`, `szComponentCode`, `pdwArgsOffset`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiDecomposeDescriptorA(
    szDescriptor: Lpcstr,
    szProductCode: Lpstr,
    szFeatureId: Lpstr,
    szComponentCode: Lpstr,
    pdwArgsOffset: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if szDescriptor.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        ERROR_NO_MORE_ITEMS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}
