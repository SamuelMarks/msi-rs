//! C-ABI implementation of the Windows Installer Execution API for component locators.

use std::ffi::c_char;

/// Represents a requested feature state integer.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureState(pub i32);

/// Represents a requested component state integer.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComponentState(pub i32);

/// Returns the full component path, performing any necessary installation.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_feature` - The feature ID.
/// * `sz_component` - The component ID.
/// * `dw_install_mode` - The installation mode.
/// * `lp_path_buf` - The buffer to receive the path.
/// * `pcch_path_buf` - The size of the buffer.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
/// Returns `0` (`ERROR_CALL_NOT_IMPLEMENTED`) as this is currently a stub.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideComponentW(
    sz_product: crate::action::ProductCodeW,
    sz_feature: *const u16,
    sz_component: *const u16,
    dw_install_mode: u32,
    lp_path_buf: *mut u16,
    pcch_path_buf: *mut u32,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let Some(product) = crate::win32::strings::lpcwstr_to_string(sz_product.0) else {
            return 87; // ERROR_INVALID_PARAMETER
        };
        let Some(feature) = crate::win32::strings::lpcwstr_to_string(sz_feature) else {
            return 87;
        };
        let Some(component) = crate::win32::strings::lpcwstr_to_string(sz_component) else {
            return 87;
        };
        match msi::execution::locator::provide_component(
            &product,
            &feature,
            &component,
            msi::execution::locator::InstallMode(i32::from_ne_bytes(dw_install_mode.to_ne_bytes())),
        ) {
            Ok(path) if !lp_path_buf.is_null() || !pcch_path_buf.is_null() => {
                crate::win32::strings::string_to_lpwstr(&path, lp_path_buf, pcch_path_buf)
            }
            Ok(_) => 0,
            Err(e) => crate::error::map_msi_error_to_lstatus(&e),
        }
    }
}

/// Returns the full component path, performing any necessary installation.
///
/// # Arguments
///
/// * `sz_product` - The product code.
/// * `sz_feature` - The feature ID.
/// * `sz_component` - The component ID.
/// * `dw_install_mode` - The installation mode.
/// * `lp_path_buf` - The buffer to receive the path.
/// * `pcch_path_buf` - The size of the buffer.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideComponentA(
    sz_product: crate::action::ProductCodeA,
    sz_feature: *const c_char,
    sz_component: *const c_char,
    dw_install_mode: u32,
    lp_path_buf: *mut c_char,
    pcch_path_buf: *mut u32,
) -> u32 {
    let Some(product) = ({
        // SAFETY: Pointer satisfies FFI contract.
        unsafe { crate::win32::strings::lpcstr_to_string(sz_product.0) }
    }) else {
        return 87; // ERROR_INVALID_PARAMETER
    };
    let Some(feature) = ({
        // SAFETY: Pointer satisfies FFI contract.
        unsafe { crate::win32::strings::lpcstr_to_string(sz_feature) }
    }) else {
        return 87; // ERROR_INVALID_PARAMETER
    };
    let Some(component) = ({
        // SAFETY: Pointer satisfies FFI contract.
        unsafe { crate::win32::strings::lpcstr_to_string(sz_component) }
    }) else {
        return 87; // ERROR_INVALID_PARAMETER
    };
    match msi::execution::locator::provide_component(
        &product,
        &feature,
        &component,
        msi::execution::locator::InstallMode(i32::from_ne_bytes(dw_install_mode.to_ne_bytes())),
    ) {
        Ok(path) if !lp_path_buf.is_null() || !pcch_path_buf.is_null() => {
            {
                // SAFETY: Pointer satisfies FFI contract.
                unsafe { crate::win32::strings::string_to_lpstr(&path, lp_path_buf, pcch_path_buf) }
            }
        }
        Ok(_) => 0,
        Err(e) => crate::error::map_msi_error_to_lstatus(&e),
    }
}

/// Returns the full assembly path, performing any necessary installation.
///
/// # Arguments
///
/// * `sz_assembly_name` - The assembly name.
/// * `sz_app_context` - The application context.
/// * `dw_install_mode` - The installation mode.
/// * `dw_assembly_info` - The assembly info.
/// * `lp_path_buf` - The buffer to receive the path.
/// * `pcch_path_buf` - The size of the buffer.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideAssemblyW(
    sz_assembly_name: *const u16,
    sz_app_context: *const u16,
    dw_install_mode: u32,
    _dw_assembly_info: u32,
    lp_path_buf: *mut u16,
    pcch_path_buf: *mut u32,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let Some(assembly_name) = crate::win32::strings::lpcwstr_to_string(sz_assembly_name) else {
            return 87; // ERROR_INVALID_PARAMETER
        };
        let app_context = crate::win32::strings::lpcwstr_to_string(sz_app_context);
        match msi::execution::locator::provide_assembly(
            &assembly_name,
            app_context.as_deref(),
            msi::execution::locator::InstallMode(i32::from_ne_bytes(dw_install_mode.to_ne_bytes())),
        ) {
            Ok(path) if !lp_path_buf.is_null() || !pcch_path_buf.is_null() => {
                crate::win32::strings::string_to_lpwstr(&path, lp_path_buf, pcch_path_buf)
            }
            Ok(_) => 0,
            Err(e) => crate::error::map_msi_error_to_lstatus(&e),
        }
    }
}

/// Returns the full assembly path, performing any necessary installation.
///
/// # Arguments
///
/// * `sz_assembly_name` - The assembly name.
/// * `sz_app_context` - The application context.
/// * `dw_install_mode` - The installation mode.
/// * `dw_assembly_info` - The assembly info.
/// * `lp_path_buf` - The buffer to receive the path.
/// * `pcch_path_buf` - The size of the buffer.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideAssemblyA(
    sz_assembly_name: *const c_char,
    sz_app_context: *const c_char,
    dw_install_mode: u32,
    _dw_assembly_info: u32,
    lp_path_buf: *mut c_char,
    pcch_path_buf: *mut u32,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let Some(assembly_name) = crate::win32::strings::lpcstr_to_string(sz_assembly_name) else {
            return 87; // ERROR_INVALID_PARAMETER
        };
        let app_context = crate::win32::strings::lpcstr_to_string(sz_app_context);
        match msi::execution::locator::provide_assembly(
            &assembly_name,
            app_context.as_deref(),
            msi::execution::locator::InstallMode(i32::from_ne_bytes(dw_install_mode.to_ne_bytes())),
        ) {
            Ok(path) if !lp_path_buf.is_null() || !pcch_path_buf.is_null() => {
                crate::win32::strings::string_to_lpstr(&path, lp_path_buf, pcch_path_buf)
            }
            Ok(_) => 0,
            Err(e) => crate::error::map_msi_error_to_lstatus(&e),
        }
    }
}

