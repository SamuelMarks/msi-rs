//! Package and product session handle opening Win32 endpoints.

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

/// Shared helper allocating an installer session handle once a non-null path/product string is validated.
pub(super) fn open_package_or_product_handle(
    path_or_code: Option<String>,
    h_product: *mut RawMsiHandle,
) -> Uint {
    if h_product.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(path) = path_or_code else {
        return ERROR_INVALID_PARAMETER;
    };
    let mock_db = msi::wix::linker::LinkedDatabase {
        backing_path: Some(path),
        ..msi::wix::linker::LinkedDatabase::default()
    };
    let obj = MsiObject::Database(MsiDatabaseHandle {
        inner: mock_db,
        state: 0,
    });
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        *h_product = alloc_handle(obj);
    }
    ERROR_SUCCESS
}

/// Opens a Windows Installer package for use with functions that access the product database in Unicode (`W`).
///
/// # Arguments
///
/// * `szPackagePath` - The path to the package.
/// * `hProduct` - Pointer to a variable that receives the product handle.
///
/// # Returns
///
/// `ERROR_SUCCESS` or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`, `hProduct`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiOpenPackageW(
    szPackagePath: Lpcwstr,
    hProduct: *mut RawMsiHandle,
) -> Uint {
    panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe { open_package_or_product_handle(lpcwstr_to_string(szPackagePath), hProduct) }
    })
    .unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Opens a Windows Installer package with advanced options (Unicode).
///
/// # Arguments
///
/// * `szPackagePath` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `hProduct` - Win32 `*mut RawMsiHandle` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`, `hProduct`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiOpenPackageExW(
    szPackagePath: Lpcwstr,
    dwOptions: Dword,
    hProduct: *mut RawMsiHandle,
) -> Uint {
    panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe { open_package_or_product_handle(lpcwstr_to_string(szPackagePath), hProduct) }
    })
    .unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Opens a Windows Installer package for use with functions that access the product database in ANSI (`A`).
///
/// # Arguments
///
/// * `szPackagePath` - The path to the package.
/// * `hProduct` - Pointer to a variable that receives the product handle.
///
/// # Returns
///
/// `ERROR_SUCCESS` or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`, `hProduct`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiOpenPackageA(
    szPackagePath: Lpcstr,
    hProduct: *mut RawMsiHandle,
) -> Uint {
    panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe { open_package_or_product_handle(lpcstr_to_string(szPackagePath), hProduct) }
    })
    .unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Opens a Windows Installer package with advanced options (ANSI).
///
/// # Arguments
///
/// * `szPackagePath` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwOptions` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `hProduct` - Win32 `*mut RawMsiHandle` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`, `hProduct`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiOpenPackageExA(
    szPackagePath: Lpcstr,
    dwOptions: Dword,
    hProduct: *mut RawMsiHandle,
) -> Uint {
    panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe { open_package_or_product_handle(lpcstr_to_string(szPackagePath), hProduct) }
    })
    .unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Opens a product for use with functions that access the product database in Unicode (`W`).
///
/// # Arguments
///
/// * `szProduct` - The `ProductCode` of the product to open.
/// * `hProduct` - Pointer to a variable that receives the product handle.
///
/// # Returns
///
/// `ERROR_SUCCESS` or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `hProduct`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiOpenProductW(
    szProduct: Lpcwstr,
    hProduct: *mut RawMsiHandle,
) -> Uint {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        panic::catch_unwind(|| {
            open_package_or_product_handle(lpcwstr_to_string(szProduct), hProduct)
        })
        .unwrap_or(ERROR_INSTALL_FAILURE)
    }
}

/// Opens a product for use with functions that access the product database in ANSI (`A`).
///
/// # Arguments
///
/// * `szProduct` - The `ProductCode` of the product to open.
/// * `hProduct` - Pointer to a variable that receives the product handle.
///
/// # Returns
///
/// `ERROR_SUCCESS` or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `hProduct`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiOpenProductA(
    szProduct: Lpcstr,
    hProduct: *mut RawMsiHandle,
) -> Uint {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        panic::catch_unwind(|| {
            open_package_or_product_handle(lpcstr_to_string(szProduct), hProduct)
        })
        .unwrap_or(ERROR_INSTALL_FAILURE)
    }
}

/// Gets the product code from a package code (ANSI). This is an unimplemented stub.
///
/// # Arguments
///
/// * `szPackagePath` - Pointer to a string specifying the package path.
/// * `szProductCode` - Pointer to a buffer to receive the product code.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`, `szProductCode`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetProductCodeFromPackageCodeA(
    szPackagePath: Lpcstr,
    szProductCode: Lpstr,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Gets the product code from a package code (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `szPackagePath` - Pointer to a string specifying the package path.
/// * `szProductCode` - Pointer to a buffer to receive the product code.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`, `szProductCode`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetProductCodeFromPackageCodeW(
    szPackagePath: Lpcwstr,
    szProductCode: Lpwstr,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Queries the instance count of a multi-instance package. This is an unimplemented stub.
///
/// # Arguments
///
/// * `szProductCode` - Product code.
/// * `_pdwInstanceCount` - Pointer to receive the count.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `_pdwInstanceCount`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn QueryInstanceCount(
    szProductCode: Lpcwstr,
    _pdwInstanceCount: *mut Dword,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}
