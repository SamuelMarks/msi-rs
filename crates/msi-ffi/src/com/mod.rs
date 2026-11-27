//! Core COM (Component Object Model) interface definitions.
//!
//! Provides the standard ABI definitions for `IUnknown` and `IDispatch`
//! required for Windows Installer OLE automation.

use std::ffi::c_void;

/// Globally Unique Identifier matching the Win32 `GUID` struct.
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct GUID {
    /// First 32-bit unsigned integer component.
    pub Data1: u32,
    /// Second 16-bit unsigned integer component.
    pub Data2: u16,
    /// Third 16-bit unsigned integer component.
    pub Data3: u16,
    /// Final 8-byte big-endian clock-sequence and node array.
    pub Data4: [u8; 8],
}

impl GUID {
    /// Constructs a new binary `GUID` from its four canonical fields.
    ///
    /// # Arguments
    ///
    /// * `d1` - First 32-bit timestamp/random field.
    /// * `d2` - Middle 16-bit field.
    /// * `d3` - High 16-bit version/time field.
    /// * `d4` - Trailing 8-byte node array.
    ///
    /// # Returns
    ///
    /// Newly constructed [`GUID`].
    #[must_use]
    pub const fn new(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Self {
        Self {
            Data1: d1,
            Data2: d2,
            Data3: d3,
            Data4: d4,
        }
    }
}

/// COM 32-bit status code (`HRESULT`).
pub type HRESULT = i32;
/// COM 32-bit unsigned reference count (`ULONG`).
pub type ULONG = u32;

/// Operation completed successfully (`0x00000000`).
pub const S_OK: HRESULT = 0;
/// Method is not implemented (`0x80004001`).
pub const E_NOTIMPL: HRESULT = -2_147_467_263;
/// Requested interface is not supported (`0x80004002`).
pub const E_NOINTERFACE: HRESULT = -2_147_467_262;
/// Invalid null pointer supplied (`0x80004003`).
pub const E_POINTER: HRESULT = -2_147_467_261;
/// Unspecified automation failure (`0x80004005`).
pub const E_FAIL: HRESULT = -2_147_467_259;
/// Member identifier not found on target interface (`0x80020003`).
pub const DISP_E_MEMBERNOTFOUND: HRESULT = -2_147_352_573;
/// Argument type cannot be coerced to expected parameter type (`0x80020005`).
pub const DISP_E_TYPEMISMATCH: HRESULT = -2_147_352_571;
/// One or more member names were not recognized (`0x80020006`).
pub const DISP_E_UNKNOWNNAME: HRESULT = -2_147_352_570;
/// Invalid number of parameters passed to `Invoke` (`0x8002000E`).
pub const DISP_E_BADPARAMCOUNT: HRESULT = -2_147_352_562;
/// Index out of valid bounds (`0x8002000B`).
pub const DISP_E_BADINDEX: HRESULT = -2_147_352_565;

/// Virtual table for `IUnknown`.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct IUnknownVtbl {
    /// Queries an object for a specific interface.
    pub QueryInterface: unsafe extern "system" fn(
        this: *mut IUnknown,
        riid: *const GUID,
        ppvObject: *mut *mut c_void,
    ) -> HRESULT,
    /// Increments the reference count.
    pub AddRef: unsafe extern "system" fn(this: *mut IUnknown) -> ULONG,
    /// Decrements the reference count.
    pub Release: unsafe extern "system" fn(this: *mut IUnknown) -> ULONG,
}

/// Base COM interface.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct IUnknown {
    /// Pointer to the virtual table.
    pub lpVtbl: *const IUnknownVtbl,
}

/// Locale identifier (`LCID`).
pub type LCID = u32;
/// Automation member dispatch identifier (`DISPID`).
pub type DISPID = i32;

/// Virtual table for `IDispatch`.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct IDispatchVtbl {
    /// Base `IUnknown` methods.
    pub parent: IUnknownVtbl,
    /// Retrieves the number of type information interfaces (`0` or `1`).
    pub GetTypeInfoCount:
        unsafe extern "system" fn(this: *mut IDispatch, pctinfo: *mut u32) -> HRESULT,
    /// Retrieves the type information for an interface.
    pub GetTypeInfo: unsafe extern "system" fn(
        this: *mut IDispatch,
        iTInfo: u32,
        lcid: LCID,
        ppTInfo: *mut *mut c_void,
    ) -> HRESULT,
    /// Maps a member name and optional argument names to integer `DISPID`s.
    pub GetIDsOfNames: unsafe extern "system" fn(
        this: *mut IDispatch,
        riid: *const GUID,
        rgszNames: *mut *mut u16,
        cNames: u32,
        lcid: LCID,
        rgDispId: *mut DISPID,
    ) -> HRESULT,
    /// Invokes a method or accesses a property exposed by the object.
    pub Invoke: unsafe extern "system" fn(
        this: *mut IDispatch,
        dispIdMember: DISPID,
        riid: *const GUID,
        lcid: LCID,
        wFlags: u16,
        pDispParams: *mut c_void,
        pVarResult: *mut c_void,
        pExcepInfo: *mut c_void,
        puArgErr: *mut u32,
    ) -> HRESULT,
}