/// Shared helper resolving the first registered keypath for a component SQUID in the global registry.
fn resolve_located_component_keypath(comp_squid: &str) -> Option<String> {
    let key = format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18\\Components\\{comp_squid}"
    );
    crate::win32::with_registry(|reg| {
        if !reg.has_key(
            msi::platform::registry_store::RegistryRoot::LocalMachine,
            &key,
        ) {
            return None;
        }
        let mut path = String::new();
        for (_, val) in reg.list_values(
            msi::platform::registry_store::RegistryRoot::LocalMachine,
            &key,
        ) {
            if let msi::platform::registry_store::RegistryValue::Sz(s) = val {
                path = s;
                break;
            }
        }
        Some(path)
    })
}

#[inline(never)]
/// Returns the full path to an installed component without installing it.
///
/// # Arguments
///
/// * `szComponent` - The component ID.
/// * `lpPathBuf` - The buffer to receive the path.
/// * `pcchBuf` - The size of the buffer.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// `INSTALLSTATE_UNKNOWN` or `INSTALLSTATE_LOCAL`.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "system" fn MsiLocateComponentW(
    szComponent: crate::win32::Lpcwstr,
    lpPathBuf: crate::win32::Lpwstr,
    pcchBuf: *mut crate::win32::Dword,
) -> i32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        if szComponent.is_null() {
            return -2; // INSTALLSTATE_INVALIDARG
        }

        let Some(component_code) = crate::win32::strings::lpcwstr_to_string(szComponent) else {
            return -2; // INSTALLSTATE_INVALIDARG
        };

        let Ok(comp_squid) = msi::platform::squid::encode_squid(&component_code) else {
            return -2; // INSTALLSTATE_INVALIDARG
        };

        let Some(path) = resolve_located_component_keypath(&comp_squid) else {
            return -1; // INSTALLSTATE_UNKNOWN
        };
        if !lpPathBuf.is_null() || !pcchBuf.is_null() {
            crate::win32::strings::string_to_lpwstr(&path, lpPathBuf, pcchBuf);
        }
        1 // INSTALLSTATE_LOCAL
    }
}

/// Returns the full path to an installed component without installing it.
///
/// # Arguments
///
/// * `szComponent` - The component ID.
/// * `lpPathBuf` - The buffer to receive the path.
/// * `pcchBuf` - The size of the buffer.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if any required pointer is NULL.
///
/// # Returns
///
/// `INSTALLSTATE_UNKNOWN` or `INSTALLSTATE_LOCAL`.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiLocateComponentA(
    szComponent: crate::win32::Lpcstr,
    lpPathBuf: crate::win32::Lpstr,
    pcchBuf: *mut crate::win32::Dword,
) -> i32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        if szComponent.is_null() {
            return -2; // INSTALLSTATE_INVALIDARG
        }

        let Some(component_code) = crate::win32::strings::lpcstr_to_string(szComponent) else {
            return -2; // INSTALLSTATE_INVALIDARG
        };

        let Ok(comp_squid) = msi::platform::squid::encode_squid(&component_code) else {
            return -2; // INSTALLSTATE_INVALIDARG
        };

        let Some(path) = resolve_located_component_keypath(&comp_squid) else {
            return -1; // INSTALLSTATE_UNKNOWN
        };
        if !lpPathBuf.is_null() || !pcchBuf.is_null() {
            crate::win32::strings::string_to_lpstr(&path, lpPathBuf, pcchBuf);
        }
        1 // INSTALLSTATE_LOCAL
    }
}

/// Returns the full component path from a descriptor (Unicode).
///
/// # Arguments
///
/// * `sz_descriptor` - Null-terminated UTF-16 Darwin descriptor string.
/// * `lp_path_buf` - Optional writable UTF-16 output buffer receiving the resolved path.
/// * `pcch_path_buf` - Optional in/out character capacity/length pointer.
/// * `pcch_args_offset` - Optional output pointer receiving the command-line argument offset.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`, `234` = `ERROR_MORE_DATA`).
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideComponentFromDescriptorW(
    sz_descriptor: *const u16,
    lp_path_buf: *mut u16,
    pcch_path_buf: *mut u32,
    pcch_args_offset: *mut u32,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let Some(desc) = crate::win32::strings::lpcwstr_to_string(sz_descriptor) else {
            return 87; // ERROR_INVALID_PARAMETER
        };
        let path =
            msi::execution::locator::provide_component_from_descriptor(&desc).unwrap_or_default();
        if let Some(off) = pcch_args_offset.as_mut() {
            *off = 0;
        }
        crate::win32::strings::string_to_lpwstr(&path, lp_path_buf, pcch_path_buf)
    }
}

/// Returns the full component path from a descriptor (ANSI).
///
/// # Arguments
///
/// * `sz_descriptor` - Null-terminated ANSI Darwin descriptor string.
/// * `lp_path_buf` - Optional writable ANSI output buffer receiving the resolved path.
/// * `pcch_path_buf` - Optional in/out character capacity/length pointer.
/// * `pcch_args_offset` - Optional output pointer receiving the command-line argument offset.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`, `234` = `ERROR_MORE_DATA`).
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideComponentFromDescriptorA(
    sz_descriptor: *const c_char,
    lp_path_buf: *mut c_char,
    pcch_path_buf: *mut u32,
    pcch_args_offset: *mut u32,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let Some(desc) = crate::win32::strings::lpcstr_to_string(sz_descriptor) else {
            return 87;
        };
        let path =
            msi::execution::locator::provide_component_from_descriptor(&desc).unwrap_or_default();
        if let Some(off) = pcch_args_offset.as_mut() {
            *off = 0;
        }
        crate::win32::strings::string_to_lpstr(&path, lp_path_buf, pcch_path_buf)
    }
}

/// Shared helper resolving a qualified component path from `HKCR\Installer\Components\<SQUID>`.
fn lookup_qualified_component_path(category: &str, qualifier: &str) -> String {
    let cat_id =
        msi::platform::squid::encode_squid(category).unwrap_or_else(|_| category.to_string());
    let key = format!(r"Installer\Components\{cat_id}");
    crate::win32::with_registry(|reg| {
        if let Some(msi::platform::registry_store::RegistryValue::Sz(s)) = reg.get_value(
            msi::platform::registry_store::RegistryRoot::ClassesRoot,
            &key,
            Some(qualifier),
        ) {
            return s;
        }
        String::new()
    })
}

/// Returns the full component path for a qualified component (Unicode).
///
/// # Arguments
///
/// * `sz_category` - Null-terminated UTF-16 component category GUID.
/// * `sz_qualifier` - Null-terminated UTF-16 qualifier identifier.
/// * `_dw_install_mode` - Requested `INSTALLMODE_*` behavior.
/// * `lp_path_buf` - Optional writable UTF-16 output buffer.
/// * `pcch_path_buf` - Optional in/out character capacity/length pointer.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`, `234` = `ERROR_MORE_DATA`).
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideQualifiedComponentW(
    sz_category: *const u16,
    sz_qualifier: *const u16,
    _dw_install_mode: u32,
    lp_path_buf: *mut u16,
    pcch_path_buf: *mut u32,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let (Some(cat), Some(qual)) = (
            crate::win32::strings::lpcwstr_to_string(sz_category),
            crate::win32::strings::lpcwstr_to_string(sz_qualifier),
        ) else {
            return 87;
        };
        let path = lookup_qualified_component_path(&cat, &qual);
        crate::win32::strings::string_to_lpwstr(&path, lp_path_buf, pcch_path_buf)
    }
}

