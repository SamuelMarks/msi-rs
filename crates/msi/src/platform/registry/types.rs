//! Canonical Windows Registry root key and typed value definitions.
//!
//! Provides the single workspace-wide [`RegistryRoot`], [`RegistryValue`], and
//! [`RegistryValueType`] types shared across all registry backends (`NativeWin32`,
//! `OfflineRegfHive`, `WineSystemReg`, and `TransactionalPosixStore`).

use crate::error::{MsiError, Result};
use std::str::FromStr;

/// Root Registry Key: `HKEY_CLASSES_ROOT` (`0`).
pub const HKEY_CLASSES_ROOT: u32 = 0;

/// Root Registry Key: `HKEY_CURRENT_USER` (`1`).
pub const HKEY_CURRENT_USER: u32 = 1;

/// Root Registry Key: `HKEY_LOCAL_MACHINE` (`2`).
pub const HKEY_LOCAL_MACHINE: u32 = 2;

/// Root Registry Key: `HKEY_USERS` (`3`).
pub const HKEY_USERS: u32 = 3;

/// Windows Registry binary `REG_*` value type discriminants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegistryValueType {
    /// No defined value type (`REG_NONE` = `0`).
    None = 0,
    /// Null-terminated UTF-16 string (`REG_SZ` = `1`).
    Sz = 1,
    /// Null-terminated UTF-16 string with unexpanded environment variables (`REG_EXPAND_SZ` = `2`).
    ExpandSz = 2,
    /// Raw binary byte buffer (`REG_BINARY` = `3`).
    Binary = 3,
    /// 32-bit little-endian integer (`REG_DWORD` = `4`).
    Dword = 4,
    /// 32-bit big-endian integer (`REG_DWORD_BIG_ENDIAN` = `5`).
    DwordBigEndian = 5,
    /// Sequence of null-terminated UTF-16 strings terminated by a double null (`REG_MULTI_SZ` = `7`).
    MultiSz = 7,
    /// 64-bit little-endian integer (`REG_QWORD` = `11`).
    Qword = 11,
}

impl RegistryValueType {
    /// Converts a raw 32-bit `REG_*` discriminant from a `vk` or `.reg` record into a [`RegistryValueType`].
    ///
    /// # Arguments
    ///
    /// * `code` - Raw 32-bit Windows registry type code.
    ///
    /// # Returns
    ///
    /// Matching [`RegistryValueType`] variant, or [`RegistryValueType::None`] for unrecognized codes.
    #[must_use]
    pub const fn from_u32(code: u32) -> Self {
        match code {
            1 => Self::Sz,
            2 => Self::ExpandSz,
            3 => Self::Binary,
            4 => Self::Dword,
            5 => Self::DwordBigEndian,
            7 => Self::MultiSz,
            11 => Self::Qword,
            _ => Self::None,
        }
    }
}

/// Canonical typed Windows Registry value payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryValue {
    /// Null-terminated string (`REG_SZ`).
    Sz(String),
    /// String containing unexpanded environment variable references (`REG_EXPAND_SZ`).
    ExpandSz(String),
    /// Raw binary byte buffer (`REG_BINARY`).
    Binary(Vec<u8>),
    /// 32-bit unsigned integer (`REG_DWORD`).
    Dword(u32),
    /// Ordered sequence of strings (`REG_MULTI_SZ`).
    MultiSz(Vec<String>),
    /// 64-bit unsigned integer (`REG_QWORD`).
    Qword(u64),
}

