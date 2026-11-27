//! Native CFB-backed `IStorage` implementation.

use crate::com::storage::{IEnumSTATSTG, IStorage, IStorageVtbl, SNB};
use crate::com::stream::{IStream, STATSTG};
use crate::com::util::ComVTableBuilder;
use crate::com::{IUnknown, IUnknownVtbl, GUID, HRESULT, S_OK, ULONG};
use crate::error::STG_E_FILENOTFOUND;
use msi::cfb::reader::CfbReader;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

/// A native implementation of `IStorage` over an `msi::cfb::reader::CfbReader`.
#[repr(C)]
#[derive(Debug)]
pub struct NativeStorage {
    /// `VTable` pointer must be first.
    pub lp_vtbl: *const IStorageVtbl,
    /// Reference count.
    pub ref_count: AtomicU32,
    /// Underlying CFB reader (if opened for reading).
    pub reader: Option<CfbReader>,
}

impl NativeStorage {
    /// Allocates a new heap-backed native `IStorage` with initial reference count `1`.
    ///
    /// # Arguments
    ///
    /// * `reader` - Optional CFB container reader backing `OpenStream` queries.
    ///
    /// # Returns
    ///
    /// Heap-allocated [`NativeStorage`] registered with the module active-object counter.
    #[must_use]
    pub fn new(reader: Option<CfbReader>) -> Box<Self> {
        crate::com::dll::increment_com_object_count();
        Box::new(Self {
            lp_vtbl: &raw const NATIVE_STORAGE_VTBL,
            ref_count: AtomicU32::new(1),
            reader,
        })
    }
}

impl Default for NativeStorage {
    fn default() -> Self {
        Self {
            lp_vtbl: &raw const NATIVE_STORAGE_VTBL,
            ref_count: AtomicU32::new(1),
            reader: None,
        }
    }
}

impl crate::com::util::ComObject for NativeStorage {
    fn add_ref(&self) -> ULONG {
        self.ref_count
            .fetch_add(1, Ordering::SeqCst)
            .saturating_add(1)
    }
    fn release(&self) -> ULONG {
        let prev = self.ref_count.fetch_sub(1, Ordering::SeqCst);
        if prev == 0 {
            self.ref_count.store(0, Ordering::SeqCst);
            return 0;
        }
        prev.saturating_sub(1)
    }
}

