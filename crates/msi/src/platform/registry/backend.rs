//! Unified registry backend trait and pluggable storage drivers (`NativeWin32`,
//! `OfflineRegfHive`, `WineSystemReg`, `TransactionalPosixStore`).

use crate::error::Result;
use crate::platform::hive::OfflineRegistryHive;
use crate::platform::registry::types::{RegistryRoot, RegistryValue};
use crate::platform::registry::wine_parser::WineRegHive;
use crate::platform::registry_store::{RegistryStore, TransactionalPosixStore};
use std::collections::BTreeMap;

/// Parses a textual registry root name (`"HKCR"`, `"HKCU"`, `"HKLM"`, `"HKU"` or full names)
/// into the canonical [`RegistryRoot`].
///
/// # Arguments
///
/// * `root` - Root key identifier string (`"HKCR"`, `"HKCU"`, `"HKLM"`, `"HKU"`, full `HKEY_*`, or `0..=3`).
///
/// # Returns
///
/// Parsed [`RegistryRoot`].
///
/// # Errors
///
/// Returns [`crate::MsiError::InvalidArgument`] if `root` is unrecognized.
pub fn parse_registry_root(root: &str) -> Result<RegistryRoot> {
    root.parse()
}

/// Formats a canonical [`RegistryValue`] into its string representation for string-oriented queries.
fn format_registry_value(val: &RegistryValue) -> String {
    match val {
        RegistryValue::Sz(s) | RegistryValue::ExpandSz(s) => s.clone(),
        RegistryValue::Dword(d) => d.to_string(),
        RegistryValue::Qword(q) => q.to_string(),
        RegistryValue::MultiSz(m) => m.join("\0"),
        RegistryValue::Binary(b) => String::from_utf8_lossy(b).to_string(),
    }
}

/// Unified pluggable registry backend provider trait shared by `NativeWin32`,
/// `OfflineRegfHive`, `WineSystemReg`, and `TransactionalPosixStore`.
pub trait RegistryBackend {
    /// Retrieves a strongly-typed [`RegistryValue`] from `(root, key, value_name)`.
    ///
    /// # Arguments
    ///
    /// * `root` - Canonical [`RegistryRoot`] hive.
    /// * `key` - Subkey path relative to `root`.
    /// * `value_name` - Named value (`None` or `Some("")` for the unnamed default value).
    ///
    /// # Returns
    ///
    /// Cloned [`RegistryValue`] if present, or `None`.
    fn get_typed_value(
        &self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
    ) -> Option<RegistryValue>;

    /// Writes a strongly-typed [`RegistryValue`] at `(root, key, value_name)`.
    ///
    /// # Arguments
    ///
    /// * `root` - Canonical [`RegistryRoot`] hive.
    /// * `key` - Subkey path relative to `root`.
    /// * `value_name` - Named value (`None` or `Some("")` for the unnamed default value).
    /// * `value` - Typed [`RegistryValue`] payload to store.
    fn set_typed_value(
        &mut self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
        value: RegistryValue,
    );

    /// Gets a string-rendered value from the registry.
    ///
    /// # Arguments
    ///
    /// * `root` - Textual root key name (e.g., `"HKLM"`, `"HKCU"`).
    /// * `key` - Subkey path.
    /// * `value_name` - Value name (`""` for the default unnamed value).
    ///
    /// # Returns
    ///
    /// `Ok(Some(String))` if found, or `Ok(None)` if absent.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError::InvalidArgument`] if `root` is invalid.
    fn get_value(&self, root: &str, key: &str, value_name: &str) -> Result<Option<String>> {
        let reg_root = parse_registry_root(root)?;
        let name_opt = (!value_name.is_empty()).then_some(value_name);
        Ok(self
            .get_typed_value(reg_root, key, name_opt)
            .as_ref()
            .map(format_registry_value))
    }

    /// Sets a `REG_SZ` string value in the registry.
    ///
    /// # Arguments
    ///
    /// * `root` - Textual root key name.
    /// * `key` - Subkey path.
    /// * `value_name` - Value name (`""` for the default unnamed value).
    /// * `value` - String payload.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError::InvalidArgument`] if `root` is invalid.
    fn set_value(&mut self, root: &str, key: &str, value_name: &str, value: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        let name_opt = (!value_name.is_empty()).then_some(value_name);
        self.set_typed_value(
            reg_root,
            key,
            name_opt,
            RegistryValue::Sz(value.to_string()),
        );
        Ok(())
    }

    /// Deletes a named (or default `""`) value from a registry key.
    ///
    /// # Arguments
    ///
    /// * `root` - Textual root key name.
    /// * `key` - Subkey path.
    /// * `value_name` - Value name (`""` for the default unnamed value).
    ///
    /// # Returns
    ///
    /// `Ok(())` on success.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError::InvalidArgument`] if `root` is invalid.
    fn delete_value(&mut self, root: &str, key: &str, value_name: &str) -> Result<()>;

