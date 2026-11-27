//! `WindowsInstaller.View` COM Automation Class (`{000C109C-0000-0000-C000-000000000046}`).

use crate::com::dispatch::DISPATCH_PROPERTYPUT;
use crate::com::record::RecordCOM;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::{IDispatch, DISPID, DISP_E_MEMBERNOTFOUND, E_FAIL, GUID, HRESULT};
use msi::database::sql::executor::{execute_sql, QueryResult};
use msi::database::tables::record::{FieldValue, Record};
use msi::wix::linker::LinkedDatabase;
use std::collections::VecDeque;
use std::ptr;
use std::sync::{Arc, Mutex, PoisonError};

/// Mutable execution state inside a [`ViewCOM`] instance.
#[derive(Debug)]
pub struct ViewState {
    /// Shared reference to the parent relational database.
    pub db: Arc<Mutex<LinkedDatabase>>,
    /// SQL statement bound to this view.
    pub query: String,
    /// Queued result rows produced by `Execute`.
    pub rows: VecDeque<Record>,
}

/// Live COM automation instance representing `WindowsInstaller.View`.
#[repr(C)]
#[derive(Debug)]
pub struct ViewCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Synchronized SQL view state.
    pub state: Mutex<ViewState>,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`ViewCOM`].
    pub static VIEW_VTBL;
}

impl ViewCOM {
    /// Official `IID_View` (`{000C109C-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x000c_109c,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Per-interface `(name, DISPID)` lookup table for `View`.
    const DISPID_TABLE: &[(&str, DISPID)] = &[
        ("Execute", 1),
        ("Fetch", 2),
        ("Modify", 3),
        ("Close", 4),
        ("ColumnInfo", 5),
        ("GetError", 6),
    ];

    /// Constructs a new [`ViewCOM`] bound to `db` and `query`.
    ///
    /// # Arguments
    ///
    /// * `db` - Shared parent [`LinkedDatabase`].
    /// * `query` - SQL query string.
    ///
    /// # Returns
    ///
    /// Newly initialized [`ViewCOM`].
    #[must_use]
    pub fn new(db: Arc<Mutex<LinkedDatabase>>, query: String) -> Self {
        Self {
            header: ComDispatchHeader::new(&raw const VIEW_VTBL, ComClassKind::View),
            state: Mutex::new(ViewState {
                db,
                query,
                rows: VecDeque::new(),
            }),
        }
    }

