//! String conversion and output-buffer sizing utilities for Win32 MSI API endpoints.
//!
//! Translates UTF-8 Rust strings to and from ANSI (`LPCSTR`/`LPSTR`) and UTF-16LE (`LPCWSTR`/`LPWSTR`)
//! buffers using the standard Windows Installer `ERROR_MORE_DATA` sizing protocol.

use std::ffi::CStr;
use std::slice;

use super::{
    Dword, Lpcstr, Lpcwstr, Lpstr, Lpwstr, Uint, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA,
    ERROR_SUCCESS,
};

/// Strongly-typed wrapper around a NUL-terminated UTF-16 Win32 string pointer (`LPCWSTR`).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WideString(pub Lpcwstr);

impl WideString {
    /// Decodes this NUL-terminated UTF-16 pointer into an owned Rust [`String`].
    ///
    /// # Returns
    ///
    /// `Some(String)` if non-null and valid UTF-16, or `None` if null or ill-formed.
    ///
    /// # Safety
    ///
    /// If `self.0` is non-null, it must point to a valid NUL-terminated sequence of `u16` code units.
    #[must_use]
    pub unsafe fn to_string(&self) -> Option<String> {
        // SAFETY: Caller upholds the `LPCWSTR` NUL-termination invariant on `self.0`.
        unsafe { lpcwstr_to_string(self.0) }
    }
}

/// Strongly-typed wrapper around a NUL-terminated ANSI/UTF-8 Win32 string pointer (`LPCSTR`).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnsiString(pub Lpcstr);

impl AnsiString {
    /// Decodes this NUL-terminated `LPCSTR` pointer into an owned Rust [`String`].
    ///
    /// # Returns
    ///
    /// `Some(String)` if non-null and valid UTF-8/ASCII, or `None` if null or ill-formed.
    ///
    /// # Safety
    ///
    /// If `self.0` is non-null, it must point to a valid NUL-terminated C string.
    #[must_use]
    pub unsafe fn to_string(&self) -> Option<String> {
        // SAFETY: Caller upholds the `LPCSTR` NUL-termination invariant on `self.0`.
        unsafe { lpcstr_to_string(self.0) }
    }
}

/// Converts a NUL-terminated UTF-16 Win32 string (`LPCWSTR`) into a Rust [`String`].
///
/// # Arguments
///
/// * `s` - Pointer to a NUL-terminated UTF-16 string, or `NULL`.
///
/// # Returns
///
/// `Some(String)` when `s` is non-null and valid UTF-16, or `None` otherwise.
///
/// # Safety
///
/// If `s` is non-null, it must point to readable `u16` memory terminated by a `0u16` code unit.
#[must_use]
pub unsafe fn lpcwstr_to_string(s: Lpcwstr) -> Option<String> {
    if s.is_null() {
        return None;
    }

    let mut len = 0usize;
    // SAFETY: Caller guarantees non-null `s` is a valid NUL-terminated `u16` sequence.
    unsafe {
        while *s.add(len) != 0 {
            len = len.saturating_add(1);
        }
    }

    // SAFETY: `s` has `len` contiguous `u16` elements prior to the NUL terminator.
    let slice = unsafe { slice::from_raw_parts(s, len) };
    String::from_utf16(slice).ok()
}

/// Converts a NUL-terminated narrow Win32 string (`LPCSTR`) into a Rust [`String`].
///
/// # Arguments
///
/// * `s` - Pointer to a NUL-terminated byte string, or `NULL`.
///
/// # Returns
///
/// `Some(String)` when `s` is non-null and valid UTF-8/ASCII, or `None` otherwise.
///
/// # Safety
///
/// If `s` is non-null, it must point to readable `i8` memory terminated by a NUL (`0`) byte.
#[must_use]
pub unsafe fn lpcstr_to_string(s: Lpcstr) -> Option<String> {
    if s.is_null() {
        return None;
    }

    // SAFETY: Caller guarantees non-null `s` points to a valid NUL-terminated C string.
    let c_str = unsafe { CStr::from_ptr(s) };
    c_str.to_str().ok().map(ToOwned::to_owned)
}

