//! Per-Interface `IDispatch` Resolution & Invocation (`QueryInterface`, `AddRef`, `Release`,
//! `GetTypeInfoCount`, `GetTypeInfo`, `GetIDsOfNames`, `Invoke`).
//!
//! Resolves `DISPID`s per concrete COM automation class (`Installer`, `Session`, `Database`,
//! `View`, `Record`, `SummaryInfo`, `FeatureInfo`, `StringList`, `RecordList`) via
//! [`ComDispatchHeader`](crate::com::util::ComDispatchHeader) / static vtable identity, marshals full `VARIANT` argument arrays
//! in reversed right-to-left COM order, and executes real methods on the target `this` object.

use std::ffi::c_void;
use std::panic;
use std::ptr;
use std::slice;

use crate::com::database::{DatabaseCOM, DATABASE_VTBL};
use crate::com::feature_info::{FeatureInfoCOM, FEATURE_INFO_VTBL};
use crate::com::installer::{InstallerCOM, INSTALLER_VTBL};
use crate::com::record::{RecordCOM, RECORD_VTBL};
use crate::com::record_list::{RecordListCOM, RECORD_LIST_VTBL};
use crate::com::session::{SessionCOM, SESSION_VTBL};
use crate::com::string_list::{StringListCOM, STRING_LIST_VTBL};
use crate::com::summary_info::{SummaryInfoCOM, SUMMARY_INFO_VTBL};
use crate::com::util::{ComClassKind, ComDispatchHeader, COM_DISPATCH_MAGIC};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::view::{ViewCOM, VIEW_VTBL};
use crate::com::{
    IDispatch, IUnknown, DISPID, DISP_E_BADINDEX, DISP_E_MEMBERNOTFOUND, DISP_E_UNKNOWNNAME,
    E_NOINTERFACE, E_NOTIMPL, E_POINTER, GUID, HRESULT, LCID, S_OK, ULONG,
};

/// `IDispatch::Invoke` flag: member is invoked as a method (`0x0001`).
pub const DISPATCH_METHOD: u16 = 0x1;
/// `IDispatch::Invoke` flag: member is retrieved as a property (`0x0002`).
pub const DISPATCH_PROPERTYGET: u16 = 0x2;
/// `IDispatch::Invoke` flag: member is mutated as a value property (`0x0004`).
pub const DISPATCH_PROPERTYPUT: u16 = 0x4;
/// `IDispatch::Invoke` flag: member is mutated as an object reference property (`0x0008`).
pub const DISPATCH_PROPERTYPUTREF: u16 = 0x8;
/// Named-argument `DISPID` indicating the assigned right-hand value in `PropertyPut` (`-3`).
pub const DISPID_PROPERTYPUT: DISPID = -3;

/// Binary-compatible OLE `DISPPARAMS` argument packet passed to `IDispatch::Invoke`.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DISPPARAMS {
    /// Right-to-left array of `cArgs` `VARIANT` arguments (`rgvarg[cArgs - 1]` is the first positional arg).
    pub rgvarg: *mut VARIANT,
    /// Array of `cNamedArgs` `DISPID`s identifying named arguments (e.g. [`DISPID_PROPERTYPUT`]).
    pub rgdispidNamedArgs: *mut DISPID,
    /// Total argument count in `rgvarg`.
    pub cArgs: u32,
    /// Named argument count at the front of `rgvarg`.
    pub cNamedArgs: u32,
}

/// Identifies the concrete [`ComClassKind`] of a live `*mut IDispatch` pointer via its vtable or header.
///
/// # Arguments
///
/// * `this` - Candidate `*mut IDispatch` object pointer.
///
/// # Returns
///
/// `Some(ComClassKind)` if `this` matches a known `msi-ffi` COM class vtable or [`COM_DISPATCH_MAGIC`] header,
/// or `None` if `this` is null or unrecognized.
///
/// # Safety
///
/// When non-null, `this` must point to at least `size_of::<IDispatch>()` readable bytes, and if
/// its vtable is non-static, at least `size_of::<ComDispatchHeader>()` readable bytes when tagged with [`COM_DISPATCH_MAGIC`].
#[must_use]
pub unsafe fn resolve_com_class(this: *mut IDispatch) -> Option<ComClassKind> {
    if this.is_null() {
        return None;
    }
    // SAFETY: Non-null `this` has `lpVtbl` at offset `0` per `IDispatch` C layout.
    let vtbl = unsafe { (*this).lpVtbl };
    if ptr::eq(vtbl, &raw const INSTALLER_VTBL) {
        return Some(ComClassKind::Installer);
    }
    if ptr::eq(vtbl, &raw const SESSION_VTBL) {
        return Some(ComClassKind::Session);
    }
    if ptr::eq(vtbl, &raw const DATABASE_VTBL) {
        return Some(ComClassKind::Database);
    }
    if ptr::eq(vtbl, &raw const VIEW_VTBL) {
        return Some(ComClassKind::View);
    }
    if ptr::eq(vtbl, &raw const RECORD_VTBL) {
        return Some(ComClassKind::Record);
    }
    if ptr::eq(vtbl, &raw const SUMMARY_INFO_VTBL) {
        return Some(ComClassKind::SummaryInfo);
    }
    if ptr::eq(vtbl, &raw const FEATURE_INFO_VTBL) {
        return Some(ComClassKind::FeatureInfo);
    }
    if ptr::eq(vtbl, &raw const STRING_LIST_VTBL) {
        return Some(ComClassKind::StringList);
    }
    if ptr::eq(vtbl, &raw const RECORD_LIST_VTBL) {
        return Some(ComClassKind::RecordList);
    }

    // Fallback check on `ComDispatchHeader::magic` for custom vtables wrapping genuine structs.
    // SAFETY: Caller guarantees `ComDispatchHeader`-compatible objects carry `COM_DISPATCH_MAGIC`.
    let hdr = unsafe { &*(this.cast::<ComDispatchHeader>()) };
    (hdr.magic == COM_DISPATCH_MAGIC).then_some(hdr.class_kind)
}

