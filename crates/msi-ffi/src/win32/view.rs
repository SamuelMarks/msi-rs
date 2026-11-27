//! SQL View Win32 `stdcall` API endpoints.
//!
//! Provides `MsiViewExecute`, `MsiViewFetch`, `MsiViewClose`, `MsiViewGetColumnInfo`, `MsiViewGetError`.

use std::panic;

use crate::handles::RawMsiHandle;
use crate::win32::strings::{string_to_lpstr, string_to_lpwstr};
use crate::win32::{
    Dword, Lpstr, Lpwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_HANDLE,
    ERROR_INVALID_PARAMETER, ERROR_SUCCESS,
};

/// Modifies a view.
pub const MSIMODIFY_SEEK: i32 = -1;
/// Refreshes the information in the supplied record.
pub const MSIMODIFY_REFRESH: i32 = 0;
/// Inserts a record.
pub const MSIMODIFY_INSERT: i32 = 1;
/// Updates an existing record.
pub const MSIMODIFY_UPDATE: i32 = 2;
/// Writes current data to the cursor.
pub const MSIMODIFY_ASSIGN: i32 = 3;
/// Updates or inserts a record.
pub const MSIMODIFY_REPLACE: i32 = 4;
/// Inserts or validates a record in a merge operation.
pub const MSIMODIFY_MERGE: i32 = 5;
/// Deletes a record.
pub const MSIMODIFY_DELETE: i32 = 6;
/// Inserts a temporary record.
pub const MSIMODIFY_INSERT_TEMPORARY: i32 = 7;
/// Validates a record.
pub const MSIMODIFY_VALIDATE: i32 = 8;
/// Validates a new record.
pub const MSIMODIFY_VALIDATE_NEW: i32 = 9;
/// Validates fields of a fetched record.
pub const MSIMODIFY_VALIDATE_FIELD: i32 = 10;
/// Validates a record before deleting it.
pub const MSIMODIFY_VALIDATE_DELETE: i32 = 11;

// We don't have a View variant in MsiObject yet, but we define the signatures.

/// Validates a view execution and returns any error that occurred.
///
/// # Arguments
///
/// * `hView` - The view handle.
/// * `szColumnNameBuffer` - Buffer to receive the column name.
/// * `pcchBuf` - In/Out parameter for the buffer length.
///
/// # Returns
///
/// An `MSIDBERROR` enum value. `MSIDBERROR_NOERROR` (0) on success, or negative on failure.
///
/// # Safety
///
/// All non-null pointer parameters (`szColumnNameBuffer`, `pcchBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiViewGetErrorW(
    hView: RawMsiHandle,
    szColumnNameBuffer: Lpwstr,
    pcchBuf: *mut Dword,
) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if hView == RawMsiHandle::NULL {
                return -3; // MSIDBERROR_INVALIDARG
            }

            crate::handles::with_handle(hView, |obj| {
                if let crate::handles::MsiObject::View(view) = obj {
                    view.last_error_column.as_ref().map_or_else(
                        || {
                            string_to_lpwstr("", szColumnNameBuffer, pcchBuf);
                            0
                        },
                        |col_name| {
                            string_to_lpwstr(col_name, szColumnNameBuffer, pcchBuf);
                            -1
                        },
                    )
                } else {
                    -3 // MSIDBERROR_INVALIDARG
                }
            })
            .unwrap_or(-3)
        }
    });

    result.unwrap_or(-1) // MSIDBERROR_ERROR
}

/// Validates a view execution and returns any error that occurred (ANSI).
///
/// # Arguments
///
/// * `hView` - Win32 `RawMsiHandle` parameter passed across the ABI boundary.
/// * `szColumnNameBuffer` - Win32 `Lpstr` parameter passed across the ABI boundary.
/// * `pcchBuf` - Win32 `*mut Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szColumnNameBuffer`, `pcchBuf`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiViewGetErrorA(
    hView: RawMsiHandle,
    szColumnNameBuffer: Lpstr,
    pcchBuf: *mut Dword,
) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if hView == RawMsiHandle::NULL {
                return -3; // MSIDBERROR_INVALIDARG
            }

            crate::handles::with_handle(hView, |obj| {
                if let crate::handles::MsiObject::View(view) = obj {
                    view.last_error_column.as_ref().map_or_else(
                        || {
                            string_to_lpstr("", szColumnNameBuffer, pcchBuf);
                            0
                        },
                        |col_name| {
                            string_to_lpstr(col_name, szColumnNameBuffer, pcchBuf);
                            -1
                        },
                    )
                } else {
                    -3 // MSIDBERROR_INVALIDARG
                }
            })
            .unwrap_or(-3)
        }
    });

    result.unwrap_or(-1) // MSIDBERROR_ERROR
}