impl RegistryValue {
    /// Returns the canonical Win32 `REG_*` constant name for this value variant.
    ///
    /// # Returns
    ///
    /// Static Win32 registry type name (`"REG_SZ"`, `"REG_EXPAND_SZ"`, `"REG_BINARY"`,
    /// `"REG_DWORD"`, `"REG_MULTI_SZ"`, or `"REG_QWORD"`).
    #[must_use]
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Sz(_) => "REG_SZ",
            Self::ExpandSz(_) => "REG_EXPAND_SZ",
            Self::Binary(_) => "REG_BINARY",
            Self::Dword(_) => "REG_DWORD",
            Self::MultiSz(_) => "REG_MULTI_SZ",
            Self::Qword(_) => "REG_QWORD",
        }
    }

    /// Returns the corresponding [`RegistryValueType`] discriminant for binary `regf` serialization.
    ///
    /// # Returns
    ///
    /// [`RegistryValueType`] matching this [`RegistryValue`] variant.
    #[must_use]
    pub const fn value_type(&self) -> RegistryValueType {
        match self {
            Self::Sz(_) => RegistryValueType::Sz,
            Self::ExpandSz(_) => RegistryValueType::ExpandSz,
            Self::Binary(_) => RegistryValueType::Binary,
            Self::Dword(_) => RegistryValueType::Dword,
            Self::MultiSz(_) => RegistryValueType::MultiSz,
            Self::Qword(_) => RegistryValueType::Qword,
        }
    }

    /// Serializes this value into raw little-endian Windows NT registry payload bytes.
    ///
    /// # Returns
    ///
    /// UTF-16LE NUL-terminated bytes for string/multi-string variants, little-endian integer
    /// bytes for `Dword`/`Qword`, or raw bytes for `Binary`.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Sz(s) | Self::ExpandSz(s) => {
                let mut bytes = Vec::with_capacity(s.len().saturating_add(1).saturating_mul(2));
                for unit in s.encode_utf16() {
                    bytes.extend_from_slice(&unit.to_le_bytes());
                }
                bytes.extend_from_slice(&0_u16.to_le_bytes());
                bytes
            }
            Self::Dword(val) => val.to_le_bytes().to_vec(),
            Self::Qword(val) => val.to_le_bytes().to_vec(),
            Self::MultiSz(list) => {
                let mut bytes = Vec::new();
                for s in list {
                    for unit in s.encode_utf16() {
                        bytes.extend_from_slice(&unit.to_le_bytes());
                    }
                    bytes.extend_from_slice(&0_u16.to_le_bytes());
                }
                bytes.extend_from_slice(&0_u16.to_le_bytes());
                bytes
            }
            Self::Binary(data) => data.clone(),
        }
    }

    /// Decodes raw Windows NT registry cell bytes according to `val_type`.
    ///
    /// # Arguments
    ///
    /// * `val_type` - [`RegistryValueType`] discriminant from the `vk` record.
    /// * `raw` - Raw little-endian (or `DwordBigEndian`) cell payload slice.
    ///
    /// # Returns
    ///
    /// Decoded [`RegistryValue`] (falling back to [`RegistryValue::Binary`] if integer slices are truncated).
    #[must_use]
    pub fn from_raw(val_type: RegistryValueType, raw: &[u8]) -> Self {
        match val_type {
            RegistryValueType::Sz | RegistryValueType::ExpandSz => {
                let mut units: Vec<u16> = raw
                    .chunks_exact(2)
                    .map(|c| crate::error::read_u16_le(c, 0))
                    .collect();
                while units.last() == Some(&0) {
                    units.pop();
                }
                let decoded = String::from_utf16_lossy(&units);
                if val_type == RegistryValueType::ExpandSz {
                    Self::ExpandSz(decoded)
                } else {
                    Self::Sz(decoded)
                }
            }
            RegistryValueType::Dword if raw.len() >= 4 => {
                Self::Dword(crate::error::read_u32_le(raw, 0))
            }
            RegistryValueType::DwordBigEndian if raw.len() >= 4 => {
                Self::Dword(crate::error::read_u32_be(raw, 0))
            }
            RegistryValueType::Qword if raw.len() >= 8 => {
                Self::Qword(crate::error::read_u64_le(raw, 0))
            }
            RegistryValueType::MultiSz => {
                let mut units: Vec<u16> = raw
                    .chunks_exact(2)
                    .map(|c| crate::error::read_u16_le(c, 0))
                    .collect();
                if units.last() == Some(&0) {
                    units.pop();
                }
                let list = units
                    .split(|&u| u == 0)
                    .filter(|part| !part.is_empty())
                    .map(String::from_utf16_lossy)
                    .collect();
                Self::MultiSz(list)
            }
            _ => Self::Binary(raw.to_vec()),
        }
    }
}

/// Canonical Windows Registry root hive key (`HKCR`, `HKCU`, `HKLM`, `HKU`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegistryRoot {
    /// `HKEY_CLASSES_ROOT` (`0`).
    ClassesRoot,
    /// `HKEY_CURRENT_USER` (`1`).
    CurrentUser,
    /// `HKEY_LOCAL_MACHINE` (`2`).
    LocalMachine,
    /// `HKEY_USERS` (`3`).
    Users,
}

