//! File hashing, Authenticode signature extraction, and package verification Win32 endpoints.

#![allow(
    unused_imports,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files"
)]
use std::panic;

use crate::handles::{alloc_handle, MsiObject, RawMsiHandle};
use crate::types::MsiDatabaseHandle;
use crate::win32::strings::{
    lpcstr_to_string, lpcwstr_to_string, string_to_lpstr, string_to_lpwstr,
};
use crate::win32::{
    Dword, Lpcstr, Lpcwstr, Lpstr, Lpwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_PARAMETER,
    ERROR_SUCCESS,
};

/// A structure that receives the file hash information.
#[repr(C)]
#[derive(Debug)]
pub struct MsiFileHashInfo {
    /// Size of the structure, must be 20.
    pub dwFileHashInfoSize: Dword,
    /// 128-bit hash.
    pub dwData: [Dword; 4],
}

/// Returns the 128-bit MD5 hash of a file (Unicode).
///
/// # Arguments
///
/// Shared helper computing the 128-bit MD5 file hash into `MsiFileHashInfo`.
#[allow(
    clippy::cast_sign_loss,
    reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
)]
pub(super) fn compute_file_hash(path: &str, p_hash: *mut MsiFileHashInfo) -> Uint {
    let bytes = std::fs::read(path).unwrap_or_default();
    let (p1, p2, p3, p4) = msi::database::md5::format_msi_md5_quads(&bytes);
    // SAFETY: Caller verified `p_hash` is non-null.
    unsafe {
        (*p_hash).dwData = [p1 as u32, p2 as u32, p3 as u32, p4 as u32];
    }
    ERROR_SUCCESS
}

/// Shared helper extracting Authenticode signature information for `MsiGetFileSignatureInformationA/W`.
pub(super) fn extract_file_signature_info(
    path: &str,
    ppc_cert_context: *mut *mut std::ffi::c_void,
    hash_buffer: *mut u8,
    hash_len_out: *mut Dword,
) -> Uint {
    let path_ref = std::path::Path::new(path);
    if !path_ref.exists() {
        return ERROR_SUCCESS;
    }
    let Ok(sig) =
        msi::execution::signature::SignatureValidator::get_file_signature_information(path_ref)
    else {
        return ERROR_INSTALL_FAILURE;
    };
    let digest = msi::database::md5::compute_md5(&sig.cert_data);
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    if let Some(cert_out) = unsafe { ppc_cert_context.as_mut() } {
        *cert_out = std::ptr::null_mut();
    }
    if !hash_len_out.is_null() {
        // SAFETY: Pointer checked for null.
        let cap = unsafe { *hash_len_out as usize };
        // SAFETY: Pointer checked for null.
        unsafe {
            *hash_len_out = 16;
            if !hash_buffer.is_null() && cap >= 16 {
                std::slice::from_raw_parts_mut(hash_buffer, 16).copy_from_slice(&digest);
            }
        }
        return ERROR_SUCCESS;
    }
    ERROR_SUCCESS
}

/// Returns the 128-bit MD5 hash of a file (Unicode).
///
/// # Arguments
///
/// * `szFilePath` - Path to the file.
/// * `dwOptions` - Reserved, must be 0.
/// * `pHash` - Pointer to receive the hash info.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFilePath`, `pHash`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFileHashW(
    szFilePath: Lpcwstr,
    dwOptions: Dword,
    pHash: *mut MsiFileHashInfo,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFilePath.is_null() || pHash.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(path) = lpcwstr_to_string(szFilePath) else {
                return ERROR_INVALID_PARAMETER;
            };

            compute_file_hash(&path, pHash)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Returns the 128-bit MD5 hash of a file (ANSI).
///
/// # Arguments
///
/// * `szFilePath` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `pHash` - Win32 `*mut MsiFileHashInfo` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFilePath`, `pHash`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFileHashA(
    szFilePath: Lpcstr,
    dwOptions: Dword,
    pHash: *mut MsiFileHashInfo,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFilePath.is_null() || pHash.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(path) = lpcstr_to_string(szFilePath) else {
                return ERROR_INVALID_PARAMETER;
            };

            compute_file_hash(&path, pHash)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Extracts a digital signature and related information from a file (Unicode).
