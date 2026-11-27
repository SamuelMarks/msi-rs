//! Database Win32 `stdcall` API endpoints.
//!
//! Provides `MsiOpenDatabaseA/W` and `MsiDatabaseOpenViewA/W`.

use std::panic;

use crate::handles::{alloc_handle, with_handle, MsiObject, RawMsiHandle};
use crate::types::MsiDatabaseHandle;
use crate::win32::strings::{lpcstr_to_string, lpcwstr_to_string};
use crate::win32::{
    Lpcstr, Lpcwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER,
    ERROR_SUCCESS,
};

// Win32 constants for OpenDatabase
/// Read-only.
pub const MSIDBOPEN_READONLY: Lpcwstr = 0 as Lpcwstr;
/// Transact mode.
pub const MSIDBOPEN_TRANSACT: Lpcwstr = 1 as Lpcwstr;
/// Direct mode.
pub const MSIDBOPEN_DIRECT: Lpcwstr = 2 as Lpcwstr;
/// Create mode.
pub const MSIDBOPEN_CREATE: Lpcwstr = 3 as Lpcwstr;
/// Create direct mode.
pub const MSIDBOPEN_CREATEDIRECT: Lpcwstr = 4 as Lpcwstr;

/// Shared implementation for `MsiOpenDatabaseA/W`.
fn open_database_inner(
    path: Option<String>,
    persist: usize,
    ph_database: *mut RawMsiHandle,
) -> Uint {
    if ph_database.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(path) = path else {
        return ERROR_INVALID_PARAMETER;
    };
    let is_write = persist == MSIDBOPEN_TRANSACT as usize
        || persist == MSIDBOPEN_DIRECT as usize
        || persist == MSIDBOPEN_CREATE as usize
        || persist == MSIDBOPEN_CREATEDIRECT as usize;
    let state = if is_write {
        MSIDBSTATE_WRITE
    } else {
        MSIDBSTATE_READ
    };
    let mut db = msi::package::Package::open(&path)
        .map(|pkg| pkg.database().clone())
        .unwrap_or_default();
    db.backing_path = Some(path);

    let obj = MsiObject::Database(MsiDatabaseHandle { inner: db, state });
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        *ph_database = alloc_handle(obj);
    }
    ERROR_SUCCESS
}

/// Shared implementation for `MsiDatabaseOpenViewA/W`.
fn database_open_view_inner(
    h_database: RawMsiHandle,
    query_str: Option<String>,
    ph_view: *mut RawMsiHandle,
) -> Uint {
    if ph_view.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(query_str) = query_str else {
        return ERROR_INVALID_PARAMETER;
    };
    let valid =
        with_handle(h_database, |obj| matches!(obj, MsiObject::Database(_))).unwrap_or(false);
    if valid {
        let view = crate::types::MsiViewHandle {
            database_handle: h_database,
            query: query_str,
            fetched_records: std::collections::VecDeque::new(),
            last_error_column: None,
        };
        // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
        unsafe {
            *ph_view = alloc_handle(MsiObject::View(view));
        }
        ERROR_SUCCESS
    } else {
        ERROR_INVALID_HANDLE
    }
}

/// Opens a database for data access in Unicode (`W`).
///
/// # Arguments
///
/// * `szDatabasePath` - The path to the database.
/// * `szPersist` - Persistence mode.
/// * `phDatabase` - Pointer to a variable that receives the database handle.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_PARAMETER`
///
/// # Safety
///
/// All non-null pointer parameters (`szDatabasePath`, `szPersist`, `phDatabase`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiOpenDatabaseW(
    szDatabasePath: Lpcwstr,
    szPersist: Lpcwstr,
    phDatabase: *mut RawMsiHandle,
) -> Uint {
    panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            open_database_inner(
                lpcwstr_to_string(szDatabasePath),
                szPersist as usize,
                phDatabase,
            )
        }
    })
    .unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Opens a database for data access in ANSI (`A`).
///
/// # Arguments
///
/// * `szDatabasePath` - The path to the database.
/// * `szPersist` - Persistence mode.
/// * `phDatabase` - Pointer to a variable that receives the database handle.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_PARAMETER`
///
/// # Safety
///
/// All non-null pointer parameters (`szDatabasePath`, `szPersist`, `phDatabase`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiOpenDatabaseA(
    szDatabasePath: Lpcstr,
    szPersist: Lpcstr,
    phDatabase: *mut RawMsiHandle,
) -> Uint {
    panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            open_database_inner(
                lpcstr_to_string(szDatabasePath),
                szPersist as usize,
                phDatabase,
            )
        }
    })
    .unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Prepares a database query and creates a view object in Unicode (`W`).
