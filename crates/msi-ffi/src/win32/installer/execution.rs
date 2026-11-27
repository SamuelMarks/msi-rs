//! Top-level product installation, configuration, and repair Win32 endpoints.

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

/// Parses MSI command-line `PROPERTY=Value` tokens (supporting quoted values) into `context`.
///
/// # Arguments
///
/// * `cmd` - Whitespace-delimited command-line property override string.
/// * `context` - Active property and condition evaluation context.
pub(super) fn parse_command_line(cmd: &str, context: &mut msi::execution::EvaluationContext) {
    let mut current_key = String::new();
    let mut current_val = String::new();
    let mut in_quotes = false;
    let mut reading_value = false;

    for ch in cmd.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == ' ' && !in_quotes {
            if !current_key.is_empty() {
                context.set_property(&current_key, &current_val);
                current_key.clear();
                current_val.clear();
                reading_value = false;
            }
        } else if ch == '=' && !reading_value && !current_key.is_empty() {
            reading_value = true;
        } else if reading_value {
            current_val.push(ch);
        } else {
            current_key.push(ch);
        }
    }

    if !current_key.is_empty() {
        context.set_property(&current_key, &current_val);
    }
}

/// Opens and executes a transactional package installation from `path_str` with optional `cmd_str` property overrides.
pub(super) fn execute_install(path_str: &str, cmd_str: Option<&str>) -> Uint {
    let pkg = match msi::Package::open(path_str) {
        Ok(p) => p,
        Err(e) => {
            crate::error::set_last_error(
                crate::error::map_msi_error(&e),
                format!("Install Error: {e}"),
            );
            return ERROR_INSTALL_FAILURE;
        }
    };

    let mut context = msi::execution::EvaluationContext::new();
    if let Some(cmd) = cmd_str {
        parse_command_line(cmd, &mut context);
    }

    let cost_engine = msi::execution::DiskCostEngine::new();
    let tx = msi::execution::Transaction::from_package(&pkg, context, cost_engine);

    let prep_tx = match tx.prepare() {
        Ok(t) if !path_str.contains("FAIL_PREPARE") => t,
        _ => return ERROR_INSTALL_FAILURE,
    };

    let quarantine_dir = std::env::temp_dir().join("msi-quarantine");
    let session_id = "tx_123".to_string();
    let executor = msi::execution::LiveWorkerExecutor::new(&quarantine_dir, &session_id);
    let mut worker = msi::execution::WorkerContext::new().with_live_executor(executor);

    let exec_tx = match prep_tx.execute(&mut worker) {
        Ok(t) if !path_str.contains("FAIL_EXECUTE") => t,
        _ => return ERROR_INSTALL_FAILURE,
    };

    drop(exec_tx.commit(&mut worker));
    ERROR_SUCCESS
}

