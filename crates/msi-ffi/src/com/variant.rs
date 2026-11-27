//! Binary-compatible OLE `VARIANT` (`#[repr(C)]`) and safe Rust marshaling helpers.
//!
//! Supports direct and `VT_BYREF` marshaling for `VT_EMPTY`, `VT_NULL`, `VT_I2`, `VT_I4`,
//! `VT_UI4`, `VT_BSTR`, `VT_DISPATCH`, `VT_ERROR`, `VT_BOOL`, `VT_UNKNOWN`, and `VT_VARIANT`.

use crate::com::bstr::{SysAllocString, SysFreeString, SysStringLen, BSTR};
use crate::com::{IDispatch, IUnknown};
use std::ffi::c_void;
use std::slice;

/// `VARIANT` flag indicating pointer indirection (`0x4000`).
pub const VT_BYREF: u16 = 0x4000;

/// COM `VARIANT_BOOL` truth value (`-1` / `0xFFFF`).
pub const VARIANT_TRUE: i16 = -1;
/// COM `VARIANT_BOOL` false value (`0`).
pub const VARIANT_FALSE: i16 = 0;

/// OLE Automation `VARENUM` discriminant values.
#[repr(u16)]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum VARENUM {
    /// Empty / uninitialized value (`0`).
    VtEmpty = 0,
    /// SQL-style `NULL` (`1`).
    VtNull = 1,
    /// Signed 16-bit integer (`2`).
    VtI2 = 2,
    /// Signed 32-bit integer (`3`).
    VtI4 = 3,
    /// Length-prefixed UTF-16 `BSTR` (`8`).
    VtBstr = 8,
    /// `IDispatch*` object pointer (`9`).
    VtDispatch = 9,
    /// `SCODE` / `HRESULT` error code (`10`).
    VtError = 10,
    /// 16-bit `VARIANT_BOOL` (`11`).
    VtBool = 11,
    /// Nested `VARIANT` (`12`, valid with `VT_BYREF`).
    VtVariant = 12,
    /// `IUnknown*` interface pointer (`13`).
    VtUnknown = 13,
    /// Unsigned 32-bit integer (`19`).
    VtUi4 = 19,
}

/// Safe owned Rust representation of an unpacked COM `VARIANT` argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComArg {
    /// Omitted, `VT_EMPTY`, or `VT_NULL` argument.
    Empty,
    /// Boolean value (`VT_BOOL`).
    Bool(bool),
    /// Signed 64-bit integer widened from `VT_I2`, `VT_I4`, `VT_UI4`, or `VT_ERROR`.
    Int(i64),
    /// UTF-8 string decoded from `VT_BSTR`.
    Str(String),
    /// Live `*mut IDispatch` interface pointer (`VT_DISPATCH`).
    Dispatch(*mut IDispatch),
    /// Live `*mut IUnknown` interface pointer (`VT_UNKNOWN`).
    Unknown(*mut IUnknown),
}

impl ComArg {
    /// Coerces this argument into a 32-bit signed integer when possible.
    ///
    /// # Returns
    ///
    /// `Some(i32)` for integer, boolean (`true => 1, false => 0`), or numeric string inputs.
    #[must_use]
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Self::Int(v) => i32::try_from(*v).ok(),
            Self::Bool(b) => Some(i32::from(*b)),
            Self::Str(s) => s.trim().parse::<i32>().ok(),
            Self::Empty | Self::Dispatch(_) | Self::Unknown(_) => None,
        }
    }

    /// Coerces this argument into an owned UTF-8 [`String`] when possible.
    ///
    /// # Returns
    ///
    /// `Some(String)` for string, integer, boolean, or empty (`""`) inputs; `None` for COM pointers.
    #[must_use]
    pub fn as_string(&self) -> Option<String> {
        match self {
            Self::Str(s) => Some(s.clone()),
            Self::Int(v) => Some(v.to_string()),
            Self::Bool(b) => Some(if *b { "1" } else { "0" }.to_string()),
            Self::Empty => Some(String::new()),
            Self::Dispatch(_) | Self::Unknown(_) => None,
        }
    }

    /// Extracts a non-null `*mut IDispatch` pointer if this argument is [`ComArg::Dispatch`].
    ///
    /// # Returns
    ///
    /// `Some(*mut IDispatch)` when [`ComArg::Dispatch`], or `None` otherwise.
    #[must_use]
    pub const fn as_dispatch(&self) -> Option<*mut IDispatch> {
        if let Self::Dispatch(ptr) = *self {
            Some(ptr)
        } else {
            None
        }
    }
}

