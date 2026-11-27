//! `WindowsInstaller.FeatureInfo` COM Automation Class (`{000C109F-0000-0000-C000-000000000046}`).

use crate::com::dispatch::DISPATCH_PROPERTYPUT;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::{IDispatch, DISPID, DISP_E_BADPARAMCOUNT, DISP_E_MEMBERNOTFOUND, GUID, HRESULT};
use std::sync::{Mutex, PoisonError};

/// Mutable state stored inside a [`FeatureInfoCOM`] instance.
#[derive(Debug, Default, Clone)]
pub struct FeatureInfoState {
    /// Localized display title of the feature.
    pub title: String,
    /// Localized help description of the feature.
    pub description: String,
    /// `INSTALLFEATUREATTRIBUTE_*` bitmask (`Attributes`).
    pub attributes: i32,
}

/// Live COM automation instance representing `WindowsInstaller.FeatureInfo`.
#[repr(C)]
#[derive(Debug)]
pub struct FeatureInfoCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Synchronized feature metadata state.
    pub state: Mutex<FeatureInfoState>,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`FeatureInfoCOM`].
    pub static FEATURE_INFO_VTBL;
}

impl FeatureInfoCOM {
    /// Official `IID_FeatureInfo` (`{000C109F-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x000c_109f,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Per-interface `(name, DISPID)` lookup table for `FeatureInfo`.
    const DISPID_TABLE: &[(&str, DISPID)] = &[("Title", 1), ("Description", 2), ("Attributes", 3)];

    /// Constructs a [`FeatureInfoCOM`] from explicit metadata values.
    ///
    /// # Arguments
    ///
    /// * `title` - Feature title.
    /// * `description` - Feature description.
    /// * `attributes` - Feature attributes bitmask.
    ///
    /// # Returns
    ///
    /// Newly initialized [`FeatureInfoCOM`].
    #[must_use]
    pub fn new(title: String, description: String, attributes: i32) -> Self {
        Self {
            header: ComDispatchHeader::new(&raw const FEATURE_INFO_VTBL, ComClassKind::FeatureInfo),
            state: Mutex::new(FeatureInfoState {
                title,
                description,
                attributes,
            }),
        }
    }

    /// Allocates a heap-backed [`FeatureInfoCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Arguments
    ///
    /// * `title` - Feature title.
    /// * `description` - Feature description.
    /// * `attributes` - Feature attributes bitmask.
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch(title: String, description: String, attributes: i32) -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::new(title, description, attributes))).cast::<IDispatch>()
    }

    /// Resolves a `FeatureInfo` member name to its official `DISPID`.
    ///
    /// # Arguments
    ///
    /// * `name` - Member property name (`Title`, `Description`, `Attributes`).
    ///
    /// # Returns
    ///
    /// `Some(DISPID)` or `None`.
    #[must_use]
    pub fn disp_id_of_name(name: &str) -> Option<DISPID> {
        lookup_dispid_table(Self::DISPID_TABLE, name)
    }

    /// Invokes a resolved `DISPID` property get/put on this [`FeatureInfoCOM`] instance.
    ///
    /// # Arguments
    ///
    /// * `disp_id` - Per-interface `DISPID`.
    /// * `flags` - `DISPATCH_*` invocation flags.
    /// * `args` - Positional arguments in left-to-right order.
    ///
    /// # Returns
    ///
    /// `Ok(VARIANT)` on success, or `DISP_E_*` on error.
    ///
    /// # Errors
    ///
    /// Returns `DISP_E_BADPARAMCOUNT` or `DISP_E_MEMBERNOTFOUND`.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let is_put = (flags & DISPATCH_PROPERTYPUT) != 0;

        match disp_id {
            1 if is_put => {
                st.title = args
                    .first()
                    .and_then(ComArg::as_string)
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                Ok(VARIANT::new_empty())
            }
            1 => Ok(VARIANT::new_bstr(&st.title)),
            2 if is_put => {
                st.description = args
                    .first()
                    .and_then(ComArg::as_string)
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                Ok(VARIANT::new_empty())
            }
            2 => Ok(VARIANT::new_bstr(&st.description)),
            3 if is_put => {
                st.attributes = args
                    .first()
                    .and_then(ComArg::as_i32)
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                Ok(VARIANT::new_empty())
            }
            3 => Ok(VARIANT::new_i4(st.attributes)),
            _ => Err(DISP_E_MEMBERNOTFOUND),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::dispatch::DISPATCH_PROPERTYGET;
    use crate::com::variant::decode_bstr;

    /// Verifies `FeatureInfoCOM` get/put property access and error branches.
    #[test]
    fn test_feature_info_com() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let info = FeatureInfoCOM::new("Core".to_string(), "Core Runtime".to_string(), 8);
        assert_eq!(FeatureInfoCOM::disp_id_of_name("Title"), Some(1));
        assert_eq!(FeatureInfoCOM::disp_id_of_name("Description"), Some(2));
        assert_eq!(FeatureInfoCOM::disp_id_of_name("Attributes"), Some(3));
        assert_eq!(FeatureInfoCOM::disp_id_of_name("Unknown"), None);

        assert_eq!(
            info.invoke_member(1, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            info.invoke_member(2, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            info.invoke_member(3, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_BADPARAMCOUNT)
        );

        assert!(info
            .invoke_member(
                1,
                DISPATCH_PROPERTYPUT,
                &[ComArg::Str("Updated".to_string())]
            )
            .is_ok());
        assert!(info
            .invoke_member(2, DISPATCH_PROPERTYPUT, &[ComArg::Str("Desc".to_string())])
            .is_ok());
        assert!(info
            .invoke_member(3, DISPATCH_PROPERTYPUT, &[ComArg::Int(16)])
            .is_ok());

        let mut t = info
            .invoke_member(1, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        let mut d = info
            .invoke_member(2, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        // SAFETY: `t` and `d` hold freshly allocated `BSTR` pointers.
        unsafe {
            assert_eq!(
                decode_bstr(t.as_bstr().unwrap_or(std::ptr::null_mut())),
                "Updated"
            );
            assert_eq!(
                decode_bstr(d.as_bstr().unwrap_or(std::ptr::null_mut())),
                "Desc"
            );
            t.clear();
            d.clear();
        }
        assert_eq!(
            info.invoke_member(3, DISPATCH_PROPERTYGET, &[])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(16)
        );
        assert_eq!(
            info.invoke_member(99, DISPATCH_PROPERTYGET, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
    }
}
