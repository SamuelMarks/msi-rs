//! Shared SQUID/GUID conversion, registry query helpers, and ANSI/Wide buffer thunks.

#![allow(
    unused_imports,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files"
)]
use std::panic;

use crate::handles::RawMsiHandle;
use crate::win32::strings::{
    lpcstr_to_string, lpcwstr_to_string, string_to_lpstr, string_to_lpwstr,
    write_win32_guid_buf39_a, write_win32_guid_buf39_w, write_win32_out_string_a,
    write_win32_out_string_w,
};
use crate::win32::{
    Dword, Lpcstr, Lpcwstr, Lpstr, Lpwstr, Uint, ERROR_INSTALL_FAILURE, ERROR_INVALID_PARAMETER,
    ERROR_SUCCESS,
};
use msi::platform::registry_store::{RegistryRoot, RegistryValue};
use msi::platform::squid::{decode_squid, encode_squid};

// The Windows Installer uses standard return codes for enumeration
/// No more items available.
pub(super) const ERROR_NO_MORE_ITEMS: Uint = 259;

/// INSTALLSTATE enum
pub(super) const INSTALLSTATE_UNKNOWN: i32 = -1;

/// Helper decoding a SQUID subkey name into a formatted GUID string if possible.
pub(super) fn subkey_to_guid(subkey: &str) -> String {
    let dec = decode_squid(subkey).unwrap_or_default();
    if dec.is_empty() { subkey } else { &dec }.to_string()
}

/// Helper encoding a GUID string into a SQUID or returning the input string if not a valid GUID.
pub(super) fn guid_to_squid_or_raw(guid: &str) -> String {
    let enc = encode_squid(guid).unwrap_or_default();
    if enc.is_empty() { guid } else { &enc }.to_string()
}

/// Helper normalizing an optional user SID into a non-empty SID string (`S-1-5-18` default).
pub(super) fn resolve_user_sid(user_sid: Option<&str>) -> &str {
    let sid = user_sid.unwrap_or("S-1-5-18");
    if sid.is_empty() {
        "S-1-5-18"
    } else {
        sid
    }
}

/// Writes `dw_context` (defaulting `0` to `4` / `MSIINSTALLCONTEXT_MACHINE`) to `pdw_out` if non-null.
pub(super) fn write_opt_context(pdw_out: *mut Dword, dw_context: Dword) {
    if pdw_out.is_null() {
        return;
    }
    let val = if dw_context == 0 { 4 } else { dw_context };
    // SAFETY: Pointer checked for null.
    unsafe {
        *pdw_out = val;
    }
}

/// Lists all installed product SQUIDs under `UserData\S-1-5-18\Products` and `HKCR\Installer\Products`.
pub(super) fn list_product_squids() -> Vec<String> {
    crate::win32::registry_backend::with_registry(|reg| {
        let mut items = reg.list_subkeys(
            RegistryRoot::LocalMachine,
            r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products",
        );
        for k in reg.list_subkeys(RegistryRoot::ClassesRoot, r"Installer\Products") {
            if !items.contains(&k) {
                items.push(k);
            }
        }
        items
    })
}

/// Lists all installed component SQUIDs under `UserData\S-1-5-18\Components`.
pub(super) fn list_component_squids() -> Vec<String> {
    crate::win32::registry_backend::with_registry(|reg| {
        reg.list_subkeys(
            RegistryRoot::LocalMachine,
            r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Components",
        )
    })
}

/// Lists `(feature_id, parent_feature_id)` pairs for a product from `HKCR\Installer\Features\<SQUID>` or `UserData\S-1-5-18\Products\<SQUID>\Features`.
pub(super) fn list_product_features(product: &str) -> Vec<(String, String)> {
    let prod_id = guid_to_squid_or_raw(product);
    let hkcr_key = format!(r"Installer\Features\{prod_id}");
    let hklm_key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_id}\Features"
    );
    crate::win32::registry_backend::with_registry(|reg| {
        let mut vals = reg.list_values(RegistryRoot::ClassesRoot, &hkcr_key);
        if vals.is_empty() {
            vals = reg.list_values(RegistryRoot::LocalMachine, &hklm_key);
        }
        let mut out = Vec::new();
        for (name, val) in vals {
            if let (Some(feat), RegistryValue::Sz(parent)) = (name, val) {
                out.push((feat, parent));
            }
        }
        out.sort();
        out
    })
}