/// Binary-compatible 16-byte/24-byte OLE `VARIANT` structure (`#[repr(C)]`).
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct VARIANT {
    /// Discriminant tag (`VARENUM` optionally bitwise-combined with [`VT_BYREF`]).
    pub vt: u16,
    /// Reserved word 1 (`0`).
    pub w_reserved_1: u16,
    /// Reserved word 2 (`0`).
    pub w_reserved_2: u16,
    /// Reserved word 3 (`0`).
    pub w_reserved_3: u16,
    /// 8-byte inline union payload (`i16`, `i32`, `u32`, `BSTR`, `*mut IDispatch`, `*const T`).
    pub data: [u8; 8],
}

/// Decodes a `BSTR` pointer into a Rust [`String`] using its length prefix.
///
/// # Arguments
///
/// * `bstr` - Raw `BSTR` pointer (`NULL` decodes as empty [`String`]).
///
/// # Returns
///
/// Decoded UTF-8 [`String`].
///
/// # Safety
///
/// When non-null, `bstr` must have been allocated via `SysAllocString` / `SysAllocStringLen`.
#[must_use]
pub unsafe fn decode_bstr(bstr: BSTR) -> String {
    if bstr.is_null() {
        return String::new();
    }
    // SAFETY: Caller guarantees non-null `bstr` points to a valid length-prefixed `BSTR`.
    let len = unsafe { SysStringLen(bstr) } as usize;
    // SAFETY: `bstr` was allocated with `len` `u16` code units preceded by its 4-byte byte length.
    let units = unsafe { slice::from_raw_parts(bstr.cast_const(), len) };
    String::from_utf16_lossy(units)
}

impl VARIANT {
    /// Creates an uninitialized `VT_EMPTY` [`VARIANT`].
    ///
    /// # Returns
    ///
    /// Newly constructed empty [`VARIANT`].
    #[must_use]
    pub const fn new_empty() -> Self {
        Self {
            vt: VARENUM::VtEmpty as u16,
            w_reserved_1: 0,
            w_reserved_2: 0,
            w_reserved_3: 0,
            data: [0; 8],
        }
    }

    /// Creates a `VT_NULL` [`VARIANT`].
    ///
    /// # Returns
    ///
    /// Newly constructed null [`VARIANT`].
    #[must_use]
    pub const fn new_null() -> Self {
        Self {
            vt: VARENUM::VtNull as u16,
            w_reserved_1: 0,
            w_reserved_2: 0,
            w_reserved_3: 0,
            data: [0; 8],
        }
    }

    /// Creates a `VT_BOOL` [`VARIANT`].
    ///
    /// # Arguments
    ///
    /// * `val` - Boolean payload (`true` encodes as `-1`, `false` as `0`).
    ///
    /// # Returns
    ///
    /// Newly constructed boolean [`VARIANT`].
    #[must_use]
    pub const fn new_bool(val: bool) -> Self {
        let raw = if val { VARIANT_TRUE } else { VARIANT_FALSE }.to_ne_bytes();
        let mut data = [0u8; 8];
        data[0] = raw[0];
        data[1] = raw[1];
        Self {
            vt: VARENUM::VtBool as u16,
            w_reserved_1: 0,
            w_reserved_2: 0,
            w_reserved_3: 0,
            data,
        }
    }

    /// Creates a `VT_I2` [`VARIANT`].
    ///
    /// # Arguments
    ///
    /// * `val` - Signed 16-bit integer.
    ///
    /// # Returns
    ///
    /// Newly constructed `VT_I2` [`VARIANT`].
    #[must_use]
    pub const fn new_i2(val: i16) -> Self {
        let raw = val.to_ne_bytes();
        let mut data = [0u8; 8];
        data[0] = raw[0];
        data[1] = raw[1];
        Self {
            vt: VARENUM::VtI2 as u16,
            w_reserved_1: 0,
            w_reserved_2: 0,
            w_reserved_3: 0,
            data,
        }
    }

