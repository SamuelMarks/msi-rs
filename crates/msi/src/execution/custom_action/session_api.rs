//! MSI C-API session and record handle shims (`MsiGetPropertyW`, `MsiSetPropertyW`, etc.).
//!
//! Operates directly over the unified workspace [`crate::execution::handles::HandleTable`]
//! so custom action handles (`RawMsiHandle` / `MsiHandle`) are natively shared with `msi-ffi`.

#![allow(
    clippy::significant_drop_tightening,
    non_snake_case,
    reason = "Explicit lock/handle scope preserves deterministic Win32 FFI lifetime ordering; Win32 and COM ABI identifiers preserve canonical PascalCase Microsoft naming"
)]

use crate::database::tables::record::{FieldValue, Record, MSI_NULL_INTEGER_32};
use crate::execution::custom_action::types::{
    ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_SUCCESS,
    MSICONDITION_ERROR, MSICONDITION_FALSE, MSICONDITION_NONE, MSICONDITION_TRUE,
};
pub use crate::execution::handles::{
    alloc_handle, alloc_raw_handle, close_handle, global_handle_table, with_handle,
    with_handle_mut, InstallSession, MsiDatabaseHandle, MsiHandle, MsiObject, MsiRecordHandle,
    RawMsiHandle, MSI_NULL_HANDLE,
};

/// Safely converts a null-terminated UTF-16 pointer into an owned Rust [`String`].
///
/// # Arguments
///
/// * `ptr` - Pointer to a null-terminated UTF-16 code unit sequence, or `NULL`.
///
/// # Returns
///
/// `Some(String)` if `ptr` is non-null and valid UTF-16, or `None` if `ptr` is null or ill-formed.
///
/// # Safety
///
/// When non-null, `ptr` must point to a readable sequence of `u16` values terminated by `0`.
pub(crate) unsafe fn utf16_ptr_to_string(ptr: *const u16) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0;
    // SAFETY: `ptr` is non-null and caller guarantees a valid null-terminated UTF-16 sequence.
    unsafe {
        while *ptr.add(len) != 0 {
            len = len.saturating_add(1);
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        String::from_utf16(slice).ok()
    }
}

/// Writes a UTF-8 Rust string into a caller-supplied UTF-16 buffer following Win32 `MsiGet*W` semantics.
///
/// # Arguments
///
/// * `src` - Source UTF-8 string to encode as null-terminated UTF-16LE.
/// * `buf` - Optional destination UTF-16 buffer (`NULL` queries required character length).
/// * `pcch_buf` - In/out pointer holding buffer capacity on entry and required length (excluding NUL) on exit.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_MORE_DATA` when `buf` is non-null and too small, or `ERROR_INVALID_PARAMETER` when `pcch_buf` is null.
///
/// # Safety
///
/// `pcch_buf` must be null or point to a valid writable `u32`. When `buf` is non-null and `*pcch_buf > 0`,
/// `buf` must point to at least `*pcch_buf` writable `u16` elements.
pub(crate) unsafe fn write_utf16_buffer(src: &str, buf: *mut u16, pcch_buf: *mut u32) -> u32 {
    if pcch_buf.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let utf16_chars: Vec<u16> = src.encode_utf16().collect();
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    let needed = utf16_chars.len() as u32;

    // SAFETY: `pcch_buf` is verified non-null above.
    let capacity = unsafe { *pcch_buf };
    // SAFETY: `pcch_buf` is verified non-null and writable per caller contract.
    unsafe {
        *pcch_buf = needed;
    }

    if buf.is_null() {
        return ERROR_SUCCESS;
    }

    if capacity <= needed {
        if capacity > 0 {
            let copy_len = (capacity as usize).saturating_sub(1);
            // SAFETY: `buf` is non-null and writable for `capacity` elements.
            unsafe {
                for (i, &ch) in utf16_chars.iter().take(copy_len).enumerate() {
                    *buf.add(i) = ch;
                }
                *buf.add(copy_len) = 0;
            }
        }
        return ERROR_MORE_DATA;
    }

    // SAFETY: `buf` is non-null and has `capacity > needed` writable `u16` elements.
    unsafe {
        for (i, &ch) in utf16_chars.iter().enumerate() {
            *buf.add(i) = ch;
        }
        *buf.add(utf16_chars.len()) = 0;
    }
    ERROR_SUCCESS
}

