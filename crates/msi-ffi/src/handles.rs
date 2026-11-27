//! Global `MSIHANDLE` registry re-exports and FFI handle helpers.
//!
//! Bridges `msi-ffi` directly onto the unified workspace [`msi::execution::handles::HandleTable`]
//! so custom action handles (`hInstall`, `hDatabase`, `hRecord`) allocated inside `msi` are
//! natively valid across all `msi-ffi` Win32 `Msi*` and C exports without split-registry failures.

pub use msi::execution::handles::{
    alloc_handle as alloc_valid_handle, alloc_raw_handle, close_all_handles, close_handle,
    global_handle_table, with_handle, with_handle_mut, with_handle_mut_and_read, HandleTable,
    InstallSession, MsiHandle, MsiObject, RawMsiHandle, MSI_NULL_HANDLE,
};

/// Allocates a new handle in the shared [`HandleTable`] and returns its ABI-transparent [`RawMsiHandle`].
///
/// # Arguments
///
/// * `obj` - [`MsiObject`] payload to store in the shared handle table.
///
/// # Returns
///
/// Newly allocated non-null [`RawMsiHandle`] ready to return across C/Win32 FFI boundaries.
#[must_use]
pub fn alloc_handle(obj: MsiObject) -> RawMsiHandle {
    alloc_raw_handle(obj)
}

/// Mutates a [`msi::execution::handles::MsiViewHandle`] in place when `raw` refers to a `View` slot.
///
/// # Arguments
///
/// * `raw` - Raw `MSIHANDLE` expected to reference a `View` slot.
/// * `mutate` - Closure invoked with exclusive access to the [`msi::execution::handles::MsiViewHandle`].
///
/// # Returns
///
/// `true` if `raw` resolved to a `View` handle and `mutate` ran, `false` otherwise.
pub fn with_view_handle_mut<F>(raw: RawMsiHandle, mutate: F) -> bool
where
    F: FnOnce(&mut msi::execution::handles::MsiViewHandle),
{
    with_handle_mut(raw, |obj| obj.as_view_mut().map(mutate).is_some()).unwrap_or(false)
}

