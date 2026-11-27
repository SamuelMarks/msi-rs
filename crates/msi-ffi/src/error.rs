//! Error codes, thread-local diagnostics, and panic-safe `msi::Result<T>` boundary handlers for `msi-ffi`.
//!
//! All FFI closures return [`msi::Result<T>`] (`Result<T, msi::MsiError>`) and translate errors
//! into C status codes, Win32 `LSTATUS` codes, or COM `HRESULT` codes through [`msi::MsiError`].

use std::cell::RefCell;
use std::ffi::{c_char, CStr};
use std::ptr;

pub use msi::error::win32_codes::{
    CO_E_CLASSSTRING, E_FAIL, E_INVALIDARG, E_NOTIMPL, MSI_ERROR_BUFFER_TOO_SMALL,
    MSI_ERROR_CABINET, MSI_ERROR_DATABASE, MSI_ERROR_INVALID_ARGUMENT, MSI_ERROR_IO,
    MSI_ERROR_NULL_POINTER, MSI_ERROR_PANIC, MSI_ERROR_VALIDATION, MSI_ERROR_WIX, MSI_SUCCESS,
    STG_E_FILENOTFOUND, STG_E_READFAULT,
};

/// Thread-local diagnostic record holding the most recent FFI status code and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastErrorState {
    /// Numeric status code (`MSI_SUCCESS` or `MSI_ERROR_*`).
    pub code: i32,
    /// Human-readable diagnostic message describing the failure.
    pub message: String,
}

impl LastErrorState {
    /// Constructs a clean `MSI_SUCCESS` thread-local error state.
    ///
    /// # Returns
    ///
    /// [`LastErrorState`] initialized to `MSI_SUCCESS` with an empty message.
    #[must_use]
    pub const fn clear() -> Self {
        Self {
            code: MSI_SUCCESS,
            message: String::new(),
        }
    }
}

thread_local! {
    /// Thread-local storage holding the calling thread's most recent [`LastErrorState`].
    static LAST_ERROR: RefCell<LastErrorState> = const { RefCell::new(LastErrorState::clear()) };
}

/// Records an error status code and diagnostic message in thread-local storage.
///
/// # Arguments
///
/// * `code` - Numeric `MSI_ERROR_*` or Win32 error code.
/// * `msg` - Human-readable diagnostic description.
pub fn set_last_error(code: i32, msg: impl Into<String>) {
    LAST_ERROR.with(|cell| {
        *cell.borrow_mut() = LastErrorState {
            code,
            message: msg.into(),
        };
    });
}

/// Returns a snapshot of the calling thread's [`LastErrorState`].
///
/// # Returns
///
/// Cloned [`LastErrorState`] containing the latest status code and message.
#[must_use]
pub fn get_last_error() -> LastErrorState {
    LAST_ERROR.with(|cell| cell.borrow().clone())
}

/// Resets the calling thread's [`LastErrorState`] to `MSI_SUCCESS`.
pub fn clear_last_error() {
    LAST_ERROR.with(|cell| {
        *cell.borrow_mut() = LastErrorState::clear();
    });
}

/// Copies the calling thread's most recent error message as a NUL-terminated UTF-8 string.
///
/// When `buffer` is NULL or `capacity` is smaller than `message.len() + 1`, writes the
/// required byte capacity (including the trailing NUL byte) to `*out_written` (if non-null)
/// and returns [`MSI_ERROR_BUFFER_TOO_SMALL`].
///
/// # Arguments
///
/// * `buffer` - Caller-allocated destination byte buffer, or NULL to query required length.
/// * `capacity` - Capacity of `buffer` in bytes.
/// * `out_written` - Optional pointer receiving required length on size query or bytes written (excluding NUL) on success.
///
/// # Returns
///
/// [`MSI_SUCCESS`] when copied, or [`MSI_ERROR_BUFFER_TOO_SMALL`] when `buffer` is NULL or too small.
///
/// # Safety
///
/// If `buffer` is non-null, it must point to writable memory of at least `capacity` bytes.
/// If `out_written` is non-null, it must point to a valid writable `usize`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_get_last_error_message(
    buffer: *mut c_char,
    capacity: usize,
    out_written: *mut usize,
) -> i32 {
    let state = get_last_error();
    let msg_bytes = state.message.as_bytes();
    let required_len = msg_bytes.len().saturating_add(1);

    if buffer.is_null() || capacity < required_len {
        if !out_written.is_null() {
            // SAFETY: Caller guarantees `out_written` points to writable `usize` memory when non-null.
            unsafe {
                *out_written = required_len;
            }
        }
        return MSI_ERROR_BUFFER_TOO_SMALL;
    }

    // SAFETY: `buffer` is non-null and `capacity >= msg_bytes.len() + 1`, so copying `msg_bytes.len()`
    // bytes and writing the trailing NUL terminator stays within caller-owned writable bounds.
    unsafe {
        ptr::copy_nonoverlapping(msg_bytes.as_ptr(), buffer.cast::<u8>(), msg_bytes.len());
        *buffer.add(msg_bytes.len()) = 0;
        if !out_written.is_null() {
            *out_written = msg_bytes.len();
        }
    }

    MSI_SUCCESS
}

