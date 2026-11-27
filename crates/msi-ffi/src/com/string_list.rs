//! `WindowsInstaller.StringList` COM Automation Class (`{000C1095-0000-0000-C000-000000000046}`).

use crate::com::dispatch::DISPATCH_PROPERTYPUT;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::{IDispatch, DISPID, DISP_E_BADINDEX, DISP_E_MEMBERNOTFOUND, GUID, HRESULT};
use std::sync::{Mutex, PoisonError};

/// Live COM automation collection representing `WindowsInstaller.StringList`.
#[repr(C)]
#[derive(Debug)]
pub struct StringListCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Ordered collection of strings (`0`-based in `StringList.Item(index)`).
    pub items: Mutex<Vec<String>>,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`StringListCOM`].
    pub static STRING_LIST_VTBL;
}

impl StringListCOM {
    /// Official `IID_StringList` (`{000C1095-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x000c_1095,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Per-interface `(name, DISPID)` lookup table for `StringList`.
    const DISPID_TABLE: &[(&str, DISPID)] = &[("Item", 0), ("Count", 1), ("_NewEnum", -4)];

    /// Constructs a [`StringListCOM`] wrapping `items`.
    ///
    /// # Arguments
    ///
    /// * `items` - Initial string vector.
    ///
    /// # Returns
    ///
    /// Newly initialized [`StringListCOM`].
    #[must_use]
    pub fn from_items(items: Vec<String>) -> Self {
        Self {
            header: ComDispatchHeader::new(&raw const STRING_LIST_VTBL, ComClassKind::StringList),
            items: Mutex::new(items),
        }
    }

    /// Allocates a heap-backed [`StringListCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Arguments
    ///
    /// * `items` - Initial string vector.
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch(items: Vec<String>) -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::from_items(items))).cast::<IDispatch>()
    }

    /// Resolves a `StringList` member name to its official `DISPID`.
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

    /// Invokes a resolved `DISPID` member on this [`StringListCOM`] instance.
    ///
    /// # Arguments
    ///
    /// * `disp_id` - Per-interface `DISPID`.
    /// * `flags` - `DISPATCH_*` invocation flags.
    /// * `args` - Positional arguments in left-to-right order.
    ///
    /// # Returns
    ///
    /// `Ok(VARIANT)` on success, or a negative `DISP_E_*` `HRESULT`.
    ///
    /// # Errors
    ///
    /// Returns `DISP_E_BADINDEX` on out-of-range index or `DISP_E_MEMBERNOTFOUND` on invalid `DISPID`/flags.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        if (flags & DISPATCH_PROPERTYPUT) != 0 {
            return Err(DISP_E_MEMBERNOTFOUND);
        }
        let guard = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        match disp_id {
            0 => {
                let idx = args
                    .first()
                    .and_then(ComArg::as_i32)
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or(DISP_E_BADINDEX)?;
                let item = guard.get(idx).ok_or(DISP_E_BADINDEX)?;
                Ok(VARIANT::new_bstr(item))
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
    use crate::com::variant::decode_bstr;

    /// Verifies `StringListCOM` `Item` and `Count` dispatch and error paths.
    #[test]
    fn test_string_list_com() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let list = StringListCOM::from_items(vec!["First".to_string(), "Second".to_string()]);
        assert_eq!(StringListCOM::disp_id_of_name("Count"), Some(1));
        assert_eq!(StringListCOM::disp_id_of_name("_NewEnum"), Some(-4));
        assert_eq!(StringListCOM::disp_id_of_name("OpenPackage"), None);

        assert_eq!(
            list.invoke_member(1, DISPATCH_PROPERTYGET, &[])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(2)
        );
        let mut v0 = list
            .invoke_member(0, DISPATCH_PROPERTYGET, &[ComArg::Int(1)])
            .unwrap_or(VARIANT::new_empty());
        // SAFETY: `v0` owns a valid `BSTR`.
        unsafe {
            assert_eq!(
                decode_bstr(v0.as_bstr().unwrap_or(std::ptr::null_mut())),
                "Second"
            );
            v0.clear();
        }
        assert_eq!(
            list.invoke_member(0, DISPATCH_PROPERTYGET, &[ComArg::Int(-1)]),
            Err(DISP_E_BADINDEX)
        );
        assert_eq!(
            list.invoke_member(0, DISPATCH_PROPERTYGET, &[ComArg::Int(9)]),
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