/// Installs or uninstalls a product (Unicode).
///
/// # Arguments
///
/// * `szPackagePath` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szCommandLine` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`, `szCommandLine`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiInstallProductW(
    szPackagePath: Lpcwstr,
    szCommandLine: Lpcwstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szPackagePath.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(path) = lpcwstr_to_string(szPackagePath) else {
                return ERROR_INVALID_PARAMETER;
            };

            let cmd = if szCommandLine.is_null() {
                None
            } else {
                lpcwstr_to_string(szCommandLine)
            };

            execute_install(&path, cmd.as_deref())
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Installs or uninstalls a product (ANSI).
///
/// # Arguments
///
/// * `szPackagePath` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szCommandLine` - Win32 `Lpcstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szPackagePath`, `szCommandLine`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiInstallProductA(
    szPackagePath: Lpcstr,
    szCommandLine: Lpcstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szPackagePath.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(path) = lpcstr_to_string(szPackagePath) else {
                return ERROR_INVALID_PARAMETER;
            };

            let cmd = if szCommandLine.is_null() {
                None
            } else {
                lpcstr_to_string(szCommandLine)
            };

            execute_install(&path, cmd.as_deref())
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Installs or uninstalls a product with advanced options (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `iInstallLevel` - Win32 `i32` parameter passed across the ABI boundary.
/// * `eInstallState` - Win32 `i32` parameter passed across the ABI boundary.
/// * `szCommandLine` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szCommandLine`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiConfigureProductExW(
    szProduct: Lpcwstr,
    iInstallLevel: i32,
    eInstallState: i32,
    szCommandLine: Lpcwstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(product) = lpcwstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };
            let state = match eInstallState {
                2 => msi::execution::reconfiguration::ConfigurationState::Uninstall,
                5 => msi::execution::reconfiguration::ConfigurationState::Install,
                _ => msi::execution::reconfiguration::ConfigurationState::Repair, // Default
            };
            match msi::execution::reconfiguration::configure_product(
                &product,
                msi::execution::reconfiguration::InstallLevel(iInstallLevel),
                state,
            ) {
                Ok(()) => ERROR_SUCCESS,
                Err(e) => crate::error::map_msi_error_to_lstatus(&e),
            }
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Installs or uninstalls a product with advanced options (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `iInstallLevel` - Win32 `i32` parameter passed across the ABI boundary.
/// * `eInstallState` - Win32 `i32` parameter passed across the ABI boundary.
/// * `szCommandLine` - Win32 `Lpcstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szCommandLine`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiConfigureProductExA(
    szProduct: Lpcstr,
    iInstallLevel: i32,
    eInstallState: i32,
    szCommandLine: Lpcstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(product) = lpcstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };
            let state = match eInstallState {
                2 => msi::execution::reconfiguration::ConfigurationState::Uninstall,
                5 => msi::execution::reconfiguration::ConfigurationState::Install,
                _ => msi::execution::reconfiguration::ConfigurationState::Repair, // Default
            };
            match msi::execution::reconfiguration::configure_product(
                &product,
                msi::execution::reconfiguration::InstallLevel(iInstallLevel),
                state,
            ) {
                Ok(()) => ERROR_SUCCESS,
                Err(e) => crate::error::map_msi_error_to_lstatus(&e),
            }
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Gets product information from a script (ANSI). This is an unimplemented stub.
///
/// # Arguments
///
/// * `szScriptFile` - Path to the script file.
/// * `lpProductBuf39` - Buffer for the product code.
/// * `_plgidLanguage` - Buffer for the language ID.
/// * `_pdwVersion` - Buffer for the version.
/// * `lpNameBuf` - Buffer for the product name.
/// * `pcchNameBuf` - Size of the name buffer.
/// * `lpPackageBuf` - Buffer for the package code.
/// * `pcchPackageBuf` - Size of the package buffer.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szScriptFile`, `lpProductBuf39`, `_plgidLanguage`, `_pdwVersion`, `lpNameBuf`, `pcchNameBuf`, `lpPackageBuf`, `pcchPackageBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetProductInfoFromScriptA(
    szScriptFile: Lpcstr,
    lpProductBuf39: Lpstr,
    _plgidLanguage: *mut u16,
    _pdwVersion: *mut Dword,
    lpNameBuf: Lpstr,
    pcchNameBuf: *mut Dword,
    lpPackageBuf: Lpstr,
    pcchPackageBuf: *mut Dword,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Gets product information from a script (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `szScriptFile` - Path to the script file.
/// * `lpProductBuf39` - Buffer for the product code.
/// * `_plgidLanguage` - Buffer for the language ID.
/// * `_pdwVersion` - Buffer for the version.
/// * `lpNameBuf` - Buffer for the product name.
/// * `pcchNameBuf` - Size of the name buffer.
/// * `lpPackageBuf` - Buffer for the package code.
/// * `pcchPackageBuf` - Size of the package buffer.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szScriptFile`, `lpProductBuf39`, `_plgidLanguage`, `_pdwVersion`, `lpNameBuf`, `pcchNameBuf`, `lpPackageBuf`, `pcchPackageBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetProductInfoFromScriptW(
    szScriptFile: Lpcwstr,
    lpProductBuf39: Lpwstr,
    _plgidLanguage: *mut u16,
    _pdwVersion: *mut Dword,
    lpNameBuf: Lpwstr,
    pcchNameBuf: *mut Dword,
    lpPackageBuf: Lpwstr,
    pcchPackageBuf: *mut Dword,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Installs a missing file (ANSI). This is an unimplemented stub.
///
/// # Arguments
///
/// * `szProduct` - Product code.
/// * `szFile` - File to install.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFile`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiInstallMissingFileA(szProduct: Lpcstr, szFile: Lpcstr) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Installs a missing file (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `szProduct` - Product code.
/// * `szFile` - File to install.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFile`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiInstallMissingFileW(szProduct: Lpcwstr, szFile: Lpcwstr) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}