/// Executes a SQL view query against its associated database.
///
/// # Arguments
///
/// * `hView` - Handle to the view prepared via `MsiDatabaseOpenView`.
/// * `hRecord` - Optional handle to a parameter record supplying `?` placeholder values (`0` if none).
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_HANDLE`, or `1627` (`ERROR_FUNCTION_FAILED`) on SQL execution failure.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiViewExecute(
    hView: RawMsiHandle,
    hRecord: RawMsiHandle, // 0 if no params
) -> Uint {
    let result = panic::catch_unwind(|| {
        if hView == RawMsiHandle::NULL {
            return ERROR_INVALID_HANDLE;
        }

        let mut query_copy = String::new();
        let mut db_handle = 0;

        let v_res = crate::handles::with_handle(hView, |obj| {
            if let crate::handles::MsiObject::View(v) = obj {
                query_copy.clone_from(&v.query);
                db_handle = v.database_handle.as_u32();
                ERROR_SUCCESS
            } else {
                ERROR_INVALID_HANDLE
            }
        });

        if v_res.unwrap_or(ERROR_INVALID_HANDLE) != ERROR_SUCCESS || db_handle == 0 {
            return ERROR_INVALID_HANDLE;
        }

        let mut params = Vec::new();
        let mut param_record_copy: Option<msi::database::tables::record::Record> = None;
        if hRecord != RawMsiHandle::NULL {
            let r_res = crate::handles::with_handle(hRecord, |obj| {
                if let crate::handles::MsiObject::Record(r) = obj {
                    let slice = r.inner.fields();
                    params = slice.get(1..).unwrap_or(slice).to_vec();
                    param_record_copy = Some(r.inner.clone());
                    ERROR_SUCCESS
                } else {
                    ERROR_INVALID_HANDLE
                }
            });
            if r_res.unwrap_or(ERROR_INVALID_HANDLE) != ERROR_SUCCESS {
                return ERROR_INVALID_HANDLE;
            }
        }

        let mut fetched = std::collections::VecDeque::new();
        let mut exec_status = ERROR_SUCCESS;

        let db_res = crate::handles::with_handle_mut(db_handle, |obj| {
            let crate::handles::MsiObject::Database(db) = obj else {
                return ERROR_INVALID_HANDLE;
            };
            let Ok(q_res) =
                msi::database::sql::executor::execute_sql(&mut db.inner, &query_copy, &params)
            else {
                exec_status = 1627; // ERROR_FUNCTION_FAILED
                return ERROR_SUCCESS;
            };
            if let Some(ref prec) = param_record_copy {
                if let (Some(msi::database::FieldValue::String(name)), Some(stream_bytes)) =
                    (prec.get(1), prec.get_stream_bytes(2))
                {
                    if query_copy.contains("_Streams") {
                        db.inner
                            .embedded_cabinets
                            .insert(name.clone(), stream_bytes.to_vec());
                    } else if query_copy.contains("_Storages") {
                        db.inner
                            .embedded_storages
                            .insert(name.clone(), stream_bytes.to_vec());
                    }
                }
            }
            if let msi::database::sql::executor::QueryResult::Select { rows, .. } = q_res {
                for row in rows {
                    let mut fields = vec![msi::database::FieldValue::Null];
                    fields.extend(row.fields().iter().cloned());
                    let mut rec1 = msi::database::tables::record::Record::with_fields(fields);
                    for col_idx in 0..row.len() {
                        if let Some(sb) = row.get_stream_bytes(col_idx) {
                            rec1.set_stream_bytes(col_idx.saturating_add(1), sb.to_vec());
                        }
                    }
                    fetched.push_back(rec1);
                }
            }
            ERROR_SUCCESS
        });

        if db_res.unwrap_or(ERROR_INVALID_HANDLE) != ERROR_SUCCESS {
            return ERROR_INVALID_HANDLE;
        }

        crate::handles::with_view_handle_mut(hView, |v| {
            v.fetched_records = fetched;
        });

        exec_status
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Fetches the next sequential record from an executed view.
///
/// # Arguments
///
/// * `hView` - Handle to the view.
/// * `phRecord` - Out pointer receiving a newly allocated `RawMsiHandle` for the fetched record.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_PARAMETER`, `ERROR_INVALID_HANDLE`, or `ERROR_NO_MORE_ITEMS` (`259`).
///
/// # Safety
///
/// All non-null pointer parameters (`phRecord`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiViewFetch(
    hView: RawMsiHandle,
    phRecord: *mut RawMsiHandle,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if phRecord.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        if hView == RawMsiHandle::NULL {
            return ERROR_INVALID_HANDLE;
        }

        let mut next_rec = None;
        let v_res = crate::handles::with_handle_mut(hView, |obj| {
            if let crate::handles::MsiObject::View(v) = obj {
                next_rec = v.fetched_records.pop_front();
                ERROR_SUCCESS
            } else {
                ERROR_INVALID_HANDLE
            }
        });

        if v_res.unwrap_or(ERROR_INVALID_HANDLE) != ERROR_SUCCESS {
            return ERROR_INVALID_HANDLE;
        }

        if let Some(rec) = next_rec {
            let h = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
                crate::types::MsiRecordHandle { inner: rec },
            ));
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                *phRecord = h;
            }
            ERROR_SUCCESS
        } else {
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                *phRecord = RawMsiHandle::NULL;
            }
            crate::win32::ERROR_NO_MORE_ITEMS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Extracts the primary table name from a `SELECT` SQL query string.