/// Shared helper querying product state in the registry (`5` = `INSTALLSTATE_DEFAULT`, `1` = `INSTALLSTATE_ADVERTISED`, `-1` = `INSTALLSTATE_UNKNOWN`).
pub(super) fn query_product_state_in_registry(product: &str) -> i32 {
    let prod_id = encode_squid(product).unwrap_or_else(|_| product.to_string());
    let hklm_key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_id}"
    );
    let hkcr_key = format!(r"Installer\Products\{prod_id}");
    crate::win32::registry_backend::with_registry(|reg| {
        if reg.has_key(RegistryRoot::LocalMachine, &hklm_key) {
            5 // INSTALLSTATE_DEFAULT
        } else if reg.has_key(RegistryRoot::ClassesRoot, &hkcr_key) {
            1 // INSTALLSTATE_ADVERTISED
        } else {
            INSTALLSTATE_UNKNOWN
        }
    })
}

/// Shared helper querying feature state in the registry (`4` = `INSTALLSTATE_SOURCE`, `3` = `INSTALLSTATE_LOCAL`, `2` = `INSTALLSTATE_ABSENT`, `1` = `INSTALLSTATE_ADVERTISED`).
pub(super) fn query_feature_state_in_registry(
    product: &str,
    feature: &str,
    user_sid: Option<&str>,
) -> Option<i32> {
    let sid = resolve_user_sid(user_sid);
    let prod_id = guid_to_squid_or_raw(product);
    let hklm_key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\{sid}\Products\{prod_id}\Features"
    );
    let hkcr_key = format!(r"Installer\Features\{prod_id}");
    crate::win32::registry_backend::with_registry(|reg| {
        reg.get_value(RegistryRoot::LocalMachine, &hklm_key, Some(feature))
            .map_or_else(
                || {
                    reg.get_value(RegistryRoot::ClassesRoot, &hkcr_key, Some(feature))
                        .map(|val| {
                            if matches!(val, RegistryValue::Sz(s) if s == "\x06") {
                                2 // INSTALLSTATE_ABSENT
                            } else {
                                1 // INSTALLSTATE_ADVERTISED
                            }
                        })
                },
                |val| {
                    if matches!(val, RegistryValue::Sz(s) if s == "\x04") {
                        Some(4) // INSTALLSTATE_SOURCE
                    } else {
                        Some(3) // INSTALLSTATE_LOCAL
                    }
                },
            )
    })
}

/// Shared helper querying product info from `InstallProperties` or `HKCR\Installer\Products\<SQUID>`.
pub(super) fn query_product_info_in_registry(product: &str, attribute: &str) -> Option<String> {
    let prod_id = guid_to_squid_or_raw(product);
    let prop_key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_id}\InstallProperties"
    );
    let hkcr_key = format!(r"Installer\Products\{prod_id}");
    crate::win32::registry_backend::with_registry(|reg| {
        if let Some(RegistryValue::Sz(s)) =
            reg.get_value(RegistryRoot::LocalMachine, &prop_key, Some(attribute))
        {
            return Some(s);
        }
        if let Some(RegistryValue::Sz(s)) =
            reg.get_value(RegistryRoot::ClassesRoot, &hkcr_key, Some(attribute))
        {
            return Some(s);
        }
        None
    })
}

/// Lists all client product GUIDs registered for a component.
pub(super) fn list_component_clients(component: &str, user_sid: Option<&str>) -> Vec<String> {
    let sid = resolve_user_sid(user_sid);
    let comp_id = guid_to_squid_or_raw(component);
    let key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\{sid}\Components\{comp_id}"
    );
    crate::win32::registry_backend::with_registry(|reg| {
        let mut clients: Vec<String> = reg
            .list_values(RegistryRoot::LocalMachine, &key)
            .into_iter()
            .filter_map(|(name, _)| {
                let n = name?;
                Some(subkey_to_guid(&n))
            })
            .collect();
        clients.sort();
        clients
    })
}

/// Lists `(qualifier, app_data)` pairs for a qualified component under `HKCR\Installer\Components\<SQUID>`.
pub(super) fn list_component_qualifiers(component: &str) -> Vec<(String, String)> {
    let comp_id = guid_to_squid_or_raw(component);
    let key = format!(r"Installer\Components\{comp_id}");
    crate::win32::registry_backend::with_registry(|reg| {
        let mut out = Vec::new();
        for (name, val) in reg.list_values(RegistryRoot::ClassesRoot, &key) {
            if let (Some(q), RegistryValue::Sz(data)) = (name, val) {
                out.push((q, data));
            }
        }
        out.sort();
        out
    })
}