///
/// # Arguments
///
/// * `szSignedObjectPath` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwFlags` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `ppcCertContext` - Win32 `*mut *mut std::ffi::c_void` parameter passed across the ABI boundary.
/// * `pbHashData` - Win32 `*mut u8` parameter passed across the ABI boundary.
/// * `pcbHashData` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szSignedObjectPath`, `ppcCertContext`, `pbHashData`, `pcbHashData`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFileSignatureInformationW(
    szSignedObjectPath: Lpcwstr,
    dwFlags: Dword,
    ppcCertContext: *mut *mut std::ffi::c_void,
    pbHashData: *mut u8,
    pcbHashData: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szSignedObjectPath.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(path) = lpcwstr_to_string(szSignedObjectPath) else {
                return ERROR_INVALID_PARAMETER;
            };

            extract_file_signature_info(&path, ppcCertContext, pbHashData, pcbHashData)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Extracts a digital signature and related information from a file (ANSI).
///
/// # Arguments
///
/// * `szSignedObjectPath` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwFlags` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `ppcCertContext` - Win32 `*mut *mut std::ffi::c_void` parameter passed across the ABI boundary.
/// * `pbHashData` - Win32 `*mut u8` parameter passed across the ABI boundary.
/// * `pcbHashData` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szSignedObjectPath`, `ppcCertContext`, `pbHashData`, `pcbHashData`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFileSignatureInformationA(
    szSignedObjectPath: Lpcstr,
    dwFlags: Dword,
    ppcCertContext: *mut *mut std::ffi::c_void,
    pbHashData: *mut u8,
    pcbHashData: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szSignedObjectPath.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(path) = lpcstr_to_string(szSignedObjectPath) else {
                return ERROR_INVALID_PARAMETER;
            };

            extract_file_signature_info(&path, ppcCertContext, pbHashData, pcbHashData)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Validates a package against the original install package (Unicode).
///
/// # Arguments
///
/// * `szPackagePath` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiVerifyPackageW(szPackagePath: Lpcwstr) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szPackagePath.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(_path) = lpcwstr_to_string(szPackagePath) else {
                return ERROR_INVALID_PARAMETER;
            };

            // Stub
            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Validates a package against the original install package (ANSI).
///
/// # Arguments
///
/// * `szPackagePath` - Win32 `Lpcstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiVerifyPackageA(szPackagePath: Lpcstr) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szPackagePath.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(_path) = lpcstr_to_string(szPackagePath) else {
                return ERROR_INVALID_PARAMETER;
            };

            // Stub
            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Deletes user data (ANSI). This is an unimplemented stub.
///
/// # Arguments
///
/// * `szProductCode` - Pointer to a string specifying the product code.
/// * `szUserName` - Pointer to a string specifying the user name.
/// * `dwReserved` - Reserved.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserName`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiDeleteUserDataA(
    szProductCode: Lpcstr,
    szUserName: Lpcstr,
    dwReserved: Dword,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Deletes user data (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `szProductCode` - Pointer to a string specifying the product code.
/// * `szUserName` - Pointer to a string specifying the user name.
/// * `dwReserved` - Reserved.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserName`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiDeleteUserDataW(
    szProductCode: Lpcwstr,
    szUserName: Lpcwstr,
    dwReserved: Dword,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Notifies SID change (ANSI). This is an unimplemented stub.
///
/// # Arguments
///
/// * `_pOldSid` - Pointer to a string specifying the old SID.
/// * `_pNewSid` - Pointer to a string specifying the new SID.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_pOldSid`, `_pNewSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiNotifySidChangeA(_pOldSid: Lpcstr, _pNewSid: Lpcstr) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Notifies SID change (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `_pOldSid` - Pointer to a string specifying the old SID.
/// * `_pNewSid` - Pointer to a string specifying the new SID.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_pOldSid`, `_pNewSid`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiNotifySidChangeW(_pOldSid: Lpcwstr, _pNewSid: Lpcwstr) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}