    /// Deletes a registry key and all descendant subkeys.
    ///
    /// # Arguments
    ///
    /// * `root` - Textual root key name.
    /// * `key` - Subkey path prefix.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError::InvalidArgument`] if `root` is invalid.
    fn delete_key(&mut self, root: &str, key: &str) -> Result<()>;
}

/// Pluggable POSIX transactional registry backend wrapping [`TransactionalPosixStore`].
#[derive(Debug, Clone, Default)]
pub struct TransactionalPosixBackend {
    /// Underlying crash-safe `MSIR` binary journal store.
    pub driver: TransactionalPosixStore,
}

impl TransactionalPosixBackend {
    /// Creates a new in-memory [`TransactionalPosixBackend`].
    ///
    /// # Returns
    ///
    /// Newly initialized [`TransactionalPosixBackend`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl RegistryBackend for TransactionalPosixBackend {
    fn get_typed_value(
        &self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
    ) -> Option<RegistryValue> {
        let name_opt = value_name.filter(|s| !s.is_empty());
        self.driver.get_value(root, key, name_opt)
    }

    fn set_typed_value(
        &mut self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
        value: RegistryValue,
    ) {
        let name_opt = value_name.filter(|s| !s.is_empty());
        self.driver.set_value(root, key, name_opt, value);
    }

    fn delete_value(&mut self, root: &str, key: &str, value_name: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        let name_opt = (!value_name.is_empty()).then_some(value_name);
        self.driver.delete_value(reg_root, key, name_opt);
        Ok(())
    }

    fn delete_key(&mut self, root: &str, key: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        self.driver.delete_subtree(reg_root, key);
        Ok(())
    }
}

/// Native Win32 / cross-platform registry backend (`NativeWin32`).
#[derive(Debug, Clone, Default)]
pub struct NativeWin32Registry {
    /// Underlying hierarchical registry store.
    store: RegistryStore,
}

/// Canonical alias for the native Win32 registry backend.
pub type NativeWin32 = NativeWin32Registry;

impl NativeWin32Registry {
    /// Creates a new [`NativeWin32Registry`].
    ///
    /// # Returns
    ///
    /// Newly initialized [`NativeWin32Registry`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl RegistryBackend for NativeWin32Registry {
    fn get_typed_value(
        &self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
    ) -> Option<RegistryValue> {
        let name_opt = value_name.filter(|s| !s.is_empty());
        self.store.get_value(root, key, name_opt).cloned()
    }

    fn set_typed_value(
        &mut self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
        value: RegistryValue,
    ) {
        let name_opt = value_name.filter(|s| !s.is_empty());
        self.store.set_value(root, key, name_opt, value);
    }

    fn delete_value(&mut self, root: &str, key: &str, value_name: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        let name_opt = (!value_name.is_empty()).then_some(value_name);
        self.store.delete_value(reg_root, key, name_opt);
        Ok(())
    }

    fn delete_key(&mut self, root: &str, key: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        self.store.delete_subtree(reg_root, key);
        Ok(())
    }
}

/// Pluggable offline Windows NT binary `regf` hive backend (`OfflineRegfHive`).
#[derive(Debug, Clone, Default)]
pub struct OfflineRegfHive {
    /// Per-root [`OfflineRegistryHive`] instances keyed by `RegistryRoot::as_u32()`.
    hives: BTreeMap<u32, OfflineRegistryHive>,
}

impl OfflineRegfHive {
    /// Creates an empty [`OfflineRegfHive`] multi-root backend.
    ///
    /// # Returns
    ///
    /// Newly initialized [`OfflineRegfHive`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns an immutable reference to the [`OfflineRegistryHive`] for `root`, if initialized.
    ///
    /// # Arguments
    ///
    /// * `root` - Target [`RegistryRoot`].
    ///
    /// # Returns
    ///
    /// Optional reference to the underlying [`OfflineRegistryHive`].
    #[must_use]
    pub fn hive(&self, root: RegistryRoot) -> Option<&OfflineRegistryHive> {
        self.hives.get(&root.as_u32())
    }
}

impl RegistryBackend for OfflineRegfHive {
    fn get_typed_value(
        &self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
    ) -> Option<RegistryValue> {
        let norm_key = RegistryStore::normalize_key(key);
        let name = value_name.unwrap_or("");
        self.hives
            .get(&root.as_u32())
            .and_then(|h| h.get_value(&norm_key, name))
    }

    fn set_typed_value(
        &mut self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
        value: RegistryValue,
    ) {
        let norm_key = RegistryStore::normalize_key(key);
        let name = value_name.unwrap_or("");
        let hive = self
            .hives
            .entry(root.as_u32())
            .or_insert_with(|| OfflineRegistryHive::new(root.as_str()));
        hive.set_value(&norm_key, name, value);
    }

