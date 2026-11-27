//! Hierarchical Configuration & Registry Emulation Store.
//!
//! Grounded directly in Windows Installer registry specifications and POSIX configuration standards:
//! - Root keys: `HKCR` (0), `HKCU` (1), `HKLM` (2), `HKU` (3).
//! - Supported value types: `REG_SZ`, `REG_EXPAND_SZ`, `REG_BINARY`, `REG_DWORD`, `REG_MULTI_SZ`, `REG_QWORD`.
//! - In-memory hierarchical configuration store supporting ACID transaction commit, rollback journals,
//!   and binary persistence.
//! - Native POSIX configuration bridges: drop-in environment scripts (`/etc/profile.d/<product>.sh`, `/etc/paths.d/<product>`).

use crate::error::{MsiError, Result};
pub use crate::platform::registry::types::{
    RegistryRoot, RegistryValue, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    HKEY_USERS,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Unique key tuple representing `(root, subkey_path, value_name)`.
pub type RegistryKeyTuple = (RegistryRoot, String, Option<String>);

/// Transaction journal undo entry mapping key tuple to previous value.
pub type RegistryJournalEntry = (RegistryKeyTuple, Option<RegistryValue>);

/// In-memory hierarchical configuration and registry store with ACID rollback support.
#[derive(Debug, Clone, Default)]
pub struct RegistryStore {
    /// Map of key tuple to [`RegistryValue`].
    values: BTreeMap<RegistryKeyTuple, RegistryValue>,
    /// Journal recording previous values during transaction for rollback.
    journal: Vec<RegistryJournalEntry>,
}

impl RegistryStore {
    /// Retrieves the SQUID-encoded registry path for a machine product.
    ///
    /// # Arguments
    ///
    /// * `product_code` - Canonical braced `ProductCode` GUID string.
    ///
    /// # Returns
    ///
    /// Per-machine `HKLM` `UserData\S-1-5-18\Products\<SQUID>` registry subkey path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `product_code` is not a valid GUID.
    pub fn get_machine_product_path(product_code: &str) -> Result<String> {
        let squid = crate::platform::squid::encode_squid(product_code)?;
        Ok(format!("Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\Installer\\\\UserData\\\\S-1-5-18\\\\Products\\\\{squid}"))
    }

    /// Retrieves the SQUID-encoded registry path for a machine component.
    ///
    /// # Arguments
    ///
    /// * `component_guid` - Canonical braced `ComponentId` GUID string.
    ///
    /// # Returns
    ///
    /// Per-machine `HKLM` `UserData\S-1-5-18\Components\<SQUID>` registry subkey path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `component_guid` is not a valid GUID.
    pub fn get_machine_component_path(component_guid: &str) -> Result<String> {
        let squid = crate::platform::squid::encode_squid(component_guid)?;
        Ok(format!("Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\Installer\\\\UserData\\\\S-1-5-18\\\\Components\\\\{squid}"))
    }

    /// Retrieves the SQUID-encoded registry path for a machine upgrade code.
    ///
    /// # Arguments
    ///
    /// * `upgrade_code` - Canonical braced `UpgradeCode` GUID string.
    ///
    /// # Returns
    ///
    /// Per-machine `HKLM` `Installer\UpgradeCodes\<SQUID>` registry subkey path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `upgrade_code` is not a valid GUID.
    pub fn get_machine_upgrade_path(upgrade_code: &str) -> Result<String> {
        let squid = crate::platform::squid::encode_squid(upgrade_code)?;
        Ok(format!("Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\Installer\\\\UpgradeCodes\\\\{squid}"))
    }

    /// Retrieves the SQUID-encoded registry path for a user product.
    ///
    /// # Arguments
    ///
    /// * `product_code` - Canonical braced `ProductCode` GUID string.
    ///
    /// # Returns
    ///
    /// Per-user `HKCU` `Software\Microsoft\Installer\Products\<SQUID>` registry subkey path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `product_code` is not a valid GUID.
    pub fn get_user_product_path(product_code: &str) -> Result<String> {
        let squid = crate::platform::squid::encode_squid(product_code)?;
        Ok(format!(
            "Software\\\\Microsoft\\\\Installer\\\\Products\\\\{squid}"
        ))
    }

    /// Retrieves the SQUID-encoded registry path for a user feature.
    ///
    /// # Arguments
    ///
    /// * `product_code` - Canonical braced `ProductCode` GUID string.
    ///
    /// # Returns
    ///
    /// Per-user `HKCU` `Software\Microsoft\Installer\Features\<SQUID>` registry subkey path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `product_code` is not a valid GUID.
    pub fn get_user_feature_path(product_code: &str) -> Result<String> {
        let squid = crate::platform::squid::encode_squid(product_code)?;
        Ok(format!(
            "Software\\\\Microsoft\\\\Installer\\\\Features\\\\{squid}"
        ))
    }

    /// Retrieves the SQUID-encoded registry path for a user upgrade code.
    ///
    /// # Arguments
    ///
    /// * `upgrade_code` - Canonical braced `UpgradeCode` GUID string.
    ///
    /// # Returns
    ///
    /// Per-user `HKCU` `Software\Microsoft\Installer\UpgradeCodes\<SQUID>` registry subkey path.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `upgrade_code` is not a valid GUID.
    pub fn get_user_upgrade_path(upgrade_code: &str) -> Result<String> {
        let squid = crate::platform::squid::encode_squid(upgrade_code)?;
        Ok(format!(
            "Software\\\\Microsoft\\\\Installer\\\\UpgradeCodes\\\\{squid}"
        ))
    }

    /// Creates a new empty [`RegistryStore`].
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Normalizes subkey paths (strips leading/trailing slashes, uses consistent backslashes).
    ///
    /// # Arguments
    ///
    /// * `key` - Registry key path or lookup identifier.
    ///
    /// # Returns
    ///
    /// Canonicalized backslash-delimited registry subkey path without leading or trailing slashes.
    #[must_use]
    pub fn normalize_key(key: &str) -> String {
        key.trim_matches('\\').trim_matches('/').replace('/', "\\")
    }

    /// Applies Windows Registry Reflection (`WOW6432Node` redirection).
    ///
    /// On a 64-bit OS, 32-bit components writing to `Software\...` are redirected to
    /// `Software\WOW6432Node\...`, with exceptions for shared keys.
    ///
    /// # Arguments
    ///
    /// * `key` - The subkey path.
    /// * `is_64bit_os` - True if the host OS is 64-bit.
    /// * `is_64bit_component` - True if the component being installed is 64-bit.
    ///
    /// # Returns
    ///
    /// The reflected key path.
    #[must_use]
    pub fn apply_wow6432node_reflection(
        key: &str,
        is_64bit_os: bool,
        is_64bit_component: bool,
    ) -> String {
        let norm_key = Self::normalize_key(key);

        // Redirection only happens on 64-bit OS for 32-bit components
        if !is_64bit_os || is_64bit_component {
            return norm_key;
        }

        let upper_key = norm_key.to_uppercase();

        // Shared keys that bypass reflection
        if upper_key.starts_with("SOFTWARE\\CLASSES")
            || upper_key.starts_with("SOFTWARE\\CLIENTS")
            || upper_key.starts_with("SOFTWARE\\MICROSOFT\\WINDOWS NT\\CURRENTVERSION")
        {
            return norm_key;
        }

        if upper_key.starts_with("SOFTWARE\\") && !upper_key.starts_with("SOFTWARE\\WOW6432NODE\\")
        {
            let remainder = &norm_key[9..];
            return format!("SOFTWARE\\WOW6432Node\\{remainder}");
        }

        if upper_key == "SOFTWARE" {
            return "SOFTWARE\\WOW6432Node".to_string();
        }

        norm_key
    }

    /// Sets a registry value, recording the previous value in the transaction rollback journal.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key enum.
    /// * `key` - Subkey path.
    /// * `name` - Value name (`None` for default value).
    /// * `val` - [`RegistryValue`].
    pub fn set_value(
        &mut self,
        root: RegistryRoot,
        key: &str,
        name: Option<&str>,
        val: RegistryValue,
    ) {
        let norm_key = Self::normalize_key(key);
        let name_owned = name.map(ToString::to_string);
        let full_key = (root, norm_key, name_owned);

        let previous = self.values.insert(full_key.clone(), val);
        self.journal.push((full_key, previous));
    }

    /// Retrieves a reference to a registry value if present.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key enum.
    /// * `key` - Subkey path.
    /// * `name` - Value name.
    ///
    /// # Returns
    ///
    /// Optional reference to [`RegistryValue`].
    /// Checks if a key exists in the registry.
    #[must_use]
    pub fn has_key(&self, root: RegistryRoot, key: &str) -> bool {
        let normalized = Self::normalize_key(key);
        self.values
            .keys()
            .any(|(r, k, _)| *r == root && Self::normalize_key(k) == normalized)
    }

    /// Gets a value from the registry.
    ///
    /// # Arguments
    ///
    /// * `root` - Registry root hive or XML root node.
    /// * `key` - Registry key path or lookup identifier.
    /// * `name` - Identifier or name of the target entity.
    ///
    /// # Returns
    ///
    /// `Some(&RegistryValue)` if found, or `None` if absent.
    pub fn get_value(
        &self,
        root: RegistryRoot,
        key: &str,
        name: Option<&str>,
    ) -> Option<&RegistryValue> {
        let norm_key = Self::normalize_key(key);
        let name_owned = name.map(ToString::to_string);
        self.values.get(&(root, norm_key, name_owned))
    }

    /// Returns the first value stored under the specified root and subkey regardless of value name.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key enum.
    /// * `key` - Subkey path.
    ///
    /// # Returns
    ///
    /// Optional reference to the first [`RegistryValue`] under `key`.
    #[must_use]
    pub fn get_first_value_for_key(&self, root: RegistryRoot, key: &str) -> Option<&RegistryValue> {
        let norm_key = Self::normalize_key(key);
        self.values
            .iter()
            .find(|((r, k, _), _)| *r == root && k == &norm_key)
            .map(|(_, v)| v)
    }

    /// Deletes a registry value, recording the previous value in the rollback journal.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key enum.
    /// * `key` - Subkey path.
    /// * `name` - Value name.
    ///
    /// # Returns
    ///
    /// `true` if value was present and deleted, `false` otherwise.
    pub fn delete_value(&mut self, root: RegistryRoot, key: &str, name: Option<&str>) -> bool {
        let norm_key = Self::normalize_key(key);
        let name_owned = name.map(ToString::to_string);
        let full_key = (root, norm_key, name_owned);

        if let Some(prev) = self.values.remove(&full_key) {
            self.journal.push((full_key, Some(prev)));
            true
        } else {
            false
        }
    }

    /// Deletes an entire hierarchical subtree under `key_prefix` in `root`, recording undo entries.
    ///
    /// # Arguments
    ///
    /// * `root` - Target [`RegistryRoot`].
    /// * `key_prefix` - Subkey prefix to remove.
    ///
    /// # Returns
    ///
    /// Number of removed `(key, value_name)` entries.
    pub fn delete_subtree(&mut self, root: RegistryRoot, key_prefix: &str) -> usize {
        let norm = Self::normalize_key(key_prefix);
        let sub_prefix = format!("{norm}\\");
        let matching: Vec<(RegistryRoot, String, Option<String>)> = self
            .values
            .keys()
            .filter(|(r, p, _)| *r == root && (p == &norm || p.starts_with(&sub_prefix)))
            .cloned()
            .collect();
        let count = matching.len();
        for fk in matching {
            let prev = self.values.remove(&fk);
            self.journal.push((fk, prev));
        }
        count
    }

    /// Rolls back all modifications recorded in the transaction journal in reverse order.
    pub fn rollback(&mut self) {
        while let Some((full_key, prev_val)) = self.journal.pop() {
            if let Some(val) = prev_val {
                self.values.insert(full_key, val);
            } else {
                self.values.remove(&full_key);
            }
        }
    }

    /// Commits the transaction, clearing the rollback journal.
    pub fn commit(&mut self) {
        self.journal.clear();
    }

    /// Subkey path for Windows Installer component reference counting (`SharedDLLs`).
    pub const SHARED_DLLS_SUBKEY: &'static str =
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";

    /// Retrieves the current reference count for a shared component or file in `SharedDLLs`.
    ///
    /// # Arguments
    ///
    /// * `path` - Target file or component key path.
    ///
    /// # Returns
    ///
    /// The current reference count, or `0` if not registered.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `path` is empty.
    pub fn get_shared_dll_ref(&self, path: &str) -> Result<u32> {
        let norm_path = Self::normalize_key(path);
        if norm_path.is_empty() {
            return Err(MsiError::Validation {
                element: "SharedDLLs.path".to_string(),
                reason: "path cannot be empty".to_string(),
            });
        }

        match self.get_value(
            RegistryRoot::LocalMachine,
            Self::SHARED_DLLS_SUBKEY,
            Some(&norm_path),
        ) {
            Some(RegistryValue::Dword(val)) => Ok(*val),
            _ => Ok(0),
        }
    }

    /// Increments the reference count for a shared component or file in `SharedDLLs`.
    ///
    /// If the path is not yet present, it is registered with count `1`.
    ///
    /// # Arguments
    ///
    /// * `path` - Target file or component key path.
    ///
    /// # Returns
    ///
    /// The updated reference count.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `path` is empty.
    pub fn increment_shared_dll_ref(&mut self, path: &str) -> Result<u32> {
        let current = self.get_shared_dll_ref(path)?;
        let new_count = current.saturating_add(1);
        let norm_path = Self::normalize_key(path);

        self.set_value(
            RegistryRoot::LocalMachine,
            Self::SHARED_DLLS_SUBKEY,
            Some(&norm_path),
            RegistryValue::Dword(new_count),
        );

        Ok(new_count)
    }

    /// Decrements the reference count for a shared component or file in `SharedDLLs`.
    ///
    /// If the reference count drops to `0`, the entry is deleted from the store.
    ///
    /// # Arguments
    ///
    /// * `path` - Target file or component key path.
    ///
    /// # Returns
    ///
    /// The updated reference count.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `path` is empty.
    pub fn decrement_shared_dll_ref(&mut self, path: &str) -> Result<u32> {
        let current = self.get_shared_dll_ref(path)?;
        let new_count = current.saturating_sub(1);
        let norm_path = Self::normalize_key(path);

        if new_count == 0 {
            self.delete_value(
                RegistryRoot::LocalMachine,
                Self::SHARED_DLLS_SUBKEY,
                Some(&norm_path),
            );
        } else {
            self.set_value(
                RegistryRoot::LocalMachine,
                Self::SHARED_DLLS_SUBKEY,
                Some(&norm_path),
                RegistryValue::Dword(new_count),
            );
        }

        Ok(new_count)
    }

    /// Subkey path for Windows Installer component client tracking (`Installer\Components`).
    pub const COMPONENTS_SUBKEY: &'static str =
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Components";

    /// Returns all client `ProductCode` identifiers registered for a `ComponentId`.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    ///
    /// # Returns
    ///
    /// Sorted list of client `ProductCode` strings.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `component_id` is empty.
    pub fn get_component_clients(&self, component_id: &str) -> Result<Vec<String>> {
        let norm_comp = Self::normalize_key(component_id);
        if norm_comp.is_empty() {
            return Err(MsiError::Validation {
                element: "Components.component_id".to_string(),
                reason: "component_id cannot be empty".to_string(),
            });
        }
        let comp_key = format!(r"{}\{norm_comp}", Self::COMPONENTS_SUBKEY);
        let mut clients = Vec::new();
        for (root, key, name) in self.values.keys() {
            if *root == RegistryRoot::LocalMachine && key == &comp_key {
                if let Some(client_code) = name {
                    clients.push(client_code.clone());
                }
            }
        }
        clients.sort();
        Ok(clients)
    }

    /// Returns the number of client `ProductCode` registrations for a `ComponentId`.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    ///
    /// # Returns
    ///
    /// Total count of active client associations.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `component_id` is empty.
    pub fn get_component_client_count(&self, component_id: &str) -> Result<u32> {
        let clients = self.get_component_clients(component_id)?;
        Ok(u32::try_from(clients.len()).unwrap_or(u32::MAX))
    }

    /// Checks if a component has multiple registered clients (shared component).
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    ///
    /// # Returns
    ///
    /// `true` if the component is referenced by more than one client product, `false` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `component_id` is empty.
    pub fn is_component_shared(&self, component_id: &str) -> Result<bool> {
        let count = self.get_component_client_count(component_id)?;
        Ok(count > 1)
    }

    /// Registers a client `ProductCode` association for a `ComponentId` GUID in the component store.
    ///
    /// Also increments the `SharedDLLs` ref count for `key_path` if provided.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    /// * `product_code` - Client `ProductCode` installing this component.
    /// * `key_path` - Optional target file path (key path of the component).
    ///
    /// # Returns
    ///
    /// The updated client reference count for this component.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `component_id` or `product_code` is empty.
    pub fn register_component_client(
        &mut self,
        component_id: &str,
        product_code: &str,
        key_path: Option<&str>,
    ) -> Result<u32> {
        let norm_comp = Self::normalize_key(component_id);
        if norm_comp.is_empty() {
            return Err(MsiError::Validation {
                element: "Components.component_id".to_string(),
                reason: "component_id cannot be empty".to_string(),
            });
        }
        let norm_prod = Self::normalize_key(product_code);
        if norm_prod.is_empty() {
            return Err(MsiError::Validation {
                element: "Components.product_code".to_string(),
                reason: "product_code cannot be empty".to_string(),
            });
        }

        let comp_key = format!(r"{}\{norm_comp}", Self::COMPONENTS_SUBKEY);
        let path_val = key_path.unwrap_or("").to_string();
        self.set_value(
            RegistryRoot::LocalMachine,
            &comp_key,
            Some(&norm_prod),
            RegistryValue::Sz(path_val),
        );

        if let Some(kp) = key_path {
            if !kp.trim().is_empty() {
                self.increment_shared_dll_ref(kp)?;
            }
        }

        self.get_component_client_count(component_id)
    }

    /// Unregisters a client `ProductCode` association for a `ComponentId` GUID.
    ///
    /// Also decrements the `SharedDLLs` ref count for `key_path` if provided.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    /// * `product_code` - Client `ProductCode` to unregister.
    /// * `key_path` - Optional target file path (key path of the component).
    ///
    /// # Returns
    ///
    /// The remaining client reference count for this component.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `component_id` or `product_code` is empty.
    pub fn unregister_component_client(
        &mut self,
        component_id: &str,
        product_code: &str,
        key_path: Option<&str>,
    ) -> Result<u32> {
        let norm_comp = Self::normalize_key(component_id);
        if norm_comp.is_empty() {
            return Err(MsiError::Validation {
                element: "Components.component_id".to_string(),
                reason: "component_id cannot be empty".to_string(),
            });
        }
        let norm_prod = Self::normalize_key(product_code);
        if norm_prod.is_empty() {
            return Err(MsiError::Validation {
                element: "Components.product_code".to_string(),
                reason: "product_code cannot be empty".to_string(),
            });
        }

        let comp_key = format!(r"{}\{norm_comp}", Self::COMPONENTS_SUBKEY);
        self.delete_value(RegistryRoot::LocalMachine, &comp_key, Some(&norm_prod));

        if let Some(kp) = key_path {
            if !kp.trim().is_empty() {
                self.decrement_shared_dll_ref(kp)?;
            }
        }

        self.get_component_client_count(component_id)
    }

    /// Generates a drop-in shell profile environment script for Linux (`/etc/profile.d/<product>.sh`).
    ///
    /// # Arguments
    ///
    /// * `product` - Product name.
    /// * `env_vars` - Map of environment variable name to string value.
    ///
    /// # Returns
    ///
    /// Shell script content string.
    #[must_use]
    #[allow(
        clippy::format_push_string,
        reason = "Incremental formatted string construction prioritizes readability over Write::write_fmt"
    )]
    pub fn generate_profile_script(product: &str, env_vars: &BTreeMap<String, String>) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "#!/bin/sh\n# Drop-in environment configuration for {product}\n\n"
        ));
        for (k, v) in env_vars {
            out.push_str(&format!("export {k}=\"{v}\"\n"));
        }
        out
    }

    /// Returns the standard system and user binary registry store file paths.
    ///
    /// # Returns
    ///
    /// Tuple of `(system_store_path, user_store_path)`.
    #[must_use]
    pub fn standard_database_paths() -> (PathBuf, PathBuf) {
        (
            PathBuf::from("/var/lib/msi/registry.bin"),
            PathBuf::from("~/.config/msi/registry.bin"),
        )
    }
}

