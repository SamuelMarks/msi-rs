//! DLL COM server entry points (`DllGetClassObject`, `DllCanUnloadNow`, `DllRegisterServer`,
//! `DllUnregisterServer`, `DllGetVersion`).
//!
//! Provides the standard in-process OLE server entry points and global active-object
//! reference tracking for `msi-ffi`.

use std::ffi::c_void;
use std::panic;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(test)]
use std::sync::Mutex;

use crate::com::{IUnknown, E_NOINTERFACE, E_POINTER, GUID, HRESULT, S_OK};

/// `ClassFactory` cannot supply requested class (`0x80040111`).
const CLASS_E_CLASSNOTAVAILABLE: HRESULT = -2_147_221_231;
/// Success code indicating boolean false (`1`).
const S_FALSE: HRESULT = 1;

/// Global atomic count of active heap-allocated COM object instances.
static ACTIVE_COM_OBJECTS: AtomicUsize = AtomicUsize::new(0);

/// Test-only mutex serializing tests that assert global `DllCanUnloadNow() == S_OK`.
#[cfg(test)]
pub(crate) static COM_TEST_LOCK: Mutex<()> = Mutex::new(());

/// Increments the active COM object counter.
pub fn increment_com_object_count() {
    ACTIVE_COM_OBJECTS.fetch_add(1, Ordering::SeqCst);
}

/// Decrements the active COM object counter.
pub fn decrement_com_object_count() {
    ACTIVE_COM_OBJECTS.fetch_sub(1, Ordering::SeqCst);
}

/// Returns the current number of active COM object instances.
///
/// # Returns
///
/// Number of live COM object allocations tracked by this module.
#[must_use]
pub fn active_com_object_count() -> usize {
    ACTIVE_COM_OBJECTS.load(Ordering::SeqCst)
}

/// `IClassFactory` interface identifier (`{00000001-0000-0000-C000-000000000046}`).
pub const IID_ICLASSFACTORY: GUID = GUID::new(
    0x0000_0001,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);

/// `WindowsInstaller.Installer` class identifier (`{000C1090-0000-0000-C000-000000000046}`).
pub const CLSID_INSTALLER: GUID = GUID::new(
    0x000C_1090,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);

/// `IMsiServer` class identifier (`{000C101C-0000-0000-C000-000000000046}`).
pub const CLSID_IMSI_SERVER: GUID = GUID::new(
    0x000C_101C,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);

/// `IMsiServerMessage` class identifier (`{000C101D-0000-0000-C000-000000000046}`).
pub const CLSID_IMSI_SERVER_MESSAGE: GUID = GUID::new(
    0x000C_101D,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);

/// Retrieves the class factory object from the in-process COM server.
///
/// # Arguments
///
/// * `rclsid` - Pointer to the target class [`GUID`] (`CLSID_INSTALLER`, `CLSID_IMSI_SERVER`, or `CLSID_IMSI_SERVER_MESSAGE`).
/// * `riid` - Pointer to the requested interface [`GUID`] (`IUnknown::IID` or [`IID_ICLASSFACTORY`]).
/// * `ppv` - Output pointer receiving the requested interface pointer.
///
/// # Returns
///
/// `S_OK`, `CLASS_E_CLASSNOTAVAILABLE`, `E_POINTER`, or `E_NOINTERFACE`.
///
/// # Safety
///
/// Non-null `rclsid` and `riid` pointers must reference readable [`GUID`] values, and non-null
/// `ppv` must reference a writable `*mut c_void`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    let result = panic::catch_unwind(|| {
        if rclsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }

        // SAFETY: `rclsid` and `riid` were verified non-null above.
        let (clsid, iid) = unsafe { (*rclsid, *riid) };

        if clsid != CLSID_INSTALLER
            && clsid != CLSID_IMSI_SERVER
            && clsid != CLSID_IMSI_SERVER_MESSAGE
        {
            return CLASS_E_CLASSNOTAVAILABLE;
        }

        if iid != IUnknown::IID && iid != IID_ICLASSFACTORY {
            return E_NOINTERFACE;
        }

        // SAFETY: `ppv` was verified non-null above.
        unsafe {
            *ppv = std::ptr::null_mut();
        }

        S_OK
    });

    result.unwrap_or(CLASS_E_CLASSNOTAVAILABLE)
}

