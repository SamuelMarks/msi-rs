//! C-ABI implementation of the Windows Installer Execution API for actions and sequences.

use crate::handles::RawMsiHandle;
use std::ffi::c_char;

/// Represents a 16-bit wide string sequence name from the FFI boundary.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SequenceNameW(pub *const u16);

/// Represents an 8-bit narrow string sequence name from the FFI boundary.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SequenceNameA(pub *const c_char);

/// Represents a 16-bit wide string action name from the FFI boundary.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionNameW(pub *const u16);

/// Represents an 8-bit narrow string action name from the FFI boundary.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionNameA(pub *const c_char);

/// Represents a requested install level integer.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallLevel(pub i32);

/// Represents a target product code (wide string).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProductCodeW(pub *const u16);

/// Represents a target product code (narrow string).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProductCodeA(pub *const c_char);

/// Represents reinstall mode flags.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReinstallMode(pub u32);

/// Shared helper executing a single action on an installation or database handle while persisting properties.
fn execute_action_on_handle(h_install: RawMsiHandle, action_name: &str) -> u32 {
    crate::handles::with_handle_mut(h_install, |obj| {
        let res = match obj {
            crate::handles::MsiObject::Session(sess) => {
                let db = sess.database.clone().unwrap_or_default();
                let mut txn = msi::execution::transaction::Transaction::new(
                    db,
                    sess.context.clone(),
                    msi::execution::costing::DiskCostEngine::new(),
                );
                let r = {
                    let mut dispatcher =
                        msi::execution::dispatcher::ActionDispatcher::new(&mut txn);
                    dispatcher.dispatch_action(action_name)
                };
                sess.context = txn.context().clone();
                if let Some(ref mut session_db) = sess.database {
                    session_db.sync_from_evaluation_context(&sess.context);
                }
                r
            }
            crate::handles::MsiObject::Database(db_handle) => {
                let ctx = db_handle.inner.to_evaluation_context();
                let mut txn = msi::execution::transaction::Transaction::new(
                    db_handle.inner.clone(),
                    ctx,
                    msi::execution::costing::DiskCostEngine::new(),
                );
                let r = {
                    let mut dispatcher =
                        msi::execution::dispatcher::ActionDispatcher::new(&mut txn);
                    dispatcher.dispatch_action(action_name)
                };
                db_handle.inner.sync_from_evaluation_context(txn.context());
                r
            }
            crate::handles::MsiObject::Transaction(_) => {
                let mut txn = msi::execution::transaction::Transaction::new(
                    msi::wix::linker::LinkedDatabase::default(),
                    msi::execution::properties::EvaluationContext::new(),
                    msi::execution::costing::DiskCostEngine::new(),
                );
                let mut dispatcher = msi::execution::dispatcher::ActionDispatcher::new(&mut txn);
                dispatcher.dispatch_action(action_name)
            }
            _ => return crate::win32::ERROR_INVALID_HANDLE,
        };
        match res {
            Ok(_) => crate::win32::ERROR_SUCCESS,
            Err(e) => crate::error::map_msi_error_to_lstatus(&e),
        }
    })
    .unwrap_or(crate::win32::ERROR_INVALID_HANDLE)
}