/// Returns the numeric status code of the calling thread's most recent error.
///
/// # Returns
///
/// Latest `MSI_ERROR_*` code, or [`MSI_SUCCESS`] if no error is active.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "C" fn msi_get_last_error_code() -> i32 {
    get_last_error().code
}

/// Clears the calling thread's error state back to [`MSI_SUCCESS`].
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub extern "C" fn msi_clear_last_error() {
    clear_last_error();
}

/// Translates [`msi::MsiError`] into a C-ABI `MSI_ERROR_*` status integer.
///
/// # Arguments
///
/// * `err` - Workspace error to classify.
///
/// # Returns
///
/// Negative `MSI_ERROR_*` status constant.
#[must_use]
pub const fn map_msi_error(err: &msi::MsiError) -> i32 {
    err.to_ffi_code()
}

/// Translates [`msi::MsiError`] into a COM `HRESULT` status code.
///
/// # Arguments
///
/// * `err` - Workspace error to classify.
///
/// # Returns
///
/// Standard COM `HRESULT` or MSI patch/transform error code.
#[must_use]
pub const fn map_msi_error_to_hresult(err: &msi::MsiError) -> i32 {
    err.to_hresult()
}

/// Translates [`msi::MsiError`] into a Win32 `LSTATUS` / `UINT` installer error code.
///
/// # Arguments
///
/// * `err` - Workspace error to classify.
///
/// # Returns
///
/// Standard Win32 `ERROR_*` integer.
#[must_use]
pub const fn map_msi_error_to_lstatus(err: &msi::MsiError) -> u32 {
    err.to_win32_lstatus()
}

/// Clears thread-local error state after a successful FFI call and returns `code`.
///
/// # Arguments
///
/// * `code` - Success return value to pass back to the C caller.
///
/// # Returns
///
/// Unmodified `code`.
fn handle_success(code: i32) -> i32 {
    clear_last_error();
    code
}

/// Stores [`msi::MsiError`] in thread-local storage and returns its C-ABI error code.
///
/// # Arguments
///
/// * `err` - Workspace error returned by the FFI operation.
///
/// # Returns
///
/// Mapped `MSI_ERROR_*` status code.
fn handle_error(err: &msi::MsiError) -> i32 {
    let code = err.to_ffi_code();
    set_last_error(code, err.to_string());
    code
}

/// Records an intercepted panic payload in thread-local storage and returns [`MSI_ERROR_PANIC`].
///
/// # Arguments
///
/// * `panic_payload` - Erased panic object captured by [`std::panic::catch_unwind`].
///
/// # Returns
///
/// [`MSI_ERROR_PANIC`].
fn handle_panic(panic_payload: &(dyn std::any::Any + Send + 'static)) -> i32 {
    let msg = panic_payload.downcast_ref::<&str>().map_or_else(
        || {
            panic_payload.downcast_ref::<String>().map_or_else(
                || "Panic occurred inside native msi-ffi library boundary".to_string(),
                Clone::clone,
            )
        },
        ToString::to_string,
    );
    let err = msi::MsiError::PanicBoundary { message: msg };
    handle_error(&err)
}

/// Type-erased trampoline reading and invoking a stack-held [`FnOnce`] closure exactly once.
///
/// # Arguments
///
/// * `data` - Erased pointer to a `ManuallyDrop<F>` slot.
///
/// # Returns
///
/// Closure [`msi::Result<i32>`] outcome.
///
/// # Errors
///
/// Propagates any [`msi::MsiError`] returned by `F`.
///
/// # Safety
///
/// `data` must point to a valid, initialized `ManuallyDrop<F>` and must be read at most once.
unsafe fn trampoline<F: FnOnce() -> msi::Result<i32>>(data: *mut ()) -> msi::Result<i32> {
    // SAFETY: Caller guarantees `data` points to an unconsumed `ManuallyDrop<F>`.
    let actual_f = unsafe { ptr::read(data.cast::<F>()) };
    actual_f()
}

/// Non-generic boundary executor isolating panics and recording [`msi::MsiError`] diagnostics.
///
/// # Arguments
///
/// * `caller` - Trampoline function pointer invoking the erased closure.
/// * `data` - Opaque pointer forwarded to `caller`.
///
/// # Returns
///
/// C-ABI status integer (`MSI_SUCCESS` or `MSI_ERROR_*`).
fn ffi_boundary_impl(caller: fn(*mut ()) -> msi::Result<i32>, data: *mut ()) -> i32 {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| caller(data))) {
        Ok(Ok(code)) => handle_success(code),
        Ok(Err(ref err)) => handle_error(err),
        Err(panic_payload) => handle_panic(panic_payload.as_ref()),
    }
}