/// Shared `IUnknown::QueryInterface` entry point for all 9 `ComDispatchHeader` automation classes.
///
/// # Arguments
///
/// * `this` - Live COM automation object pointer.
/// * `riid` - Pointer to the requested interface [`GUID`].
/// * `ppv_object` - Output pointer receiving `this` on match or `NULL` on mismatch.
///
/// # Returns
///
/// `S_OK`, `E_NOINTERFACE`, or `E_POINTER`.
///
/// # Safety
///
/// Non-null `this` must point to a valid [`ComDispatchHeader`]-headed struct, `riid` to a
/// readable [`GUID`], and `ppv_object` to a writable `*mut c_void`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn IDispatch_QueryInterface(
    this: *mut IUnknown,
    riid: *const GUID,
    ppv_object: *mut *mut c_void,
) -> HRESULT {
    if ppv_object.is_null() {
        return E_POINTER;
    }
    if this.is_null() || riid.is_null() {
        // SAFETY: `ppv_object` verified non-null above.
        unsafe {
            *ppv_object = ptr::null_mut();
        }
        return E_POINTER;
    }
    // SAFETY: `this` and `riid` verified non-null above.
    let (hdr, requested) = unsafe { (&*(this.cast::<ComDispatchHeader>()), *riid) };
    if requested == IUnknown::IID
        || requested == IDispatch::IID
        || requested == hdr.class_kind.primary_iid()
    {
        hdr.add_ref();
        // SAFETY: `ppv_object` verified non-null above.
        unsafe {
            *ppv_object = this.cast::<c_void>();
        }
        S_OK
    } else {
        // SAFETY: `ppv_object` verified non-null above.
        unsafe {
            *ppv_object = ptr::null_mut();
        }
        E_NOINTERFACE
    }
}

/// Shared `IUnknown::AddRef` entry point for all 9 `ComDispatchHeader` automation classes.
///
/// # Arguments
///
/// * `this` - Live COM automation object pointer.
///
/// # Returns
///
/// Updated reference count (`0` if `this` is null).
///
/// # Safety
///
/// When non-null, `this` must point to a valid [`ComDispatchHeader`]-headed struct.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn IDispatch_AddRef(this: *mut IUnknown) -> ULONG {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` verified non-null above.
    unsafe { (&*(this.cast::<ComDispatchHeader>())).add_ref() }
}

/// Shared `IUnknown::Release` entry point for all 9 `ComDispatchHeader` automation classes.
///
/// # Arguments
///
/// * `this` - Live `Box`-allocated COM automation object pointer.
///
/// # Returns
///
/// Remaining reference count (`0` when deallocated or when `this` is null).
///
/// # Safety
///
/// When non-null, `this` must point to a `Box`-allocated `msi-ffi` COM automation instance.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn IDispatch_Release(this: *mut IUnknown) -> ULONG {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` verified non-null above.
    let (count, kind) = unsafe {
        let hdr = &*(this.cast::<ComDispatchHeader>());
        (hdr.release(), hdr.class_kind)
    };
    if count == 0 {
        crate::com::dll::decrement_com_object_count();
        // SAFETY: Reference count reached zero; drop concrete `Box<T>` matching `kind`.
        unsafe {
            match kind {
                ComClassKind::Installer => drop(Box::from_raw(this.cast::<InstallerCOM>())),
                ComClassKind::Session => drop(Box::from_raw(this.cast::<SessionCOM>())),
                ComClassKind::Database => drop(Box::from_raw(this.cast::<DatabaseCOM>())),
                ComClassKind::View => drop(Box::from_raw(this.cast::<ViewCOM>())),
                ComClassKind::Record => drop(Box::from_raw(this.cast::<RecordCOM>())),
                ComClassKind::SummaryInfo => drop(Box::from_raw(this.cast::<SummaryInfoCOM>())),
                ComClassKind::FeatureInfo => drop(Box::from_raw(this.cast::<FeatureInfoCOM>())),
                ComClassKind::StringList => drop(Box::from_raw(this.cast::<StringListCOM>())),
                ComClassKind::RecordList => drop(Box::from_raw(this.cast::<RecordListCOM>())),
            }
        }
    }
    count
}

/// Shared `IDispatch::GetTypeInfoCount` reporting `0` (dynamic dispatch).
///
/// # Arguments
///
/// * `_this` - Receiver `IDispatch` pointer.
/// * `pctinfo` - Output pointer receiving `0`.
///
/// # Returns
///
/// `S_OK` or `E_POINTER`.
///
/// # Safety
///
/// When non-null, `pctinfo` must point to a writable `u32`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn IDispatch_GetTypeInfoCount(
    _this: *mut IDispatch,
    pctinfo: *mut u32,
) -> HRESULT {
    if pctinfo.is_null() {
        return E_POINTER;
    }
    // SAFETY: `pctinfo` verified non-null above.
    unsafe {
        *pctinfo = 0;
    }
    S_OK
}