    fn delete_value(&mut self, root: &str, key: &str, value_name: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        let norm_key = RegistryStore::normalize_key(key);
        if let Some(hive) = self.hives.get_mut(&reg_root.as_u32()) {
            hive.delete_value(&norm_key, value_name);
        }
        Ok(())
    }

    fn delete_key(&mut self, root: &str, key: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        let norm_key = RegistryStore::normalize_key(key);
        if let Some(hive) = self.hives.get_mut(&reg_root.as_u32()) {
            hive.delete_key(&norm_key);
        }
        Ok(())
    }
}

/// Wine prefix text registry backend (`WineSystemReg` / `system.reg` & `user.reg`).
#[derive(Debug, Clone, Default)]
pub struct WinePrefixFileRegistry {
    /// Parsed Wine text hive representation.
    reg_file: WineRegHive,
}

/// Canonical alias for the Wine `system.reg` / `user.reg` text registry backend.
pub type WineSystemReg = WinePrefixFileRegistry;

impl WinePrefixFileRegistry {
    /// Creates an empty [`WinePrefixFileRegistry`].
    ///
    /// # Returns
    ///
    /// Newly initialized [`WinePrefixFileRegistry`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl RegistryBackend for WinePrefixFileRegistry {
    fn get_typed_value(
        &self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
    ) -> Option<RegistryValue> {
        let full_key = format!("{}/{}", root.as_str(), RegistryStore::normalize_key(key));
        let val_key = value_name.unwrap_or("");
        self.reg_file
            .keys
            .get(&full_key)
            .and_then(|k| k.values.get(val_key))
            .cloned()
    }

    fn set_typed_value(
        &mut self,
        root: RegistryRoot,
        key: &str,
        value_name: Option<&str>,
        value: RegistryValue,
    ) {
        let full_key = format!("{}/{}", root.as_str(), RegistryStore::normalize_key(key));
        let val_key = value_name.unwrap_or("").to_string();
        let entry = self.reg_file.keys.entry(full_key).or_default();
        entry.values.insert(val_key, value);
    }

    fn delete_value(&mut self, root: &str, key: &str, value_name: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        let full_key = format!(
            "{}/{}",
            reg_root.as_str(),
            RegistryStore::normalize_key(key)
        );
        if let Some(entry) = self.reg_file.keys.get_mut(&full_key) {
            entry.values.remove(value_name);
        }
        Ok(())
    }

