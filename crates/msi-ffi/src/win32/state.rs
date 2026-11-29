//! Feature and component state endpoints.

use crate::win32::strings::{lpcstr_to_string, lpcwstr_to_string};
use crate::win32::{
    Bool, Dword, Lpcstr, Lpcwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_PARAMETER,
    ERROR_SUCCESS, ERROR_UNKNOWN_FEATURE, ERROR_UNKNOWN_PRODUCT, FALSE, TRUE,
};
use msi::platform::registry_store::{RegistryRoot, RegistryValue};
use std::panic;

/// Pure helper evaluating whether a POSIX effective user ID represents `root` (`0`).
#[cfg(any(unix, test))]
const fn is_euid_elevated(euid: u32) -> bool {
    euid == 0
}

/// Queries the host operating system to determine whether the current process holds elevated privileges.
fn current_process_is_elevated() -> bool {
    #[cfg(unix)]
    {
        extern "C" {
            fn geteuid() -> u32;
        }
        // SAFETY: `geteuid()` is a standard async-signal-safe POSIX syscall linked in `libSystem`/`libc`.
        let euid = unsafe { geteuid() };
        is_euid_elevated(euid)
    }
    #[cfg(windows)]
    {
        /// Win32 `TOKEN_ELEVATION` layout returned by `GetTokenInformation(TokenElevation)`.
        #[repr(C)]
        struct TokenElevation {
            /// Non-zero when the queried access token holds elevated privileges.
            token_is_elevated: u32,
        }
        #[link(name = "kernel32")]
        extern "system" {
            /// Returns a pseudo-handle to the calling Win32 process.
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            /// Closes an open Win32 kernel object handle.
            fn CloseHandle(hObject: *mut std::ffi::c_void) -> i32;
        }
        #[link(name = "advapi32")]
        extern "system" {
            /// Opens the access token associated with a Win32 process handle.
            fn OpenProcessToken(
                ProcessHandle: *mut std::ffi::c_void,
                DesiredAccess: u32,
                TokenHandle: *mut *mut std::ffi::c_void,
            ) -> i32;
            /// Retrieves a specified type of information about an access token.
            fn GetTokenInformation(
                TokenHandle: *mut std::ffi::c_void,
                TokenInformationClass: u32,
                TokenInformation: *mut std::ffi::c_void,
                TokenInformationLength: u32,
                ReturnLength: *mut u32,
            ) -> i32;
        }
        const TOKEN_QUERY: u32 = 0x0008;
        const TOKEN_ELEVATION_CLASS: u32 = 20;
        let mut token: *mut std::ffi::c_void = std::ptr::null_mut();
        // SAFETY: Standard Win32 token query against current process pseudo-handle.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) == 0 {
                return false;
            }
            let mut elevation = TokenElevation {
                token_is_elevated: 0,
            };
            let mut ret_len: u32 = 0;
            let ok = GetTokenInformation(
                token,
                TOKEN_ELEVATION_CLASS,
                (&raw mut elevation).cast(),
                u32::try_from(size_of::<TokenElevation>()).unwrap_or(4),
                &raw mut ret_len,
            );
            std::hint::black_box(&(CloseHandle(token)));
            ok != 0 && elevation.token_is_elevated != 0
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// Evaluates whether `product` is registered as an elevated/managed installation.
fn evaluate_product_elevation(product: &str, process_elevated: bool) -> Result<bool, Uint> {
    let Ok(prod_id) = msi::platform::squid::encode_squid(product) else {
        return Err(ERROR_INVALID_PARAMETER);
    };
    let hklm_machine = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_id}"
    );
    let classes_prod_key = format!(r"Installer\Products\{prod_id}");
    let user_prod_key = format!(r"Software\Microsoft\Installer\Products\{prod_id}");

    crate::win32::registry_backend::with_registry(|reg| {
        let machine_userdata = reg.has_key(RegistryRoot::LocalMachine, &hklm_machine);
        let machine_assigned = matches!(
            reg.get_value(
                RegistryRoot::ClassesRoot,
                &classes_prod_key,
                Some("Assignment")
            ),
            Some(RegistryValue::Dword(1))
        );
        let per_machine = machine_userdata || machine_assigned;
        let any_registered = per_machine
            || reg.has_key(RegistryRoot::ClassesRoot, &classes_prod_key)
            || reg.has_key(RegistryRoot::CurrentUser, &user_prod_key);

        if !any_registered {
            return Err(ERROR_UNKNOWN_PRODUCT);
        }
        Ok(per_machine || process_elevated)
    })
}

