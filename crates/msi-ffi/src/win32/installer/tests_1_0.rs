//! Win32 installer session and execution unit tests (part 1.0).

#![allow(
    unused_imports,
    clippy::wildcard_imports,
    clippy::similar_names,
    clippy::as_underscore,
    clippy::as_pointer_underscore,
    clippy::ptr_as_ptr,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files; Split submodule or test module imports sibling/parent FFI definitions via wildcard; Paired domain identifiers (such as ANSI/Wide, source/target, or x/y coordinates) intentionally mirror each other; Intentional clippy::as_underscore allowance for domain/ABI compatibility; Intentional clippy::as_pointer_underscore allowance for domain/ABI compatibility; Intentional clippy::ptr_as_ptr allowance for domain/ABI compatibility"
)]
use crate::handles::{alloc_handle, close_handle, MsiObject, RawMsiHandle, MSI_NULL_HANDLE};
use crate::types::MsiDatabaseHandle;
use crate::win32::{
    Dword, Lpcstr, Lpcwstr, Lpstr, Lpwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_HANDLE,
    ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_SUCCESS,
};
use std::ffi::CString;
use std::ptr;

use super::execution::*;
use super::open::*;
use super::paths::*;
use super::verification::*;
use super::*;

#[test]
fn test_installer_prepare_and_execute_errors() {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        use msi::database::record::FieldValue;
        use msi::database::record::Record;

        let mut bad_row = Record::new();
        bad_row.push(FieldValue::String("CostInitialize".to_string()));
        bad_row.push(FieldValue::String("1 ==".to_string()));
        bad_row.push(FieldValue::Short(100));

        let mut b_prep = msi::Package::builder()
            .product_name("Test")
            .version(msi::package::ProductVersion::new(1, 0, 0))
            .product_code("{00000000-0000-0000-0000-000000000000}")
            .manufacturer("Test")
            .upgrade_code("{00000000-0000-0000-0000-000000000001}");

        b_prep = b_prep.add_record("InstallExecuteSequence", bad_row);
        let pkg = b_prep.build().unwrap_or_default();

        let path_prep = std::env::temp_dir().join("msi-ffi-test-fail-prep.msi");
        assert!(std::fs::write(&path_prep, pkg.to_bytes().unwrap_or_default()).is_ok());

        let path_prep_w: Vec<u16> = path_prep
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        assert_eq!(
            MsiInstallProductW(path_prep_w.as_ptr(), ptr::null()),
            ERROR_INSTALL_FAILURE
        );
        assert_eq!(
            MsiInstallProductA(
                CString::new(path_prep.to_str().unwrap_or(""))
                    .unwrap_or_default()
                    .as_ptr(),
                ptr::null()
            ),
            ERROR_INSTALL_FAILURE
        );
    }
}

#[test]
fn test_parse_command_line_edge_cases() {
    let mut context = msi::execution::EvaluationContext::new();
    parse_command_line("  PROP=1  ", &mut context);
    assert_eq!(context.get_property("PROP"), Some("1"));
}

