//! Native CFB-backed `IStream` implementation.

use crate::com::stream::{IStream, IStreamVtbl, LARGE_INTEGER, STATSTG, ULARGE_INTEGER};
use crate::com::util::ComVTableBuilder;
use crate::com::{IUnknown, IUnknownVtbl, GUID, HRESULT, S_OK, ULONG};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

/// A native implementation of `IStream` over a `Vec<u8>`.
#[repr(C)]
#[derive(Debug)]
pub struct NativeStream {
    /// `VTable` pointer must be first.
    pub lp_vtbl: *const IStreamVtbl,
    /// Reference count.
    pub ref_count: AtomicU32,
    /// Underlying stream data.
    pub data: Vec<u8>,
    /// Current seek offset.
    pub offset: u64,
}

impl NativeStream {
    /// Allocates a new heap-backed native `IStream` with initial reference count `1`.
    ///
    /// # Arguments
    ///
    /// * `data` - In-memory stream byte payload served by `IStream::Read` and `IStream::Seek`.
    ///
    /// # Returns
    ///
    /// Heap-allocated [`NativeStream`] registered with the module active-object counter.
    #[must_use]
    pub fn new(data: Vec<u8>) -> Box<Self> {
        crate::com::dll::increment_com_object_count();
        Box::new(Self {
            lp_vtbl: &raw const NATIVE_STREAM_VTBL,
            ref_count: AtomicU32::new(1),
            data,
            offset: 0,
        })
    }
}

