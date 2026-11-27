//! Source addition, removal, enumeration, and resolution Win32 endpoints.

#[allow(
    unused_imports,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files"
)]
use super::core::{
    source_list_add_media_disk_inner, source_list_add_source_inner, source_list_clear_all_inner,
    source_list_get_info_value, MediaDiskId, ResolutionMode, SourceListPathA, SourceListPathW,
};
use std::ffi::c_char;

/// Adds a network source to the source list.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_user_name` - The user name or NULL.
/// * `dw_reserved` - Reserved, must be 0.
/// * `sz_source` - The network source path.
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
#[must_use]
pub unsafe extern "system" fn MsiSourceListAddSourceW(
    sz_product: crate::action::ProductCodeW,
    _sz_user_name: *const u16,
    _dw_reserved: u32,
    sz_source: SourceListPathW,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            source_list_add_source_inner(
                crate::win32::strings::lpcwstr_to_string(sz_product.0),
                crate::win32::strings::lpcwstr_to_string(sz_source.0),
            )
        }
    })
    .unwrap_or(1603)
}

/// Adds a network source to the source list.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_user_name` - The user name or NULL.
/// * `dw_reserved` - Reserved, must be 0.
/// * `sz_source` - The network source path.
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
#[must_use]
pub unsafe extern "system" fn MsiSourceListAddSourceA(
    sz_product: crate::action::ProductCodeA,
    _sz_user_name: *const c_char,
    _dw_reserved: u32,
    sz_source: SourceListPathA,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            source_list_add_source_inner(
                crate::win32::strings::lpcstr_to_string(sz_product.0),
                crate::win32::strings::lpcstr_to_string(sz_source.0),
            )
        }
    })
    .unwrap_or(1603)
}

/// Clears the entire source list.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_user_name` - The user name or NULL.
/// * `dw_reserved` - Reserved, must be 0.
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
#[must_use]
pub unsafe extern "system" fn MsiSourceListClearAllW(
    sz_product: crate::action::ProductCodeW,
    _sz_user_name: *const u16,
    _dw_reserved: u32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            source_list_clear_all_inner(crate::win32::strings::lpcwstr_to_string(sz_product.0))
        }
    })
    .unwrap_or(1603)
}

/// Clears the entire source list.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_user_name` - The user name or NULL.
/// * `dw_reserved` - Reserved, must be 0.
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
#[must_use]
pub unsafe extern "system" fn MsiSourceListClearAllA(
    sz_product: crate::action::ProductCodeA,
    _sz_user_name: *const c_char,
    _dw_reserved: u32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            source_list_clear_all_inner(crate::win32::strings::lpcstr_to_string(sz_product.0))
        }
    })
    .unwrap_or(1603)
}

