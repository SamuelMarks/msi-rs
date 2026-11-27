//! Win32 registry enumeration and query unit tests (part 1.0).

#![allow(
    unused_imports,
    clippy::wildcard_imports,
    clippy::similar_names,
    clippy::as_underscore,
    clippy::as_pointer_underscore,
    clippy::ptr_as_ptr,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files; Split submodule or test module imports sibling/parent FFI definitions via wildcard; Paired domain identifiers (such as ANSI/Wide, source/target, or x/y coordinates) intentionally mirror each other; Intentional clippy::as_underscore allowance for domain/ABI compatibility; Intentional clippy::as_pointer_underscore allowance for domain/ABI compatibility; Intentional clippy::ptr_as_ptr allowance for domain/ABI compatibility"
)]
use crate::handles::{alloc_handle, close_handle, MsiObject, RawMsiHandle};
use crate::types::MsiDatabaseHandle;
use crate::win32::{
    Dword, Lpcstr, Lpcwstr, Lpstr, Lpwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_HANDLE,
    ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_SUCCESS,
};
use msi::platform::registry_store::{RegistryRoot, RegistryValue};
use msi::platform::squid::{decode_squid, encode_squid};
use std::ffi::CString;
use std::ptr;

use super::ansi_wide_thunks::*;
use super::*;

/// Verifies session handle feature/component state queries and duplicate SQUID deduplication.
///
/// # Returns
///
/// Tuple containing the allocated database `RawMsiHandle`, duplicate product GUID string, and the four seeded HKLM/HKCR registry key paths for cleanup.
///
/// # Safety
///
/// Allocates an MSI database handle, seeds global registry state, and invokes `MsiGetComponentStateW` with valid NUL-terminated UTF-16 buffers.
unsafe fn run_session_and_dup_setup() -> (RawMsiHandle, String, String, String, String, String) {
    let valid_w: Vec<u16> = "Feat1".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"Feat1\0";
    let invalid_utf16 = [0xD800_u16, 0x0000];
    let invalid_utf8 = [0xFF_u8, 0x00];
    let mut inst = 0;
    let mut act = 0;
    // SAFETY: Valid stack buffers and allocated database handle.
    unsafe {
        let h_db = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: msi::wix::linker::LinkedDatabase::default(),
                state: 0,
            },
        ));
        assert_eq!(
            MsiGetComponentStateW(h_db, valid_w.as_ptr(), &raw mut inst, &raw mut act),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetComponentStateW(
                h_db,
                valid_w.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );
        assert_eq!(inst, 2);
        assert_eq!(act, 3);

        // Cover duplicate product SQUID, non-Sz feature/qualifier values, and null output buffers
        let dup_prod_guid = "{99999999-9999-9999-9999-999999999999}";
        let dup_prod_squid = encode_squid(dup_prod_guid).unwrap_or_default();
        let hklm_dup = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{dup_prod_squid}"
        );
        let hkcr_dup = format!(r"Installer\Products\{dup_prod_squid}");
        let hkcr_feat = format!(r"Installer\Features\{dup_prod_squid}");
        let hkcr_comp = format!(r"Installer\Components\{dup_prod_squid}");
        crate::win32::registry_backend::with_registry(|reg| {
            reg.set_value(
                RegistryRoot::LocalMachine,
                &hklm_dup,
                Some("ProductName"),
                RegistryValue::Sz("Dup".to_string()),
            );
            reg.set_value(
                RegistryRoot::ClassesRoot,
                &hkcr_dup,
                Some("ProductName"),
                RegistryValue::Sz("Dup".to_string()),
            );
            reg.set_value(
                RegistryRoot::ClassesRoot,
                &hkcr_feat,
                Some("Feat1"),
                RegistryValue::Sz("Root".to_string()),
            );
            reg.set_value(
                RegistryRoot::ClassesRoot,
                &hkcr_feat,
                Some("NonSzFeat"),
                RegistryValue::Dword(1),
            );
            reg.set_value(
                RegistryRoot::ClassesRoot,
                &hkcr_comp,
                Some("NonSzQual"),
                RegistryValue::Dword(1),
            );
        });
        (
            h_db,
            dup_prod_guid.to_string(),
            hklm_dup,
            hkcr_dup,
            hkcr_feat,
            hkcr_comp,
        )
    }
}

