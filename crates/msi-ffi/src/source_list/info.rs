//! Source list metadata property query and mutation (`MsiSourceListGetInfo`/`SetInfo`) endpoints.

#[allow(
    unused_imports,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files"
)]
use super::core::{
    source_list_add_media_disk_inner, source_list_add_source_inner, source_list_clear_all_inner,
    source_list_get_info_value, source_list_set_info_inner, MediaDiskId, ResolutionMode,
    SourceListPathA, SourceListPathW,
};
use std::ffi::c_char;

/// Queries properties of the source list.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_user_name` - The user name or NULL.
/// * `dw_context` - The context to query.
/// * `dw_options` - Options like `MSISOURCETYPE_NETWORK`.
/// * `sz_property` - Property to retrieve.
/// * `sz_value` - Output buffer.
/// * `pcch_value` - Output buffer size.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if strings are null.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiSourceListGetInfoW(
    sz_product: crate::action::ProductCodeW,
    _sz_user_name: *const u16,
    _dw_context: u32,
    _dw_options: ResolutionMode,
    sz_property: *const u16,
    sz_value: *mut u16,
    pcch_value: *mut u32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            match source_list_get_info_value(
                crate::win32::strings::lpcwstr_to_string(sz_product.0),
                crate::win32::strings::lpcwstr_to_string(sz_property),
            ) {
                Ok(val) => crate::win32::strings::string_to_lpwstr(&val, sz_value, pcch_value),
                Err(code) => code,
            }
        }
    })
    .unwrap_or(1603)
}

/// Queries properties of the source list.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_user_name` - The user name or NULL.
/// * `dw_context` - The context to query.
/// * `dw_options` - Options like `MSISOURCETYPE_NETWORK`.
/// * `sz_property` - Property to retrieve.
/// * `sz_value` - Output buffer.
/// * `pcch_value` - Output buffer size.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if strings are null.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiSourceListGetInfoA(
    sz_product: crate::action::ProductCodeA,
    _sz_user_name: *const c_char,
    _dw_context: u32,
    _dw_options: ResolutionMode,
    sz_property: *const c_char,
    sz_value: *mut c_char,
    pcch_value: *mut u32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            match source_list_get_info_value(
                crate::win32::strings::lpcstr_to_string(sz_product.0),
                crate::win32::strings::lpcstr_to_string(sz_property),
            ) {
                Ok(val) => crate::win32::strings::string_to_lpstr(&val, sz_value, pcch_value),
                Err(code) => code,
            }
        }
    })
    .unwrap_or(1603)
}

#[inline(never)]
/// Sets info W.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
/// * `szProperty` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `szValue` - Win32 `*const u16` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`, `szProperty`, `szValue`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListSetInfoW(
    szProductCodeOrPatchCode: *const u16,
    szUserSid: *const u16,
    dwContext: u32,
    dwOptions: u32,
    szProperty: *const u16,
    szValue: *const u16,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller guarantees non-null pointers are NUL-terminated UTF-16 strings; null is rejected.
        unsafe {
            source_list_set_info_inner(
                crate::win32::strings::lpcwstr_to_string(szProductCodeOrPatchCode),
                crate::win32::strings::lpcwstr_to_string(szProperty),
                crate::win32::strings::lpcwstr_to_string(szValue),
            )
        }
    })
    .unwrap_or(1603)
}

#[inline(never)]
/// Sets info A.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
/// * `szProperty` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `szValue` - Win32 `*const c_char` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`, `szProperty`, `szValue`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListSetInfoA(
    szProductCodeOrPatchCode: *const c_char,
    szUserSid: *const c_char,
    dwContext: u32,
    dwOptions: u32,
    szProperty: *const c_char,
    szValue: *const c_char,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller guarantees non-null pointers are NUL-terminated narrow strings; null is rejected.
        unsafe {
            source_list_set_info_inner(
                crate::win32::strings::lpcstr_to_string(szProductCodeOrPatchCode),
                crate::win32::strings::lpcstr_to_string(szProperty),
                crate::win32::strings::lpcstr_to_string(szValue),
            )
        }
    })
    .unwrap_or(1603)
}