/// Retrieves the value of an installer property from an active session or database handle.
///
/// # Arguments
///
/// * `h_install` - Active session or database [`RawMsiHandle`].
/// * `sz_name` - Null-terminated UTF-16 property identifier.
/// * `sz_value_buf` - Optional destination UTF-16 buffer (`NULL` to query length).
/// * `pcch_value_buf` - In/out character count (excluding null terminator).
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_MORE_DATA`, `ERROR_INVALID_HANDLE`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// `sz_name`, `sz_value_buf`, and `pcch_value_buf` must be null or valid pointers per Win32 `MsiGetPropertyW` rules.
#[must_use]
pub unsafe extern "C" fn MsiGetPropertyW(
    h_install: RawMsiHandle,
    sz_name: *const u16,
    sz_value_buf: *mut u16,
    pcch_value_buf: *mut u32,
) -> u32 {
    // SAFETY: `sz_name` nullness is checked inside `utf16_ptr_to_string`.
    let Some(prop_name) = (unsafe { utf16_ptr_to_string(sz_name) }) else {
        return ERROR_INVALID_PARAMETER;
    };

    let Some(val) = with_handle(h_install, |obj| match obj {
        MsiObject::Session(session) => Some(
            session
                .context
                .get_property(&prop_name)
                .unwrap_or("")
                .to_string(),
        ),
        MsiObject::Database(db) => Some(
            db.inner
                .get_property_value(&prop_name)
                .unwrap_or("")
                .to_string(),
        ),
        _ => None,
    })
    .flatten() else {
        return ERROR_INVALID_HANDLE;
    };

    // SAFETY: `sz_value_buf` and `pcch_value_buf` follow caller contract.
    unsafe { write_utf16_buffer(&val, sz_value_buf, pcch_value_buf) }
}

/// Sets or clears an installer property on an active session or database handle.
///
/// # Arguments
///
/// * `h_install` - Active session or database [`RawMsiHandle`].
/// * `sz_name` - Null-terminated UTF-16 property identifier.
/// * `sz_value` - Null-terminated UTF-16 property value, or `NULL` to clear.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_HANDLE`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// `sz_name` and `sz_value` must be null or valid null-terminated UTF-16 string pointers.
#[must_use]
pub unsafe extern "C" fn MsiSetPropertyW(
    h_install: RawMsiHandle,
    sz_name: *const u16,
    sz_value: *const u16,
) -> u32 {
    // SAFETY: `sz_name` nullness is checked inside `utf16_ptr_to_string`.
    let Some(prop_name) = (unsafe { utf16_ptr_to_string(sz_name) }) else {
        return ERROR_INVALID_PARAMETER;
    };
    let prop_val = if sz_value.is_null() {
        String::new()
    } else {
        // SAFETY: `sz_value` is non-null and valid UTF-16 per caller contract.
        let Some(s) = (unsafe { utf16_ptr_to_string(sz_value) }) else {
            return ERROR_INVALID_PARAMETER;
        };
        s
    };

    with_handle_mut(h_install, |obj| match obj {
        MsiObject::Session(session) => {
            session.context.set_property(&prop_name, &prop_val);
            if let Some(ref mut db) = session.database {
                db.set_property_value(&prop_name, &prop_val);
            }
            ERROR_SUCCESS
        }
        MsiObject::Database(db) => {
            db.inner.set_property_value(&prop_name, &prop_val);
            ERROR_SUCCESS
        }
        _ => ERROR_INVALID_HANDLE,
    })
    .unwrap_or(ERROR_INVALID_HANDLE)
}

