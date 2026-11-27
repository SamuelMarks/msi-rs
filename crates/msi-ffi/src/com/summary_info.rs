//! `WindowsInstaller.SummaryInfo` COM Automation Class (`{000C109B-0000-0000-C000-000000000046}`).

use crate::com::dispatch::DISPATCH_PROPERTYPUT;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::{
    IDispatch, DISPID, DISP_E_BADINDEX, DISP_E_BADPARAMCOUNT, DISP_E_MEMBERNOTFOUND, GUID, HRESULT,
};
use msi::database::summary_info::SummaryInfo;
use std::sync::{Mutex, PoisonError};

/// Live COM automation instance representing `WindowsInstaller.SummaryInfo`.
#[repr(C)]
#[derive(Debug)]
pub struct SummaryInfoCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Synchronized [`SummaryInfo`] property stream state.
    pub inner: Mutex<SummaryInfo>,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`SummaryInfoCOM`].
    pub static SUMMARY_INFO_VTBL;
}

/// Counts populated OLE properties inside `si`.
fn count_summary_props(si: &SummaryInfo) -> i32 {
    let flags = [
        si.codepage.is_some(),
        si.title.is_some(),
        si.subject.is_some(),
        si.author.is_some(),
        si.keywords.is_some(),
        si.comments.is_some(),
        si.template.is_some(),
        si.last_author.is_some(),
        si.rev_number.is_some(),
        si.last_printed.is_some(),
        si.create_time.is_some(),
        si.last_save_time.is_some(),
        si.page_count.is_some(),
        si.word_count.is_some(),
        si.char_count.is_some(),
        si.app_name.is_some(),
        si.security.is_some(),
    ];
    i32::try_from(flags.into_iter().filter(|&b| b).count()).unwrap_or(0)
}