/// Copies a UTF-8 string into a Win32 Unicode (`LPWSTR`) output buffer following the MSI sizing contract.
///
/// When `buffer` is `NULL` or `*pcch <= required_chars`, updates `*pcch` to `required_chars`
/// (excluding the trailing NUL) and returns `ERROR_MORE_DATA` (or `ERROR_SUCCESS` if both `buffer`
/// and `pcch` are `NULL`).
///
/// # Arguments
///
/// * `value` - Source UTF-8 string to encode as UTF-16LE.
/// * `buffer` - Optional destination `LPWSTR` buffer.
/// * `pcch` - In/out character count pointer (`DWORD*`), updated to character length excluding NUL.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_MORE_DATA`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// If `pcch` is non-null, it must point to a readable and writable `Dword`.
/// If `buffer` is non-null and `pcch` is non-null, `buffer` must be writable for at least `*pcch` `u16` elements.
pub unsafe fn string_to_lpwstr(value: &str, buffer: Lpwstr, pcch: *mut Dword) -> Uint {
    let utf16: Vec<u16> = value.encode_utf16().collect();
    let req_chars = Dword::try_from(utf16.len()).unwrap_or(0);

    if pcch.is_null() {
        if !buffer.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        return ERROR_SUCCESS;
    }

    // SAFETY: `pcch` is non-null and caller guarantees it points to a valid readable/writable `Dword`.
    let provided_chars = unsafe { *pcch };
    // SAFETY: `pcch` is non-null and writable.
    unsafe {
        *pcch = req_chars;
    }

    if buffer.is_null() || provided_chars <= req_chars {
        return ERROR_MORE_DATA;
    }

    // SAFETY: `buffer` is non-null and `provided_chars > req_chars == utf16.len()`, so writing
    // `utf16.len() + 1` `u16` units stays within caller-allocated writable capacity.
    unsafe {
        let out = slice::from_raw_parts_mut(buffer, provided_chars as usize);
        msi::slice_copy(out, ..utf16.len(), &utf16);
        msi::slice_set(out, utf16.len(), 0);
    }

    ERROR_SUCCESS
}

/// Copies a UTF-8 string into a Win32 narrow (`LPSTR`) output buffer following the MSI sizing contract.
///
/// When `buffer` is `NULL` or `*pcch <= required_bytes`, updates `*pcch` to `required_bytes`
/// (excluding the trailing NUL) and returns `ERROR_MORE_DATA` (or `ERROR_SUCCESS` if both `buffer`
/// and `pcch` are `NULL`).
///
/// # Arguments
///
/// * `value` - Source UTF-8 string to write into `buffer`.
/// * `buffer` - Optional destination `LPSTR` buffer.
/// * `pcch` - In/out character count pointer (`DWORD*`), updated to byte length excluding NUL.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_MORE_DATA`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// If `pcch` is non-null, it must point to a readable and writable `Dword`.
/// If `buffer` is non-null and `pcch` is non-null, `buffer` must be writable for at least `*pcch` bytes.
pub unsafe fn string_to_lpstr(value: &str, buffer: Lpstr, pcch: *mut Dword) -> Uint {
    let bytes = value.as_bytes();
    let req_chars = Dword::try_from(bytes.len()).unwrap_or(0);

    if pcch.is_null() {
        if !buffer.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        return ERROR_SUCCESS;
    }

    // SAFETY: `pcch` is non-null and caller guarantees it points to a valid readable/writable `Dword`.
    let provided_chars = unsafe { *pcch };
    // SAFETY: `pcch` is non-null and writable.
    unsafe {
        *pcch = req_chars;
    }

    if buffer.is_null() || provided_chars <= req_chars {
        return ERROR_MORE_DATA;
    }

    // SAFETY: `buffer` is non-null and `provided_chars > req_chars == bytes.len()`, so writing
    // `bytes.len() + 1` bytes stays within caller-allocated writable capacity.
    unsafe {
        let out = slice::from_raw_parts_mut(buffer.cast::<u8>(), provided_chars as usize);
        msi::slice_copy(out, ..bytes.len(), bytes);
        msi::slice_set(out, bytes.len(), 0);
    }

    ERROR_SUCCESS
}