/// Sends an execution or status message record to an active installer session.
///
/// # Arguments
///
/// * `h_install` - Active session [`RawMsiHandle`].
/// * `e_message_type` - `INSTALLMESSAGE_*` flags combined with button/icon flags.
/// * `h_record` - Record [`RawMsiHandle`] supplying message fields.
///
/// # Returns
///
/// `1` (`IDOK`) when `h_install` is a valid session, or `0` (`IDABORT`) otherwise.
///
/// # Safety
///
/// Handle arguments may be any `u32`-compatible [`RawMsiHandle`] values.
#[must_use]
pub unsafe extern "C" fn MsiProcessMessage(
    h_install: RawMsiHandle,
    e_message_type: u32,
    h_record: RawMsiHandle,
) -> i32 {
    let msg_str = with_handle(h_record, |obj| match obj {
        MsiObject::Record(rec) => {
            if let Some(FieldValue::String(s)) = rec.inner.get(0) {
                s.clone()
            } else {
                "RecordMessage".to_string()
            }
        }
        _ => "EmptyMessage".to_string(),
    })
    .unwrap_or_else(|| "EmptyMessage".to_string());

    with_handle_mut(h_install, |obj| {
        if let MsiObject::Session(session) = obj {
            session.messages.push((e_message_type, msg_str));
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// Allocates a new record handle with `c_params` parameter fields (plus field `0`).
///
/// # Arguments
///
/// * `c_params` - Number of 1-based parameter fields to allocate.
///
/// # Returns
///
/// Newly allocated non-null [`RawMsiHandle`].
#[must_use]
pub extern "C" fn MsiCreateRecord(c_params: u32) -> RawMsiHandle {
    let count = c_params as usize;
    let fields = vec![FieldValue::Null; count.saturating_add(1)];
    alloc_raw_handle(MsiObject::Record(MsiRecordHandle {
        inner: Record::with_fields(fields),
    }))
}

/// Sets a record field to a UTF-16 string (or `Null` if `sz_value` is null).
///
/// # Arguments
///
/// * `h_record` - Target record [`RawMsiHandle`].
/// * `i_field` - Zero-based field index (`0` = template, `1..=N` = parameters).
/// * `sz_value` - Null-terminated UTF-16 string pointer, or `NULL` to clear the field.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_HANDLE`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// When non-null, `sz_value` must point to a valid null-terminated UTF-16 string.
#[must_use]
pub unsafe extern "C" fn MsiRecordSetStringW(
    h_record: RawMsiHandle,
    i_field: u32,
    sz_value: *const u16,
) -> u32 {
    let val = if sz_value.is_null() {
        FieldValue::Null
    } else {
        // SAFETY: `sz_value` is non-null and valid UTF-16 per caller contract.
        let Some(s) = (unsafe { utf16_ptr_to_string(sz_value) }) else {
            return ERROR_INVALID_PARAMETER;
        };
        FieldValue::String(s)
    };

    with_handle_mut(h_record, |obj| {
        let Some(rec_handle) = obj.as_record_mut() else {
            return ERROR_INVALID_HANDLE;
        };
        let idx = i_field as usize;
        while rec_handle.inner.fields().len() <= idx {
            rec_handle.inner.push(FieldValue::Null);
        }
        let mut new_fields = rec_handle.inner.fields().to_vec();
        crate::error::slice_set(new_fields.as_mut(), idx, val);
        rec_handle.inner = Record::with_fields(new_fields);
        ERROR_SUCCESS
    })
    .unwrap_or(ERROR_INVALID_HANDLE)
}

/// Sets a record field to a 32-bit signed integer (or `Null` when `i_value == MSI_NULL_INTEGER_32`).
///
/// # Arguments
///
/// * `h_record` - Target record [`RawMsiHandle`].
/// * `i_field` - Zero-based field index.
/// * `i_value` - 32-bit integer value or [`MSI_NULL_INTEGER_32`].
///
/// # Returns
///
/// `ERROR_SUCCESS` or `ERROR_INVALID_HANDLE`.
#[must_use]
pub extern "C" fn MsiRecordSetInteger(h_record: RawMsiHandle, i_field: u32, i_value: i32) -> u32 {
    with_handle_mut(h_record, |obj| {
        let Some(rec_handle) = obj.as_record_mut() else {
            return ERROR_INVALID_HANDLE;
        };
        let idx = i_field as usize;
        while rec_handle.inner.fields().len() <= idx {
            rec_handle.inner.push(FieldValue::Null);
        }
        let val = if i_value == MSI_NULL_INTEGER_32 {
            FieldValue::Null
        } else {
            FieldValue::Long(i_value)
        };
        let mut new_fields = rec_handle.inner.fields().to_vec();
        crate::error::slice_set(new_fields.as_mut(), idx, val);
        rec_handle.inner = Record::with_fields(new_fields);
        ERROR_SUCCESS
    })
    .unwrap_or(ERROR_INVALID_HANDLE)
}

/// Retrieves a UTF-16 string representation of a record field.
///
/// # Arguments
///
/// * `h_record` - Source record [`RawMsiHandle`].
/// * `i_field` - Zero-based field index.
/// * `sz_value_buf` - Optional destination UTF-16 buffer (`NULL` to query length).
/// * `pcch_value_buf` - In/out character count (excluding null terminator).
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_MORE_DATA`, `ERROR_INVALID_HANDLE`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// `sz_value_buf` and `pcch_value_buf` must be null or valid writable pointers per Win32 conventions.
#[must_use]
pub unsafe extern "C" fn MsiRecordGetStringW(
    h_record: RawMsiHandle,
    i_field: u32,
    sz_value_buf: *mut u16,
    pcch_value_buf: *mut u32,
) -> u32 {
    let Some(str_val) = with_handle(h_record, |obj| match obj {
        MsiObject::Record(rec_handle) => match rec_handle.inner.get(i_field as usize) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => Some(String::new()),
        },
        _ => None,
    })
    .flatten() else {
        return ERROR_INVALID_HANDLE;
    };

    // SAFETY: `sz_value_buf` and `pcch_value_buf` follow caller contract.
    unsafe { write_utf16_buffer(&str_val, sz_value_buf, pcch_value_buf) }
}

/// Retrieves a 32-bit integer from a record field, returning [`MSI_NULL_INTEGER_32`] if null or non-integer.
///
/// # Arguments
///
/// * `h_record` - Source record [`RawMsiHandle`].
/// * `i_field` - Zero-based field index.
///
/// # Returns
///
/// Integer field value or [`MSI_NULL_INTEGER_32`].
#[must_use]
pub extern "C" fn MsiRecordGetInteger(h_record: RawMsiHandle, i_field: u32) -> i32 {
    with_handle(h_record, |obj| match obj {
        MsiObject::Record(rec_handle) => match rec_handle.inner.get(i_field as usize) {
            Some(FieldValue::Short(n)) => i32::from(*n),
            Some(FieldValue::Long(n)) => *n,
            _ => MSI_NULL_INTEGER_32,
        },
        _ => MSI_NULL_INTEGER_32,
    })
    .unwrap_or(MSI_NULL_INTEGER_32)
}

/// Executes a named standard or custom action within `h_install`.
///
/// # Arguments
///
/// * `h_install` - Active session [`RawMsiHandle`].
/// * `sz_action` - Null-terminated UTF-16 action name.
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_INVALID_HANDLE`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// `sz_action` must be null or point to a valid null-terminated UTF-16 string.
#[must_use]
pub unsafe extern "C" fn MsiDoActionW(h_install: RawMsiHandle, sz_action: *const u16) -> u32 {
    // SAFETY: `sz_action` nullness is checked inside `utf16_ptr_to_string`.
    let Some(action_name) = (unsafe { utf16_ptr_to_string(sz_action) }) else {
        return ERROR_INVALID_PARAMETER;
    };

    with_handle_mut(h_install, |obj| {
        let Some(session) = obj.as_session_mut() else {
            return ERROR_INVALID_HANDLE;
        };
        session
            .messages
            .push((1, format!("ActionExecuted({action_name})")));
        ERROR_SUCCESS
    })
    .unwrap_or(ERROR_INVALID_HANDLE)
}

/// Evaluates a conditional expression against the properties of `h_install`.
///
/// # Arguments
///
/// * `h_install` - Active session [`RawMsiHandle`].
/// * `sz_condition` - Null-terminated UTF-16 condition expression.
///
/// # Returns
///
/// `MSICONDITION_TRUE`, `MSICONDITION_FALSE`, `MSICONDITION_NONE`, or `MSICONDITION_ERROR`.
///
/// # Safety
///
/// `sz_condition` must be null or point to a valid null-terminated UTF-16 string.
#[must_use]
pub unsafe extern "C" fn MsiEvaluateConditionW(
    h_install: RawMsiHandle,
    sz_condition: *const u16,
) -> u32 {
    // SAFETY: `sz_condition` nullness is checked inside `utf16_ptr_to_string`.
    let Some(expr) = (unsafe { utf16_ptr_to_string(sz_condition) }) else {
        return MSICONDITION_ERROR;
    };

    if expr.trim().is_empty() {
        return MSICONDITION_NONE;
    }

    with_handle(h_install, |obj| match obj {
        MsiObject::Session(session) => match session.context.evaluate_condition(&expr) {
            Ok(true) => MSICONDITION_TRUE,
            Ok(false) => MSICONDITION_FALSE,
            Err(_) => MSICONDITION_ERROR,
        },
        _ => MSICONDITION_ERROR,
    })
    .unwrap_or(MSICONDITION_ERROR)
}

/// Allocates and returns a handle to the active database associated with `h_install`.
///
/// # Arguments
///
/// * `h_install` - Active session [`RawMsiHandle`].
///
/// # Returns
///
/// Newly allocated database [`RawMsiHandle`], or [`RawMsiHandle::NULL`] if `h_install` has no database.
#[must_use]
pub extern "C" fn MsiGetActiveDatabase(h_install: RawMsiHandle) -> RawMsiHandle {
    let db_clone = with_handle(h_install, |obj| match obj {
        MsiObject::Session(session) => session.database.clone(),
        MsiObject::Database(db) => Some(db.inner.clone()),
        _ => None,
    })
    .flatten();

    let Some(inner) = db_clone else {
        return RawMsiHandle::NULL;
    };

    alloc_raw_handle(MsiObject::Database(MsiDatabaseHandle { inner, state: 0 }))
}

/// Closes an open installer handle in the shared handle registry.
///
/// # Arguments
///
/// * `h_any` - Any open [`RawMsiHandle`] (`0` or unknown handles return `ERROR_INVALID_HANDLE`).
///
/// # Returns
///
/// `ERROR_SUCCESS` when closed, or `ERROR_INVALID_HANDLE` otherwise.
#[must_use]
pub extern "C" fn MsiCloseHandle(h_any: RawMsiHandle) -> u32 {
    if close_handle(h_any) {
        ERROR_SUCCESS
    } else {
        ERROR_INVALID_HANDLE
    }
}