/// Lists `(patch_guid, transforms)` applied to a product under `UserData\<SID>\Products\<SQUID>\Patches`.
pub(super) fn list_product_patches(product: &str, user_sid: Option<&str>) -> Vec<(String, String)> {
    let sid = resolve_user_sid(user_sid);
    let prod_id = guid_to_squid_or_raw(product);
    let patches_key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\{sid}\Products\{prod_id}\Patches"
    );
    crate::win32::registry_backend::with_registry(|reg| {
        let subkeys = reg.list_subkeys(RegistryRoot::LocalMachine, &patches_key);
        subkeys
            .into_iter()
            .map(|patch_squid| {
                let patch_guid = subkey_to_guid(&patch_squid);
                let sub = format!(r"{patches_key}\{patch_squid}");
                let transforms =
                    match reg.get_value(RegistryRoot::LocalMachine, &sub, Some("Transforms")) {
                        Some(RegistryValue::Sz(s)) => s,
                        _ => String::new(),
                    };
                (patch_guid, transforms)
            })
            .collect()
    })
}

/// Lists all product GUIDs registered under `HKCR\Installer\UpgradeCodes\<SQUID>` or `HKLM\Software\Microsoft\Windows\CurrentVersion\Installer\UpgradeCodes\<SQUID>`.
pub(super) fn list_related_products(upgrade_code: &str) -> Vec<String> {
    let upg_id = guid_to_squid_or_raw(upgrade_code);
    let hkcr_key = format!(r"Installer\UpgradeCodes\{upg_id}");
    let hklm_key =
        format!(r"Software\Microsoft\Windows\CurrentVersion\Installer\UpgradeCodes\{upg_id}");
    crate::win32::registry_backend::with_registry(|reg| {
        let mut vals = reg.list_values(RegistryRoot::ClassesRoot, &hkcr_key);
        if vals.is_empty() {
            vals = reg.list_values(RegistryRoot::LocalMachine, &hklm_key);
        }
        let mut prods: Vec<String> = vals
            .into_iter()
            .filter_map(|(name, _)| {
                let prod_squid = name?;
                Some(subkey_to_guid(&prod_squid))
            })
            .collect();
        prods.sort();
        prods
    })
}

/// Helper to query installed and action states for a feature or component on `h_install`.
pub(super) fn query_session_item_state(
    h_install: RawMsiHandle,
    prefix: &str,
    name: &str,
    pi_installed: *mut i32,
    pi_action: *mut i32,
) -> Uint {
    if h_install == RawMsiHandle::NULL {
        return ERROR_NO_MORE_ITEMS;
    }
    let inst_key = format!("_MSI_{prefix}_INSTALLED_{name}");
    let act_key = format!("_MSI_{prefix}_ACTION_{name}");
    crate::handles::with_handle(h_install, |obj| {
        if let crate::handles::MsiObject::Database(db) = obj {
            let installed = db
                .inner
                .get_property_value(&inst_key)
                .unwrap_or("2")
                .parse::<i32>()
                .unwrap_or(2);
            let action = db
                .inner
                .get_property_value(&act_key)
                .unwrap_or("3")
                .parse::<i32>()
                .unwrap_or(3);
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            if let Some(out) = unsafe { pi_installed.as_mut() } {
                *out = installed;
            }
            // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
            if let Some(out) = unsafe { pi_action.as_mut() } {
                *out = action;
            }
            ERROR_SUCCESS
        } else {
            ERROR_NO_MORE_ITEMS
        }
    })
    .unwrap_or(ERROR_NO_MORE_ITEMS)
}

/// Shared helper resolving component keypath for a product and component in the registry.
pub(super) fn lookup_component_path_in_registry(
    product: &str,
    component: &str,
    user_sid: Option<&str>,
) -> Option<String> {
    let sid = resolve_user_sid(user_sid);
    let prod_id = guid_to_squid_or_raw(product);
    let comp_id = guid_to_squid_or_raw(component);
    let key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\{sid}\Components\{comp_id}"
    );
    crate::win32::registry_backend::with_registry(|reg| {
        if let Some(RegistryValue::Sz(path)) =
            reg.get_value(RegistryRoot::LocalMachine, &key, Some(&prod_id))
        {
            Some(path)
        } else {
            None
        }
    })
}

/// Shared helper retrieving `(RegOwner, RegCompany, ProductID)` from `UserData\S-1-5-18\Products\<SQUID>\InstallProperties`.
pub(super) fn lookup_user_info_in_registry(product: &str) -> Option<(String, String, String)> {
    let prod_id = guid_to_squid_or_raw(product);
    let key = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{prod_id}\InstallProperties"
    );
    crate::win32::registry_backend::with_registry(|reg| {
        if !reg.has_key(RegistryRoot::LocalMachine, &key) {
            return None;
        }
        let get_sz = |name: &str| match reg.get_value(RegistryRoot::LocalMachine, &key, Some(name))
        {
            Some(RegistryValue::Sz(s)) => s,
            _ => String::new(),
        };
        Some((
            get_sz("RegOwner"),
            get_sz("RegCompany"),
            get_sz("ProductID"),
        ))
    })
}