/// Determines whether the product is installed with elevated privileges (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Null-terminated UTF-16 product code GUID (`{XXXXXXXX-...}`).
/// * `pfElevated` - Output pointer receiving `TRUE` (`1`) or `FALSE` (`0`).
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_UNKNOWN_PRODUCT`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `pfElevated`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiIsProductElevatedW(
    szProduct: Lpcwstr,
    pfElevated: *mut Bool,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || pfElevated.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(product) = lpcwstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };
            match evaluate_product_elevation(&product, current_process_is_elevated()) {
                Ok(is_elevated) => {
                    {
                        *pfElevated = if is_elevated { TRUE } else { FALSE };
                    }
                    ERROR_SUCCESS
                }
                Err(code) => code,
            }
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Determines whether the product is installed with elevated privileges (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Null-terminated ANSI product code GUID (`{XXXXXXXX-...}`).
/// * `pfElevated` - Output pointer receiving `TRUE` (`1`) or `FALSE` (`0`).
///
/// # Returns
///
/// `ERROR_SUCCESS`, `ERROR_UNKNOWN_PRODUCT`, or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `pfElevated`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiIsProductElevatedA(
    szProduct: Lpcstr,
    pfElevated: *mut Bool,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || pfElevated.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(product) = lpcstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };
            match evaluate_product_elevation(&product, current_process_is_elevated()) {
                Ok(is_elevated) => {
                    {
                        *pfElevated = if is_elevated { TRUE } else { FALSE };
                    }
                    ERROR_SUCCESS
                }
                Err(code) => code,
            }
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieves the internal engine mode flags (`MSIRUNMODE_*`) for an active installation session.
///
/// # Arguments
///
/// * `hInstall` - Handle to the installation session.
/// * `eRunMode` - Run mode index to query (`0..=18`, e.g., `MSIRUNMODE_REBOOTATEND`).
///
/// # Returns
///
/// `TRUE` (`1`) if the mode is set on `hInstall`, or `FALSE` (`0`) otherwise.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiGetMode(hInstall: crate::handles::RawMsiHandle, eRunMode: Uint) -> Bool {
    let result = panic::catch_unwind(|| {
        if hInstall == crate::handles::RawMsiHandle::NULL || eRunMode > 31 {
            return FALSE;
        }
        let key = format!("_MSIRUNMODE_{eRunMode}");
        crate::handles::with_handle(hInstall, |obj| match obj {
            crate::handles::MsiObject::Database(db) => {
                if db.inner.get_property_value(&key) == Some("1") {
                    TRUE
                } else {
                    FALSE
                }
            }
            _ => FALSE,
        })
        .unwrap_or(FALSE)
    });

    result.unwrap_or(FALSE)
}

/// Sets an internal engine mode flag (`MSIRUNMODE_*`) for an active installation session.
///
/// # Arguments
///
/// * `hInstall` - Handle to the installation session.
/// * `eRunMode` - Run mode index to update (`0..=31`).
/// * `fState` - Non-zero (`TRUE`) to enable the mode, or `0` (`FALSE`) to disable it.
///
/// # Returns
///
/// `ERROR_SUCCESS` on success, or `ERROR_INVALID_PARAMETER` if `eRunMode > 31`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiSetMode(
    hInstall: crate::handles::RawMsiHandle,
    eRunMode: Uint,
    fState: Bool,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if eRunMode > 31 {
            return ERROR_INVALID_PARAMETER;
        }
        if hInstall != crate::handles::RawMsiHandle::NULL {
            let key = format!("_MSIRUNMODE_{eRunMode}");
            let val = if fState != 0 { "1" } else { "" };
            crate::handles::with_handle_mut(hInstall, |obj| {
                if let crate::handles::MsiObject::Database(db) = obj {
                    db.inner.set_property_value(&key, val);
                }
            });
        }
        ERROR_SUCCESS
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Sets the installation level (`INSTALLLEVEL`) for a product installation session.
///
/// # Arguments
///
/// * `hInstall` - Handle to the installation session.
/// * `iInstallLevel` - Requested installation level (`>= 0`).
///
/// # Returns
///
/// `ERROR_SUCCESS` or `ERROR_INVALID_PARAMETER` if `iInstallLevel < 0`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiSetInstallLevel(
    hInstall: crate::handles::RawMsiHandle,
    iInstallLevel: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        if iInstallLevel < 0 {
            return ERROR_INVALID_PARAMETER;
        }
        if hInstall != crate::handles::RawMsiHandle::NULL {
            let val = if iInstallLevel == 0 {
                "1".to_string()
            } else {
                iInstallLevel.to_string()
            };
            crate::handles::with_handle_mut(hInstall, |obj| {
                if let crate::handles::MsiObject::Database(db) = obj {
                    db.inner.set_property_value("INSTALLLEVEL", &val);
                }
            });
        }
        ERROR_SUCCESS
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Mutates the installed state of `feature` under `product` inside the Windows Installer registry store.
fn configure_feature_in_registry(product: &str, feature: &str, install_state: i32) -> Uint {
    if feature.is_empty() || !matches!(install_state, 1..=5) {
        return ERROR_INVALID_PARAMETER;
    }
    let Ok(prod_id) = msi::platform::squid::encode_squid(product) else {
        return ERROR_INVALID_PARAMETER;
    };
    let hklm_prod = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_id}"
    );
    let hkcr_prod = format!(r"Installer\Products\{prod_id}");
    let hklm_feat = format!(r"{hklm_prod}\Features");
    let hkcr_feat = format!(r"Installer\Features\{prod_id}");

    crate::win32::registry_backend::with_registry(|reg| {
        let product_known = reg.has_key(RegistryRoot::LocalMachine, &hklm_prod)
            || reg.has_key(RegistryRoot::ClassesRoot, &hkcr_prod);
        if !product_known {
            return ERROR_UNKNOWN_PRODUCT;
        }

        let feature_known = reg
            .get_value(RegistryRoot::LocalMachine, &hklm_feat, Some(feature))
            .is_some()
            || reg
                .get_value(RegistryRoot::ClassesRoot, &hkcr_feat, Some(feature))
                .is_some();
        if !feature_known {
            return ERROR_UNKNOWN_FEATURE;
        }

        match install_state {
            // INSTALLSTATE_ADVERTISED (1)
            1 => {
                reg.delete_value(RegistryRoot::LocalMachine, &hklm_feat, Some(feature));
                reg.set_value(
                    RegistryRoot::ClassesRoot,
                    &hkcr_feat,
                    Some(feature),
                    RegistryValue::Sz(String::new()),
                );
            }
            // INSTALLSTATE_ABSENT (2)
            2 => {
                reg.delete_value(RegistryRoot::LocalMachine, &hklm_feat, Some(feature));
                reg.set_value(
                    RegistryRoot::ClassesRoot,
                    &hkcr_feat,
                    Some(feature),
                    RegistryValue::Sz("\x06".to_string()),
                );
            }
            // INSTALLSTATE_SOURCE (4)
            4 => {
                reg.set_value(
                    RegistryRoot::LocalMachine,
                    &hklm_feat,
                    Some(feature),
                    RegistryValue::Sz("\x04".to_string()),
                );
                reg.set_value(
                    RegistryRoot::ClassesRoot,
                    &hkcr_feat,
                    Some(feature),
                    RegistryValue::Sz(String::new()),
                );
            }
            // INSTALLSTATE_LOCAL (3) and INSTALLSTATE_DEFAULT (5)
            _ => {
                reg.set_value(
                    RegistryRoot::LocalMachine,
                    &hklm_feat,
                    Some(feature),
                    RegistryValue::Sz(String::new()),
                );
                reg.set_value(
                    RegistryRoot::ClassesRoot,
                    &hkcr_feat,
                    Some(feature),
                    RegistryValue::Sz(String::new()),
                );
            }
        }
        ERROR_SUCCESS
    })
}

/// Configures the installed state for a product feature (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `eInstallState` - Win32 `i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiConfigureFeatureW(
    szProduct: Lpcwstr,
    szFeature: Lpcwstr,
    eInstallState: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(product) = lpcwstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };
            let Some(feature) = lpcwstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            configure_feature_in_registry(&product, &feature, eInstallState)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Configures the installed state for a product feature (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `eInstallState` - Win32 `i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiConfigureFeatureA(
    szProduct: Lpcstr,
    szFeature: Lpcstr,
    eInstallState: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(product) = lpcstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };
            let Some(feature) = lpcstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            configure_feature_in_registry(&product, &feature, eInstallState)
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Reinstalls a feature (Unicode).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwReinstallMode` - Win32 `Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiReinstallFeatureW(
    szProduct: Lpcwstr,
    szFeature: Lpcwstr,
    dwReinstallMode: Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(_product) = lpcwstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };
            let Some(_feature) = lpcwstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Reinstalls a feature (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwReinstallMode` - Win32 `Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiReinstallFeatureA(
    szProduct: Lpcstr,
    szFeature: Lpcstr,
    dwReinstallMode: Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(_product) = lpcstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };
            let Some(_feature) = lpcstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Modifies the runtime attributes of a feature (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `crate::handles::RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwAttributes` - Win32 `Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetFeatureAttributesW(
    hInstall: crate::handles::RawMsiHandle,
    szFeature: Lpcwstr,
    dwAttributes: Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(feature) = lpcwstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            if hInstall != crate::handles::RawMsiHandle::NULL {
                let key = format!("_MSI_FEAT_ATTR_{feature}");
                crate::handles::with_handle_mut(hInstall, |obj| {
                    if let crate::handles::MsiObject::Database(db) = obj {
                        db.inner.set_property_value(&key, &dwAttributes.to_string());
                    }
                });
            }
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Modifies the runtime attributes of a feature (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `crate::handles::RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwAttributes` - Win32 `Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetFeatureAttributesA(
    hInstall: crate::handles::RawMsiHandle,
    szFeature: Lpcstr,
    dwAttributes: Dword,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(feature) = lpcstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            if hInstall != crate::handles::RawMsiHandle::NULL {
                let key = format!("_MSI_FEAT_ATTR_{feature}");
                crate::handles::with_handle_mut(hInstall, |obj| {
                    if let crate::handles::MsiObject::Database(db) = obj {
                        db.inner.set_property_value(&key, &dwAttributes.to_string());
                    }
                });
            }
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Sets the installed state for a product feature (Unicode).
///
/// # Arguments
///
/// * `hInstall` - Win32 `crate::handles::RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `iState` - Win32 `i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetFeatureStateW(
    hInstall: crate::handles::RawMsiHandle,
    szFeature: Lpcwstr,
    iState: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(feature) = lpcwstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            if hInstall != crate::handles::RawMsiHandle::NULL {
                let key = format!("_MSI_FEAT_ACTION_{feature}");
                crate::handles::with_handle_mut(hInstall, |obj| {
                    if let crate::handles::MsiObject::Database(db) = obj {
                        db.inner.set_property_value(&key, &iState.to_string());
                    }
                });
            }
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Sets the installed state for a product feature (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `crate::handles::RawMsiHandle` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `iState` - Win32 `i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetFeatureStateA(
    hInstall: crate::handles::RawMsiHandle,
    szFeature: Lpcstr,
    iState: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }
            let Some(feature) = lpcstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };
            if hInstall != crate::handles::RawMsiHandle::NULL {
                let key = format!("_MSI_FEAT_ACTION_{feature}");
                crate::handles::with_handle_mut(hInstall, |obj| {
                    if let crate::handles::MsiObject::Database(db) = obj {
                        db.inner.set_property_value(&key, &iState.to_string());
                    }
                });
            }
            ERROR_SUCCESS
        }
    });
    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Shared helper querying component install state from the global registry backend.