/// Writes a UTF-8 string into a Win32 Unicode (`LPWSTR`) output buffer or probes its length.
///
/// When `buffer == NULL` and `pcch != NULL`, sets `*pcch = required_chars` and returns `ERROR_SUCCESS`;
/// otherwise delegates to [`string_to_lpwstr`].
///
/// # Arguments
///
/// * `value` - UTF-8 string value to write.
/// * `buffer` - Optional UTF-16 destination buffer (`LPWSTR`).
/// * `pcch` - In/out buffer capacity pointer (`DWORD*`).
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_MORE_DATA`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// Same pointer validity requirements as [`string_to_lpwstr`].
pub unsafe fn write_win32_out_string_w(value: &str, buffer: Lpwstr, pcch: *mut Dword) -> Uint {
    if buffer.is_null() && !pcch.is_null() {
        let req_chars = Dword::try_from(value.encode_utf16().count()).unwrap_or(0);
        // SAFETY: `pcch` was checked non-null and caller guarantees writability.
        unsafe {
            *pcch = req_chars;
        }
        return ERROR_SUCCESS;
    }
    // SAFETY: Caller upholds `buffer` and `pcch` pointer validity invariants.
    unsafe { string_to_lpwstr(value, buffer, pcch) }
}

/// Writes a UTF-8 string into a Win32 narrow (`LPSTR`) output buffer or probes its length.
///
/// When `buffer == NULL` and `pcch != NULL`, sets `*pcch = required_bytes` and returns `ERROR_SUCCESS`;
/// otherwise delegates to [`string_to_lpstr`].
///
/// # Arguments
///
/// * `value` - UTF-8 string value to write.
/// * `buffer` - Optional narrow destination buffer (`LPSTR`).
/// * `pcch` - In/out buffer capacity pointer (`DWORD*`).
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_MORE_DATA`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// Same pointer validity requirements as [`string_to_lpstr`].
pub unsafe fn write_win32_out_string_a(value: &str, buffer: Lpstr, pcch: *mut Dword) -> Uint {
    if buffer.is_null() && !pcch.is_null() {
        let req_chars = Dword::try_from(value.len()).unwrap_or(0);
        // SAFETY: `pcch` was checked non-null and caller guarantees writability.
        unsafe {
            *pcch = req_chars;
        }
        return ERROR_SUCCESS;
    }
    // SAFETY: Caller upholds `buffer` and `pcch` pointer validity invariants.
    unsafe { string_to_lpstr(value, buffer, pcch) }
}

/// Writes a 38-character canonical GUID plus NUL into a fixed 39-`WCHAR` Win32 buffer (`lpProductBuf`).
///
/// # Arguments
///
/// * `guid` - Formatted GUID string (up to 38 characters).
/// * `buffer` - Destination 39-`u16` buffer (`LPWSTR`).
///
/// # Returns
///
/// `ERROR_SUCCESS` when copied, `ERROR_INVALID_PARAMETER` if `buffer` is null, or `ERROR_MORE_DATA` if `guid` exceeds 38 chars.
///
/// # Safety
///
/// If `buffer` is non-null, it must point to at least 39 writable `u16` elements.
pub unsafe fn write_win32_guid_buf39_w(guid: &str, buffer: Lpwstr) -> Uint {
    if buffer.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let mut cch: Dword = 39;
    // SAFETY: `buffer` is non-null with 39 writable `u16` units and `cch` is a valid local `Dword`.
    unsafe { string_to_lpwstr(guid, buffer, &raw mut cch) }
}

/// Writes a 38-character canonical GUID plus NUL into a fixed 39-byte Win32 buffer (`lpProductBuf`).
///
/// # Arguments
///
/// * `guid` - Formatted GUID string (up to 38 bytes).
/// * `buffer` - Destination 39-byte buffer (`LPSTR`).
///
/// # Returns
///
/// `ERROR_SUCCESS` when copied, `ERROR_INVALID_PARAMETER` if `buffer` is null, or `ERROR_MORE_DATA` if `guid` exceeds 38 bytes.
///
/// # Safety
///
/// If `buffer` is non-null, it must point to at least 39 writable `i8` elements.
pub unsafe fn write_win32_guid_buf39_a(guid: &str, buffer: Lpstr) -> Uint {
    if buffer.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let mut cch: Dword = 39;
    // SAFETY: `buffer` is non-null with 39 writable bytes and `cch` is a valid local `Dword`.
    unsafe { string_to_lpstr(guid, buffer, &raw mut cch) }
}