/// 4-byte magic header (`"MSIR"`) identifying a [`TransactionalPosixStore`] binary snapshot.
pub const POSIX_REGISTRY_MAGIC: [u8; 4] = *b"MSIR";

/// Binary format version for [`TransactionalPosixStore`] snapshots (`1`).
const POSIX_REGISTRY_VERSION: u32 = 1;

/// Builds a structured [`MsiError::Validation`] for corrupt `MSIR` binary snapshots.
fn msir_corrupt(reason: impl Into<String>) -> MsiError {
    MsiError::Validation {
        element: "TransactionalPosixStore".to_string(),
        reason: reason.into(),
    }
}

/// Reads `len` contiguous bytes from `data` starting at `*cursor` with checked arithmetic.
fn read_msir_bytes<'a>(data: &'a [u8], cursor: &mut usize, len: usize) -> Result<&'a [u8]> {
    let end = cursor
        .checked_add(len)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| msir_corrupt("truncated or overflowing MSIR binary registry record"))?;
    let slice = data.get(*cursor..end).unwrap_or_default();
    *cursor = end;
    Ok(slice)
}

/// Appends a length-prefixed UTF-8 string (`[len: u32 LE][bytes...]`) into `buf`.
fn write_lp_str(buf: &mut Vec<u8>, s: &str) {
    let len = u32::try_from(s.len()).unwrap_or(u32::MAX);
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(s.as_bytes());
}

/// Reads a length-prefixed UTF-8 string (`[len: u32 LE][bytes...]`) from `data` at `*cursor`.
fn read_lp_str(data: &[u8], cursor: &mut usize) -> Result<String> {
    let len = read_u32_le(data, cursor)? as usize;
    let raw = read_msir_bytes(data, cursor, len)?;
    std::str::from_utf8(raw)
        .map(ToString::to_string)
        .map_err(|e| msir_corrupt(format!("invalid UTF-8 in binary registry store: {e}")))
}

/// Reads a little-endian `u32` from `data` at `*cursor`.
fn read_u32_le(data: &[u8], cursor: &mut usize) -> Result<u32> {
    let s = read_msir_bytes(data, cursor, 4)?;
    Ok(crate::error::read_u32_le(s, 0))
}

/// Reads a little-endian `u64` from `data` at `*cursor`.
fn read_u64_le(data: &[u8], cursor: &mut usize) -> Result<u64> {
    let s = read_msir_bytes(data, cursor, 8)?;
    Ok(crate::error::read_u64_le(s, 0))
}