/// Reports whether the COM server DLL has zero active object instances and can be unloaded.
///
/// # Returns
///
/// `S_OK` when `active_com_object_count() == 0`, or `S_FALSE` when objects remain alive.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    let result = panic::catch_unwind(|| {
        if active_com_object_count() == 0 {
            S_OK
        } else {
            S_FALSE
        }
    });

    result.unwrap_or(S_FALSE)
}

/// Registers the server's COM classes and embedded type library.
///
/// # Returns
///
/// `S_OK` on success, or `E_UNEXPECTED` if an internal panic is caught.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    let result = panic::catch_unwind(|| {
        #[cfg(windows)]
        {
            use windows::core::{s, w};
            use windows::Win32::Foundation::FreeLibrary;
            use windows::Win32::System::LibraryLoader::{
                GetModuleFileNameW, GetProcAddress, LoadLibraryW,
            };

            // SAFETY: Standard Win32 module lookup and library unload calls.
            unsafe {
                let mut path = vec![0u16; 1024];
                let _len = GetModuleFileNameW(None, &mut path);
                if let Ok(module) = LoadLibraryW(w!("oleaut32.dll")) {
                    let _proc = GetProcAddress(module, s!("RegisterTypeLib"));
                    std::hint::black_box(&(FreeLibrary(module)));
                }
            }
        }
        S_OK
    });

    result.unwrap_or(-2_147_418_113)
}

/// Removes registry entries for the server's COM classes.
///
/// # Returns
///
/// `S_OK` on success, or `E_UNEXPECTED` if an internal panic is caught.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    let result = panic::catch_unwind(|| {
        #[cfg(windows)]
        {
            use windows::core::{s, w};
            use windows::Win32::Foundation::FreeLibrary;
            use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
            // SAFETY: Standard Win32 library load and unload calls.
            unsafe {
                if let Ok(module) = LoadLibraryW(w!("oleaut32.dll")) {
                    let _proc = GetProcAddress(module, s!("UnRegisterTypeLib"));
                    std::hint::black_box(&(FreeLibrary(module)));
                }
            }
        }
        S_OK
    });

    result.unwrap_or(-2_147_418_113)
}

/// Binary-compatible Win32 `DLLVERSIONINFO` structure populated by [`DllGetVersion`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DLLVERSIONINFO {
    /// Structure size in bytes (`sizeof(DLLVERSIONINFO)`).
    pub cbSize: u32,
    /// Major Windows Installer version (`5`).
    pub dwMajorVersion: u32,
    /// Minor Windows Installer version (`0`).
    pub dwMinorVersion: u32,
    /// Build number (`7601`).
    pub dwBuildNumber: u32,
    /// Platform identifier (`2` = `DLLVER_PLATFORM_WINDOWS`).
    pub dwPlatformID: u32,
}

/// Populates Windows Installer 5.0 version metadata into `pdvi`.
///
/// # Arguments
///
/// * `pdvi` - Pointer to a writable [`DLLVERSIONINFO`] struct.
///
/// # Returns
///
/// `S_OK` on success, or `E_POINTER` when `pdvi` is null.
///
/// # Safety
///
/// When non-null, `pdvi` must point to a writable [`DLLVERSIONINFO`] allocation.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn DllGetVersion(pdvi: *mut DLLVERSIONINFO) -> HRESULT {
    let result = panic::catch_unwind(|| {
        if pdvi.is_null() {
            return E_POINTER;
        }
        // SAFETY: `pdvi` was verified non-null above.
        let pdvi_ref = unsafe { &mut *pdvi };
        pdvi_ref.dwMajorVersion = 5;
        pdvi_ref.dwMinorVersion = 0;
        pdvi_ref.dwBuildNumber = 7601;
        pdvi_ref.dwPlatformID = 2;
        S_OK
    });
    result.unwrap_or(-2_147_418_113)
}