    fn delete_key(&mut self, root: &str, key: &str) -> Result<()> {
        let reg_root = parse_registry_root(root)?;
        let prefix = format!(
            "{}/{}",
            reg_root.as_str(),
            RegistryStore::normalize_key(key)
        );
        let child_prefix = format!(r"{prefix}\");
        self.reg_file
            .keys
            .retain(|k, _| k != &prefix && !k.starts_with(&child_prefix));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `parse_registry_root` across short, full, numeric, and invalid root strings.
    #[test]
    fn test_parse_registry_root() -> Result<()> {
        crate::check_eq!(parse_registry_root("HKCR")?, RegistryRoot::ClassesRoot);
        crate::check_eq!(
            parse_registry_root("HKEY_CURRENT_USER")?,
            RegistryRoot::CurrentUser
        );
        crate::check_eq!(parse_registry_root("2")?, RegistryRoot::LocalMachine);
        crate::check_eq!(parse_registry_root("HKU")?, RegistryRoot::Users);
        crate::check!(parse_registry_root("INVALID_ROOT").is_err());
        Ok(())
    }

    /// Verifies `TransactionalPosixStore` and `TransactionalPosixBackend` across typed and string CRUD.
    #[test]
    fn test_transactional_posix_backend() -> Result<()> {
        let mut b = TransactionalPosixBackend::new();
        crate::check!(b.get_value("HKLM", "Path", "Val")?.is_none());
        b.set_value("HKLM", "Path", "Val", "Data")?;
        crate::check_eq!(b.get_value("HKLM", "Path", "Val")?.as_deref(), Some("Data"));

        b.set_typed_value(
            RegistryRoot::LocalMachine,
            "Path",
            Some("DwordVal"),
            RegistryValue::Dword(42),
        );
        b.set_typed_value(
            RegistryRoot::LocalMachine,
            "Path",
            Some("QwordVal"),
            RegistryValue::Qword(100),
        );
        b.set_typed_value(
            RegistryRoot::LocalMachine,
            "Path",
            Some("MultiVal"),
            RegistryValue::MultiSz(vec!["A".to_string(), "B".to_string()]),
        );
        b.set_typed_value(
            RegistryRoot::LocalMachine,
            "Path",
            Some("BinVal"),
            RegistryValue::Binary(b"bin".to_vec()),
        );
        crate::check_eq!(
            b.get_typed_value(RegistryRoot::LocalMachine, "Path", Some("DwordVal")),
            Some(RegistryValue::Dword(42))
        );
        crate::check_eq!(
            b.get_value("HKLM", "Path", "DwordVal")?.as_deref(),
            Some("42")
        );
        crate::check_eq!(
            b.get_value("HKLM", "Path", "QwordVal")?.as_deref(),
            Some("100")
        );
        crate::check_eq!(
            b.get_value("HKLM", "Path", "MultiVal")?.as_deref(),
            Some("A\0B")
        );
        crate::check_eq!(
            b.get_value("HKLM", "Path", "BinVal")?.as_deref(),
            Some("bin")
        );

        b.delete_value("HKLM", "Path", "Val")?;
        crate::check!(b.get_value("HKLM", "Path", "Val")?.is_none());
        b.delete_key("HKLM", "Path")?;
        crate::check!(b.get_value("HKLM", "Path", "DwordVal")?.is_none());
        Ok(())
    }

    /// Verifies `NativeWin32` and `OfflineRegfHive` backends across CRUD and subtree delete operations.
    #[test]
    fn test_native_and_offline_regf_backends() -> Result<()> {
        let mut native = NativeWin32::new();
        crate::check!(native.get_value("HKCU", "Path", "Val")?.is_none());
        native.set_value("HKCU", "Path", "Val", "Data")?;
        native.set_value("HKCU", r"Path\Sub", "Child", "1")?;
        native.set_value("HKCU", "Other", "Keep", "2")?;
        crate::check_eq!(
            native.get_value("HKCU", "Path", "Val")?.as_deref(),
            Some("Data")
        );
        native.delete_value("HKCU", "Path", "Val")?;
        native.delete_key("HKCU", "Path")?;
        crate::check!(native.get_value("HKCU", r"Path\Sub", "Child")?.is_none());
        crate::check_eq!(
            native.get_value("HKCU", "Other", "Keep")?.as_deref(),
            Some("2")
        );

        let mut regf = OfflineRegfHive::new();
        crate::check!(regf.hive(RegistryRoot::LocalMachine).is_none());
        regf.delete_value("HKLM", "Missing", "V")?;
        regf.delete_key("HKLM", "Missing")?;
        regf.set_value("HKLM", r"Software\Demo", "Version", "1.2.3")?;
        regf.set_value("HKLM", r"Software\Demo\Sub", "Child", "9")?;
        regf.set_value("HKLM", r"Software\Other", "Keep", "7")?;
        crate::check!(regf.hive(RegistryRoot::LocalMachine).is_some());
        crate::check_eq!(
            regf.get_value("HKLM", r"Software\Demo", "Version")?
                .as_deref(),
            Some("1.2.3")
        );
        regf.delete_value("HKLM", r"Software\Demo", "Version")?;
        crate::check!(regf
            .get_value("HKLM", r"Software\Demo", "Version")?
            .is_none());
        regf.delete_key("HKLM", r"Software\Demo")?;
        crate::check!(regf
            .get_value("HKLM", r"Software\Demo\Sub", "Child")?
            .is_none());
        crate::check_eq!(
            regf.get_value("HKLM", r"Software\Other", "Keep")?
                .as_deref(),
            Some("7")
        );
        Ok(())
    }

    /// Verifies `WineSystemReg` (`WinePrefixFileRegistry`) CRUD, subtree delete, and default `@` value handling.
    #[test]
    fn test_wine_prefix_backend() -> Result<()> {
        let mut b = WineSystemReg::new();
        crate::check!(b.get_value("HKLM", "Path", "Val")?.is_none());
        b.set_value("HKLM", "Path", "Val", "Data")?;
        b.set_value("HKLM", r"Path\Child", "SubVal", "SubData")?;
        b.set_value("HKLM", "Sibling", "Keep", "Yes")?;
        crate::check_eq!(b.get_value("HKLM", "Path", "Val")?.as_deref(), Some("Data"));

        b.set_value("HKLM", "Path", "", "DefaultData")?;
        crate::check_eq!(
            b.get_value("HKLM", "Path", "")?.as_deref(),
            Some("DefaultData")
        );
        b.delete_value("HKLM", "Path", "")?;
        crate::check!(b.get_value("HKLM", "Path", "")?.is_none());

        b.delete_value("HKLM", "Path", "Val")?;
        b.delete_value("HKLM", "NonExistentKey", "Val")?;
        b.delete_key("HKLM", "Path")?;
        crate::check!(b.get_value("HKLM", r"Path\Child", "SubVal")?.is_none());
        crate::check_eq!(
            b.get_value("HKLM", "Sibling", "Keep")?.as_deref(),
            Some("Yes")
        );
        Ok(())
    }
}
