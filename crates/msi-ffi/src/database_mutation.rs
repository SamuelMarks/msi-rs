//! C-ABI implementation of the Windows Installer Database API.

use crate::handles::RawMsiHandle;
use std::ffi::c_char;

/// Represents an output directory string (wide).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportDirectoryW(pub *const u16);

/// Represents an output directory string (narrow).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportDirectoryA(pub *const c_char);

/// Represents a table name string (wide).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableNameW(pub *const u16);

/// Represents a table name string (narrow).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableNameA(pub *const c_char);

/// Represents a file path to merge/import/export (wide).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilePathW(pub *const u16);

/// Represents a file path to merge/import/export (narrow).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilePathA(pub *const c_char);

/// Represents a bitflag mask of transform error conditions (`MSITRANSFORM_ERROR_*`).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransformErrorFlags(pub i32);

/// Type alias preserving backward compatibility for [`TransformErrorFlags`].
pub type TransformErrorCondition = TransformErrorFlags;

/// Shared implementation for `MsiDatabaseMergeA/W`.
fn database_merge_inner(
    h_database: RawMsiHandle,
    h_database_merge: RawMsiHandle,
    table_name: Option<String>,
) -> u32 {
    crate::handles::with_handle_mut_and_read(
        h_database,
        h_database_merge,
        |obj_target, obj_source| {
            if let (
                crate::handles::MsiObject::Database(db_target),
                crate::handles::MsiObject::Database(db_source),
            ) = (obj_target, obj_source)
            {
                let config = msi::database::merge::MergeConfig { table_name };
                match db_target.inner.merge(&db_source.inner, &config) {
                    Ok(()) => crate::win32::ERROR_SUCCESS,
                    Err(_) => 1627, // ERROR_FUNCTION_FAILED
                }
            } else {
                crate::win32::ERROR_INVALID_HANDLE
            }
        },
    )
    .unwrap_or(crate::win32::ERROR_INVALID_HANDLE)
}

/// Shared implementation for `MsiDatabaseExportA/W`.
fn database_export_idt(
    h_database: RawMsiHandle,
    table_name: Option<String>,
    folder_path: Option<String>,
    file_name: Option<String>,
) -> u32 {
    let (Some(table_name), Some(folder_path), Some(file_name)) =
        (table_name, folder_path, file_name)
    else {
        return 0;
    };
    crate::handles::with_handle(h_database, |obj| {
        if let crate::handles::MsiObject::Database(db) = obj {
            if table_name == "_ForceCodepage" {
                let cp = db.inner.summary_info.codepage.unwrap_or(1252);
                let content = format!("\r\n\r\n{cp}\t_ForceCodepage\r\n");
                let path = std::path::Path::new(&folder_path).join(&file_name);
                return match std::fs::write(&path, content) {
                    Ok(()) => 0,
                    Err(_) => 1627,
                };
            }
            let Some(schema) = db.inner.catalog.get_table(&table_name).cloned() else {
                return 0;
            };
            let records = db.inner.get_records(&table_name);
            let idt = msi::database::idt::IdtTable {
                schema,
                rows: records.to_vec(),
            };
            let content = idt.serialize();
            let path = std::path::Path::new(&folder_path).join(&file_name);
            return match std::fs::write(&path, content) {
                Ok(()) => 0,
                Err(_) => 1627,
            };
        }
        0
    })
    .unwrap_or(0)
}

/// Shared implementation for `MsiDatabaseApplyTransformA/W`.
fn database_apply_transform_inner(
    h_database: RawMsiHandle,
    path: Option<String>,
    i_error_conditions: TransformErrorCondition,
) -> u32 {
    let Some(path) = path else {
        return crate::win32::ERROR_INVALID_PARAMETER;
    };
    crate::handles::with_handle_mut(h_database, |obj| {
        let crate::handles::MsiObject::Database(db_handle) = obj else {
            return crate::win32::ERROR_INVALID_HANDLE;
        };

        let bytes = if let Some(stripped) = path.strip_prefix(':') {
            match db_handle.inner.embedded_storages.get(stripped) {
                Some(b) => b.clone(),
                None => return crate::win32::ERROR_FILE_NOT_FOUND,
            }
        } else {
            match std::fs::read(&path) {
                Ok(b) => b,
                Err(_) => return crate::win32::ERROR_FILE_NOT_FOUND,
            }
        };

        let transform = match msi::database::transform::DatabaseTransform::from_bytes(&bytes) {
            Ok(t) => t,
            Err(e) => return crate::error::map_msi_error_to_lstatus(&e),
        };

        let res = if (i_error_conditions.0 & 0x0100) != 0 {
            transform.populate_transform_view(&mut db_handle.inner)
        } else {
            transform.apply(&mut db_handle.inner)
        };
        match res {
            Ok(()) => crate::win32::ERROR_SUCCESS,
            Err(e) => crate::error::map_msi_error_to_lstatus(&e),
        }
    })
    .unwrap_or(crate::win32::ERROR_INVALID_HANDLE)
}