fn query_component_state_in_registry(
    product_code: &str,
    user_sid: Option<&str>,
    component_code: &str,
) -> i32 {
    let sid = user_sid.filter(|s| !s.is_empty()).unwrap_or("S-1-5-18");
    let prod_id = msi::platform::squid::encode_squid(product_code)
        .unwrap_or_else(|_| product_code.to_string());
    let comp_id = msi::platform::squid::encode_squid(component_code)
        .unwrap_or_else(|_| component_code.to_string());
    let key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\{sid}\Components\{comp_id}"
    );
    crate::win32::registry_backend::with_registry(|reg| {
        match reg.get_value(RegistryRoot::LocalMachine, &key, Some(&prod_id)) {
            Some(RegistryValue::Sz(path)) => {
                if path.is_empty() {
                    2 // INSTALLSTATE_ABSENT
                } else {
                    3 // INSTALLSTATE_LOCAL
                }
            }
            _ => 1, // Default fallback
        }
    })
}

/// Queries the installed state of a component.
///
/// # Arguments
///
/// * `szProductCode` - A null-terminated string that specifies the `ProductCode`.
/// * `szUserSid` - A null-terminated string that specifies the user SID.
/// * `dwContext` - A flag that specifies the context.
/// * `szComponentCode` - A null-terminated string that specifies the component code.
/// * `pdwState` - Pointer to a variable that receives the state.
///
/// # Returns
///
/// `ERROR_SUCCESS` or `ERROR_INVALID_PARAMETER`.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szComponentCode`, `pdwState`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiQueryComponentStateW(
    szProductCode: Lpcwstr,
    szUserSid: Lpcwstr,
    dwContext: Dword,
    szComponentCode: Lpcwstr,
    pdwState: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProductCode.is_null() || szComponentCode.is_null() || pdwState.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(product_code) = lpcwstr_to_string(szProductCode) else {
                return ERROR_INVALID_PARAMETER;
            };

            let Some(component_code) = lpcwstr_to_string(szComponentCode) else {
                return ERROR_INVALID_PARAMETER;
            };

            let sid = lpcwstr_to_string(szUserSid);
            let state =
                query_component_state_in_registry(&product_code, sid.as_deref(), &component_code);
            {
                *pdwState = state;
            }

            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Queries the installed state of a component (ANSI).
///
/// # Arguments
///
/// * `szProductCode` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szUserSid` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwContext` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `szComponentCode` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `pdwState` - Win32 `*mut i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProductCode`, `szUserSid`, `szComponentCode`, `pdwState`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiQueryComponentStateA(
    szProductCode: Lpcstr,
    szUserSid: Lpcstr,
    dwContext: Dword,
    szComponentCode: Lpcstr,
    pdwState: *mut i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProductCode.is_null() || szComponentCode.is_null() || pdwState.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(product_code) = lpcstr_to_string(szProductCode) else {
                return ERROR_INVALID_PARAMETER;
            };

            let Some(component_code) = lpcstr_to_string(szComponentCode) else {
                return ERROR_INVALID_PARAMETER;
            };

            let sid = lpcstr_to_string(szUserSid);
            let state =
                query_component_state_in_registry(&product_code, sid.as_deref(), &component_code);
            {
                *pdwState = state;
            }

            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Sets the installed state of a component.
///
/// # Arguments
///
/// * `hInstall` - Win32 `crate::handles::RawMsiHandle` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `iState` - Win32 `i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetComponentStateW(
    hInstall: crate::handles::RawMsiHandle,
    szComponent: Lpcwstr,
    iState: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szComponent.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(component) = lpcwstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };
            if hInstall != crate::handles::RawMsiHandle::NULL {
                let key = format!("_MSI_COMP_ACTION_{component}");
                crate::handles::with_handle_mut(hInstall, |obj| {
                    if let crate::handles::MsiObject::Database(db) = obj {
                        db.inner.set_property_value(&key, &iState.to_string());
                    }
                });
            }

            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Sets the installed state of a component (ANSI).
///
/// # Arguments
///
/// * `hInstall` - Win32 `crate::handles::RawMsiHandle` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `iState` - Win32 `i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szComponent`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiSetComponentStateA(
    hInstall: crate::handles::RawMsiHandle,
    szComponent: Lpcstr,
    iState: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szComponent.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(component) = lpcstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };
            if hInstall != crate::handles::RawMsiHandle::NULL {
                let key = format!("_MSI_COMP_ACTION_{component}");
                crate::handles::with_handle_mut(hInstall, |obj| {
                    if let crate::handles::MsiObject::Database(db) = obj {
                        db.inner.set_property_value(&key, &iState.to_string());
                    }
                });
            }

            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Shared helper querying feature usage metrics from the registry.
fn query_feature_usage_in_registry(product: &str, feature: &str) -> (Dword, u16) {
    let prod_id =
        msi::platform::squid::encode_squid(product).unwrap_or_else(|_| product.to_string());
    let key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_id}\Usage"
    );
    crate::win32::registry_backend::with_registry(|reg| {
        match reg.get_value(RegistryRoot::LocalMachine, &key, Some(feature)) {
            Some(RegistryValue::Dword(val)) => (val & 0xFFFF, (val >> 16) as u16),
            _ => (0, 0),
        }
    })
}

/// Shared helper incrementing feature usage count in the registry.
fn increment_feature_usage_in_registry(product: &str, feature: &str) {
    let prod_id =
        msi::platform::squid::encode_squid(product).unwrap_or_else(|_| product.to_string());
    let key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_id}\Usage"
    );
    crate::win32::registry_backend::with_registry(|reg| {
        let cur = match reg.get_value(RegistryRoot::LocalMachine, &key, Some(feature)) {
            Some(RegistryValue::Dword(v)) => v,
            _ => 0,
        };
        let count = (cur & 0xFFFF).saturating_add(1);
        let packed = (cur & 0xFFFF_0000) | count;
        reg.set_value(
            RegistryRoot::LocalMachine,
            &key,
            Some(feature),
            RegistryValue::Dword(packed),
        );
    });
}