/// Shared helper executing a sequence table on an installation or database handle while persisting properties.
fn execute_sequence_on_handle(h_install: RawMsiHandle, sequence_name: &str) -> u32 {
    crate::handles::with_handle_mut(h_install, |obj| match obj {
        crate::handles::MsiObject::Database(db_handle) => {
            let ctx = db_handle.inner.to_evaluation_context();
            let mut txn = msi::execution::transaction::Transaction::new(
                db_handle.inner.clone(),
                ctx,
                msi::execution::costing::DiskCostEngine::new(),
            );
            let res = {
                let mut dispatcher = msi::execution::dispatcher::ActionDispatcher::new(&mut txn);
                dispatcher
                    .execute_sequence(&msi::execution::sequence::SequenceName::from(sequence_name))
            };
            db_handle.inner.sync_from_evaluation_context(txn.context());
            match res {
                Ok(_) => crate::win32::ERROR_SUCCESS,
                Err(e) => crate::error::map_msi_error_to_lstatus(&e),
            }
        }
        crate::handles::MsiObject::Transaction(_) => {
            let mut txn = msi::execution::transaction::Transaction::new(
                msi::wix::linker::LinkedDatabase::default(),
                msi::execution::properties::EvaluationContext::new(),
                msi::execution::costing::DiskCostEngine::new(),
            );
            let mut dispatcher = msi::execution::dispatcher::ActionDispatcher::new(&mut txn);
            match dispatcher
                .execute_sequence(&msi::execution::sequence::SequenceName::from(sequence_name))
            {
                Ok(_) => crate::win32::ERROR_SUCCESS,
                Err(e) => crate::error::map_msi_error_to_lstatus(&e),
            }
        }
        _ => crate::win32::ERROR_INVALID_HANDLE,
    })
    .unwrap_or(crate::win32::ERROR_INVALID_HANDLE)
}

/// Executes a built-in action, custom action, or user interface wizard sequence (Unicode).
///
/// # Arguments
///
/// * `h_install` - Handle to the installation provided to a custom action or obtained via `MsiOpenPackage`.
/// * `sz_action` - Name of the action to execute.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if `sz_action` is NULL or empty.
/// Returns `6` (`ERROR_INVALID_HANDLE`) if `h_install` is not a valid session or database handle.
///
/// # Returns
///
/// Win32 status code indicating success or failure.
///
/// # Safety
///
/// Pointers must point to valid null-terminated strings or be NULL.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiDoActionW(h_install: RawMsiHandle, sz_action: ActionNameW) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if sz_action.0.is_null() {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }

            let action_name = match crate::win32::strings::lpcwstr_to_string(sz_action.0) {
                Some(name) if !name.trim().is_empty() => name,
                _ => return crate::win32::ERROR_INVALID_PARAMETER,
            };

            execute_action_on_handle(h_install, &action_name)
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Executes a built-in action, custom action, or user interface wizard sequence (ANSI).
///
/// # Arguments
///
/// * `h_install` - Handle to the installation provided to a custom action or obtained via `MsiOpenPackage`.
/// * `sz_action` - Name of the action to execute.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if `sz_action` is NULL or empty.
/// Returns `6` (`ERROR_INVALID_HANDLE`) if `h_install` is not a valid session or database handle.
///
/// # Returns
///
/// Win32 status code indicating success or failure.
///
/// # Safety
///
/// Pointers must point to valid null-terminated strings or be NULL.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiDoActionA(h_install: RawMsiHandle, sz_action: ActionNameA) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if sz_action.0.is_null() {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }

            let action_name = match crate::win32::strings::lpcstr_to_string(sz_action.0) {
                Some(name) if !name.trim().is_empty() => name,
                _ => return crate::win32::ERROR_INVALID_PARAMETER,
            };

            execute_action_on_handle(h_install, &action_name)
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Executes another action sequence as described in the specified table (Unicode).
///
/// # Arguments
///
/// * `h_install` - Handle to the installation.
/// * `sz_table` - Name of the table containing the sequence.
/// * `i_sequence_mode` - Execution mode.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if `sz_table` is NULL or empty.
/// Returns `6` (`ERROR_INVALID_HANDLE`) if `h_install` is invalid.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSequenceW(
    h_install: RawMsiHandle,
    sz_table: SequenceNameW,
    _i_sequence_mode: i32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if sz_table.0.is_null() {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }

            let sequence_name = match crate::win32::strings::lpcwstr_to_string(sz_table.0) {
                Some(name) if !name.trim().is_empty() => name,
                _ => return crate::win32::ERROR_INVALID_PARAMETER,
            };

            execute_sequence_on_handle(h_install, &sequence_name)
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Executes another action sequence as described in the specified table (ANSI).
///
/// # Arguments
///
/// * `h_install` - Handle to the installation.
/// * `sz_table` - Name of the table containing the sequence.
/// * `i_sequence_mode` - Execution mode.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if `sz_table` is NULL or empty.
/// Returns `6` (`ERROR_INVALID_HANDLE`) if `h_install` is invalid.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSequenceA(
    h_install: RawMsiHandle,
    sz_table: SequenceNameA,
    _i_sequence_mode: i32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if sz_table.0.is_null() {
                return crate::win32::ERROR_INVALID_PARAMETER;
            }

            let sequence_name = match crate::win32::strings::lpcstr_to_string(sz_table.0) {
                Some(name) if !name.trim().is_empty() => name,
                _ => return crate::win32::ERROR_INVALID_PARAMETER,
            };

            execute_sequence_on_handle(h_install, &sequence_name)
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