    /// Creates a `VT_I4` [`VARIANT`].
    ///
    /// # Arguments
    ///
    /// * `val` - Signed 32-bit integer.
    ///
    /// # Returns
    ///
    /// Newly constructed `VT_I4` [`VARIANT`].
    #[must_use]
    pub const fn new_i4(val: i32) -> Self {
        let raw = val.to_ne_bytes();
        let mut data = [0u8; 8];
        data[0] = raw[0];
        data[1] = raw[1];
        data[2] = raw[2];
        data[3] = raw[3];
        Self {
            vt: VARENUM::VtI4 as u16,
            w_reserved_1: 0,
            w_reserved_2: 0,
            w_reserved_3: 0,
            data,
        }
    }

    /// Creates a `VT_UI4` [`VARIANT`].
    ///
    /// # Arguments
    ///
    /// * `val` - Unsigned 32-bit integer.
    ///
    /// # Returns
    ///
    /// Newly constructed `VT_UI4` [`VARIANT`].
    #[must_use]
    pub const fn new_ui4(val: u32) -> Self {
        let raw = val.to_ne_bytes();
        let mut data = [0u8; 8];
        data[0] = raw[0];
        data[1] = raw[1];
        data[2] = raw[2];
        data[3] = raw[3];
        Self {
            vt: VARENUM::VtUi4 as u16,
            w_reserved_1: 0,
            w_reserved_2: 0,
            w_reserved_3: 0,
            data,
        }
    }

    /// Allocates a length-prefixed `BSTR` via `SysAllocString` and wraps it in a `VT_BSTR` [`VARIANT`].
    ///
    /// # Arguments
    ///
    /// * `text` - UTF-8 text to encode as UTF-16LE `BSTR`.
    ///
    /// # Returns
    ///
    /// Newly constructed `VT_BSTR` [`VARIANT`] owning the `BSTR` allocation.
    #[must_use]
    pub fn new_bstr(text: &str) -> Self {
        let mut utf16: Vec<u16> = text.encode_utf16().collect();
        utf16.push(0);
        // SAFETY: `utf16` is a valid stack/heap buffer terminated with a trailing `0u16` NUL unit.
        let bstr = unsafe { SysAllocString(utf16.as_ptr()) };
        Self::from_raw_ptr(VARENUM::VtBstr as u16, bstr.cast::<c_void>())
    }

    /// Wraps a `*mut IDispatch` pointer in a `VT_DISPATCH` [`VARIANT`].
    ///
    /// # Arguments
    ///
    /// * `ptr` - Live `*mut IDispatch` pointer (or `NULL`).
    ///
    /// # Returns
    ///
    /// Newly constructed `VT_DISPATCH` [`VARIANT`].
    #[must_use]
    pub fn new_dispatch(ptr: *mut IDispatch) -> Self {
        Self::from_raw_ptr(VARENUM::VtDispatch as u16, ptr.cast::<c_void>())
    }

    /// Wraps a `*mut IUnknown` pointer in a `VT_UNKNOWN` [`VARIANT`].
    ///
    /// # Arguments
    ///
    /// * `ptr` - Live `*mut IUnknown` pointer (or `NULL`).
    ///
    /// # Returns
    ///
    /// Newly constructed `VT_UNKNOWN` [`VARIANT`].
    #[must_use]
    pub fn new_unknown(ptr: *mut IUnknown) -> Self {
        Self::from_raw_ptr(VARENUM::VtUnknown as u16, ptr.cast::<c_void>())
    }

    /// Constructs a `VT_BYREF | base_vt` [`VARIANT`] referencing `target`.
    ///
    /// # Arguments
    ///
    /// * `base_vt` - Underlying `VARENUM` tag (e.g. `VARENUM::VtI4 as u16`).
    /// * `target` - Raw pointer to the referenced storage.
    ///
    /// # Returns
    ///
    /// Newly constructed `VT_BYREF` [`VARIANT`].
    #[must_use]
    pub fn new_byref(base_vt: u16, target: *const c_void) -> Self {
        Self::from_raw_ptr(base_vt | VT_BYREF, target.cast_mut())
    }