/// Verifies duplicate SQUID enumeration, non-Sz filtering, and session cost/valid-state queries.
#[test]
fn test_registry_session_and_dedup_queries() {
    let valid_w: Vec<u16> = "Feat1".encode_utf16().chain(std::iter::once(0)).collect();
    let valid_a = b"Feat1\0";
    let invalid_utf16 = [0xD800_u16, 0x0000];
    let invalid_utf8 = [0xFF_u8, 0x00];
    let mut inst = 0;
    let mut act = 0;
    // SAFETY: Valid stack buffers and allocated handles closed before return.
    unsafe {
        let (h_db, dup_prod_guid_s, hklm_dup, hkcr_dup, hkcr_feat, hkcr_comp) =
            run_session_and_dup_setup();
        let dup_prod_guid = dup_prod_guid_s.as_str();
        let mut enum_prod_buf = [0i8; 39];
        MsiEnumProductsA(0, enum_prod_buf.as_mut_ptr());
        let dup_w: Vec<u16> = dup_prod_guid
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let dup_a = std::ffi::CString::new(dup_prod_guid).unwrap_or_default();
        let mut fbuf_w = [0u16; 256];
        let mut fbuf_a = [0i8; 256];
        assert_eq!(
            MsiEnumFeaturesW(dup_w.as_ptr(), 0, fbuf_w.as_mut_ptr(), std::ptr::null_mut()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiEnumFeaturesA(dup_a.as_ptr(), 0, fbuf_a.as_mut_ptr(), std::ptr::null_mut()),
            ERROR_SUCCESS
        );
        let mut qbuf_a = [0i8; 64];
        let mut abuf_a = [0i8; 64];
        let mut qcch: Dword = 64;
        let mut acch: Dword = 64;
        assert_eq!(
            MsiEnumComponentQualifiersA(
                dup_a.as_ptr(),
                0,
                qbuf_a.as_mut_ptr(),
                &raw mut qcch,
                abuf_a.as_mut_ptr(),
                &raw mut acch
            ),
            ERROR_NO_MORE_ITEMS
        );
        assert_eq!(
            MsiQueryFeatureStateExW(
                dup_w.as_ptr(),
                std::ptr::null(),
                4,
                valid_w.as_ptr(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiQueryFeatureStateExA(
                dup_a.as_ptr(),
                std::ptr::null(),
                4,
                valid_a.as_ptr().cast(),
                std::ptr::null_mut()
            ),
            ERROR_SUCCESS
        );
        crate::win32::registry_backend::with_registry(|reg| {
            reg.delete_subtree(RegistryRoot::LocalMachine, &hklm_dup);
            reg.delete_subtree(RegistryRoot::ClassesRoot, &hkcr_dup);
            reg.delete_subtree(RegistryRoot::ClassesRoot, &hkcr_feat);
            reg.delete_subtree(RegistryRoot::ClassesRoot, &hkcr_comp);
        });
        assert_eq!(
            MsiGetComponentStateA(h_db, valid_a.as_ptr().cast(), &raw mut inst, &raw mut act),
            ERROR_SUCCESS
        );
        run_session_cost_and_states(
            h_db,
            &valid_w,
            valid_a,
            &invalid_utf16,
            &invalid_utf8,
            &mut inst,
            &mut act,
        );
        std::hint::black_box((&hklm_dup, &hkcr_dup, &hkcr_feat, &hkcr_comp));
    }
}

/// Exercises `MsiGetComponentState*`, `MsiGetFeatureValidStates*`, and `MsiGetFeatureCost*`.
///
/// # Arguments
///
/// * `h_db` - Open database `RawMsiHandle` exercised and closed by this helper.
/// * `valid_w` - Valid NUL-terminated UTF-16 feature/component identifier.
/// * `valid_a` - Valid NUL-terminated 6-byte ANSI feature/component identifier (`b"Feat1\0"`).
/// * `invalid_utf16` - Unpaired UTF-16 surrogate sequence terminated by NUL.
/// * `invalid_utf8` - Invalid UTF-8 byte sequence terminated by NUL.
/// * `inst` - Mutable output slot receiving the installed `INSTALLSTATE_*` code.
/// * `act` - Mutable output slot receiving the action `INSTALLSTATE_*` code.
///
/// # Safety
///
/// `h_db` must be an open handle owned by the caller, `valid_w` and `invalid_utf16` must be NUL-terminated `u16` buffers, and `valid_a` and `invalid_utf8` must end with a `0` byte.
unsafe fn run_session_cost_and_states(
    h_db: RawMsiHandle,
    valid_w: &[u16],
    valid_a: &[u8; 6],
    invalid_utf16: &[u16; 2],
    invalid_utf8: &[u8; 2],
    inst: &mut i32,
    act: &mut i32,
) {
    std::hint::black_box((invalid_utf16, invalid_utf8));
    // SAFETY: Caller passes valid stack pointers and open `h_db` handle.
    unsafe {
        assert_eq!(
            MsiGetFeatureStateW(h_db, valid_w.as_ptr(), inst, act),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetFeatureStateA(h_db, valid_a.as_ptr().cast(), inst, act),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetComponentStateW(h_db, invalid_utf16.as_ptr(), inst, act),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetComponentStateA(h_db, invalid_utf8.as_ptr().cast(), inst, act),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFeatureStateW(h_db, invalid_utf16.as_ptr(), inst, act),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetFeatureStateA(h_db, invalid_utf8.as_ptr().cast(), inst, act),
            ERROR_INVALID_PARAMETER
        );
        let h_rec = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
            crate::types::MsiRecordHandle {
                inner: msi::database::tables::record::Record::new(),
            },
        ));
        assert_eq!(
            MsiGetFeatureStateW(h_rec, valid_w.as_ptr(), inst, act),
            ERROR_NO_MORE_ITEMS
        );
        let mut valid_states: Dword = 0;
        let mut cost: i32 = -1;
        assert_eq!(
            MsiGetFeatureValidStatesW(h_db, valid_w.as_ptr(), &raw mut valid_states),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetFeatureValidStatesA(h_db, valid_a.as_ptr().cast(), &raw mut valid_states),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetFeatureCostW(h_db, valid_w.as_ptr(), 0, 3, &raw mut cost),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiGetFeatureCostA(h_db, valid_a.as_ptr().cast(), 0, 3, &raw mut cost),
            ERROR_SUCCESS
        );
        crate::handles::close_handle(h_db);
        crate::handles::close_handle(h_rec);
    }
}

/// Builds a minimal 1024-byte PE32+ image containing a `VS_FIXEDFILEINFO` resource (`3.1.4.2`, language `1033`).
///
/// # Returns
///
/// Raw PE32+ image bytes suitable for `MsiGetFileVersionW` / `MsiGetFileVersionA` testing.
fn build_synthetic_pe64_with_version() -> Vec<u8> {
    let mut pe64 = vec![0u8; 1024];
    msi::slice_set(&mut pe64, 0, b'M');
    msi::slice_set(&mut pe64, 1, b'Z');
    msi::slice_copy(&mut pe64, 0x3C..0x40, &64u32.to_le_bytes());
    msi::slice_copy(&mut pe64, 64..68, b"PE\0\0");
    msi::slice_copy(&mut pe64, 70..72, &1u16.to_le_bytes());
    msi::slice_copy(&mut pe64, 84..86, &240u16.to_le_bytes());
    let opt64: usize = 88;
    msi::slice_copy(
        &mut pe64,
        opt64..opt64.saturating_add(2),
        &0x20Bu16.to_le_bytes(),
    );
    let rsrc_dir_entry64 = opt64.saturating_add(128);
    msi::slice_copy(
        &mut pe64,
        rsrc_dir_entry64..rsrc_dir_entry64.saturating_add(4),
        &0x1000u32.to_le_bytes(),
    );
    msi::slice_copy(
        &mut pe64,
        rsrc_dir_entry64.saturating_add(4)..rsrc_dir_entry64.saturating_add(8),
        &512u32.to_le_bytes(),
    );
    let sec_hdr64 = opt64.saturating_add(240);
    msi::slice_copy(
        &mut pe64,
        sec_hdr64.saturating_add(8)..sec_hdr64.saturating_add(12),
        &512u32.to_le_bytes(),
    );
    msi::slice_copy(
        &mut pe64,
        sec_hdr64.saturating_add(12)..sec_hdr64.saturating_add(16),
        &0x1000u32.to_le_bytes(),
    );
    msi::slice_copy(
        &mut pe64,
        sec_hdr64.saturating_add(20)..sec_hdr64.saturating_add(24),
        &512u32.to_le_bytes(),
    );
    let root: usize = 512;
    msi::slice_copy(
        &mut pe64,
        root.saturating_add(14)..root.saturating_add(16),
        &1u16.to_le_bytes(),
    );
    msi::slice_copy(
        &mut pe64,
        root.saturating_add(16)..root.saturating_add(20),
        &16u32.to_le_bytes(),
    );
    msi::slice_copy(
        &mut pe64,
        root.saturating_add(20)..root.saturating_add(24),
        &0x8000_0020u32.to_le_bytes(),
    );
    msi::slice_copy(&mut pe64, 558..560, &1u16.to_le_bytes());
    msi::slice_copy(&mut pe64, 560..564, &1u32.to_le_bytes());
    msi::slice_copy(&mut pe64, 564..568, &0x8000_0030u32.to_le_bytes());
    msi::slice_copy(&mut pe64, 574..576, &1u16.to_le_bytes());
    msi::slice_copy(&mut pe64, 576..580, &0x1000u32.to_le_bytes());
    msi::slice_copy(&mut pe64, 576..580, &0xFEEF_04BDu32.to_le_bytes());
    let ms64 = (3u32 << 16) | 1;
    let ls64 = (4u32 << 16) | 2;
    msi::slice_copy(&mut pe64, 584..588, &ms64.to_le_bytes());
    msi::slice_copy(&mut pe64, 588..592, &ls64.to_le_bytes());
    pe64
}

/// Verifies `MsiGetFileVersionW/A` against a synthetic PE32+ executable with `VS_FIXEDFILEINFO`.
#[test]
fn test_registry_pe64_file_version() {
    let mut pbuf_w = [0u16; 64];
    let mut pbuf_a = [0i8; 64];
    let mut sbuf_w = [0u16; 64];
    let mut sbuf_a = [0i8; 64];
    let mut cch_w: Dword;
    let mut cch_a: Dword;
    let mut app_len_w: Dword;
    let mut app_len_a: Dword;
    let pe64 = build_synthetic_pe64_with_version();
    // SAFETY: Valid stack buffers and temporary PE64 file.
    unsafe {
        let pe_tmp = std::env::temp_dir().join("test_ffi_file_version_pe64.exe");
        assert!(std::fs::write(&pe_tmp, &pe64).is_ok());
        let pe_str = pe_tmp.to_string_lossy().to_string();
        let pe_w: Vec<u16> = pe_str.encode_utf16().chain(std::iter::once(0)).collect();
        let pe_a = std::ffi::CString::new(pe_str).unwrap_or_default();

        cch_w = 64;
        app_len_w = 64;
        assert_eq!(
            MsiGetFileVersionW(
                pe_w.as_ptr(),
                pbuf_w.as_mut_ptr(),
                &raw mut cch_w,
                sbuf_w.as_mut_ptr(),
                &raw mut app_len_w
            ),
            ERROR_SUCCESS
        );
        assert_eq!(cch_w, 7); // "3.1.4.2"
        assert_eq!(app_len_w, 4); // "1033"

        cch_a = 64;
        app_len_a = 64;
        assert_eq!(
            MsiGetFileVersionA(
                pe_a.as_ptr(),
                pbuf_a.as_mut_ptr(),
                &raw mut cch_a,
                sbuf_a.as_mut_ptr(),
                &raw mut app_len_a
            ),
            ERROR_SUCCESS
        );
        assert_eq!(cch_a, 7);
        assert_eq!(app_len_a, 4);
        drop(std::fs::remove_file(&pe_tmp));
    }
}