/// Returns the full component path for a qualified component (ANSI).
///
/// # Arguments
///
/// * `sz_category` - Null-terminated ANSI component category GUID.
/// * `sz_qualifier` - Null-terminated ANSI qualifier identifier.
/// * `_dw_install_mode` - Requested `INSTALLMODE_*` behavior.
/// * `lp_path_buf` - Optional writable ANSI output buffer.
/// * `pcch_path_buf` - Optional in/out character capacity/length pointer.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`, `234` = `ERROR_MORE_DATA`).
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideQualifiedComponentA(
    sz_category: *const c_char,
    sz_qualifier: *const c_char,
    _dw_install_mode: u32,
    lp_path_buf: *mut c_char,
    pcch_path_buf: *mut u32,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let (Some(cat), Some(qual)) = (
            crate::win32::strings::lpcstr_to_string(sz_category),
            crate::win32::strings::lpcstr_to_string(sz_qualifier),
        ) else {
            return 87;
        };
        let path = lookup_qualified_component_path(&cat, &qual);
        crate::win32::strings::string_to_lpstr(&path, lp_path_buf, pcch_path_buf)
    }
}

/// Returns the full component path for a qualified component with advanced options (Unicode).
///
/// # Arguments
///
/// * `sz_category` - Null-terminated UTF-16 component category GUID.
/// * `sz_qualifier` - Null-terminated UTF-16 qualifier identifier.
/// * `dw_install_mode` - Requested `INSTALLMODE_*` behavior.
/// * `lp_path_buf` - Optional writable UTF-16 output buffer.
/// * `pcch_path_buf` - Optional in/out character capacity/length pointer.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`, `234` = `ERROR_MORE_DATA`).
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideQualifiedComponentExW(
    sz_category: *const u16,
    sz_qualifier: *const u16,
    dw_install_mode: u32,
    _sz_product: *const u16,
    _dw_unpublish_check: u32,
    _dw_context: u32,
    lp_path_buf: *mut u16,
    pcch_path_buf: *mut u32,
) -> u32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        MsiProvideQualifiedComponentW(
            sz_category,
            sz_qualifier,
            dw_install_mode,
            lp_path_buf,
            pcch_path_buf,
        )
    }
}

/// Returns the full component path for a qualified component with advanced options (ANSI).
///
/// # Arguments
///
/// * `sz_category` - Null-terminated ANSI component category GUID.
/// * `sz_qualifier` - Null-terminated ANSI qualifier identifier.
/// * `dw_install_mode` - Requested `INSTALLMODE_*` behavior.
/// * `lp_path_buf` - Optional writable ANSI output buffer.
/// * `pcch_path_buf` - Optional in/out character capacity/length pointer.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`, `234` = `ERROR_MORE_DATA`).
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiProvideQualifiedComponentExA(
    sz_category: *const c_char,
    sz_qualifier: *const c_char,
    dw_install_mode: u32,
    _sz_product: *const c_char,
    _dw_unpublish_check: u32,
    _dw_context: u32,
    lp_path_buf: *mut c_char,
    pcch_path_buf: *mut u32,
) -> u32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        MsiProvideQualifiedComponentA(
            sz_category,
            sz_qualifier,
            dw_install_mode,
            lp_path_buf,
            pcch_path_buf,
        )
    }
}

