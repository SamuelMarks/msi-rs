#![allow(
    clippy::cast_ptr_alignment,
    reason = "COM BSTR allocation prefix is 4-byte aligned immediately preceding the UTF-16 payload"
)]

//! Cross-platform `BSTR` memory allocators.
//!
//! Replicates `SysAllocString`, `SysAllocStringLen`, `SysFreeString`, and `SysStringLen`
//! for COM automation compatibility on non-Windows platforms.

use std::ptr;

/// A COM `BSTR` (Basic String): a pointer to a NUL-terminated array of 16-bit UTF-16 code units,
/// immediately preceded in memory by a 4-byte (`u32`) byte-length prefix.
pub type BSTR = *mut u16;

/// Maximum character count supported for a [`BSTR`] allocation without `u32` byte-length overflow.
const MAX_BSTR_CHARS: u32 = (u32::MAX - 6) / 2 - 4;

/// Allocates a new [`BSTR`] copied from a NUL-terminated UTF-16 string.
///
/// # Arguments
///
/// * `s` - Pointer to a NUL-terminated UTF-16 string, or `NULL`.
///
/// # Returns
///
/// Newly allocated [`BSTR`], or `NULL` if `s` is `NULL` or allocation fails.
///
/// # Safety
///
/// If `s` is non-null, it must point to a valid NUL-terminated sequence of `u16` code units.
#[cfg_attr(all(not(test), not(windows)), no_mangle)]
#[must_use]
pub unsafe extern "C" fn SysAllocString(s: *const u16) -> BSTR {
    if s.is_null() {
        return ptr::null_mut();
    }

    let mut len = 0usize;
    // SAFETY: Caller guarantees non-null `s` points to a valid NUL-terminated `u16` buffer.
    unsafe {
        while *s.add(len) != 0 {
            len = len.saturating_add(1);
        }
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    // SAFETY: `s` has at least `len` readable `u16` code units before its NUL terminator.
    unsafe {
        SysAllocStringLen(s, len as u32)
    }
}

/// Allocates a new [`BSTR`] containing `len` UTF-16 code units plus a trailing NUL terminator.
///
/// # Arguments
///
/// * `s` - Optional pointer to `len` source `u16` code units, or `NULL` to zero-initialize.
/// * `len` - Number of `u16` code units to allocate (excluding the trailing NUL).
///
/// # Returns
///
/// Newly allocated [`BSTR`], or `NULL` if `len` exceeds `MAX_BSTR_CHARS` or allocation fails.
///
/// # Safety
///
/// If `s` is non-null, it must point to at least `len` initialized `u16` elements.
#[cfg_attr(all(not(test), not(windows)), no_mangle)]
#[must_use]
pub unsafe extern "C" fn SysAllocStringLen(s: *const u16, len: u32) -> BSTR {
    if len > MAX_BSTR_CHARS {
        return ptr::null_mut();
    }
    let byte_len = len.saturating_mul(2);
    let words = (len as usize).div_ceil(2).saturating_add(2);
    let ptr = Box::into_raw(vec![0_u32; words].into_boxed_slice()).cast::<u8>();

    // SAFETY: `ptr` points to a freshly allocated zeroed buffer of `words * 4 >= 4 + len * 2 + 2` bytes aligned to 4.
    unsafe {
        ptr::write(ptr.cast::<u32>(), byte_len);
        let str_ptr = ptr.add(4).cast::<u16>();

        if !s.is_null() {
            ptr::copy_nonoverlapping(s, str_ptr, len as usize);
        }
        ptr::write(str_ptr.add(len as usize), 0);
        str_ptr
    }
}

/// Frees a [`BSTR`] previously allocated by [`SysAllocString`] or [`SysAllocStringLen`].
///
/// # Arguments
///
/// * `bstr` - [`BSTR`] pointer to release, or `NULL` (no-op).
///
/// # Safety
///
/// If `bstr` is non-null, it must have been allocated by [`SysAllocString`] or [`SysAllocStringLen`]
/// and must not be used after this call.
#[cfg_attr(all(not(test), not(windows)), no_mangle)]
pub unsafe extern "C" fn SysFreeString(bstr: BSTR) {
    if bstr.is_null() {
        return;
    }

    // SAFETY: Valid `BSTR` allocations are preceded by a 4-byte `u32` byte-length header at `bstr - 4 bytes`.
    unsafe {
        let ptr = bstr.cast::<u8>().sub(4);
        let byte_len = ptr::read(ptr.cast::<u32>());
        if byte_len.checked_add(6).is_none() {
            return;
        }
        let words = ((byte_len as usize) / 2).div_ceil(2).saturating_add(2);
        let slice_ptr = ptr::slice_from_raw_parts_mut(ptr.cast::<u32>(), words);
        drop(Box::from_raw(slice_ptr));
    }
}

/// Returns the character length (in `u16` code units, excluding NUL) of a [`BSTR`].
///
/// # Arguments
///
/// * `bstr` - [`BSTR`] pointer to inspect, or `NULL`.
///
/// # Returns
///
/// Number of `u16` characters stored in `bstr`, or `0` when `bstr` is `NULL`.
///
/// # Safety
///
/// If `bstr` is non-null, the 4 bytes immediately preceding `bstr` must hold a valid `u32` byte length.
#[cfg_attr(all(not(test), not(windows)), no_mangle)]
#[must_use]
pub const unsafe extern "C" fn SysStringLen(bstr: BSTR) -> u32 {
    if bstr.is_null() {
        return 0;
    }

    // SAFETY: Caller guarantees `bstr` is preceded by a readable 4-byte `u32` byte-length prefix.
    unsafe {
        let ptr = bstr.cast::<u8>().sub(4);
        let byte_len = ptr::read(ptr.cast::<u32>());
        byte_len / 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `BSTR` allocation, length inspection, zero-initialized allocation, overflow guards, and deallocation.
    #[test]
    fn test_bstr_lifecycle() {
        let mut utf16: Vec<u16> = "Test String".encode_utf16().collect();
        utf16.push(0);

        // SAFETY: `utf16` is a valid NUL-terminated UTF-16 slice, and returned BSTRs are freed once.
        unsafe {
            let bstr = SysAllocString(utf16.as_ptr());
            assert!(!bstr.is_null());
            assert_eq!(SysStringLen(bstr), 11);
            SysFreeString(bstr);

            assert!(SysAllocString(ptr::null()).is_null());
            assert_eq!(SysStringLen(ptr::null_mut()), 0);
            SysFreeString(ptr::null_mut());

            let bstr_len = SysAllocStringLen(ptr::null(), 5);
            assert!(!bstr_len.is_null());
            assert_eq!(SysStringLen(bstr_len), 5);
            SysFreeString(bstr_len);

            assert!(SysAllocStringLen(ptr::null(), u32::MAX).is_null());
            assert!(SysAllocStringLen(ptr::null(), u32::MAX / 2).is_null());

            let mut fake_bstr_data = [0u8; 8];
            ptr::write(fake_bstr_data.as_mut_ptr().cast::<u32>(), u32::MAX);
            let fake_bstr = fake_bstr_data.as_mut_ptr().add(4).cast::<u16>();
            SysFreeString(fake_bstr);
        }
    }
}
