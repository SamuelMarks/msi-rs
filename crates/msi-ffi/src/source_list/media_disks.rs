//! Physical media disk registration, removal, and enumeration Win32 endpoints.

#[allow(
    unused_imports,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files"
)]
use super::core::{
    source_list_add_media_disk_inner, source_list_add_source_inner, source_list_clear_all_inner,
    source_list_enum_media_disk_at, source_list_get_info_value, MediaDiskId, ResolutionMode,
    SourceListPathA, SourceListPathW,
};
use std::ffi::c_char;

/// Adds a physical media disk to the source list.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_user_name` - The user name or NULL.
/// * `dw_reserved` - Reserved, must be 0.
/// * `dw_disk_id` - Media disk ID.
/// * `sz_volume_label` - The volume label.
/// * `sz_disk_prompt` - The disk prompt.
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
pub unsafe extern "system" fn MsiSourceListAddMediaDiskW(
    sz_product: crate::action::ProductCodeW,
    _sz_user_name: *const u16,
    _dw_reserved: u32,
    dw_disk_id: MediaDiskId,
    sz_volume_label: *const u16,
    sz_disk_prompt: *const u16,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            source_list_add_media_disk_inner(
                crate::win32::strings::lpcwstr_to_string(sz_product.0),
                dw_disk_id,
                crate::win32::strings::lpcwstr_to_string(sz_volume_label),
                crate::win32::strings::lpcwstr_to_string(sz_disk_prompt),
            )
        }
    })
    .unwrap_or(1603)
}

/// Adds a physical media disk to the source list.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_user_name` - The user name or NULL.
/// * `dw_reserved` - Reserved, must be 0.
/// * `dw_disk_id` - Media disk ID.
/// * `sz_volume_label` - The volume label.
/// * `sz_disk_prompt` - The disk prompt.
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
pub unsafe extern "system" fn MsiSourceListAddMediaDiskA(
    sz_product: crate::action::ProductCodeA,
    _sz_user_name: *const c_char,
    _dw_reserved: u32,
    dw_disk_id: MediaDiskId,
    sz_volume_label: *const c_char,
    sz_disk_prompt: *const c_char,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            source_list_add_media_disk_inner(
                crate::win32::strings::lpcstr_to_string(sz_product.0),
                dw_disk_id,
                crate::win32::strings::lpcstr_to_string(sz_volume_label),
                crate::win32::strings::lpcstr_to_string(sz_disk_prompt),
            )
        }
    })
    .unwrap_or(1603)
}

#[inline(never)]
/// Enums media disks W.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const u16` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `u32` parameter passed across the ABI boundary.
/// * `pdwDiskId` - Win32 `*mut u32` parameter passed across the ABI boundary.
/// * `szVolumeLabel` - Win32 `*mut u16` parameter passed across the ABI boundary.
/// * `pcchVolumeLabel` - Win32 `*mut u32` parameter passed across the ABI boundary.
/// * `szDiskPrompt` - Win32 `*mut u16` parameter passed across the ABI boundary.
/// * `pcchDiskPrompt` - Win32 `*mut u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`, `pdwDiskId`, `szVolumeLabel`, `pcchVolumeLabel`, `szDiskPrompt`, `pcchDiskPrompt`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "system" fn MsiSourceListEnumMediaDisksW(
    szProductCodeOrPatchCode: *const u16,
    szUserSid: *const u16,
    dwContext: u32,
    dwOptions: u32,
    dwIndex: u32,
    pdwDiskId: *mut u32,
    szVolumeLabel: *mut u16,
    pcchVolumeLabel: *mut u32,
    szDiskPrompt: *mut u16,
    pcchDiskPrompt: *mut u32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller guarantees valid string input and output buffer/capacity pointers.
        unsafe {
            let (disk_id, label, prompt) = match source_list_enum_media_disk_at(
                crate::win32::strings::lpcwstr_to_string(szProductCodeOrPatchCode),
                dwIndex,
            ) {
                Ok(v) => v,
                Err(code) => return code,
            };
            if !pdwDiskId.is_null() {
                *pdwDiskId = disk_id;
            }
            let mut status = 0;
            if !pcchVolumeLabel.is_null() {
                let s =
                    crate::win32::strings::string_to_lpwstr(&label, szVolumeLabel, pcchVolumeLabel);
                if s != 0 {
                    status = s;
                }
            }
            if !pcchDiskPrompt.is_null() {
                let s =
                    crate::win32::strings::string_to_lpwstr(&prompt, szDiskPrompt, pcchDiskPrompt);
                if s != 0 {
                    status = s;
                }
            }
            status
        }
    })
    .unwrap_or(1603)
}