/// Verifies `ERROR_UNKNOWN_PRODUCT` (`1605`) return codes for unimplemented product/script stubs.
#[test]
fn test_installer_unimplemented_stubs() {
    // SAFETY: Passing NULL pointers to stubbed endpoints is explicitly handled.
    unsafe {
        assert_eq!(MsiDeleteUserDataA(ptr::null(), ptr::null(), 0), 1605);
        assert_eq!(MsiDeleteUserDataW(ptr::null(), ptr::null(), 0), 1605);
        assert_eq!(
            MsiGetProductCodeFromPackageCodeA(ptr::null(), ptr::null_mut()),
            1605
        );
        assert_eq!(
            MsiGetProductCodeFromPackageCodeW(ptr::null(), ptr::null_mut()),
            1605
        );
        assert_eq!(
            MsiGetProductInfoFromScriptA(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            1605
        );
        assert_eq!(
            MsiGetProductInfoFromScriptW(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            1605
        );
        assert_eq!(MsiInstallMissingFileA(ptr::null(), ptr::null()), 1605);
        assert_eq!(MsiInstallMissingFileW(ptr::null(), ptr::null()), 1605);
        assert_eq!(MsiNotifySidChangeA(ptr::null(), ptr::null()), 1605);
        assert_eq!(QueryInstanceCount(ptr::null(), ptr::null_mut()), 1605);
    }
}

/// Verifies directory hierarchy target-path recalculation and `MsiVerifyDiskSpace` handle checks.
#[test]
fn test_target_path_recalculation_and_disk_space() {
    // SAFETY: Passing valid `RawMsiHandle`s and NUL-terminated directory buffers.
    unsafe {
        assert_eq!(MsiNotifySidChangeW(ptr::null(), ptr::null()), 1605);
        assert_eq!(MsiSetOfflineContextW(0, ptr::null()), 1605);
        assert_eq!(MsiVerifyDiskSpace(RawMsiHandle::NULL), 1605);
        let mut db = msi::wix::linker::LinkedDatabase::default();
        db.tables.insert(
            "Directory".to_string(),
            vec![
                msi::database::tables::record::Record::with_fields(vec![
                    msi::database::FieldValue::String("TARGETDIR".to_string()),
                    msi::database::FieldValue::String("TARGETDIR".to_string()),
                    msi::database::FieldValue::String("SourceDir".to_string()),
                ]),
                msi::database::tables::record::Record::with_fields(vec![
                    msi::database::FieldValue::String("INSTALLDIR".to_string()),
                    msi::database::FieldValue::String("TARGETDIR".to_string()),
                    msi::database::FieldValue::String("SHORT|Acme".to_string()),
                ]),
                msi::database::tables::record::Record::with_fields(vec![
                    msi::database::FieldValue::String("DOTDIR".to_string()),
                    msi::database::FieldValue::String("INSTALLDIR".to_string()),
                    msi::database::FieldValue::Null,
                ]),
                msi::database::tables::record::Record::with_fields(vec![
                    msi::database::FieldValue::Null,
                ]),
                msi::database::tables::record::Record::with_fields(vec![
                    msi::database::FieldValue::String("NOPARENT".to_string()),
                    msi::database::FieldValue::Null,
                ]),
            ],
        );
        set_target_path_and_recalculate(&mut db, "TARGETDIR", "C:\\Root\\");
        assert_eq!(db.get_property_value("INSTALLDIR"), Some("C:\\Root\\Acme"));
        assert_eq!(db.get_property_value("DOTDIR"), Some("C:\\Root\\Acme"));
        let h_db = alloc_handle(MsiObject::Database(MsiDatabaseHandle {
            inner: db,
            state: 0,
        }));
        assert_eq!(MsiVerifyDiskSpace(h_db), ERROR_SUCCESS);
        let h_rec = alloc_handle(MsiObject::Record(crate::types::MsiRecordHandle {
            inner: msi::database::tables::record::Record::new(),
        }));
        assert_eq!(
            MsiVerifyDiskSpace(h_rec),
            crate::win32::ERROR_INVALID_HANDLE
        );
        crate::handles::close_handle(h_db);
        crate::handles::close_handle(h_rec);
    }
}

/// Verifies size-only path probes, null folder path checks, and empty `DefaultDir` recalculation.
#[test]
fn test_source_and_target_path_probes_and_empty_default_dir() {
    // SAFETY: Passing valid `RawMsiHandle`s and NUL-terminated directory buffers.
    unsafe {
        let h_rec = alloc_handle(MsiObject::Record(crate::types::MsiRecordHandle {
            inner: msi::database::tables::record::Record::new(),
        }));
        let dir_w: Vec<u16> = "TARGETDIR\0".encode_utf16().collect();
        let dir_a = b"TARGETDIR\0";
        let mut src_cch: Dword = 0;
        assert_eq!(
            MsiGetSourcePathW(h_rec, dir_w.as_ptr(), ptr::null_mut(), &raw mut src_cch,),
            ERROR_MORE_DATA
        );
        src_cch = 0;
        assert_eq!(
            MsiGetSourcePathA(
                h_rec,
                dir_a.as_ptr().cast(),
                ptr::null_mut(),
                &raw mut src_cch,
            ),
            ERROR_MORE_DATA
        );
        src_cch = 0;
        assert_eq!(
            MsiGetTargetPathW(h_rec, dir_w.as_ptr(), ptr::null_mut(), &raw mut src_cch,),
            ERROR_MORE_DATA
        );
        src_cch = 0;
        assert_eq!(
            MsiGetTargetPathA(
                h_rec,
                dir_a.as_ptr().cast(),
                ptr::null_mut(),
                &raw mut src_cch,
            ),
            ERROR_MORE_DATA
        );
        assert_eq!(
            MsiSetTargetPathW(h_rec, dir_w.as_ptr(), ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetTargetPathA(h_rec, dir_a.as_ptr().cast(), ptr::null()),
            ERROR_INVALID_PARAMETER
        );

        let mut dir_db = msi::wix::linker::LinkedDatabase::default();
        dir_db.tables.insert(
            "Directory".to_string(),
            vec![msi::database::tables::record::Record::with_fields(vec![
                msi::database::tables::record::FieldValue::String("EMPTYCHILD".to_string()),
                msi::database::tables::record::FieldValue::String("TARGETDIR".to_string()),
                msi::database::tables::record::FieldValue::String(String::new()),
            ])],
        );
        let h_dir_db = alloc_handle(MsiObject::Database(MsiDatabaseHandle {
            inner: dir_db,
            state: 0,
        }));
        let root_val_w: Vec<u16> = "/tmp/root\0".encode_utf16().collect();
        assert_eq!(
            MsiSetTargetPathW(h_dir_db, dir_w.as_ptr(), root_val_w.as_ptr()),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(h_dir_db);

        assert_eq!(
            MsiSetTargetPathW(h_rec, dir_w.as_ptr(), dir_w.as_ptr()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiSetTargetPathA(h_rec, dir_a.as_ptr().cast(), dir_a.as_ptr().cast()),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(h_rec);
    }
}
