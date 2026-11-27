//! `WindowsInstaller.Record` COM Automation Class (`{000C1093-0000-0000-C000-000000000046}`).

use crate::com::dispatch::DISPATCH_PROPERTYPUT;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::{
    IDispatch, DISPID, DISP_E_BADINDEX, DISP_E_BADPARAMCOUNT, DISP_E_MEMBERNOTFOUND, GUID, HRESULT,
};
use msi::database::tables::record::{FieldValue, Record};
use std::sync::{Mutex, PoisonError};

/// `MSI_NULL_INTEGER` (`0x8000_0000` as `i32`).
const MSI_NULL_INTEGER_32: i32 = i32::MIN;

/// Live COM automation instance representing `WindowsInstaller.Record`.
#[repr(C)]
#[derive(Debug)]
pub struct RecordCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Synchronized underlying [`Record`] (index `0` is format template, `1..=N` are fields).
    pub inner: Mutex<Record>,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`RecordCOM`].
    pub static RECORD_VTBL;
}

impl RecordCOM {
    /// Official `IID_Record` (`{000C1093-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x000c_1093,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Per-interface `(name, DISPID)` lookup table for `Record`.
    const DISPID_TABLE: &[(&str, DISPID)] = &[
        ("FieldCount", 0),
        ("StringData", 1),
        ("IntegerData", 2),
        ("DataSize", 5),
        ("IsNull", 6),
        ("ClearData", 7),
        ("FormatText", 8),
    ];

    /// Constructs a [`RecordCOM`] wrapping an existing [`Record`].
    ///
    /// # Arguments
    ///
    /// * `record` - Initial [`Record`] storage.
    ///
    /// # Returns
    ///
    /// Newly initialized [`RecordCOM`].
    #[must_use]
    pub fn from_record(record: Record) -> Self {
        Self {
            header: ComDispatchHeader::new(&raw const RECORD_VTBL, ComClassKind::Record),
            inner: Mutex::new(record),
        }
    }