/// Undo-log entry recorded by [`TransactionalPosixStore`] for ACID transaction rollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PosixRegistryJournalEntry {
    /// Active transaction identifier.
    pub tx_id: u64,
    /// Operation tag (`INSERT`, `UPDATE`, `DELETE`, `DELETE_SUBTREE`).
    pub action: String,
    /// Registry root name (`"HKCR"`, `"HKCU"`, `"HKLM"`, `"HKU"`).
    pub root_name: String,
    /// Normalized registry subkey path.
    pub key_path: String,
    /// Optional value name (`None` denotes the unnamed default value).
    pub value_name: Option<String>,
    /// Previous value prior to mutation, if any.
    pub old_value: Option<RegistryValue>,
}

/// Crash-safe transactional POSIX binary registry store (`MSIR` v1 format with CRC32 integrity
/// verification and atomic temp-file rename commits).
#[derive(Debug, Clone)]
pub struct TransactionalPosixStore {
    /// Target binary store path on disk (`:memory:` for ephemeral in-memory stores).
    db_path: PathBuf,
    /// Map of root index to canonical root name.
    roots: BTreeMap<u32, String>,
    /// Map of `(root_id, normalized_path)` to `key_id`.
    keys: BTreeMap<(u32, String), u64>,
    /// Map of `(key_id, value_name)` to [`RegistryValue`].
    values: BTreeMap<(u64, Option<String>), RegistryValue>,
    /// Undo journal recording mutations for rollback during an active transaction.
    transaction_log: Vec<PosixRegistryJournalEntry>,
    /// Next key ID sequence counter.
    next_key_id: u64,
    /// Active transaction sequence counter.
    current_tx_id: u64,
    /// Whether an ACID transaction is currently active.
    is_in_transaction: bool,
}

impl Default for TransactionalPosixStore {
    fn default() -> Self {
        Self::open_in_memory()
    }
}

impl TransactionalPosixStore {
    /// Creates a new [`TransactionalPosixStore`] bound to `db_path`.
    ///
    /// # Arguments
    ///
    /// * `db_path` - Path to `.bin` store file (or `":memory:"`).
    ///
    /// # Returns
    ///
    /// Newly initialized [`TransactionalPosixStore`].
    #[must_use]
    pub fn new(db_path: impl Into<PathBuf>) -> Self {
        let mut store = Self {
            db_path: db_path.into(),
            roots: BTreeMap::new(),
            keys: BTreeMap::new(),
            values: BTreeMap::new(),
            transaction_log: Vec::new(),
            next_key_id: 1,
            current_tx_id: 0,
            is_in_transaction: false,
        };
        store.initialize_roots();
        store
    }

    /// Creates a [`TransactionalPosixStore`] configured for crash-safe atomic journal commits.
    ///
    /// # Arguments
    ///
    /// * `db_path` - Path to the binary registry store file.
    ///
    /// # Returns
    ///
    /// Newly initialized [`TransactionalPosixStore`].
    #[must_use]
    pub fn new_journaled(db_path: impl Into<PathBuf>) -> Self {
        Self::new(db_path)
    }

    /// Returns the configured binary store path on disk.
    ///
    /// # Returns
    ///
    /// Backing `&Path` (or `":memory:"`).
    #[must_use]
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Creates an ephemeral in-memory [`TransactionalPosixStore`].
    ///
    /// # Returns
    ///
    /// Newly constructed in-memory [`TransactionalPosixStore`].
    #[must_use]
    pub fn open_in_memory() -> Self {
        Self::new(PathBuf::from(":memory:"))
    }