/// `IStorage::CreateStream` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` on read-only [`NativeStorage`].
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn create_stream(
    _this: *mut IStorage,
    _pwcs_name: *const u16,
    _grf_mode: u32,
    _reserved1: u32,
    _reserved2: u32,
    _ppstm: *mut *mut IStream,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStorage::OpenStream` `VTable` entry point reading a stream from the backing [`CfbReader`].
///
/// # Arguments
///
/// * `this` - Pointer to the [`NativeStorage`] `IStorage` interface.
/// * `pwcs_name` - Null-terminated UTF-16 stream name.
/// * `ppstm` - Output pointer receiving the newly allocated [`IStream`].
///
/// # Returns
///
/// `S_OK` on success, `E_POINTER` on null pointers, or `STG_E_FILENOTFOUND` when absent.
///
/// # Safety
///
/// `this` must point to a live [`NativeStorage`], `pwcs_name` must be null or NUL-terminated UTF-16, and `ppstm` must be null or writable.
unsafe extern "system" fn open_stream(
    this: *mut IStorage,
    pwcs_name: *const u16,
    _reserved1: *mut c_void,
    _grf_mode: u32,
    _reserved2: u32,
    ppstm: *mut *mut IStream,
) -> HRESULT {
    if pwcs_name.is_null() || ppstm.is_null() {
        return crate::com::E_POINTER;
    }

    // SAFETY: Caller guarantees `this` points to a valid `NativeStorage` and `pwcs_name` is NUL-terminated UTF-16.
    let (reader, name_str) = unsafe {
        let obj = &mut *(this.cast::<NativeStorage>());
        let Some(reader) = obj.reader.as_ref() else {
            return crate::error::E_FAIL;
        };

        let mut len = 0;
        while *pwcs_name.add(len) != 0 {
            len = len.saturating_add(1);
        }
        let name_slice = std::slice::from_raw_parts(pwcs_name, len);
        (reader, String::from_utf16_lossy(name_slice))
    };

    reader
        .read_stream(&name_str)
        .map_or(STG_E_FILENOTFOUND, |data| {
            let stream = crate::com::impls::stream_impl::NativeStream::new(data);
            // SAFETY: Validated `ppstm` is non-null writable output pointer.
            unsafe {
                *ppstm = Box::into_raw(stream).cast::<IStream>();
            }
            S_OK
        })
}

/// `IStorage::CreateStorage` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` on read-only [`NativeStorage`].
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn create_storage(
    _this: *mut IStorage,
    _pwcs_name: *const u16,
    _grf_mode: u32,
    _reserved1: u32,
    _reserved2: u32,
    _ppstg: *mut *mut IStorage,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStorage::OpenStorage` `VTable` entry point.
///
/// # Returns
///
/// `STG_E_FILENOTFOUND` when sub-storage is absent.
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn open_storage(
    _this: *mut IStorage,
    _pwcs_name: *const u16,
    _pstg_priority: *mut IStorage,
    _grf_mode: u32,
    _snb_exclude: SNB,
    _reserved: u32,
    _ppstg: *mut *mut IStorage,
) -> HRESULT {
    STG_E_FILENOTFOUND
}

/// `IStorage::CopyTo` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` (copying storages unsupported).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn copy_to(
    _this: *mut IStorage,
    _ciid_exclude: u32,
    _rgiid_exclude: *const GUID,
    _snb_exclude: SNB,
    _pstg_dest: *mut IStorage,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStorage::MoveElementTo` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` on read-only [`NativeStorage`].
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn move_element_to(
    _this: *mut IStorage,
    _pwcs_name: *const u16,
    _pstg_dest: *mut IStorage,
    _pwcs_new_name: *const u16,
    _grf_flags: u32,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStorage::Commit` `VTable` entry point.
///
/// # Returns
///
/// `S_OK` (no-op commit on read-only storage).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn commit(_this: *mut IStorage, _grf_commit_flags: u32) -> HRESULT {
    S_OK
}

/// `IStorage::Revert` `VTable` entry point.
///
/// # Returns
///
/// `S_OK` (no-op revert on read-only storage).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn revert(_this: *mut IStorage) -> HRESULT {
    S_OK
}

/// `IStorage::EnumElements` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` (element enumeration unsupported).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn enum_elements(
    _this: *mut IStorage,
    _reserved1: u32,
    _reserved2: *mut c_void,
    _reserved3: u32,
    _ppenum: *mut *mut IEnumSTATSTG,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStorage::DestroyElement` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` on read-only [`NativeStorage`].
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn destroy_element(
    _this: *mut IStorage,
    _pwcs_name: *const u16,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStorage::RenameElement` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` on read-only [`NativeStorage`].
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn rename_element(
    _this: *mut IStorage,
    _pwcs_old_name: *const u16,
    _pwcs_new_name: *const u16,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStorage::SetElementTimes` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` on read-only [`NativeStorage`].
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn set_element_times(
    _this: *mut IStorage,
    _pwcs_name: *const u16,
    _pctime: *const u64,
    _patime: *const u64,
    _pmtime: *const u64,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStorage::SetClass` `VTable` entry point.
///
/// # Returns
///
/// `S_OK`.
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn set_class(_this: *mut IStorage, _clsid: *const GUID) -> HRESULT {
    S_OK
}

/// `IStorage::SetStateBits` `VTable` entry point.
///
/// # Returns
///
/// `S_OK`.
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn set_state_bits(
    _this: *mut IStorage,
    _grf_state_bits: u32,
    _grf_mask: u32,
) -> HRESULT {
    S_OK
}

/// `IStorage::Stat` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` (metadata stat unsupported).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStorage`] `VTable`.
const unsafe extern "system" fn stat(
    _this: *mut IStorage,
    _pstatstg: *mut STATSTG,
    _grf_stat_flag: u32,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IUnknown::QueryInterface` `VTable` entry point for [`NativeStorage`].
///
/// # Returns
///
/// `E_NOINTERFACE` for unimplemented auxiliary interfaces.
///
/// # Safety
///
/// COM caller must invoke via a valid [`IUnknown`] `VTable`.
const unsafe extern "system" fn query_interface(
    _this: *mut IUnknown,
    _riid: *const GUID,
    _ppv_object: *mut *mut c_void,
) -> HRESULT {
    crate::com::E_NOINTERFACE
}

/// Static COM `VTable` instance for [`NativeStorage`].
static NATIVE_STORAGE_VTBL: IStorageVtbl = IStorageVtbl {
    parent: IUnknownVtbl {
        QueryInterface: query_interface,
        AddRef: ComVTableBuilder::add_ref::<NativeStorage>,
        Release: ComVTableBuilder::release::<NativeStorage>,
    },
    CreateStream: create_stream,
    OpenStream: open_stream,
    CreateStorage: create_storage,
    OpenStorage: open_storage,
    CopyTo: copy_to,
    MoveElementTo: move_element_to,
    Commit: commit,
    Revert: revert,
    EnumElements: enum_elements,
    DestroyElement: destroy_element,
    RenameElement: rename_element,
    SetElementTimes: set_element_times,
    SetClass: set_class,
    SetStateBits: set_state_bits,
    Stat: stat,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::util::ComObject;

    /// Exercises reference counting, `QueryInterface`, and stream/sub-storage stubs on an empty [`NativeStorage`].
    fn assert_empty_storage_stream_and_storage_stubs(storage: &mut NativeStorage) {
        let ptr = std::ptr::from_mut(storage).cast::<IStorage>();
        let unk = ptr.cast::<IUnknown>();

        // SAFETY: `ptr`, `unk`, and `raw_stg_unk` point to live `NativeStorage` instances.
        unsafe {
            let boxed_stg = NativeStorage::new(None);
            let raw_stg_unk = Box::into_raw(boxed_stg).cast::<IUnknown>();
            assert_eq!(((*(*raw_stg_unk).lpVtbl).AddRef)(raw_stg_unk), 2);
            assert_eq!(((*(*raw_stg_unk).lpVtbl).Release)(raw_stg_unk), 1);
            assert_eq!(((*(*raw_stg_unk).lpVtbl).Release)(raw_stg_unk), 0);

            assert_eq!(
                query_interface(unk, std::ptr::null(), std::ptr::null_mut()),
                crate::com::E_NOINTERFACE
            );

            assert_eq!(
                create_stream(ptr, std::ptr::null(), 0, 0, 0, std::ptr::null_mut()),
                crate::error::E_FAIL
            );

            assert_eq!(
                open_stream(
                    ptr,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    std::ptr::null_mut()
                ),
                crate::com::E_POINTER
            );
            assert_eq!(
                open_stream(
                    ptr,
                    [0u16].as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    &mut std::ptr::null_mut()
                ),
                crate::error::E_FAIL
            );

            assert_eq!(
                create_storage(ptr, std::ptr::null(), 0, 0, 0, std::ptr::null_mut()),
                crate::error::E_FAIL
            );
            assert_eq!(
                open_storage(
                    ptr,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut()
                ),
                STG_E_FILENOTFOUND
            );
        }
    }

    /// Exercises element mutation, state, and enumeration stubs on an empty [`NativeStorage`].
    fn assert_empty_storage_mutation_stubs(storage: &mut NativeStorage) {
        let ptr = std::ptr::from_mut(storage).cast::<IStorage>();
        // SAFETY: `ptr` points to a live `NativeStorage` and stub entry points handle null arguments.
        unsafe {
            assert_eq!(
                copy_to(
                    ptr,
                    0,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                crate::error::E_FAIL
            );
            assert_eq!(
                move_element_to(
                    ptr,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    0
                ),
                crate::error::E_FAIL
            );
            assert_eq!(commit(ptr, 0), S_OK);
            assert_eq!(revert(ptr), S_OK);
            assert_eq!(
                enum_elements(ptr, 0, std::ptr::null_mut(), 0, std::ptr::null_mut()),
                crate::error::E_FAIL
            );
            assert_eq!(destroy_element(ptr, std::ptr::null()), crate::error::E_FAIL);
            assert_eq!(
                rename_element(ptr, std::ptr::null(), std::ptr::null()),
                crate::error::E_FAIL
            );
            assert_eq!(
                set_element_times(
                    ptr,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null()
                ),
                crate::error::E_FAIL
            );
            assert_eq!(set_class(ptr, std::ptr::null()), S_OK);
            assert_eq!(set_state_bits(ptr, 0, 0), S_OK);
            assert_eq!(stat(ptr, std::ptr::null_mut(), 0), crate::error::E_FAIL);
        }
    }

    /// Exercises `IStorage::OpenStream` against a `CFB`-backed [`NativeStorage`] and null-pointer error paths.
    fn assert_cfb_backed_storage_open_stream(empty_storage: &mut NativeStorage) {
        let ptr = std::ptr::from_mut(empty_storage).cast::<IStorage>();
        let cfb_data_vec = {
            let mut writer = msi::cfb::writer::CfbWriter::new(msi::cfb::header::CfbVersion::V3);
            assert!(writer
                .add_stream("\u{0005}SummaryInformation", b"content")
                .is_ok());
            writer.build()
        };
        let cfb_data = &cfb_data_vec;
        let valid_storage = NativeStorage::new(CfbReader::new(cfb_data).ok());
        let valid_ptr = Box::into_raw(valid_storage).cast::<IStorage>();

        // SAFETY: `valid_ptr` and `ptr` point to valid `NativeStorage` objects and stream names are NUL-terminated.
        unsafe {
            let name: Vec<u16> = "\u{0005}SummaryInformation\0".encode_utf16().collect();
            let mut pstm = std::ptr::null_mut();
            assert_eq!(
                open_stream(
                    valid_ptr,
                    name.as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    &raw mut pstm
                ),
                S_OK
            );
            assert!(!pstm.is_null());
            let pstm_unk = pstm.cast::<IUnknown>();
            assert_eq!(((*(*pstm_unk).lpVtbl).Release)(pstm_unk), 0);

            assert_eq!(
                open_stream(
                    ptr,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    &raw mut pstm
                ),
                crate::com::E_POINTER
            );
            assert_eq!(
                open_stream(
                    ptr,
                    name.as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    std::ptr::null_mut()
                ),
                crate::com::E_POINTER
            );

            let bad_name: Vec<u16> = "NonExistent\0".encode_utf16().collect();
            assert_eq!(
                open_stream(
                    valid_ptr,
                    bad_name.as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    0,
                    &raw mut pstm
                ),
                STG_E_FILENOTFOUND
            );
            let valid_unk = valid_ptr.cast::<IUnknown>();
            assert_eq!(((*(*valid_unk).lpVtbl).Release)(valid_unk), 0);
        }
    }

    /// Verifies [`NativeStorage`] `COM` `VTable` dispatch, `CFB` stream opening, and `DllCanUnloadNow`.
    #[test]
    fn test_native_storage_com() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut storage = NativeStorage::default();

        assert_eq!(storage.add_ref(), 2);
        assert_eq!(storage.release(), 1);
        assert_eq!(storage.release(), 0);
        assert_eq!(storage.release(), 0);

        assert_empty_storage_stream_and_storage_stubs(&mut storage);
        assert_empty_storage_mutation_stubs(&mut storage);
        assert_cfb_backed_storage_open_stream(&mut storage);

        assert_eq!(crate::com::dll::DllCanUnloadNow(), S_OK);
    }
}