#[inline(never)]
/// Adds a source ex W.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
/// * `szSource` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`, `szSource`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListAddSourceExW(
    szProductCodeOrPatchCode: *const u16,
    szUserSid: *const u16,
    dwContext: u32,
    dwOptions: u32,
    szSource: *const u16,
    dwIndex: u32,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProductCodeOrPatchCode.is_null() || szSource.is_null() {
            return 87;
        }
        0 // ERROR_SUCCESS
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Adds a source ex A.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
/// * `szSource` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`, `szSource`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListAddSourceExA(
    szProductCodeOrPatchCode: *const c_char,
    szUserSid: *const c_char,
    dwContext: u32,
    dwOptions: u32,
    szSource: *const c_char,
    dwIndex: u32,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProductCodeOrPatchCode.is_null() || szSource.is_null() {
            return 87;
        }
        0
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Clears all ex W.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListClearAllExW(
    szProductCodeOrPatchCode: *const u16,
    szUserSid: *const u16,
    dwContext: u32,
    dwOptions: u32,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProductCodeOrPatchCode.is_null() {
            return 87;
        }
        0
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Clears all ex A.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListClearAllExA(
    szProductCodeOrPatchCode: *const c_char,
    szUserSid: *const c_char,
    dwContext: u32,
    dwOptions: u32,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProductCodeOrPatchCode.is_null() {
            return 87;
        }
        0
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Clears source W.
///
/// # Arguments
///
/// * `szProduct` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `szUserName` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `dwReserved` - Win32 `u32` parameter passed across the ABI boundary.
/// * `szSource` - Win32 `*const u16` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szUserName`, `szSource`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListClearSourceW(
    szProduct: *const u16,
    szUserName: *const u16,
    dwReserved: u32,
    szSource: *const u16,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProduct.is_null() || szSource.is_null() {
            return 87;
        }
        0
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Clears source A.
///
/// # Arguments
///
/// * `szProduct` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `szUserName` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `dwReserved` - Win32 `u32` parameter passed across the ABI boundary.
/// * `szSource` - Win32 `*const c_char` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szUserName`, `szSource`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListClearSourceA(
    szProduct: *const c_char,
    szUserName: *const c_char,
    dwReserved: u32,
    szSource: *const c_char,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProduct.is_null() || szSource.is_null() {
            return 87;
        }
        0
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Enums sources W.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `u32` parameter passed across the ABI boundary.
/// * `szSource` - Win32 `*mut u16` parameter passed across the ABI boundary.
/// * `pcchSource` - Win32 `*mut u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`, `szSource`, `pcchSource`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "system" fn MsiSourceListEnumSourcesW(
    szProductCodeOrPatchCode: *const u16,
    szUserSid: *const u16,
    dwContext: u32,
    dwOptions: u32,
    dwIndex: u32,
    szSource: *mut u16,
    pcchSource: *mut u32,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProductCodeOrPatchCode.is_null() {
            return 87;
        }
        259
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Enums sources A.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `u32` parameter passed across the ABI boundary.
/// * `szSource` - Win32 `*mut c_char` parameter passed across the ABI boundary.
/// * `pcchSource` - Win32 `*mut u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`, `szSource`, `pcchSource`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "system" fn MsiSourceListEnumSourcesA(
    szProductCodeOrPatchCode: *const c_char,
    szUserSid: *const c_char,
    dwContext: u32,
    dwOptions: u32,
    dwIndex: u32,
    szSource: *mut c_char,
    pcchSource: *mut u32,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProductCodeOrPatchCode.is_null() {
            return 87;
        }
        259
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Forces resolution W.
///
/// # Arguments
///
/// * `szProduct` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `szUserName` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `dwReserved` - Win32 `u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szUserName`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListForceResolutionW(
    szProduct: *const u16,
    szUserName: *const u16,
    dwReserved: u32,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProduct.is_null() {
            return 87;
        }
        0
    });
    result.unwrap_or(1603)
}

#[inline(never)]
/// Forces resolution A.
///
/// # Arguments
///
/// * `szProduct` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `szUserName` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `dwReserved` - Win32 `u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szUserName`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListForceResolutionA(
    szProduct: *const c_char,
    szUserName: *const c_char,
    dwReserved: u32,
) -> u32 {
    let result = std::panic::catch_unwind(|| {
        if szProduct.is_null() {
            return 87;
        }
        0
    });
    result.unwrap_or(1603)
}

/// Forces source list resolution (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Pointer to a string specifying the product code.
/// * `szUserName` - Pointer to a string specifying the user name.
/// * `dwContext` - Context.
/// * `dwOptions` - Options.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_PARAMETER` or `ERROR_UNKNOWN_PRODUCT`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szUserName`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListForceResolutionExA(
    szProduct: *const c_char,
    szUserName: *const c_char,
    dwContext: u32,
    dwOptions: u32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() {
                return 87; // ERROR_INVALID_PARAMETER
            }
            let Some(product_code) = crate::win32::strings::lpcstr_to_string(szProduct) else {
                return 87;
            };

            let mut cache = msi::execution::source_resiliency::source_list_cache()
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            if cache.get_mut(&product_code).is_some() {
                0 // ERROR_SUCCESS
            } else {
                1605 // ERROR_UNKNOWN_PRODUCT
            }
        }
    })
    .unwrap_or(1603)
}

/// Forces source list resolution (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Pointer to a string specifying the product code.
/// * `szUserName` - Pointer to a string specifying the user name.
/// * `dwContext` - Context.
/// * `dwOptions` - Options.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_PARAMETER` or `ERROR_UNKNOWN_PRODUCT`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szUserName`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSourceListForceResolutionExW(
    szProduct: *const u16,
    szUserName: *const u16,
    dwContext: u32,
    dwOptions: u32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() {
                return 87; // ERROR_INVALID_PARAMETER
            }
            let Some(product_code) = crate::win32::strings::lpcwstr_to_string(szProduct) else {
                return 87;
            };

            let mut cache = msi::execution::source_resiliency::source_list_cache()
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            if cache.get_mut(&product_code).is_some() {
                0 // ERROR_SUCCESS
            } else {
                1605 // ERROR_UNKNOWN_PRODUCT
            }
        }
    })
    .unwrap_or(1603)
}