/// Executes a fallible FFI closure inside [`std::panic::catch_unwind`], translating
/// [`msi::MsiError`] and panics into deterministic C status codes and thread-local messages.
///
/// # Arguments
///
/// * `f` - Fallible FFI operation returning [`msi::Result<i32>`].
///
/// # Returns
///
/// `MSI_SUCCESS` (or positive count) on `Ok`, mapped `MSI_ERROR_*` on `Err`, or `MSI_ERROR_PANIC` on panic.
pub fn ffi_boundary<F>(f: F) -> i32
where
    F: FnOnce() -> msi::Result<i32> + std::panic::UnwindSafe,
{
    let mut slot = std::mem::ManuallyDrop::new(f);
    ffi_boundary_impl(
        |data| {
            // SAFETY: `data` points to `slot` on this stack frame and is consumed once here.
            unsafe { trampoline::<F>(data) }
        },
        (&raw mut slot).cast::<()>(),
    )
}

/// Borrows a required NUL-terminated UTF-8 C string as `&str`.
///
/// # Arguments
///
/// * `ptr` - Raw C string pointer passed by caller.
/// * `name` - Static parameter name recorded in [`msi::MsiError`] diagnostics.
///
/// # Returns
///
/// Validated UTF-8 string slice tied to caller lifetime `'a`.
///
/// # Errors
///
/// Returns [`msi::MsiError::FfiNullPointer`] if `ptr` is NULL, or [`msi::MsiError::FfiUtf8`]
/// if the bytes before the NUL terminator are not valid UTF-8.
///
/// # Safety
///
/// When non-null, `ptr` must point to readable memory terminated by a `0` byte.
pub unsafe fn c_str_to_str<'a>(ptr: *const c_char, name: &'static str) -> msi::Result<&'a str> {
    if ptr.is_null() {
        return Err(msi::MsiError::FfiNullPointer { parameter: name });
    }
    // SAFETY: `ptr` was verified non-null; caller guarantees valid NUL-terminated memory.
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map_err(|source| msi::MsiError::FfiUtf8 {
            parameter: name,
            source,
        })
}