impl RegistryRoot {
    /// Parses a [`RegistryRoot`] from its MSI `Registry.Root` unsigned index (`0..=3`).
    ///
    /// # Arguments
    ///
    /// * `root` - Unsigned MSI root index (`0` = `HKCR`, `1` = `HKCU`, `2` = `HKLM`, `3` = `HKU`).
    ///
    /// # Returns
    ///
    /// Corresponding [`RegistryRoot`] variant.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] if `root > 3`.
    pub fn from_u32(root: u32) -> Result<Self> {
        match root {
            HKEY_CLASSES_ROOT => Ok(Self::ClassesRoot),
            HKEY_CURRENT_USER => Ok(Self::CurrentUser),
            HKEY_LOCAL_MACHINE => Ok(Self::LocalMachine),
            HKEY_USERS => Ok(Self::Users),
            other => Err(MsiError::InvalidArgument {
                argument: "Registry.Root".to_string(),
                reason: format!("Unknown registry root index {other}"),
            }),
        }
    }

    /// Returns the numeric MSI root index (`0..=3`) for this [`RegistryRoot`].
    ///
    /// # Returns
    ///
    /// Unsigned root index (`0` for `ClassesRoot`, `1` for `CurrentUser`, `2` for `LocalMachine`, `3` for `Users`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        match self {
            Self::ClassesRoot => HKEY_CLASSES_ROOT,
            Self::CurrentUser => HKEY_CURRENT_USER,
            Self::LocalMachine => HKEY_LOCAL_MACHINE,
            Self::Users => HKEY_USERS,
        }
    }

    /// Returns the canonical abbreviated root key name.
    ///
    /// # Returns
    ///
    /// `"HKCR"`, `"HKCU"`, `"HKLM"`, or `"HKU"`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClassesRoot => "HKCR",
            Self::CurrentUser => "HKCU",
            Self::LocalMachine => "HKLM",
            Self::Users => "HKU",
        }
    }
}

impl TryFrom<u32> for RegistryRoot {
    type Error = MsiError;

    fn try_from(value: u32) -> Result<Self> {
        Self::from_u32(value)
    }
}

impl TryFrom<i32> for RegistryRoot {
    type Error = MsiError;

    fn try_from(value: i32) -> Result<Self> {
        match value {
            -1 | 2 => Ok(Self::LocalMachine),
            0 => Ok(Self::ClassesRoot),
            1 => Ok(Self::CurrentUser),
            3 => Ok(Self::Users),
            other => Err(MsiError::InvalidArgument {
                argument: "Registry.Root".to_string(),
                reason: format!("Unknown signed registry root index {other}"),
            }),
        }
    }
}

