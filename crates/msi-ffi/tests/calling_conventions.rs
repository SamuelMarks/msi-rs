//! Calling convention verification tests.

use msi_ffi::handles::RawMsiHandle;

/// Verifies that Win32 MSI API exports use the `extern "system"` calling convention
/// and return the expected Win32 status codes when invoked through typed function pointers.
#[test]
fn test_verify_calling_conventions() {
    let close_fn: extern "system" fn(RawMsiHandle) -> msi_ffi::win32::Uint =
        msi_ffi::MsiCloseHandle;
    let create_fn: extern "system" fn(msi_ffi::win32::Uint) -> RawMsiHandle =
        msi_ffi::win32::record::MsiCreateRecord;
    let open_db_fn: unsafe extern "system" fn(
        msi_ffi::win32::Lpcwstr,
        msi_ffi::win32::Lpcwstr,
        *mut RawMsiHandle,
    ) -> msi_ffi::win32::Uint = msi_ffi::win32::database::MsiOpenDatabaseW;
    let open_view_fn: unsafe extern "system" fn(
        RawMsiHandle,
        msi_ffi::win32::Lpcwstr,
        *mut RawMsiHandle,
    ) -> msi_ffi::win32::Uint = msi_ffi::win32::database::MsiDatabaseOpenViewW;
    let db_state_fn: extern "system" fn(RawMsiHandle) -> msi_ffi::win32::database::Msidbstate =
        msi_ffi::win32::database::MsiGetDatabaseState;

    let h_rec = create_fn(2);
    assert!(!h_rec.is_null());
    assert_eq!(close_fn(h_rec), msi_ffi::win32::ERROR_SUCCESS);
    assert_eq!(close_fn(RawMsiHandle::NULL), msi_ffi::win32::ERROR_SUCCESS);
    assert_eq!(
        close_fn(RawMsiHandle::from_raw(0xDEAD_BEEF)),
        msi_ffi::win32::ERROR_INVALID_HANDLE
    );

    // SAFETY: Passing null pointers is explicitly validated and rejected with `ERROR_INVALID_PARAMETER`.
    unsafe {
        assert_eq!(
            open_db_fn(std::ptr::null(), std::ptr::null(), std::ptr::null_mut()),
            msi_ffi::win32::ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            open_view_fn(RawMsiHandle::NULL, std::ptr::null(), std::ptr::null_mut()),
            msi_ffi::win32::ERROR_INVALID_PARAMETER
        );
    }
    assert_eq!(db_state_fn(RawMsiHandle::NULL), -1);
}
