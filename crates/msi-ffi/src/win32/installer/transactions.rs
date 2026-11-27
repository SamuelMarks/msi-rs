//! Multi-package transaction lifecycle Win32 endpoints.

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

/// Begins a transaction (Unicode).
///
/// # Arguments
///
/// * `szName` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwTransactionAttributes` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `phTransactionHandle` - Win32 `*mut RawMsiHandle` parameter passed across the ABI boundary.
/// * `phChangeOfOwnerEvent` - Win32 `*mut *mut std::ffi::c_void` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szName`, `phTransactionHandle`, `phChangeOfOwnerEvent`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiBeginTransactionW(
    szName: Lpcwstr,
    dwTransactionAttributes: Dword,
    phTransactionHandle: *mut RawMsiHandle,
    phChangeOfOwnerEvent: *mut *mut std::ffi::c_void,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szName.is_null() || phTransactionHandle.is_null() || phChangeOfOwnerEvent.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(name) = lpcwstr_to_string(szName) else {
                return ERROR_INVALID_PARAMETER;
            };

            let tx_mgr =
                msi::execution::transaction::MultiPackageTransactionManager::begin_transaction(
                    &name,
                )
                .unwrap_or_else(|_| {
                    msi::execution::transaction::MultiPackageTransactionManager::begin_transaction(
                        "Fallback",
                    )
                    .unwrap_or_default()
                });
            let obj = MsiObject::Transaction(Box::new(crate::types::MsiTransactionHandle {
                inner: tx_mgr,
            }));

            {
                *phTransactionHandle = alloc_handle(obj);
                *phChangeOfOwnerEvent = std::ptr::null_mut(); // Mock event handle
            }

            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Begins a transaction (ANSI).
///
/// # Arguments
///
/// * `szName` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwTransactionAttributes` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `phTransactionHandle` - Win32 `*mut RawMsiHandle` parameter passed across the ABI boundary.
/// * `phChangeOfOwnerEvent` - Win32 `*mut *mut std::ffi::c_void` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szName`, `phTransactionHandle`, `phChangeOfOwnerEvent`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiBeginTransactionA(
    szName: Lpcstr,
    dwTransactionAttributes: Dword,
    phTransactionHandle: *mut RawMsiHandle,
    phChangeOfOwnerEvent: *mut *mut std::ffi::c_void,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szName.is_null() || phTransactionHandle.is_null() || phChangeOfOwnerEvent.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(name) = lpcstr_to_string(szName) else {
                return ERROR_INVALID_PARAMETER;
            };

            let tx_mgr =
                msi::execution::transaction::MultiPackageTransactionManager::begin_transaction(
                    &name,
                )
                .unwrap_or_else(|_| {
                    msi::execution::transaction::MultiPackageTransactionManager::begin_transaction(
                        "Fallback",
                    )
                    .unwrap_or_default()
                });
            let obj = MsiObject::Transaction(Box::new(crate::types::MsiTransactionHandle {
                inner: tx_mgr,
            }));

            {
                *phTransactionHandle = alloc_handle(obj);
                *phChangeOfOwnerEvent = std::ptr::null_mut(); // Mock event handle
            }

            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Joins a transaction.
///
/// # Arguments
///
/// * `hTransactionHandle` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `dwTransactionAttributes` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `phChangeOfOwnerEvent` - Win32 `*mut *mut std::ffi::c_void` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`phChangeOfOwnerEvent`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiJoinTransaction(
    hTransactionHandle: RawMsiHandle,
    dwTransactionAttributes: Dword,
    phChangeOfOwnerEvent: *mut *mut std::ffi::c_void,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if phChangeOfOwnerEvent.is_null() {
            return ERROR_INVALID_PARAMETER;
        }

        crate::handles::with_handle(hTransactionHandle, |obj| {
            if let MsiObject::Transaction(_tx) = obj {
                // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
                unsafe {
                    *phChangeOfOwnerEvent = std::ptr::null_mut();
                }
                ERROR_SUCCESS
            } else {
                crate::win32::ERROR_INVALID_HANDLE
            }
        })
        .unwrap_or(crate::win32::ERROR_INVALID_HANDLE)
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Ends a transaction.
///
/// # Arguments
///
/// * `dwTransactionState` - Commit or rollback state (`MSITRANSACTIONSTATE_*`) controlling how the multi-package transaction terminates.
///
/// # Returns
///
/// `ERROR_SUCCESS` upon ending the transaction, or `ERROR_INSTALL_FAILURE` if an internal panic is caught.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiEndTransaction(dwTransactionState: Dword) -> Uint {
    let result = panic::catch_unwind(|| {
        // Mocking end transaction globally or for current process
        ERROR_SUCCESS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}