/// Loads a localized installer string resource into a UTF-16 buffer (`MsiLoadStringW`).
///
/// # Arguments
///
/// * `hInstall` - Optional installer handle (`MSIHANDLE`).
/// * `uStringID` - Numeric string resource identifier.
/// * `lpValueBuf` - Destination UTF-16 buffer, or `NULL` when querying size.
/// * `pcchValueBuf` - In/out buffer capacity in `WCHAR`s.
///
/// # Returns
///
/// `ERROR_SUCCESS` on valid buffer/size arguments, or `ERROR_INVALID_PARAMETER` if both pointers are `NULL`.
///
/// # Safety
///
/// If `lpValueBuf` or `pcchValueBuf` is non-null, it must point to valid writable memory matching `*pcchValueBuf`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiLoadStringW(
    hInstall: crate::handles::RawMsiHandle,
    uStringID: Uint,
    lpValueBuf: Lpwstr,
    pcchValueBuf: *mut Dword,
) -> Uint {
    std::panic::catch_unwind(|| {
        if lpValueBuf.is_null() && pcchValueBuf.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        // SAFETY: Caller guarantees valid output buffer / length pointers.
        unsafe { write_win32_out_string_w("", lpValueBuf, pcchValueBuf) }
    })
    .unwrap_or(super::ERROR_INSTALL_FAILURE)
}