/// Borrows an optional NUL-terminated UTF-8 C string as `Option<&str>`, mapping NULL to `Ok(None)`.
///
/// # Arguments
///
/// * `ptr` - Optional raw C string pointer (may be NULL).
/// * `name` - Static parameter name recorded in [`msi::MsiError::FfiUtf8`] diagnostics.
///
/// # Returns
///
/// `Ok(None)` if `ptr` is NULL, or `Ok(Some(&str))` when valid UTF-8.
///
/// # Errors
///
/// Returns [`msi::MsiError::FfiUtf8`] if `ptr` is non-null and contains invalid UTF-8 bytes.
///
/// # Safety
///
/// When non-null, `ptr` must point to readable memory terminated by a `0` byte.
pub unsafe fn c_str_to_opt_str<'a>(
    ptr: *const c_char,
    name: &'static str,
) -> msi::Result<Option<&'a str>> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: `ptr` is non-null and caller guarantees NUL-termination.
    unsafe { c_str_to_str(ptr, name) }.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    /// Verifies thread-local error storage, buffer size probing, NUL-terminated copy, and clearing.
    #[test]
    fn test_error_lifecycle_and_message_copy() -> msi::Result<()> {
        clear_last_error();
        msi::check_eq!(msi_get_last_error_code(), MSI_SUCCESS);

        set_last_error(MSI_ERROR_VALIDATION, "validation test failure");
        msi::check_eq!(msi_get_last_error_code(), MSI_ERROR_VALIDATION);

        let mut required: usize = 0;
        // SAFETY: Passing NULL buffer with valid writable `required` pointer queries required length.
        let query_code =
            unsafe { msi_get_last_error_message(ptr::null_mut(), 0, &raw mut required) };
        msi::check_eq!(query_code, MSI_ERROR_BUFFER_TOO_SMALL);
        msi::check_eq!(required, "validation test failure".len() + 1);

        let mut tiny: [c_char; 4] = [0; 4];
        // SAFETY: `tiny` has 4 writable bytes; passing NULL `out_written` exercises optional branch.
        let tiny_code =
            unsafe { msi_get_last_error_message(tiny.as_mut_ptr(), tiny.len(), ptr::null_mut()) };
        msi::check_eq!(tiny_code, MSI_ERROR_BUFFER_TOO_SMALL);

        let mut buf: Vec<c_char> = vec![0; required];
        let mut written: usize = 0;
        // SAFETY: `buf` has `required` writable bytes and `written` is valid writable memory.
        let copy_code =
            unsafe { msi_get_last_error_message(buf.as_mut_ptr(), buf.len(), &raw mut written) };
        msi::check_eq!(copy_code, MSI_SUCCESS);
        msi::check_eq!(written, "validation test failure".len());

        // SAFETY: `msi_get_last_error_message` wrote a NUL-terminated string into `buf`.
        let copied = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str()?;
        msi::check_eq!(copied, "validation test failure");

        // SAFETY: `buf` remains valid when `out_written` is NULL.
        let copy_no_out =
            unsafe { msi_get_last_error_message(buf.as_mut_ptr(), buf.len(), ptr::null_mut()) };
        msi::check_eq!(copy_no_out, MSI_SUCCESS);

        msi_clear_last_error();
        msi::check_eq!(msi_get_last_error_code(), MSI_SUCCESS);
        msi::check_eq!(get_last_error(), LastErrorState::clear());
        Ok(())
    }

    /// Verifies `ffi_boundary` success, `MsiError` translation, and `&str`/`String`/non-string panic isolation.
    #[test]
    fn test_ffi_boundary_results_and_panics() {
        assert_eq!(ffi_boundary(|| Ok(MSI_SUCCESS)), MSI_SUCCESS);

        let io_code = ffi_boundary(|| Err(msi::MsiError::from(std::io::Error::other("disk io"))));
        assert_eq!(io_code, MSI_ERROR_IO);
        assert!(get_last_error().message.contains("disk io"));

        let str_panic = ffi_boundary(|| std::panic::resume_unwind(Box::new("str panic payload")));
        assert_eq!(str_panic, MSI_ERROR_PANIC);
        assert!(get_last_error().message.contains("str panic payload"));

        let string_panic = ffi_boundary(|| {
            std::panic::resume_unwind(Box::new(String::from("owned string panic payload")))
        });
        assert_eq!(string_panic, MSI_ERROR_PANIC);
        assert!(get_last_error()
            .message
            .contains("owned string panic payload"));

        let int_panic = ffi_boundary(|| std::panic::resume_unwind(Box::new(42_i32)));
        assert_eq!(int_panic, MSI_ERROR_PANIC);
        assert!(get_last_error()
            .message
            .contains("Panic occurred inside native msi-ffi"));
    }

    /// Verifies `c_str_to_str`, `c_str_to_opt_str`, and C/HRESULT/LSTATUS error mapping wrappers.
    #[test]
    fn test_c_str_helpers_and_status_wrappers() -> msi::Result<()> {
        let valid = CString::new("hello")?;
        // SAFETY: `valid` is a valid NUL-terminated CString.
        msi::check_eq!(unsafe { c_str_to_str(valid.as_ptr(), "arg") }?, "hello");
        msi::check_eq!(
            // SAFETY: `valid` is a valid NUL-terminated CString.
            unsafe { c_str_to_opt_str(valid.as_ptr(), "arg") }?,
            Some("hello")
        );
        // SAFETY: NULL is explicitly handled by both helpers.
        msi::check_eq!(unsafe { c_str_to_opt_str(ptr::null(), "opt") }?, None);
        // SAFETY: NULL pointer returns `FfiNullPointer`.
        let null_res = unsafe { c_str_to_str(ptr::null(), "req") };
        msi::check_eq!(
            null_res,
            Err(msi::MsiError::FfiNullPointer { parameter: "req" })
        );

        let bad_byte = c_char::from_ne_bytes([0xFF]);
        let bad_utf8: [c_char; 2] = [bad_byte, 0];
        // SAFETY: `bad_utf8` is NUL-terminated at index 1.
        let bad_res = unsafe { c_str_to_str(bad_utf8.as_ptr(), "bad") };
        msi::check!(matches!(
            bad_res,
            Err(msi::MsiError::FfiUtf8 {
                parameter: "bad",
                ..
            })
        ));
        // SAFETY: `bad_utf8` is NUL-terminated at index 1.
        msi::check!(unsafe { c_str_to_opt_str(bad_utf8.as_ptr(), "bad") }.is_err());

        let io_err = msi::MsiError::from(std::io::Error::other("io"));
        msi::check_eq!(map_msi_error(&io_err), MSI_ERROR_IO);
        msi::check_eq!(map_msi_error_to_hresult(&io_err), STG_E_READFAULT);
        msi::check_eq!(
            map_msi_error_to_lstatus(&io_err),
            crate::win32::ERROR_OPEN_FAILED
        );
        Ok(())
    }
}