/// Shared implementation for `MsiConfigureProductA/W`.
fn configure_product_inner(
    product: Option<String>,
    i_install_level: InstallLevel,
    e_install_state: i32,
) -> u32 {
    let Some(product) = product else {
        return 87; // ERROR_INVALID_PARAMETER
    };
    let state = match e_install_state {
        2 => msi::execution::reconfiguration::ConfigurationState::Uninstall,
        5 => msi::execution::reconfiguration::ConfigurationState::Install,
        _ => msi::execution::reconfiguration::ConfigurationState::Repair,
    };
    match msi::execution::reconfiguration::configure_product(
        &product,
        msi::execution::reconfiguration::InstallLevel(i_install_level.0),
        state,
    ) {
        Ok(()) => 0,
        Err(e) => crate::error::map_msi_error_to_lstatus(&e),
    }
}

/// Shared implementation for `MsiReinstallProductA/W`.
fn reinstall_product_inner(product: Option<String>, sz_reinstall_mode: ReinstallMode) -> u32 {
    let Some(product) = product else {
        return 87; // ERROR_INVALID_PARAMETER
    };
    match msi::execution::reconfiguration::reinstall_product(
        &product,
        msi::execution::reconfiguration::ReinstallMode(sz_reinstall_mode.0),
    ) {
        Ok(()) => 0,
        Err(e) => crate::error::map_msi_error_to_lstatus(&e),
    }
}

/// Installs or configures a product.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `i_install_level` - The default installation level.
/// * `e_install_state` - The requested installation state.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiConfigureProductW(
    sz_product: ProductCodeW,
    i_install_level: InstallLevel,
    e_install_state: i32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            configure_product_inner(
                crate::win32::strings::lpcwstr_to_string(sz_product.0),
                i_install_level,
                e_install_state,
            )
        }
    })
    .unwrap_or(1603)
}

/// Installs or configures a product.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `i_install_level` - The default installation level.
/// * `e_install_state` - The requested installation state.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiConfigureProductA(
    sz_product: ProductCodeA,
    i_install_level: InstallLevel,
    e_install_state: i32,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            configure_product_inner(
                crate::win32::strings::lpcstr_to_string(sz_product.0),
                i_install_level,
                e_install_state,
            )
        }
    })
    .unwrap_or(1603)
}

/// Reinstalls a product.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_reinstall_mode` - The reinstall mode flags.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiReinstallProductW(
    sz_product: ProductCodeW,
    sz_reinstall_mode: ReinstallMode,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            reinstall_product_inner(
                crate::win32::strings::lpcwstr_to_string(sz_product.0),
                sz_reinstall_mode,
            )
        }
    })
    .unwrap_or(1603)
}