/// Shared `IDispatch::GetTypeInfo` returning `DISP_E_BADINDEX` when `i_tinfo != 0` or `E_NOTIMPL`.
///
/// # Arguments
///
/// * `_this` - Receiver `IDispatch` pointer.
/// * `i_tinfo` - Type-info index (`0` expected).
/// * `_lcid` - Locale identifier.
/// * `pp_tinfo` - Output pointer cleared to `NULL`.
///
/// # Returns
///
/// `E_POINTER`, `DISP_E_BADINDEX`, or `E_NOTIMPL`.
///
/// # Safety
///
/// When non-null, `pp_tinfo` must point to a writable `*mut c_void`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn IDispatch_GetTypeInfo(
    _this: *mut IDispatch,
    i_tinfo: u32,
    _lcid: LCID,
    pp_tinfo: *mut *mut c_void,
) -> HRESULT {
    if pp_tinfo.is_null() {
        return E_POINTER;
    }
    // SAFETY: `pp_tinfo` verified non-null above.
    unsafe {
        *pp_tinfo = ptr::null_mut();
    }
    if i_tinfo != 0 {
        DISP_E_BADINDEX
    } else {
        E_NOTIMPL
    }
}

/// Resolves `name` to a `DISPID` strictly within `class_kind`'s per-interface dispatch table.
///
/// # Arguments
///
/// * `class_kind` - Target COM automation class.
/// * `name` - Member method or property name.
///
/// # Returns
///
/// `Some(DISPID)` if `name` exists on `class_kind`, or `None` otherwise.
#[must_use]
pub fn lookup_dispid_for_class(class_kind: ComClassKind, name: &str) -> Option<DISPID> {
    match class_kind {
        ComClassKind::Installer => InstallerCOM::disp_id_of_name(name),
        ComClassKind::Session => SessionCOM::disp_id_of_name(name),
        ComClassKind::Database => DatabaseCOM::disp_id_of_name(name),
        ComClassKind::View => ViewCOM::disp_id_of_name(name),
        ComClassKind::Record => RecordCOM::disp_id_of_name(name),
        ComClassKind::SummaryInfo => SummaryInfoCOM::disp_id_of_name(name),
        ComClassKind::FeatureInfo => FeatureInfoCOM::disp_id_of_name(name),
        ComClassKind::StringList => StringListCOM::disp_id_of_name(name),
        ComClassKind::RecordList => RecordListCOM::disp_id_of_name(name),
    }
}

/// Unpacks a COM [`DISPPARAMS`] packet into left-to-right [`ComArg`] values.
///
/// Reverses `rgvarg[0..cArgs]` from COM's right-to-left stack order into natural left-to-right
/// Rust argument order and marshals `VT_BSTR`, `VT_BOOL`, `VT_I2`, `VT_I4`, `VT_UI4`,
/// `VT_DISPATCH`, `VT_UNKNOWN`, and `VT_BYREF` variants.
///
/// # Arguments
///
/// * `p_disp_params` - Raw pointer to a [`DISPPARAMS`] struct, or `NULL` when zero arguments are passed.
///
/// # Returns
///
/// Vector of unpacked [`ComArg`] values in natural left-to-right parameter order.
///
/// # Safety
///
/// When `p_disp_params` is non-null, it must point to a valid [`DISPPARAMS`] whose `rgvarg`
/// points to `cArgs` readable [`VARIANT`] elements when `cArgs > 0`.
#[must_use]
pub unsafe fn unpack_dispparams(p_disp_params: *const c_void) -> Vec<ComArg> {
    if p_disp_params.is_null() {
        return Vec::new();
    }
    // SAFETY: `p_disp_params` verified non-null above.
    let params = unsafe { &*(p_disp_params.cast::<DISPPARAMS>()) };
    if params.rgvarg.is_null() || params.cArgs == 0 {
        return Vec::new();
    }
    // SAFETY: `params.rgvarg` is non-null and `params.cArgs > 0` per caller contract.
    let raw_slice =
        unsafe { slice::from_raw_parts(params.rgvarg.cast_const(), params.cArgs as usize) };
    raw_slice
        .iter()
        .rev()
        // SAFETY: Each `VARIANT` in `rgvarg` satisfies `VARIANT::to_com_arg` caller contract.
        .map(|v| unsafe { v.to_com_arg() })
        .collect()
}

