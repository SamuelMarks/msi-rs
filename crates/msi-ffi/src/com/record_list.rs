//! `WindowsInstaller.RecordList` COM Automation Class (`{000C1096-0000-0000-C000-000000000046}`).

use crate::com::dispatch::DISPATCH_PROPERTYPUT;
use crate::com::record::RecordCOM;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::{IDispatch, DISPID, DISP_E_BADINDEX, DISP_E_MEMBERNOTFOUND, GUID, HRESULT};
use msi::database::tables::record::Record;
use std::sync::{Mutex, PoisonError};

/// Live COM automation collection representing `WindowsInstaller.RecordList`.
#[repr(C)]
#[derive(Debug)]
pub struct RecordListCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Ordered collection of [`Record`] entries (`0`-based in `RecordList.Item(index)`).
    pub records: Mutex<Vec<Record>>,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`RecordListCOM`].
    pub static RECORD_LIST_VTBL;
}

impl RecordListCOM {
    /// Official `IID_RecordList` (`{000C1096-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x000c_1096,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Per-interface `(name, DISPID)` lookup table for `RecordList`.
    const DISPID_TABLE: &[(&str, DISPID)] = &[("Item", 0), ("Count", 1), ("_NewEnum", -4)];

    /// Constructs a [`RecordListCOM`] wrapping `records`.
    ///
    /// # Arguments
    ///
    /// * `records` - Initial vector of [`Record`] objects.
    ///
    /// # Returns
    ///
    /// Newly initialized [`RecordListCOM`].
    #[must_use]
    pub fn from_records(records: Vec<Record>) -> Self {
        Self {
            header: ComDispatchHeader::new(&raw const RECORD_LIST_VTBL, ComClassKind::RecordList),
            records: Mutex::new(records),
        }
    }

    /// Allocates a heap-backed [`RecordListCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Arguments
    ///
    /// * `records` - Initial vector of [`Record`] objects.
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch(records: Vec<Record>) -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::from_records(records))).cast::<IDispatch>()
    }

    /// Resolves a `RecordList` member name to its official `DISPID`.
    ///
    /// # Arguments
    ///
    /// * `name` - Member name.
    ///
    /// # Returns
    ///
    /// `Some(DISPID)` (`0` = `Item`, `1` = `Count`, `-4` = `_NewEnum`) or `None`.
    #[must_use]
    pub fn disp_id_of_name(name: &str) -> Option<DISPID> {
        lookup_dispid_table(Self::DISPID_TABLE, name)
    }

    /// Invokes a resolved `DISPID` member on this [`RecordListCOM`] instance.
    ///
    /// # Arguments
    ///
    /// * `disp_id` - Per-interface `DISPID`.
    /// * `flags` - `DISPATCH_*` invocation flags.
    /// * `args` - Positional arguments in left-to-right order.
    ///
    /// # Returns
    ///
    /// `Ok(VARIANT)` (`VT_DISPATCH` for `Item`, `VT_I4` for `Count`) or `DISP_E_*`.
    ///
    /// # Errors
    ///
    /// Returns `DISP_E_BADINDEX` or `DISP_E_MEMBERNOTFOUND`.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        if (flags & DISPATCH_PROPERTYPUT) != 0 {
            return Err(DISP_E_MEMBERNOTFOUND);
        }
        let guard = self.records.lock().unwrap_or_else(PoisonError::into_inner);
        match disp_id {
            0 => {
                let idx = args
                    .first()
                    .and_then(ComArg::as_i32)
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or(DISP_E_BADINDEX)?;
                let rec = guard.get(idx).cloned().ok_or(DISP_E_BADINDEX)?;
                Ok(VARIANT::new_dispatch(RecordCOM::new_dispatch(rec)))
            }
            1 => Ok(VARIANT::new_i4(i32::try_from(guard.len()).unwrap_or(0))),
            _ => Err(DISP_E_MEMBERNOTFOUND),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::dispatch::DISPATCH_PROPERTYGET;
    use msi::database::tables::record::FieldValue;

    /// Verifies `RecordListCOM` `Item` and `Count` dispatch and error paths.
    #[test]
    fn test_record_list_com() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let r = Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::String("Row1".to_string()),
        ]);
        let list = RecordListCOM::from_records(vec![r]);
        assert_eq!(RecordListCOM::disp_id_of_name("Item"), Some(0));
        assert_eq!(RecordListCOM::disp_id_of_name("_NewEnum"), Some(-4));
        assert_eq!(RecordListCOM::disp_id_of_name("FieldCount"), None);

        assert_eq!(
            list.invoke_member(1, DISPATCH_PROPERTYGET, &[])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(1)
        );
        let mut item_v = list
            .invoke_member(0, DISPATCH_PROPERTYGET, &[ComArg::Int(0)])
            .unwrap_or(VARIANT::new_empty());
        assert!(item_v.as_dispatch().is_some_and(|p| !p.is_null()));
        // SAFETY: `item_v` owns a freshly allocated `RecordCOM` dispatch pointer.
        unsafe {
            item_v.clear();
        }
        assert_eq!(
            list.invoke_member(0, DISPATCH_PROPERTYGET, &[ComArg::Int(-1)]),
            Err(DISP_E_BADINDEX)
        );
        assert_eq!(
            list.invoke_member(0, DISPATCH_PROPERTYGET, &[ComArg::Int(5)]),
            Err(DISP_E_BADINDEX)
        );
        assert_eq!(
            list.invoke_member(99, DISPATCH_PROPERTYGET, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
        assert_eq!(
            list.invoke_member(1, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
    }
}