/// Mutates a [`msi::execution::handles::MsiRecordHandle`] in place when `raw` refers to a `Record` slot.
///
/// # Arguments
///
/// * `raw` - Raw `MSIHANDLE` expected to reference a `Record` slot.
/// * `mutate` - Closure invoked with exclusive access to the [`msi::execution::handles::MsiRecordHandle`].
///
/// # Returns
///
/// `true` if `raw` resolved to a `Record` handle and `mutate` ran, `false` otherwise.
pub fn with_record_handle_mut<F>(raw: RawMsiHandle, mutate: F) -> bool
where
    F: FnOnce(&mut msi::execution::handles::MsiRecordHandle),
{
    with_handle_mut(raw, |obj| obj.as_record_mut().map(mutate).is_some()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    //! Cross-crate handle interoperability tests between `msi` custom actions and `msi-ffi`.

    use super::*;
    use msi::database::tables::record::{FieldValue, Record};
    use msi::execution::handles::{MsiDatabaseHandle, MsiRecordHandle};
    use msi::wix::linker::LinkedDatabase;

    /// Reads a property from a [`MsiObject::Session`] handle, or returns `None` for non-session handles.
    ///
    /// # Arguments
    ///
    /// * `handle` - Valid [`MsiHandle`] to inspect.
    /// * `key` - Property name to look up in `session.context`.
    ///
    /// # Returns
    ///
    /// `Some(String)` if `handle` refers to a `Session` with `key` set, otherwise `None`.
    fn session_property(handle: MsiHandle, key: &str) -> Option<String> {
        with_handle(handle, |obj| {
            if let MsiObject::Session(s) = obj {
                s.context.get_property(key).map(str::to_owned)
            } else {
                None
            }
        })
        .flatten()
    }

    /// Reads the recorded message count from a [`MsiObject::Session`] handle, or `None` for non-session handles.
    ///
    /// # Arguments
    ///
    /// * `handle` - Valid [`MsiHandle`] to inspect.
    ///
    /// # Returns
    ///
    /// `Some(usize)` if `handle` refers to a `Session`, otherwise `None`.
    fn session_message_count(handle: MsiHandle) -> Option<usize> {
        with_handle(handle, |obj| {
            if let MsiObject::Session(s) = obj {
                Some(s.messages.len())
            } else {
                None
            }
        })
        .flatten()
    }

    /// Verifies that a custom action `InstallSession` handle allocated via `msi` can be
    /// queried, mutated, and closed directly through `msi-ffi` Win32 exports.
    #[test]
    fn test_cross_crate_custom_action_session_interop() {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            let mut db = LinkedDatabase::default();
            db.set_property_value("DB_ONLY_PROP", "FromDatabase");

            let mut session = InstallSession::default();
            session.context.set_property("CA_PROP", "FromCustomAction");
            session.database = Some(db);

            // Allocate session via `msi::execution::handles::alloc_handle` (`MsiHandle(NonZeroU32)`).
            let valid_session: MsiHandle =
                alloc_valid_handle(MsiObject::Session(Box::new(session)));
            let raw_session: RawMsiHandle = valid_session.to_raw();
            assert!(!raw_session.is_null());

            // Read `CA_PROP` and fallback `DB_ONLY_PROP` via `msi_ffi::win32::properties::MsiGetPropertyW`.
            let name_ca: Vec<u16> = "CA_PROP\0".encode_utf16().collect();
            let mut buf = [0u16; 64];
            let mut cch: u32 = 64;
            let rc_get = crate::win32::properties::MsiGetPropertyW(
                raw_session,
                name_ca.as_ptr(),
                buf.as_mut_ptr(),
                &raw mut cch,
            );
            assert_eq!(rc_get, crate::win32::ERROR_SUCCESS);
            assert_eq!(
                String::from_utf16_lossy(buf.get(..cch as usize).unwrap_or_default()),
                "FromCustomAction"
            );

            let name_db: Vec<u16> = "DB_ONLY_PROP\0".encode_utf16().collect();
            cch = 64;
            let rc_db = crate::win32::properties::MsiGetPropertyW(
                raw_session,
                name_db.as_ptr(),
                buf.as_mut_ptr(),
                &raw mut cch,
            );
            assert_eq!(rc_db, crate::win32::ERROR_SUCCESS);
            assert_eq!(
                String::from_utf16_lossy(buf.get(..cch as usize).unwrap_or_default()),
                "FromDatabase"
            );

            // Mutate property via `msi_ffi::win32::properties::MsiSetPropertyW` and verify in `msi`.
            let new_val: Vec<u16> = "MutatedViaFfi\0".encode_utf16().collect();
            let rc_set = crate::win32::properties::MsiSetPropertyW(
                raw_session,
                name_ca.as_ptr(),
                new_val.as_ptr(),
            );
            assert_eq!(rc_set, crate::win32::ERROR_SUCCESS);

            assert_eq!(
                session_property(valid_session, "CA_PROP").as_deref(),
                Some("MutatedViaFfi")
            );

            // Obtain active database via `msi_ffi::win32::transforms::MsiGetActiveDatabase` and open SQL view!
            let h_db = crate::win32::transforms::MsiGetActiveDatabase(raw_session);
            assert!(!h_db.is_null());
            assert_eq!(
                MsiHandle::new(h_db.as_u32())
                    .and_then(|valid_db| session_property(valid_db, "CA_PROP")),
                None
            );
            let sql: Vec<u16> = "SELECT `Value` FROM `Property` WHERE `Property` = 'CA_PROP'\0"
                .encode_utf16()
                .collect();
            let mut h_view = RawMsiHandle::NULL;
            let rc_view =
                crate::win32::database::MsiDatabaseOpenViewW(h_db, sql.as_ptr(), &raw mut h_view);
            assert_eq!(rc_view, crate::win32::ERROR_SUCCESS);
            assert!(!h_view.is_null());

            assert_eq!(
                crate::win32::MsiCloseHandle(h_view),
                crate::win32::ERROR_SUCCESS
            );
            assert_eq!(
                crate::win32::MsiCloseHandle(h_db),
                crate::win32::ERROR_SUCCESS
            );
            assert_eq!(
                crate::win32::MsiCloseHandle(raw_session),
                crate::win32::ERROR_SUCCESS
            );
        }
    }

    /// Verifies `MsiFormatRecordW`, `MsiDoActionW`, `MsiProcessMessage`, and database-less `InstallSession` handles.
    #[test]
    fn test_cross_crate_session_format_action_and_messages() {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            let mut session = InstallSession::default();
            session.context.set_property("CA_PROP", "MutatedViaFfi");
            session.database = Some(LinkedDatabase::default());
            let valid_session: MsiHandle =
                alloc_valid_handle(MsiObject::Session(Box::new(session)));
            let raw_session: RawMsiHandle = valid_session.to_raw();

            let h_fmt_rec = alloc_handle(MsiObject::Record(MsiRecordHandle {
                inner: Record::with_fields(vec![FieldValue::String("Val=[CA_PROP]".to_string())]),
            }));
            let mut fmt_buf = [0u16; 64];
            let mut fmt_cch: u32 = 64;
            assert_eq!(
                crate::win32::format::MsiFormatRecordW(
                    raw_session,
                    h_fmt_rec,
                    fmt_buf.as_mut_ptr(),
                    &raw mut fmt_cch,
                ),
                crate::win32::ERROR_SUCCESS
            );
            assert_eq!(
                String::from_utf16_lossy(fmt_buf.get(..fmt_cch as usize).unwrap_or_default()),
                "Val=MutatedViaFfi"
            );
            assert!(close_handle(h_fmt_rec));

            let cost_init: Vec<u16> = "CostInitialize\0".encode_utf16().collect();
            // SAFETY: Valid UTF-16 action name passed to `MsiDoActionW`.
            assert_eq!(
                {
                    crate::action::MsiDoActionW(
                        raw_session,
                        crate::action::ActionNameW(cost_init.as_ptr()),
                    )
                },
                crate::win32::ERROR_SUCCESS
            );

            let valid_rec = alloc_valid_handle(MsiObject::Record(MsiRecordHandle {
                inner: Record::with_fields(vec![FieldValue::String("HelloFromCA".to_string())]),
            }));
            let h_rec = valid_rec.to_raw();
            let h_standalone = alloc_handle(MsiObject::Database(MsiDatabaseHandle {
                inner: LinkedDatabase::default(),
                state: 0,
            }));
            assert_eq!(
                crate::win32::ui::MsiProcessMessage(raw_session, 0x0400_0000, h_rec),
                1
            );
            assert_eq!(
                crate::win32::ui::MsiProcessMessage(raw_session, 0x0400_0000, h_standalone),
                1
            );
            assert_eq!(session_message_count(valid_session), Some(2));
            assert_eq!(session_message_count(valid_rec), None);

            let h_dbless = alloc_handle(MsiObject::Session(Box::default()));
            let name_ca: Vec<u16> = "CA_PROP\0".encode_utf16().collect();
            let new_val: Vec<u16> = "Val\0".encode_utf16().collect();
            let mut buf = [0u16; 16];
            let mut cch: u32 = 16;
            assert_eq!(
                crate::win32::properties::MsiGetPropertyW(
                    h_dbless,
                    name_ca.as_ptr(),
                    buf.as_mut_ptr(),
                    &raw mut cch,
                ),
                crate::win32::ERROR_SUCCESS
            );
            assert_eq!(cch, 0);
            assert_eq!(
                crate::win32::properties::MsiSetPropertyW(
                    h_dbless,
                    name_ca.as_ptr(),
                    new_val.as_ptr(),
                ),
                crate::win32::ERROR_SUCCESS
            );
            // SAFETY: Valid UTF-16 action name passed to `MsiDoActionW`.
            assert_eq!(
                {
                    crate::action::MsiDoActionW(
                        h_dbless,
                        crate::action::ActionNameW(cost_init.as_ptr()),
                    )
                },
                crate::win32::ERROR_SUCCESS
            );

            assert!(close_handle(h_dbless));
            assert!(close_handle(h_rec));
            assert!(close_handle(h_standalone));
            assert!(close_handle(raw_session));
        }
    }

    /// Verifies `with_view_handle_mut` and `with_record_handle_mut` on matching, mismatched, and null handles.
    #[test]
    fn test_with_view_and_record_handle_mut() {
        let h_view = alloc_handle(MsiObject::View(msi::execution::handles::MsiViewHandle {
            database_handle: RawMsiHandle::NULL,
            query: String::new(),
            fetched_records: std::collections::VecDeque::new(),
            last_error_column: None,
        }));
        let h_rec = alloc_handle(MsiObject::Record(MsiRecordHandle {
            inner: Record::with_fields(vec![FieldValue::Short(1)]),
        }));

        let touch_view = |v: &mut msi::execution::handles::MsiViewHandle| v.fetched_records.clear();
        assert!(with_view_handle_mut(h_view, touch_view));
        assert!(!with_view_handle_mut(h_rec, touch_view));

        let touch_rec = |r: &mut MsiRecordHandle| {
            r.inner.set(0, FieldValue::Short(7));
        };
        assert!(with_record_handle_mut(h_rec, touch_rec));
        assert!(!with_record_handle_mut(RawMsiHandle::NULL, touch_rec));

        assert!(close_handle(h_view));
        assert!(close_handle(h_rec));
    }
}
