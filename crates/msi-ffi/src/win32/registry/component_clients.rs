//! Component, client, qualifier, path, cost, and descriptor Win32 endpoints.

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

/// Enumerates the installed components (Unicode).
///
/// # Arguments
///
/// * `iComponentIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpComponentBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`lpComponentBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumComponentsW(
    iComponentIndex: Dword,
    lpComponentBuf: Lpwstr, // 39 chars GUID
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if lpComponentBuf.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let comps = list_component_squids();
            let Some(squid) = comps.get(iComponentIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let guid = subkey_to_guid(squid);
            write_win32_guid_buf39_w(&guid, lpComponentBuf)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the installed components (ANSI).
///
/// # Arguments
///
/// * `iComponentIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpComponentBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`lpComponentBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumComponentsA(
    iComponentIndex: Dword,
    lpComponentBuf: Lpstr, // 39 chars GUID
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if lpComponentBuf.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let comps = list_component_squids();
            let Some(squid) = comps.get(iComponentIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let guid = subkey_to_guid(squid);
            write_win32_guid_buf39_a(&guid, lpComponentBuf)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the clients for a given component (Unicode).
///
/// # Arguments
///
/// * `szComponent` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `iProductIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpProductBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `lpProductBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumClientsW(
    szComponent: Lpcwstr,
    iProductIndex: Dword,
    lpProductBuf: Lpwstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(comp), false) = (lpcwstr_to_string(szComponent), lpProductBuf.is_null())
            else {
                return ERROR_INVALID_PARAMETER;
            };
            let clients = list_component_clients(&comp, None);
            let Some(prod_guid) = clients.get(iProductIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpwstr(prod_guid, lpProductBuf, &raw mut cch)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the clients for a given component (ANSI).
///
/// # Arguments
///
/// * `szComponent` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `iProductIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpProductBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `lpProductBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumClientsA(
    szComponent: Lpcstr,
    iProductIndex: Dword,
    lpProductBuf: Lpstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(comp), false) = (lpcstr_to_string(szComponent), lpProductBuf.is_null())
            else {
                return ERROR_INVALID_PARAMETER;
            };
            let clients = list_component_clients(&comp, None);
            let Some(prod_guid) = clients.get(iProductIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpstr(prod_guid, lpProductBuf, &raw mut cch)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the clients for a given component with advanced options (Unicode).
///
/// # Arguments
///
/// * `szComponent` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwProductIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szProductBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pdwContext` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `szSidBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchSidBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `szUserSid`, `szProductBuf`, `pdwContext`, `szSidBuf`, `pcchSidBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumClientsExW(
    szComponent: Lpcwstr,
    szUserSid: Lpcwstr,
    dwContext: Dword,
    dwProductIndex: Dword,
    szProductBuf: Lpwstr,
    pdwContext: *mut Dword,
    szSidBuf: Lpwstr,
    pcchSidBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(comp) = lpcwstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };
            let sid = lpcwstr_to_string(szUserSid);
            let clients = list_component_clients(&comp, sid.as_deref());
            let Some(prod_guid) = clients.get(dwProductIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpwstr(prod_guid, szProductBuf, &raw mut cch);
            write_opt_context(pdwContext, dwContext);
            let sid_str = sid.as_deref().unwrap_or("S-1-5-18");
            string_to_lpwstr(sid_str, szSidBuf, pcchSidBuf);
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the clients for a given component with advanced options (ANSI).
///
/// # Arguments
///
/// * `szComponent` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwProductIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szProductBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pdwContext` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `szSidBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchSidBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `szUserSid`, `szProductBuf`, `pdwContext`, `szSidBuf`, `pcchSidBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumClientsExA(
    szComponent: Lpcstr,
    szUserSid: Lpcstr,
    dwContext: Dword,
    dwProductIndex: Dword,
    szProductBuf: Lpstr,
    pdwContext: *mut Dword,
    szSidBuf: Lpstr,
    pcchSidBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(comp) = lpcstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };
            let sid = lpcstr_to_string(szUserSid);
            let clients = list_component_clients(&comp, sid.as_deref());
            let Some(prod_guid) = clients.get(dwProductIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 39;
            string_to_lpstr(prod_guid, szProductBuf, &raw mut cch);
            write_opt_context(pdwContext, dwContext);
            let sid_str = sid.as_deref().unwrap_or("S-1-5-18");
            string_to_lpstr(sid_str, szSidBuf, pcchSidBuf);
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the qualifiers for a given component (Unicode).
///
/// # Arguments
///
/// * `szComponent` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `iIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpQualifierBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchQualifierBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `lpApplicationDataBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchApplicationDataBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `lpQualifierBuf`, `pcchQualifierBuf`, `lpApplicationDataBuf`, `pcchApplicationDataBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumComponentQualifiersW(
    szComponent: Lpcwstr,
    iIndex: Dword,
    lpQualifierBuf: Lpwstr,
    pcchQualifierBuf: *mut Dword,
    lpApplicationDataBuf: Lpwstr,
    pcchApplicationDataBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(comp) = lpcwstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };
            let quals = list_component_qualifiers(&comp);
            let Some((qual, app_data)) = quals.get(iIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            string_to_lpwstr(qual, lpQualifierBuf, pcchQualifierBuf);
            string_to_lpwstr(app_data, lpApplicationDataBuf, pcchApplicationDataBuf)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the qualifiers for a given component (ANSI).
///
/// # Arguments
///
/// * `szComponent` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `iIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpQualifierBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchQualifierBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `lpApplicationDataBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchApplicationDataBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`, `lpQualifierBuf`, `pcchQualifierBuf`, `lpApplicationDataBuf`, `pcchApplicationDataBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumComponentQualifiersA(
    szComponent: Lpcstr,
    iIndex: Dword,
    lpQualifierBuf: Lpstr,
    pcchQualifierBuf: *mut Dword,
    lpApplicationDataBuf: Lpstr,
    pcchApplicationDataBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let Some(comp) = lpcstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };
            let quals = list_component_qualifiers(&comp);
            let Some((qual, app_data)) = quals.get(iIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            string_to_lpstr(qual, lpQualifierBuf, pcchQualifierBuf);
            string_to_lpstr(app_data, lpApplicationDataBuf, pcchApplicationDataBuf)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the components with advanced options (Unicode).
///
/// # Arguments
///
/// * `szUserSid` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szInstalledComponentCode` - Win32 `Lpwstr` parameter passed across the ABI boundary.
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
/// All non-null pointer parameters (`szUserSid`, `szInstalledComponentCode`, `pdwInstalledContext`, `szSid`, `pcchSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumComponentsExW(
    szUserSid: Lpcwstr,
    dwContext: Dword,
    dwIndex: Dword,
    szInstalledComponentCode: Lpwstr,
    pdwInstalledContext: *mut Dword,
    szSid: Lpwstr,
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
            string_to_lpwstr(&guid, szInstalledComponentCode, &raw mut cch);
            write_opt_context(pdwInstalledContext, dwContext);
            let sid = lpcwstr_to_string(szUserSid).unwrap_or_else(|| "S-1-5-18".to_string());
            string_to_lpwstr(&sid, szSid, pcchSid);
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}