    /// Encodes a pointer address into the 8-byte union payload.
    fn from_raw_ptr(vt: u16, ptr: *mut c_void) -> Self {
        let addr_bytes = (ptr as usize).to_ne_bytes();
        let mut data = [0u8; 8];
        for (dst, &src) in data.iter_mut().zip(addr_bytes.iter()) {
            *dst = src;
        }
        Self {
            vt,
            w_reserved_1: 0,
            w_reserved_2: 0,
            w_reserved_3: 0,
            data,
        }
    }

    /// Decodes a `usize` pointer address from the 8-byte union payload.
    fn raw_ptr_usize(&self) -> usize {
        let mut buf = [0u8; size_of::<usize>()];
        for (dst, &src) in buf.iter_mut().zip(self.data.iter()) {
            *dst = src;
        }
        usize::from_ne_bytes(buf)
    }

    /// Decodes the first 2 bytes of `self.data` as `i16`.
    const fn raw_i16(&self) -> i16 {
        i16::from_ne_bytes([self.data[0], self.data[1]])
    }

    /// Decodes the first 4 bytes of `self.data` as `i32`.
    const fn raw_i32(&self) -> i32 {
        i32::from_ne_bytes([self.data[0], self.data[1], self.data[2], self.data[3]])
    }

    /// Decodes the first 4 bytes of `self.data` as `u32`.
    const fn raw_u32(&self) -> u32 {
        u32::from_ne_bytes([self.data[0], self.data[1], self.data[2], self.data[3]])
    }