    /// Allocates a heap-backed [`RecordCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Arguments
    ///
    /// * `record` - Initial [`Record`] storage.
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch(record: Record) -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::from_record(record))).cast::<IDispatch>()
    }

    /// Clones a snapshot of the inner [`Record`].
    ///
    /// # Returns
    ///
    /// Cloned [`Record`] value.
    #[must_use]
    pub fn snapshot(&self) -> Record {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Resolves a `Record` member name (case-insensitively) to its official `DISPID`.
    ///
    /// # Arguments
    ///
    /// * `name` - Member method or property name.
    ///
    /// # Returns
    ///
    /// `Some(DISPID)` if defined on `Record`, or `None` otherwise.
    #[must_use]
    pub fn disp_id_of_name(name: &str) -> Option<DISPID> {
        lookup_dispid_table(Self::DISPID_TABLE, name)
    }

    /// Computes `Record.DataSize(field)` in bytes for `idx`.
    fn field_data_size(rec: &Record, idx: usize) -> i32 {
        rec.get_stream_bytes(idx).map_or_else(
            || match rec.get(idx) {
                Some(FieldValue::String(s)) => i32::try_from(s.len()).unwrap_or(0),
                Some(FieldValue::Short(_)) => 2,
                Some(FieldValue::Long(_)) => 4,
                _ => 0,
            },
            |bytes| i32::try_from(bytes.len()).unwrap_or(0),
        )
    }

    /// Parses the 0-based or 1-based field index argument at `args[0]`.
    fn parse_field_index(args: &[ComArg]) -> Result<usize, HRESULT> {
        args.first()
            .and_then(ComArg::as_i32)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(DISP_E_BADINDEX)
    }

    /// Invokes a member on this [`RecordCOM`] instance.
    ///
    /// # Arguments
    ///
    /// * `disp_id` - Per-interface `DISPID`.
    /// * `flags` - `DISPATCH_*` invocation flags.
    /// * `args` - Positional arguments in natural left-to-right order.
    ///
    /// # Returns
    ///
    /// `Ok(VARIANT)` on success, or a negative `DISP_E_*` `HRESULT` on error.
    ///
    /// # Errors
    ///
    /// Returns `DISP_E_BADPARAMCOUNT`, `DISP_E_BADINDEX`, or `DISP_E_MEMBERNOTFOUND`.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        let mut rec = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let is_put = (flags & DISPATCH_PROPERTYPUT) != 0;
        if is_put && !matches!(disp_id, 1 | 2) {
            return Err(DISP_E_MEMBERNOTFOUND);
        }

        match disp_id {
            0 => {
                let count = rec.len().saturating_sub(1);
                Ok(VARIANT::new_i4(i32::try_from(count).unwrap_or(0)))
            }
            1 => {
                let idx = Self::parse_field_index(args)?;
                if is_put {
                    let val_str = args
                        .get(1)
                        .and_then(ComArg::as_string)
                        .ok_or(DISP_E_BADPARAMCOUNT)?;
                    while rec.len() <= idx {
                        rec.push(FieldValue::Null);
                    }
                    let fv = if val_str.is_empty() {
                        FieldValue::Null
                    } else {
                        FieldValue::String(val_str)
                    };
                    rec.set(idx, fv);
                    Ok(VARIANT::new_empty())
                } else {
                    let s = match rec.get(idx) {
                        Some(FieldValue::String(v)) => v.clone(),
                        Some(FieldValue::Short(n)) => n.to_string(),
                        Some(FieldValue::Long(n)) => n.to_string(),
                        _ => String::new(),
                    };
                    Ok(VARIANT::new_bstr(&s))
                }
            }
            2 => {
                let idx = Self::parse_field_index(args)?;
                if is_put {
                    let val_int = args
                        .get(1)
                        .and_then(ComArg::as_i32)
                        .ok_or(DISP_E_BADPARAMCOUNT)?;
                    while rec.len() <= idx {
                        rec.push(FieldValue::Null);
                    }
                    let fv = if val_int == MSI_NULL_INTEGER_32 {
                        FieldValue::Null
                    } else {
                        FieldValue::Long(val_int)
                    };
                    rec.set(idx, fv);
                    Ok(VARIANT::new_empty())
                } else {
                    let n = match rec.get(idx) {
                        Some(FieldValue::Short(v)) => i32::from(*v),
                        Some(FieldValue::Long(v)) => *v,
                        _ => MSI_NULL_INTEGER_32,
                    };
                    Ok(VARIANT::new_i4(n))
                }
            }
            5 => Ok(VARIANT::new_i4(Self::field_data_size(
                &rec,
                Self::parse_field_index(args)?,
            ))),
            6 => {
                let idx = Self::parse_field_index(args)?;
                let is_null = matches!(rec.get(idx), None | Some(FieldValue::Null));
                Ok(VARIANT::new_bool(is_null))
            }
            7 => {
                let len = rec.len();
                *rec = Record::with_fields(vec![FieldValue::Null; len]);
                Ok(VARIANT::new_empty())
            }
            8 => {
                let tmpl = match rec.get(0) {
                    Some(FieldValue::String(s)) => s.clone(),
                    _ => String::new(),
                };
                let ctx = msi::execution::FormatContext::default();
                let formatted =
                    msi::execution::format_record(&tmpl, &rec, &ctx).unwrap_or_default();
                Ok(VARIANT::new_bstr(&formatted))
            }
            _ => Err(DISP_E_MEMBERNOTFOUND),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::dispatch::{DISPATCH_METHOD, DISPATCH_PROPERTYGET};
    use crate::com::variant::decode_bstr;
    use std::ptr;

    /// Verifies `RecordCOM` string/integer/stream getters, mutations, and formatting.
    #[test]
    fn test_record_com_fields_and_formatting() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut init = Record::with_fields(vec![
            FieldValue::String("Val=[1]".to_string()),
            FieldValue::Short(12),
            FieldValue::Long(99),
            FieldValue::Null,
        ]);
        init.set_stream_bytes(3, vec![10, 20, 30]);
        let rec = RecordCOM::from_record(init);

        assert_eq!(RecordCOM::disp_id_of_name("FieldCount"), Some(0));
        assert_eq!(RecordCOM::disp_id_of_name("OpenPackage"), None);
        assert_eq!(
            rec.invoke_member(0, 0, &[]).ok().and_then(|v| v.as_i4()),
            Some(3)
        );

        // StringData get on Short, Long, Null; IntegerData get on Short, Long, Null.
        for idx in [0, 1, 2, 3] {
            let mut sv = rec
                .invoke_member(1, DISPATCH_PROPERTYGET, &[ComArg::Int(idx)])
                .unwrap_or(VARIANT::new_empty());
            // SAFETY: `sv` owns a valid `BSTR`.
            unsafe {
                sv.clear();
            }
            assert!(rec
                .invoke_member(2, DISPATCH_PROPERTYGET, &[ComArg::Int(idx)])
                .is_ok());
            assert!(rec
                .invoke_member(5, DISPATCH_METHOD, &[ComArg::Int(idx)])
                .is_ok());
        }
        assert_eq!(
            rec.invoke_member(5, DISPATCH_METHOD, &[ComArg::Int(9)])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(0)
        );

        // Put StringData (resizing + empty -> Null) & IntegerData (resizing + MSI_NULL_INTEGER_32)
        assert!(rec
            .invoke_member(
                1,
                DISPATCH_PROPERTYPUT,
                &[ComArg::Int(5), ComArg::Str("Resized".to_string())]
            )
            .is_ok());
        assert!(rec
            .invoke_member(
                1,
                DISPATCH_PROPERTYPUT,
                &[ComArg::Int(5), ComArg::Str(String::new())]
            )
            .is_ok());
        assert!(rec
            .invoke_member(2, DISPATCH_PROPERTYPUT, &[ComArg::Int(7), ComArg::Int(777)])
            .is_ok());
        assert!(rec
            .invoke_member(
                2,
                DISPATCH_PROPERTYPUT,
                &[ComArg::Int(7), ComArg::Int(i64::from(MSI_NULL_INTEGER_32))]
            )
            .is_ok());
        assert_eq!(
            rec.invoke_member(6, DISPATCH_PROPERTYGET, &[ComArg::Int(7)])
                .ok()
                .and_then(|v| v.as_bool()),
            Some(true)
        );

        // FormatText with non-null template, then ClearData, then FormatText with Null template.
        let mut fmt1 = rec
            .invoke_member(8, DISPATCH_METHOD, &[])
            .unwrap_or(VARIANT::new_empty());
        assert!(rec.invoke_member(7, DISPATCH_METHOD, &[]).is_ok());
        let mut fmt2 = rec
            .invoke_member(8, DISPATCH_METHOD, &[])
            .unwrap_or(VARIANT::new_empty());
        // SAFETY: `fmt1` and `fmt2` own freshly allocated `BSTR`s.
        unsafe {
            assert_eq!(
                decode_bstr(fmt1.as_bstr().unwrap_or(ptr::null_mut())),
                "Val=12"
            );
            assert_eq!(decode_bstr(fmt2.as_bstr().unwrap_or(ptr::null_mut())), "");
            fmt1.clear();
            fmt2.clear();
        }
        assert_eq!(rec.snapshot().len(), 8);
    }

    /// Verifies `RecordCOM` error branches for invalid indices, missing params, and read-only members.
    #[test]
    fn test_record_com_errors() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let rec = RecordCOM::from_record(Record::with_fields(vec![FieldValue::Null]));
        assert_eq!(
            rec.invoke_member(0, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
        assert_eq!(
            rec.invoke_member(1, DISPATCH_PROPERTYGET, &[ComArg::Int(-1)]),
            Err(DISP_E_BADINDEX)
        );
        assert_eq!(
            rec.invoke_member(1, DISPATCH_PROPERTYPUT, &[ComArg::Int(1)]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            rec.invoke_member(2, DISPATCH_PROPERTYPUT, &[ComArg::Int(1)]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            rec.invoke_member(5, DISPATCH_PROPERTYPUT, &[ComArg::Int(1)]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
        assert_eq!(
            rec.invoke_member(99, DISPATCH_METHOD, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
    }
}