///
/// # Arguments
///
/// * `hDatabase` - The database handle.
/// * `szQuery` - SQL query string.
/// * `phView` - Pointer to a variable that receives the view handle.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_HANDLE`, `ERROR_INVALID_PARAMETER`
///
/// # Safety
///
/// All non-null pointer parameters (`szQuery`, `phView`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiDatabaseOpenViewW(
    hDatabase: RawMsiHandle,
    szQuery: Lpcwstr,
    phView: *mut RawMsiHandle,
) -> Uint {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        panic::catch_unwind(|| {
            database_open_view_inner(hDatabase, lpcwstr_to_string(szQuery), phView)
        })
        .unwrap_or(ERROR_INSTALL_FAILURE)
    }
}

/// Prepares a database query and creates a view object in ANSI (`A`).
///
/// # Arguments
///
/// * `hDatabase` - The database handle.
/// * `szQuery` - SQL query string.
/// * `phView` - Pointer to a variable that receives the view handle.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_HANDLE`, `ERROR_INVALID_PARAMETER`
///
/// # Safety
///
/// All non-null pointer parameters (`szQuery`, `phView`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiDatabaseOpenViewA(
    hDatabase: RawMsiHandle,
    szQuery: Lpcstr,
    phView: *mut RawMsiHandle,
) -> Uint {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        panic::catch_unwind(|| {
            database_open_view_inner(hDatabase, lpcstr_to_string(szQuery), phView)
        })
        .unwrap_or(ERROR_INSTALL_FAILURE)
    }
}

/// The database state.
pub type Msidbstate = i32;

/// An invalid handle was passed to the function.
pub const MSIDBSTATE_ERROR: Msidbstate = -1;
/// The database is open read-only.
pub const MSIDBSTATE_READ: Msidbstate = 0;
/// The database is open read/write.
pub const MSIDBSTATE_WRITE: Msidbstate = 1;