/// Shared helper extracting `(attributes, title, description)` for a feature from a product database handle.
#[allow(
    clippy::cast_sign_loss,
    reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
)]
fn extract_feature_info_from_handle(
    h_product: crate::handles::RawMsiHandle,
    feature: &str,
) -> (u32, String, String) {
    if h_product.is_null() {
        return (0, String::new(), String::new());
    }
    crate::handles::with_handle(h_product, |obj| {
        let crate::handles::MsiObject::Database(db) = obj else {
            return (0, String::new(), String::new());
        };
        db.inner
            .get_records("Feature")
            .iter()
            .find_map(|rec| {
                let fields = rec.fields();
                let is_match = matches!(
                    fields.first(),
                    Some(msi::database::tables::record::FieldValue::String(id)) if id == feature
                );
                if !is_match {
                    return None;
                }
                let title = match fields.get(2) {
                    Some(msi::database::tables::record::FieldValue::String(s)) => s.clone(),
                    _ => String::new(),
                };
                let desc = match fields.get(3) {
                    Some(msi::database::tables::record::FieldValue::String(s)) => s.clone(),
                    _ => String::new(),
                };
                let attrs = match fields.get(7) {
                    Some(msi::database::tables::record::FieldValue::Short(n)) => {
                        i32::from(*n) as u32
                    }
                    Some(msi::database::tables::record::FieldValue::Long(n)) => *n as u32,
                    _ => 0,
                };
                Some((attrs, title, desc))
            })
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

/// Returns descriptive information for a product feature (Unicode).
///
/// # Arguments
///
/// * `h_product` - Open product or database [`crate::handles::RawMsiHandle`].
/// * `sz_feature` - Null-terminated UTF-16 `Feature` primary key.
/// * `lp_attributes` - Optional output pointer receiving feature attribute flags.
/// * `lp_title_buf` - Optional writable UTF-16 buffer receiving the feature title.
/// * `pcch_title_buf` - Optional in/out character capacity/length pointer for `lp_title_buf`.
/// * `lp_help_buf` - Optional writable UTF-16 buffer receiving the feature description.
/// * `pcch_help_buf` - Optional in/out character capacity/length pointer for `lp_help_buf`.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`).
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureInfoW(
    h_product: crate::handles::RawMsiHandle,
    sz_feature: *const u16,
    lp_attributes: *mut u32,
    lp_title_buf: *mut u16,
    pcch_title_buf: *mut u32,
    lp_help_buf: *mut u16,
    pcch_help_buf: *mut u32,
) -> u32 {
    let Some(feat) = ({
        // SAFETY: Pointer satisfies FFI contract.
        unsafe { crate::win32::strings::lpcwstr_to_string(sz_feature) }
    }) else {
        return 87;
    };
    let (attrs, title, desc) = extract_feature_info_from_handle(h_product, &feat);
    if !lp_attributes.is_null() {
        // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
        unsafe {
            *lp_attributes = attrs;
        }
    }
    if !lp_title_buf.is_null() || !pcch_title_buf.is_null() {
        std::hint::black_box({
            // SAFETY: Pointer satisfies FFI contract.
            unsafe { crate::win32::strings::string_to_lpwstr(&title, lp_title_buf, pcch_title_buf) }
        });
    }
    if !lp_help_buf.is_null() || !pcch_help_buf.is_null() {
        std::hint::black_box({
            // SAFETY: Pointer satisfies FFI contract.
            unsafe { crate::win32::strings::string_to_lpwstr(&desc, lp_help_buf, pcch_help_buf) }
        });
    }
    0
}

/// Returns descriptive information for a product feature (ANSI).
///
/// # Arguments
///
/// * `h_product` - Open product or database [`crate::handles::RawMsiHandle`].
/// * `sz_feature` - Null-terminated ANSI `Feature` primary key.
/// * `lp_attributes` - Optional output pointer receiving feature attribute flags.
/// * `lp_title_buf` - Optional writable ANSI buffer receiving the feature title.
/// * `pcch_title_buf` - Optional in/out character capacity/length pointer for `lp_title_buf`.
/// * `lp_help_buf` - Optional writable ANSI buffer receiving the feature description.
/// * `pcch_help_buf` - Optional in/out character capacity/length pointer for `lp_help_buf`.
///
/// # Returns
///
/// Win32 status code (`0` = `ERROR_SUCCESS`, `87` = `ERROR_INVALID_PARAMETER`).
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetFeatureInfoA(
    h_product: crate::handles::RawMsiHandle,
    sz_feature: *const c_char,
    lp_attributes: *mut u32,
    lp_title_buf: *mut c_char,
    pcch_title_buf: *mut u32,
    lp_help_buf: *mut c_char,
    pcch_help_buf: *mut u32,
) -> u32 {
    let Some(feat) = ({
        // SAFETY: Pointer satisfies FFI contract.
        unsafe { crate::win32::strings::lpcstr_to_string(sz_feature) }
    }) else {
        return 87;
    };
    let (attrs, title, desc) = extract_feature_info_from_handle(h_product, &feat);
    if !lp_attributes.is_null() {
        // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
        unsafe {
            *lp_attributes = attrs;
        }
    }
    if !lp_title_buf.is_null() || !pcch_title_buf.is_null() {
        std::hint::black_box({
            // SAFETY: Pointer satisfies FFI contract.
            unsafe { crate::win32::strings::string_to_lpstr(&title, lp_title_buf, pcch_title_buf) }
        });
    }
    if !lp_help_buf.is_null() || !pcch_help_buf.is_null() {
        std::hint::black_box({
            // SAFETY: Pointer satisfies FFI contract.
            unsafe { crate::win32::strings::string_to_lpstr(&desc, lp_help_buf, pcch_help_buf) }
        });
    }
    0
}

/// Increments the usage metric for a feature and returns the installation state (Unicode).
///
/// # Arguments
///
/// * `sz_product` - Null-terminated UTF-16 `ProductCode` GUID.
/// * `sz_feature` - Null-terminated UTF-16 `Feature` identifier.
///
/// # Returns
///
/// `INSTALLSTATE_*` code describing the feature's current installation state.
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiUseFeatureW(
    sz_product: *const u16,
    sz_feature: *const u16,
) -> i32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe { crate::win32::state::MsiUseFeatureExW(sz_product, sz_feature, 0, 0) }
}

/// Increments the usage metric for a feature and returns the installation state (ANSI).
///
/// # Arguments
///
/// * `sz_product` - Null-terminated ANSI `ProductCode` GUID.
/// * `sz_feature` - Null-terminated ANSI `Feature` identifier.
///
/// # Returns
///
/// `INSTALLSTATE_*` code describing the feature's current installation state.
///
/// # Safety
///
/// Pointer arguments must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
#[must_use]
pub unsafe extern "system" fn MsiUseFeatureA(
    sz_product: *const c_char,
    sz_feature: *const c_char,
) -> i32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe { crate::win32::state::MsiUseFeatureExA(sz_product, sz_feature, 0, 0) }
}

/// Examines a shortcut and returns its product, feature name, and component if available.
///
/// # Arguments
///
/// * `sz_shortcut_target` - The shortcut file path.
/// * `sz_product_code` - Buffer for the product code.
/// * `sz_feature_id` - Buffer for the feature ID.
/// * `sz_component_code` - Buffer for the component code.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if `sz_shortcut_target` is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetShortcutTargetW(
    sz_shortcut_target: *const u16,
    sz_product_code: *mut u16,
    sz_feature_id: *mut u16,
    sz_component_code: *mut u16,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let Some(target) = crate::win32::strings::lpcwstr_to_string(sz_shortcut_target) else {
            return 87;
        };
        if let Ok((prod, feat, comp)) = msi::execution::locator::get_shortcut_target(&target) {
            let mut cch = 39;
            crate::win32::strings::string_to_lpwstr(&prod, sz_product_code, &raw mut cch);
            cch = 39;
            crate::win32::strings::string_to_lpwstr(&feat, sz_feature_id, &raw mut cch);
            cch = 39;
            crate::win32::strings::string_to_lpwstr(&comp, sz_component_code, &raw mut cch);
        }
        0
    }
}

