//! Win32 installer session and execution unit tests (part 0.0).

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
    parse_command_line("  =ignored  PROP=\"a b=c\"  ", &mut context);
    assert_eq!(context.get_property("PROP"), Some("a b=c"));

    let tmp_file = std::env::temp_dir().join("msi-ffi-verif-short-hash.der");
    let priv_d = [0x21_u8; 32];
    let nonce_k = [0x34_u8; 32];
    let cert_der = msi::execution::signature::build_self_signed_x509_der(
        &[0x01, 0x02],
        "Contoso ShortHash",
        "Contoso ShortHash Root",
        "Contoso ShortHash Signer",
        msi::execution::signature::DigestAlgorithm::Sha256,
        &msi::execution::signature::SigningKey::EcdsaP256 {
            private_scalar: &priv_d,
            nonce_k: &nonce_k,
        },
    )
    .unwrap_or_default();
    assert!(std::fs::write(&tmp_file, &cert_der).is_ok());
    let path_w: Vec<u16> = tmp_file
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let path_a = CString::new(tmp_file.to_string_lossy().as_bytes()).unwrap_or_default();

    // SAFETY: Valid NUL-terminated path strings and writable stack buffers passed to Win32 FFI.
    unsafe {
        assert_eq!(
            MsiGetFileHashW(path_w.as_ptr(), 0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFileHashA(path_a.as_ptr(), 0, ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );

        let mut short_hash = [0_u8; 4];
        let mut short_len: Dword = 4;
        assert_eq!(
            MsiGetFileSignatureInformationW(
                path_w.as_ptr(),
                0,
                ptr::null_mut(),
                short_hash.as_mut_ptr(),
                &raw mut short_len,
            ),
            ERROR_SUCCESS
        );
        assert_eq!(short_len, 16);
        assert_eq!(short_hash, [0_u8; 4]);
    }
    drop(std::fs::remove_file(&tmp_file));
}
