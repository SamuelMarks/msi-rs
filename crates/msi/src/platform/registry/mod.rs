//! Unified Registry Data Model & Pluggable Backend Providers.
//!
//! Exposes the single canonical [`RegistryRoot`] (`ClassesRoot`, `CurrentUser`, `LocalMachine`,
//! `Users`), [`RegistryValue`] (`Sz`, `ExpandSz`, `Binary`, `Dword`, `MultiSz`, `Qword`),
//! [`RegistryValueType`], and the four pluggable [`RegistryBackend`] drivers:
//! - [`NativeWin32`] (`NativeWin32Registry`)
//! - [`OfflineRegfHive`]
//! - [`WineSystemReg`] (`WinePrefixFileRegistry`)
//! - [`TransactionalPosixStore`] / [`TransactionalPosixBackend`]

pub mod backend;
pub mod types;
pub mod wine_parser;
pub mod wine_prefix;

pub use crate::platform::registry_store::{RegistryStore, TransactionalPosixStore};
pub use backend::{
    parse_registry_root, NativeWin32, NativeWin32Registry, OfflineRegfHive, RegistryBackend,
    TransactionalPosixBackend, WinePrefixFileRegistry, WineSystemReg,
};
pub use types::{
    RegistryRoot, RegistryValue, RegistryValueType, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, HKEY_USERS,
};