/// Returns the state of the database.
///
/// # Arguments
///
/// * `hDatabase` - The database handle.
///
/// # Returns
///
/// The database state as `MSIDBSTATE_READ` or `MSIDBSTATE_WRITE`, or `MSIDBSTATE_ERROR` on failure.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiGetDatabaseState(hDatabase: RawMsiHandle) -> Msidbstate {
    let result = panic::catch_unwind(|| {
        let state = with_handle(hDatabase, |obj| {
            if let MsiObject::Database(db) = obj {
                Some(db.state)
            } else {
                None
            }
        })
        .flatten();

        state.unwrap_or(MSIDBSTATE_ERROR)
    });

    result.unwrap_or(MSIDBSTATE_ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises `MSIDBOPEN_CREATE`, `MSIDBOPEN_CREATEDIRECT`, and `MSIDBOPEN_DIRECT` write-mode states.
    fn assert_database_open_write_modes(valid_w: &[u16], valid_a: &[u8]) {
        // SAFETY: Valid NUL-terminated UTF-16 and ASCII paths passed to `MsiOpenDatabase*` and `MsiDatabaseOpenView*`.
        unsafe {
            let mut handle = RawMsiHandle::NULL;
            let h_rec = alloc_handle(MsiObject::Record(crate::types::MsiRecordHandle {
                inner: msi::database::tables::record::Record::new(),
            }));
            assert_eq!(
                MsiDatabaseOpenViewW(h_rec, valid_w.as_ptr(), &raw mut handle),
                ERROR_INVALID_HANDLE
            );
            assert_eq!(
                MsiDatabaseOpenViewA(h_rec, valid_a.as_ptr().cast::<i8>(), &raw mut handle),
                ERROR_INVALID_HANDLE
            );
            assert_eq!(MsiGetDatabaseState(h_rec), MSIDBSTATE_ERROR);
            assert!(crate::handles::close_handle(h_rec));

            let create_path_w: Vec<u16> = "create_test.msi"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let direct_path_w: Vec<u16> = "direct_test.msi"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let create_path_a = std::ffi::CString::new("create_test.msi").unwrap_or_default();
            let direct_path_a = std::ffi::CString::new("direct_test.msi").unwrap_or_default();

            for (pw, mode) in [
                (create_path_w.as_ptr(), MSIDBOPEN_CREATE),
                (direct_path_w.as_ptr(), MSIDBOPEN_CREATEDIRECT),
                (direct_path_w.as_ptr(), MSIDBOPEN_DIRECT),
            ] {
                let mut h_db = RawMsiHandle::NULL;
                assert_eq!(MsiOpenDatabaseW(pw, mode, &raw mut h_db), ERROR_SUCCESS);
                assert_eq!(MsiGetDatabaseState(h_db), MSIDBSTATE_WRITE);
                assert!(crate::handles::close_handle(h_db));
            }

            for (pa, mode) in [
                (create_path_a.as_ptr(), MSIDBOPEN_CREATE.cast::<i8>()),
                (direct_path_a.as_ptr(), MSIDBOPEN_CREATEDIRECT.cast::<i8>()),
            ] {
                let mut h_db_a = RawMsiHandle::NULL;
                assert_eq!(MsiOpenDatabaseA(pa, mode, &raw mut h_db_a), ERROR_SUCCESS);
                assert!(crate::handles::close_handle(h_db_a));
            }

            drop(std::fs::remove_file("create_test.msi"));
            drop(std::fs::remove_file("direct_test.msi"));
        }
    }

    /// Tests `MsiOpenDatabase*`, `MsiDatabaseOpenView*`, and `MsiGetDatabaseState` FFI exports.
    #[test]
    fn test_database_stubs() {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            let mut handle = RawMsiHandle::NULL;
            let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
            let valid_a = b"path\0";
            let valid_a_ptr = valid_a.as_ptr().cast::<i8>();

            assert_eq!(
                MsiOpenDatabaseW(std::ptr::null(), std::ptr::null(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiOpenDatabaseA(std::ptr::null(), std::ptr::null(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiDatabaseOpenViewW(RawMsiHandle::NULL, std::ptr::null(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiDatabaseOpenViewA(RawMsiHandle::NULL, std::ptr::null(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiOpenDatabaseW(valid_w.as_ptr(), std::ptr::null(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiOpenDatabaseA(valid_a_ptr, std::ptr::null(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiDatabaseOpenViewW(RawMsiHandle::NULL, valid_w.as_ptr(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiDatabaseOpenViewA(RawMsiHandle::NULL, valid_a_ptr, std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiOpenDatabaseW(std::ptr::null(), std::ptr::null(), &raw mut handle),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiOpenDatabaseA(std::ptr::null(), std::ptr::null(), &raw mut handle),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiDatabaseOpenViewW(RawMsiHandle::NULL, std::ptr::null(), &raw mut handle),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiDatabaseOpenViewA(RawMsiHandle::NULL, std::ptr::null(), &raw mut handle),
                ERROR_INVALID_PARAMETER
            );

            assert_eq!(
                MsiOpenDatabaseW(valid_w.as_ptr(), MSIDBOPEN_READONLY, &raw mut handle),
                ERROR_SUCCESS
            );
            let h_db3 = handle;
            assert_eq!(
                MsiDatabaseOpenViewW(RawMsiHandle::NULL, valid_w.as_ptr(), &raw mut handle),
                ERROR_INVALID_HANDLE
            );
            assert_eq!(
                MsiDatabaseOpenViewW(h_db3, valid_w.as_ptr(), &raw mut handle),
                ERROR_SUCCESS
            );
            assert!(crate::handles::close_handle(handle));
            assert!(crate::handles::close_handle(h_db3));

            assert_eq!(
                MsiOpenDatabaseA(valid_a_ptr, std::ptr::null(), &raw mut handle),
                ERROR_SUCCESS
            );
            let h_db4 = handle;
            assert_eq!(
                MsiDatabaseOpenViewA(RawMsiHandle::NULL, valid_a_ptr, &raw mut handle),
                ERROR_INVALID_HANDLE
            );
            assert_eq!(
                MsiDatabaseOpenViewA(h_db4, valid_a_ptr, &raw mut handle),
                ERROR_SUCCESS
            );
            assert!(crate::handles::close_handle(handle));
            assert_eq!(MsiGetDatabaseState(RawMsiHandle::NULL), MSIDBSTATE_ERROR);
            assert_eq!(MsiGetDatabaseState(h_db4), MSIDBSTATE_READ);
            assert!(crate::handles::close_handle(h_db4));

            assert_eq!(
                MsiOpenDatabaseW(valid_w.as_ptr(), MSIDBOPEN_TRANSACT, &raw mut handle),
                ERROR_SUCCESS
            );
            let h_db5 = handle;
            assert_eq!(MsiGetDatabaseState(h_db5), MSIDBSTATE_WRITE);
            assert!(crate::handles::close_handle(h_db5));

            assert_database_open_write_modes(&valid_w, valid_a);
        }
    }
}