/// Maps a single member name (and optional named parameters) to per-interface `DISPID`s on `this`.
///
/// # Arguments
///
/// * `this` - Live `*mut IDispatch` automation instance.
/// * `_riid` - Reserved (`IID_NULL`).
/// * `rgszNames` - Array of `cNames` null-terminated UTF-16LE string pointers.
/// * `cNames` - Number of names in `rgszNames`.
/// * `_lcid` - Locale identifier.
/// * `rgDispId` - Output array of `cNames` `DISPID`s.
///
/// # Returns
///
/// `S_OK`, `DISP_E_UNKNOWNNAME`, or `E_POINTER`.
///
/// # Safety
///
/// `this`, `rgszNames`, and `rgDispId` must either be null (which safely returns `E_POINTER`) or
/// point to valid live COM / UTF-16 / `DISPID` buffers of length `cNames`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn IDispatch_GetIDsOfNames(
    this: *mut IDispatch,
    _riid: *const GUID,
    rgszNames: *mut *mut u16,
    cNames: u32,
    _lcid: LCID,
    rgDispId: *mut DISPID,
) -> HRESULT {
    let result = panic::catch_unwind(|| {
        if this.is_null() || rgDispId.is_null() || rgszNames.is_null() {
            return E_POINTER;
        }
        if cNames == 0 {
            return S_OK;
        }

        // SAFETY: `this` verified non-null above.
        let Some(class_kind) = (unsafe { resolve_com_class(this) }) else {
            // SAFETY: `rgDispId` has `cNames` writable `DISPID` slots.
            unsafe {
                for i in 0..cNames {
                    *rgDispId.add(i as usize) = -1;
                }
            }
            return DISP_E_UNKNOWNNAME;
        };

        // SAFETY: `rgszNames` verified non-null and `cNames > 0`.
        let name = unsafe {
            let name_ptr = *rgszNames;
            if name_ptr.is_null() {
                return E_POINTER;
            }
            let mut len = 0;
            while *name_ptr.add(len) != 0 {
                len = len.saturating_add(1);
            }
            String::from_utf16_lossy(slice::from_raw_parts(name_ptr.cast_const(), len))
        };

        let member_dispid = lookup_dispid_for_class(class_kind, &name).unwrap_or(-1);
        let mut any_unknown = member_dispid == -1;

        // SAFETY: `rgDispId` has `cNames` writable `DISPID` slots per `IDispatch` contract.
        unsafe {
            *rgDispId = member_dispid;
            for i in 1..cNames {
                *rgDispId.add(i as usize) = -1;
                any_unknown = true;
            }
        }

        if any_unknown {
            DISP_E_UNKNOWNNAME
        } else {
            S_OK
        }
    });

    result.unwrap_or(DISP_E_UNKNOWNNAME)
}