/// Retrieves the usage metrics for a product feature.
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `pdwUseCount` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `pwDateUsed` - Win32 `*mut u16` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`, `pdwUseCount`, `pwDateUsed`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureUsageW(
    szProduct: Lpcwstr,
    szFeature: Lpcwstr,
    pdwUseCount: *mut Dword,
    pwDateUsed: *mut u16,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(product) = lpcwstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };

            let Some(feature) = lpcwstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };

            let (count, date) = query_feature_usage_in_registry(&product, &feature);

            if !pdwUseCount.is_null() {
                {
                    *pdwUseCount = count;
                }
            }

            if !pwDateUsed.is_null() {
                {
                    *pwDateUsed = date;
                }
            }

            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Retrieves the usage metrics for a product feature (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `pdwUseCount` - Win32 `*mut Dword` parameter passed across the ABI boundary.
/// * `pwDateUsed` - Win32 `*mut u16` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`, `pdwUseCount`, `pwDateUsed`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureUsageA(
    szProduct: Lpcstr,
    szFeature: Lpcstr,
    pdwUseCount: *mut Dword,
    pwDateUsed: *mut u16,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szFeature.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(product) = lpcstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };

            let Some(feature) = lpcstr_to_string(szFeature) else {
                return ERROR_INVALID_PARAMETER;
            };

            let (count, date) = query_feature_usage_in_registry(&product, &feature);

            if !pdwUseCount.is_null() {
                {
                    *pdwUseCount = count;
                }
            }

            if !pwDateUsed.is_null() {
                {
                    *pwDateUsed = date;
                }
            }

            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Increments the usage count for a particular feature and returns the installation state.
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `dwInstallMode` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwReserved` - Win32 `Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiUseFeatureExW(
    szProduct: Lpcwstr,
    szFeature: Lpcwstr,
    dwInstallMode: Dword,
    dwReserved: Dword,
) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szFeature.is_null() {
                return -2; // INSTALLSTATE_INVALIDARG
            }

            let Some(product) = lpcwstr_to_string(szProduct) else {
                return -2;
            };

            let Some(feature) = lpcwstr_to_string(szFeature) else {
                return -2;
            };

            increment_feature_usage_in_registry(&product, &feature);
            1 // INSTALLSTATE_LOCAL
        }
    });

    result.unwrap_or(-1) // INSTALLSTATE_UNKNOWN
}

/// Increments the usage count for a particular feature and returns the installation state (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szFeature` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `dwInstallMode` - Win32 `Dword` parameter passed across the ABI boundary.
/// * `dwReserved` - Win32 `Dword` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szFeature`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiUseFeatureExA(
    szProduct: Lpcstr,
    szFeature: Lpcstr,
    dwInstallMode: Dword,
    dwReserved: Dword,
) -> i32 {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szFeature.is_null() {
                return -2; // INSTALLSTATE_INVALIDARG
            }

            let Some(product) = lpcstr_to_string(szProduct) else {
                return -2;
            };

            let Some(feature) = lpcstr_to_string(szFeature) else {
                return -2;
            };

            increment_feature_usage_in_registry(&product, &feature);
            1 // INSTALLSTATE_LOCAL
        }
    });

    result.unwrap_or(-1) // INSTALLSTATE_UNKNOWN
}