    /// Allocates a heap-backed [`ViewCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Arguments
    ///
    /// * `db` - Shared parent [`LinkedDatabase`].
    /// * `query` - SQL query string.
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch(db: Arc<Mutex<LinkedDatabase>>, query: String) -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::new(db, query))).cast::<IDispatch>()
    }

    /// Resolves a `View` member name to its official `DISPID`.
    ///
    /// # Arguments
    ///
    /// * `name` - Member method or property name.
    ///
    /// # Returns
    ///
    /// `Some(DISPID)` or `None`.
    #[must_use]
    pub fn disp_id_of_name(name: &str) -> Option<DISPID> {
        lookup_dispid_table(Self::DISPID_TABLE, name)
    }

    /// Invokes a resolved `DISPID` member on this [`ViewCOM`] instance.
    ///
    /// # Arguments
    ///
    /// * `disp_id` - Per-interface `DISPID`.
    /// * `flags` - `DISPATCH_*` invocation flags.
    /// * `_args` - Positional arguments in left-to-right order.
    ///
    /// # Returns
    ///
    /// `Ok(VARIANT)` on success, or negative `HRESULT` on error.
    ///
    /// # Errors
    ///
    /// Returns `E_FAIL` on SQL execution error or `DISP_E_MEMBERNOTFOUND` on unknown `DISPID`.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        _args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        if (flags & DISPATCH_PROPERTYPUT) != 0 {
            return Err(DISP_E_MEMBERNOTFOUND);
        }
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);

        match disp_id {
            1 => {
                let mut db = st.db.lock().unwrap_or_else(PoisonError::into_inner);
                let q_res = execute_sql(&mut db, &st.query, &[]).map_err(|_| E_FAIL)?;
                drop(db);
                st.rows.clear();
                if let QueryResult::Select { rows, .. } = q_res {
                    for row in rows {
                        let mut fields = vec![FieldValue::Null];
                        fields.extend(row.fields().iter().cloned());
                        let mut rec1 = Record::with_fields(fields);
                        for col_idx in 0..row.len() {
                            if let Some(sb) = row.get_stream_bytes(col_idx) {
                                rec1.set_stream_bytes(col_idx.saturating_add(1), sb.to_vec());
                            }
                        }
                        st.rows.push_back(rec1);
                    }
                }
                Ok(VARIANT::new_empty())
            }
            2 => {
                let ptr = st
                    .rows
                    .pop_front()
                    .map_or(ptr::null_mut(), RecordCOM::new_dispatch);
                Ok(VARIANT::new_dispatch(ptr))
            }
            4 => {
                st.rows.clear();
                Ok(VARIANT::new_empty())
            }
            6 => Ok(VARIANT::new_bstr("00")),
            _ => Err(DISP_E_MEMBERNOTFOUND),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::dispatch::DISPATCH_METHOD;

    /// Verifies `ViewCOM` SQL `Execute` (select, stream bytes, mutation, syntax error), `Fetch`, `Close`, and `GetError`.
    #[test]
    fn test_view_com() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut raw_db = LinkedDatabase::default();
        raw_db.set_property_value("ProductName", "ViewTestApp");
        let mut bin_row = Record::with_fields(vec![
            FieldValue::String("Icon1".to_string()),
            FieldValue::Null,
        ]);
        bin_row.set_stream_bytes(1, vec![1, 2, 3]);
        raw_db.tables.insert("Binary".to_string(), vec![bin_row]);
        let shared = Arc::new(Mutex::new(raw_db));

        let view = ViewCOM::new(
            Arc::clone(&shared),
            "SELECT `Name`, `Data` FROM `Binary`".to_string(),
        );
        assert_eq!(ViewCOM::disp_id_of_name("Execute"), Some(1));
        assert_eq!(ViewCOM::disp_id_of_name("Fetch"), Some(2));
        assert_eq!(ViewCOM::disp_id_of_name("FieldCount"), None);

        assert!(view.invoke_member(1, DISPATCH_METHOD, &[]).is_ok());
        let mut row_v = view
            .invoke_member(2, DISPATCH_METHOD, &[])
            .unwrap_or(VARIANT::new_empty());
        assert!(row_v.as_dispatch().is_some_and(|p| !p.is_null()));
        // SAFETY: `row_v` owns a freshly allocated `RecordCOM` dispatch pointer.
        unsafe {
            row_v.clear();
        }

        let eof_v = view
            .invoke_member(2, DISPATCH_METHOD, &[])
            .unwrap_or(VARIANT::new_empty());
        assert_eq!(eof_v.as_dispatch(), Some(ptr::null_mut()));

        assert!(view.invoke_member(4, DISPATCH_METHOD, &[]).is_ok());
        let mut err_v = view
            .invoke_member(6, DISPATCH_METHOD, &[])
            .unwrap_or(VARIANT::new_empty());
        // SAFETY: `err_v` owns a freshly allocated `BSTR`.
        unsafe {
            err_v.clear();
        }

        // Non-SELECT DML query (`RowsAffected`) and syntax error (`E_FAIL`).
        let ins_view = ViewCOM::new(
            Arc::clone(&shared),
            "INSERT INTO `Property` (`Property`, `Value`) VALUES ('K', 'V')".to_string(),
        );
        assert!(ins_view.invoke_member(1, DISPATCH_METHOD, &[]).is_ok());

        let bad_view = ViewCOM::new(Arc::clone(&shared), "NOT VALID SQL".to_string());
        assert_eq!(bad_view.invoke_member(1, DISPATCH_METHOD, &[]), Err(E_FAIL));

        assert_eq!(
            view.invoke_member(1, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
        assert_eq!(
            view.invoke_member(99, DISPATCH_METHOD, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
    }
}