/// Examines a shortcut and returns its product, feature name, and component if available.
///
/// # Arguments
///
/// * `sz_shortcut_target` - The shortcut file path.
/// * `sz_product_code` - Buffer for the product code.
/// * `sz_feature_id` - Buffer for the feature ID.
/// * `sz_component_code` - Buffer for the component code.
///
/// # Errors
///
/// Returns `87` (`ERROR_INVALID_PARAMETER`) if `sz_shortcut_target` is NULL.
///
/// # Returns
///
/// Win32 status code.
///
/// # Safety
///
/// Pointers must be valid or null.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "system" fn MsiGetShortcutTargetA(
    sz_shortcut_target: *const c_char,
    sz_product_code: *mut c_char,
    sz_feature_id: *mut c_char,
    sz_component_code: *mut c_char,
) -> u32 {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        let Some(target) = crate::win32::strings::lpcstr_to_string(sz_shortcut_target) else {
            return 87;
        };
        if let Ok((prod, feat, comp)) = msi::execution::locator::get_shortcut_target(&target) {
            let mut cch = 39;
            crate::win32::strings::string_to_lpstr(&prod, sz_product_code, &raw mut cch);
            cch = 39;
            crate::win32::strings::string_to_lpstr(&feat, sz_feature_id, &raw mut cch);
            cch = 39;
            crate::win32::strings::string_to_lpstr(&comp, sz_component_code, &raw mut cch);
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises `MsiLocateComponent*`, `MsiProvideComponentFromDescriptor*`, and empty-string `MsiProvide*` errors.
    fn assert_locator_locate_descriptor_and_empty_errors(da: *const i8, dw: &[u16]) {
        let empty_a = std::ffi::CString::new("").unwrap_or_default();
        let empty_w: Vec<u16> = vec![0];
        let mut sz = 0;
        let mut offset = 0;

        // SAFETY: Valid NUL-terminated or explicitly null pointers passed to Win32 locator FFI functions.
        unsafe {
            for (pa, pw) in [(std::ptr::null(), std::ptr::null()), (da, dw.as_ptr())] {
                assert_eq!(
                    MsiLocateComponentA(pa, std::ptr::null_mut(), &raw mut sz),
                    -2
                );
                assert_eq!(
                    MsiLocateComponentW(pw, std::ptr::null_mut(), &raw mut sz),
                    -2
                );
            }
            for (pa, pw, code) in [
                (std::ptr::null(), std::ptr::null(), 87),
                (da, dw.as_ptr(), 234),
            ] {
                assert_eq!(
                    MsiProvideComponentFromDescriptorA(
                        pa,
                        std::ptr::null_mut(),
                        &raw mut sz,
                        &raw mut offset
                    ),
                    code
                );
                assert_eq!(
                    MsiProvideComponentFromDescriptorW(
                        pw,
                        std::ptr::null_mut(),
                        &raw mut sz,
                        &raw mut offset
                    ),
                    code
                );
            }
            assert_eq!(
                MsiProvideComponentA(
                    crate::action::ProductCodeA(empty_a.as_ptr()),
                    empty_a.as_ptr(),
                    empty_a.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideComponentW(
                    crate::action::ProductCodeW(empty_w.as_ptr()),
                    empty_w.as_ptr(),
                    empty_w.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideAssemblyA(
                    empty_a.as_ptr(),
                    empty_a.as_ptr(),
                    0,
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideAssemblyW(
                    empty_w.as_ptr(),
                    empty_w.as_ptr(),
                    0,
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
        }
    }

    /// Exercises null-pointer and empty-string rejection across `MsiProvide*` and `MsiLocateComponent*` FFI exports.
    fn assert_locator_provide_and_locate_nulls(da: *const i8, dw: &[u16]) {
        let p_a = crate::action::ProductCodeA(da);
        let p_w = crate::action::ProductCodeW(dw.as_ptr());
        let mut sz = 0;

        // SAFETY: Valid NUL-terminated or explicitly null pointers passed to Win32 locator FFI functions.
        unsafe {
            for (prod, feat, comp, code) in [
                (crate::action::ProductCodeA(std::ptr::null()), da, da, 87),
                (p_a, std::ptr::null(), da, 87),
                (p_a, da, std::ptr::null(), 87),
                (p_a, da, da, 234),
            ] {
                assert_eq!(
                    MsiProvideComponentA(prod, feat, comp, 0, std::ptr::null_mut(), &raw mut sz),
                    code
                );
            }
            for (prod, feat, comp, code) in [
                (
                    crate::action::ProductCodeW(std::ptr::null()),
                    dw.as_ptr(),
                    dw.as_ptr(),
                    87,
                ),
                (p_w, std::ptr::null(), dw.as_ptr(), 87),
                (p_w, dw.as_ptr(), std::ptr::null(), 87),
                (p_w, dw.as_ptr(), dw.as_ptr(), 234),
            ] {
                assert_eq!(
                    MsiProvideComponentW(prod, feat, comp, 0, std::ptr::null_mut(), &raw mut sz),
                    code
                );
            }
            assert_eq!(
                MsiProvideAssemblyA(
                    std::ptr::null(),
                    da,
                    0,
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideAssemblyW(
                    std::ptr::null(),
                    dw.as_ptr(),
                    0,
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideAssemblyA(da, da, 0, 0, std::ptr::null_mut(), &raw mut sz),
                234
            );
            assert_eq!(
                MsiProvideAssemblyW(
                    dw.as_ptr(),
                    dw.as_ptr(),
                    0,
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                234
            );
        }
        assert_locator_locate_descriptor_and_empty_errors(da, dw);
    }

    /// Exercises `MsiGetComponentPath*` and `MsiGetComponentPathEx*` null guards.
    fn assert_locator_component_path_nulls(da: *const i8, dw: &[u16]) {
        let mut sz = 0;
        // SAFETY: Null and valid NUL-terminated pointers passed to `MsiGetComponentPath*`.
        unsafe {
            for ((pa, ca), (pw, cw)) in [
                ((std::ptr::null(), da), (std::ptr::null(), dw.as_ptr())),
                ((da, std::ptr::null()), (dw.as_ptr(), std::ptr::null())),
            ] {
                assert_eq!(
                    crate::win32::registry::MsiGetComponentPathA(
                        pa,
                        ca,
                        std::ptr::null_mut(),
                        &raw mut sz
                    ),
                    -1
                );
                assert_eq!(
                    crate::win32::registry::MsiGetComponentPathW(
                        pw,
                        cw,
                        std::ptr::null_mut(),
                        &raw mut sz
                    ),
                    -1
                );
                assert_eq!(
                    crate::win32::registry::MsiGetComponentPathExA(
                        pa,
                        ca,
                        std::ptr::null(),
                        0,
                        std::ptr::null_mut(),
                        &raw mut sz
                    ),
                    87
                );
                assert_eq!(
                    crate::win32::registry::MsiGetComponentPathExW(
                        pw,
                        cw,
                        std::ptr::null(),
                        0,
                        std::ptr::null_mut(),
                        &raw mut sz
                    ),
                    87
                );
            }
        }
    }

    /// Exercises `MsiGetComponentPath*`, `MsiQueryFeatureState*`, `MsiUseFeature*`, and `MsiGetShortcutTarget*` null guards.
    fn assert_locator_path_feature_and_shortcut_nulls(da: *const i8, dw: &[u16]) {
        assert_locator_component_path_nulls(da, dw);
        let mut p_dummy_out_a = [0_i8; 39];
        let mut p_dummy_out_w = [0_u16; 39];

        // SAFETY: Valid NUL-terminated or explicitly null pointers passed to Win32 FFI functions.
        unsafe {
            for ((pa, fa), (pw, fw)) in [
                ((std::ptr::null(), da), (std::ptr::null(), dw.as_ptr())),
                ((da, std::ptr::null()), (dw.as_ptr(), std::ptr::null())),
            ] {
                assert_eq!(crate::win32::registry::MsiQueryFeatureStateA(pa, fa), -1);
                assert_eq!(crate::win32::registry::MsiQueryFeatureStateW(pw, fw), -1);
                assert_eq!(crate::win32::state::MsiUseFeatureExA(pa, fa, 0, 0), -2);
                assert_eq!(crate::win32::state::MsiUseFeatureExW(pw, fw, 0, 0), -2);
            }

            for (pa, fa, pw, fw, code) in [
                (std::ptr::null(), da, std::ptr::null(), dw.as_ptr(), -2),
                (da, std::ptr::null(), dw.as_ptr(), std::ptr::null(), -2),
                (da, da, dw.as_ptr(), dw.as_ptr(), 1),
            ] {
                assert_eq!(MsiUseFeatureA(pa, fa), code);
                assert_eq!(MsiUseFeatureW(pw, fw), code);
            }

            for (out_a, out_w) in [
                (std::ptr::null_mut(), std::ptr::null_mut()),
                (p_dummy_out_a.as_mut_ptr(), p_dummy_out_w.as_mut_ptr()),
            ] {
                assert_eq!(
                    MsiGetShortcutTargetA(
                        std::ptr::null(),
                        out_a,
                        std::ptr::null_mut(),
                        std::ptr::null_mut()
                    ),
                    87
                );
                assert_eq!(
                    MsiGetShortcutTargetW(
                        std::ptr::null(),
                        out_w,
                        std::ptr::null_mut(),
                        std::ptr::null_mut()
                    ),
                    87
                );
            }
        }
    }

    /// Exercises qualified component, feature, component-path, and shortcut null-pointer checks.
    fn assert_locator_qualified_feature_and_shortcut_nulls(da: *const i8, dw: &[u16]) {
        let mut sz = 0;
        let mut attr = 0;

        // SAFETY: Valid NUL-terminated or explicitly null pointers passed to Win32 FFI functions.
        unsafe {
            for ((ca, qa), (cw, qw), code) in [
                ((std::ptr::null(), da), (std::ptr::null(), dw.as_ptr()), 87),
                ((da, std::ptr::null()), (dw.as_ptr(), std::ptr::null()), 87),
                ((da, da), (dw.as_ptr(), dw.as_ptr()), 234),
            ] {
                assert_eq!(
                    MsiProvideQualifiedComponentA(ca, qa, 0, std::ptr::null_mut(), &raw mut sz),
                    code
                );
                assert_eq!(
                    MsiProvideQualifiedComponentW(cw, qw, 0, std::ptr::null_mut(), &raw mut sz),
                    code
                );
                assert_eq!(
                    MsiProvideQualifiedComponentExA(
                        ca,
                        qa,
                        0,
                        da,
                        0,
                        0,
                        std::ptr::null_mut(),
                        &raw mut sz
                    ),
                    code
                );
                assert_eq!(
                    MsiProvideQualifiedComponentExW(
                        cw,
                        qw,
                        0,
                        dw.as_ptr(),
                        0,
                        0,
                        std::ptr::null_mut(),
                        &raw mut sz
                    ),
                    code
                );
            }

            assert_eq!(
                MsiGetFeatureInfoA(
                    crate::handles::RawMsiHandle::NULL,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                87
            );
            assert_eq!(
                MsiGetFeatureInfoW(
                    crate::handles::RawMsiHandle::NULL,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                87
            );
            assert_eq!(
                MsiGetFeatureInfoA(
                    crate::handles::RawMsiHandle::NULL,
                    da,
                    &raw mut attr,
                    std::ptr::null_mut(),
                    &raw mut sz,
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                MsiGetFeatureInfoW(
                    crate::handles::RawMsiHandle::NULL,
                    dw.as_ptr(),
                    &raw mut attr,
                    std::ptr::null_mut(),
                    &raw mut sz,
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
        }
        assert_locator_path_feature_and_shortcut_nulls(da, dw);
    }

    /// Tests Win32 locator, feature info, and shortcut target FFI exports across valid and null arguments.
    #[test]
    fn test_msi_locator_stubs() {
        let dummy_a = std::ffi::CString::new("dummy").unwrap_or_default();
        let dummy_w: Vec<u16> = "dummy".encode_utf16().chain(std::iter::once(0)).collect();
        assert_locator_provide_and_locate_nulls(dummy_a.as_ptr(), &dummy_w);
        assert_locator_qualified_feature_and_shortcut_nulls(dummy_a.as_ptr(), &dummy_w);

        let valid_guid = "{12345678-1234-1234-1234-123456789012}";
        let valid_squid = msi::platform::squid::encode_squid(valid_guid).unwrap_or_default();
        let key = format!("SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\INSTALLER\\USERDATA\\S-1-5-18\\COMPONENTS\\{valid_squid}");
        crate::win32::with_registry(|reg| {
            reg.set_value(
                msi::platform::registry_store::RegistryRoot::LocalMachine,
                &key,
                None,
                msi::platform::registry_store::RegistryValue::Sz(String::new()),
            );
        });

        let valid_a = std::ffi::CString::new(valid_guid).unwrap_or_default();
        let valid_w: Vec<u16> = valid_guid
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut sz = 0;

        // SAFETY: Valid NUL-terminated GUID strings and stack output buffers passed to FFI functions.
        unsafe {
            assert_eq!(
                MsiLocateComponentA(valid_a.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut()),
                1
            );
            assert_eq!(
                MsiLocateComponentW(valid_w.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut()),
                1
            );
            assert_eq!(
                MsiLocateComponentA(valid_a.as_ptr(), std::ptr::null_mut(), &raw mut sz),
                1
            );
            assert_eq!(
                MsiLocateComponentW(valid_w.as_ptr(), std::ptr::null_mut(), &raw mut sz),
                1
            );

            let mut out_a = [0_i8; 100];
            let mut out_sz = u32::try_from(out_a.len()).unwrap_or(100);
            assert_eq!(
                MsiLocateComponentA(valid_a.as_ptr(), out_a.as_mut_ptr(), &raw mut out_sz),
                1
            );

            let mut out_w = [0_u16; 100];
            let mut out_sz_w = u32::try_from(out_w.len()).unwrap_or(100);
            assert_eq!(
                MsiLocateComponentW(valid_w.as_ptr(), out_w.as_mut_ptr(), &raw mut out_sz_w),
                1
            );

            assert_eq!(
                MsiGetFeatureInfoA(
                    crate::handles::RawMsiHandle::NULL,
                    dummy_a.as_ptr(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                MsiGetFeatureInfoW(
                    crate::handles::RawMsiHandle::NULL,
                    dummy_w.as_ptr(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                MsiGetShortcutTargetA(
                    dummy_a.as_ptr(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                MsiGetShortcutTargetW(
                    dummy_w.as_ptr(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
        }

        crate::win32::with_registry(|reg| {
            reg.delete_value(
                msi::platform::registry_store::RegistryRoot::LocalMachine,
                &key,
                None,
            );
        });
    }

    #[test]
    fn test_locate_component_missed() {
        // null pointers
        let mut sz = 0;
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiLocateComponentA(std::ptr::null(), std::ptr::null_mut(), &raw mut sz) },
            -2
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiLocateComponentW(std::ptr::null(), std::ptr::null_mut(), &raw mut sz) },
            -2
        );

        // empty strings to hit locate_component Err
        let empty_a = std::ffi::CString::new("").unwrap_or_default();
        let empty_w: Vec<u16> = vec![0];
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiLocateComponentA(empty_a.as_ptr(), std::ptr::null_mut(), &raw mut sz) },
            -2
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiLocateComponentW(empty_w.as_ptr(), std::ptr::null_mut(), &raw mut sz) },
            -2
        );
        let err_a =
            std::ffi::CString::new("{00000000-0000-0000-0000-000000000000}").unwrap_or_default();
        let err_w: Vec<u16> = "{00000000-0000-0000-0000-000000000000}"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiLocateComponentA(err_a.as_ptr(), std::ptr::null_mut(), &raw mut sz) },
            -1
        );
        assert_eq!(
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            unsafe { MsiLocateComponentW(err_w.as_ptr(), std::ptr::null_mut(), &raw mut sz) },
            -1
        );
    }

    /// Exercises ANSI `MsiGetFeatureInfoA` and help-buffer size probes on `h_feat_db`.
    fn assert_locator_ansi_and_probe_feature_info(
        h_feat_db: crate::handles::RawMsiHandle,
        da: *const i8,
        dw: &[u16],
    ) {
        let mut attrs: u32 = 0;
        let mut title_a = [0i8; 64];
        let mut tcch_a: u32 = 64;
        let mut help_a = [0i8; 64];
        let mut hcch_a: u32 = 64;
        let mut hcch_probe_w: u32 = 0;
        let mut hcch_probe_a: u32 = 0;

        // SAFETY: Valid `h_feat_db` handle and stack output buffers passed to `MsiGetFeatureInfo*`.
        unsafe {
            let h_rec_f = crate::handles::alloc_handle(crate::handles::MsiObject::Record(
                crate::types::MsiRecordHandle {
                    inner: msi::database::tables::record::Record::new(),
                },
            ));
            assert_eq!(
                MsiGetFeatureInfoW(
                    h_rec_f,
                    dw.as_ptr(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
            assert!(crate::handles::close_handle(h_rec_f));

            assert_eq!(
                MsiGetFeatureInfoA(
                    h_feat_db,
                    da,
                    &raw mut attrs,
                    title_a.as_mut_ptr(),
                    &raw mut tcch_a,
                    help_a.as_mut_ptr(),
                    &raw mut hcch_a
                ),
                0
            );
            assert_eq!((tcch_a, hcch_a), (12, 11));
            assert_eq!(
                MsiGetFeatureInfoW(
                    h_feat_db,
                    dw.as_ptr(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &raw mut hcch_probe_w
                ),
                0
            );
            assert_eq!(hcch_probe_w, 11);
            assert_eq!(
                MsiGetFeatureInfoA(
                    h_feat_db,
                    da,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &raw mut hcch_probe_a
                ),
                0
            );
            assert_eq!(hcch_probe_a, 11);
        }
    }

    /// Exercises `MsiGetFeatureInfoA`/`W` against a live database containing `Feature` rows.
    fn assert_locator_live_feature_info(da: *const i8, dw: &[u16]) {
        use msi::database::tables::record::FieldValue;
        let mut feat_db = msi::wix::linker::LinkedDatabase::default();
        for (id, title, desc, attr) in [
            ("other", None, None, FieldValue::Long(32)),
            (
                "dummy",
                Some("FeatureTitle"),
                Some("FeatureDesc"),
                FieldValue::Short(16),
            ),
            ("null_attr", None, None, FieldValue::Null),
        ] {
            feat_db.add_record(
                "Feature",
                msi::database::tables::record::Record::with_fields(vec![
                    FieldValue::String(id.to_string()),
                    FieldValue::Null,
                    title.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    desc.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                    FieldValue::Short(1),
                    FieldValue::Short(1),
                    FieldValue::Null,
                    attr,
                ]),
            );
        }
        let h_feat_db = crate::handles::alloc_handle(crate::handles::MsiObject::Database(
            crate::types::MsiDatabaseHandle {
                inner: feat_db,
                state: 0,
            },
        ));
        let mut attrs: u32 = 0;
        let mut title_w = [0u16; 64];
        let mut tcch_w: u32 = 64;
        let mut help_w = [0u16; 64];
        let mut hcch_w: u32 = 64;

        // SAFETY: Valid feature database handle and stack output buffers passed to `MsiGetFeatureInfoW`.
        unsafe {
            assert_eq!(
                MsiGetFeatureInfoW(
                    h_feat_db,
                    dw.as_ptr(),
                    &raw mut attrs,
                    title_w.as_mut_ptr(),
                    &raw mut tcch_w,
                    help_w.as_mut_ptr(),
                    &raw mut hcch_w
                ),
                0
            );
            assert_eq!((attrs, tcch_w, hcch_w), (16, 12, 11));
            for (feat_name, expected_attr) in [("other", 32), ("null_attr", 0), ("missing", 0)] {
                let fw: Vec<u16> = feat_name.encode_utf16().chain(std::iter::once(0)).collect();
                assert_eq!(
                    MsiGetFeatureInfoW(
                        h_feat_db,
                        fw.as_ptr(),
                        &raw mut attrs,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut()
                    ),
                    0
                );
                assert_eq!(attrs, expected_attr);
            }
        }
        assert_locator_ansi_and_probe_feature_info(h_feat_db, da, dw);
        assert!(crate::handles::close_handle(h_feat_db));
    }

    /// Exercises `MsiProvideComponent*` and `MsiProvideAssembly*` buffer-sizing probes.
    fn assert_locator_provide_buffer_sizing(da: *const i8, dw: &[u16]) {
        let p_a = crate::action::ProductCodeA(da);
        let p_w = crate::action::ProductCodeW(dw.as_ptr());
        let mut out_path_w = [0u16; 64];
        let mut out_path_a = [0i8; 64];

        // SAFETY: Valid NUL-terminated strings and 64-element output buffers passed to FFI functions.
        unsafe {
            for expected_probe in [true, false] {
                let mut probe_cch: u32 = if expected_probe { 0 } else { 64 };
                let wide_out_ptr = if expected_probe {
                    std::ptr::null_mut()
                } else {
                    out_path_w.as_mut_ptr()
                };
                let ansi_out_ptr = if expected_probe {
                    std::ptr::null_mut()
                } else {
                    out_path_a.as_mut_ptr()
                };
                let code = if expected_probe { 234 } else { 0 };
                assert_eq!(
                    MsiProvideComponentW(
                        p_w,
                        dw.as_ptr(),
                        dw.as_ptr(),
                        0,
                        wide_out_ptr,
                        &raw mut probe_cch
                    ),
                    code
                );
                probe_cch = if expected_probe { 0 } else { 64 };
                assert_eq!(
                    MsiProvideComponentA(p_a, da, da, 0, ansi_out_ptr, &raw mut probe_cch),
                    code
                );
                probe_cch = if expected_probe { 0 } else { 64 };
                assert_eq!(
                    MsiProvideAssemblyW(
                        dw.as_ptr(),
                        dw.as_ptr(),
                        0,
                        0,
                        wide_out_ptr,
                        &raw mut probe_cch
                    ),
                    code
                );
                probe_cch = if expected_probe { 0 } else { 64 };
                assert_eq!(
                    MsiProvideAssemblyA(da, da, 0, 0, ansi_out_ptr, &raw mut probe_cch),
                    code
                );
            }
            assert_eq!(
                MsiProvideComponentW(
                    p_w,
                    dw.as_ptr(),
                    dw.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                MsiProvideComponentA(p_a, da, da, 0, std::ptr::null_mut(), std::ptr::null_mut()),
                0
            );
            assert_eq!(
                MsiProvideAssemblyW(
                    dw.as_ptr(),
                    dw.as_ptr(),
                    0,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                MsiProvideAssemblyA(da, da, 0, 0, std::ptr::null_mut(), std::ptr::null_mut()),
                0
            );
        }
    }

    /// Exercises qualified component registry lookup, buffer sizing, and `.lnk` Darwin descriptor parsing.
    fn assert_locator_qualified_and_shortcut_targets(da: *const i8, dw: &[u16]) {
        crate::win32::with_registry(|reg| {
            reg.set_value(
                msi::platform::registry_store::RegistryRoot::ClassesRoot,
                r"Installer\Components\dummy",
                Some("dummy"),
                msi::platform::registry_store::RegistryValue::Sz(r"C:\App\qual.dll".to_string()),
            );
            reg.set_value(
                msi::platform::registry_store::RegistryRoot::LocalMachine,
                r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Components\11111111111111111111111111111111",
                Some("0000"),
                msi::platform::registry_store::RegistryValue::Dword(1),
            );
        });
        assert_eq!(
            resolve_located_component_keypath("11111111111111111111111111111111"),
            Some(String::new())
        );

        let mut out_path_w = [0u16; 64];
        let mut q_cch: u32 = 64;
        let mut d_off: u32 = 0;

        // SAFETY: Valid NUL-terminated strings and stack buffers passed to Win32 FFI functions.
        unsafe {
            assert_eq!(
                MsiProvideQualifiedComponentW(
                    dw.as_ptr(),
                    dw.as_ptr(),
                    0,
                    out_path_w.as_mut_ptr(),
                    &raw mut q_cch
                ),
                0
            );
            assert_eq!(
                MsiProvideComponentFromDescriptorW(
                    dw.as_ptr(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &raw mut d_off
                ),
                0
            );
            assert_eq!(
                MsiProvideComponentFromDescriptorA(
                    da,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &raw mut d_off
                ),
                0
            );
        }
        assert_locator_provide_buffer_sizing(da, dw);

        crate::win32::with_registry(|reg| {
            reg.delete_subtree(
                msi::platform::registry_store::RegistryRoot::ClassesRoot,
                r"Installer\Components\dummy",
            );
            reg.delete_subtree(
                msi::platform::registry_store::RegistryRoot::LocalMachine,
                r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Components\11111111111111111111111111111111",
            );
        });

        assert_eq!(
            lookup_qualified_component_path("{11111111-1111-1111-1111-111111111111}", "q"),
            String::new()
        );
        assert_locator_lnk_darwin_descriptor();
    }

    /// Exercises `MsiGetShortcutTargetW`/`A` and `MsiProvideComponentFromDescriptorW`/`A` on a Darwin `.lnk` file.
    fn assert_locator_lnk_darwin_descriptor() {
        let lnk_path = std::env::temp_dir().join("msi_ffi_test_shortcut_target.lnk");
        let mut lnk_builder = msi::platform::shell::lnk::ShellLinkBuilder::new();
        lnk_builder
            .set_target(r"C:\App\app.exe")
            .set_darwin_descriptor("{11111111-1111-1111-1111-111111111111}[MainFeat]>{22222222-2222-2222-2222-222222222222}");
        assert!(lnk_builder.save(&lnk_path).is_ok());
        let lnk_str = lnk_path.to_string_lossy().to_string();
        let lnk_w: Vec<u16> = lnk_str.encode_utf16().chain(std::iter::once(0)).collect();
        let lnk_a = std::ffi::CString::new(lnk_str).unwrap_or_default();
        let mut sc_prod_w = [0u16; 39];
        let mut sc_feat_w = [0u16; 39];
        let mut sc_comp_w = [0u16; 39];
        let mut sc_prod_a = [0i8; 39];
        let mut sc_feat_a = [0i8; 39];
        let mut sc_comp_a = [0i8; 39];
        let empty_w = [0u16];
        let empty_a = b"\0";

        // SAFETY: Valid NUL-terminated `.lnk` paths and 39-element output buffers passed to FFI functions.
        unsafe {
            assert_eq!(
                MsiGetShortcutTargetW(
                    lnk_w.as_ptr(),
                    sc_prod_w.as_mut_ptr(),
                    sc_feat_w.as_mut_ptr(),
                    sc_comp_w.as_mut_ptr()
                ),
                0
            );
            assert_eq!(
                MsiGetShortcutTargetA(
                    lnk_a.as_ptr(),
                    sc_prod_a.as_mut_ptr(),
                    sc_feat_a.as_mut_ptr(),
                    sc_comp_a.as_mut_ptr()
                ),
                0
            );

            let mut desc_cch = 0u32;
            assert_eq!(
                MsiProvideComponentFromDescriptorW(
                    lnk_w.as_ptr(),
                    std::ptr::null_mut(),
                    &raw mut desc_cch,
                    std::ptr::null_mut()
                ),
                234
            );
            assert_eq!(
                MsiProvideComponentFromDescriptorA(
                    lnk_a.as_ptr(),
                    std::ptr::null_mut(),
                    &raw mut desc_cch,
                    std::ptr::null_mut()
                ),
                234
            );
            assert_eq!(
                MsiGetShortcutTargetW(
                    empty_w.as_ptr(),
                    sc_prod_w.as_mut_ptr(),
                    sc_feat_w.as_mut_ptr(),
                    sc_comp_w.as_mut_ptr()
                ),
                0
            );
            assert_eq!(
                MsiGetShortcutTargetA(
                    empty_a.as_ptr().cast(),
                    sc_prod_a.as_mut_ptr(),
                    sc_feat_a.as_mut_ptr(),
                    sc_comp_a.as_mut_ptr()
                ),
                0
            );
        }
        assert!(std::fs::remove_file(&lnk_path).is_ok());
    }

    /// Tests invalid UTF-8/UTF-16 string rejection, live `Feature` queries, and `.lnk` shortcut resolution.
    #[test]
    fn test_locate_component_invalid_guid() {
        let invalid_w = [0xD800_u16, 0x0000];
        let dummy_a = std::ffi::CString::new("dummy").unwrap_or_default();
        let dummy_w: Vec<u16> = "dummy".encode_utf16().chain(std::iter::once(0)).collect();
        let p_a = crate::action::ProductCodeA(dummy_a.as_ptr());
        let p_w = crate::action::ProductCodeW(dummy_w.as_ptr());
        let invalid_a = [i8::from_ne_bytes([0xFF]), 0x00];
        let p_invalid_a = crate::action::ProductCodeA(invalid_a.as_ptr());
        let p_invalid_w = crate::action::ProductCodeW(invalid_w.as_ptr());
        let mut sz = 0;

        // SAFETY: Invalid UTF-8/UTF-16 sequences are NUL-terminated and safely rejected before dereference.
        unsafe {
            assert_eq!(
                MsiProvideComponentA(
                    p_invalid_a,
                    dummy_a.as_ptr(),
                    dummy_a.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideComponentA(
                    p_a,
                    invalid_a.as_ptr(),
                    dummy_a.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideComponentA(
                    p_a,
                    dummy_a.as_ptr(),
                    invalid_a.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideComponentW(
                    p_invalid_w,
                    dummy_w.as_ptr(),
                    dummy_w.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideComponentW(
                    p_w,
                    invalid_w.as_ptr(),
                    dummy_w.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );
            assert_eq!(
                MsiProvideComponentW(
                    p_w,
                    dummy_w.as_ptr(),
                    invalid_w.as_ptr(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut sz
                ),
                87
            );

            let mut buf_w = [0u16; 256];
            let mut buf_size_w = 256;
            assert_eq!(
                MsiLocateComponentW(invalid_w.as_ptr(), buf_w.as_mut_ptr(), &raw mut buf_size_w),
                -2
            );
            let mut buf_a = [0i8; 256];
            let mut buf_size_a = 256;
            assert_eq!(
                MsiLocateComponentA(invalid_a.as_ptr(), buf_a.as_mut_ptr(), &raw mut buf_size_a),
                -2
            );
        }

        assert_locator_live_feature_info(dummy_a.as_ptr(), &dummy_w);
        assert_locator_qualified_and_shortcut_targets(dummy_a.as_ptr(), &dummy_w);
    }
}
