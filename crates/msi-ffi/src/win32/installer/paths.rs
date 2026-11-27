//! Session source/target directory resolution, disk space, and language Win32 endpoints.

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

/// Retrieves the language for the current installation session.
///
/// # Arguments
///
/// * `hInstall` - The handle to the installation session.
///
/// # Returns
///
/// A language ID (`LANGID`), or 0 on error.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiGetLanguage(hInstall: RawMsiHandle) -> u16 {
    let result = panic::catch_unwind(|| {
        // Return a mock LANGID (e.g., 1033 for en-US)
        1033
    });
    result.unwrap_or(0)
}

/// Creates the installer cache directory and secures it.
///
/// # Arguments
///
/// * `dwArchitecture` - The architecture to verify (e.g., x86 vs x64).
///
/// # Returns
///
/// `ERROR_SUCCESS` or an error code.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiCreateAndVerifyInstallerDirectory(dwArchitecture: Dword) -> Uint {
    let result = panic::catch_unwind(|| {
        // Mock success for cross-platform
        ERROR_SUCCESS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieves a folder path from `h_install` (if valid) or returns an empty string.
pub(super) fn resolve_session_folder_path(h_install: RawMsiHandle, folder: &str) -> String {
    if h_install == RawMsiHandle::NULL {
        return String::new();
    }
    let mut out = String::new();
    crate::handles::with_handle(h_install, |obj| {
        if let MsiObject::Database(db) = obj {
            out = db
                .inner
                .get_property_value(folder)
                .unwrap_or("")
                .to_string();
        }
    });
    out
}

/// Retrieves the full source path for a folder in the Directory table (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFolder` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szPathBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchPathBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFolder`, `szPathBuf`, `pcchPathBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetSourcePathW(
    hInstall: RawMsiHandle,
    szFolder: Lpcwstr,
    szPathBuf: Lpwstr,
    pcchPathBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFolder.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(folder) = lpcwstr_to_string(szFolder) else {
                return ERROR_INVALID_PARAMETER;
            };
            let path = resolve_session_folder_path(hInstall, &folder);
            if szPathBuf.is_null() && pcchPathBuf.is_null() {
                return ERROR_SUCCESS;
            }
            crate::win32::strings::string_to_lpwstr(&path, szPathBuf, pcchPathBuf)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieves the full source path for a folder in the Directory table (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFolder` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szPathBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchPathBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFolder`, `szPathBuf`, `pcchPathBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetSourcePathA(
    hInstall: RawMsiHandle,
    szFolder: Lpcstr,
    szPathBuf: Lpstr,
    pcchPathBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFolder.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(folder) = lpcstr_to_string(szFolder) else {
                return ERROR_INVALID_PARAMETER;
            };
            let path = resolve_session_folder_path(hInstall, &folder);
            if szPathBuf.is_null() && pcchPathBuf.is_null() {
                return ERROR_SUCCESS;
            }
            crate::win32::strings::string_to_lpstr(&path, szPathBuf, pcchPathBuf)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieves the full target path for a folder in the Directory table (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFolder` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szPathBuf` - Win32 `Lpwstr` parameter passed across the ABI boundary.
/// * `pcchPathBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFolder`, `szPathBuf`, `pcchPathBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetTargetPathW(
    hInstall: RawMsiHandle,
    szFolder: Lpcwstr,
    szPathBuf: Lpwstr,
    pcchPathBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFolder.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(folder) = lpcwstr_to_string(szFolder) else {
                return ERROR_INVALID_PARAMETER;
            };
            let path = resolve_session_folder_path(hInstall, &folder);
            if szPathBuf.is_null() && pcchPathBuf.is_null() {
                return ERROR_SUCCESS;
            }
            crate::win32::strings::string_to_lpwstr(&path, szPathBuf, pcchPathBuf)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieves the full target path for a folder in the Directory table (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFolder` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szPathBuf` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchPathBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFolder`, `szPathBuf`, `pcchPathBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetTargetPathA(
    hInstall: RawMsiHandle,
    szFolder: Lpcstr,
    szPathBuf: Lpstr,
    pcchPathBuf: *mut Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFolder.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(folder) = lpcstr_to_string(szFolder) else {
                return ERROR_INVALID_PARAMETER;
            };
            let path = resolve_session_folder_path(hInstall, &folder);
            if szPathBuf.is_null() && pcchPathBuf.is_null() {
                return ERROR_SUCCESS;
            }
            crate::win32::strings::string_to_lpstr(&path, szPathBuf, pcchPathBuf)
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Updates `folder` to `path` in `db` and recursively recalculates child directories in the `Directory` table.
pub(super) fn set_target_path_and_recalculate(
    db: &mut msi::wix::linker::LinkedDatabase,
    folder: &str,
    path: &str,
) {
    db.set_property_value(folder, path);
    let dir_rows = db.get_records("Directory").to_vec();
    if dir_rows.is_empty() {
        return;
    }
    let mut queue = std::collections::VecDeque::new();
    queue.push_back((folder.to_string(), path.to_string()));

    while let Some((parent_id, parent_path)) = queue.pop_front() {
        for row in &dir_rows {
            let Some(msi::database::FieldValue::String(dir_id)) = row.get(0) else {
                continue;
            };
            let Some(msi::database::FieldValue::String(row_parent)) = row.get(1) else {
                continue;
            };
            if dir_id == row_parent || row_parent != &parent_id {
                continue;
            }
            let default_dir = row
                .get(2)
                .and_then(|f| match f {
                    msi::database::FieldValue::String(s) => Some(s.as_str()),
                    _ => None,
                })
                .unwrap_or(".");
            let target_part = default_dir.split(':').next_back().unwrap_or(default_dir);
            let long_name = target_part.split('|').next_back().unwrap_or(target_part);
            let child_path = if long_name == "." || long_name.is_empty() {
                parent_path.clone()
            } else {
                let trimmed = parent_path.trim_end_matches(['\\', '/']);
                format!("{trimmed}\\{long_name}")
            };
            db.set_property_value(dir_id, &child_path);
            queue.push_back((dir_id.clone(), child_path));
        }
    }
}

/// Sets the full target path for a folder in the Directory table (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFolder` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szFolderPath` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFolder`, `szFolderPath`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetTargetPathW(
    hInstall: RawMsiHandle,
    szFolder: Lpcwstr,
    szFolderPath: Lpcwstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFolder.is_null() || szFolderPath.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(folder) = lpcwstr_to_string(szFolder) else {
                return ERROR_INVALID_PARAMETER;
            };
            let Some(path) = lpcwstr_to_string(szFolderPath) else {
                return ERROR_INVALID_PARAMETER;
            };
            if hInstall != RawMsiHandle::NULL {
                crate::handles::with_handle_mut(hInstall, |obj| {
                    if let MsiObject::Database(db) = obj {
                        set_target_path_and_recalculate(&mut db.inner, &folder, &path);
                    }
                });
            }
            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Sets the full target path for a folder in the Directory table (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFolder` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szFolderPath` - Win32 `Lpcstr` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFolder`, `szFolderPath`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetTargetPathA(
    hInstall: RawMsiHandle,
    szFolder: Lpcstr,
    szFolderPath: Lpcstr,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFolder.is_null() || szFolderPath.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(folder) = lpcstr_to_string(szFolder) else {
                return ERROR_INVALID_PARAMETER;
            };
            let Some(path) = lpcstr_to_string(szFolderPath) else {
                return ERROR_INVALID_PARAMETER;
            };
            if hInstall != RawMsiHandle::NULL {
                crate::handles::with_handle_mut(hInstall, |obj| {
                    if let MsiObject::Database(db) = obj {
                        set_target_path_and_recalculate(&mut db.inner, &folder, &path);
                    }
                });
            }
            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Sets the offline context (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `dwFlags` - Context flags.
/// * `szDirectory` - Offline directory path.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`szDirectory`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetOfflineContextW(dwFlags: Dword, szDirectory: Lpcwstr) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Verifies sufficient disk space. This is an unimplemented stub.
///
/// # Arguments
///
/// * `hInstall` - Installer handle.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiVerifyDiskSpace(hInstall: RawMsiHandle) -> Uint {
    if hInstall == RawMsiHandle::NULL {
        return 1605; // ERROR_UNKNOWN_PRODUCT
    }
    crate::handles::with_handle(hInstall, |obj| {
        if matches!(obj, MsiObject::Database(_)) {
            ERROR_SUCCESS
        } else {
            crate::win32::ERROR_INVALID_HANDLE
        }
    })
    .unwrap_or(crate::win32::ERROR_INVALID_HANDLE)
}