/// Merges two databases together.
///
/// # Arguments
///
/// * `h_database` - The target database handle.
/// * `h_database_merge` - The source database handle to merge into the target.
/// * `sz_table_name` - The optional name of a specific table to merge.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if handles are 0.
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
pub unsafe extern "system" fn MsiDatabaseMergeW(
    h_database: RawMsiHandle,
    h_database_merge: RawMsiHandle,
    sz_table_name: TableNameW,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if h_database == RawMsiHandle::NULL || h_database_merge == RawMsiHandle::NULL {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }
            let table_name = if sz_table_name.0.is_null() {
                None
            } else {
                let Some(name) = crate::win32::strings::lpcwstr_to_string(sz_table_name.0) else {
                    return crate::win32::ERROR_INVALID_PARAMETER;
                };
                Some(name)
            };
            database_merge_inner(h_database, h_database_merge, table_name)
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Merges two databases together.
///
/// # Arguments
///
/// * `h_database` - The target database handle.
/// * `h_database_merge` - The source database handle to merge into the target.
/// * `sz_table_name` - The optional name of a specific table to merge.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if handles are 0.
/// Returns `1627` (`ERROR_FUNCTION_FAILED`) if there is a conflict.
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
pub unsafe extern "system" fn MsiDatabaseMergeA(
    h_database: RawMsiHandle,
    h_database_merge: RawMsiHandle,
    sz_table_name: TableNameA,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if h_database == RawMsiHandle::NULL || h_database_merge == RawMsiHandle::NULL {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }
            let table_name = if sz_table_name.0.is_null() {
                None
            } else {
                let Some(name) = crate::win32::strings::lpcstr_to_string(sz_table_name.0) else {
                    return crate::win32::ERROR_INVALID_PARAMETER;
                };
                Some(name)
            };
            database_merge_inner(h_database, h_database_merge, table_name)
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Shared helper that imports an `.idt` file from `folder_path`/`file_name` into `h_database`.
fn database_import_idt(h_database: RawMsiHandle, folder_path: &str, file_name: &str) -> u32 {
    let path = std::path::Path::new(folder_path).join(file_name);
    let Ok(content) = std::fs::read_to_string(&path) else {
        return crate::win32::ERROR_SUCCESS;
    };
    if let Some(cp) = content
        .lines()
        .find(|l| l.contains("_ForceCodepage"))
        .and_then(|cp_line| cp_line.split('\t').next())
        .and_then(|cp_str| cp_str.trim().parse::<u16>().ok())
    {
        crate::handles::with_handle_mut(h_database, |obj| {
            if let crate::handles::MsiObject::Database(db) = obj {
                db.inner.summary_info.codepage = Some(cp);
            }
        });
        return crate::win32::ERROR_SUCCESS;
    }
    let Ok(idt) = msi::database::idt::IdtTable::parse(&content) else {
        return crate::win32::ERROR_FUNCTION_FAILED;
    };
    crate::handles::with_handle_mut(h_database, |obj| {
        if let crate::handles::MsiObject::Database(db) = obj {
            let table_name = idt.schema.name.clone();
            drop(db.inner.catalog.add_table(idt.schema));
            db.inner.tables.insert(table_name, idt.rows);
        }
        crate::win32::ERROR_SUCCESS
    })
    .unwrap_or(crate::win32::ERROR_SUCCESS)
}

/// Imports an Installer Database Text (IDT) file into a database (Unicode).
///
/// # Arguments
///
/// * `h_database` - Handle to the target database.
/// * `sz_folder_path` - Folder path containing the `.idt` archive file.
/// * `sz_file_name` - Name of the `.idt` file to import.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if `h_database` is `0` or string pointers are `NULL`.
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
pub unsafe extern "system" fn MsiDatabaseImportW(
    h_database: RawMsiHandle,
    sz_folder_path: ExportDirectoryW,
    sz_file_name: FilePathW,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if h_database == RawMsiHandle::NULL
                || sz_folder_path.0.is_null()
                || sz_file_name.0.is_null()
            {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }
            let Some(folder) = crate::win32::strings::lpcwstr_to_string(sz_folder_path.0) else {
                return crate::win32::ERROR_SUCCESS;
            };
            let Some(file) = crate::win32::strings::lpcwstr_to_string(sz_file_name.0) else {
                return crate::win32::ERROR_SUCCESS;
            };
            database_import_idt(h_database, &folder, &file)
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Imports an Installer Database Text (IDT) file into a database (ANSI).
///
/// # Arguments
///
/// * `h_database` - Handle to the target database.
/// * `sz_folder_path` - Folder path containing the `.idt` archive file.
/// * `sz_file_name` - Name of the `.idt` file to import.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if `h_database` is `0` or string pointers are `NULL`.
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
pub unsafe extern "system" fn MsiDatabaseImportA(
    h_database: RawMsiHandle,
    sz_folder_path: ExportDirectoryA,
    sz_file_name: FilePathA,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if h_database == RawMsiHandle::NULL
                || sz_folder_path.0.is_null()
                || sz_file_name.0.is_null()
            {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }
            let Some(folder) = crate::win32::strings::lpcstr_to_string(sz_folder_path.0) else {
                return crate::win32::ERROR_SUCCESS;
            };
            let Some(file) = crate::win32::strings::lpcstr_to_string(sz_file_name.0) else {
                return crate::win32::ERROR_SUCCESS;
            };
            database_import_idt(h_database, &folder, &file)
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Exports an Installer table to an IDT file.
///
/// # Arguments
///
/// * `h_database` - The handle to the database.
/// * `sz_table_name` - The name of the table to export.
/// * `sz_folder_path` - The target folder path.
/// * `sz_file_name` - The target file name.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if strings are null.
/// Returns `1603` (`ERROR_INSTALL_FAILURE`) on panic.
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
pub unsafe extern "system" fn MsiDatabaseExportW(
    h_database: RawMsiHandle,
    sz_table_name: TableNameW,
    sz_folder_path: ExportDirectoryW,
    sz_file_name: FilePathW,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if h_database == RawMsiHandle::NULL
                || sz_table_name.0.is_null()
                || sz_folder_path.0.is_null()
                || sz_file_name.0.is_null()
            {
                return 87;
            }
            database_export_idt(
                h_database,
                crate::win32::strings::lpcwstr_to_string(sz_table_name.0.cast()),
                crate::win32::strings::lpcwstr_to_string(sz_folder_path.0.cast()),
                crate::win32::strings::lpcwstr_to_string(sz_file_name.0.cast()),
            )
        }
    })
    .unwrap_or(1603)
}

/// Exports an Installer table to an IDT file.
///
/// # Arguments
///
/// * `h_database` - The handle to the database.
/// * `sz_table_name` - The name of the table to export.
/// * `sz_folder_path` - The target folder path.
/// * `sz_file_name` - The target file name.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if strings are null.
/// Returns `1603` (`ERROR_INSTALL_FAILURE`) on panic.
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
pub unsafe extern "system" fn MsiDatabaseExportA(
    h_database: RawMsiHandle,
    sz_table_name: TableNameA,
    sz_folder_path: ExportDirectoryA,
    sz_file_name: FilePathA,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if h_database == RawMsiHandle::NULL
                || sz_table_name.0.is_null()
                || sz_folder_path.0.is_null()
                || sz_file_name.0.is_null()
            {
                return 87;
            }
            database_export_idt(
                h_database,
                crate::win32::strings::lpcstr_to_string(sz_table_name.0.cast()),
                crate::win32::strings::lpcstr_to_string(sz_folder_path.0.cast()),
                crate::win32::strings::lpcstr_to_string(sz_file_name.0.cast()),
            )
        }
    })
    .unwrap_or(1603)
}