fn extract_select_table_name(query: &str) -> Option<String> {
    use msi::database::sql::ast::Statement;
    use msi::database::sql::lexer::Lexer;
    use msi::database::sql::parser::Parser;

    let mut lexer = Lexer::new(query);
    let tokens = lexer.tokenize().ok()?;
    let mut parser = Parser::new(tokens);
    match parser.parse() {
        Ok(Statement::Select { table, .. }) => Some(table.0),
        _ => None,
    }
}

/// Modifies a view using a record and an `MSIMODIFY_*` mode.
///
/// Handles both 0-based internal records and 1-based Win32 `MsiCreateRecord` records (where field `0` is the format string).
///
/// # Arguments
///
/// * `hView` - Handle to the view.
/// * `eModifyMode` - Modification mode (`MSIMODIFY_SEEK` `-1` through `MSIMODIFY_VALIDATE_DELETE` `11`).
/// * `hRecord` - Handle to the record supplying column values.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_HANDLE`, `ERROR_INVALID_DATA` (`13`), or `ERROR_FUNCTION_FAILED` (`1627`).
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiViewModify(
    hView: RawMsiHandle,
    eModifyMode: i32,
    hRecord: RawMsiHandle,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if hView == RawMsiHandle::NULL || hRecord == RawMsiHandle::NULL {
            return ERROR_INVALID_HANDLE;
        }

        let mut query_copy = String::new();
        let mut db_handle = 0;

        let v_res = crate::handles::with_handle(hView, |obj| {
            if let crate::handles::MsiObject::View(v) = obj {
                query_copy.clone_from(&v.query);
                db_handle = v.database_handle.as_u32();
                ERROR_SUCCESS
            } else {
                ERROR_INVALID_HANDLE
            }
        });

        if v_res.unwrap_or(ERROR_INVALID_HANDLE) != ERROR_SUCCESS || db_handle == 0 {
            return ERROR_INVALID_HANDLE;
        }

        let mut record_copy = None;
        let r_res = crate::handles::with_handle(hRecord, |obj| {
            if let crate::handles::MsiObject::Record(r) = obj {
                record_copy = Some(r.inner.clone());
                ERROR_SUCCESS
            } else {
                ERROR_INVALID_HANDLE
            }
        });

        if r_res.unwrap_or(ERROR_INVALID_HANDLE) != ERROR_SUCCESS {
            return ERROR_INVALID_HANDLE;
        }

        let raw_record = record_copy.unwrap_or_default();
        let Some(table_name) = extract_select_table_name(&query_copy) else {
            return 13; // ERROR_INVALID_DATA
        };

        let mut res_status = ERROR_SUCCESS;
        let mut err_msg = None;
        let mut was_one_based = false;
        let mut mutated_record = raw_record.clone();

        crate::handles::with_handle_mut(db_handle, |obj| {
            if let crate::handles::MsiObject::Database(db) = obj {
                let col_count = db
                    .inner
                    .catalog
                    .get_table(&table_name)
                    .map_or(0, |s| s.columns.len());
                if col_count > 0
                    && raw_record.len() == col_count.saturating_add(1)
                    && matches!(raw_record.get(0), Some(msi::database::FieldValue::Null))
                {
                    was_one_based = true;
                    mutated_record = msi::database::tables::record::Record::with_fields(
                        raw_record.fields().get(1..).unwrap_or_default().to_vec(),
                    );
                }
                match db
                    .inner
                    .execute_mutation(&table_name, &mut mutated_record, eModifyMode)
                {
                    Ok(()) => res_status = ERROR_SUCCESS,
                    Err(e) => {
                        res_status = 1627; // ERROR_FUNCTION_FAILED
                        err_msg = Some(e.to_string());
                    }
                }
            } else {
                res_status = ERROR_INVALID_HANDLE;
            }
        });

        crate::handles::with_view_handle_mut(hView, |view| {
            view.last_error_column = err_msg;
        });

        if res_status == ERROR_SUCCESS {
            let mut fields = if was_one_based {
                vec![msi::database::FieldValue::Null]
            } else {
                Vec::new()
            };
            fields.extend(mutated_record.fields().iter().cloned());
            let updated_rec = msi::database::tables::record::Record::with_fields(fields);
            crate::handles::with_record_handle_mut(hRecord, |r| {
                r.inner = updated_rec;
            });
        }

        res_status
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Releases the result set for an executed view so it can be re-executed.
///
/// # Arguments
///
/// * `hView` - Handle to the view.
///
/// # Returns
///
/// `ERROR_SUCCESS` if `hView` is a valid view handle, or `ERROR_INVALID_HANDLE`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiViewClose(hView: RawMsiHandle) -> Uint {
    let result = panic::catch_unwind(|| {
        if hView == RawMsiHandle::NULL {
            return ERROR_INVALID_HANDLE;
        }
        crate::handles::with_handle_mut(hView, |obj| {
            if let crate::handles::MsiObject::View(v) = obj {
                v.fetched_records.clear();
                ERROR_SUCCESS
            } else {
                ERROR_INVALID_HANDLE
            }
        })
        .unwrap_or(ERROR_INVALID_HANDLE)
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Returns a record containing column names (`MSICOLINFO_NAMES = 0`) or definitions (`MSICOLINFO_TYPES = 1`).
///
/// # Arguments
///
/// * `hView` - Handle to the view.
/// * `eColumnInfo` - `0` (`MSICOLINFO_NAMES`) for column names, or `1` (`MSICOLINFO_TYPES`) for MSI type descriptors (e.g., `s72`, `i4`, `v0`).
/// * `phRecord` - Out pointer receiving a newly allocated `RawMsiHandle` for the column info record.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_HANDLE`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// All non-null pointer parameters (`phRecord`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiViewGetColumnInfo(
    hView: RawMsiHandle,
    eColumnInfo: Uint,
    phRecord: *mut RawMsiHandle,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if phRecord.is_null() || eColumnInfo > 1 {
            return ERROR_INVALID_PARAMETER;
        }
        if hView == RawMsiHandle::NULL {
            return ERROR_INVALID_HANDLE;
        }

        let mut query_copy = String::new();
        let mut db_handle = 0;
        let v_res = crate::handles::with_handle(hView, |obj| {
            if let crate::handles::MsiObject::View(v) = obj {
                query_copy.clone_from(&v.query);
                db_handle = v.database_handle.as_u32();
                ERROR_SUCCESS
            } else {
                ERROR_INVALID_HANDLE
            }
        });
        if v_res.unwrap_or(ERROR_INVALID_HANDLE) != ERROR_SUCCESS || db_handle == 0 {
            return ERROR_INVALID_HANDLE;
        }

        let Some(table_name) = extract_select_table_name(&query_copy) else {
            return ERROR_INVALID_HANDLE;
        };

        let mut cols = Vec::new();
        let db_res = crate::handles::with_handle(db_handle, |obj| {
            if let crate::handles::MsiObject::Database(db) = obj {
                cols = db
                    .inner
                    .catalog
                    .get_table(&table_name)
                    .map(|s| s.columns.clone())
                    .unwrap_or_default();
                ERROR_SUCCESS
            } else {
                ERROR_INVALID_HANDLE
            }
        });
        if db_res.unwrap_or(ERROR_INVALID_HANDLE) != ERROR_SUCCESS {
            return ERROR_INVALID_HANDLE;
        }

        let mut fields = vec![msi::database::FieldValue::Null];
        for col in &cols {
            if eColumnInfo == 0 {
                fields.push(msi::database::FieldValue::String(col.name.clone()));
            } else {
                let spec = match col.data_type {
                    msi::database::column::DataType::Short => {
                        if col.nullable { "I2" } else { "i2" }.to_string()
                    }
                    msi::database::column::DataType::Long => {
                        if col.nullable { "I4" } else { "i4" }.to_string()
                    }
                    msi::database::column::DataType::Stream => {
                        if col.nullable { "V0" } else { "v0" }.to_string()
                    }
                    msi::database::column::DataType::String { max_len } => {
                        let ch = match (col.localizable, col.nullable) {
                            (true, true) => 'L',
                            (true, false) => 'l',
                            (false, true) => 'S',
                            (false, false) => 's',
                        };
                        format!("{ch}{max_len}")
                    }
                };
                fields.push(msi::database::FieldValue::String(spec));
            }
        }

        let rec = msi::database::tables::record::Record::with_fields(fields);
        let h_rec = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
            crate::types::MsiRecordHandle { inner: rec },
        ));
        // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
        unsafe {
            *phRecord = h_rec;
        }
        ERROR_SUCCESS
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests `MsiView*` error codes on null, raw, view, and non-view handles.
    #[test]
    fn test_view_stubs() {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            let mut h = RawMsiHandle::NULL;
            assert_eq!(
                MsiViewExecute(RawMsiHandle::NULL, RawMsiHandle::NULL),
                ERROR_INVALID_HANDLE
            );
            assert_eq!(
                MsiViewFetch(RawMsiHandle::NULL, std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiViewFetch(RawMsiHandle::NULL, &raw mut h),
                ERROR_INVALID_HANDLE
            );
            assert_eq!(MsiViewClose(RawMsiHandle::NULL), ERROR_INVALID_HANDLE);
            assert_eq!(
                MsiViewGetColumnInfo(RawMsiHandle::NULL, 0, std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiViewGetColumnInfo(RawMsiHandle::NULL, 0, &raw mut h),
                ERROR_INVALID_HANDLE
            );

            for raw in [RawMsiHandle::NULL, RawMsiHandle::from_raw(1)] {
                assert_eq!(
                    MsiViewGetErrorW(raw, std::ptr::null_mut(), std::ptr::null_mut()),
                    -3
                );
                assert_eq!(
                    MsiViewGetErrorA(raw, std::ptr::null_mut(), std::ptr::null_mut()),
                    -3
                );
            }

            let h_view = crate::handles::alloc_handle(crate::handles::MsiObject::View(
                crate::types::MsiViewHandle {
                    database_handle: RawMsiHandle::NULL,
                    query: String::new(),
                    fetched_records: std::collections::VecDeque::new(),
                    last_error_column: Some("ErrorCol".to_string()),
                },
            ));
            let h_view2 = crate::handles::alloc_handle(crate::handles::MsiObject::View(
                crate::types::MsiViewHandle {
                    database_handle: RawMsiHandle::NULL,
                    query: String::new(),
                    fetched_records: std::collections::VecDeque::new(),
                    last_error_column: None,
                },
            ));

            assert_eq!(
                MsiViewGetErrorW(h_view, std::ptr::null_mut(), std::ptr::null_mut()),
                -1
            );
            assert_eq!(
                MsiViewGetErrorA(h_view, std::ptr::null_mut(), std::ptr::null_mut()),
                -1
            );
            assert_eq!(
                MsiViewGetErrorA(h_view2, std::ptr::null_mut(), std::ptr::null_mut()),
                0
            );
            assert_eq!(
                MsiViewGetErrorW(h_view2, std::ptr::null_mut(), std::ptr::null_mut()),
                0
            );

            let h_rec = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
                crate::types::MsiRecordHandle {
                    inner: msi::database::tables::record::Record::new(),
                },
            ));
            assert_eq!(
                MsiViewGetErrorW(h_rec, std::ptr::null_mut(), std::ptr::null_mut()),
                -3
            );
            assert_eq!(
                MsiViewGetErrorA(h_rec, std::ptr::null_mut(), std::ptr::null_mut()),
                -3
            );
            assert!(crate::handles::close_handle(h_rec));
            assert!(crate::handles::close_handle(h_view));
            assert!(crate::handles::close_handle(h_view2));

            assert_eq!(
                MsiViewModify(RawMsiHandle::NULL, 0, RawMsiHandle::NULL),
                ERROR_INVALID_HANDLE
            );
        }
    }

    /// Exercises `MsiViewGetColumnInfo` across all `DataType`, `localizable`, and `nullable` column combinations.
    fn assert_view_all_column_info_types() {
        use msi::database::catalogs::TableSchema;
        use msi::database::column::{ColumnDef, DataType};
        use msi::wix::linker::LinkedDatabase;

        let schema = TableSchema::new("AllColTypes")
            .with_column(ColumnDef::new("C1", DataType::Short).primary_key())
            .with_column(ColumnDef::new("C2", DataType::Short).nullable())
            .with_column(ColumnDef::new("C3", DataType::Long))
            .with_column(ColumnDef::new("C4", DataType::Long).nullable())
            .with_column(ColumnDef::new("C5", DataType::Stream))
            .with_column(ColumnDef::new("C6", DataType::Stream).nullable())
            .with_column(ColumnDef::new("C7", DataType::String { max_len: 32 }).localizable())
            .with_column(ColumnDef::new("C8", DataType::String { max_len: 32 }).nullable())
            .with_column(
                ColumnDef::new("C9", DataType::String { max_len: 32 })
                    .localizable()
                    .nullable(),
            );
        let mut inner = LinkedDatabase::default();
        assert!(inner.catalog.add_table(schema).is_ok());
        let all_cols_db = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle { inner, state: 0 },
        ));
        let all_cols_view = crate::handles::alloc_handle(crate::handles::MsiObject::View(
            crate::types::MsiViewHandle {
                query: "SELECT * FROM AllColTypes".to_string(),
                database_handle: all_cols_db,
                fetched_records: std::collections::VecDeque::new(),
                last_error_column: None,
            },
        ));
        let mut col_rec_h = RawMsiHandle::NULL;
        // SAFETY: Valid `View` handle and stack output pointer passed to `MsiViewGetColumnInfo`.
        unsafe {
            assert_eq!(
                MsiViewGetColumnInfo(all_cols_view, 1, &raw mut col_rec_h),
                ERROR_SUCCESS
            );
        }
        assert!(crate::handles::close_handle(col_rec_h));
        assert!(crate::handles::close_handle(all_cols_view));
        assert!(crate::handles::close_handle(all_cols_db));
    }

    /// Exercises 1-based `MsiCreateRecord` execution, `MsiViewFetch`, `MsiViewGetColumnInfo`, and `MsiViewClose`.
    fn assert_view_execute_fetch_and_column_info(
        db_handle: RawMsiHandle,
        view_handle: RawMsiHandle,
        rec_handle: RawMsiHandle,
        bad_view_handle: RawMsiHandle,
        rec_db_view_handle: RawMsiHandle,
    ) {
        // SAFETY: Valid handles created in [`test_view_modify`] passed to `MsiView*` FFI functions.
        unsafe {
            let h_rec_1based = crate::win32::record::MsiCreateRecord(2);
            let prop_w: Vec<u16> = "OneBasedProp"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let val_w: Vec<u16> = "OneBasedVal"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            assert_eq!(
                crate::win32::record::MsiRecordSetStringW(h_rec_1based, 1, prop_w.as_ptr()),
                ERROR_SUCCESS
            );
            assert_eq!(
                crate::win32::record::MsiRecordSetStringW(h_rec_1based, 2, val_w.as_ptr()),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiViewModify(view_handle, MSIMODIFY_ASSIGN, h_rec_1based),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiViewModify(view_handle, MSIMODIFY_SEEK, h_rec_1based),
                ERROR_SUCCESS
            );

            assert_eq!(
                MsiViewExecute(view_handle, RawMsiHandle::NULL),
                ERROR_SUCCESS
            );
            assert_eq!(MsiViewExecute(view_handle, h_rec_1based), ERROR_SUCCESS);
            assert_eq!(MsiViewExecute(view_handle, db_handle), ERROR_INVALID_HANDLE);
            assert_eq!(
                MsiViewExecute(rec_handle, RawMsiHandle::NULL),
                ERROR_INVALID_HANDLE
            );
            assert_eq!(
                MsiViewExecute(rec_db_view_handle, RawMsiHandle::NULL),
                ERROR_INVALID_HANDLE
            );
            assert_eq!(MsiViewExecute(bad_view_handle, RawMsiHandle::NULL), 1627);

            let mut fetched_h = RawMsiHandle::NULL;
            assert_eq!(MsiViewFetch(view_handle, &raw mut fetched_h), ERROR_SUCCESS);
            assert!(!fetched_h.is_null());
            assert!(crate::handles::close_handle(fetched_h));
            while MsiViewFetch(view_handle, &raw mut fetched_h) == ERROR_SUCCESS {
                assert!(crate::handles::close_handle(fetched_h));
            }
            assert_eq!(
                MsiViewFetch(view_handle, &raw mut fetched_h),
                crate::win32::ERROR_NO_MORE_ITEMS
            );
            assert_eq!(
                MsiViewFetch(rec_handle, &raw mut fetched_h),
                ERROR_INVALID_HANDLE
            );

            let mut col_rec_h = RawMsiHandle::NULL;
            for mode in [0, 1] {
                assert_eq!(
                    MsiViewGetColumnInfo(view_handle, mode, &raw mut col_rec_h),
                    ERROR_SUCCESS
                );
                assert!(crate::handles::close_handle(col_rec_h));
            }
            assert_view_all_column_info_types();

            let ins_view = crate::handles::alloc_handle(crate::handles::MsiObject::View(
                crate::types::MsiViewHandle {
                    query: "INSERT INTO Property (Property, Value) VALUES ('VKey', 'VVal')"
                        .to_string(),
                    database_handle: db_handle,
                    fetched_records: std::collections::VecDeque::new(),
                    last_error_column: None,
                },
            ));
            assert_eq!(MsiViewExecute(ins_view, RawMsiHandle::NULL), ERROR_SUCCESS);
            assert!(crate::handles::close_handle(ins_view));

            assert_eq!(
                MsiViewGetColumnInfo(view_handle, 99, &raw mut col_rec_h),
                ERROR_INVALID_PARAMETER
            );
            for h in [rec_handle, bad_view_handle, rec_db_view_handle] {
                assert_eq!(
                    MsiViewGetColumnInfo(h, 0, &raw mut col_rec_h),
                    ERROR_INVALID_HANDLE
                );
            }
            assert_eq!(MsiViewClose(view_handle), ERROR_SUCCESS);
            assert_eq!(MsiViewClose(rec_handle), ERROR_INVALID_HANDLE);
            assert!(crate::handles::close_handle(h_rec_1based));
        }
    }

    /// Allocates an `MsiViewHandle` bound to `db_h` with `query`.
    fn alloc_test_view(db_h: RawMsiHandle, query: &str) -> RawMsiHandle {
        crate::handles::alloc_handle(crate::handles::MsiObject::View(
            crate::types::MsiViewHandle {
                database_handle: db_h,
                query: query.to_string(),
                fetched_records: std::collections::VecDeque::new(),
                last_error_column: None,
            },
        ))
    }

    /// Tests `MsiViewModify`, `MsiViewExecute`, `MsiViewFetch`, `MsiViewGetColumnInfo`, and `MsiViewClose`.
    #[test]
    fn test_view_modify() {
        use msi::database::tables::record::Record;
        use msi::database::FieldValue;
        use msi::wix::linker::LinkedDatabase;

        let db_handle = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: LinkedDatabase::new().unwrap_or_default(),
                state: 0,
            },
        ));
        let sel_prop = "SELECT `Property`, `Value` FROM `Property`";
        let view_handle = alloc_test_view(db_handle, sel_prop);
        let bad_view_handle = alloc_test_view(db_handle, "INVALID");
        let zero_db_view_handle = alloc_test_view(RawMsiHandle::NULL, sel_prop);
        let bad_mut_view_handle =
            alloc_test_view(db_handle, "SELECT `Property`, `Value` FROM `MissingTable`");
        let bad_lex_view_handle = alloc_test_view(db_handle, "SELECT `Unclosed");

        let record1 = Record::with_fields(vec![
            FieldValue::String("TestProp".to_string()),
            FieldValue::String("TestValue".to_string()),
        ]);
        let rec_handle = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
            crate::types::MsiRecordHandle { inner: record1 },
        ));
        let rec_db_view_handle = alloc_test_view(rec_handle, sel_prop);

        for &(vh, mode, rh, expected) in &[
            (
                RawMsiHandle::NULL,
                MSIMODIFY_INSERT,
                rec_handle,
                ERROR_INVALID_HANDLE,
            ),
            (
                view_handle,
                MSIMODIFY_INSERT,
                RawMsiHandle::NULL,
                ERROR_INVALID_HANDLE,
            ),
            (view_handle, MSIMODIFY_INSERT, rec_handle, ERROR_SUCCESS),
            (view_handle, MSIMODIFY_UPDATE, rec_handle, ERROR_SUCCESS),
            (view_handle, MSIMODIFY_DELETE, rec_handle, ERROR_SUCCESS),
            (view_handle, 999, rec_handle, 1627),
            (bad_view_handle, MSIMODIFY_INSERT, rec_handle, 13),
            (
                db_handle,
                MSIMODIFY_INSERT,
                rec_handle,
                ERROR_INVALID_HANDLE,
            ),
            (
                view_handle,
                MSIMODIFY_INSERT,
                db_handle,
                ERROR_INVALID_HANDLE,
            ),
            (
                zero_db_view_handle,
                MSIMODIFY_INSERT,
                rec_handle,
                ERROR_INVALID_HANDLE,
            ),
            (
                rec_db_view_handle,
                MSIMODIFY_INSERT,
                rec_handle,
                ERROR_INVALID_HANDLE,
            ),
            (bad_mut_view_handle, MSIMODIFY_SEEK, rec_handle, 1627),
            (view_handle, MSIMODIFY_INSERT, rec_handle, 0),
            (view_handle, MSIMODIFY_INSERT, rec_handle, 1627),
            (bad_lex_view_handle, MSIMODIFY_INSERT, rec_handle, 13),
        ] {
            assert_eq!(MsiViewModify(vh, mode, rh), expected);
        }
        assert_eq!(
            MsiViewExecute(zero_db_view_handle, RawMsiHandle::NULL),
            ERROR_INVALID_HANDLE
        );

        assert_view_execute_fetch_and_column_info(
            db_handle,
            view_handle,
            rec_handle,
            bad_view_handle,
            rec_db_view_handle,
        );
        for h in [
            bad_lex_view_handle,
            bad_mut_view_handle,
            zero_db_view_handle,
            rec_db_view_handle,
            rec_handle,
            view_handle,
            bad_view_handle,
            db_handle,
        ] {
            assert!(crate::handles::close_handle(h));
        }
    }

    /// Tests parameterized stream insertion and readback on `_Streams`, `_Storages`, and `Binary`.
    #[test]
    fn test_msi_view_execute_streams_and_storages() {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            let db_h = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
                crate::types::MsiDatabaseHandle {
                    inner: msi::wix::linker::LinkedDatabase::default(),
                    state: 1,
                },
            ));
            let temp_dir =
                std::env::temp_dir().join(format!("msi_ffi_view_stream_{}", std::process::id()));
            assert!(std::fs::create_dir_all(&temp_dir).is_ok());
            let payload_file = temp_dir.join("s.bin");
            assert!(std::fs::write(&payload_file, b"stream_payload_xyz").is_ok());
            let payload_c = std::ffi::CString::new(payload_file.to_string_lossy().to_string())
                .unwrap_or_default();

            let rec_s = crate::win32::record::MsiCreateRecord(2);
            let name_c = std::ffi::CString::new("my_stream").unwrap_or_default();
            assert_eq!(
                crate::win32::record::MsiRecordSetStringA(rec_s, 1, name_c.as_ptr().cast()),
                ERROR_SUCCESS
            );
            assert_eq!(
                crate::win32::record_stream::MsiRecordSetStreamA(
                    rec_s,
                    2,
                    payload_c.as_ptr().cast()
                ),
                ERROR_SUCCESS
            );

            for tbl in ["_Streams", "_Storages", "Binary"] {
                let v = crate::handles::alloc_handle(crate::handles::MsiObject::View(
                    crate::types::MsiViewHandle {
                        query: format!("INSERT INTO `{tbl}` (`Name`, `Data`) VALUES (?, ?)"),
                        database_handle: db_h,
                        fetched_records: std::collections::VecDeque::new(),
                        last_error_column: None,
                    },
                ));
                assert_eq!(MsiViewExecute(v, rec_s), ERROR_SUCCESS);
                assert!(crate::handles::close_handle(v));
            }

            let view_sel_s = crate::handles::alloc_handle(crate::handles::MsiObject::View(
                crate::types::MsiViewHandle {
                    query: "SELECT `Name`, `Data` FROM `_Streams`".to_string(),
                    database_handle: db_h,
                    fetched_records: std::collections::VecDeque::new(),
                    last_error_column: None,
                },
            ));
            assert_eq!(
                MsiViewExecute(view_sel_s, RawMsiHandle::NULL),
                ERROR_SUCCESS
            );
            let mut fetched_rec = RawMsiHandle::NULL;
            assert_eq!(
                MsiViewFetch(view_sel_s, &raw mut fetched_rec),
                ERROR_SUCCESS
            );
            let mut buf = [0_i8; 32];
            let mut len = 32_u32;
            assert_eq!(
                crate::win32::record_stream::MsiRecordReadStream(
                    fetched_rec,
                    2,
                    buf.as_mut_ptr(),
                    &raw mut len
                ),
                ERROR_SUCCESS
            );
            assert_eq!(len, 18);

            for h in [fetched_rec, view_sel_s, rec_s, db_h] {
                assert!(crate::handles::close_handle(h));
            }

            let view_null_db = crate::handles::alloc_handle(crate::handles::MsiObject::View(
                crate::types::MsiViewHandle {
                    query: "SELECT `Name` FROM `_Streams`".to_string(),
                    database_handle: RawMsiHandle::NULL,
                    fetched_records: std::collections::VecDeque::new(),
                    last_error_column: None,
                },
            ));
            let mut col_rec = RawMsiHandle::NULL;
            assert_eq!(
                MsiViewGetColumnInfo(view_null_db, 0, &raw mut col_rec),
                ERROR_INVALID_HANDLE
            );
            assert!(crate::handles::close_handle(view_null_db));
            assert!(std::fs::remove_dir_all(&temp_dir).is_ok());
        }
    }
}