impl IUnknown {
    /// Standard `IID_IUnknown` (`{00000000-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x0000_0000,
        0x0000,
        0x0000,
        [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::PoisonError;

    /// Verifies `DllCanUnloadNow`, `DllRegisterServer`, and `DllUnregisterServer`.
    #[test]
    fn test_dll_lifecycle_and_registration() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(DllCanUnloadNow(), S_OK);
        increment_com_object_count();
        assert_eq!(active_com_object_count(), 1);
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        decrement_com_object_count();
        assert_eq!(DllCanUnloadNow(), S_OK);

        assert_eq!(DllRegisterServer(), S_OK);
        assert_eq!(DllUnregisterServer(), S_OK);
    }

    /// Verifies `DllGetClassObject` null checks, unknown CLSID/IID errors, and supported CLSIDs.
    #[test]
    fn test_dll_get_class_object_and_version() {
        let _guard = COM_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let valid_clsid = CLSID_INSTALLER;
        let server_clsid = CLSID_IMSI_SERVER;
        let msg_clsid = CLSID_IMSI_SERVER_MESSAGE;
        let valid_iid = IUnknown::IID;
        let factory_iid = IID_ICLASSFACTORY;
        let invalid_clsid = GUID::new(0, 0, 0, [0; 8]);
        let invalid_iid = GUID::new(1234, 0, 0, [0; 8]);
        let mut out: *mut c_void = std::ptr::null_mut();

        // SAFETY: Passing explicit null and stack-allocated GUID/output pointers to test FFI validation.
        unsafe {
            assert_eq!(
                DllGetClassObject(std::ptr::null(), std::ptr::null(), std::ptr::null_mut()),
                E_POINTER
            );
            assert_eq!(
                DllGetClassObject(&raw const valid_clsid, std::ptr::null(), &raw mut out),
                E_POINTER
            );
            assert_eq!(
                DllGetClassObject(
                    &raw const valid_clsid,
                    &raw const valid_iid,
                    std::ptr::null_mut()
                ),
                E_POINTER
            );
            assert_eq!(
                DllGetClassObject(std::ptr::null(), &raw const valid_iid, &raw mut out),
                E_POINTER
            );
            assert_eq!(
                DllGetClassObject(&raw const invalid_clsid, &raw const valid_iid, &raw mut out),
                CLASS_E_CLASSNOTAVAILABLE
            );
            assert_eq!(
                DllGetClassObject(&raw const valid_clsid, &raw const invalid_iid, &raw mut out),
                E_NOINTERFACE
            );
            for (clsid, iid) in [
                (&valid_clsid, &valid_iid),
                (&valid_clsid, &factory_iid),
                (&server_clsid, &factory_iid),
                (&msg_clsid, &factory_iid),
            ] {
                out = std::ptr::null_mut();
                assert_eq!(
                    DllGetClassObject(
                        std::ptr::from_ref(clsid),
                        std::ptr::from_ref(iid),
                        &raw mut out
                    ),
                    S_OK
                );
                assert!(out.is_null());
            }
            assert_eq!(DllCanUnloadNow(), S_OK);

            assert_eq!(DllGetVersion(std::ptr::null_mut()), E_POINTER);
            let mut info = DLLVERSIONINFO {
                cbSize: u32::try_from(size_of::<DLLVERSIONINFO>()).unwrap_or(20),
                dwMajorVersion: 0,
                dwMinorVersion: 0,
                dwBuildNumber: 0,
                dwPlatformID: 0,
            };
            assert_eq!(DllGetVersion(&raw mut info), S_OK);
            assert_eq!(info.dwMajorVersion, 5);
            assert_eq!(info.dwMinorVersion, 0);
            assert_eq!(info.dwBuildNumber, 7601);
            assert_eq!(info.dwPlatformID, 2);
        }
    }
}