impl FromStr for RegistryRoot {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "HKCR" | "HKEY_CLASSES_ROOT" | "0" => Ok(Self::ClassesRoot),
            "HKCU" | "HKEY_CURRENT_USER" | "1" => Ok(Self::CurrentUser),
            "HKLM" | "HKEY_LOCAL_MACHINE" | "2" | "-1" => Ok(Self::LocalMachine),
            "HKU" | "HKEY_USERS" | "3" => Ok(Self::Users),
            other => Err(MsiError::InvalidArgument {
                argument: "Registry.Root".to_string(),
                reason: format!("Unknown registry root '{other}'"),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `RegistryRoot` numeric, signed, and string parsing conversions.
    #[test]
    fn test_registry_root_conversions() -> Result<()> {
        crate::check_eq!(RegistryRoot::try_from(0_u32)?, RegistryRoot::ClassesRoot);
        crate::check_eq!(RegistryRoot::try_from(1_u32)?, RegistryRoot::CurrentUser);
        crate::check_eq!(RegistryRoot::try_from(2_u32)?, RegistryRoot::LocalMachine);
        crate::check_eq!(RegistryRoot::try_from(3_u32)?, RegistryRoot::Users);
        crate::check!(RegistryRoot::try_from(9_u32).is_err());

        crate::check_eq!(RegistryRoot::try_from(-1_i32)?, RegistryRoot::LocalMachine);
        crate::check_eq!(RegistryRoot::try_from(0_i32)?, RegistryRoot::ClassesRoot);
        crate::check_eq!(RegistryRoot::try_from(1_i32)?, RegistryRoot::CurrentUser);
        crate::check_eq!(RegistryRoot::try_from(2_i32)?, RegistryRoot::LocalMachine);
        crate::check_eq!(RegistryRoot::try_from(3_i32)?, RegistryRoot::Users);
        crate::check!(RegistryRoot::try_from(-9_i32).is_err());

        crate::check_eq!("HKCR".parse::<RegistryRoot>()?, RegistryRoot::ClassesRoot);
        crate::check_eq!(
            "HKEY_CURRENT_USER".parse::<RegistryRoot>()?,
            RegistryRoot::CurrentUser
        );
        crate::check_eq!("-1".parse::<RegistryRoot>()?, RegistryRoot::LocalMachine);
        crate::check_eq!("HKU".parse::<RegistryRoot>()?, RegistryRoot::Users);
        crate::check!("BOGUS".parse::<RegistryRoot>().is_err());

        crate::check_eq!(RegistryRoot::ClassesRoot.as_u32(), 0);
        crate::check_eq!(RegistryRoot::CurrentUser.as_u32(), 1);
        crate::check_eq!(RegistryRoot::LocalMachine.as_u32(), 2);
        crate::check_eq!(RegistryRoot::Users.as_u32(), 3);
        crate::check_eq!(RegistryRoot::ClassesRoot.as_str(), "HKCR");
        crate::check_eq!(RegistryRoot::CurrentUser.as_str(), "HKCU");
        crate::check_eq!(RegistryRoot::LocalMachine.as_str(), "HKLM");
        crate::check_eq!(RegistryRoot::Users.as_str(), "HKU");
        crate::check_eq!(RegistryValueType::from_u32(0), RegistryValueType::None);
        crate::check_eq!(
            RegistryValueType::from_u32(5),
            RegistryValueType::DwordBigEndian
        );
        crate::check_eq!(RegistryValueType::from_u32(999), RegistryValueType::None);
        Ok(())
    }

    /// Verifies `RegistryValue` binary encoding/decoding and truncated-integer fallback arms.
    #[test]
    fn test_registry_value_binary_encoding_and_fallbacks() {
        for sample in [
            (
                RegistryValue::Sz("Alpha".to_string()),
                "REG_SZ",
                RegistryValueType::Sz,
            ),
            (
                RegistryValue::ExpandSz("%TEMP%".to_string()),
                "REG_EXPAND_SZ",
                RegistryValueType::ExpandSz,
            ),
            (
                RegistryValue::Binary(vec![1, 2, 3]),
                "REG_BINARY",
                RegistryValueType::Binary,
            ),
            (
                RegistryValue::Dword(42),
                "REG_DWORD",
                RegistryValueType::Dword,
            ),
            (
                RegistryValue::MultiSz(vec!["A".to_string(), "B".to_string()]),
                "REG_MULTI_SZ",
                RegistryValueType::MultiSz,
            ),
            (
                RegistryValue::Qword(999),
                "REG_QWORD",
                RegistryValueType::Qword,
            ),
        ] {
            let (val, expected_name, expected_type) = sample;
            assert_eq!(val.type_name(), expected_name);
            assert_eq!(val.value_type(), expected_type);
            let raw = val.to_bytes();
            assert_eq!(RegistryValue::from_raw(expected_type, &raw), val);
        }

        // Truncated integer slices fall back cleanly to Binary
        assert_eq!(
            RegistryValue::from_raw(RegistryValueType::Dword, &[1, 2]),
            RegistryValue::Binary(vec![1, 2])
        );
        assert_eq!(
            RegistryValue::from_raw(RegistryValueType::DwordBigEndian, &[1, 2]),
            RegistryValue::Binary(vec![1, 2])
        );
        assert_eq!(
            RegistryValue::from_raw(RegistryValueType::Qword, &[1, 2, 3]),
            RegistryValue::Binary(vec![1, 2, 3])
        );
        assert_eq!(
            RegistryValue::from_raw(RegistryValueType::DwordBigEndian, &[0, 0, 0, 5]),
            RegistryValue::Dword(5)
        );
        assert_eq!(
            RegistryValue::from_raw(RegistryValueType::MultiSz, &[]),
            RegistryValue::MultiSz(Vec::new())
        );
        assert_eq!(
            RegistryValue::from_raw(RegistryValueType::Sz, &[]),
            RegistryValue::Sz(String::new())
        );
    }
}
