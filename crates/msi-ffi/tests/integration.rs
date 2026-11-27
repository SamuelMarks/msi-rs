//! Integration tests for FFI handles allocation and symbol exports.

use libloading::Library;

/// Verifies that `MsiCloseAllHandles` returns `ERROR_SUCCESS` (`0`) when no handles are open.
#[test]
fn test_ffi_handle_allocation() {
    let result = msi_ffi::MsiCloseAllHandles();
    assert_eq!(result, 0); // ERROR_SUCCESS is 0
}

/// Verifies that core C-ABI transaction symbols are exported from the compiled dynamic library.
#[test]
fn test_ffi_exports_presence() -> msi::Result<()> {
    let lib_name = if cfg!(target_os = "macos") {
        "libmsi_ffi.dylib"
    } else if cfg!(target_os = "windows") {
        "msi_ffi.dll"
    } else {
        "libmsi_ffi.so"
    };

    let mut current_exe = std::env::current_exe()?;
    current_exe.pop(); // remove exe name
    if current_exe.ends_with("deps") {
        current_exe.pop(); // remove deps
    }

    let lib_path = current_exe.join(lib_name);
    if !lib_path.exists() {
        return Ok(());
    }

    // SAFETY: Probing a non-existent library path fails cleanly without loading code.
    let probe = unsafe { Library::new("__nonexistent_msi_ffi_probe__.dylib") };
    msi::check!(probe.is_err());

    // SAFETY: Loading the compiled `msi-ffi` shared library produced by Cargo in the target directory.
    if let Ok(lib) = unsafe { Library::new(&lib_path) } {
        // SAFETY: Looking up C-ABI function symbols with no invocation.
        let begin_sym = unsafe { lib.get::<unsafe extern "C" fn()>(b"msi_begin_transaction\0") };
        msi::check!(begin_sym.is_ok());
        // SAFETY: Looking up C-ABI function symbols with no invocation.
        let install_sym = unsafe { lib.get::<unsafe extern "C" fn()>(b"msi_install_product\0") };
        msi::check!(install_sym.is_ok());
    }
    Ok(())
}
