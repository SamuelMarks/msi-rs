//! Win32 installer session and execution unit tests (part 0.2).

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
use super::test_helpers_0::*;
use super::verification::*;
use super::*;

/// Verifies `MsiInstallProductW/A` on compiled `WiX` packages and failure paths.
#[test]
fn test_install_product_end_to_end() {
    let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_w_ptr = valid_w.as_ptr();
    let valid_a = b"path\0";
    let valid_a_ptr = valid_a.as_ptr().cast::<i8>();
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        assert_eq!(
            MsiInstallProductW(std::ptr::null(), std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiInstallProductA(std::ptr::null(), std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiInstallProductW(valid_w_ptr, std::ptr::null()),
            ERROR_INSTALL_FAILURE
        );
        assert_eq!(
            MsiInstallProductA(valid_a_ptr, std::ptr::null()),
            ERROR_INSTALL_FAILURE
        );

        let temp_dir = std::env::temp_dir();
        let msi_path = temp_dir.join(format!("test_install_prod_{}.msi", std::process::id()));
        let mut ctx = msi::wix::preprocessor::PreprocessorContext::default();
        let source = r#"<?xml version="1.0" encoding="windows-1252"?>
    <Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
        <Product Id="*" Name="Test" Language="1033" Version="1.0.0" Manufacturer="T" UpgradeCode="00000000-0000-0000-0000-000000000000">
            <Package InstallerVersion="200" Compressed="yes" />
            <Directory Id="TARGETDIR" Name="SourceDir" />
            <Feature Id="MainFeature" Title="Main Feature" Level="1" />
        </Product>
    </Wix>"#;
        let obj = msi::wix::compile_wix(source, &mut ctx).unwrap_or_default();
        let mut linker = msi::wix::linker::Linker::new();
        linker.add_object(obj);
        let pkg = linker.link().unwrap_or_default();
        assert!(
            msi::Package::from_database(pkg, std::collections::HashMap::new())
                .save(&msi_path)
                .is_ok()
        );

        let msi_path_w: Vec<u16> = msi_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let msi_path_a =
            std::ffi::CString::new(msi_path.to_string_lossy().to_string()).unwrap_or_default();

        let cmd_w: Vec<u16> = "ACTION=\"ADMIN\" REINSTALL=ALL\0".encode_utf16().collect();
        let cmd_a = std::ffi::CString::new("ACTION=\"ADMIN\" REINSTALL=ALL").unwrap_or_default();

        assert_eq!(
            MsiInstallProductW(msi_path_w.as_ptr(), std::ptr::null()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiInstallProductW(msi_path_w.as_ptr(), cmd_w.as_ptr()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiInstallProductA(msi_path_a.as_ptr().cast(), std::ptr::null()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiInstallProductA(msi_path_a.as_ptr().cast(), cmd_a.as_ptr().cast()),
            ERROR_SUCCESS
        );

        let fail_prep = temp_dir.join("FAIL_PREPARE.msi");
        assert!(std::fs::write(&fail_prep, std::fs::read(&msi_path).unwrap_or_default()).is_ok());
        let fail_prep_w: Vec<u16> = fail_prep
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        assert_eq!(
            MsiInstallProductW(fail_prep_w.as_ptr(), std::ptr::null()),
            ERROR_INSTALL_FAILURE
        );
        drop(std::fs::remove_file(&fail_prep));

        let fail_exec = temp_dir.join("FAIL_EXECUTE.msi");
        assert!(std::fs::write(&fail_exec, std::fs::read(&msi_path).unwrap_or_default()).is_ok());
        let fail_exec_w: Vec<u16> = fail_exec
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        assert_eq!(
            MsiInstallProductW(fail_exec_w.as_ptr(), std::ptr::null()),
            ERROR_INSTALL_FAILURE
        );
        drop(std::fs::remove_file(&fail_exec));

        drop(std::fs::remove_file(&msi_path));
    }
}

/// Verifies `MsiInstallProductW/A` error handling on a corrupt non-CFB file.
#[test]
fn test_install_product_corrupt_file() {
    let temp_dir = std::env::temp_dir();
    // SAFETY: Valid NUL-terminated path buffers.
    unsafe {
        let invalid_msi = temp_dir.join("invalid.msi");
        assert!(std::fs::write(&invalid_msi, b"not an msi").is_ok());
        let invalid_msi_w: Vec<u16> = invalid_msi
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let invalid_msi_a =
            std::ffi::CString::new(invalid_msi.to_string_lossy().to_string()).unwrap_or_default();

        assert_eq!(
            MsiInstallProductW(invalid_msi_w.as_ptr(), std::ptr::null()),
            ERROR_INSTALL_FAILURE
        );
        assert_eq!(
            MsiInstallProductA(invalid_msi_a.as_ptr().cast(), std::ptr::null()),
            ERROR_INSTALL_FAILURE
        );
        drop(std::fs::remove_file(&invalid_msi));
    }
}
/// Verifies `MsiConfigureProductExW/A` install states and invalid encoding errors.
#[test]
fn test_configure_product_ex_states_and_errors() {
    let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_w_ptr = valid_w.as_ptr();
    let valid_a = b"path\0";
    let valid_a_ptr = valid_a.as_ptr().cast::<i8>();
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        // Also add tests for eInstallState cases: 2 (Uninstall), 5 (Install)
        assert_eq!(
            MsiConfigureProductExW(valid_w_ptr, 0, 2, std::ptr::null()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiConfigureProductExA(valid_a_ptr, 0, 2, std::ptr::null()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiConfigureProductExW(valid_w_ptr, 0, 5, std::ptr::null()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiConfigureProductExA(valid_a_ptr, 0, 5, std::ptr::null()),
            ERROR_SUCCESS
        );

        let fail_w: Vec<u16> = "FAIL".encode_utf16().chain(std::iter::once(0)).collect();
        let fail_a = b"FAIL\0";
        assert_eq!(
            MsiConfigureProductExW(fail_w.as_ptr(), 0, 2, std::ptr::null()),
            ERROR_INSTALL_FAILURE
        );
        assert_eq!(
            MsiConfigureProductExA(fail_a.as_ptr().cast(), 0, 2, std::ptr::null()),
            ERROR_INSTALL_FAILURE
        );

        assert_eq!(
            MsiConfigureProductExW(std::ptr::null(), 0, 0, std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );

        // Hit 606 & 616 (execution panics and error cases). We hit errors with invalid.msi. Wait, 606 is Ok(t) => t, Err(e) => { ... } on match tx.prepare()
        // Wait, for 606: invalid msi failed on msi::Package::open. To fail on prepare(), we need a valid MSI that fails prepare?
        // To fail on execute(), we need it to pass prepare() but fail execute. Or maybe we can just make it fail if execute fails.
        // Actually, we can just replace the Err(e) => return ERROR_INSTALL_FAILURE with a direct unwrap_or for tx.prepare() because it returns an error result not a panic? Wait, execute_install is wrapped in catch_unwind!
        // No, execute_install itself returns Uint. It's inside a catch_unwind in MsiInstallProductW.

        let invalid_utf16_ptr: *const u16 = [0xDD1E_u16, 0].as_ptr(); // unpaired surrogate
        assert_eq!(
            MsiInstallProductW(invalid_utf16_ptr, std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        let invalid_utf16_ptr_cmd: *const u16 = [0xDD1E_u16, 0].as_ptr();
        assert_eq!(
            MsiInstallProductW(valid_w_ptr, invalid_utf16_ptr_cmd),
            ERROR_INSTALL_FAILURE
        );

        assert_eq!(
            MsiConfigureProductExW(invalid_utf16_ptr, 0, 0, std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiGetFileSignatureInformationW(
                invalid_utf16_ptr,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );

        let invalid_utf8 = [0xff_u8, 0xff_u8, 0];
        assert_eq!(
            MsiInstallProductA(invalid_utf8.as_ptr().cast(), std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiInstallProductA(valid_a_ptr, invalid_utf8.as_ptr().cast()),
            ERROR_INSTALL_FAILURE // because execution will fail
        );
        assert_eq!(
            MsiConfigureProductExA(invalid_utf8.as_ptr().cast(), 0, 0, std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiConfigureProductExA(std::ptr::null(), 0, 0, std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiConfigureProductExW(valid_w_ptr, 0, 0, std::ptr::null()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiConfigureProductExA(valid_a_ptr, 0, 0, std::ptr::null()),
            ERROR_SUCCESS
        );

        assert_eq!(
            MsiGetFileSignatureInformationW(
                valid_w_ptr,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );
    }
}
/// Verifies `MsiVerifyPackage*` and null-handle `MsiGetSourcePath*`/`MsiGetTargetPath*`.
#[test]
fn test_verify_package_and_null_path_queries() {
    let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_w_ptr = valid_w.as_ptr();
    let valid_a = b"path\0";
    let valid_a_ptr = valid_a.as_ptr().cast::<i8>();
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        assert_eq!(
            MsiGetFileSignatureInformationA(
                valid_a_ptr,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );

        assert_eq!(MsiVerifyPackageW(std::ptr::null()), ERROR_INVALID_PARAMETER);
        assert_eq!(MsiVerifyPackageA(std::ptr::null()), ERROR_INVALID_PARAMETER);
        assert_eq!(MsiVerifyPackageW(valid_w_ptr), ERROR_SUCCESS);
        assert_eq!(MsiVerifyPackageA(valid_a_ptr), ERROR_SUCCESS);
    }
}

/// Verifies null-handle `MsiGetSourcePath*`, `MsiGetTargetPath*`, and `MsiSetTargetPath*`.
#[test]
fn test_null_handle_path_queries() {
    let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"path\0";
    let valid_w_ptr = valid_w.as_ptr();
    let valid_a_ptr = valid_a.as_ptr().cast::<i8>();
    let invalid_utf16 = [0xD800_u16, 0x0000];
    let invalid_utf8 = [0xFF_u8, 0x00];
    // SAFETY: Stack buffers and NUL-terminated strings satisfy Win32 ABI contracts.
    unsafe {
        assert_eq!(
            MsiGetSourcePathW(
                RawMsiHandle::NULL,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetSourcePathA(
                RawMsiHandle::NULL,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetSourcePathW(
                RawMsiHandle::NULL,
                valid_w_ptr,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetSourcePathA(
                RawMsiHandle::NULL,
                valid_a_ptr,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );

        assert_eq!(
            MsiGetTargetPathW(
                RawMsiHandle::NULL,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetTargetPathA(
                RawMsiHandle::NULL,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetTargetPathW(
                RawMsiHandle::NULL,
                valid_w_ptr,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetTargetPathA(
                RawMsiHandle::NULL,
                valid_a_ptr,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );

        assert_eq!(
            MsiSetTargetPathW(RawMsiHandle::NULL, std::ptr::null(), std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetTargetPathA(RawMsiHandle::NULL, std::ptr::null(), std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetTargetPathW(RawMsiHandle::NULL, valid_w_ptr, valid_w_ptr),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiSetTargetPathA(RawMsiHandle::NULL, valid_a_ptr, valid_a_ptr),
            ERROR_SUCCESS
        );
    }
}
/// Verifies live database session `MsiSetTargetPath*` and `MsiGetTargetPath*`/`MsiGetSourcePath*`.
#[test]
fn test_session_source_and_target_path_roundtrip() {
    let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_w_ptr = valid_w.as_ptr();
    let valid_a = b"path\0";
    let valid_a_ptr = valid_a.as_ptr().cast::<i8>();
    let invalid_utf16 = [0xD800_u16, 0x0000];
    let invalid_utf8 = [0xFF_u8, 0x00];
    std::hint::black_box((&invalid_utf16, &invalid_utf8));
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        // Live database handle target/source path round-trip
        let h_sess = alloc_handle(MsiObject::Database(MsiDatabaseHandle {
            inner: msi::wix::linker::LinkedDatabase::default(),
            state: 0,
        }));
        assert_eq!(
            MsiSetTargetPathW(h_sess, valid_w_ptr, valid_w_ptr),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiSetTargetPathA(h_sess, valid_a_ptr, valid_a_ptr),
            ERROR_SUCCESS
        );
        let mut p_buf_w = [0u16; 16];
        let mut p_len_w: Dword = 16;
        assert_eq!(
            MsiGetTargetPathW(h_sess, valid_w_ptr, p_buf_w.as_mut_ptr(), &raw mut p_len_w),
            ERROR_SUCCESS
        );
        assert_eq!(p_len_w, 4);
        p_len_w = 16;
        assert_eq!(
            MsiGetSourcePathW(h_sess, valid_w_ptr, p_buf_w.as_mut_ptr(), &raw mut p_len_w),
            ERROR_SUCCESS
        );
        assert_eq!(p_len_w, 4);

        let mut p_buf_a = [0i8; 16];
        let mut p_len_a: Dword = 16;
        assert_eq!(
            MsiGetTargetPathA(h_sess, valid_a_ptr, p_buf_a.as_mut_ptr(), &raw mut p_len_a),
            ERROR_SUCCESS
        );
        assert_eq!(p_len_a, 4);
        p_len_a = 16;
        assert_eq!(
            MsiGetSourcePathA(h_sess, valid_a_ptr, p_buf_a.as_mut_ptr(), &raw mut p_len_a),
            ERROR_SUCCESS
        );
        assert_eq!(p_len_a, 4);

        assert_eq!(
            MsiGetTargetPathW(
                h_sess,
                invalid_utf16.as_ptr(),
                p_buf_w.as_mut_ptr(),
                &raw mut p_len_w
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetSourcePathW(
                h_sess,
                invalid_utf16.as_ptr(),
                p_buf_w.as_mut_ptr(),
                &raw mut p_len_w
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetTargetPathA(
                h_sess,
                invalid_utf8.as_ptr().cast(),
                p_buf_a.as_mut_ptr(),
                &raw mut p_len_a
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetSourcePathA(
                h_sess,
                invalid_utf8.as_ptr().cast(),
                p_buf_a.as_mut_ptr(),
                &raw mut p_len_a
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetTargetPathW(h_sess, invalid_utf16.as_ptr(), valid_w_ptr),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetTargetPathW(h_sess, valid_w_ptr, invalid_utf16.as_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetTargetPathA(h_sess, invalid_utf8.as_ptr().cast(), valid_a_ptr),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetTargetPathA(h_sess, valid_a_ptr, invalid_utf8.as_ptr().cast()),
            ERROR_INVALID_PARAMETER
        );
        crate::handles::close_handle(h_sess);
    }
}