/// Applies a transform to a database.
///
/// # Arguments
///
/// * `h_database` - The handle to the database.
/// * `sz_transform_file` - The transform file path.
/// * `i_error_conditions` - Error conditions for transform application.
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
pub unsafe extern "system" fn MsiDatabaseApplyTransformW(
    h_database: RawMsiHandle,
    sz_transform_file: FilePathW,
    i_error_conditions: TransformErrorCondition,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if h_database == RawMsiHandle::NULL || sz_transform_file.0.is_null() {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }
            database_apply_transform_inner(
                h_database,
                crate::win32::strings::lpcwstr_to_string(sz_transform_file.0),
                i_error_conditions,
            )
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Applies a transform to a database.
///
/// # Arguments
///
/// * `h_database` - The handle to the database.
/// * `sz_transform_file` - The transform file path.
/// * `i_error_conditions` - Error conditions for transform application.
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
pub unsafe extern "system" fn MsiDatabaseApplyTransformA(
    h_database: RawMsiHandle,
    sz_transform_file: FilePathA,
    i_error_conditions: TransformErrorCondition,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if h_database == RawMsiHandle::NULL || sz_transform_file.0.is_null() {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }
            database_apply_transform_inner(
                h_database,
                crate::win32::strings::lpcstr_to_string(sz_transform_file.0),
                i_error_conditions,
            )
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    /// Exercises `.idt` disk export/import roundtrip and malformed `.idt` failure on `h_db`.
    fn assert_database_idt_disk_roundtrip(
        h_db: RawMsiHandle,
        dummy_a: &std::ffi::CStr,
        dummy_w: &[u16],
        invalid_w: &[u16],
        invalid_a: &[i32],
    ) {
        let prop_a = std::ffi::CString::new("Property").unwrap_or_default();
        let temp_dir = std::env::temp_dir();
        let temp_dir_a =
            std::ffi::CString::new(temp_dir.to_str().unwrap_or("")).unwrap_or_default();
        let prop_w: Vec<u16> = "Property"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let temp_dir_w: Vec<u16> = temp_dir
            .to_str()
            .unwrap_or("")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: Valid NUL-terminated UTF-16/ANSI paths and `h_db` passed to `MsiDatabaseExport*`/`Import*`.
        unsafe {
            assert_eq!(
                MsiDatabaseExportA(
                    h_db,
                    TableNameA(prop_a.as_ptr()),
                    ExportDirectoryA(temp_dir_a.as_ptr()),
                    FilePathA(dummy_a.as_ptr())
                ),
                0
            );
            assert_eq!(
                MsiDatabaseExportW(
                    h_db,
                    TableNameW(prop_w.as_ptr()),
                    ExportDirectoryW(temp_dir_w.as_ptr()),
                    FilePathW(dummy_w.as_ptr())
                ),
                0
            );
            assert_eq!(
                MsiDatabaseImportW(
                    h_db,
                    ExportDirectoryW(temp_dir_w.as_ptr()),
                    FilePathW(dummy_w.as_ptr())
                ),
                0
            );
            assert_eq!(
                MsiDatabaseImportA(
                    h_db,
                    ExportDirectoryA(temp_dir_a.as_ptr()),
                    FilePathA(dummy_a.as_ptr())
                ),
                0
            );
            assert_eq!(
                MsiDatabaseImportW(
                    h_db,
                    ExportDirectoryW(temp_dir_w.as_ptr()),
                    FilePathW(invalid_w.as_ptr())
                ),
                0
            );

            let bad_idt_path = temp_dir.join("bad_table.idt");
            assert!(std::fs::write(&bad_idt_path, "invalid_idt_header_only").is_ok());
            let bad_idt_a = std::ffi::CString::new("bad_table.idt").unwrap_or_default();
            assert_eq!(
                MsiDatabaseImportA(
                    h_db,
                    ExportDirectoryA(temp_dir_a.as_ptr()),
                    FilePathA(bad_idt_a.as_ptr())
                ),
                1627
            );
            assert!(std::fs::remove_file(&bad_idt_path).is_ok());
            assert!(std::fs::remove_file(temp_dir.join("dummy")).is_ok());

            let missing_dir_a =
                std::ffi::CString::new("/nonexistent_msi_export_dir_999").unwrap_or_default();
            let force_cp_a = std::ffi::CString::new("_ForceCodepage").unwrap_or_default();
            let prop_tbl_a = std::ffi::CString::new("Property").unwrap_or_default();
            for tbl_ptr in [force_cp_a.as_ptr(), prop_tbl_a.as_ptr()] {
                let rc = MsiDatabaseExportA(
                    h_db,
                    TableNameA(tbl_ptr),
                    ExportDirectoryA(missing_dir_a.as_ptr()),
                    FilePathA(dummy_a.as_ptr()),
                );
                assert_eq!(rc, 1627);
            }

            let inv_a_ptr = invalid_a.as_ptr().cast();
            let dum_a_ptr = dummy_a.as_ptr();
            for (t, d, f) in [
                (inv_a_ptr, dum_a_ptr, dum_a_ptr),
                (dum_a_ptr, inv_a_ptr, dum_a_ptr),
                (dum_a_ptr, dum_a_ptr, inv_a_ptr),
            ] {
                assert_eq!(
                    MsiDatabaseExportA(h_db, TableNameA(t), ExportDirectoryA(d), FilePathA(f)),
                    0
                );
            }
        }
    }

    /// Exercises `MsiDatabaseExportW`/`A` and `MsiDatabaseImportW`/`A` roundtrip and malformed `.idt` errors.
    #[test]
    fn test_msi_database_export_import() {
        let dummy_a = std::ffi::CString::new("dummy").unwrap_or_default();
        let dummy_w: Vec<u16> = "dummy".encode_utf16().chain(std::iter::once(0)).collect();
        let invalid_w: Vec<u16> = vec![0xD800, 0];
        let invalid_a = [i32::from(0xFF_u8), 0];

        let h_db = crate::handles::alloc_handle(crate::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: msi::wix::linker::LinkedDatabase::default(),
                state: 0,
            },
        ));
        let h_not_db =
            crate::handles::alloc_handle(crate::MsiObject::Record(crate::types::MsiRecordHandle {
                inner: msi::database::tables::record::Record::new(),
            }));

        // SAFETY: Valid NUL-terminated or explicitly null pointers passed to FFI export/import entry points.
        unsafe {
            let dw = dummy_w.as_ptr();
            let da = dummy_a.as_ptr();
            let iw = invalid_w.as_ptr();
            assert_eq!(
                MsiDatabaseExportW(
                    h_not_db,
                    TableNameW(dw),
                    ExportDirectoryW(dw),
                    FilePathW(dw)
                ),
                0
            );
            assert_eq!(
                MsiDatabaseExportA(
                    h_not_db,
                    TableNameA(da),
                    ExportDirectoryA(da),
                    FilePathA(da)
                ),
                0
            );
            assert_eq!(
                MsiDatabaseExportW(
                    RawMsiHandle::NULL,
                    TableNameW(ptr::null()),
                    ExportDirectoryW(ptr::null()),
                    FilePathW(ptr::null())
                ),
                87
            );
            assert_eq!(
                MsiDatabaseExportA(
                    RawMsiHandle::NULL,
                    TableNameA(ptr::null()),
                    ExportDirectoryA(ptr::null()),
                    FilePathA(ptr::null())
                ),
                87
            );

            for (t, d, f) in [(dw, dw, dw), (iw, dw, dw), (dw, iw, dw), (dw, dw, iw)] {
                assert_eq!(
                    MsiDatabaseExportW(h_db, TableNameW(t), ExportDirectoryW(d), FilePathW(f)),
                    0
                );
            }
            for h in [h_db, RawMsiHandle::from_raw(1)] {
                assert_eq!(
                    MsiDatabaseExportA(h, TableNameA(da), ExportDirectoryA(da), FilePathA(da)),
                    0
                );
            }
        }
        assert_database_idt_disk_roundtrip(h_db, &dummy_a, &dummy_w, &invalid_w, &invalid_a);
        assert!(crate::handles::close_handle(h_not_db));
        assert!(crate::handles::close_handle(h_db));
    }

    /// Encodes `s` as both NUL-terminated UTF-16 and NUL-terminated `i8` slices for ANSI/Wide tests.
    fn encode_ansi_and_wide(s: &str) -> (Vec<u16>, Vec<i8>) {
        let w: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        let a: Vec<i8> = s
            .as_bytes()
            .iter()
            .map(|&b| i8::from_ne_bytes([b]))
            .chain(std::iter::once(0))
            .collect();
        (w, a)
    }

    /// Exercises `MsiDatabaseApplyTransformW`/`A` against embedded `:1033` storages, disk `.mst` files, and validation failures.
    #[test]
    fn test_apply_embedded_transform() {
        use msi::database::transform::DatabaseTransform;
        use msi::wix::linker::LinkedDatabase;

        let mut db = LinkedDatabase::default();
        let transform_bytes = DatabaseTransform::new().to_bytes().unwrap_or_default();
        db.embedded_storages
            .insert("1033".to_string(), transform_bytes.clone());

        let g_handle = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: db,
                state: 0,
            },
        ));

        // SAFETY: All NUL-terminated wide and ANSI strings outlive each `MsiDatabaseApplyTransform*` call.
        unsafe {
            for (path, expected) in [
                (":1033", crate::win32::ERROR_SUCCESS),
                (":1041", crate::win32::ERROR_FILE_NOT_FOUND),
                ("non_existent_file.mst", crate::win32::ERROR_FILE_NOT_FOUND),
            ] {
                let (pw, pa) = encode_ansi_and_wide(path);
                assert_eq!(
                    MsiDatabaseApplyTransformW(
                        g_handle,
                        FilePathW(pw.as_ptr()),
                        TransformErrorFlags(0)
                    ),
                    expected
                );
                assert_eq!(
                    MsiDatabaseApplyTransformA(
                        g_handle,
                        FilePathA(pa.as_ptr()),
                        TransformErrorFlags(0)
                    ),
                    expected
                );
            }

            let good_disk_path = "valid_file.mst";
            assert!(std::fs::write(good_disk_path, transform_bytes).is_ok());
            let (good_w, good_a) = encode_ansi_and_wide(good_disk_path);
            for flags in [0, 0x0100] {
                assert_eq!(
                    MsiDatabaseApplyTransformW(
                        g_handle,
                        FilePathW(good_w.as_ptr()),
                        TransformErrorFlags(flags)
                    ),
                    crate::win32::ERROR_SUCCESS
                );
                assert_eq!(
                    MsiDatabaseApplyTransformA(
                        g_handle,
                        FilePathA(good_a.as_ptr()),
                        TransformErrorFlags(flags)
                    ),
                    crate::win32::ERROR_SUCCESS
                );
            }
            assert!(std::fs::remove_file(good_disk_path).is_ok());

            let bad_disk_path = "invalid_file.mst";
            assert!(std::fs::write(bad_disk_path, b"bad data").is_ok());
            let (bad_disk_w, bad_disk_a) = encode_ansi_and_wide(bad_disk_path);
            assert_eq!(
                MsiDatabaseApplyTransformW(
                    g_handle,
                    FilePathW(bad_disk_w.as_ptr()),
                    TransformErrorFlags(0)
                ),
                crate::win32::ERROR_INSTALL_FAILURE
            );
            assert_eq!(
                MsiDatabaseApplyTransformA(
                    g_handle,
                    FilePathA(bad_disk_a.as_ptr()),
                    TransformErrorFlags(0)
                ),
                crate::win32::ERROR_INSTALL_FAILURE
            );
            assert!(std::fs::remove_file(bad_disk_path).is_ok());

            assert_transform_apply_validation_failure();
        }
        assert!(crate::handles::close_handle(g_handle));
    }

    /// Exercises `ERROR_INSTALL_TRANSFORM_FAILURE` (`1624`) when transform product validation fails.
    fn assert_transform_apply_validation_failure() {
        use msi::database::transform::DatabaseTransform;
        use msi::wix::linker::LinkedDatabase;

        let mut db2 = LinkedDatabase::default();
        db2.tables.insert(
            "Property".to_string(),
            vec![msi::database::tables::record::Record::with_fields(vec![
                msi::database::FieldValue::String("ProductCode".to_string()),
                msi::database::FieldValue::String(
                    "{00000000-0000-0000-0000-000000000000}".to_string(),
                ),
            ])],
        );
        let g_handle2 = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: db2,
                state: 0,
            },
        ));

        let mut transform_apply_fail = DatabaseTransform::new();
        transform_apply_fail.summary_info.word_count = Some(i32::from_ne_bytes(
            msi::database::transform::validation_flags::MSITRANSFORM_VALIDATE_PRODUCT.to_ne_bytes(),
        ));
        transform_apply_fail.summary_info.rev_number = Some(
            "{11111111-1111-1111-1111-111111111111};{22222222-2222-2222-2222-222222222222};{33333333-3333-3333-3333-333333333333}".to_string(),
        );
        transform_apply_fail.tables.insert(
            "DoesntExist".to_string(),
            msi::database::transform::TableTransform {
                table_name: "DoesntExist".to_string(),
                is_added: false,
                is_dropped: true,
                operations: vec![],
            },
        );
        let fail_disk_path = "fail_apply.mst";
        assert!(std::fs::write(
            fail_disk_path,
            transform_apply_fail.to_bytes().unwrap_or_default()
        )
        .is_ok());
        let (fail_w, fail_a) = encode_ansi_and_wide(fail_disk_path);

        // SAFETY: Valid NUL-terminated wide/ANSI strings passed with `g_handle2`.
        unsafe {
            assert_eq!(
                MsiDatabaseApplyTransformW(
                    g_handle2,
                    FilePathW(fail_w.as_ptr()),
                    TransformErrorFlags(0)
                ),
                1624
            );
            assert_eq!(
                MsiDatabaseApplyTransformA(
                    g_handle2,
                    FilePathA(fail_a.as_ptr()),
                    TransformErrorFlags(0)
                ),
                1624
            );
        }
        assert!(std::fs::remove_file(fail_disk_path).is_ok());
        assert!(crate::handles::close_handle(g_handle2));
    }

    /// Verifies `MsiDatabaseApplyTransform*` rejects non-database handles with `ERROR_INVALID_HANDLE` (`6`).
    #[test]
    fn test_apply_transform_handle_invalid() {
        let non_db = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
            crate::types::MsiRecordHandle {
                inner: msi::database::tables::record::Record::new(),
            },
        ));
        let (path_w, path_a) = encode_ansi_and_wide(":1033");
        // SAFETY: Valid NUL-terminated strings passed with `non_db` record handle.
        unsafe {
            assert_eq!(
                MsiDatabaseApplyTransformW(
                    non_db,
                    FilePathW(path_w.as_ptr()),
                    TransformErrorFlags(0)
                ),
                6
            );
            assert_eq!(
                MsiDatabaseApplyTransformA(
                    non_db,
                    FilePathA(path_a.as_ptr()),
                    TransformErrorFlags(0)
                ),
                6
            );
        }
        assert!(crate::handles::close_handle(non_db));
    }

    /// Exercises `MsiDatabaseMergeW`/`A` schema conflict error (`1627`).
    fn assert_database_merge_schema_conflict() {
        let mut db3 = msi::wix::linker::LinkedDatabase::default();
        assert!(db3
            .catalog
            .add_table(
                msi::database::TableSchema::new("ConflictTable").with_column(
                    msi::database::ColumnDef::new(
                        "Col1",
                        msi::database::DataType::String { max_len: 255 }
                    )
                    .primary_key(),
                ),
            )
            .is_ok());
        let mut db4 = msi::wix::linker::LinkedDatabase::default();
        assert!(db4
            .catalog
            .add_table(
                msi::database::TableSchema::new("ConflictTable").with_column(
                    msi::database::ColumnDef::new("Col1", msi::database::DataType::Short)
                        .primary_key()
                ),
            )
            .is_ok());

        let valid_db3 = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: db3,
                state: 0,
            },
        ));
        let valid_db4 = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: db4,
                state: 0,
            },
        ));
        // SAFETY: Distinct valid database handles with conflicting table schemas.
        unsafe {
            assert_eq!(
                MsiDatabaseMergeW(valid_db3, valid_db4, TableNameW(ptr::null())),
                1627
            );
            assert_eq!(
                MsiDatabaseMergeA(valid_db3, valid_db4, TableNameA(ptr::null())),
                1627
            );
        }
        assert!(crate::handles::close_handle(valid_db3));
        assert!(crate::handles::close_handle(valid_db4));
    }

    /// Exercises `MsiDatabaseMergeW`/`A` across null handles, non-DB handles, UTF-8/UTF-16 errors, and schema conflicts.
    fn assert_database_merge_matrix(
        dummy_w: &[u16],
        dummy_a: &[i32],
        invalid_w: &[u16],
        invalid_a: &[i32],
    ) {
        let valid_db1 = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: msi::wix::linker::LinkedDatabase::default(),
                state: 0,
            },
        ));
        let valid_db2 = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: msi::wix::linker::LinkedDatabase::default(),
                state: 0,
            },
        ));
        let non_db = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
            crate::types::MsiRecordHandle {
                inner: msi::database::tables::record::Record::new(),
            },
        ));
        let raw1 = RawMsiHandle::from_raw(1);

        // SAFETY: Valid handles and NUL-terminated or null table pointers passed to `MsiDatabaseMerge*`.
        unsafe {
            for (h1, h2, code) in [
                (RawMsiHandle::NULL, RawMsiHandle::NULL, 87),
                (raw1, RawMsiHandle::NULL, 87),
                (raw1, raw1, 6),
                (valid_db1, valid_db2, 0),
                (valid_db1, non_db, 6),
                (non_db, valid_db2, 6),
            ] {
                assert_eq!(MsiDatabaseMergeW(h1, h2, TableNameW(ptr::null())), code);
                assert_eq!(MsiDatabaseMergeA(h1, h2, TableNameA(ptr::null())), code);
            }
            assert_eq!(
                MsiDatabaseMergeW(valid_db1, valid_db2, TableNameW(dummy_w.as_ptr())),
                1627
            );
            assert_eq!(
                MsiDatabaseMergeA(valid_db1, valid_db2, TableNameA(dummy_a.as_ptr().cast())),
                1627
            );
            assert_eq!(
                MsiDatabaseMergeW(valid_db1, valid_db2, TableNameW(invalid_w.as_ptr())),
                87
            );
            assert_eq!(
                MsiDatabaseMergeA(valid_db1, valid_db2, TableNameA(invalid_a.as_ptr().cast())),
                87
            );
        }
        assert!(crate::handles::close_handle(valid_db1));
        assert!(crate::handles::close_handle(valid_db2));
        assert!(crate::handles::close_handle(non_db));
        assert_database_merge_schema_conflict();
    }

    /// Exercises `MsiDatabaseApplyTransformW`/`A` null, invalid-handle, invalid-encoding, and `:T` prefix errors.
    fn assert_database_apply_transform_param_matrix(
        valid_db: RawMsiHandle,
        non_db: RawMsiHandle,
        dw: *const u16,
        da: *const i8,
    ) {
        let invalid_w = [0xD800_u16, 0];
        let invalid_a = [i32::from(0xFF_u8), 0];
        let colon_w = [u16::from(b':'), u16::from(b'T'), 0];
        let colon_a = [i32::from(b':'), i32::from(b'T'), 0];
        let raw1 = RawMsiHandle::from_raw(1);

        // SAFETY: Valid NUL-terminated, invalid-encoding, or explicitly null pointers passed to `MsiDatabaseApplyTransform*`.
        unsafe {
            for (h, pw, pa, code) in [
                (RawMsiHandle::NULL, dw, da, 87),
                (raw1, ptr::null(), ptr::null(), 87),
                (non_db, dw, da, 6),
                (raw1, dw, da, 6),
                (valid_db, invalid_w.as_ptr(), invalid_a.as_ptr().cast(), 87),
                (raw1, colon_w.as_ptr(), colon_a.as_ptr().cast(), 6),
            ] {
                assert_eq!(
                    MsiDatabaseApplyTransformW(h, FilePathW(pw), TransformErrorFlags(0)),
                    code
                );
                assert_eq!(
                    MsiDatabaseApplyTransformA(h, FilePathA(pa), TransformErrorFlags(0)),
                    code
                );
            }
        }
    }

    /// Exercises `MsiDatabaseImport*`, `MsiDatabaseExport*`, and `MsiDatabaseApplyTransform*` parameter validation matrix.
    fn assert_database_import_export_and_transform_stubs(
        dummy_w: &[u16],
        dummy_a: &[i32],
        invalid_w: &[u16],
        invalid_a: &[i32],
    ) {
        let valid_db = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: msi::wix::linker::LinkedDatabase::default(),
                state: 0,
            },
        ));
        let non_db = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
            crate::types::MsiRecordHandle {
                inner: msi::database::tables::record::Record::new(),
            },
        ));
        let dw = dummy_w.as_ptr();
        let da: *const i8 = dummy_a.as_ptr().cast();
        let iw = invalid_w.as_ptr();
        let ia: *const i8 = invalid_a.as_ptr().cast();
        let raw1 = RawMsiHandle::from_raw(1);

        // SAFETY: Valid NUL-terminated, invalid-encoding, or explicitly null pointers passed to FFI entry points.
        unsafe {
            for (h, d_w, f_w, d_a, f_a, code) in [
                (RawMsiHandle::NULL, dw, dw, da, da, 87),
                (raw1, ptr::null(), dw, ptr::null(), da, 87),
                (raw1, dw, ptr::null(), da, ptr::null(), 87),
                (raw1, dw, dw, da, da, 0),
                (raw1, iw, dw, ia, da, 0),
                (raw1, dw, iw, da, ia, 0),
            ] {
                assert_eq!(
                    MsiDatabaseImportW(h, ExportDirectoryW(d_w), FilePathW(f_w)),
                    code
                );
                assert_eq!(
                    MsiDatabaseImportA(h, ExportDirectoryA(d_a), FilePathA(f_a)),
                    code
                );
            }

            assert_eq!(
                MsiDatabaseExportW(
                    RawMsiHandle::NULL,
                    TableNameW(dw),
                    ExportDirectoryW(dw),
                    FilePathW(dw)
                ),
                87
            );
            assert_eq!(
                MsiDatabaseExportA(
                    RawMsiHandle::NULL,
                    TableNameA(da),
                    ExportDirectoryA(da),
                    FilePathA(da)
                ),
                87
            );
            for ((tw, dw_p, fw), (ta, da_p, fa)) in [
                ((ptr::null(), dw, dw), (ptr::null(), da, da)),
                ((dw, ptr::null(), dw), (da, ptr::null(), da)),
                ((dw, dw, ptr::null()), (da, da, ptr::null())),
            ] {
                assert_eq!(
                    MsiDatabaseExportW(raw1, TableNameW(tw), ExportDirectoryW(dw_p), FilePathW(fw)),
                    87
                );
                assert_eq!(
                    MsiDatabaseExportA(raw1, TableNameA(ta), ExportDirectoryA(da_p), FilePathA(fa)),
                    87
                );
            }
            for h in [non_db, valid_db] {
                assert_eq!(
                    MsiDatabaseExportW(h, TableNameW(dw), ExportDirectoryW(dw), FilePathW(dw)),
                    0
                );
                assert_eq!(
                    MsiDatabaseExportA(h, TableNameA(da), ExportDirectoryA(da), FilePathA(da)),
                    0
                );
            }
            for ((tw, dw_p, fw), (ta, da_p, fa)) in [
                ((iw, dw, dw), (ia, da, da)),
                ((dw, iw, dw), (da, ia, da)),
                ((dw, dw, iw), (da, da, ia)),
            ] {
                assert_eq!(
                    MsiDatabaseExportW(raw1, TableNameW(tw), ExportDirectoryW(dw_p), FilePathW(fw)),
                    0
                );
                assert_eq!(
                    MsiDatabaseExportA(raw1, TableNameA(ta), ExportDirectoryA(da_p), FilePathA(fa)),
                    0
                );
            }
        }
        assert_database_apply_transform_param_matrix(valid_db, non_db, dw, da);
        assert!(crate::handles::close_handle(valid_db));
        assert!(crate::handles::close_handle(non_db));
    }

    /// Tests database merge, import, export, transform, and `_ForceCodepage` mutation FFI exports.
    #[test]
    fn test_msi_database_mutation_stubs() {
        let dummy_w = [u16::from(b'A'), 0];
        let dummy_a = [i32::from(b'A'), 0];
        let invalid_w = [0xD800_u16, 0];
        let invalid_a = [i32::from(0xFF_u8), 0];

        assert_database_merge_matrix(&dummy_w, &dummy_a, &invalid_w, &invalid_a);
        assert_database_import_export_and_transform_stubs(
            &dummy_w, &dummy_a, &invalid_w, &invalid_a,
        );

        let live_cp_db = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: msi::wix::linker::LinkedDatabase::default(),
                state: 1,
            },
        ));
        let temp_cp_dir =
            std::env::temp_dir().join(format!("msi_ffi_cp_test_{}", std::process::id()));
        assert!(std::fs::create_dir_all(&temp_cp_dir).is_ok());
        let folder_c =
            std::ffi::CString::new(temp_cp_dir.to_string_lossy().to_string()).unwrap_or_default();
        let table_cp = std::ffi::CString::new("_ForceCodepage").unwrap_or_default();
        let file_cp = std::ffi::CString::new("_ForceCodepage.idt").unwrap_or_default();
        let non_db_rec = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
            crate::types::MsiRecordHandle {
                inner: msi::database::tables::record::Record::new(),
            },
        ));
        let prop_idt_path = temp_cp_dir.join("Property.idt");
        assert!(std::fs::write(
            &prop_idt_path,
            "Property\tValue\ns72\tl0\nProperty\tProperty\nProductName\tDemo\n"
        )
        .is_ok());
        let file_prop = std::ffi::CString::new("Property.idt").unwrap_or_default();

        // SAFETY: Valid C strings and handles passed to `MsiDatabaseExportA` / `MsiDatabaseImportA`.
        unsafe {
            assert_eq!(
                MsiDatabaseExportA(
                    live_cp_db,
                    TableNameA(table_cp.as_ptr()),
                    ExportDirectoryA(folder_c.as_ptr()),
                    FilePathA(file_cp.as_ptr())
                ),
                0
            );
            assert_eq!(
                MsiDatabaseImportA(
                    live_cp_db,
                    ExportDirectoryA(folder_c.as_ptr()),
                    FilePathA(file_cp.as_ptr())
                ),
                0
            );
            assert_eq!(
                MsiDatabaseImportA(
                    non_db_rec,
                    ExportDirectoryA(folder_c.as_ptr()),
                    FilePathA(file_cp.as_ptr())
                ),
                0
            );
            assert_eq!(
                MsiDatabaseImportA(
                    non_db_rec,
                    ExportDirectoryA(folder_c.as_ptr()),
                    FilePathA(file_prop.as_ptr())
                ),
                0
            );
        }
        assert!(crate::handles::close_handle(non_db_rec));
        assert!(crate::handles::close_handle(live_cp_db));
        assert!(std::fs::remove_dir_all(&temp_cp_dir).is_ok());
    }
}