    /// Returns the standard system POSIX binary registry store path (`/var/lib/msi/registry.bin`).
    ///
    /// # Returns
    ///
    /// Static system store path string.
    #[must_use]
    pub const fn system_db_path() -> &'static str {
        "/var/lib/msi/registry.bin"
    }

    /// Returns the standard user POSIX binary registry store path (`~/.config/msi/registry.bin`).
    ///
    /// # Returns
    ///
    /// Static user store path string.
    #[must_use]
    pub const fn user_db_path() -> &'static str {
        "~/.config/msi/registry.bin"
    }

    /// Populates the four canonical Windows Registry root identifiers (`HKCR`, `HKCU`, `HKLM`, `HKU`).
    pub fn initialize_roots(&mut self) {
        self.roots.insert(0, "HKCR".to_string());
        self.roots.insert(1, "HKCU".to_string());
        self.roots.insert(2, "HKLM".to_string());
        self.roots.insert(3, "HKU".to_string());
    }

    /// Serializes all keys and typed values into a `MSIR` v1 binary buffer with a trailing CRC32 checksum.
    ///
    /// # Returns
    ///
    /// Complete CRC32-authenticated `MSIR` binary snapshot.
    #[must_use]
    pub fn to_binary_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&POSIX_REGISTRY_MAGIC);
        buf.extend_from_slice(&POSIX_REGISTRY_VERSION.to_le_bytes());

        let key_count = u32::try_from(self.keys.len()).unwrap_or(u32::MAX);
        buf.extend_from_slice(&key_count.to_le_bytes());
        for ((root_id, path), &key_id) in &self.keys {
            buf.extend_from_slice(&key_id.to_le_bytes());
            buf.extend_from_slice(&root_id.to_le_bytes());
            write_lp_str(&mut buf, path);
        }

        let val_count = u32::try_from(self.values.len()).unwrap_or(u32::MAX);
        buf.extend_from_slice(&val_count.to_le_bytes());
        for ((key_id, name_opt), val) in &self.values {
            buf.extend_from_slice(&key_id.to_le_bytes());
            match name_opt {
                None => buf.push(0),
                Some(name) => {
                    buf.push(1);
                    write_lp_str(&mut buf, name);
                }
            }
            match val {
                RegistryValue::Sz(s) => {
                    buf.push(1);
                    write_lp_str(&mut buf, s);
                }
                RegistryValue::ExpandSz(s) => {
                    buf.push(2);
                    write_lp_str(&mut buf, s);
                }
                RegistryValue::Binary(b) => {
                    buf.push(3);
                    let blen = u32::try_from(b.len()).unwrap_or(u32::MAX);
                    buf.extend_from_slice(&blen.to_le_bytes());
                    buf.extend_from_slice(b);
                }
                RegistryValue::Dword(dw) => {
                    buf.push(4);
                    buf.extend_from_slice(&dw.to_le_bytes());
                }
                RegistryValue::MultiSz(items) => {
                    buf.push(7);
                    let count = u32::try_from(items.len()).unwrap_or(u32::MAX);
                    buf.extend_from_slice(&count.to_le_bytes());
                    for item in items {
                        write_lp_str(&mut buf, item);
                    }
                }
                RegistryValue::Qword(qw) => {
                    buf.push(11);
                    buf.extend_from_slice(&qw.to_le_bytes());
                }
            }
        }

        let crc = crate::platform::partition::compute_crc32(&buf);
        buf.extend_from_slice(&crc.to_le_bytes());
        buf
    }

    /// Deserializes a `MSIR` v1 binary snapshot and verifies its trailing CRC32 checksum.
    ///
    /// # Arguments
    ///
    /// * `data` - Raw bytes of the `MSIR` binary snapshot.
    /// * `backing_path` - Path associated with the restored [`TransactionalPosixStore`].
    ///
    /// # Returns
    ///
    /// Restored [`TransactionalPosixStore`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if the magic header, version, CRC32 checksum, or cell records are invalid.
    pub fn from_binary_bytes(data: &[u8], backing_path: impl Into<PathBuf>) -> Result<Self> {
        Self::from_binary_bytes_impl(data, backing_path.into())
    }

    /// Concrete implementation of [`Self::from_binary_bytes`] taking an owned [`PathBuf`].
    ///
    /// # Arguments
    ///
    /// * `data` - Serialized `MSIR` binary store bytes.
    /// * `backing_path` - Backing store path for subsequent commits.
    ///
    /// # Returns
    ///
    /// Restored [`TransactionalPosixStore`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if the magic header, version, CRC32 checksum, or cell records are invalid.
    fn from_binary_bytes_impl(data: &[u8], backing_path: PathBuf) -> Result<Self> {
        if data.len() < 20 || data.get(..4) != Some(POSIX_REGISTRY_MAGIC.as_slice()) {
            return Err(MsiError::Validation {
                element: "TransactionalPosixStore".to_string(),
                reason: "invalid or truncated MSIR binary registry header".to_string(),
            });
        }
        let payload_end = data.len().saturating_sub(4);
        let expected_crc = u32::from_le_bytes([
            data.get(payload_end).copied().unwrap_or_default(),
            data.get(payload_end.saturating_add(1))
                .copied()
                .unwrap_or_default(),
            data.get(payload_end.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            data.get(payload_end.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);
        let actual_crc =
            crate::platform::partition::compute_crc32(data.get(..payload_end).unwrap_or_default());
        if actual_crc != expected_crc {
            return Err(MsiError::Validation {
                element: "TransactionalPosixStore".to_string(),
                reason: format!(
                    "MSIR binary registry CRC32 mismatch (expected 0x{expected_crc:08X}, got 0x{actual_crc:08X})"
                ),
            });
        }

        let body = data.get(..payload_end).unwrap_or_default();
        let mut cursor = 4usize;
        let version = read_u32_le(body, &mut cursor)?;
        if version != POSIX_REGISTRY_VERSION {
            return Err(MsiError::Validation {
                element: "TransactionalPosixStore".to_string(),
                reason: format!("unsupported MSIR binary registry version {version}"),
            });
        }

        let mut store = Self::new(backing_path);
        let key_count = read_u32_le(body, &mut cursor)?;
        for _ in 0..key_count {
            let key_id = read_u64_le(body, &mut cursor)?;
            let root_id = read_u32_le(body, &mut cursor)?;
            let path = read_lp_str(body, &mut cursor)?;
            store.keys.insert((root_id, path), key_id);
            if key_id >= store.next_key_id {
                store.next_key_id = key_id.saturating_add(1);
            }
        }

        let val_count = read_u32_le(body, &mut cursor)?;
        for _ in 0..val_count {
            let key_id = read_u64_le(body, &mut cursor)?;
            let has_name = read_msir_bytes(body, &mut cursor, 1)?
                .first()
                .copied()
                .unwrap_or_default();
            let name_opt = if has_name == 0 {
                None
            } else {
                Some(read_lp_str(body, &mut cursor)?)
            };

            let val_tag = read_msir_bytes(body, &mut cursor, 1)?
                .first()
                .copied()
                .unwrap_or_default();
            let reg_val = match val_tag {
                1 => RegistryValue::Sz(read_lp_str(body, &mut cursor)?),
                2 => RegistryValue::ExpandSz(read_lp_str(body, &mut cursor)?),
                3 => {
                    let blen = read_u32_le(body, &mut cursor)? as usize;
                    let slice = read_msir_bytes(body, &mut cursor, blen)?;
                    RegistryValue::Binary(slice.to_vec())
                }
                4 => RegistryValue::Dword(read_u32_le(body, &mut cursor)?),
                7 => {
                    let icount = read_u32_le(body, &mut cursor)?;
                    let mut items = Vec::new();
                    for _ in 0..icount {
                        items.push(read_lp_str(body, &mut cursor)?);
                    }
                    RegistryValue::MultiSz(items)
                }
                11 => RegistryValue::Qword(read_u64_le(body, &mut cursor)?),
                other => {
                    return Err(msir_corrupt(format!(
                        "unknown MSIR registry value tag {other}"
                    )))
                }
            };
            store.values.insert((key_id, name_opt), reg_val);
        }

        Ok(store)
    }

    /// Atomically persists the binary snapshot to `self.db_path` via a sibling `.tmp` write and `rename`.
    ///
    /// # Returns
    ///
    /// `Ok(())` when persisted (or no-op for `":memory:"`).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if directory creation, temporary write, or atomic rename fails.
    pub fn save_to_disk(&self) -> Result<()> {
        if self.db_path == Path::new(":memory:") {
            return Ok(());
        }
        let mut dir = self.db_path.clone();
        dir.pop();
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(&dir)?;
        }
        let tmp_path = self.db_path.with_extension("bin.tmp");
        let bytes = self.to_binary_bytes();
        std::fs::write(&tmp_path, bytes)?;
        if let Err(err) = std::fs::rename(&tmp_path, &self.db_path) {
            drop(std::fs::remove_file(&tmp_path));
            return Err(err.into());
        }
        Ok(())
    }

    /// Loads and verifies a `MSIR` v1 binary registry store from `path`.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the binary registry store file.
    ///
    /// # Returns
    ///
    /// Restored [`TransactionalPosixStore`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] on read failure or [`MsiError::Validation`] on corrupt header/CRC32.
    pub fn load_from_disk(path: impl AsRef<Path>) -> Result<Self> {
        let bytes = std::fs::read(path.as_ref())?;
        Self::from_binary_bytes(&bytes, path.as_ref())
    }

    /// Begins an ACID transaction, allocating a new transaction ID.
    ///
    /// # Returns
    ///
    /// Transaction ID.
    pub const fn begin_transaction(&mut self) -> u64 {
        self.current_tx_id = self.current_tx_id.saturating_add(1);
        self.is_in_transaction = true;
        self.current_tx_id
    }

    /// Sets a registry value, persisting to relational tables and auditing in transaction log.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key enum.
    /// * `key` - Subkey path.
    /// * `name` - Value name (`None` for default value).
    /// * `val` - [`RegistryValue`].
    pub fn set_value(
        &mut self,
        root: RegistryRoot,
        key: &str,
        name: Option<&str>,
        val: RegistryValue,
    ) {
        let norm_key = RegistryStore::normalize_key(key);
        let root_id = root.as_u32();

        let key_id = *self
            .keys
            .entry((root_id, norm_key.clone()))
            .or_insert_with(|| {
                let id = self.next_key_id;
                self.next_key_id = self.next_key_id.saturating_add(1);
                id
            });

        let name_owned = name.map(ToString::to_string);
        let val_key = (key_id, name_owned.clone());
        let previous = self.values.insert(val_key, val);

        if self.is_in_transaction {
            self.transaction_log.push(PosixRegistryJournalEntry {
                tx_id: self.current_tx_id,
                action: if previous.is_some() {
                    "UPDATE".to_string()
                } else {
                    "INSERT".to_string()
                },
                root_name: root.as_str().to_string(),
                key_path: norm_key,
                value_name: name_owned,
                old_value: previous,
            });
        }
    }

    /// Queries a registry value from the relational store.
    ///
    /// # Arguments
    ///
    /// Checks if a key exists in the registry (either directly or via a child subkey), case-insensitively.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key enum.
    /// * `key` - Subkey path.
    ///
    /// # Returns
    ///
    /// `true` if the key exists.
    #[must_use]
    pub fn has_key(&self, root: RegistryRoot, key: &str) -> bool {
        let root_id = root.as_u32();
        let norm = RegistryStore::normalize_key(key);
        let prefix = format!("{norm}\\");
        self.keys.keys().any(|(r, p)| {
            *r == root_id
                && (p.eq_ignore_ascii_case(&norm)
                    || (p.len() > prefix.len() && p[..prefix.len()].eq_ignore_ascii_case(&prefix)))
        })
    }

    #[must_use]
    /// Gets a value from the registry.
    ///
    /// # Arguments
    ///
    /// * `root` - Registry root hive or XML root node.
    /// * `key` - Registry key path or lookup identifier.
    /// * `name` - Identifier or name of the target entity.
    ///
    /// # Returns
    ///
    /// `Some(RegistryValue)` if found, or `None` if absent.
    pub fn get_value(
        &self,
        root: RegistryRoot,
        key: &str,
        name: Option<&str>,
    ) -> Option<RegistryValue> {
        let norm_key = RegistryStore::normalize_key(key);
        let root_id = root.as_u32();

        let key_id = self
            .keys
            .iter()
            .find(|((r, p), _)| *r == root_id && p.eq_ignore_ascii_case(&norm_key))
            .map(|(_, &id)| id)?;
        let name_owned = name.map(ToString::to_string);
        self.values.get(&(key_id, name_owned)).cloned()
    }

    /// Deletes a value, recording the deletion in the transaction log.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key.
    /// * `key` - Subkey path.
    /// * `name` - Value name.
    ///
    /// # Returns
    ///
    /// `true` if deleted, `false` if not found.
    pub fn delete_value(&mut self, root: RegistryRoot, key: &str, name: Option<&str>) -> bool {
        let norm_key = RegistryStore::normalize_key(key);
        let root_id = root.as_u32();

        let Some(&key_id) = self.keys.get(&(root_id, norm_key.clone())) else {
            return false;
        };

        let name_owned = name.map(ToString::to_string);
        let val_key = (key_id, name_owned.clone());

        if let Some(prev) = self.values.remove(&val_key) {
            if self.is_in_transaction {
                self.transaction_log.push(PosixRegistryJournalEntry {
                    tx_id: self.current_tx_id,
                    action: "DELETE".to_string(),
                    root_name: root.as_str().to_string(),
                    key_path: norm_key,
                    value_name: name_owned,
                    old_value: Some(prev),
                });
            }
            true
        } else {
            false
        }
    }

    /// Deletes an entire hierarchical subtree under a given key prefix.
    ///
    /// Matches all subkeys starting with `prefix` and deletes their associated values.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key.
    /// * `key_prefix` - Subtree root key path.
    ///
    /// # Returns
    ///
    /// Count of deleted subkeys.
    pub fn delete_subtree(&mut self, root: RegistryRoot, key_prefix: &str) -> usize {
        let norm_prefix = RegistryStore::normalize_key(key_prefix);
        let root_id = root.as_u32();

        let matching_keys: Vec<((u32, String), u64)> = self
            .keys
            .iter()
            .filter(|((r, p), _)| {
                *r == root_id && (p == &norm_prefix || p.starts_with(&format!("{norm_prefix}\\")))
            })
            .map(|(k, &id)| (k.clone(), id))
            .collect();

        let count = matching_keys.len();
        for ((_, p), key_id) in matching_keys {
            let val_keys: Vec<(u64, Option<String>)> = self
                .values
                .keys()
                .filter(|(kid, _)| *kid == key_id)
                .cloned()
                .collect();

            for vk in val_keys {
                let prev = self.values.remove(&vk);
                if self.is_in_transaction {
                    self.transaction_log.push(PosixRegistryJournalEntry {
                        tx_id: self.current_tx_id,
                        action: "DELETE_SUBTREE".to_string(),
                        root_name: root.as_str().to_string(),
                        key_path: p.clone(),
                        value_name: vk.1,
                        old_value: prev,
                    });
                }
            }
            self.keys.remove(&(root_id, p));
        }

        count
    }

    /// Lists direct subkeys under a parent key path (case-insensitively).
    ///
    /// # Arguments
    ///
    /// * `root` - Root key.
    /// * `parent_key` - Parent path.
    ///
    /// # Returns
    ///
    /// Vector of subkey name strings.
    #[must_use]
    pub fn list_subkeys(&self, root: RegistryRoot, parent_key: &str) -> Vec<String> {
        let norm_parent = RegistryStore::normalize_key(parent_key);
        let root_id = root.as_u32();
        let prefix = if norm_parent.is_empty() {
            String::new()
        } else {
            format!("{norm_parent}\\")
        };

        let mut subkeys = Vec::new();
        for (r, p) in self.keys.keys() {
            if *r == root_id
                && p.len() > prefix.len()
                && p[..prefix.len()].eq_ignore_ascii_case(&prefix)
            {
                let remainder = &p[prefix.len()..];
                let segment = remainder.split('\\').next().unwrap_or(remainder);
                if !subkeys.contains(&segment.to_string()) {
                    subkeys.push(segment.to_string());
                }
            }
        }
        subkeys
    }

    /// Lists all `(value_name, value)` pairs stored directly under the specified key path (case-insensitively).
    ///
    /// # Arguments
    ///
    /// * `root` - Root key.
    /// * `key` - Subkey path.
    ///
    /// # Returns
    ///
    /// Vector of `(Option<String>, RegistryValue)` tuples.
    #[must_use]
    pub fn list_values(
        &self,
        root: RegistryRoot,
        key: &str,
    ) -> Vec<(Option<String>, RegistryValue)> {
        let norm_key = RegistryStore::normalize_key(key);
        let root_id = root.as_u32();
        let Some(key_id) = self
            .keys
            .iter()
            .find(|((r, p), _)| *r == root_id && p.eq_ignore_ascii_case(&norm_key))
            .map(|(_, &id)| id)
        else {
            return Vec::new();
        };
        self.values
            .iter()
            .filter(|((kid, _), _)| *kid == key_id)
            .map(|((_, name), val)| (name.clone(), val.clone()))
            .collect()
    }

    /// Commits the active transaction, clearing the transaction log.
    pub fn commit(&mut self) {
        self.is_in_transaction = false;
        self.transaction_log.clear();
    }

    /// Rolls back the active transaction in reverse order using the transaction log.
    pub fn rollback(&mut self) {
        self.is_in_transaction = false;
        let entries = std::mem::take(&mut self.transaction_log);
        for entry in entries.into_iter().rev() {
            let Ok(root) = RegistryRoot::from_u32(match entry.root_name.as_str() {
                "HKCR" => 0,
                "HKCU" => 1,
                "HKLM" => 2,
                "HKU" => 3,
                _ => 999,
            }) else {
                continue;
            };

            if let Some(old_val) = entry.old_value {
                self.set_value(root, &entry.key_path, entry.value_name.as_deref(), old_val);
            } else {
                self.delete_value(root, &entry.key_path, entry.value_name.as_deref());
            }
        }
    }
}

/// Native configuration synchronization bridge for macOS `defaults` and Linux `dconf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeConfigBridge;

impl NativeConfigBridge {
    /// Formats a macOS `defaults write` command for synchronizing a registry key.
    ///
    /// # Arguments
    ///
    /// * `domain` - Application bundle identifier domain (e.g. `com.vendor.product`).
    /// * `key` - Configuration key name.
    /// * `value` - String value.
    ///
    /// # Returns
    ///
    /// Formatted command string.
    #[must_use]
    pub fn sync_to_macos_defaults(domain: &str, key: &str, value: &str) -> String {
        format!("defaults write {domain} \"{key}\" \"{value}\"")
    }

    /// Formats a Linux `dconf write` command for synchronizing a configuration key.
    ///
    /// # Arguments
    ///
    /// * `schema_path` - `GSettings` / dconf schema path (e.g. `/org/vendor/product`).
    /// * `key` - Configuration key.
    /// * `value` - String value.
    ///
    /// # Returns
    ///
    /// Formatted command string.
    #[must_use]
    pub fn sync_to_linux_dconf(schema_path: &str, key: &str, value: &str) -> String {
        let clean_path = schema_path.trim_end_matches('/');
        format!("dconf write {clean_path}/{key} \"'{value}'\"")
    }

    /// Synchronizes a registry value into native platform command representation.
    ///
    /// # Arguments
    ///
    /// * `root` - Registry root.
    /// * `key` - Registry key.
    /// * `name` - Value name.
    /// * `val` - Registry value.
    ///
    /// # Returns
    ///
    /// Formatted sync command if applicable.
    #[must_use]
    pub fn sync_registry_value(
        root: RegistryRoot,
        key: &str,
        name: Option<&str>,
        val: &RegistryValue,
    ) -> Option<String> {
        let val_str = match val {
            RegistryValue::Sz(s) | RegistryValue::ExpandSz(s) => s.clone(),
            RegistryValue::Dword(dw) => dw.to_string(),
            RegistryValue::Qword(qw) => qw.to_string(),
            RegistryValue::MultiSz(ms) => ms.join(";"),
            RegistryValue::Binary(b) => format!("{b:?}"),
        };

        let key_name = name.unwrap_or("Default");
        #[cfg(target_os = "macos")]
        {
            std::hint::black_box(root);
            let domain = format!(
                "com.msi.{}",
                RegistryStore::normalize_key(key).replace('\\', ".")
            );
            Some(Self::sync_to_macos_defaults(&domain, key_name, &val_str))
        }
        #[cfg(target_os = "linux")]
        {
            std::hint::black_box(&(root));
            let schema = format!(
                "/org/msi/{}",
                RegistryStore::normalize_key(key)
                    .to_lowercase()
                    .replace('\\', "/")
            );
            Some(Self::sync_to_linux_dconf(&schema, key_name, &val_str))
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            Some(format!(
                "# RegSync: {}/{}/{} = {}",
                root.as_str(),
                RegistryStore::normalize_key(key),
                key_name,
                val_str
            ))
        }
    }
}

/// Native and synthesized Win32 Registry API commands and wrappers (`RegCreateKeyExW`, `RegSetValueExW`).
///
/// Implements native registry operations on Windows and synthesized `reg.exe` commands / memory emulation on non-Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Win32RegistryApi;

impl Win32RegistryApi {
    /// Formats the command line representing `RegCreateKeyExW` via `reg.exe add`.
    ///
    /// # Arguments
    ///
    /// * `root` - Registry root.
    /// * `subkey` - Subkey path.
    ///
    /// # Returns
    ///
    /// Formatted `reg.exe` command string.
    #[must_use]
    pub fn create_key_command(root: RegistryRoot, subkey: &str) -> String {
        let norm = RegistryStore::normalize_key(subkey);
        format!("reg.exe add \"{}\\{norm}\" /f", root.as_str())
    }

    /// Formats the command line representing `RegSetValueExW` via `reg.exe add`.
    ///
    /// # Arguments
    ///
    /// * `root` - Registry root.
    /// * `subkey` - Subkey path.
    /// * `name` - Value name (`None` for default value).
    /// * `val` - Registry value.
    ///
    /// # Returns
    ///
    /// Formatted `reg.exe` command string.
    #[must_use]
    pub fn set_value_command(
        root: RegistryRoot,
        subkey: &str,
        name: Option<&str>,
        val: &RegistryValue,
    ) -> String {
        let norm = RegistryStore::normalize_key(subkey);
        let val_switch = match name {
            Some(n) if !n.is_empty() => format!("/v \"{n}\""),
            _ => "/ve".to_string(),
        };
        let (type_str, data_str) = match val {
            RegistryValue::Sz(s) => ("REG_SZ", s.clone()),
            RegistryValue::ExpandSz(s) => ("REG_EXPAND_SZ", s.clone()),
            RegistryValue::Dword(d) => ("REG_DWORD", d.to_string()),
            RegistryValue::Qword(q) => ("REG_QWORD", q.to_string()),
            RegistryValue::Binary(b) => {
                let mut hex = String::with_capacity(b.len().saturating_mul(2));
                for byte in b {
                    use std::fmt::Write;
                    std::hint::black_box(write!(hex, "{byte:02X}").is_ok());
                }
                ("REG_BINARY", hex)
            }
            RegistryValue::MultiSz(m) => ("REG_MULTI_SZ", m.join(r"\0")),
        };
        format!(
            "reg.exe add \"{}\\{norm}\" {val_switch} /t {type_str} /d \"{data_str}\" /f",
            root.as_str()
        )
    }

    /// Formats the command line representing `RegDeleteValueW` via `reg.exe delete`.
    ///
    /// # Arguments
    ///
    /// * `root` - Registry root.
    /// * `subkey` - Subkey path.
    /// * `name` - Value name.
    ///
    /// # Returns
    ///
    /// Formatted `reg.exe delete` command string.
    #[must_use]
    pub fn delete_value_command(root: RegistryRoot, subkey: &str, name: Option<&str>) -> String {
        let norm = RegistryStore::normalize_key(subkey);
        let val_switch = match name {
            Some(n) if !n.is_empty() => format!("/v \"{n}\""),
            _ => "/ve".to_string(),
        };
        format!(
            "reg.exe delete \"{}\\{norm}\" {val_switch} /f",
            root.as_str()
        )
    }

    /// Formats the command line representing `RegDeleteKeyW` via `reg.exe delete`.
    ///
    /// # Arguments
    ///
    /// * `root` - Registry root.
    /// * `subkey` - Subkey path to delete recursively.
    ///
    /// # Returns
    ///
    /// Formatted `reg.exe delete` command string.
    #[must_use]
    pub fn delete_key_command(root: RegistryRoot, subkey: &str) -> String {
        let norm = RegistryStore::normalize_key(subkey);
        format!("reg.exe delete \"{}\\{norm}\" /va /f", root.as_str())
    }

    /// Executes or emulates `RegCreateKeyExW` against an in-memory or persisted [`RegistryStore`].
    ///
    /// # Arguments
    ///
    /// * `store` - Mutable registry store.
    /// * `root` - Registry root.
    /// * `subkey` - Subkey path.
    ///
    /// # Returns
    ///
    /// Normalized created subkey path.
    pub fn create_key_in_store(
        store: &mut RegistryStore,
        root: RegistryRoot,
        subkey: &str,
    ) -> String {
        let norm = RegistryStore::normalize_key(subkey);
        store.set_value(root, &norm, None, RegistryValue::Sz(String::new()));
        norm
    }

    /// Executes or emulates `RegSetValueExW` against an in-memory or persisted [`RegistryStore`].
    ///
    /// # Arguments
    ///
    /// * `store` - Mutable registry store.
    /// * `root` - Registry root.
    /// * `subkey` - Subkey path.
    /// * `name` - Optional value name.
    /// * `value` - Registry value to write.
    pub fn set_value_in_store(
        store: &mut RegistryStore,
        root: RegistryRoot,
        subkey: &str,
        name: Option<&str>,
        value: RegistryValue,
    ) {
        store.set_value(root, subkey, name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_redirect_32bit_key_software() {
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection(r"Software\Wow6432Node\Acme", true, false),
            r"Software\Wow6432Node\Acme"
        );
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection("SOFTWARE\\", true, false),
            "SOFTWARE\\WOW6432Node"
        );
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection("SOFTWARE", true, false),
            "SOFTWARE\\WOW6432Node"
        );
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection("SYSTEM", true, false),
            "SYSTEM"
        );
    }

    /// Tests `RegistryRoot` conversion and display.
    #[test]
    fn test_registry_root() {
        assert_eq!(RegistryRoot::from_u32(0), Ok(RegistryRoot::ClassesRoot));
        assert_eq!(RegistryRoot::from_u32(1), Ok(RegistryRoot::CurrentUser));
        assert_eq!(RegistryRoot::from_u32(2), Ok(RegistryRoot::LocalMachine));
        assert_eq!(RegistryRoot::from_u32(3), Ok(RegistryRoot::Users));
        assert!(RegistryRoot::from_u32(4).is_err());

        assert_eq!(RegistryRoot::ClassesRoot.as_u32(), 0);
        assert_eq!(RegistryRoot::CurrentUser.as_u32(), 1);
        assert_eq!(RegistryRoot::LocalMachine.as_u32(), 2);
        assert_eq!(RegistryRoot::Users.as_u32(), 3);

        assert_eq!(RegistryRoot::ClassesRoot.as_str(), "HKCR");
        assert_eq!(RegistryRoot::CurrentUser.as_str(), "HKCU");
        assert_eq!(RegistryRoot::LocalMachine.as_str(), "HKLM");
        assert_eq!(RegistryRoot::Users.as_str(), "HKU");
    }

    /// Tests Registry Reflection (`WOW6432Node` logic).
    #[test]
    fn test_registry_reflection() {
        // No reflection for 64-bit component
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection(r"Software\Acme", true, true),
            r"Software\Acme"
        );
        // No reflection on 32-bit OS
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection(r"Software\Acme", false, false),
            r"Software\Acme"
        );
        // Reflection applied
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection(r"Software\Acme", true, false),
            r"SOFTWARE\WOW6432Node\Acme"
        );
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection("Software", true, false),
            r"SOFTWARE\WOW6432Node"
        );
        // Shared keys are NOT reflected
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection(r"Software\Classes\htmlfile", true, false),
            r"Software\Classes\htmlfile"
        );
        assert_eq!(
            RegistryStore::apply_wow6432node_reflection(r"Software\Clients\Mail", true, false),
            r"Software\Clients\Mail"
        );
    }

    /// Tests `RegistryValue` types and getters.
    #[test]
    fn test_registry_values_variety() {
        let val_sz = RegistryValue::Sz("Sample".to_string());
        assert_eq!(val_sz.type_name(), "REG_SZ");

        let val_exp = RegistryValue::ExpandSz("%PATH%".to_string());
        assert_eq!(val_exp.type_name(), "REG_EXPAND_SZ");

        let val_bin = RegistryValue::Binary(vec![0xAA, 0xBB]);
        assert_eq!(val_bin.type_name(), "REG_BINARY");

        let val_dw = RegistryValue::Dword(100);
        assert_eq!(val_dw.type_name(), "REG_DWORD");

        let val_multi = RegistryValue::MultiSz(vec!["A".to_string(), "B".to_string()]);
        assert_eq!(val_multi.type_name(), "REG_MULTI_SZ");

        let val_qword = RegistryValue::Qword(10_000_000_000);
        assert_eq!(val_qword.type_name(), "REG_QWORD");
    }

    /// Tests `RegistryStore` CRUD operations, rollback, and commit.
    #[test]
    fn test_registry_store_transactions() {
        let mut store = RegistryStore::new();

        // Initial set and commit baseline transaction
        store.set_value(
            RegistryRoot::LocalMachine,
            "Software/Acme",
            Some("Version"),
            RegistryValue::Sz("1.0".to_string()),
        );
        assert_eq!(
            store.get_value(
                RegistryRoot::LocalMachine,
                r"Software\Acme",
                Some("Version")
            ),
            Some(&RegistryValue::Sz("1.0".to_string()))
        );
        store.commit();

        // Update value in new transaction
        store.set_value(
            RegistryRoot::LocalMachine,
            r"Software\Acme",
            Some("Version"),
            RegistryValue::Sz("2.0".to_string()),
        );
        assert_eq!(
            store.get_value(RegistryRoot::LocalMachine, "Software/Acme", Some("Version")),
            Some(&RegistryValue::Sz("2.0".to_string()))
        );

        // Delete value
        assert!(store.delete_value(RegistryRoot::LocalMachine, "Software/Acme", Some("Version")));
        assert_eq!(
            store.get_value(RegistryRoot::LocalMachine, "Software/Acme", Some("Version")),
            None
        );

        // Rollback restores previous values in reverse order
        store.rollback();
        // Since delete and 2.0 update were rolled back, original 1.0 is restored
        assert_eq!(
            store.get_value(RegistryRoot::LocalMachine, "Software/Acme", Some("Version")),
            Some(&RegistryValue::Sz("1.0".to_string()))
        );

        // Commit clears journal
        store.commit();

        // Setting a new value that didn't exist before and rolling back exercises remove branch in rollback
        store.set_value(
            RegistryRoot::CurrentUser,
            "TempKey",
            Some("TempVal"),
            RegistryValue::Dword(99),
        );
        assert_eq!(
            store.get_value(RegistryRoot::CurrentUser, "TempKey", Some("TempVal")),
            Some(&RegistryValue::Dword(99))
        );
        store.rollback();
        assert_eq!(
            store.get_value(RegistryRoot::CurrentUser, "TempKey", Some("TempVal")),
            None
        );

        // Delete non-existent
        assert!(!store.delete_value(RegistryRoot::CurrentUser, "MissingKey", None));
    }

    /// Tests shell profile environment script generation.
    #[test]
    fn test_profile_script_generation() {
        let mut envs = BTreeMap::new();
        envs.insert("ACME_HOME".to_string(), "/opt/Acme".to_string());
        envs.insert("ACME_MODE".to_string(), "PRODUCTION".to_string());

        let script = RegistryStore::generate_profile_script("Acme", &envs);
        assert!(script.contains("export ACME_HOME=\"/opt/Acme\""));
        assert!(script.contains("export ACME_MODE=\"PRODUCTION\""));

        let (sys_db, user_db) = RegistryStore::standard_database_paths();
        assert_eq!(sys_db, PathBuf::from("/var/lib/msi/registry.bin"));
        assert_eq!(user_db, PathBuf::from("~/.config/msi/registry.bin"));
    }

    /// Tests `TransactionalPosixStore` memory mode, transactions, updates, and rollback.
    #[test]
    fn test_registry_store_has_key() {
        let mut store = RegistryStore::new();
        store.set_value(
            RegistryRoot::CurrentUser,
            "SOFTWARE\\TEST",
            None,
            RegistryValue::Dword(1),
        );
        assert!(store.has_key(RegistryRoot::CurrentUser, "SOFTWARE\\TEST"));
        assert!(!store.has_key(RegistryRoot::LocalMachine, "SOFTWARE\\TEST"));
        assert!(!store.has_key(RegistryRoot::CurrentUser, "SOFTWARE\\TEST2"));
    }

    #[test]
    fn test_transactional_posix_store_has_key() {
        let mut driver = TransactionalPosixStore::open_in_memory();
        driver.set_value(
            RegistryRoot::CurrentUser,
            "SOFTWARE\\TEST",
            None,
            RegistryValue::Dword(1),
        );
        assert!(driver.has_key(RegistryRoot::CurrentUser, "SOFTWARE\\TEST"));
        assert!(!driver.has_key(RegistryRoot::LocalMachine, "SOFTWARE\\TEST"));
        assert!(!driver.has_key(RegistryRoot::CurrentUser, "SOFTWARE\\TEST2"));
    }

    #[test]
    fn test_transactional_posix_store_transactions() {
        let mut driver = TransactionalPosixStore::open_in_memory();
        assert_eq!(
            TransactionalPosixStore::system_db_path(),
            "/var/lib/msi/registry.bin"
        );
        assert_eq!(
            TransactionalPosixStore::user_db_path(),
            "~/.config/msi/registry.bin"
        );
        assert_eq!(&POSIX_REGISTRY_MAGIC, b"MSIR");

        // Test default constructor
        let default_driver = TransactionalPosixStore::default();
        assert_eq!(default_driver.db_path(), Path::new(":memory:"));

        // save_to_disk when in memory returns Ok(())
        assert!(default_driver.save_to_disk().is_ok());

        // Baseline commit
        driver.set_value(
            RegistryRoot::LocalMachine,
            "Software\\MyApp",
            Some("Version"),
            RegistryValue::Sz("1.0.0".to_string()),
        );

        assert_eq!(
            driver.get_value(
                RegistryRoot::LocalMachine,
                "Software\\MyApp",
                Some("Version")
            ),
            Some(RegistryValue::Sz("1.0.0".to_string()))
        );

        // Begin transaction
        let tx_id = driver.begin_transaction();
        assert!(tx_id > 0);

        driver.set_value(
            RegistryRoot::LocalMachine,
            "Software\\MyApp",
            Some("Version"),
            RegistryValue::Sz("2.0.0".to_string()),
        );
        assert_eq!(
            driver.get_value(
                RegistryRoot::LocalMachine,
                "Software\\MyApp",
                Some("Version")
            ),
            Some(RegistryValue::Sz("2.0.0".to_string()))
        );

        // Rollback restores 1.0.0
        driver.rollback();
        assert_eq!(
            driver.get_value(
                RegistryRoot::LocalMachine,
                "Software\\MyApp",
                Some("Version")
            ),
            Some(RegistryValue::Sz("1.0.0".to_string()))
        );

        driver.commit();
    }

    /// Tests `TransactionalPosixStore` value deletion, subtree deletion, and subkeys listing.
    #[test]
    fn test_transactional_posix_store_deletions_and_subtrees() {
        let mut driver = TransactionalPosixStore::open_in_memory();

        driver.set_value(
            RegistryRoot::LocalMachine,
            "Software\\MyApp",
            Some("Version"),
            RegistryValue::Sz("1.0.0".to_string()),
        );
        driver.set_value(
            RegistryRoot::LocalMachine,
            "Software\\MyApp\\SubFeature",
            Some("Enabled"),
            RegistryValue::Dword(1),
        );

        let subkeys = driver.list_subkeys(RegistryRoot::LocalMachine, "Software\\MyApp");
        assert_eq!(subkeys, vec!["SubFeature".to_string()]);

        let roots_subkeys = driver.list_subkeys(RegistryRoot::LocalMachine, "");
        assert!(roots_subkeys.contains(&"Software".to_string()));

        // delete_value tests:
        assert!(!driver.delete_value(RegistryRoot::LocalMachine, "NoSuchKey", Some("Val")));
        assert!(!driver.delete_value(
            RegistryRoot::LocalMachine,
            "Software\\MyApp",
            Some("NoSuchVal")
        ));
        assert!(driver.delete_value(
            RegistryRoot::LocalMachine,
            "Software\\MyApp\\SubFeature",
            Some("Enabled")
        ));

        // delete_value inside transaction
        let tx_del = driver.begin_transaction();
        assert!(tx_del > 0);
        driver.set_value(
            RegistryRoot::LocalMachine,
            "Software\\MyApp\\SubFeature",
            Some("Active"),
            RegistryValue::Dword(1),
        );
        assert!(driver.delete_value(
            RegistryRoot::LocalMachine,
            "Software\\MyApp\\SubFeature",
            Some("Active")
        ));
        driver.commit();

        // Subtree deletion inside transaction
        driver.set_value(
            RegistryRoot::LocalMachine,
            "Software\\ToDelete\\Child",
            Some("K"),
            RegistryValue::Sz("V".to_string()),
        );
        driver.begin_transaction();
        assert_eq!(
            driver.delete_subtree(RegistryRoot::LocalMachine, "Software\\ToDelete"),
            1
        );
        driver.rollback();

        // Rollback with newly inserted values (exercises old_value == None branch in rollback)
        driver.begin_transaction();
        driver.set_value(
            RegistryRoot::ClassesRoot,
            "Ext\\Open",
            None,
            RegistryValue::Sz("prog".to_string()),
        );
        driver.set_value(
            RegistryRoot::CurrentUser,
            "Setting",
            None,
            RegistryValue::Dword(5),
        );
        driver.set_value(
            RegistryRoot::Users,
            "Profile",
            None,
            RegistryValue::Sz("user".to_string()),
        );
        driver.rollback();
        assert_eq!(
            driver.get_value(RegistryRoot::ClassesRoot, "Ext\\Open", None),
            None
        );

        // Delete subtree outside transaction
        let deleted_count = driver.delete_subtree(RegistryRoot::LocalMachine, "Software\\MyApp");
        assert_eq!(deleted_count, 2);
        assert_eq!(
            driver.get_value(
                RegistryRoot::LocalMachine,
                "Software\\MyApp",
                Some("Version")
            ),
            None
        );
    }

    #[test]
    fn test_native_config_bridge_synchronization() {
        let mac_cmd = NativeConfigBridge::sync_to_macos_defaults("com.acme.app", "Port", "8080");
        assert_eq!(mac_cmd, "defaults write com.acme.app \"Port\" \"8080\"");

        let linux_cmd = NativeConfigBridge::sync_to_linux_dconf("/org/acme/app", "enabled", "true");
        assert_eq!(linux_cmd, "dconf write /org/acme/app/enabled \"'true'\"");

        let val = RegistryValue::Sz("active".to_string());
        let sync_res = NativeConfigBridge::sync_registry_value(
            RegistryRoot::CurrentUser,
            "Software\\Vendor\\App",
            Some("Status"),
            &val,
        );
        assert!(sync_res.is_some());

        let sync_none = NativeConfigBridge::sync_registry_value(
            RegistryRoot::LocalMachine,
            "Software\\App",
            None,
            &RegistryValue::Dword(42),
        );
        assert!(sync_none.is_some());

        let sync_qword = NativeConfigBridge::sync_registry_value(
            RegistryRoot::CurrentUser,
            "Software\\App",
            Some("BigInt"),
            &RegistryValue::Qword(1_000_000_000),
        );
        assert!(sync_qword.is_some());

        let sync_multi = NativeConfigBridge::sync_registry_value(
            RegistryRoot::CurrentUser,
            "Software\\App",
            Some("List"),
            &RegistryValue::MultiSz(vec!["A".into(), "B".into()]),
        );
        assert!(sync_multi.is_some());

        let sync_bin = NativeConfigBridge::sync_registry_value(
            RegistryRoot::CurrentUser,
            "Software\\App",
            Some("Raw"),
            &RegistryValue::Binary(vec![0xDE, 0xAD]),
        );
        assert!(sync_bin.is_some());
    }

    /// Tests `TransactionalPosixStore` full schema persistence to and restoration from disk.
    #[test]
    fn test_transactional_posix_store_disk_roundtrip() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_test_reg_disk_{}", std::process::id()));
        assert!(std::fs::create_dir_all(&temp_dir).is_ok());
        let db_path = temp_dir.join("test_registry.bin");

        let mut driver = TransactionalPosixStore::new(&db_path);
        assert_eq!(driver.db_path(), db_path.as_path());
        assert_eq!(
            TransactionalPosixStore::system_db_path(),
            "/var/lib/msi/registry.bin"
        );
        assert_eq!(
            TransactionalPosixStore::user_db_path(),
            "~/.config/msi/registry.bin"
        );
        assert_eq!(&POSIX_REGISTRY_MAGIC, b"MSIR");

        let test_k = "Software\\TestVendor\\App";
        for (name, val) in [
            ("Version", RegistryValue::Sz("3.1.4".to_string())),
            ("Timeout", RegistryValue::Dword(30)),
            ("LargeInt", RegistryValue::Qword(999_888_777_666)),
            (
                "Paths",
                RegistryValue::MultiSz(vec!["/usr/bin".to_string(), "/usr/local/bin".to_string()]),
            ),
            ("Data", RegistryValue::Binary(vec![1, 2, 3, 4])),
        ] {
            driver.set_value(RegistryRoot::LocalMachine, test_k, Some(name), val);
        }
        driver.set_value(
            RegistryRoot::CurrentUser,
            test_k,
            None,
            RegistryValue::ExpandSz("%USERPROFILE%\\app".to_string()),
        );

        assert!(driver.save_to_disk().is_ok());
        assert!(db_path.exists());

        let blocking_file = temp_dir.join("blocking_file.txt");
        assert!(std::fs::write(&blocking_file, b"occupied").is_ok());
        assert!(
            TransactionalPosixStore::new(blocking_file.join("sub").join("reg.db"))
                .save_to_disk()
                .is_err()
        );
        assert!(TransactionalPosixStore::new(&temp_dir)
            .save_to_disk()
            .is_err());

        let nonexistent_db = temp_dir.join("nonexistent_store.bin");
        assert!(TransactionalPosixStore::load_from_disk(&nonexistent_db).is_err());

        for restored in [
            TransactionalPosixStore::load_from_disk(&db_path),
            TransactionalPosixStore::load_from_disk(&nonexistent_db),
        ]
        .into_iter()
        .flatten()
        {
            assert_eq!(
                restored.get_value(RegistryRoot::LocalMachine, test_k, Some("Version")),
                Some(RegistryValue::Sz("3.1.4".to_string()))
            );
            assert_eq!(
                restored.get_value(RegistryRoot::LocalMachine, test_k, Some("Timeout")),
                Some(RegistryValue::Dword(30))
            );
            assert_eq!(
                restored.get_value(RegistryRoot::LocalMachine, test_k, Some("LargeInt")),
                Some(RegistryValue::Qword(999_888_777_666))
            );
            assert_eq!(
                restored.get_value(RegistryRoot::LocalMachine, test_k, Some("Paths")),
                Some(RegistryValue::MultiSz(vec![
                    "/usr/bin".to_string(),
                    "/usr/local/bin".to_string()
                ]))
            );
            assert_eq!(
                restored.get_value(RegistryRoot::LocalMachine, test_k, Some("Data")),
                Some(RegistryValue::Binary(vec![1, 2, 3, 4]))
            );
            assert_eq!(
                restored.get_value(RegistryRoot::CurrentUser, test_k, None),
                Some(RegistryValue::ExpandSz("%USERPROFILE%\\app".to_string()))
            );
        }

        assert!(std::fs::remove_file(&blocking_file).is_ok());
        assert!(std::fs::remove_file(&db_path).is_ok());
        assert!(std::fs::remove_dir(&temp_dir).is_ok());
    }

    /// Tests saving without a parent directory component, subkey filtering, and unknown-root rollback.
    #[test]
    fn test_posix_registry_store_save_subkeys_and_rollback() {
        let current_dir_db = PathBuf::from(format!("standalone_test_{}.db", std::process::id()));
        let mut no_parent_driver = TransactionalPosixStore::new(&current_dir_db);
        no_parent_driver.set_value(
            RegistryRoot::LocalMachine,
            "Software\\Test",
            None,
            RegistryValue::Dword(1),
        );
        assert!(no_parent_driver.save_to_disk().is_ok());
        drop(std::fs::remove_file(&current_dir_db));

        let mut sk_driver = TransactionalPosixStore::default();
        sk_driver.set_value(
            RegistryRoot::LocalMachine,
            "Software\\App",
            None,
            RegistryValue::Sz("root".to_string()),
        );
        sk_driver.set_value(
            RegistryRoot::CurrentUser,
            "Software\\App\\Sub",
            None,
            RegistryValue::Sz("diff_root".to_string()),
        );
        sk_driver.set_value(
            RegistryRoot::LocalMachine,
            "Hardware\\Device",
            None,
            RegistryValue::Sz("diff_prefix".to_string()),
        );
        let subkeys = sk_driver.list_subkeys(RegistryRoot::LocalMachine, "Software\\App");
        assert_eq!(subkeys.len(), 0);

        let mut rb_driver = TransactionalPosixStore::default();
        rb_driver.begin_transaction();
        rb_driver.transaction_log.push(PosixRegistryJournalEntry {
            tx_id: 1,
            action: "INSERT".to_string(),
            root_name: "INVALID_ROOT_NAME".to_string(),
            key_path: "Software\\Test".to_string(),
            value_name: None,
            old_value: None,
        });
        rb_driver.rollback();
    }

    /// Tests binary deserialization validation across corrupt headers, CRC32 mismatch, bad version, and truncated cells.
    #[test]
    fn test_posix_registry_store_binary_validation_edge_cases() {
        assert!(TransactionalPosixStore::from_binary_bytes(b"short", ":memory:").is_err());
        assert!(TransactionalPosixStore::from_binary_bytes(&[0u8; 24], ":memory:").is_err());

        let mut semi_store = TransactionalPosixStore::open_in_memory();
        semi_store.set_value(
            RegistryRoot::LocalMachine,
            "Software\\Semi'Quote",
            Some("List;Name"),
            RegistryValue::MultiSz(vec!["a;b".to_string(), "c\nd".to_string()]),
        );
        let mut raw = semi_store.to_binary_bytes();
        let round =
            TransactionalPosixStore::from_binary_bytes(&raw, ":memory:").unwrap_or_default();
        assert_eq!(
            round.get_value(
                RegistryRoot::LocalMachine,
                "Software\\Semi'Quote",
                Some("List;Name")
            ),
            Some(RegistryValue::MultiSz(vec![
                "a;b".to_string(),
                "c\nd".to_string()
            ]))
        );

        let last = raw.len() - 1;
        crate::error::slice_with_mut(&mut raw, last, |b| *b ^= 0xFF);
        assert!(TransactionalPosixStore::from_binary_bytes(&raw, ":memory:").is_err());

        let seal = |mut v: Vec<u8>| {
            let c = crate::platform::partition::compute_crc32(&v);
            v.extend_from_slice(&c.to_le_bytes());
            v
        };

        let mut bad_ver = Vec::from(POSIX_REGISTRY_MAGIC);
        bad_ver.extend_from_slice(&99u32.to_le_bytes());
        bad_ver.extend_from_slice(&0u32.to_le_bytes());
        bad_ver.extend_from_slice(&0u32.to_le_bytes());
        assert!(TransactionalPosixStore::from_binary_bytes(&seal(bad_ver), ":memory:").is_err());

        let mut bad_tag = Vec::from(POSIX_REGISTRY_MAGIC);
        bad_tag.extend_from_slice(&1u32.to_le_bytes());
        bad_tag.extend_from_slice(&0u32.to_le_bytes());
        bad_tag.extend_from_slice(&1u32.to_le_bytes());
        bad_tag.extend_from_slice(&1u64.to_le_bytes());
        bad_tag.extend_from_slice(&[0, 99]);
        assert!(TransactionalPosixStore::from_binary_bytes(&seal(bad_tag), ":memory:").is_err());

        let mut trunc_key = Vec::from(POSIX_REGISTRY_MAGIC);
        trunc_key.extend_from_slice(&1u32.to_le_bytes());
        trunc_key.extend_from_slice(&1u32.to_le_bytes());
        trunc_key.extend_from_slice(&0u32.to_le_bytes());
        assert!(TransactionalPosixStore::from_binary_bytes(&seal(trunc_key), ":memory:").is_err());

        let mut bad_utf8 = Vec::from(POSIX_REGISTRY_MAGIC);
        bad_utf8.extend_from_slice(&1u32.to_le_bytes());
        bad_utf8.extend_from_slice(&1u32.to_le_bytes());
        bad_utf8.extend_from_slice(&1u64.to_le_bytes());
        bad_utf8.extend_from_slice(&2u32.to_le_bytes());
        bad_utf8.extend_from_slice(&2u32.to_le_bytes());
        bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
        assert!(TransactionalPosixStore::from_binary_bytes(&seal(bad_utf8), ":memory:").is_err());
    }

    /// Tests `SharedDLLs` reference counting helpers on `RegistryStore`.
    #[test]
    fn test_registry_store_shared_dll_ref_counting() {
        let mut store = RegistryStore::new();
        let target_dll = r"C:\Program Files\LibScript\bin\mysqld.exe";

        // Initial state
        assert_eq!(store.get_shared_dll_ref(target_dll), Ok(0));

        // First increment -> 1
        assert_eq!(store.increment_shared_dll_ref(target_dll), Ok(1));
        assert_eq!(store.get_shared_dll_ref(target_dll), Ok(1));

        // Second increment -> 2
        assert_eq!(store.increment_shared_dll_ref(target_dll), Ok(2));
        assert_eq!(store.get_shared_dll_ref(target_dll), Ok(2));

        // First decrement -> 1
        assert_eq!(store.decrement_shared_dll_ref(target_dll), Ok(1));
        assert_eq!(store.get_shared_dll_ref(target_dll), Ok(1));

        // Second decrement -> 0 (deleted)
        assert_eq!(store.decrement_shared_dll_ref(target_dll), Ok(0));
        assert_eq!(store.get_shared_dll_ref(target_dll), Ok(0));

        // Third decrement -> 0 (stays 0)
        assert_eq!(store.decrement_shared_dll_ref(target_dll), Ok(0));

        // Error handling on empty paths
        assert!(store.get_shared_dll_ref("").is_err());
        assert!(store.increment_shared_dll_ref("").is_err());
        assert!(store.decrement_shared_dll_ref("").is_err());
    }

    /// Tests component client `ProductCode` tracking per `ComponentId` GUID on `RegistryStore`.
    #[test]
    fn test_registry_store_component_client_tracking() {
        let mut store = RegistryStore::new();
        let comp_guid = "{5B2783B0-9A1F-4348-9F93-87CE43C21001}";
        let prod_openedx = "{E0F45901-83B4-4B21-9B5A-01D38FE81001}";
        let prod_wordpress = "{E0F45901-83B4-4B21-9B5A-01D38FE81002}";
        let key_path = r"C:\Program Files\LibScript\bin\mysqld.exe";

        // Initial state
        assert_eq!(store.get_component_client_count(comp_guid), Ok(0));
        assert_eq!(store.is_component_shared(comp_guid), Ok(false));
        assert_eq!(
            store.get_component_clients(comp_guid),
            Ok(Vec::<String>::new())
        );

        // Register first client (Open edX)
        let count1 = store.register_component_client(comp_guid, prod_openedx, Some(key_path));
        assert_eq!(count1, Ok(1));
        assert_eq!(store.get_component_client_count(comp_guid), Ok(1));
        assert_eq!(store.is_component_shared(comp_guid), Ok(false));
        assert_eq!(store.get_shared_dll_ref(key_path), Ok(1));

        // Register second client (WordPress)
        let count2 = store.register_component_client(comp_guid, prod_wordpress, Some(key_path));
        assert_eq!(count2, Ok(2));
        assert_eq!(store.get_component_client_count(comp_guid), Ok(2));
        assert_eq!(store.is_component_shared(comp_guid), Ok(true));
        assert_eq!(store.get_shared_dll_ref(key_path), Ok(2));

        let clients = store.get_component_clients(comp_guid);
        assert_eq!(clients.as_ref().map(Vec::len), Ok(2));

        // Unregister first client (Open edX)
        let count_after_unreg1 =
            store.unregister_component_client(comp_guid, prod_openedx, Some(key_path));
        assert_eq!(count_after_unreg1, Ok(1));
        assert_eq!(store.get_component_client_count(comp_guid), Ok(1));
        assert_eq!(store.is_component_shared(comp_guid), Ok(false));
        assert_eq!(store.get_shared_dll_ref(key_path), Ok(1));

        // Unregister second client (WordPress)
        let count_after_unreg2 =
            store.unregister_component_client(comp_guid, prod_wordpress, Some(key_path));
        assert_eq!(count_after_unreg2, Ok(0));
        assert_eq!(store.get_component_client_count(comp_guid), Ok(0));
        assert_eq!(store.get_shared_dll_ref(key_path), Ok(0));

        // Client registration with None key_path and empty key_path
        let count_none = store.register_component_client(comp_guid, prod_openedx, None);
        assert_eq!(count_none, Ok(1));
        let count_ws = store.register_component_client(comp_guid, prod_wordpress, Some("   "));
        assert_eq!(count_ws, Ok(2));

        // Values with CurrentUser root and None name to cover get_component_clients filter branches
        let comp_key = format!(
            r"{}\{}",
            RegistryStore::COMPONENTS_SUBKEY,
            RegistryStore::normalize_key(comp_guid)
        );
        store.set_value(
            RegistryRoot::CurrentUser,
            &comp_key,
            Some("ClientOtherRoot"),
            RegistryValue::Sz("path".to_string()),
        );
        store.set_value(
            RegistryRoot::LocalMachine,
            &comp_key,
            None,
            RegistryValue::Sz("default".to_string()),
        );
        let client_list = store.get_component_clients(comp_guid);
        assert_eq!(client_list.as_ref().map(Vec::len), Ok(2));

        // Unregister with None and empty key_path
        let unreg_ws = store.unregister_component_client(comp_guid, prod_wordpress, Some("   "));
        assert_eq!(unreg_ws, Ok(1));
        let unreg_none = store.unregister_component_client(comp_guid, prod_openedx, None);
        assert_eq!(unreg_none, Ok(0));

        // Error branches on invalid key path
        assert!(store
            .register_component_client(comp_guid, prod_openedx, Some("///"))
            .is_err());
        assert!(store
            .unregister_component_client(comp_guid, prod_openedx, Some("///"))
            .is_err());

        // Validation errors on empty strings
        assert!(store
            .register_component_client("", prod_openedx, None)
            .is_err());
        assert!(store
            .register_component_client(comp_guid, "", None)
            .is_err());
        assert!(store
            .unregister_component_client("", prod_openedx, None)
            .is_err());
        assert!(store
            .unregister_component_client(comp_guid, "", None)
            .is_err());
        assert!(store.get_component_clients("").is_err());
        assert!(store.get_component_client_count("").is_err());
        assert!(store.is_component_shared("").is_err());
    }

    /// Exercises `Win32RegistryApi` delete commands and `RegistryStore` in-store mutations.
    fn assert_win32_registry_delete_and_store_ops() {
        assert_eq!(
            Win32RegistryApi::delete_value_command(
                RegistryRoot::LocalMachine,
                r"Software\LibScript",
                Some("Version")
            ),
            r#"reg.exe delete "HKLM\Software\LibScript" /v "Version" /f"#
        );
        assert_eq!(
            Win32RegistryApi::delete_value_command(RegistryRoot::ClassesRoot, ".txt", None),
            r#"reg.exe delete "HKCR\.txt" /ve /f"#
        );
        assert_eq!(
            Win32RegistryApi::delete_value_command(RegistryRoot::ClassesRoot, ".txt", Some("")),
            r#"reg.exe delete "HKCR\.txt" /ve /f"#
        );
        assert_eq!(
            Win32RegistryApi::delete_key_command(RegistryRoot::LocalMachine, r"Software\LibScript"),
            r#"reg.exe delete "HKLM\Software\LibScript" /va /f"#
        );

        let mut store = RegistryStore::new();
        assert_eq!(
            Win32RegistryApi::create_key_in_store(
                &mut store,
                RegistryRoot::LocalMachine,
                r"Software\LibScript"
            ),
            r"Software\LibScript"
        );
        Win32RegistryApi::set_value_in_store(
            &mut store,
            RegistryRoot::LocalMachine,
            r"Software\LibScript",
            Some("Host"),
            RegistryValue::Sz("localhost".to_string()),
        );
        assert_eq!(
            store.get_value(
                RegistryRoot::LocalMachine,
                r"Software\LibScript",
                Some("Host")
            ),
            Some(&RegistryValue::Sz("localhost".to_string()))
        );
    }

    /// Tests `Win32RegistryApi` command generation and in-store operations, and `TransactionalPosixStore::new_journaled`.
    #[test]
    fn test_win32_registry_api_and_wal_driver() {
        let wal_driver = TransactionalPosixStore::new_journaled(":memory:");
        assert_eq!(wal_driver.db_path(), Path::new(":memory:"));
        assert_eq!(
            Win32RegistryApi::create_key_command(RegistryRoot::LocalMachine, r"Software\LibScript"),
            r#"reg.exe add "HKLM\Software\LibScript" /f"#
        );

        for (root, key, name, val, expected) in [
            (
                RegistryRoot::LocalMachine,
                r"Software\LibScript",
                Some("Version"),
                RegistryValue::Sz("2.0.0".to_string()),
                r#"reg.exe add "HKLM\Software\LibScript" /v "Version" /t REG_SZ /d "2.0.0" /f"#,
            ),
            (
                RegistryRoot::CurrentUser,
                "Environment",
                Some("PATH"),
                RegistryValue::ExpandSz("%PATH%;C:\\LibScript".to_string()),
                r#"reg.exe add "HKCU\Environment" /v "PATH" /t REG_EXPAND_SZ /d "%PATH%;C:\LibScript" /f"#,
            ),
            (
                RegistryRoot::LocalMachine,
                r"Software\LibScript",
                Some("Port"),
                RegistryValue::Dword(3306),
                r#"reg.exe add "HKLM\Software\LibScript" /v "Port" /t REG_DWORD /d "3306" /f"#,
            ),
            (
                RegistryRoot::LocalMachine,
                r"Software\LibScript",
                Some("BigVal"),
                RegistryValue::Qword(10_000_000_000),
                r#"reg.exe add "HKLM\Software\LibScript" /v "BigVal" /t REG_QWORD /d "10000000000" /f"#,
            ),
            (
                RegistryRoot::LocalMachine,
                r"Software\LibScript",
                Some("BinaryData"),
                RegistryValue::Binary(vec![0xDE, 0xAD, 0xBE, 0xEF]),
                r#"reg.exe add "HKLM\Software\LibScript" /v "BinaryData" /t REG_BINARY /d "DEADBEEF" /f"#,
            ),
            (
                RegistryRoot::LocalMachine,
                r"Software\LibScript",
                Some("MultiStrings"),
                RegistryValue::MultiSz(vec!["one".to_string(), "two".to_string()]),
                r#"reg.exe add "HKLM\Software\LibScript" /v "MultiStrings" /t REG_MULTI_SZ /d "one\0two" /f"#,
            ),
            (
                RegistryRoot::ClassesRoot,
                ".txt",
                None,
                RegistryValue::Sz("txtfile".to_string()),
                r#"reg.exe add "HKCR\.txt" /ve /t REG_SZ /d "txtfile" /f"#,
            ),
            (
                RegistryRoot::ClassesRoot,
                ".txt",
                Some(""),
                RegistryValue::Sz("txtfile".to_string()),
                r#"reg.exe add "HKCR\.txt" /ve /t REG_SZ /d "txtfile" /f"#,
            ),
        ] {
            assert_eq!(
                Win32RegistryApi::set_value_command(root, key, name, &val),
                expected
            );
        }
        assert_win32_registry_delete_and_store_ops();
    }

    #[test]
    fn test_registry_root_try_from() -> Result<()> {
        crate::check_eq!(RegistryRoot::try_from(0u32)?, RegistryRoot::ClassesRoot);
        crate::check_eq!(RegistryRoot::try_from(-1i32)?, RegistryRoot::LocalMachine);
        crate::check_eq!(RegistryRoot::try_from(0i32)?, RegistryRoot::ClassesRoot);
        crate::check_eq!(RegistryRoot::try_from(1i32)?, RegistryRoot::CurrentUser);
        crate::check_eq!(RegistryRoot::try_from(2i32)?, RegistryRoot::LocalMachine);
        crate::check_eq!(RegistryRoot::try_from(3i32)?, RegistryRoot::Users);
        crate::check!(RegistryRoot::try_from(99i32).is_err());
        Ok(())
    }

    #[test]
    fn test_registry_squid_paths() -> Result<()> {
        let p1 = RegistryStore::get_machine_product_path("{01234567-89AB-CDEF-0123-456789ABCDEF}")?;
        crate::check!(p1.contains("S-1-5-18"));
        crate::check!(p1.contains("Products"));
        crate::check!(p1.contains("76543210BA98FEDC1032547698BADCFE"));

        let p2 =
            RegistryStore::get_machine_component_path("{01234567-89AB-CDEF-0123-456789ABCDEF}")?;
        crate::check!(p2.contains("S-1-5-18"));
        crate::check!(p2.contains("Components"));
        crate::check!(p2.contains("76543210BA98FEDC1032547698BADCFE"));

        let p3 = RegistryStore::get_machine_upgrade_path("{01234567-89AB-CDEF-0123-456789ABCDEF}")?;
        crate::check!(!p3.contains("S-1-5-18"));
        crate::check!(p3.contains("UpgradeCodes"));
        crate::check!(p3.contains("76543210BA98FEDC1032547698BADCFE"));

        let p4 = RegistryStore::get_user_product_path("{01234567-89AB-CDEF-0123-456789ABCDEF}")?;
        crate::check!(!p4.contains("S-1-5-18"));
        crate::check!(p4.contains("Installer\\\\Products"));
        crate::check!(p4.contains("76543210BA98FEDC1032547698BADCFE"));

        let p5 = RegistryStore::get_user_feature_path("{01234567-89AB-CDEF-0123-456789ABCDEF}")?;
        crate::check!(!p5.contains("S-1-5-18"));
        crate::check!(p5.contains("Installer\\\\Features"));
        crate::check!(p5.contains("76543210BA98FEDC1032547698BADCFE"));

        let p6 = RegistryStore::get_user_upgrade_path("{01234567-89AB-CDEF-0123-456789ABCDEF}")?;
        crate::check!(!p6.contains("S-1-5-18"));
        crate::check!(p6.contains("Installer\\\\UpgradeCodes"));
        crate::check!(p6.contains("76543210BA98FEDC1032547698BADCFE"));

        let mut posix_store = TransactionalPosixStore::default();
        crate::check_eq!(
            posix_store
                .list_values(RegistryRoot::LocalMachine, r"Software\Nonexistent")
                .len(),
            0
        );
        posix_store.set_value(
            RegistryRoot::LocalMachine,
            r"Software\TestListValues",
            Some("Val1"),
            RegistryValue::Sz("Hello".to_string()),
        );
        let listed =
            posix_store.list_values(RegistryRoot::LocalMachine, r"Software\TestListValues");
        crate::check_eq!(listed.len(), 1);
        crate::check_eq!(
            crate::error::slice_get(&listed, 0)?.0.as_deref(),
            Some("Val1")
        );

        crate::check_eq!(
            RegistryStore::apply_wow6432node_reflection(
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList",
                true,
                false,
            ),
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList"
        );
        let mut store = RegistryStore::new();
        store.set_value(
            RegistryRoot::CurrentUser,
            r"Software\OtherRoot",
            Some("K"),
            RegistryValue::Sz("V".to_string()),
        );
        store.set_value(
            RegistryRoot::LocalMachine,
            r"Software\ExactKey",
            Some("K"),
            RegistryValue::Sz("V".to_string()),
        );
        crate::check!(store
            .get_first_value_for_key(RegistryRoot::LocalMachine, r"Software\OtherRoot")
            .is_none());
        crate::check_eq!(
            store.delete_subtree(RegistryRoot::LocalMachine, r"Software\ExactKey"),
            1
        );
        Ok(())
    }
}