/// Reinstalls a product.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_reinstall_mode` - The reinstall mode flags.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiReinstallProductA(
    sz_product: ProductCodeA,
    sz_reinstall_mode: ReinstallMode,
) -> u32 {
    std::panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            reinstall_product_inner(
                crate::win32::strings::lpcstr_to_string(sz_product.0),
                sz_reinstall_mode,
            )
        }
    })
    .unwrap_or(1603)
}

/// Win32 GUID representation.
#[repr(C)]
#[derive(Debug)]
pub struct GUID {
    /// Data1
    pub Data1: u32,
    /// Data2
    pub Data2: u16,
    /// Data3
    pub Data3: u16,
    /// Data4
    pub Data4: [u8; 8],
}

/// Internal Wine export for executing DLL custom actions out-of-process via RPC.
///
/// Formats the custom action invocation [`GUID`] into standard canonical form and delegates
/// to [`msi::execution::rpc::wine_msi_call_dll_function`] to connect to `client_pid` and invoke
/// the target DLL entry point.
///
/// # Arguments
///
/// * `client_pid` - Process ID of the parent `msiexec` process.
/// * `guid` - Pointer to the [`GUID`] of the RPC custom action instance.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`).
///
/// # Safety
///
/// `guid` must be a valid pointer to a [`GUID`] or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "C" fn __wine_msi_call_dll_function(client_pid: u32, guid: *const GUID) -> u32 {
    std::panic::catch_unwind(|| {
        if guid.is_null() {
            return crate::win32::ERROR_INVALID_PARAMETER;
        }

        // SAFETY: Checked `guid` is non-null above.
        let g = unsafe { &*guid };
        let guid_str = format!(
            "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            g.Data1,
            g.Data2,
            g.Data3,
            g.Data4[0],
            g.Data4[1],
            g.Data4[2],
            g.Data4[3],
            g.Data4[4],
            g.Data4[5],
            g.Data4[6],
            g.Data4[7]
        );

        match msi::execution::rpc::wine_msi_call_dll_function(client_pid, &guid_str) {
            Ok(code) => code,
            Err(e) => crate::error::map_msi_error_to_lstatus(&e),
        }
    })
    .unwrap_or(crate::win32::ERROR_INSTALL_FAILURE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    #[test]
    fn test_panic_handling() {
        let dummy_w = [100_u16, 0];
        let dummy_a = [100_i32, 0];

        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiDoActionW(RawMsiHandle::from_raw(9999), ActionNameW(dummy_w.as_ptr())) },
            6
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                MsiDoActionA(
                    RawMsiHandle::from_raw(9999),
                    ActionNameA(dummy_a.as_ptr().cast()),
                )
            },
            6
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                MsiSequenceW(
                    RawMsiHandle::from_raw(9999),
                    SequenceNameW(dummy_w.as_ptr()),
                    0,
                )
            },
            6
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                MsiSequenceA(
                    RawMsiHandle::from_raw(9999),
                    SequenceNameA(dummy_a.as_ptr().cast()),
                    0,
                )
            },
            6
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiConfigureProductW(ProductCodeW(dummy_w.as_ptr()), InstallLevel(9999), 0) },
            0
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                MsiConfigureProductA(ProductCodeA(dummy_a.as_ptr().cast()), InstallLevel(9999), 0)
            },
            0
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiReinstallProductW(ProductCodeW(dummy_w.as_ptr()), ReinstallMode(9999)) },
            0
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe {
                MsiReinstallProductA(ProductCodeA(dummy_a.as_ptr().cast()), ReinstallMode(9999))
            },
            0
        );
    }

    /// Exercises null-pointer and invalid UTF-8/UTF-16 string rejection across `MsiDoAction*`, `MsiSequence*`, `MsiConfigureProduct*`, and `MsiReinstallProduct*`.
    fn assert_action_null_and_invalid_string_errors() {
        let guid = GUID {
            Data1: 0,
            Data2: 0,
            Data3: 0,
            Data4: [0; 8],
        };
        let invalid_w = [0xD800_u16, 0];
        let invalid_a = [i32::from(0xFF_u8), 0];
        let empty_w = [0_u16];
        let empty_a = [0_i32];

        // SAFETY: Null pointers, invalid UTF-8/UTF-16 buffers, and empty strings are rejected by FFI guards before dereference.
        unsafe {
            assert_eq!(
                MsiDoActionW(RawMsiHandle::NULL, ActionNameW(ptr::null())),
                87
            );
            assert_eq!(
                MsiDoActionA(RawMsiHandle::NULL, ActionNameA(ptr::null())),
                87
            );
            assert_eq!(
                MsiSequenceW(RawMsiHandle::NULL, SequenceNameW(ptr::null()), 0),
                87
            );
            assert_eq!(
                MsiSequenceA(RawMsiHandle::NULL, SequenceNameA(ptr::null()), 0),
                87
            );

            assert_eq!(__wine_msi_call_dll_function(1234, &raw const guid), 0);
            assert_eq!(__wine_msi_call_dll_function(0, &raw const guid), 87);
            assert_eq!(__wine_msi_call_dll_function(1234, ptr::null()), 87);

            assert_eq!(
                MsiConfigureProductW(ProductCodeW(ptr::null()), InstallLevel(0), 0),
                87
            );
            assert_eq!(
                MsiConfigureProductA(ProductCodeA(ptr::null()), InstallLevel(0), 0),
                87
            );
            assert_eq!(
                MsiReinstallProductW(ProductCodeW(ptr::null()), ReinstallMode(0)),
                87
            );
            assert_eq!(
                MsiReinstallProductA(ProductCodeA(ptr::null()), ReinstallMode(0)),
                87
            );

            assert_eq!(
                MsiDoActionW(RawMsiHandle::NULL, ActionNameW(invalid_w.as_ptr())),
                87
            );
            assert_eq!(
                MsiDoActionA(RawMsiHandle::NULL, ActionNameA(invalid_a.as_ptr().cast())),
                87
            );
            assert_eq!(
                MsiSequenceW(RawMsiHandle::NULL, SequenceNameW(invalid_w.as_ptr()), 0),
                87
            );
            assert_eq!(
                MsiSequenceA(
                    RawMsiHandle::NULL,
                    SequenceNameA(invalid_a.as_ptr().cast()),
                    0
                ),
                87
            );
            assert_eq!(
                MsiConfigureProductW(ProductCodeW(invalid_w.as_ptr()), InstallLevel(0), 0),
                87
            );
            assert_eq!(
                MsiConfigureProductA(ProductCodeA(invalid_a.as_ptr().cast()), InstallLevel(0), 0),
                87
            );
            assert_eq!(
                MsiReinstallProductW(ProductCodeW(invalid_w.as_ptr()), ReinstallMode(0)),
                87
            );
            assert_eq!(
                MsiReinstallProductA(ProductCodeA(invalid_a.as_ptr().cast()), ReinstallMode(0)),
                87
            );

            assert_eq!(
                MsiConfigureProductW(ProductCodeW(empty_w.as_ptr()), InstallLevel(0), 0),
                87
            );
            assert_eq!(
                MsiConfigureProductA(ProductCodeA(empty_a.as_ptr().cast()), InstallLevel(0), 0),
                87
            );
            assert_eq!(
                MsiReinstallProductW(ProductCodeW(empty_w.as_ptr()), ReinstallMode(0)),
                87
            );
            assert_eq!(
                MsiReinstallProductA(ProductCodeA(empty_a.as_ptr().cast()), ReinstallMode(0)),
                87
            );
        }
    }

    /// Exercises non-session `Record` handle and whitespace rejection on `MsiDoAction*` and `MsiSequence*`.
    fn assert_action_record_handle_errors(dummy_w: &[u16], dummy_a: &[i32]) {
        let record_handle = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
            crate::types::MsiRecordHandle {
                inner: msi::database::tables::record::Record::new(),
            },
        ));
        let ws_w: Vec<u16> = "   \0".encode_utf16().collect();
        let ws_a = b"   \0";
        // SAFETY: Valid NUL-terminated strings passed with `record_handle` to verify handle-type and whitespace checks.
        unsafe {
            assert_eq!(
                MsiDoActionW(record_handle, ActionNameW(dummy_w.as_ptr())),
                6
            );
            assert_eq!(
                MsiDoActionA(record_handle, ActionNameA(dummy_a.as_ptr().cast())),
                6
            );
            assert_eq!(
                MsiSequenceW(record_handle, SequenceNameW(dummy_w.as_ptr()), 0),
                6
            );
            assert_eq!(
                MsiSequenceA(record_handle, SequenceNameA(dummy_a.as_ptr().cast()), 0),
                6
            );

            assert_eq!(
                MsiDoActionW(record_handle, ActionNameW(ws_w.as_ptr())),
                crate::win32::ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiDoActionA(record_handle, ActionNameA(ws_a.as_ptr().cast())),
                crate::win32::ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSequenceW(record_handle, SequenceNameW(ws_w.as_ptr()), 0),
                crate::win32::ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSequenceA(record_handle, SequenceNameA(ws_a.as_ptr().cast()), 0),
                crate::win32::ERROR_INVALID_PARAMETER
            );
        }
        assert!(crate::handles::close_handle(record_handle));
    }

    /// Exercises `MsiDoAction*` and `MsiSequence*` against a live `Database` handle and non-session `Record` handle.
    fn assert_action_database_and_record_handles(tx_handle: u32, dummy_w: &[u16], dummy_a: &[i32]) {
        let mut db = msi::wix::linker::LinkedDatabase::default();
        db.add_record(
            "CustomAction",
            msi::database::tables::record::Record::with_fields(vec![
                msi::database::tables::record::FieldValue::String("AbortCA".to_string()),
                msi::database::tables::record::FieldValue::Short(19),
                msi::database::tables::record::FieldValue::Null,
                msi::database::tables::record::FieldValue::String("Fatal abort".to_string()),
            ]),
        );
        db.add_record(
            "InstallExecuteSequence",
            msi::database::tables::record::Record::with_fields(vec![
                msi::database::tables::record::FieldValue::String("AppSearch".to_string()),
                msi::database::tables::record::FieldValue::Null,
                msi::database::tables::record::FieldValue::Short(100),
            ]),
        );
        let db_handle = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: db,
                state: 0,
            },
        ));

        let abort_w: Vec<u16> = "AbortCA".encode_utf16().chain(std::iter::once(0)).collect();
        let abort_a = b"AbortCA\0";
        let ies_w: Vec<u16> = "InstallExecuteSequence"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let ies_a = b"InstallExecuteSequence\0";

        // SAFETY: All NUL-terminated UTF-16 and ASCII buffers remain live for the duration of each FFI call.
        unsafe {
            assert_eq!(MsiDoActionW(db_handle, ActionNameW(abort_w.as_ptr())), 1603);
            assert_eq!(
                MsiDoActionA(db_handle, ActionNameA(abort_a.as_ptr().cast())),
                1603
            );
            assert_eq!(MsiDoActionW(db_handle, ActionNameW(dummy_w.as_ptr())), 0);
            assert_eq!(
                MsiDoActionA(db_handle, ActionNameA(dummy_a.as_ptr().cast())),
                0
            );

            assert_eq!(MsiSequenceW(db_handle, SequenceNameW(ies_w.as_ptr()), 0), 0);
            assert_eq!(
                MsiSequenceA(db_handle, SequenceNameA(ies_a.as_ptr().cast()), 0),
                0
            );
            assert_eq!(
                MsiSequenceW(db_handle, SequenceNameW(dummy_w.as_ptr()), 0),
                1603
            );
            assert_eq!(
                MsiSequenceA(db_handle, SequenceNameA(dummy_a.as_ptr().cast()), 0),
                1603
            );
            assert_eq!(
                MsiSequenceW(
                    RawMsiHandle::from_raw(tx_handle),
                    SequenceNameW(ies_w.as_ptr()),
                    0
                ),
                0
            );
            assert_eq!(
                MsiSequenceA(
                    RawMsiHandle::from_raw(tx_handle),
                    SequenceNameA(ies_a.as_ptr().cast()),
                    0
                ),
                0
            );
        }
        assert!(crate::handles::close_handle(db_handle));
        assert_action_record_handle_errors(dummy_w, dummy_a);
    }

    /// Tests Win32 action dispatch, sequence execution, and product configuration/reinstall FFI exports.
    #[test]
    fn test_msi_action_stubs() {
        assert_action_null_and_invalid_string_errors();

        let dummy_w = [u16::from(b'A'), 0];
        let dummy_a = [i32::from(b'A'), 0];

        // SAFETY: Valid NUL-terminated UTF-16 and ASCII buffers passed to Win32 FFI functions.
        unsafe {
            assert_eq!(
                MsiDoActionW(RawMsiHandle::NULL, ActionNameW(dummy_w.as_ptr())),
                6
            );
            assert_eq!(
                MsiDoActionA(RawMsiHandle::NULL, ActionNameA(dummy_a.as_ptr().cast())),
                6
            );
            assert_eq!(
                MsiSequenceW(RawMsiHandle::NULL, SequenceNameW(dummy_w.as_ptr()), 0),
                6
            );
            assert_eq!(
                MsiSequenceA(
                    RawMsiHandle::NULL,
                    SequenceNameA(dummy_a.as_ptr().cast()),
                    0
                ),
                6
            );

            for state in [0, 2, 5] {
                assert_eq!(
                    MsiConfigureProductW(ProductCodeW(dummy_w.as_ptr()), InstallLevel(0), state),
                    0
                );
                assert_eq!(
                    MsiConfigureProductA(
                        ProductCodeA(dummy_a.as_ptr().cast()),
                        InstallLevel(0),
                        state
                    ),
                    0
                );
            }
            assert_eq!(
                MsiReinstallProductW(ProductCodeW(dummy_w.as_ptr()), ReinstallMode(0)),
                0
            );
            assert_eq!(
                MsiReinstallProductA(ProductCodeA(dummy_a.as_ptr().cast()), ReinstallMode(0)),
                0
            );
        }

        let handle =
            msi::execution::transaction::MultiPackageTransactionManager::begin_transaction("t")
                .map_or(0, |mgr| {
                    crate::handles::alloc_handle(crate::handles::MsiObject::Transaction(Box::new(
                        crate::types::MsiTransactionHandle { inner: mgr },
                    )))
                    .as_u32()
                });

        // SAFETY: Valid transaction handle and NUL-terminated strings passed to `MsiDoAction*` and `MsiSequence*`.
        unsafe {
            assert_eq!(
                MsiDoActionW(
                    RawMsiHandle::from_raw(handle),
                    ActionNameW(dummy_w.as_ptr())
                ),
                0
            );
            assert_eq!(
                MsiDoActionA(
                    RawMsiHandle::from_raw(handle),
                    ActionNameA(dummy_a.as_ptr().cast())
                ),
                0
            );
            assert_eq!(
                MsiSequenceW(
                    RawMsiHandle::from_raw(handle),
                    SequenceNameW(dummy_w.as_ptr()),
                    0
                ),
                1603
            );
            assert_eq!(
                MsiSequenceA(
                    RawMsiHandle::from_raw(handle),
                    SequenceNameA(dummy_a.as_ptr().cast()),
                    0
                ),
                1603
            );
        }

        assert_action_database_and_record_handles(handle, &dummy_w, &dummy_a);
        assert!(crate::handles::close_handle(RawMsiHandle::from_raw(handle)));
    }
}