/// Invokes a resolved method or property directly on the concrete COM instance referenced by `this`.
///
/// # Arguments
///
/// * `this` - Live `*mut IDispatch` automation instance.
/// * `dispIdMember` - Per-interface `DISPID` obtained from [`IDispatch_GetIDsOfNames`].
/// * `_riid` - Reserved (`IID_NULL`).
/// * `_lcid` - Locale identifier.
/// * `wFlags` - Bitmask of [`DISPATCH_METHOD`], [`DISPATCH_PROPERTYGET`], [`DISPATCH_PROPERTYPUT`], [`DISPATCH_PROPERTYPUTREF`].
/// * `pDispParams` - Optional pointer to [`DISPPARAMS`] containing reversed `VARIANT` arguments.
/// * `pVarResult` - Optional output `*mut VARIANT` receiving the return value.
/// * `_pExcepInfo` - Optional exception info pointer.
/// * `_puArgErr` - Optional offending argument index pointer.
///
/// # Returns
///
/// `S_OK`, `E_POINTER`, `DISP_E_MEMBERNOTFOUND`, `DISP_E_BADPARAMCOUNT`, `DISP_E_BADINDEX`, or `DISP_E_TYPEMISMATCH`.
///
/// # Safety
///
/// All non-null pointers must point to valid live COM objects and `DISPPARAMS` / `VARIANT` structures.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn IDispatch_Invoke(
    this: *mut IDispatch,
    dispIdMember: DISPID,
    _riid: *const GUID,
    _lcid: LCID,
    wFlags: u16,
    pDispParams: *mut c_void,
    pVarResult: *mut c_void,
    _pExcepInfo: *mut c_void,
    _puArgErr: *mut u32,
) -> HRESULT {
    let result =
        panic::catch_unwind(|| {
            if this.is_null() {
                return E_POINTER;
            }
            // SAFETY: `this` verified non-null above.
            let Some(class_kind) = (unsafe { resolve_com_class(this) }) else {
                return DISP_E_MEMBERNOTFOUND;
            };

            let effective_flags = if (wFlags & DISPATCH_PROPERTYPUTREF) != 0 {
                wFlags | DISPATCH_PROPERTYPUT
            } else {
                wFlags
            };

            // SAFETY: `pDispParams` follows `IDispatch::Invoke` contract.
            let args = unsafe { unpack_dispparams(pDispParams.cast_const()) };

            // SAFETY: `resolve_com_class` verified `this` is a live instance of `class_kind`.
            let invoke_res =
                unsafe {
                    match class_kind {
                        ComClassKind::Installer => (&*(this.cast::<InstallerCOM>())).invoke_member(
                            dispIdMember,
                            effective_flags,
                            &args,
                        ),
                        ComClassKind::Session => (&*(this.cast::<SessionCOM>())).invoke_member(
                            dispIdMember,
                            effective_flags,
                            &args,
                        ),
                        ComClassKind::Database => (&*(this.cast::<DatabaseCOM>())).invoke_member(
                            dispIdMember,
                            effective_flags,
                            &args,
                        ),
                        ComClassKind::View => (&*(this.cast::<ViewCOM>())).invoke_member(
                            dispIdMember,
                            effective_flags,
                            &args,
                        ),
                        ComClassKind::Record => (&*(this.cast::<RecordCOM>())).invoke_member(
                            dispIdMember,
                            effective_flags,
                            &args,
                        ),
                        ComClassKind::SummaryInfo => (&*(this.cast::<SummaryInfoCOM>()))
                            .invoke_member(dispIdMember, effective_flags, &args),
                        ComClassKind::FeatureInfo => (&*(this.cast::<FeatureInfoCOM>()))
                            .invoke_member(dispIdMember, effective_flags, &args),
                        ComClassKind::StringList => (&*(this.cast::<StringListCOM>()))
                            .invoke_member(dispIdMember, effective_flags, &args),
                        ComClassKind::RecordList => (&*(this.cast::<RecordListCOM>()))
                            .invoke_member(dispIdMember, effective_flags, &args),
                    }
                };

            match invoke_res {
                Ok(mut var) => {
                    if pVarResult.is_null() {
                        // SAFETY: `var` was constructed inside `invoke_member`.
                        unsafe {
                            var.clear();
                        }
                    } else {
                        // SAFETY: `pVarResult` verified non-null and writable `*mut VARIANT`.
                        unsafe {
                            *(pVarResult.cast::<VARIANT>()) = var;
                        }
                    }
                    S_OK
                }
                Err(hr) => hr,
            }
        });

    result.unwrap_or(DISP_E_MEMBERNOTFOUND)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::dll::{DllCanUnloadNow, COM_TEST_LOCK};
    use crate::com::variant::{decode_bstr, VARENUM};
    use msi::database::summary_info::SummaryInfo;
    use msi::database::tables::record::{FieldValue, Record};
    use std::sync::PoisonError;

    /// Helper resolving a UTF-8 member name via `IDispatch_GetIDsOfNames`.
    ///
    /// # Arguments
    ///
    /// * `disp` - Live [`IDispatch`] object pointer.
    /// * `name` - Member name to look up.
    ///
    /// # Returns
    ///
    /// `(HRESULT, DISPID)` pair returned by `IDispatch_GetIDsOfNames`.
    ///
    /// # Safety
    ///
    /// `disp` must be a valid `IDispatch` pointer allocated by `msi-ffi` COM constructors.
    unsafe fn get_dispid(disp: *mut IDispatch, name: &str) -> (HRESULT, DISPID) {
        let mut units: Vec<u16> = name.encode_utf16().collect();
        units.push(0);
        let mut ptr = units.as_mut_ptr();
        let mut id: DISPID = -999;
        // SAFETY: Valid `rgszNames` and `rgDispId` buffers of length 1.
        let hr = unsafe {
            IDispatch_GetIDsOfNames(disp, ptr::null(), &raw mut ptr, 1, 1033, &raw mut id)
        };
        (hr, id)
    }

    /// Helper releasing a heap-allocated `*mut IDispatch` via its vtable.
    ///
    /// # Arguments
    ///
    /// * `disp` - Live [`IDispatch`] object pointer to release.
    ///
    /// # Safety
    ///
    /// `disp` must hold at least one outstanding reference count and have a valid `IUnknown` vtable.
    unsafe fn release_dispatch(disp: *mut IDispatch) {
        // SAFETY: `disp` is a live `msi-ffi` COM automation pointer.
        unsafe {
            let unk = disp.cast::<IUnknown>();
            std::hint::black_box(((*(*unk).lpVtbl).Release)(unk));
        }
    }

    /// Verifies `QueryInterface`, `AddRef`, `Release`, `GetTypeInfoCount`, and `GetTypeInfo` entry points.
    #[test]
    fn test_idispatch_iunknown_and_typeinfo_entrypoints() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new_dispatch().cast::<IUnknown>();
        let unk_iid = IUnknown::IID;
        // SAFETY: Exercising null/invalid/valid vtable entry points on `inst`.
        unsafe {
            assert_eq!(
                IDispatch_QueryInterface(inst, &raw const unk_iid, ptr::null_mut()),
                E_POINTER
            );
            let mut out: *mut c_void = ptr::null_mut();
            assert_eq!(
                IDispatch_QueryInterface(ptr::null_mut(), &raw const unk_iid, &raw mut out),
                E_POINTER
            );
            assert_eq!(
                IDispatch_QueryInterface(inst, ptr::null(), &raw mut out),
                E_POINTER
            );
            let bad_iid = GUID::new(0xDEAD, 0, 0, [0; 8]);
            assert_eq!(
                IDispatch_QueryInterface(inst, &raw const bad_iid, &raw mut out),
                E_NOINTERFACE
            );
            assert!(out.is_null());

            for iid in [IUnknown::IID, IDispatch::IID, InstallerCOM::IID] {
                assert_eq!(
                    IDispatch_QueryInterface(inst, &raw const iid, &raw mut out),
                    S_OK
                );
                assert_eq!(out, inst.cast::<c_void>());
                assert!(IDispatch_Release(inst) >= 1);
            }

            assert_eq!(IDispatch_AddRef(ptr::null_mut()), 0);
            assert_eq!(IDispatch_Release(ptr::null_mut()), 0);
            assert_eq!(IDispatch_AddRef(inst), 2);
            assert_eq!(IDispatch_Release(inst), 1);

            let mut ct: u32 = 99;
            assert_eq!(
                IDispatch_GetTypeInfoCount(inst.cast(), ptr::null_mut()),
                E_POINTER
            );
            assert_eq!(IDispatch_GetTypeInfoCount(inst.cast(), &raw mut ct), S_OK);
            assert_eq!(ct, 0);

            assert_eq!(
                IDispatch_GetTypeInfo(inst.cast(), 0, 1033, ptr::null_mut()),
                E_POINTER
            );
            assert_eq!(
                IDispatch_GetTypeInfo(inst.cast(), 1, 1033, &raw mut out),
                DISP_E_BADINDEX
            );
            assert_eq!(
                IDispatch_GetTypeInfo(inst.cast(), 0, 1033, &raw mut out),
                E_NOTIMPL
            );

            assert_eq!(IDispatch_Release(inst), 0);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    /// Verifies per-interface `DISPID` isolation and multi-name `GetIDsOfNames` resolution.
    #[test]
    fn test_per_interface_dispid_isolation() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new_dispatch();
        let rec = RecordCOM::new_dispatch(Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::String("A".to_string()),
        ]));

        // SAFETY: `inst` and `rec` are valid heap-allocated COM objects.
        unsafe {
            assert_eq!(get_dispid(inst, "CreateRecord"), (S_OK, 1));
            assert_eq!(get_dispid(inst, "FieldCount"), (DISP_E_UNKNOWNNAME, -1));
            assert_eq!(get_dispid(rec, "FieldCount"), (S_OK, 0));
            assert_eq!(get_dispid(rec, "CreateRecord"), (DISP_E_UNKNOWNNAME, -1));

            let mut n0: Vec<u16> = "Version\0".encode_utf16().collect();
            let mut n1: Vec<u16> = "NamedArg\0".encode_utf16().collect();
            let mut names = [n0.as_mut_ptr(), n1.as_mut_ptr()];
            let mut ids = [0i32; 2];
            assert_eq!(
                IDispatch_GetIDsOfNames(
                    inst,
                    ptr::null(),
                    names.as_mut_ptr(),
                    2,
                    1033,
                    ids.as_mut_ptr()
                ),
                DISP_E_UNKNOWNNAME
            );
            assert_eq!(ids, [9, -1]);

            release_dispatch(rec);
            release_dispatch(inst);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    /// Verifies null pointer rejection and fallback magic header checks on `IDispatch`.
    #[test]
    fn test_dispatch_null_and_bogus_header_guards() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new_dispatch();

        // SAFETY: Exercising null/bogus pointer validation branches on `IDispatch`.
        unsafe {
            let mut id: DISPID = 0;
            let mut null_str: *mut u16 = ptr::null_mut();
            assert_eq!(
                IDispatch_GetIDsOfNames(
                    ptr::null_mut(),
                    ptr::null(),
                    &raw mut null_str,
                    1,
                    0,
                    &raw mut id
                ),
                E_POINTER
            );
            assert_eq!(
                IDispatch_GetIDsOfNames(inst, ptr::null(), ptr::null_mut(), 1, 0, &raw mut id),
                E_POINTER
            );
            assert_eq!(
                IDispatch_GetIDsOfNames(
                    inst,
                    ptr::null(),
                    &raw mut null_str,
                    1,
                    0,
                    ptr::null_mut()
                ),
                E_POINTER
            );
            assert_eq!(
                IDispatch_GetIDsOfNames(inst, ptr::null(), &raw mut null_str, 0, 0, &raw mut id),
                S_OK
            );
            assert_eq!(
                IDispatch_GetIDsOfNames(inst, ptr::null(), &raw mut null_str, 1, 0, &raw mut id),
                E_POINTER
            );
            assert_eq!(
                IDispatch_Invoke(
                    ptr::null_mut(),
                    1,
                    ptr::null(),
                    0,
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                E_POINTER
            );

            let mut bogus_hdr = ComDispatchHeader::new(ptr::null(), ComClassKind::Installer);
            bogus_hdr.magic = 0;
            let bogus_ptr = (&raw mut bogus_hdr).cast::<IDispatch>();
            assert_eq!(get_dispid(bogus_ptr, "Version"), (DISP_E_UNKNOWNNAME, -1));
            assert_eq!(
                IDispatch_Invoke(
                    bogus_ptr,
                    9,
                    ptr::null(),
                    0,
                    DISPATCH_PROPERTYGET,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                DISP_E_MEMBERNOTFOUND
            );
            let custom_hdr = ComDispatchHeader::new(ptr::null(), ComClassKind::Record);
            assert_eq!(
                resolve_com_class((&raw const custom_hdr).cast_mut().cast()),
                Some(ComClassKind::Record)
            );
            assert_eq!(resolve_com_class(ptr::null_mut()), None);

            release_dispatch(inst);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    /// Verifies per-instance `InstallerCOM` state isolation, error return propagation, and null `pVarResult` cleanup.
    #[test]
    fn test_dispatch_installer_isolation() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new_dispatch();
        // SAFETY: Exercising real COM `IDispatch` vtable calls across heap-allocated COM objects.
        unsafe {
            let inst2 = InstallerCOM::new_dispatch();
            let mut arg_five = [VARIANT::new_i4(5)];
            let mut dp_one = DISPPARAMS {
                rgvarg: arg_five.as_mut_ptr(),
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: 1,
                cNamedArgs: 0,
            };
            assert_eq!(
                IDispatch_Invoke(
                    inst,
                    6,
                    ptr::null(),
                    1033,
                    DISPATCH_PROPERTYPUT,
                    (&raw mut dp_one).cast(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                S_OK
            );
            let mut res_ui1 = VARIANT::new_empty();
            let mut res_ui2 = VARIANT::new_empty();
            assert_eq!(
                IDispatch_Invoke(
                    inst,
                    6,
                    ptr::null(),
                    1033,
                    DISPATCH_PROPERTYGET,
                    ptr::null_mut(),
                    (&raw mut res_ui1).cast(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                S_OK
            );
            assert_eq!(
                IDispatch_Invoke(
                    inst2,
                    6,
                    ptr::null(),
                    1033,
                    DISPATCH_PROPERTYGET,
                    ptr::null_mut(),
                    (&raw mut res_ui2).cast(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                S_OK
            );
            assert_eq!(res_ui1.as_i4(), Some(5));
            assert_eq!(res_ui2.as_i4(), Some(2));
            release_dispatch(inst2);

            assert_eq!(
                IDispatch_Invoke(
                    inst,
                    9,
                    ptr::null(),
                    1033,
                    DISPATCH_PROPERTYGET,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                S_OK
            );
            assert_eq!(
                IDispatch_Invoke(
                    inst,
                    999,
                    ptr::null(),
                    1033,
                    DISPATCH_METHOD,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                DISP_E_MEMBERNOTFOUND
            );
            release_dispatch(inst);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    /// Verifies right-to-left `DISPPARAMS` marshaling (`VT_BSTR` + `VT_BYREF|VT_I2`) on `RecordCOM`.
    #[test]
    fn test_dispatch_record_reverse_dispparams() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new_dispatch();
        // SAFETY: Exercising real COM `IDispatch` vtable calls across heap-allocated COM objects.
        unsafe {
            let mut arg_two = [VARIANT::new_ui4(2)];
            let mut dp_create = DISPPARAMS {
                rgvarg: arg_two.as_mut_ptr(),
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: 1,
                cNamedArgs: 0,
            };
            let mut var_rec = VARIANT::new_empty();
            assert_eq!(
                IDispatch_Invoke(
                    inst,
                    1,
                    ptr::null(),
                    1033,
                    DISPATCH_METHOD,
                    (&raw mut dp_create).cast(),
                    (&raw mut var_rec).cast(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                S_OK
            );
            let rec_disp = var_rec.as_dispatch().unwrap_or(ptr::null_mut());
            assert!(!rec_disp.is_null());

            let idx_i2: i16 = 1;
            let mut bstr_hello = VARIANT::new_bstr("HelloReverse");
            let mut rtl_args = [
                bstr_hello,
                VARIANT::new_byref(VARENUM::VtI2 as u16, (&raw const idx_i2).cast()),
            ];
            let mut put_named = [DISPID_PROPERTYPUT];
            let mut dp_rtl = DISPPARAMS {
                rgvarg: rtl_args.as_mut_ptr(),
                rgdispidNamedArgs: put_named.as_mut_ptr(),
                cArgs: 2,
                cNamedArgs: 1,
            };
            assert_eq!(
                IDispatch_Invoke(
                    rec_disp,
                    1,
                    ptr::null(),
                    1033,
                    DISPATCH_PROPERTYPUTREF,
                    (&raw mut dp_rtl).cast(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                S_OK
            );
            bstr_hello.clear();

            let mut get_idx = [VARIANT::new_i2(1)];
            let mut dp_get = DISPPARAMS {
                rgvarg: get_idx.as_mut_ptr(),
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: 1,
                cNamedArgs: 0,
            };
            let mut out_str = VARIANT::new_empty();
            assert_eq!(
                IDispatch_Invoke(
                    rec_disp,
                    1,
                    ptr::null(),
                    1033,
                    DISPATCH_PROPERTYGET,
                    (&raw mut dp_get).cast(),
                    (&raw mut out_str).cast(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                S_OK
            );
            assert_eq!(
                decode_bstr(out_str.as_bstr().unwrap_or(ptr::null_mut())),
                "HelloReverse"
            );
            out_str.clear();
            var_rec.clear();
            release_dispatch(inst);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    /// Helper invoking a `DISPID` with an optional `DISPPARAMS` and returning `(HRESULT, VARIANT)`.
    ///
    /// # Arguments
    ///
    /// * `disp` - Live [`IDispatch`] object pointer.
    /// * `disp_id` - Member dispatch identifier (`DISPID`).
    /// * `flags` - `DISPATCH_METHOD` / `DISPATCH_PROPERTYGET` / `DISPATCH_PROPERTYPUT` flags.
    /// * `dp` - Pointer to [`DISPPARAMS`] argument packet (or null).
    ///
    /// # Returns
    ///
    /// `(HRESULT, VARIANT)` pair produced by `IDispatch_Invoke`.
    ///
    /// # Safety
    ///
    /// `disp` must be a valid `IDispatch` instance and `dp` must be null or point to a valid `DISPPARAMS`.
    unsafe fn invoke_var(
        disp: *mut IDispatch,
        disp_id: DISPID,
        flags: u16,
        dp: *mut DISPPARAMS,
    ) -> (i32, VARIANT) {
        let mut out = VARIANT::new_empty();
        // SAFETY: Caller passes valid `IDispatch` and `DISPPARAMS` pointers.
        let hr = unsafe {
            IDispatch_Invoke(
                disp,
                disp_id,
                ptr::null(),
                1033,
                flags,
                dp.cast(),
                (&raw mut out).cast(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        (hr, out)
    }

    /// Verifies `OpenPackage` -> `Session` -> `Database` -> `OpenView` -> `Execute` -> `Fetch` via `IDispatch`.
    #[test]
    fn test_dispatch_session_database_view_pipeline() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new_dispatch();
        // SAFETY: Exercising real COM `IDispatch` pipeline over valid heap-allocated COM objects.
        unsafe {
            let mut pkg_str = VARIANT::new_bstr("in_memory.msi");
            let mut dp_pkg = DISPPARAMS {
                rgvarg: &raw mut pkg_str,
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: 1,
                cNamedArgs: 0,
            };
            let (hr, mut var_sess) = invoke_var(inst, 2, DISPATCH_METHOD, &raw mut dp_pkg);
            assert_eq!(hr, S_OK);
            pkg_str.clear();
            let sess_disp = var_sess.as_dispatch().unwrap_or(ptr::null_mut());
            assert_eq!(get_dispid(sess_disp, "Database"), (S_OK, 5));

            let mut p_val = VARIANT::new_bstr("Demo");
            let mut p_key = VARIANT::new_bstr("APP");
            let mut p_args = [p_val, p_key];
            let mut dp_prop = DISPPARAMS {
                rgvarg: p_args.as_mut_ptr(),
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: 2,
                cNamedArgs: 0,
            };
            assert_eq!(
                IDispatch_Invoke(
                    sess_disp,
                    2,
                    ptr::null(),
                    1033,
                    DISPATCH_PROPERTYPUT,
                    (&raw mut dp_prop).cast(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                S_OK
            );
            p_val.clear();
            p_key.clear();

            let (hr_db, mut var_db) =
                invoke_var(sess_disp, 5, DISPATCH_PROPERTYGET, ptr::null_mut());
            assert_eq!(hr_db, S_OK);
            let db_disp = var_db.as_dispatch().unwrap_or(ptr::null_mut());
            assert_eq!(get_dispid(db_disp, "OpenView"), (S_OK, 3));

            let mut sql_v =
                VARIANT::new_bstr("SELECT `Value` FROM `Property` WHERE `Property` = 'APP'");
            let mut dp_sql = DISPPARAMS {
                rgvarg: &raw mut sql_v,
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: 1,
                cNamedArgs: 0,
            };
            let (hr_v, mut var_view) = invoke_var(db_disp, 3, DISPATCH_METHOD, &raw mut dp_sql);
            assert_eq!(hr_v, S_OK);
            sql_v.clear();
            let view_disp = var_view.as_dispatch().unwrap_or(ptr::null_mut());
            assert_eq!(get_dispid(view_disp, "Execute"), (S_OK, 1));
            assert_eq!(
                invoke_var(view_disp, 1, DISPATCH_METHOD, ptr::null_mut()).0,
                S_OK
            );
            let (hr_f, mut var_fetched) =
                invoke_var(view_disp, 2, DISPATCH_METHOD, ptr::null_mut());
            assert_eq!(hr_f, S_OK);
            var_fetched.clear();
            var_view.clear();
            var_db.clear();
            var_sess.clear();
            release_dispatch(inst);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    /// Verifies `FeatureInfo`, `StringList`, `RecordList`, `SummaryInfo`, and empty `DISPPARAMS` dispatch.
    #[test]
    fn test_dispatch_collection_and_info_classes() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let feat = FeatureInfoCOM::new_dispatch("Feat".to_string(), "Desc".to_string(), 1);
        let slist = StringListCOM::new_dispatch(vec!["Alpha".to_string(), "Beta".to_string()]);
        let rlist = RecordListCOM::new_dispatch(vec![Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::Long(777),
        ])]);
        let sinfo = SummaryInfoCOM::new_dispatch(SummaryInfo::default());

        // SAFETY: Exercising real COM `IDispatch` vtable calls across heap-allocated COM objects.
        unsafe {
            assert_eq!(get_dispid(feat, "Attributes"), (S_OK, 3));
            assert_eq!(get_dispid(slist, "Count"), (S_OK, 1));
            assert_eq!(get_dispid(rlist, "Count"), (S_OK, 1));
            assert_eq!(get_dispid(sinfo, "PropertyCount"), (S_OK, 2));

            let mut out = VARIANT::new_empty();
            for (ptr_disp, disp_id) in [(feat, 3), (slist, 1), (rlist, 1), (sinfo, 2)] {
                assert_eq!(
                    IDispatch_Invoke(
                        ptr_disp,
                        disp_id,
                        ptr::null(),
                        1033,
                        DISPATCH_PROPERTYGET,
                        ptr::null_mut(),
                        (&raw mut out).cast(),
                        ptr::null_mut(),
                        ptr::null_mut()
                    ),
                    S_OK
                );
            }

            let empty_dp = DISPPARAMS {
                rgvarg: ptr::null_mut(),
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: 0,
                cNamedArgs: 0,
            };
            assert_eq!(unpack_dispparams((&raw const empty_dp).cast()).len(), 0);
            let mut one_arg = [VARIANT::new_i4(1)];
            let zero_count_dp = DISPPARAMS {
                rgvarg: one_arg.as_mut_ptr(),
                rgdispidNamedArgs: ptr::null_mut(),
                cArgs: 0,
                cNamedArgs: 0,
            };
            assert_eq!(
                unpack_dispparams((&raw const zero_count_dp).cast()).len(),
                0
            );

            release_dispatch(sinfo);
            release_dispatch(rlist);
            release_dispatch(slist);
            release_dispatch(feat);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }
}
