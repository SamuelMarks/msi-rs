//! C-API Exports for creating `IStorage`.

use crate::com::impls::storage_impl::NativeStorage;
use crate::com::storage::IStorage;
use msi::cfb::reader::CfbReader;

/// Creates a new `IStorage` instance wrapping a CFB reader from memory.
///
/// # Arguments
///
/// * `data` - Pointer to the CFB memory buffer.
/// * `len` - Length of the buffer.
/// * `ppstg` - Output pointer to the `IStorage` interface.
///
/// # Returns
///
/// `S_OK` on success, or an error HRESULT.
///
/// # Safety
///
/// `data` must point to `len` bytes of readable memory.
/// `ppstg` must be a valid pointer to receive the `IStorage` pointer.
#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "C" fn msi_create_storage_from_memory(
    data: *const u8,
    len: usize,
    ppstg: *mut *mut IStorage,
) -> crate::com::HRESULT {
    if data.is_null() || ppstg.is_null() {
        return crate::com::E_POINTER;
    }

    // SAFETY: Caller guarantees `data` points to `len` readable bytes.
    let slice = unsafe { std::slice::from_raw_parts(data, len) };

    CfbReader::new(slice).map_or(crate::error::E_FAIL, |reader| {
        let storage = NativeStorage::new(Some(reader));
        // SAFETY: Caller guarantees `ppstg` points to valid writable memory.
        unsafe {
            *ppstg = Box::into_raw(storage).cast::<IStorage>();
        }
        crate::com::S_OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    #[test]
    fn test_msi_create_storage_from_memory_nulls() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stg: *mut IStorage = ptr::null_mut();
        // Bad data (fails CFB parsing)
        let data = [0u8; 10];
        let res_bad =
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { msi_create_storage_from_memory(data.as_ptr(), data.len(), &raw mut stg) };
        assert_eq!(res_bad, crate::error::E_FAIL);

        // Good CFB data
        let cfb_data = {
            let mut writer = msi::cfb::writer::CfbWriter::new(msi::cfb::header::CfbVersion::V3);
            assert!(writer.add_stream("TestStream", b"content").is_ok());
            writer.build()
        };
        // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
        let res_ok = unsafe {
            msi_create_storage_from_memory(cfb_data.as_ptr(), cfb_data.len(), &raw mut stg)
        };
        assert_eq!(res_ok, crate::com::S_OK);

        // SAFETY: `stg` is a live `NativeStorage` COM instance returned by `msi_create_storage_from_memory`.
        unsafe {
            let unk = stg.cast::<crate::com::IUnknown>();
            assert_eq!(((*(*unk).lpVtbl).Release)(unk), 0);
        }

        let mut stg2: *mut IStorage = ptr::null_mut();
        // Null data
        let res_null_data =
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { msi_create_storage_from_memory(ptr::null(), 0, &raw mut stg2) };
        assert_eq!(res_null_data, crate::com::E_POINTER);

        // Null out pointer
        let res_null_out =
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { msi_create_storage_from_memory(data.as_ptr(), data.len(), ptr::null_mut()) };
        assert_eq!(res_null_out, crate::com::E_POINTER);
    }
}