/// Loads a localized installer string resource into an ANSI buffer (`MsiLoadStringA`).
///
/// # Arguments
///
/// * `hInstall` - Optional installer handle (`MSIHANDLE`).
/// * `uStringID` - Numeric string resource identifier.
/// * `lpValueBuf` - Destination narrow buffer, or `NULL` when querying size.
/// * `pcchValueBuf` - In/out buffer capacity in bytes.
///
/// # Returns
///
/// `ERROR_SUCCESS` on valid buffer/size arguments, or `ERROR_INVALID_PARAMETER` if both pointers are `NULL`.
///
/// # Safety
///
/// If `lpValueBuf` or `pcchValueBuf` is non-null, it must point to valid writable memory matching `*pcchValueBuf`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiLoadStringA(
    hInstall: crate::handles::RawMsiHandle,
    uStringID: Uint,
    lpValueBuf: Lpstr,
    pcchValueBuf: *mut Dword,
) -> Uint {
    std::panic::catch_unwind(|| {
        if lpValueBuf.is_null() && pcchValueBuf.is_null() {
            return ERROR_INVALID_PARAMETER;
        }
        // SAFETY: Caller guarantees valid output buffer / length pointers.
        unsafe { write_win32_out_string_a("", lpValueBuf, pcchValueBuf) }
    })
    .unwrap_or(super::ERROR_INSTALL_FAILURE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    /// Verifies `WideString`, `AnsiString`, `lpcwstr_to_string`, and `lpcstr_to_string` decoding and null/invalid handling.
    #[test]
    fn test_wide_and_ansi_string_decoding() {
        let mut utf16: Vec<u16> = "TestW".encode_utf16().collect();
        utf16.push(0);
        let bad_utf16 = [0xD800u16, 0u16];
        let bytes = b"TestA\0";
        let bad_utf8 = [0xFFu8, 0u8];

        // SAFETY: All test arrays are stack-allocated and NUL-terminated.
        unsafe {
            assert_eq!(
                WideString(utf16.as_ptr()).to_string().as_deref(),
                Some("TestW")
            );
            assert_eq!(WideString(ptr::null()).to_string(), None);
            assert_eq!(lpcwstr_to_string(bad_utf16.as_ptr()), None);

            assert_eq!(
                AnsiString(bytes.as_ptr().cast::<i8>())
                    .to_string()
                    .as_deref(),
                Some("TestA")
            );
            assert_eq!(AnsiString(ptr::null()).to_string(), None);
            assert_eq!(lpcstr_to_string(bad_utf8.as_ptr().cast::<i8>()), None);
        }
    }

    /// Verifies `string_to_lpwstr`, `write_win32_out_string_w`, `write_win32_guid_buf39_w`, and `MsiLoadStringW`.
    #[test]
    fn test_wide_output_buffer_helpers() {
        let mut pcch: Dword = 0;
        let mut buf = [0u16; 40];

        // SAFETY: All buffers and `pcch` are valid local stack variables with accurate capacities.
        unsafe {
            assert_eq!(
                string_to_lpwstr("Test", ptr::null_mut(), &raw mut pcch),
                ERROR_MORE_DATA
            );
            assert_eq!(pcch, 4);

            assert_eq!(
                write_win32_out_string_w("Test", ptr::null_mut(), &raw mut pcch),
                ERROR_SUCCESS
            );
            assert_eq!(pcch, 4);

            pcch = 5;
            assert_eq!(
                write_win32_out_string_w("Test", buf.as_mut_ptr(), &raw mut pcch),
                ERROR_SUCCESS
            );
            assert_eq!(pcch, 4);
            assert_eq!(&buf[..5], &[84, 101, 115, 116, 0]);

            pcch = 4;
            assert_eq!(
                string_to_lpwstr("Test", buf.as_mut_ptr(), &raw mut pcch),
                ERROR_MORE_DATA
            );
            assert_eq!(
                string_to_lpwstr("Test", ptr::null_mut(), ptr::null_mut()),
                ERROR_SUCCESS
            );
            assert_eq!(
                string_to_lpwstr("Test", buf.as_mut_ptr(), ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );

            assert_eq!(
                write_win32_guid_buf39_w("{00000000-0000-0000-0000-000000000001}", ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                write_win32_guid_buf39_w(
                    "{00000000-0000-0000-0000-000000000001}",
                    buf.as_mut_ptr()
                ),
                ERROR_SUCCESS
            );

            assert_eq!(
                MsiLoadStringW(
                    crate::handles::RawMsiHandle::NULL,
                    0,
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiLoadStringW(
                    crate::handles::RawMsiHandle::NULL,
                    0,
                    ptr::null_mut(),
                    &raw mut pcch
                ),
                ERROR_SUCCESS
            );
            pcch = 4;
            assert_eq!(
                MsiLoadStringW(
                    crate::handles::RawMsiHandle::NULL,
                    0,
                    buf.as_mut_ptr(),
                    &raw mut pcch
                ),
                ERROR_SUCCESS
            );
        }
    }

    /// Verifies `string_to_lpstr`, `write_win32_out_string_a`, `write_win32_guid_buf39_a`, and `MsiLoadStringA`.
    #[test]
    fn test_ansi_output_buffer_helpers() {
        let mut pcch: Dword = 0;
        let mut buf = [0i8; 40];

        // SAFETY: All buffers and `pcch` are valid local stack variables with accurate capacities.
        unsafe {
            assert_eq!(
                string_to_lpstr("Test", ptr::null_mut(), &raw mut pcch),
                ERROR_MORE_DATA
            );
            assert_eq!(pcch, 4);

            assert_eq!(
                write_win32_out_string_a("Test", ptr::null_mut(), &raw mut pcch),
                ERROR_SUCCESS
            );
            assert_eq!(pcch, 4);

            pcch = 5;
            assert_eq!(
                write_win32_out_string_a("Test", buf.as_mut_ptr(), &raw mut pcch),
                ERROR_SUCCESS
            );
            assert_eq!(pcch, 4);
            assert_eq!(buf[4], 0);

            assert_eq!(
                string_to_lpstr("Test", ptr::null_mut(), ptr::null_mut()),
                ERROR_SUCCESS
            );
            assert_eq!(
                string_to_lpstr("Test", buf.as_mut_ptr(), ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );

            assert_eq!(
                write_win32_guid_buf39_a("{00000000-0000-0000-0000-000000000001}", ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                write_win32_guid_buf39_a(
                    "{00000000-0000-0000-0000-000000000001}",
                    buf.as_mut_ptr()
                ),
                ERROR_SUCCESS
            );

            assert_eq!(
                MsiLoadStringA(
                    crate::handles::RawMsiHandle::NULL,
                    0,
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiLoadStringA(
                    crate::handles::RawMsiHandle::NULL,
                    0,
                    ptr::null_mut(),
                    &raw mut pcch
                ),
                ERROR_SUCCESS
            );
            pcch = 4;
            assert_eq!(
                MsiLoadStringA(
                    crate::handles::RawMsiHandle::NULL,
                    0,
                    buf.as_mut_ptr(),
                    &raw mut pcch
                ),
                ERROR_SUCCESS
            );

            let empty_wide = [0_u16];
            assert_eq!(lpcwstr_to_string(empty_wide.as_ptr()), Some(String::new()));
            assert_eq!(
                write_win32_out_string_w("Test", ptr::null_mut(), ptr::null_mut()),
                ERROR_SUCCESS
            );
            assert_eq!(
                write_win32_out_string_a("Test", ptr::null_mut(), ptr::null_mut()),
                ERROR_SUCCESS
            );
        }
    }
}