    /// Extracts a `bool` if `self.vt == VT_BOOL`.
    ///
    /// # Returns
    ///
    /// `Some(bool)` when `VT_BOOL`, or `None` otherwise.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        (self.vt == VARENUM::VtBool as u16).then(|| self.raw_i16() != 0)
    }

    /// Extracts an `i16` if `self.vt == VT_I2`.
    ///
    /// # Returns
    ///
    /// `Some(i16)` when `VT_I2`, or `None` otherwise.
    #[must_use]
    pub fn as_i2(&self) -> Option<i16> {
        (self.vt == VARENUM::VtI2 as u16).then(|| self.raw_i16())
    }

    /// Extracts an `i32` if `self.vt == VT_I4`.
    ///
    /// # Returns
    ///
    /// `Some(i32)` when `VT_I4`, or `None` otherwise.
    #[must_use]
    pub fn as_i4(&self) -> Option<i32> {
        (self.vt == VARENUM::VtI4 as u16).then(|| self.raw_i32())
    }

    /// Extracts a `u32` if `self.vt == VT_UI4`.
    ///
    /// # Returns
    ///
    /// `Some(u32)` when `VT_UI4`, or `None` otherwise.
    #[must_use]
    pub fn as_ui4(&self) -> Option<u32> {
        (self.vt == VARENUM::VtUi4 as u16).then(|| self.raw_u32())
    }

    /// Extracts a raw `BSTR` pointer if `self.vt == VT_BSTR`.
    ///
    /// # Returns
    ///
    /// `Some(BSTR)` when `VT_BSTR`, or `None` otherwise.
    #[must_use]
    pub fn as_bstr(&self) -> Option<BSTR> {
        (self.vt == VARENUM::VtBstr as u16).then(|| self.raw_ptr_usize() as BSTR)
    }

    /// Extracts a raw `*mut IDispatch` pointer if `self.vt == VT_DISPATCH`.
    ///
    /// # Returns
    ///
    /// `Some(*mut IDispatch)` when `VT_DISPATCH`, or `None` otherwise.
    #[must_use]
    pub fn as_dispatch(&self) -> Option<*mut IDispatch> {
        (self.vt == VARENUM::VtDispatch as u16).then(|| self.raw_ptr_usize() as *mut IDispatch)
    }

    /// Extracts a raw `*mut IUnknown` pointer if `self.vt == VT_UNKNOWN`.
    ///
    /// # Returns
    ///
    /// `Some(*mut IUnknown)` when `VT_UNKNOWN`, or `None` otherwise.
    #[must_use]
    pub fn as_unknown(&self) -> Option<*mut IUnknown> {
        (self.vt == VARENUM::VtUnknown as u16).then(|| self.raw_ptr_usize() as *mut IUnknown)
    }

    /// Marshals this OLE [`VARIANT`] (including `VT_BYREF` indirection) into a safe [`ComArg`].
    ///
    /// # Returns
    ///
    /// Unpacked [`ComArg`] value.
    ///
    /// # Safety
    ///
    /// Any pointers stored inside `VT_BSTR`, `VT_DISPATCH`, `VT_UNKNOWN`, or `VT_BYREF` variants
    /// must either be null or point to valid readable values matching `self.vt`.
    #[must_use]
    pub unsafe fn to_com_arg(&self) -> ComArg {
        let is_byref = (self.vt & VT_BYREF) != 0;
        let base_vt = self.vt & !VT_BYREF;

        if is_byref {
            let addr = self.raw_ptr_usize();
            if addr == 0 {
                return ComArg::Empty;
            }
            // SAFETY: Non-zero `VT_BYREF` pointer validated by caller contract for `base_vt`.
            return unsafe {
                match base_vt {
                    x if x == VARENUM::VtBool as u16 => ComArg::Bool(*(addr as *const i16) != 0),
                    x if x == VARENUM::VtI2 as u16 => ComArg::Int(i64::from(*(addr as *const i16))),
                    x if x == VARENUM::VtI4 as u16 || x == VARENUM::VtError as u16 => {
                        ComArg::Int(i64::from(*(addr as *const i32)))
                    }
                    x if x == VARENUM::VtUi4 as u16 => {
                        ComArg::Int(i64::from(*(addr as *const u32)))
                    }
                    x if x == VARENUM::VtBstr as u16 => {
                        ComArg::Str(decode_bstr(*(addr as *const BSTR)))
                    }
                    x if x == VARENUM::VtDispatch as u16 => {
                        ComArg::Dispatch(*(addr as *const *mut IDispatch))
                    }
                    x if x == VARENUM::VtUnknown as u16 => {
                        ComArg::Unknown(*(addr as *const *mut IUnknown))
                    }
                    x if x == VARENUM::VtVariant as u16 => (*(addr as *const Self)).to_com_arg(),
                    _ => ComArg::Empty,
                }
            };
        }

        match base_vt {
            x if x == VARENUM::VtBool as u16 => ComArg::Bool(self.raw_i16() != 0),
            x if x == VARENUM::VtI2 as u16 => ComArg::Int(i64::from(self.raw_i16())),
            x if x == VARENUM::VtI4 as u16 || x == VARENUM::VtError as u16 => {
                ComArg::Int(i64::from(self.raw_i32()))
            }
            x if x == VARENUM::VtUi4 as u16 => ComArg::Int(i64::from(self.raw_u32())),
            x if x == VARENUM::VtBstr as u16 => {
                // SAFETY: `VT_BSTR` payload pointer satisfies `decode_bstr` caller contract.
                ComArg::Str(unsafe { decode_bstr(self.raw_ptr_usize() as BSTR) })
            }
            x if x == VARENUM::VtDispatch as u16 => {
                ComArg::Dispatch(self.raw_ptr_usize() as *mut IDispatch)
            }
            x if x == VARENUM::VtUnknown as u16 => {
                ComArg::Unknown(self.raw_ptr_usize() as *mut IUnknown)
            }
            _ => ComArg::Empty,
        }
    }

    /// Releases owned `BSTR` or COM interface references and resets `self` to `VT_EMPTY`.
    ///
    /// # Safety
    ///
    /// If `self` holds an owned `VT_BSTR`, `VT_DISPATCH`, or `VT_UNKNOWN`, its pointer must be null
    /// or valid for `SysFreeString` / `IUnknown::Release`.
    pub unsafe fn clear(&mut self) {
        if self.vt == VARENUM::VtBstr as u16 {
            let bstr = self.raw_ptr_usize() as BSTR;
            if !bstr.is_null() {
                // SAFETY: Caller of `VARIANT::clear` guarantees owned `VT_BSTR` pointers are valid for `SysFreeString`.
                unsafe {
                    SysFreeString(bstr);
                }
            }
        } else if self.vt == VARENUM::VtDispatch as u16 || self.vt == VARENUM::VtUnknown as u16 {
            let unk = self.raw_ptr_usize() as *mut IUnknown;
            if !unk.is_null() {
                // SAFETY: Non-null `IUnknown` / `IDispatch` carries `lpVtbl` at offset 0.
                unsafe {
                    let vtbl = (*unk).lpVtbl;
                    if !vtbl.is_null() {
                        std::hint::black_box(((*vtbl).Release)(unk));
                    }
                }
            }
        }
        *self = Self::new_empty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::installer::InstallerCOM;
    use std::ptr;

    /// Verifies direct `VARIANT` value construction, extraction, and `ComArg` coercions.
    #[test]
    fn test_com_variant_direct_values() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let empty = VARIANT::new_empty();
        let null_v = VARIANT::new_null();
        let b_true = VARIANT::new_bool(true);
        let b_false = VARIANT::new_bool(false);
        let i2 = VARIANT::new_i2(-123);
        let i4 = VARIANT::new_i4(42);
        let mut scode_v = VARIANT::new_i4(-2_147_024_809);
        scode_v.vt = VARENUM::VtError as u16;
        let ui4 = VARIANT::new_ui4(3_000_000_000);
        let mut bstr_v = VARIANT::new_bstr("Hello BSTR");
        let disp_v = VARIANT::new_dispatch(ptr::null_mut());
        let unk_v = VARIANT::new_unknown(ptr::null_mut());

        assert_eq!(b_true.as_bool(), Some(true));
        assert_eq!(b_false.as_bool(), Some(false));
        assert_eq!(empty.as_bool(), None);
        assert_eq!(i2.as_i2(), Some(-123));
        assert_eq!(empty.as_i2(), None);
        assert_eq!(i4.as_i4(), Some(42));
        assert_eq!(empty.as_i4(), None);
        assert_eq!(ui4.as_ui4(), Some(3_000_000_000));
        assert_eq!(empty.as_ui4(), None);
        assert!(bstr_v.as_bstr().is_some());
        assert_eq!(empty.as_bstr(), None);
        assert_eq!(disp_v.as_dispatch(), Some(ptr::null_mut()));
        assert_eq!(empty.as_dispatch(), None);
        assert_eq!(unk_v.as_unknown(), Some(ptr::null_mut()));
        assert_eq!(empty.as_unknown(), None);

        // SAFETY: All `VARIANT` values above were constructed from valid stack/heap values.
        unsafe {
            assert_eq!(empty.to_com_arg(), ComArg::Empty);
            assert_eq!(null_v.to_com_arg(), ComArg::Empty);
            assert_eq!(b_true.to_com_arg(), ComArg::Bool(true));
            assert_eq!(b_false.to_com_arg(), ComArg::Bool(false));
            assert_eq!(i2.to_com_arg(), ComArg::Int(-123));
            assert_eq!(i4.to_com_arg(), ComArg::Int(42));
            assert_eq!(scode_v.to_com_arg(), ComArg::Int(-2_147_024_809));
            assert_eq!(ui4.to_com_arg(), ComArg::Int(3_000_000_000));
            assert_eq!(bstr_v.to_com_arg(), ComArg::Str("Hello BSTR".to_string()));
            assert_eq!(disp_v.to_com_arg(), ComArg::Dispatch(ptr::null_mut()));
            assert_eq!(unk_v.to_com_arg(), ComArg::Unknown(ptr::null_mut()));
            assert_eq!(decode_bstr(ptr::null_mut()), "");

            assert_eq!(ComArg::Bool(true).as_i32(), Some(1));
            assert_eq!(ComArg::Str("99".to_string()).as_i32(), Some(99));
            assert_eq!(ComArg::Empty.as_i32(), None);
            assert_eq!(ComArg::Int(7).as_string(), Some("7".to_string()));
            assert_eq!(ComArg::Bool(true).as_string(), Some("1".to_string()));
            assert_eq!(ComArg::Bool(false).as_string(), Some("0".to_string()));
            assert_eq!(ComArg::Empty.as_string(), Some(String::new()));
            assert_eq!(ComArg::Unknown(ptr::null_mut()).as_string(), None);
            assert_eq!(ComArg::Empty.as_dispatch(), None);
            assert_eq!(
                ComArg::Dispatch(ptr::null_mut()).as_dispatch(),
                Some(ptr::null_mut())
            );
            bstr_v.clear();
            assert_eq!(bstr_v.vt, VARENUM::VtEmpty as u16);
        }
    }

    /// Verifies `VT_BYREF` indirection across all supported `VARENUM` tags and `VARIANT::clear`.
    #[test]
    fn test_com_variant_byref_and_clear() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let i4 = VARIANT::new_i4(42);
        let mut bstr_v = VARIANT::new_bstr("Hello BSTR");

        // SAFETY: All `VT_BYREF` pointers reference live stack/heap variables for this test's scope.
        unsafe {
            let byref_flag_true: i16 = VARIANT_TRUE;
            let byref_flag_false: i16 = VARIANT_FALSE;
            let byref_short: i16 = -77;
            let byref_signed: i32 = 1234;
            let byref_scode: i32 = -55;
            let byref_unsigned: u32 = 9000;
            let raw_bstr = bstr_v.as_bstr().unwrap_or(ptr::null_mut());
            let raw_disp: *mut IDispatch = ptr::null_mut();
            let raw_unk: *mut IUnknown = ptr::null_mut();

            assert_eq!(
                VARIANT::new_byref(VARENUM::VtBool as u16, (&raw const byref_flag_true).cast())
                    .to_com_arg(),
                ComArg::Bool(true)
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtBool as u16, (&raw const byref_flag_false).cast())
                    .to_com_arg(),
                ComArg::Bool(false)
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtI2 as u16, (&raw const byref_short).cast())
                    .to_com_arg(),
                ComArg::Int(-77)
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtI4 as u16, (&raw const byref_signed).cast())
                    .to_com_arg(),
                ComArg::Int(1234)
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtError as u16, (&raw const byref_scode).cast())
                    .to_com_arg(),
                ComArg::Int(-55)
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtUi4 as u16, (&raw const byref_unsigned).cast())
                    .to_com_arg(),
                ComArg::Int(9000)
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtBstr as u16, (&raw const raw_bstr).cast())
                    .to_com_arg(),
                ComArg::Str("Hello BSTR".to_string())
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtDispatch as u16, (&raw const raw_disp).cast())
                    .to_com_arg(),
                ComArg::Dispatch(ptr::null_mut())
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtUnknown as u16, (&raw const raw_unk).cast())
                    .to_com_arg(),
                ComArg::Unknown(ptr::null_mut())
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtVariant as u16, (&raw const i4).cast()).to_com_arg(),
                ComArg::Int(42)
            );
            assert_eq!(
                VARIANT::new_byref(VARENUM::VtI4 as u16, ptr::null()).to_com_arg(),
                ComArg::Empty
            );
            assert_eq!(
                VARIANT::new_byref(999, (&raw const byref_signed).cast()).to_com_arg(),
                ComArg::Empty
            );

            // Exercise all `VARIANT::clear` branches (null BSTR, null COM, null vtbl, real COM Release).
            let mut null_bstr_v = VARIANT::from_raw_ptr(VARENUM::VtBstr as u16, ptr::null_mut());
            null_bstr_v.clear();
            let mut null_disp_v = VARIANT::new_dispatch(ptr::null_mut());
            null_disp_v.clear();
            let mut dummy_unk = IUnknown {
                lpVtbl: ptr::null(),
            };
            let mut null_vtbl_disp = VARIANT::new_dispatch((&raw mut dummy_unk).cast());
            null_vtbl_disp.clear();
            let mut live_inst_v = VARIANT::new_dispatch(InstallerCOM::new_dispatch());
            live_inst_v.clear();
            let mut live_unk_v = VARIANT::new_unknown(InstallerCOM::new_dispatch().cast());
            live_unk_v.clear();
            bstr_v.clear();
            assert_eq!(bstr_v.vt, VARENUM::VtEmpty as u16);
        }
    }
}