impl crate::com::util::ComObject for NativeStream {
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

/// `IStream::Read` `VTable` entry point reading bytes from the in-memory stream buffer.
///
/// # Arguments
///
/// * `this` - Pointer to the [`NativeStream`] `IStream` interface.
/// * `pv` - Destination byte buffer of capacity `cb`.
/// * `cb` - Maximum number of bytes requested.
/// * `pcb_read` - Optional output pointer receiving actual bytes read.
///
/// # Returns
///
/// `S_OK` on read completion, or `E_POINTER` if `pv` is null.
///
/// # Safety
///
/// `this` must point to a live [`NativeStream`], `pv` must be null or writable for `cb` bytes, and `pcb_read` must be null or writable.
unsafe extern "system" fn read(
    this: *mut IStream,
    pv: *mut c_void,
    cb: ULONG,
    pcb_read: *mut ULONG,
) -> HRESULT {
    if pv.is_null() {
        return crate::com::E_POINTER;
    }
    // SAFETY: Caller guarantees `this` points to a valid `NativeStream` and `pv` has `cb` writable bytes.
    unsafe {
        let obj = &mut *(this.cast::<NativeStream>());
        let remaining = (obj.data.len() as u64).saturating_sub(obj.offset);
        let to_read = usize::try_from(std::cmp::min(u64::from(cb), remaining)).unwrap_or(0);

        ptr::copy_nonoverlapping(
            obj.data
                .as_ptr()
                .add(usize::try_from(obj.offset).unwrap_or(0)),
            pv.cast::<u8>(),
            to_read,
        );
        obj.offset = obj.offset.saturating_add(to_read as u64);

        if !pcb_read.is_null() {
            *pcb_read = u32::try_from(to_read).unwrap_or(u32::MAX);
        }
    }
    S_OK
}

/// `IStream::Write` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` on read-only [`NativeStream`].
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn write(
    _this: *mut IStream,
    _pv: *const c_void,
    _cb: ULONG,
    _pcb_written: *mut ULONG,
) -> HRESULT {
    crate::error::E_FAIL // Read-only for now
}

/// `IStream::Seek` `VTable` entry point updating the stream cursor position.
///
/// # Arguments
///
/// * `this` - Pointer to the [`NativeStream`] `IStream` interface.
/// * `dlib_move` - Signed 64-bit seek displacement.
/// * `dw_origin` - Seek origin (`0` = `SET`, `1` = `CUR`, `2` = `END`).
/// * `plib_new_position` - Optional output pointer receiving the updated cursor offset.
///
/// # Returns
///
/// `S_OK` on success, or `E_INVALIDARG` if `dw_origin` or the resulting offset is invalid.
///
/// # Safety
///
/// `this` must point to a live [`NativeStream`] and `plib_new_position` must be null or writable.
unsafe extern "system" fn seek(
    this: *mut IStream,
    dlib_move: LARGE_INTEGER,
    dw_origin: u32,
    plib_new_position: *mut ULARGE_INTEGER,
) -> HRESULT {
    // SAFETY: Caller guarantees `this` points to a valid `NativeStream` and optional `plib_new_position` is writable.
    unsafe {
        let obj = &mut *(this.cast::<NativeStream>());
        let new_pos = match dw_origin {
            0 => dlib_move.QuadPart, // STREAM_SEEK_SET
            1 => i64::try_from(obj.offset)
                .unwrap_or(i64::MAX)
                .saturating_add(dlib_move.QuadPart), // STREAM_SEEK_CUR
            2 => i64::try_from(obj.data.len())
                .unwrap_or(i64::MAX)
                .saturating_add(dlib_move.QuadPart), // STREAM_SEEK_END
            _ => return crate::error::E_INVALIDARG,
        };

        if new_pos < 0 {
            return crate::error::E_INVALIDARG;
        }
        obj.offset = u64::try_from(new_pos).unwrap_or(0);

        if !plib_new_position.is_null() {
            (*plib_new_position).QuadPart = obj.offset;
        }
    }
    S_OK
}

/// `IStream::SetSize` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` on read-only [`NativeStream`].
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn set_size(
    _this: *mut IStream,
    _lib_new_size: ULARGE_INTEGER,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStream::CopyTo` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` (stream copy unsupported).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn copy_to(
    _this: *mut IStream,
    _pstm: *mut IStream,
    _cb: ULARGE_INTEGER,
    _pcb_read: *mut ULARGE_INTEGER,
    _pcb_written: *mut ULARGE_INTEGER,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStream::Commit` `VTable` entry point.
///
/// # Returns
///
/// `S_OK` (no-op commit on read-only stream).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn commit(_this: *mut IStream, _grf_commit_flags: u32) -> HRESULT {
    S_OK
}

/// `IStream::Revert` `VTable` entry point.
///
/// # Returns
///
/// `S_OK` (no-op revert on read-only stream).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn revert(_this: *mut IStream) -> HRESULT {
    S_OK
}

/// `IStream::LockRegion` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` (byte-range locking unsupported).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn lock_region(
    _this: *mut IStream,
    _lib_offset: ULARGE_INTEGER,
    _cb: ULARGE_INTEGER,
    _dw_lock_type: u32,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStream::UnlockRegion` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` (byte-range locking unsupported).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn unlock_region(
    _this: *mut IStream,
    _lib_offset: ULARGE_INTEGER,
    _cb: ULARGE_INTEGER,
    _dw_lock_type: u32,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStream::Stat` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` (metadata stat unsupported).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn stat(
    _this: *mut IStream,
    _pstatstg: *mut STATSTG,
    _grf_stat_flag: u32,
) -> HRESULT {
    crate::error::E_FAIL
}

/// `IStream::Clone` `VTable` entry point.
///
/// # Returns
///
/// `E_FAIL` (stream cloning unsupported).
///
/// # Safety
///
/// COM caller must invoke via a valid [`IStream`] `VTable`.
const unsafe extern "system" fn clone(_this: *mut IStream, _ppstm: *mut *mut IStream) -> HRESULT {
    crate::error::E_FAIL
}

/// `IUnknown::QueryInterface` `VTable` entry point for [`NativeStream`].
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

/// Static COM `VTable` instance for [`NativeStream`].
static NATIVE_STREAM_VTBL: IStreamVtbl = IStreamVtbl {
    parent: IUnknownVtbl {
        QueryInterface: query_interface,
        AddRef: ComVTableBuilder::add_ref::<NativeStream>,
        Release: ComVTableBuilder::release::<NativeStream>,
    },
    Read: read,
    Write: write,
    Seek: seek,
    SetSize: set_size,
    CopyTo: copy_to,
    Commit: commit,
    Revert: revert,
    LockRegion: lock_region,
    UnlockRegion: unlock_region,
    Stat: stat,
    Clone: clone,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::util::ComObject;

    /// Exercises `IStream::Read`, `IStream::Write`, and `IStream::Seek` on a [`NativeStream`].
    fn assert_stream_read_and_seek(stream: &mut NativeStream) {
        let ptr = ptr::from_mut(stream).cast::<IStream>();
        // SAFETY: `ptr` points to a live `NativeStream` and stack buffers match requested lengths.
        unsafe {
            let mut read_cb = 0;
            let mut buf = [0u8; 2];
            assert_eq!(
                read(ptr, buf.as_mut_ptr().cast::<c_void>(), 2, &raw mut read_cb),
                S_OK
            );
            assert_eq!(read_cb, 2);
            assert_eq!(buf, [1, 2]);

            let mut buf2 = [0u8; 1];
            assert_eq!(
                read(ptr, buf2.as_mut_ptr().cast::<c_void>(), 1, ptr::null_mut()),
                S_OK
            );
            assert_eq!(buf2, [3]);

            assert_eq!(
                read(ptr, ptr::null_mut(), 2, &raw mut read_cb),
                crate::com::E_POINTER
            );

            assert_eq!(
                write(ptr, ptr::null(), 0, ptr::null_mut()),
                crate::error::E_FAIL
            );

            let mut new_pos = ULARGE_INTEGER { QuadPart: 0 };
            assert_eq!(
                seek(ptr, LARGE_INTEGER { QuadPart: 0 }, 0, &raw mut new_pos),
                S_OK
            ); // SET to 0
            assert_eq!(new_pos.QuadPart, 0);

            assert_eq!(
                seek(ptr, LARGE_INTEGER { QuadPart: 0 }, 0, ptr::null_mut()),
                S_OK
            );

            assert_eq!(
                seek(ptr, LARGE_INTEGER { QuadPart: 1 }, 1, &raw mut new_pos),
                S_OK
            ); // CUR + 1
            assert_eq!(new_pos.QuadPart, 1);

            assert_eq!(
                seek(ptr, LARGE_INTEGER { QuadPart: -1 }, 2, &raw mut new_pos),
                S_OK
            ); // END - 1
            assert_eq!(new_pos.QuadPart, 2);

            assert_eq!(
                seek(ptr, LARGE_INTEGER { QuadPart: -10 }, 2, &raw mut new_pos),
                crate::error::E_INVALIDARG
            ); // < 0
            assert_eq!(
                seek(ptr, LARGE_INTEGER { QuadPart: 0 }, 99, &raw mut new_pos),
                crate::error::E_INVALIDARG
            ); // invalid origin
        }
    }

    /// Exercises unsupported and no-op `IStream` `VTable` methods on a [`NativeStream`].
    fn assert_stream_unsupported_methods(stream: &mut NativeStream) {
        let ptr = ptr::from_mut(stream).cast::<IStream>();
        // SAFETY: `ptr` points to a live `NativeStream` and stub entry points handle null arguments.
        unsafe {
            assert_eq!(
                set_size(ptr, ULARGE_INTEGER { QuadPart: 0 }),
                crate::error::E_FAIL
            );
            assert_eq!(
                copy_to(
                    ptr,
                    ptr::null_mut(),
                    ULARGE_INTEGER { QuadPart: 0 },
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                crate::error::E_FAIL
            );
            assert_eq!(commit(ptr, 0), S_OK);
            assert_eq!(revert(ptr), S_OK);
            assert_eq!(
                lock_region(
                    ptr,
                    ULARGE_INTEGER { QuadPart: 0 },
                    ULARGE_INTEGER { QuadPart: 0 },
                    0
                ),
                crate::error::E_FAIL
            );
            assert_eq!(
                unlock_region(
                    ptr,
                    ULARGE_INTEGER { QuadPart: 0 },
                    ULARGE_INTEGER { QuadPart: 0 },
                    0
                ),
                crate::error::E_FAIL
            );
            assert_eq!(stat(ptr, ptr::null_mut(), 0), crate::error::E_FAIL);
            assert_eq!(clone(ptr, ptr::null_mut()), crate::error::E_FAIL);
        }
    }

    /// Verifies [`NativeStream`] reference counting, `QueryInterface`, read/seek operations, and `DllCanUnloadNow`.
    #[test]
    fn test_native_stream_com() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let stream = NativeStream::new(vec![1, 2, 3]);
        assert_eq!(stream.add_ref(), 2);
        assert_eq!(stream.release(), 1);
        assert_eq!(stream.release(), 0);
        assert_eq!(stream.release(), 0);
        let ptr = Box::into_raw(stream).cast::<IStream>();
        let unk = ptr.cast::<IUnknown>();

        // SAFETY: `ptr` and `unk` point to a valid heap-allocated `NativeStream` instance.
        unsafe {
            assert_eq!(((*(*unk).lpVtbl).AddRef)(unk), 1);
            assert_eq!(((*(*unk).lpVtbl).AddRef)(unk), 2);
            assert_eq!(((*(*unk).lpVtbl).Release)(unk), 1);
            assert_eq!(
                query_interface(unk, ptr::null(), ptr::null_mut()),
                crate::com::E_NOINTERFACE
            );

            assert_stream_read_and_seek(&mut *ptr.cast::<NativeStream>());
            assert_stream_unsupported_methods(&mut *ptr.cast::<NativeStream>());

            assert_eq!(((*(*unk).lpVtbl).Release)(unk), 0);
        }
        assert_eq!(crate::com::dll::DllCanUnloadNow(), S_OK);
    }
}