/// OLE Automation `IDispatch` interface.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct IDispatch {
    /// Pointer to the virtual table.
    pub lpVtbl: *const IDispatchVtbl,
}

impl IDispatch {
    /// Standard OLE `IID_IDispatch` (`{00020400-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x0002_0400,
        0x0000,
        0x0000,
        [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );
}

/// Cross-platform `BSTR` string allocation functions.
pub mod bstr;
/// `Database` COM automation class.
pub mod database;
/// Per-interface `IDispatch` resolution and invocation engine.
pub mod dispatch;
/// `DllGetClassObject`, `DllCanUnloadNow`, and server registration entry points.
pub mod dll;
/// `FeatureInfo` COM automation class.
pub mod feature_info;
/// Concrete structured storage and stream COM implementations.
pub mod impls;
/// `Installer` COM automation root class.
pub mod installer;
/// `Record` COM automation class.
pub mod record;
/// `RecordList` COM automation collection class.
pub mod record_list;
/// `Session` COM automation class.
pub mod session;
/// Structured storage `IStorage` definitions.
pub mod storage;
/// Sequential stream `IStream` definitions.
pub mod stream;
/// `StringList` COM automation collection class.
pub mod string_list;
/// `SummaryInfo` COM automation class.
pub mod summary_info;
/// Shared `ComDispatchHeader`, `ComClassKind`, and vtable helpers.
pub mod util;
/// OLE `VARIANT` representation and marshaling helpers.
pub mod variant;
/// `View` COM automation class.
pub mod view;

#[cfg(test)]
mod tests {
    use super::database::DatabaseCOM;
    use super::feature_info::FeatureInfoCOM;
    use super::installer::InstallerCOM;
    use super::record::RecordCOM;
    use super::record_list::RecordListCOM;
    use super::session::SessionCOM;
    use super::string_list::StringListCOM;
    use super::summary_info::SummaryInfoCOM;
    use super::view::ViewCOM;
    use super::*;

    /// Verifies `GUID::new` construction and equality.
    #[test]
    fn test_guid_creation() {
        let guid = GUID::new(1, 2, 3, [4, 5, 6, 7, 8, 9, 10, 11]);
        assert_eq!(guid.Data1, 1);
        assert_eq!(guid.Data2, 2);
        assert_eq!(guid.Data3, 3);
        assert_eq!(guid.Data4, [4, 5, 6, 7, 8, 9, 10, 11]);
    }

    /// Verifies `IUnknownVtbl` layout and function pointer dispatch.
    #[test]
    fn test_iunknown_vtable_layout() {
        unsafe extern "system" fn mock_query_interface(
            _: *mut IUnknown,
            _: *const GUID,
            _: *mut *mut c_void,
        ) -> HRESULT {
            S_OK
        }
        unsafe extern "system" fn mock_add_ref(_: *mut IUnknown) -> ULONG {
            2
        }
        unsafe extern "system" fn mock_release(_: *mut IUnknown) -> ULONG {
            1
        }

        let vtbl = IUnknownVtbl {
            QueryInterface: mock_query_interface,
            AddRef: mock_add_ref,
            Release: mock_release,
        };

        let mut obj = IUnknown {
            lpVtbl: &raw const vtbl,
        };
        let iid = GUID::new(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

        // SAFETY: `obj`, `iid`, and `out` are valid local stack allocations.
        unsafe {
            let mut out: *mut c_void = std::ptr::null_mut();
            assert_eq!(
                ((*obj.lpVtbl).QueryInterface)(&raw mut obj, &raw const iid, &raw mut out),
                S_OK
            );
            assert_eq!(((*obj.lpVtbl).AddRef)(&raw mut obj), 2);
            assert_eq!(((*obj.lpVtbl).Release)(&raw mut obj), 1);
        }
    }

    /// Verifies standard COM `IID` and `HRESULT` values across all automation interfaces.
    #[test]
    fn test_com_iids_and_status_codes() {
        assert_eq!(IUnknown::IID.Data1, 0x0000_0000);
        assert_eq!(IDispatch::IID.Data1, 0x0002_0400);
        assert_eq!(InstallerCOM::IID.Data1, 0x000c_1090);
        assert_eq!(RecordCOM::IID.Data1, 0x000c_1093);
        assert_eq!(StringListCOM::IID.Data1, 0x000c_1095);
        assert_eq!(RecordListCOM::IID.Data1, 0x000c_1096);
        assert_eq!(SummaryInfoCOM::IID.Data1, 0x000c_109b);
        assert_eq!(ViewCOM::IID.Data1, 0x000c_109c);
        assert_eq!(DatabaseCOM::IID.Data1, 0x000c_109d);
        assert_eq!(SessionCOM::IID.Data1, 0x000c_109e);
        assert_eq!(FeatureInfoCOM::IID.Data1, 0x000c_109f);
        assert_eq!(S_OK, 0);
        assert_eq!(E_NOINTERFACE, -2_147_467_262);
        assert_eq!(DISP_E_UNKNOWNNAME, -2_147_352_570);
        assert_eq!(DISP_E_MEMBERNOTFOUND, -2_147_352_573);
    }
}