/// Reads a `SummaryInfo` PID into a [`VARIANT`].
fn read_summary_pid(si: &SummaryInfo, pid: u32) -> Result<VARIANT, HRESULT> {
    match pid {
        1 => Ok(si.codepage.map_or_else(VARIANT::new_empty, |cp| {
            VARIANT::new_i2(i16::from_ne_bytes(cp.to_ne_bytes()))
        })),
        2 => Ok(si
            .title
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        3 => Ok(si
            .subject
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        4 => Ok(si
            .author
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        5 => Ok(si
            .keywords
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        6 => Ok(si
            .comments
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        7 => Ok(si
            .template
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        8 => Ok(si
            .last_author
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        9 => Ok(si
            .rev_number
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        14 => Ok(si
            .page_count
            .map_or_else(VARIANT::new_empty, VARIANT::new_i4)),
        15 => Ok(si
            .word_count
            .map_or_else(VARIANT::new_empty, VARIANT::new_i4)),
        16 => Ok(si
            .char_count
            .map_or_else(VARIANT::new_empty, VARIANT::new_i4)),
        18 => Ok(si
            .app_name
            .as_deref()
            .map_or_else(VARIANT::new_empty, VARIANT::new_bstr)),
        19 => Ok(si.security.map_or_else(VARIANT::new_empty, VARIANT::new_i4)),
        _ => Err(DISP_E_BADINDEX),
    }
}

/// Converts a [`ComArg`] into an optional string for `SummaryInfo` property mutation.
fn arg_to_opt_str(val: &ComArg) -> Result<Option<String>, HRESULT> {
    if matches!(val, ComArg::Empty) {
        Ok(None)
    } else {
        Ok(Some(val.as_string().ok_or(DISP_E_BADPARAMCOUNT)?))
    }
}

/// Converts a [`ComArg`] into an optional 32-bit integer for `SummaryInfo` property mutation.
fn arg_to_opt_i4(val: &ComArg) -> Result<Option<i32>, HRESULT> {
    if matches!(val, ComArg::Empty) {
        Ok(None)
    } else {
        Ok(Some(val.as_i32().ok_or(DISP_E_BADPARAMCOUNT)?))
    }
}

/// Mutates a `SummaryInfo` PID from a [`ComArg`].
fn write_summary_pid(si: &mut SummaryInfo, pid: u32, val: &ComArg) -> Result<(), HRESULT> {
    match pid {
        1 => si.codepage = arg_to_opt_i4(val)?.and_then(|n| u16::try_from(n).ok()),
        2 => si.title = arg_to_opt_str(val)?,
        3 => si.subject = arg_to_opt_str(val)?,
        4 => si.author = arg_to_opt_str(val)?,
        5 => si.keywords = arg_to_opt_str(val)?,
        6 => si.comments = arg_to_opt_str(val)?,
        7 => si.template = arg_to_opt_str(val)?,
        8 => si.last_author = arg_to_opt_str(val)?,
        9 => si.rev_number = arg_to_opt_str(val)?,
        14 => si.page_count = arg_to_opt_i4(val)?,
        15 => si.word_count = arg_to_opt_i4(val)?,
        16 => si.char_count = arg_to_opt_i4(val)?,
        18 => si.app_name = arg_to_opt_str(val)?,
        19 => si.security = arg_to_opt_i4(val)?,
        _ => return Err(DISP_E_BADINDEX),
    }
    Ok(())
}

impl SummaryInfoCOM {
    /// Official `IID_SummaryInfo` (`{000C109B-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x000c_109b,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Per-interface `(name, DISPID)` lookup table for `SummaryInfo`.
    const DISPID_TABLE: &[(&str, DISPID)] =
        &[("Property", 1), ("PropertyCount", 2), ("Persist", 3)];

    /// Constructs a [`SummaryInfoCOM`] wrapping `info`.
    ///
    /// # Arguments
    ///
    /// * `info` - Underlying [`SummaryInfo`] instance.
    ///
    /// # Returns
    ///
    /// Newly initialized [`SummaryInfoCOM`].
    #[must_use]
    pub fn from_summary_info(info: SummaryInfo) -> Self {
        Self {
            header: ComDispatchHeader::new(&raw const SUMMARY_INFO_VTBL, ComClassKind::SummaryInfo),
            inner: Mutex::new(info),
        }
    }

    /// Allocates a heap-backed [`SummaryInfoCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Arguments
    ///
    /// * `info` - Underlying [`SummaryInfo`] instance.
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch(info: SummaryInfo) -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::from_summary_info(info))).cast::<IDispatch>()
    }

    /// Resolves a `SummaryInfo` member name to its official `DISPID`.
    ///
    /// # Arguments
    ///
    /// * `name` - Member name (`Property`, `PropertyCount`, `Persist`).
    ///
    /// # Returns
    ///
    /// `Some(DISPID)` or `None`.
    #[must_use]
    pub fn disp_id_of_name(name: &str) -> Option<DISPID> {
        lookup_dispid_table(Self::DISPID_TABLE, name)
    }

    /// Invokes a resolved `DISPID` member on this [`SummaryInfoCOM`] instance.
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
    /// Returns `DISP_E_BADINDEX`, `DISP_E_BADPARAMCOUNT`, or `DISP_E_MEMBERNOTFOUND`.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        let mut si = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let is_put = (flags & DISPATCH_PROPERTYPUT) != 0;
        if is_put && disp_id != 1 {
            return Err(DISP_E_MEMBERNOTFOUND);
        }

        match disp_id {
            1 => {
                let pid = args
                    .first()
                    .and_then(ComArg::as_i32)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or(DISP_E_BADINDEX)?;
                if is_put {
                    let val = args.get(1).ok_or(DISP_E_BADPARAMCOUNT)?;
                    write_summary_pid(&mut si, pid, val)?;
                    Ok(VARIANT::new_empty())
                } else {
                    read_summary_pid(&si, pid)
                }
            }
            2 => Ok(VARIANT::new_i4(count_summary_props(&si))),
            3 => Ok(VARIANT::new_empty()),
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

    /// Verifies `SummaryInfoCOM` property get/put across all supported PIDs, `PropertyCount`, and error branches.
    #[test]
    fn test_summary_info_com() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let info = SummaryInfoCOM::from_summary_info(SummaryInfo::default());
        assert_eq!(SummaryInfoCOM::disp_id_of_name("Property"), Some(1));
        assert_eq!(SummaryInfoCOM::disp_id_of_name("PropertyCount"), Some(2));
        assert_eq!(SummaryInfoCOM::disp_id_of_name("Persist"), Some(3));
        assert_eq!(SummaryInfoCOM::disp_id_of_name("OpenView"), None);

        // Exercise string PIDs (2..=9, 18) and integer PIDs (1, 14..=16, 19) for both set & clear.
        for pid in [2, 3, 4, 5, 6, 7, 8, 9, 18] {
            assert!(info
                .invoke_member(
                    1,
                    DISPATCH_PROPERTYPUT,
                    &[ComArg::Int(pid), ComArg::Str("Val".to_string())]
                )
                .is_ok());
            let mut v = info
                .invoke_member(1, DISPATCH_PROPERTYGET, &[ComArg::Int(pid)])
                .unwrap_or(VARIANT::new_empty());
            // SAFETY: `v` owns a freshly allocated `BSTR`.
            unsafe {
                assert_eq!(decode_bstr(v.as_bstr().unwrap_or(ptr::null_mut())), "Val");
                v.clear();
            }
            assert!(info
                .invoke_member(1, DISPATCH_PROPERTYPUT, &[ComArg::Int(pid), ComArg::Empty])
                .is_ok());
            assert!(info
                .invoke_member(1, DISPATCH_PROPERTYGET, &[ComArg::Int(pid)])
                .is_ok());
        }

        for pid in [1, 14, 15, 16, 19] {
            assert!(info
                .invoke_member(
                    1,
                    DISPATCH_PROPERTYPUT,
                    &[ComArg::Int(pid), ComArg::Int(200)]
                )
                .is_ok());
            assert!(info
                .invoke_member(1, DISPATCH_PROPERTYGET, &[ComArg::Int(pid)])
                .is_ok());
            assert!(info
                .invoke_member(1, DISPATCH_PROPERTYPUT, &[ComArg::Int(pid), ComArg::Empty])
                .is_ok());
            assert!(info
                .invoke_member(1, DISPATCH_PROPERTYGET, &[ComArg::Int(pid)])
                .is_ok());
        }

        assert!(info.invoke_member(2, DISPATCH_PROPERTYGET, &[]).is_ok());
        assert!(info.invoke_member(3, DISPATCH_METHOD, &[]).is_ok());

        // Error branches
        assert_eq!(
            info.invoke_member(1, DISPATCH_PROPERTYGET, &[ComArg::Int(-1)]),
            Err(DISP_E_BADINDEX)
        );
        assert_eq!(
            info.invoke_member(1, DISPATCH_PROPERTYGET, &[ComArg::Int(99)]),
            Err(DISP_E_BADINDEX)
        );
        assert_eq!(
            info.invoke_member(1, DISPATCH_PROPERTYPUT, &[ComArg::Int(2)]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            info.invoke_member(
                1,
                DISPATCH_PROPERTYPUT,
                &[ComArg::Int(2), ComArg::Dispatch(ptr::null_mut())]
            ),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            info.invoke_member(
                1,
                DISPATCH_PROPERTYPUT,
                &[ComArg::Int(14), ComArg::Str("not_int".to_string())]
            ),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            info.invoke_member(1, DISPATCH_PROPERTYPUT, &[ComArg::Int(99), ComArg::Empty]),
            Err(DISP_E_BADINDEX)
        );
        assert_eq!(
            info.invoke_member(2, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
        assert_eq!(
            info.invoke_member(99, DISPATCH_METHOD, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
    }
}
