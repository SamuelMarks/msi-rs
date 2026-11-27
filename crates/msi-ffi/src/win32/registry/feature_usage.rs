//! Feature enumeration, installation state, valid states, and disk-cost Win32 endpoints.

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

/// Enumerates the published features for a given product (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `iFeatureIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpFeatureBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `lpParentBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `lpFeatureBuf`, `lpParentBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumFeaturesW(
    szProduct: Lpcwstr,
    iFeatureIndex: Dword,
    lpFeatureBuf: Lpwstr,
    lpParentBuf: Lpwstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), false) = (lpcwstr_to_string(szProduct), lpFeatureBuf.is_null()) else {
                return ERROR_INVALID_PARAMETER;
            };
            let features = list_product_features(&prod);
            let Some((feat, parent)) = features.get(iFeatureIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 256;
            string_to_lpwstr(feat, lpFeatureBuf, &raw mut cch);
            if !lpParentBuf.is_null() {
                let mut pcch: Dword = 256;
                string_to_lpwstr(parent, lpParentBuf, &raw mut pcch);
            }
            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Enumerates the published features for a given product (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `iFeatureIndex` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `lpFeatureBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `lpParentBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `lpFeatureBuf`, `lpParentBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiEnumFeaturesA(
    szProduct: Lpcstr,
    iFeatureIndex: Dword,
    lpFeatureBuf: Lpstr,
    lpParentBuf: Lpstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), false) = (lpcstr_to_string(szProduct), lpFeatureBuf.is_null()) else {
                return ERROR_INVALID_PARAMETER;
            };
            let features = list_product_features(&prod);
            let Some((feat, parent)) = features.get(iFeatureIndex as usize) else {
                return ERROR_NO_MORE_ITEMS;
            };
            let mut cch: Dword = 256;
            string_to_lpstr(feat, lpFeatureBuf, &raw mut cch);
            if !lpParentBuf.is_null() {
                let mut pcch: Dword = 256;
                string_to_lpstr(parent, lpParentBuf, &raw mut pcch);
            }
            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Returns the installed state for a product feature (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiQueryFeatureStateW(szProduct: Lpcwstr, szFeature: Lpcwstr) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(feat)) =
                (lpcwstr_to_string(szProduct), lpcwstr_to_string(szFeature))
            else {
                return INSTALLSTATE_UNKNOWN;
            };
            query_feature_state_in_registry(&prod, &feat, None).unwrap_or(INSTALLSTATE_UNKNOWN)
        }
    });

    result.unwrap_or(INSTALLSTATE_UNKNOWN)
}

/// Returns the installed state for a product feature (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiQueryFeatureStateA(szProduct: Lpcstr, szFeature: Lpcstr) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(feat)) =
                (lpcstr_to_string(szProduct), lpcstr_to_string(szFeature))
            else {
                return INSTALLSTATE_UNKNOWN;
            };
            query_feature_state_in_registry(&prod, &feat, None).unwrap_or(INSTALLSTATE_UNKNOWN)
        }
    });

    result.unwrap_or(INSTALLSTATE_UNKNOWN)
}

/// Advanced feature state check (Unicode).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `pdwState` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szFeature`, `pdwState`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[allow(
    clippy::cast_sign_loss,
    reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
)]
pub unsafe extern "system" fn MsiQueryFeatureStateExW(
    szProductCode: Lpcwstr,
    szUserSid: Lpcwstr,
    dwContext: Dword,
    szFeature: Lpcwstr,
    pdwState: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(feat)) = (
                lpcwstr_to_string(szProductCode),
                lpcwstr_to_string(szFeature),
            ) else {
                return ERROR_INVALID_PARAMETER;
            };
            let sid = lpcwstr_to_string(szUserSid);
            if let Some(st) = query_feature_state_in_registry(&prod, &feat, sid.as_deref()) {
                if let Some(out) = pdwState.as_mut() {
                    *out = st as Dword;
                }
                return ERROR_SUCCESS;
            }
            ERROR_NO_MORE_ITEMS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Advanced feature state check (ANSI).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `pdwState` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szFeature`, `pdwState`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[allow(
    clippy::cast_sign_loss,
    reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
)]
pub unsafe extern "system" fn MsiQueryFeatureStateExA(
    szProductCode: Lpcstr,
    szUserSid: Lpcstr,
    dwContext: Dword,
    szFeature: Lpcstr,
    pdwState: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            let (Some(prod), Some(feat)) =
                (lpcstr_to_string(szProductCode), lpcstr_to_string(szFeature))
            else {
                return ERROR_INVALID_PARAMETER;
            };
            let sid = lpcstr_to_string(szUserSid);
            if let Some(st) = query_feature_state_in_registry(&prod, &feat, sid.as_deref()) {
                if let Some(out) = pdwState.as_mut() {
                    *out = st as Dword;
                }
                return ERROR_SUCCESS;
            }
            ERROR_NO_MORE_ITEMS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Get current and action state for feature (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `piInstalled` - Win32 `*mut i32` parameter passed across the ABI boundary.
/// * `piAction` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`, `piInstalled`, `piAction`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureStateW(
    hInstall: RawMsiHandle,
    szFeature: Lpcwstr,
    piInstalled: *mut i32,
    piAction: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(feat) = lpcwstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            query_session_item_state(hInstall, "FEAT", &feat, piInstalled, piAction)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Get current and action state for feature (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `piInstalled` - Win32 `*mut i32` parameter passed across the ABI boundary.
/// * `piAction` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`, `piInstalled`, `piAction`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureStateA(
    hInstall: RawMsiHandle,
    szFeature: Lpcstr,
    piInstalled: *mut i32,
    piAction: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(feat) = lpcstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            query_session_item_state(hInstall, "FEAT", &feat, piInstalled, piAction)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieve valid installation states for feature (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwInstallStates` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`, `dwInstallStates`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureValidStatesW(
    hInstall: RawMsiHandle,
    szFeature: Lpcwstr,
    dwInstallStates: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if szFeature.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        if hInstall != RawMsiHandle::NULL && !dwInstallStates.is_null() {
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                *dwInstallStates = (1 << 2) | (1 << 3);
            }
            return ERROR_SUCCESS;
        }
        ERROR_NO_MORE_ITEMS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieve valid installation states for feature (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwInstallStates` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`, `dwInstallStates`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureValidStatesA(
    hInstall: RawMsiHandle,
    szFeature: Lpcstr,
    dwInstallStates: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if szFeature.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        if hInstall != RawMsiHandle::NULL && !dwInstallStates.is_null() {
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                *dwInstallStates = (1 << 2) | (1 << 3);
            }
            return ERROR_SUCCESS;
        }
        ERROR_NO_MORE_ITEMS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Calculate feature disk cost (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `iCostTree` - Win32 `i32` parameter passed across the ABI boundary.
/// * `iState` - Win32 `i32` parameter passed across the ABI boundary.
/// * `piCost` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`, `piCost`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureCostW(
    hInstall: RawMsiHandle,
    szFeature: Lpcwstr,
    iCostTree: i32,
    iState: i32,
    piCost: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if szFeature.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        if hInstall != RawMsiHandle::NULL && !piCost.is_null() {
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                *piCost = 0;
            }
            return ERROR_SUCCESS;
        }
        ERROR_NO_MORE_ITEMS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Calculate feature disk cost (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `iCostTree` - Win32 `i32` parameter passed across the ABI boundary.
/// * `iState` - Win32 `i32` parameter passed across the ABI boundary.
/// * `piCost` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`, `piCost`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureCostA(
    hInstall: RawMsiHandle,
    szFeature: Lpcstr,
    iCostTree: i32,
    iState: i32,
    piCost: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if szFeature.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        if hInstall != RawMsiHandle::NULL && !piCost.is_null() {
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                *piCost = 0;
            }
            return ERROR_SUCCESS;
        }
        ERROR_NO_MORE_ITEMS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}