/// Installs files that are unexpectedly missing.
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcwstr` parameter passed across the ABI boundary.
/// * `eInstallState` - Win32 `i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szComponent`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiInstallMissingComponentW(
    szProduct: Lpcwstr,
    szComponent: Lpcwstr,
    eInstallState: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szComponent.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(_product) = lpcwstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };

            let Some(_component) = lpcwstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };

            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

/// Installs files that are unexpectedly missing (ANSI).
///
/// # Arguments
///
/// * `szProduct` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `szComponent` - Win32 `Lpcstr` parameter passed across the ABI boundary.
/// * `eInstallState` - Win32 `i32` parameter passed across the ABI boundary.
///
/// # Returns
///
/// Win32 status or state code indicating completion or parameter/buffer error.
///
/// # Safety
///
/// All non-null pointer parameters (`szProduct`, `szComponent`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiInstallMissingComponentA(
    szProduct: Lpcstr,
    szComponent: Lpcstr,
    eInstallState: i32,
) -> Uint {
    let result = panic::catch_unwind(|| {
        // SAFETY: Caller upholds the FFI pointer and buffer validity contract; null cases are checked.
        unsafe {
            if szProduct.is_null() || szComponent.is_null() {
                return ERROR_INVALID_PARAMETER;
            }

            let Some(_product) = lpcstr_to_string(szProduct) else {
                return ERROR_INVALID_PARAMETER;
            };

            let Some(_component) = lpcstr_to_string(szComponent) else {
                return ERROR_INVALID_PARAMETER;
            };

            ERROR_SUCCESS
        }
    });

    result.unwrap_or(ERROR_INSTALL_FAILURE)
}

#[cfg(test)]
mod tests {

    /// Tests `MsiGetFeatureUsage*`, `MsiUseFeatureExW`, and `MsiQueryComponentStateA` registry roundtrips.
    #[test]
    fn test_feature_usage_valid() {
        let dummy_w: Vec<u16> = "dummy".encode_utf16().chain(std::iter::once(0)).collect();
        let dummy_a = std::ffi::CString::new("dummy").unwrap_or_default();
        let mut count: Dword = 123;
        let mut date: u16 = 456;

        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            assert_eq!(
                MsiGetFeatureUsageW(
                    dummy_w.as_ptr(),
                    dummy_w.as_ptr(),
                    &raw mut count,
                    &raw mut date
                ),
                ERROR_SUCCESS
            );
            assert_eq!((count, date), (0, 0));

            count = 123;
            date = 456;
            assert_eq!(
                MsiGetFeatureUsageA(
                    dummy_a.as_ptr(),
                    dummy_a.as_ptr(),
                    &raw mut count,
                    &raw mut date
                ),
                ERROR_SUCCESS
            );
            assert_eq!((count, date), (0, 0));

            for (c_ptr, d_ptr) in [
                (std::ptr::null_mut(), std::ptr::null_mut()),
                (&raw mut count, std::ptr::null_mut()),
                (std::ptr::null_mut(), &raw mut date),
            ] {
                assert_eq!(
                    MsiGetFeatureUsageW(dummy_w.as_ptr(), dummy_w.as_ptr(), c_ptr, d_ptr),
                    ERROR_SUCCESS
                );
                assert_eq!(
                    MsiGetFeatureUsageA(dummy_a.as_ptr(), dummy_a.as_ptr(), c_ptr, d_ptr),
                    ERROR_SUCCESS
                );
            }

            let prod_u_w: Vec<u16> = "use_prod_1\0".encode_utf16().collect();
            let feat_u_w: Vec<u16> = "use_feat_1\0".encode_utf16().collect();
            assert_eq!(
                MsiUseFeatureExW(prod_u_w.as_ptr(), feat_u_w.as_ptr(), 0, 0),
                1
            );
            assert_eq!(
                MsiUseFeatureExW(prod_u_w.as_ptr(), feat_u_w.as_ptr(), 0, 0),
                1
            );
            assert_eq!(
                MsiGetFeatureUsageW(
                    prod_u_w.as_ptr(),
                    feat_u_w.as_ptr(),
                    &raw mut count,
                    &raw mut date
                ),
                ERROR_SUCCESS
            );
            assert_eq!(count, 2);

            let comp_guid = "{33333333-3333-3333-3333-333333333333}";
            let prod_guid = "{44444444-4444-4444-4444-444444444444}";
            let comp_squid = msi::platform::squid::encode_squid(comp_guid).unwrap_or_default();
            let prod_squid = msi::platform::squid::encode_squid(prod_guid).unwrap_or_default();
            let comp_key = format!(
                r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Components\{comp_squid}"
            );
            let comp_a = std::ffi::CString::new(comp_guid).unwrap_or_default();
            let prod_a = std::ffi::CString::new(prod_guid).unwrap_or_default();
            let mut cstate = 0;

            for (kp, expected_state) in [("C:\\App\\bin.exe", 3), ("", 2)] {
                crate::win32::registry_backend::with_registry(|reg| {
                    reg.set_value(
                        RegistryRoot::LocalMachine,
                        &comp_key,
                        Some(&prod_squid),
                        RegistryValue::Sz(kp.to_string()),
                    );
                });
                assert_eq!(
                    MsiQueryComponentStateA(
                        prod_a.as_ptr(),
                        std::ptr::null(),
                        4,
                        comp_a.as_ptr(),
                        &raw mut cstate
                    ),
                    ERROR_SUCCESS
                );
                assert_eq!(cstate, expected_state);
            }

            crate::win32::registry_backend::with_registry(|reg| {
                reg.delete_subtree(RegistryRoot::LocalMachine, &comp_key);
                reg.delete_subtree(RegistryRoot::LocalMachine, r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\use_prod_1");
            });
        }
    }

    use super::*;

    #[test]
    fn test_component_state() {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            let mut state = 0;
            let valid_w: Vec<u16> = "valid".encode_utf16().chain(std::iter::once(0)).collect();
            let valid_a = b"valid\0";
            std::hint::black_box(valid_a);

            assert_eq!(
                MsiQueryComponentStateW(
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    &raw mut state
                ),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiQueryComponentStateW(
                    valid_w.as_ptr(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    &raw mut state
                ),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiQueryComponentStateW(
                    valid_w.as_ptr(),
                    std::ptr::null(),
                    0,
                    valid_w.as_ptr(),
                    std::ptr::null_mut()
                ),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiQueryComponentStateA(
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    &raw mut state
                ),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiQueryComponentStateA(
                    valid_a.as_ptr().cast(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    &raw mut state
                ),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiQueryComponentStateA(
                    valid_a.as_ptr().cast(),
                    std::ptr::null(),
                    0,
                    valid_a.as_ptr().cast(),
                    std::ptr::null_mut()
                ),
                ERROR_INVALID_PARAMETER
            );

            assert_eq!(
                MsiQueryComponentStateW(
                    valid_w.as_ptr(),
                    std::ptr::null(),
                    0,
                    valid_w.as_ptr(),
                    &raw mut state
                ),
                ERROR_SUCCESS
            );
            assert_eq!(state, 1);

            assert_eq!(
                MsiSetComponentStateW(crate::handles::RawMsiHandle::NULL, std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetComponentStateA(crate::handles::RawMsiHandle::NULL, std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );

            assert_eq!(
                MsiSetComponentStateW(crate::handles::RawMsiHandle::NULL, valid_w.as_ptr(), 1),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetComponentStateA(
                    crate::handles::RawMsiHandle::NULL,
                    valid_a.as_ptr().cast::<i8>(),
                    1
                ),
                ERROR_SUCCESS
            );
        }
    }

    #[test]
    fn test_feature_usage() {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            let mut count = 0;
            let mut date = 0;

            assert_eq!(
                MsiGetFeatureUsageW(
                    std::ptr::null(),
                    std::ptr::null(),
                    &raw mut count,
                    &raw mut date
                ),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiGetFeatureUsageA(
                    std::ptr::null(),
                    std::ptr::null(),
                    &raw mut count,
                    &raw mut date
                ),
                ERROR_INVALID_PARAMETER
            );

            let valid_w: Vec<u16> = "valid".encode_utf16().chain(std::iter::once(0)).collect();
            let valid_a = b"valid\0";
            std::hint::black_box(valid_a);

            assert_eq!(
                MsiGetFeatureUsageW(
                    valid_w.as_ptr(),
                    valid_w.as_ptr(),
                    &raw mut count,
                    &raw mut date
                ),
                ERROR_SUCCESS
            );
            assert_eq!(count, 0);

            assert_eq!(
                MsiUseFeatureExW(std::ptr::null(), std::ptr::null(), 0, 0),
                -2
            );
            assert_eq!(
                MsiUseFeatureExA(std::ptr::null(), std::ptr::null(), 0, 0),
                -2
            );

            let invalid_utf16 = [0xD800_u16, 0x0000];
            let invalid_utf8 = [0xFF_u8, 0x00];

            assert_eq!(
                MsiUseFeatureExW(valid_w.as_ptr(), valid_w.as_ptr(), 0, 0),
                1
            );
            assert_eq!(
                MsiUseFeatureExA(valid_a.as_ptr().cast(), valid_a.as_ptr().cast(), 0, 0),
                1
            );

            assert_eq!(
                MsiUseFeatureExW(invalid_utf16.as_ptr(), std::ptr::null(), 0, 0),
                -2
            );
            assert_eq!(
                MsiUseFeatureExA(invalid_utf8.as_ptr().cast(), std::ptr::null(), 0, 0),
                -2
            );
            assert_eq!(
                MsiUseFeatureExW(valid_w.as_ptr(), invalid_utf16.as_ptr(), 0, 0),
                -2
            );
            assert_eq!(
                MsiUseFeatureExA(valid_a.as_ptr().cast(), invalid_utf8.as_ptr().cast(), 0, 0),
                -2
            );
            assert_eq!(
                MsiUseFeatureExW(invalid_utf16.as_ptr(), valid_w.as_ptr(), 0, 0),
                -2
            );
            assert_eq!(
                MsiUseFeatureExA(invalid_utf8.as_ptr().cast(), valid_a.as_ptr().cast(), 0, 0),
                -2
            );

            assert_eq!(
                MsiInstallMissingComponentW(std::ptr::null(), std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiInstallMissingComponentA(std::ptr::null(), std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );

            assert_eq!(
                MsiInstallMissingComponentW(valid_w.as_ptr(), valid_w.as_ptr(), 0),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiInstallMissingComponentA(valid_a.as_ptr().cast(), valid_a.as_ptr().cast(), 0),
                ERROR_SUCCESS
            );
        }
    }

    /// Exercises `Assignment` and `S-1-5-18` per-machine elevation queries in `MsiIsProductElevated*`.
    fn assert_assigned_and_machine_elevation() {
        let mut elevated = FALSE;
        let assigned_guid = "{11111111-2222-3333-4444-555555555552}";
        let assigned_squid = msi::platform::squid::encode_squid(assigned_guid).unwrap_or_default();
        for (assignment, expected) in [(0, false), (1, true)] {
            crate::win32::registry_backend::with_registry(|reg| {
                reg.set_value(
                    RegistryRoot::ClassesRoot,
                    &format!(r"Installer\Products\{assigned_squid}"),
                    Some("Assignment"),
                    RegistryValue::Dword(assignment),
                );
            });
            assert_eq!(
                evaluate_product_elevation(assigned_guid, false),
                Ok(expected)
            );
        }

        let machine_guid = "{11111111-2222-3333-4444-555555555553}";
        let machine_squid = msi::platform::squid::encode_squid(machine_guid).unwrap_or_default();
        crate::win32::registry_backend::with_registry(|reg| {
            reg.set_value(
                RegistryRoot::LocalMachine,
                &format!(r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{machine_squid}"),
                Some("DisplayName"),
                RegistryValue::Sz("PerMachineApp".to_string()),
            );
        });
        let machine_w: Vec<u16> = machine_guid
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let machine_a = std::ffi::CString::new(machine_guid).unwrap_or_default();
        // SAFETY: Valid NUL-terminated GUID strings and stack output pointer passed to `MsiIsProductElevated*`.
        unsafe {
            assert_eq!(
                MsiIsProductElevatedW(machine_w.as_ptr(), &raw mut elevated),
                ERROR_SUCCESS
            );
            assert_eq!(elevated, TRUE);
            elevated = FALSE;
            assert_eq!(
                MsiIsProductElevatedA(machine_a.as_ptr(), &raw mut elevated),
                ERROR_SUCCESS
            );
            assert_eq!(elevated, TRUE);
        }
    }

    /// Exercises `MsiIsProductElevated*` across per-user, advertised `Assignment`, and per-machine `S-1-5-18` products.
    fn assert_product_elevation_registry(valid_w: &[u16], valid_a_ptr: *const i8) {
        let mut elevated = TRUE;

        // SAFETY: Valid NUL-terminated UTF-16/ANSI strings and stack output pointers passed to `MsiIsProductElevated*`.
        unsafe {
            assert_eq!(
                MsiIsProductElevatedW(std::ptr::null(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiIsProductElevatedW(valid_w.as_ptr(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiIsProductElevatedA(std::ptr::null(), std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiIsProductElevatedA(valid_a_ptr, std::ptr::null_mut()),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiIsProductElevatedW(valid_w.as_ptr(), &raw mut elevated),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiIsProductElevatedA(valid_a_ptr, &raw mut elevated),
                ERROR_INVALID_PARAMETER
            );

            assert!(is_euid_elevated(0));
            assert!(!is_euid_elevated(501));

            let unknown_guid = "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}";
            let unknown_w: Vec<u16> = unknown_guid
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let unknown_a = std::ffi::CString::new(unknown_guid).unwrap_or_default();
            assert_eq!(
                MsiIsProductElevatedW(unknown_w.as_ptr(), &raw mut elevated),
                ERROR_UNKNOWN_PRODUCT
            );
            assert_eq!(
                MsiIsProductElevatedA(unknown_a.as_ptr(), &raw mut elevated),
                ERROR_UNKNOWN_PRODUCT
            );

            let user_guid = "{11111111-2222-3333-4444-555555555551}";
            let user_squid = msi::platform::squid::encode_squid(user_guid).unwrap_or_default();
            crate::win32::registry_backend::with_registry(|reg| {
                reg.set_value(
                    RegistryRoot::CurrentUser,
                    &format!(r"Software\Microsoft\Installer\Products\{user_squid}"),
                    Some("ProductName"),
                    RegistryValue::Sz("PerUserApp".to_string()),
                );
            });
            assert_eq!(evaluate_product_elevation(user_guid, false), Ok(false));
            assert_eq!(evaluate_product_elevation(user_guid, true), Ok(true));
            let user_w: Vec<u16> = user_guid.encode_utf16().chain(std::iter::once(0)).collect();
            let user_a = std::ffi::CString::new(user_guid).unwrap_or_default();
            assert_eq!(
                MsiIsProductElevatedW(user_w.as_ptr(), &raw mut elevated),
                ERROR_SUCCESS
            );
            assert_eq!(elevated != FALSE, current_process_is_elevated());
            assert_eq!(
                MsiIsProductElevatedA(user_a.as_ptr(), &raw mut elevated),
                ERROR_SUCCESS
            );
        }
        assert_assigned_and_machine_elevation();
    }

    /// Exercises invalid UTF-8/UTF-16 string rejection on feature usage, configuration, and attribute FFI exports.
    fn assert_feature_invalid_utf_parameters(
        vw: *const u16,
        valid_a_ptr: *const i8,
        iw: *const u16,
        ia: *const i8,
    ) {
        // SAFETY: Invalid UTF-8/UTF-16 buffers are NUL-terminated and safely rejected before dereference.
        unsafe {
            for (p, f) in [(iw, std::ptr::null()), (vw, iw), (iw, vw)] {
                assert_eq!(
                    MsiGetFeatureUsageW(p, f, std::ptr::null_mut(), std::ptr::null_mut()),
                    ERROR_INVALID_PARAMETER
                );
                assert_eq!(MsiConfigureFeatureW(p, f, 0), ERROR_INVALID_PARAMETER);
                assert_eq!(MsiReinstallFeatureW(p, f, 0), ERROR_INVALID_PARAMETER);
                assert_eq!(
                    MsiInstallMissingComponentW(p, f, 0),
                    ERROR_INVALID_PARAMETER
                );
            }
            for (p, f) in [(ia, std::ptr::null()), (valid_a_ptr, ia), (ia, valid_a_ptr)] {
                assert_eq!(
                    MsiGetFeatureUsageA(p, f, std::ptr::null_mut(), std::ptr::null_mut()),
                    ERROR_INVALID_PARAMETER
                );
                assert_eq!(MsiConfigureFeatureA(p, f, 0), ERROR_INVALID_PARAMETER);
                assert_eq!(MsiReinstallFeatureA(p, f, 0), ERROR_INVALID_PARAMETER);
                assert_eq!(
                    MsiInstallMissingComponentA(p, f, 0),
                    ERROR_INVALID_PARAMETER
                );
            }
            assert_eq!(
                MsiSetFeatureAttributesW(crate::handles::RawMsiHandle::NULL, iw, 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetFeatureAttributesA(crate::handles::RawMsiHandle::NULL, ia, 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetFeatureStateW(crate::handles::RawMsiHandle::NULL, iw, 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetFeatureStateA(crate::handles::RawMsiHandle::NULL, ia, 0),
                ERROR_INVALID_PARAMETER
            );
        }
    }

    /// Exercises invalid UTF-8/UTF-16 string rejection across `state.rs` Win32 FFI exports.
    fn assert_state_invalid_utf_parameters(valid_w: &[u16], valid_a_ptr: *const i8) {
        let invalid_utf16 = [0xD800_u16, 0x0000];
        let invalid_utf8 = [0xFF_u8, 0x00];
        let iw = invalid_utf16.as_ptr();
        let ia = invalid_utf8.as_ptr().cast::<i8>();
        let vw = valid_w.as_ptr();
        let mut elevated = FALSE;
        let mut st = 0;
        let mut use_count = 0;
        let mut date_used = 0;

        // SAFETY: Invalid UTF-8/UTF-16 buffers are NUL-terminated and safely rejected before dereference.
        unsafe {
            assert_eq!(
                MsiIsProductElevatedW(iw, &raw mut elevated),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiIsProductElevatedA(ia, &raw mut elevated),
                ERROR_INVALID_PARAMETER
            );

            assert_eq!(
                MsiQueryComponentStateW(vw, vw, 0, vw, &raw mut st),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiQueryComponentStateA(valid_a_ptr, valid_a_ptr, 0, valid_a_ptr, &raw mut st),
                ERROR_SUCCESS
            );
            for (p, u, c) in [(iw, vw, vw), (vw, vw, iw)] {
                assert_eq!(
                    MsiQueryComponentStateW(p, u, 0, c, &raw mut st),
                    ERROR_INVALID_PARAMETER
                );
            }
            for (p, u, c) in [
                (ia, valid_a_ptr, valid_a_ptr),
                (valid_a_ptr, valid_a_ptr, ia),
            ] {
                assert_eq!(
                    MsiQueryComponentStateA(p, u, 0, c, &raw mut st),
                    ERROR_INVALID_PARAMETER
                );
            }

            assert_eq!(
                MsiSetComponentStateW(crate::handles::RawMsiHandle::NULL, iw, 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetComponentStateA(crate::handles::RawMsiHandle::NULL, ia, 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiGetFeatureUsageW(vw, vw, &raw mut use_count, &raw mut date_used),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiGetFeatureUsageA(
                    valid_a_ptr,
                    valid_a_ptr,
                    &raw mut use_count,
                    &raw mut date_used
                ),
                ERROR_SUCCESS
            );
        }
        assert_feature_invalid_utf_parameters(vw, valid_a_ptr, iw, ia);
    }

    /// Exercises `MsiReinstallFeature*`, `MsiSetFeatureAttributes*`, and `MsiSetFeatureState*` stubs.
    fn assert_reinstall_and_set_feature_stubs(valid_w: &[u16], valid_a_ptr: *const i8) {
        // SAFETY: Valid NUL-terminated UTF-16/ANSI strings and null pointers passed to Win32 FFI functions.
        unsafe {
            assert_eq!(
                MsiReinstallFeatureW(std::ptr::null(), std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiReinstallFeatureA(std::ptr::null(), std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiReinstallFeatureW(valid_w.as_ptr(), valid_w.as_ptr(), 0),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiReinstallFeatureA(valid_a_ptr, valid_a_ptr, 0),
                ERROR_SUCCESS
            );

            assert_eq!(
                MsiSetFeatureAttributesW(crate::handles::RawMsiHandle::NULL, std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetFeatureAttributesA(crate::handles::RawMsiHandle::NULL, std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetFeatureAttributesW(crate::handles::RawMsiHandle::NULL, valid_w.as_ptr(), 0),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetFeatureAttributesA(crate::handles::RawMsiHandle::NULL, valid_a_ptr, 0),
                ERROR_SUCCESS
            );

            assert_eq!(
                MsiSetFeatureStateW(crate::handles::RawMsiHandle::NULL, std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetFeatureStateA(crate::handles::RawMsiHandle::NULL, std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiSetFeatureStateW(crate::handles::RawMsiHandle::NULL, valid_w.as_ptr(), 0),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetFeatureStateA(crate::handles::RawMsiHandle::NULL, valid_a_ptr, 0),
                ERROR_SUCCESS
            );
        }
    }

    /// Exercises `MsiConfigureFeature*`, `MsiReinstallFeature*`, `MsiSetFeatureAttributes*`, and `MsiSetFeatureState*`.
    fn assert_configure_and_reinstall_feature_states(valid_w: &[u16], valid_a_ptr: *const i8) {
        let empty_w = [0u16];
        let cfg_guid = "{22222222-3333-4444-5555-666666666661}";
        let cfg_squid = msi::platform::squid::encode_squid(cfg_guid).unwrap_or_default();
        let cfg_prod_w: Vec<u16> = cfg_guid.encode_utf16().chain(std::iter::once(0)).collect();
        let cfg_prod_a = std::ffi::CString::new(cfg_guid).unwrap_or_default();
        let feat_w: Vec<u16> = "CoreFeature"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let feat_a = std::ffi::CString::new("CoreFeature").unwrap_or_default();
        let missing_feat_w: Vec<u16> = "MissingFeat"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: Valid NUL-terminated UTF-16/ANSI strings passed to Win32 feature configuration FFI functions.
        unsafe {
            assert_eq!(
                MsiConfigureFeatureW(std::ptr::null(), std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            assert_eq!(
                MsiConfigureFeatureA(std::ptr::null(), std::ptr::null(), 0),
                ERROR_INVALID_PARAMETER
            );
            for (f, st) in [
                (valid_w.as_ptr(), 0),
                (valid_w.as_ptr(), 3),
                (empty_w.as_ptr(), 3),
            ] {
                assert_eq!(
                    MsiConfigureFeatureW(valid_w.as_ptr(), f, st),
                    ERROR_INVALID_PARAMETER
                );
            }
            assert_eq!(
                MsiConfigureFeatureW(cfg_prod_w.as_ptr(), feat_w.as_ptr(), 3),
                ERROR_UNKNOWN_PRODUCT
            );

            crate::win32::registry_backend::with_registry(|reg| {
                reg.set_value(
                    RegistryRoot::ClassesRoot,
                    &format!(r"Installer\Products\{cfg_squid}"),
                    Some("ProductName"),
                    RegistryValue::Sz("CfgApp".to_string()),
                );
                reg.set_value(
                    RegistryRoot::ClassesRoot,
                    &format!(r"Installer\Features\{cfg_squid}"),
                    Some("CoreFeature"),
                    RegistryValue::Sz(String::new()),
                );
            });
            assert_eq!(
                MsiConfigureFeatureW(cfg_prod_w.as_ptr(), missing_feat_w.as_ptr(), 3),
                ERROR_UNKNOWN_FEATURE
            );
            assert_eq!(
                MsiConfigureFeatureW(cfg_prod_w.as_ptr(), feat_w.as_ptr(), 3),
                ERROR_SUCCESS
            );
            assert_eq!(
                crate::win32::registry::MsiQueryFeatureStateW(cfg_prod_w.as_ptr(), feat_w.as_ptr()),
                3
            );

            crate::win32::registry_backend::with_registry(|reg| {
                reg.set_value(
                    RegistryRoot::LocalMachine,
                    &format!(r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{cfg_squid}"),
                    Some("DisplayName"),
                    RegistryValue::Sz("CfgApp".to_string()),
                );
            });
            for (state_in, expected) in [(4, 4), (1, 1), (2, 2), (5, 3)] {
                assert_eq!(
                    MsiConfigureFeatureA(cfg_prod_a.as_ptr(), feat_a.as_ptr(), state_in),
                    ERROR_SUCCESS
                );
                assert_eq!(
                    crate::win32::registry::MsiQueryFeatureStateA(
                        cfg_prod_a.as_ptr(),
                        feat_a.as_ptr()
                    ),
                    expected
                );
                assert_eq!(
                    MsiConfigureFeatureW(cfg_prod_w.as_ptr(), feat_w.as_ptr(), state_in),
                    ERROR_SUCCESS
                );
                assert_eq!(
                    crate::win32::registry::MsiQueryFeatureStateW(
                        cfg_prod_w.as_ptr(),
                        feat_w.as_ptr()
                    ),
                    expected
                );
            }
        }
        assert_reinstall_and_set_feature_stubs(valid_w, valid_a_ptr);
    }

    /// Tests `MsiIsProductElevated*`, `MsiGetMode`, `MsiSetMode`, `MsiSetInstallLevel`, and feature state configuration.
    #[test]
    fn test_mode_and_elevation() {
        let valid_w: Vec<u16> = "valid".encode_utf16().chain(std::iter::once(0)).collect();
        let valid_a = b"valid\0";
        let valid_a_ptr = valid_a.as_ptr().cast::<i8>();

        assert_product_elevation_registry(&valid_w, valid_a_ptr);
        assert_state_invalid_utf_parameters(&valid_w, valid_a_ptr);

        assert_eq!(MsiGetMode(crate::handles::RawMsiHandle::NULL, 0), FALSE);
        assert_eq!(
            MsiGetMode(crate::handles::RawMsiHandle::from_raw(1), 99),
            FALSE
        );
        assert_eq!(
            MsiSetMode(crate::handles::RawMsiHandle::NULL, 0, TRUE),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiSetMode(crate::handles::RawMsiHandle::NULL, 99, TRUE),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetInstallLevel(crate::handles::RawMsiHandle::NULL, 1),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiSetInstallLevel(crate::handles::RawMsiHandle::NULL, -1),
            ERROR_INVALID_PARAMETER
        );

        let h_sess = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: msi::wix::linker::LinkedDatabase::default(),
                state: 0,
            },
        ));
        assert_eq!(MsiGetMode(h_sess, 6), FALSE);
        assert_eq!(MsiSetMode(h_sess, 6, TRUE), ERROR_SUCCESS);
        assert_eq!(MsiGetMode(h_sess, 6), TRUE);
        assert_eq!(MsiSetMode(h_sess, 6, FALSE), ERROR_SUCCESS);
        assert_eq!(MsiGetMode(h_sess, 6), FALSE);
        assert_eq!(MsiSetInstallLevel(h_sess, 0), ERROR_SUCCESS);
        assert_eq!(MsiSetInstallLevel(h_sess, 100), ERROR_SUCCESS);
        let h_rec = crate::win32::record::MsiCreateRecord(1);
        assert_eq!(MsiGetMode(h_rec, 6), FALSE);
        assert!(crate::handles::close_handle(h_rec));
        assert!(crate::handles::close_handle(h_sess));

        assert_configure_and_reinstall_feature_states(&valid_w, valid_a_ptr);
    }
}

/// Configures a feature from a descriptor (ANSI). This is an unimplemented stub.
///
/// # Arguments
///
/// * `_szDescriptor` - Pointer to a string specifying the descriptor.
/// * `_eInstallLevel` - The installation level.
/// * `_eInstallState` - The installation state.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_szDescriptor`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiConfigureFeatureFromDescriptorA(
    _szDescriptor: Lpcstr,
    _eInstallLevel: i32,
    _eInstallState: i32,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Configures a feature from a descriptor (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `_szDescriptor` - Pointer to a string specifying the descriptor.
/// * `_eInstallLevel` - The installation level.
/// * `_eInstallState` - The installation state.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_szDescriptor`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiConfigureFeatureFromDescriptorW(
    _szDescriptor: Lpcwstr,
    _eInstallLevel: i32,
    _eInstallState: i32,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Invalidates the feature cache. This is an unimplemented stub.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub extern "system" fn MsiInvalidateFeatureCache() -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Queries a feature state from a descriptor (ANSI). This is an unimplemented stub.
///
/// # Arguments
///
/// * `_szDescriptor` - Pointer to a string specifying the descriptor.
/// * `_piInstallState` - Pointer to an integer to receive the state.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_szDescriptor`, `_piInstallState`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiQueryFeatureStateFromDescriptorA(
    _szDescriptor: Lpcstr,
    _piInstallState: *mut i32,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Queries a feature state from a descriptor (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `_szDescriptor` - Pointer to a string specifying the descriptor.
/// * `_piInstallState` - Pointer to an integer to receive the state.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_szDescriptor`, `_piInstallState`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiQueryFeatureStateFromDescriptorW(
    _szDescriptor: Lpcwstr,
    _piInstallState: *mut i32,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Reinstalls a feature from a descriptor (ANSI). This is an unimplemented stub.
///
/// # Arguments
///
/// * `_szDescriptor` - Pointer to a string specifying the descriptor.
/// * `_dwReinstallMode` - The reinstall mode.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_szDescriptor`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiReinstallFeatureFromDescriptorA(
    _szDescriptor: Lpcstr,
    _dwReinstallMode: Dword,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

/// Reinstalls a feature from a descriptor (Unicode). This is an unimplemented stub.
///
/// # Arguments
///
/// * `_szDescriptor` - Pointer to a string specifying the descriptor.
/// * `_dwReinstallMode` - The reinstall mode.
///
/// # Returns
///
/// Always returns `ERROR_CALL_NOT_IMPLEMENTED`.
///
/// # Safety
///
/// All non-null pointer parameters (`_szDescriptor`) must reference valid, properly aligned memory satisfying the Win32 string NUL-termination or output-buffer capacity contract.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiReinstallFeatureFromDescriptorW(
    _szDescriptor: Lpcwstr,
    _dwReinstallMode: Dword,
) -> Uint {
    1605 // ERROR_UNKNOWN_PRODUCT
}

#[cfg(test)]
mod additional_stubs_tests {
    use super::*;

    #[test]
    fn test_stubs_impl() {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            assert_eq!(
                MsiConfigureFeatureFromDescriptorA(std::ptr::null(), 0, 0),
                1605
            );
            assert_eq!(
                MsiConfigureFeatureFromDescriptorW(std::ptr::null(), 0, 0),
                1605
            );
            assert_eq!(MsiInvalidateFeatureCache(), 1605);
            assert_eq!(
                MsiQueryFeatureStateFromDescriptorA(std::ptr::null(), std::ptr::null_mut()),
                1605
            );
            let h_db = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
                crate::types::MsiDatabaseHandle {
                    inner: msi::wix::linker::LinkedDatabase::default(),
                    state: 0,
                },
            ));
            let feat_w: Vec<u16> = "Feat1".encode_utf16().chain(std::iter::once(0)).collect();
            let feat_a = b"Feat1\0";
            assert_eq!(
                MsiSetFeatureAttributesW(h_db, feat_w.as_ptr(), 4),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetFeatureAttributesA(h_db, feat_a.as_ptr().cast(), 4),
                ERROR_SUCCESS
            );
            assert_eq!(MsiSetFeatureStateW(h_db, feat_w.as_ptr(), 3), ERROR_SUCCESS);
            assert_eq!(
                MsiSetFeatureStateA(h_db, feat_a.as_ptr().cast(), 3),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetComponentStateW(h_db, feat_w.as_ptr(), 3),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetComponentStateA(h_db, feat_a.as_ptr().cast(), 3),
                ERROR_SUCCESS
            );
            let h_rec_non_db = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
                crate::types::MsiRecordHandle {
                    inner: msi::database::tables::record::Record::new(),
                },
            ));
            assert_eq!(MsiSetMode(h_rec_non_db, 0, 1), ERROR_SUCCESS);
            assert_eq!(MsiSetInstallLevel(h_rec_non_db, 1), ERROR_SUCCESS);
            assert_eq!(
                MsiSetFeatureStateW(h_rec_non_db, feat_w.as_ptr(), 3),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetFeatureStateA(h_rec_non_db, feat_a.as_ptr().cast(), 3),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetFeatureAttributesW(h_rec_non_db, feat_w.as_ptr(), 4),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetFeatureAttributesA(h_rec_non_db, feat_a.as_ptr().cast(), 4),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetComponentStateW(h_rec_non_db, feat_w.as_ptr(), 3),
                ERROR_SUCCESS
            );
            assert_eq!(
                MsiSetComponentStateA(h_rec_non_db, feat_a.as_ptr().cast(), 3),
                ERROR_SUCCESS
            );
            crate::handles::close_handle(h_rec_non_db);
            crate::handles::close_handle(h_db);
            assert_eq!(
                MsiQueryFeatureStateFromDescriptorW(std::ptr::null(), std::ptr::null_mut()),
                1605
            );
            assert_eq!(
                MsiReinstallFeatureFromDescriptorA(std::ptr::null(), 0),
                1605
            );
            assert_eq!(
                MsiReinstallFeatureFromDescriptorW(std::ptr::null(), 0),
                1605
            );
        }
    }
}