#[inline(never)]
/// Enums media disks A.
///
/// # Arguments
///
/// * `szProductCodeOrPatchCode` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `*const c_char` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `u32` parameter passed across the ABI boundary.
/// * `dwIndex` - Win32 `u32` parameter passed across the ABI boundary.
/// * `pdwDiskId` - Win32 `*mut u32` parameter passed across the ABI boundary.
/// * `szVolumeLabel` - Win32 `*mut c_char` parameter passed across the ABI boundary.
/// * `pcchVolumeLabel` - Win32 `*mut u32` parameter passed across the ABI boundary.
/// * `szDiskPrompt` - Win32 `*mut c_char` parameter passed across the ABI boundary.
/// * `pcchDiskPrompt` - Win32 `*mut u32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCodeOrPatchCode`, `szUserSid`, `pdwDiskId`, `szVolumeLabel`, `pcchVolumeLabel`, `szDiskPrompt`, `pcchDiskPrompt`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "system" fn MsiSourceListEnumMediaDisksA(
    szProductCodeOrPatchCode: *const c_char,
    szUserSid: *const c_char,
    dwContext: u32,
    dwOptions: u32,
    dwIndex: u32,
    pdwDiskId: *mut u32,
    szVolumeLabel: *mut c_char,
    pcchVolumeLabel: *mut u32,
    szDiskPrompt: *mut c_char,
    pcchDiskPrompt: *mut u32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller guarantees valid string input and output buffer/capacity pointers.
        unsafe {
            let (disk_id, label, prompt) = match source_list_enum_media_disk_at(
                crate::win32::strings::lpcstr_to_string(szProductCodeOrPatchCode),
                dwIndex,
            ) {
                Ok(v) => v,
                Err(code) => return code,
            };
            if !pdwDiskId.is_null() {
                *pdwDiskId = disk_id;
            }
            let mut status = 0;
            if !pcchVolumeLabel.is_null() {
                let s =
                    crate::win32::strings::string_to_lpstr(&label, szVolumeLabel, pcchVolumeLabel);
                if s != 0 {
                    status = s;
                }
            }
            if !pcchDiskPrompt.is_null() {
                let s =
                    crate::win32::strings::string_to_lpstr(&prompt, szDiskPrompt, pcchDiskPrompt);
                if s != 0 {
                    status = s;
                }
            }
            status
        }
    })
    .unwrap_or(1603)
}

/// Clears a media disk from the source list (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Pointer to a string specifying the product code.
/// * `szUserName` - Pointer to a string specifying the user name.
/// * `dwContext` - Context.
/// * `dwOptions` - Options.
/// * `dwDiskId` - Disk ID.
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
pub unsafe extern "system" fn MsiSourceListClearMediaDiskA(
    szProduct: *const c_char,
    szUserName: *const c_char,
    dwContext: u32,
    dwOptions: u32,
    dwDiskId: u32,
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

            if let Some(list) = cache.get_mut(&product_code) {
                list.sources.retain(|s| match s {
                    msi::execution::source_resiliency::SourcePath::Media(m) => {
                        !matches!(m.disk_id, Some(id) if id == dwDiskId || dwDiskId == 0xFFFF_FFFF)
                    }
                    _ => true,
                });
                0 // ERROR_SUCCESS
            } else {
                1605 // ERROR_UNKNOWN_PRODUCT
            }
        }
    })
    .unwrap_or(1603)
}

/// Clears a media disk from the source list (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Pointer to a string specifying the product code.
/// * `szUserName` - Pointer to a string specifying the user name.
/// * `dwContext` - Context.
/// * `dwOptions` - Options.
/// * `dwDiskId` - Disk ID.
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
pub unsafe extern "system" fn MsiSourceListClearMediaDiskW(
    szProduct: *const u16,
    szUserName: *const u16,
    dwContext: u32,
    dwOptions: u32,
    dwDiskId: u32,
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

            if let Some(list) = cache.get_mut(&product_code) {
                list.sources.retain(|s| match s {
                    msi::execution::source_resiliency::SourcePath::Media(m) => {
                        !matches!(m.disk_id, Some(id) if id == dwDiskId || dwDiskId == 0xFFFF_FFFF)
                    }
                    _ => true,
                });
                0 // ERROR_SUCCESS
            } else {
                1605 // ERROR_UNKNOWN_PRODUCT
            }
        }
    })
    .unwrap_or(1603)
}
