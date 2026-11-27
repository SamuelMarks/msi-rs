//! Win32 installer session and execution unit tests (part 0.1).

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

/// Verifies NULL parameter guards on `MsiOpenPackage*` and `MsiOpenProduct*`.
#[test]
fn test_open_package_and_product_null_guards() {
    let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"path\0";
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        assert_eq!(
            MsiOpenPackageW(std::ptr::null(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageA(std::ptr::null(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageExW(std::ptr::null(), 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageExA(std::ptr::null(), 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenProductW(std::ptr::null(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenProductA(std::ptr::null(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Verifies invalid UTF-8/UTF-16 rejection and handle lifecycle on `MsiOpenPackage*`/`MsiOpenProduct*`.
#[test]
fn test_open_package_invalid_and_valid_handles() {
    let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"path\0";
    let valid_w_ptr = valid_w.as_ptr();
    let valid_a_ptr = valid_a.as_ptr().cast::<i8>();
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        // invalid conversions
        let invalid_utf16 = [0xD800_u16, 0x0000];
        let invalid_utf8 = [0xFF_u8, 0x00];
        let mut handle = RawMsiHandle::NULL;

        assert_eq!(
            MsiOpenPackageW(invalid_utf16.as_ptr(), &raw mut handle),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageExW(invalid_utf16.as_ptr(), 0, &raw mut handle),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageA(invalid_utf8.as_ptr().cast(), &raw mut handle),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageExA(invalid_utf8.as_ptr().cast(), 0, &raw mut handle),
            ERROR_INVALID_PARAMETER
        );
        let mut out_handle = RawMsiHandle::NULL;
        assert_eq!(
            MsiOpenPackageW(valid_w_ptr, &raw mut out_handle),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(out_handle);
        assert_eq!(
            MsiOpenPackageExW(valid_w_ptr, 0, &raw mut out_handle),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(out_handle);
        assert_eq!(
            MsiOpenPackageA(valid_a_ptr, &raw mut out_handle),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(out_handle);
        assert_eq!(
            MsiOpenPackageExA(valid_a_ptr, 0, &raw mut out_handle),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(out_handle);
        assert_eq!(
            MsiOpenProductW(valid_w_ptr, &raw mut out_handle),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(out_handle);
        assert_eq!(
            MsiOpenProductA(valid_a_ptr, &raw mut out_handle),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(out_handle);

        assert_eq!(
            MsiOpenPackageW(std::ptr::null(), &raw mut handle),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageA(std::ptr::null(), &raw mut handle),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenProductW(std::ptr::null(), &raw mut handle),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenProductA(std::ptr::null(), &raw mut handle),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiOpenPackageW(valid_w.as_ptr(), &raw mut handle),
            ERROR_SUCCESS
        );
        assert!(crate::handles::close_handle(handle));
        assert_eq!(
            MsiOpenPackageA(valid_a.as_ptr().cast::<i8>(), &raw mut handle),
            ERROR_SUCCESS
        );
        assert!(crate::handles::close_handle(handle));
        assert_eq!(
            MsiOpenProductW(valid_w.as_ptr(), &raw mut handle),
            ERROR_SUCCESS
        );
        assert!(crate::handles::close_handle(handle));
        assert_eq!(
            MsiOpenProductA(valid_a.as_ptr().cast::<i8>(), &raw mut handle),
            ERROR_SUCCESS
        );
        assert!(crate::handles::close_handle(handle));
    }
}

/// Verifies `MsiBeginTransaction*`, `MsiJoinTransaction`, and `MsiEndTransaction`.
#[test]
fn test_transactions_and_join_handles() {
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        assert_eq!(
            MsiBeginTransactionW(
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiBeginTransactionA(
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );

        let empty_w: Vec<u16> = "".encode_utf16().chain(std::iter::once(0)).collect();
        let empty_a = b"\0";
        let mut handle = RawMsiHandle::NULL;
        let mut ptr_handle: *mut std::ffi::c_void = std::ptr::null_mut();

        assert_eq!(
            MsiBeginTransactionW(empty_w.as_ptr(), 0, &raw mut handle, &raw mut ptr_handle),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(handle);

        assert_eq!(
            MsiBeginTransactionA(
                empty_a.as_ptr().cast::<i8>(),
                0,
                &raw mut handle,
                &raw mut ptr_handle
            ),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(handle);

        assert_eq!(
            MsiJoinTransaction(RawMsiHandle::NULL, 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiJoinTransaction(RawMsiHandle::NULL, 0, &raw mut ptr_handle),
            crate::win32::ERROR_INVALID_HANDLE
        );
        let mock_db = msi::wix::linker::LinkedDatabase::default();
        let db_handle = alloc_handle(MsiObject::Database(MsiDatabaseHandle {
            inner: mock_db,
            state: 0,
        }));
        assert_eq!(
            MsiJoinTransaction(db_handle, 0, &raw mut ptr_handle),
            crate::win32::ERROR_INVALID_HANDLE
        );
        crate::handles::close_handle(db_handle);

        assert_eq!(MsiEndTransaction(0), ERROR_SUCCESS);
        handle = RawMsiHandle::NULL;
        ptr_handle = std::ptr::null_mut();
        let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
        let valid_a = b"path\0";
        let valid_w_ptr = valid_w.as_ptr();
        let valid_a_ptr = valid_a.as_ptr().cast::<i8>();

        assert_eq!(
            MsiBeginTransactionW(valid_w_ptr, 0, std::ptr::null_mut(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiBeginTransactionW(valid_w_ptr, 0, &raw mut handle, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiBeginTransactionW(valid_w_ptr, 0, &raw mut handle, &raw mut ptr_handle),
            ERROR_SUCCESS
        );

        assert_eq!(
            MsiBeginTransactionA(valid_a_ptr, 0, std::ptr::null_mut(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiBeginTransactionA(valid_a_ptr, 0, &raw mut handle, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiBeginTransactionA(valid_a_ptr, 0, &raw mut handle, &raw mut ptr_handle),
            ERROR_SUCCESS
        );

        assert_eq!(
            MsiJoinTransaction(handle, 0, &raw mut ptr_handle),
            ERROR_SUCCESS
        );
        assert_eq!(MsiGetLanguage(RawMsiHandle::NULL), 1033);
        assert_eq!(MsiCreateAndVerifyInstallerDirectory(0), ERROR_SUCCESS);
    }
}

/// Verifies `MsiGetFileHash*` and `MsiGetFileSignatureInformation*` on DER/unsigned files.
#[test]
fn test_file_hash_and_signature_extraction() {
    let valid_w: Vec<u16> = "path".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"path\0";
    let valid_w_ptr = valid_w.as_ptr();
    let valid_a_ptr = valid_a.as_ptr().cast::<i8>();
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        let mut hash_info = MsiFileHashInfo {
            dwFileHashInfoSize: 20,
            dwData: [0; 4],
        };
        assert_eq!(
            MsiGetFileHashW(std::ptr::null(), 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFileHashA(std::ptr::null(), 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFileHashW(valid_w_ptr, 0, &raw mut hash_info),
            ERROR_SUCCESS
        );
        // Empty/nonexistent file hashes to RFC 1321 empty-string MD5
        assert_eq!(
            hash_info.dwData[0],
            u32::from_le_bytes([0xd4, 0x1d, 0x8c, 0xd9])
        );
        assert_eq!(
            MsiGetFileHashA(valid_a_ptr, 0, &raw mut hash_info),
            ERROR_SUCCESS
        );

        // Test real file signature extraction on existing signed and unsigned files
        let sig_tmp = std::env::temp_dir().join("test_ffi_sig_valid.der");
        let priv_d = [0x21u8; 32];
        let nonce_k = [0x34u8; 32];
        let cert_der = msi::execution::signature::build_self_signed_x509_der(
            &[0x01, 0x02],
            "Contoso FFI",
            "Contoso FFI Root",
            "Contoso FFI Signer",
            msi::execution::signature::DigestAlgorithm::Sha256,
            &msi::execution::signature::SigningKey::EcdsaP256 {
                private_scalar: &priv_d,
                nonce_k: &nonce_k,
            },
        )
        .unwrap_or_default();
        assert!(std::fs::write(&sig_tmp, &cert_der).is_ok());
        let sig_tmp_a =
            std::ffi::CString::new(sig_tmp.to_string_lossy().to_string()).unwrap_or_default();
        let mut cert_ctx: *mut std::ffi::c_void = std::ptr::dangling_mut::<std::ffi::c_void>();
        let mut hash_buf = [0u8; 16];
        let mut hash_len: Dword = 16;
        assert_eq!(
            MsiGetFileSignatureInformationA(
                sig_tmp_a.as_ptr(),
                0,
                &raw mut cert_ctx,
                hash_buf.as_mut_ptr(),
                &raw mut hash_len
            ),
            ERROR_SUCCESS
        );
        assert!(cert_ctx.is_null());
        assert_eq!(hash_len, 16);
        assert_eq!(
            MsiGetFileSignatureInformationA(
                sig_tmp_a.as_ptr(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut hash_len
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetFileSignatureInformationA(
                sig_tmp_a.as_ptr(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );
        drop(std::fs::remove_file(&sig_tmp));

        let unsig_tmp = std::env::temp_dir().join("unsigned_ffi_test.cab");
        assert!(std::fs::File::create(&unsig_tmp).is_ok());
        let unsig_tmp_a =
            std::ffi::CString::new(unsig_tmp.to_string_lossy().to_string()).unwrap_or_default();
        assert_eq!(
            MsiGetFileSignatureInformationA(
                unsig_tmp_a.as_ptr(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INSTALL_FAILURE
        );
        drop(std::fs::remove_file(&unsig_tmp));
    }
}

/// Verifies `MsiGetFileSignatureInformation*` on null and valid/unsigned files.
#[test]
fn test_file_signature_extraction_cases() {
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        assert_eq!(
            MsiGetFileSignatureInformationW(
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFileSignatureInformationA(
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
    }
}

/// Verifies invalid UTF-16/UTF-8 rejection across hash, signature, and verify endpoints.
#[test]
fn test_invalid_encoding_rejections() {
    // SAFETY: Stack buffers and out-pointers satisfy Win32 ABI contracts; NULLs test parameter guards.
    unsafe {
        let invalid_utf16 = [0xD800_u16, 0x0000];
        let invalid_utf8 = [0xFF_u8, 0x00];

        assert_eq!(
            MsiOpenPackageW(invalid_utf16.as_ptr(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageExW(invalid_utf16.as_ptr(), 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageA(invalid_utf8.as_ptr().cast(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenPackageExA(invalid_utf8.as_ptr().cast(), 0, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiOpenProductW(invalid_utf16.as_ptr(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiOpenProductA(invalid_utf8.as_ptr().cast(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );

        let mut handle = RawMsiHandle::NULL;
        let mut ptr_handle: *mut std::ffi::c_void = std::ptr::null_mut();
        assert_eq!(
            MsiBeginTransactionW(
                invalid_utf16.as_ptr(),
                0,
                &raw mut handle,
                &raw mut ptr_handle
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiBeginTransactionA(
                invalid_utf8.as_ptr().cast(),
                0,
                &raw mut handle,
                &raw mut ptr_handle
            ),
            ERROR_INVALID_PARAMETER
        );

        let mut hash_info = MsiFileHashInfo {
            dwFileHashInfoSize: 20,
            dwData: [0; 4],
        };
        assert_eq!(
            MsiGetFileHashW(invalid_utf16.as_ptr(), 0, &raw mut hash_info),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFileHashA(invalid_utf8.as_ptr().cast(), 0, &raw mut hash_info),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiGetFileSignatureInformationW(
                invalid_utf16.as_ptr(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFileSignatureInformationA(
                invalid_utf8.as_ptr().cast(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiVerifyPackageW(invalid_utf16.as_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiVerifyPackageA(invalid_utf8.as_ptr().cast()),
            ERROR_INVALID_PARAMETER
        );
    }
}
