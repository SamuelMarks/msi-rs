//! Direct parser and serializer for Wine's text-based registry format.
//!
//! Parses and serializes `WINE REGISTRY Version 2` files (`system.reg`, `user.reg`,
//! `userdef.reg`) directly using the workspace-wide canonical [`RegistryValue`] model.

use crate::error::{MsiError, Result};
use crate::platform::registry::types::{RegistryValue, RegistryValueType};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

/// Compatibility alias mapping Wine registry values to the canonical [`RegistryValue`].
pub type WineRegValue = RegistryValue;

/// A parsed Wine registry key containing canonical [`RegistryValue`] entries and its timestamp.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WineRegKey {
    /// Unix modification timestamp recorded in the `[KeyPath] <timestamp>` header.
    pub timestamp: u64,
    /// Values contained within this key (`""` represents the unnamed `@` default value).
    pub values: BTreeMap<String, RegistryValue>,
}

/// Decodes a comma-separated hex byte payload (`"01,02,ff"`) into raw bytes.
fn decode_hex_csv(csv: &str) -> Vec<u8> {
    csv.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .filter_map(|part| u8::from_str_radix(part, 16).ok())
        .collect()
}

/// Encodes raw bytes as comma-separated lowercase hex pairs (`"01,02,ff"`).
fn encode_hex_csv(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(3));
    for (idx, byte) in bytes.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        std::hint::black_box(write!(out, "{byte:02x}").is_ok());
    }
    out
}

/// Parses a single right-hand-side Wine `.reg` value expression into a [`RegistryValue`].
fn parse_wine_rhs(rhs: &str) -> RegistryValue {
    if let Some(inner) = rhs.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return RegistryValue::Sz(inner.to_string());
    }
    if let Some(v_hex) = rhs.strip_prefix("dword:") {
        return RegistryValue::Dword(u32::from_str_radix(v_hex, 16).unwrap_or(0));
    }
    if let Some(rest) = rhs.strip_prefix("hex(") {
        return rest.split_once("):").map_or_else(
            || RegistryValue::Binary(Vec::new()),
            |(type_hex, csv)| {
                let code = u32::from_str_radix(type_hex, 16).unwrap_or(3);
                let raw = decode_hex_csv(csv);
                RegistryValue::from_raw(RegistryValueType::from_u32(code), &raw)
            },
        );
    }
    rhs.strip_prefix("hex:").map_or_else(
        || RegistryValue::Binary(Vec::new()),
        |csv| RegistryValue::Binary(decode_hex_csv(csv)),
    )
}

/// Represents an entire Wine registry hive file (e.g. `system.reg` or `user.reg`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WineRegHive {
    /// Ordered map of registry key paths to [`WineRegKey`] records.
    pub keys: BTreeMap<String, WineRegKey>,
}

impl WineRegHive {
    /// Creates a new, empty [`WineRegHive`].
    ///
    /// # Returns
    ///
    /// Empty [`WineRegHive`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses a Wine registry file on disk into a [`WineRegHive`].
    ///
    /// # Arguments
    ///
    /// * `path` - Filesystem path to the `.reg` file.
    ///
    /// # Returns
    ///
    /// Parsed [`WineRegHive`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if opening or reading fails, or [`MsiError::InvalidArgument`]
    /// if the `WINE REGISTRY Version 2` header is missing.
    pub fn parse_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let file = File::open(path)?;
        let reader = BufReader::new(file);
        Self::parse_reader(reader)
    }

    /// Parses a Wine registry hive from any buffered reader.
    ///
    /// # Arguments
    ///
    /// * `reader` - Buffered character stream containing `WINE REGISTRY Version 2` text.
    ///
    /// # Returns
    ///
    /// Parsed [`WineRegHive`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] on stream read errors or [`MsiError::InvalidArgument`] if the
    /// header line is absent or malformed.
    pub fn parse_reader<R: BufRead>(reader: R) -> Result<Self> {
        let mut lines = reader.lines();

        if let Some(header_res) = lines.next() {
            let header = header_res?;
            if header != "WINE REGISTRY Version 2" {
                return Err(MsiError::InvalidArgument {
                    argument: "file".into(),
                    reason: "Missing WINE REGISTRY Version 2 header".into(),
                });
            }
        } else {
            return Err(MsiError::InvalidArgument {
                argument: "file".into(),
                reason: "Empty registry file".into(),
            });
        }

        let mut hive = Self::new();
        let mut current_key = String::new();

        for line_res in lines {
            let line = line_res?;
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(';') {
                continue;
            }

            if let Some(after_open) = trimmed.strip_prefix('[') {
                let (name, ts) = if let Some((k_part, rest)) = after_open.split_once(']') {
                    let parsed_ts = rest.trim().parse::<u64>().unwrap_or(0);
                    (k_part.to_string(), parsed_ts)
                } else {
                    (
                        after_open[..after_open.len().saturating_sub(1)].to_string(),
                        0,
                    )
                };
                current_key.clone_from(&name);
                hive.keys.insert(
                    name,
                    WineRegKey {
                        timestamp: ts,
                        values: BTreeMap::new(),
                    },
                );
            } else if !current_key.is_empty() {
                if let Some((k, v)) = trimmed.split_once('=') {
                    let key_str = k
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .map_or_else(
                            || {
                                if k == "@" {
                                    String::new()
                                } else {
                                    k.to_string()
                                }
                            },
                            str::to_string,
                        );
                    let val = parse_wine_rhs(v);
                    hive.keys
                        .entry(current_key.clone())
                        .or_default()
                        .values
                        .insert(key_str, val);
                }
            }
        }

        Ok(hive)
    }

    /// Serializes this [`WineRegHive`] into `WINE REGISTRY Version 2` text format.
    ///
    /// # Arguments
    ///
    /// * `writer` - Output byte stream receiving serialized `.reg` lines.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all keys and values are flushed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if writing or flushing `writer` fails.
    pub fn serialize<W: Write>(&self, writer: &mut W) -> Result<()> {
        let mut buf = BufWriter::new(writer);
        writeln!(buf, "WINE REGISTRY Version 2")?;
        writeln!(buf, r";; All keys relative to \Machine")?;
        writeln!(buf)?;

        for (k_name, k) in &self.keys {
            if k.timestamp > 0 {
                writeln!(buf, "[{k_name}] {}", k.timestamp)?;
            } else {
                writeln!(buf, "[{k_name}]")?;
            }

            for (v_name, v) in &k.values {
                let v_name_enc = if v_name.is_empty() {
                    "@".to_string()
                } else {
                    format!(r#""{v_name}""#)
                };

                match v {
                    RegistryValue::Sz(s) => writeln!(buf, r#"{v_name_enc}="{s}""#)?,
                    RegistryValue::Dword(d) => writeln!(buf, "{v_name_enc}=dword:{d:08x}")?,
                    RegistryValue::Binary(b) => {
                        writeln!(buf, "{v_name_enc}=hex:{}", encode_hex_csv(b))?;
                    }
                    other => {
                        let code = other.value_type() as u32;
                        let hex = encode_hex_csv(&other.to_bytes());
                        writeln!(buf, "{v_name_enc}=hex({code:x}):{hex}")?;
                    }
                }
            }
            writeln!(buf)?;
        }

        buf.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tempfile::NamedTempFile;

    /// Verifies empty input rejection in `WineRegHive::parse_reader`.
    #[test]
    fn test_parse_empty() {
        let res = WineRegHive::parse_reader(Cursor::new(""));
        assert!(res.is_err());
    }

    /// Verifies invalid header version rejection in `WineRegHive::parse_reader`.
    #[test]
    fn test_parse_invalid_header() {
        let res = WineRegHive::parse_reader(Cursor::new(
            "WINE REGISTRY Version 1
",
        ));
        assert!(res.is_err());
    }

    /// Verifies header-only `.reg` files parse into an empty `WineRegHive`.
    #[test]
    fn test_parse_valid_header() -> Result<()> {
        let res = WineRegHive::parse_reader(Cursor::new(
            "WINE REGISTRY Version 2
",
        ))?;
        crate::check!(res.keys.is_empty());
        Ok(())
    }

    /// Verifies `WineRegHive::parse_file` on valid and missing files.
    #[test]
    fn test_parse_file() -> Result<()> {
        let mut file = NamedTempFile::new()?;
        writeln!(file, "WINE REGISTRY Version 2")?;
        let hive = WineRegHive::parse_file(file.path())?;
        crate::check!(hive.keys.is_empty());

        let res = WineRegHive::parse_file(Path::new("/does/not/exist/registry"));
        crate::check!(res.is_err());
        Ok(())
    }

    /// Verifies round-trip serialization across `Sz`, `ExpandSz`, `MultiSz`, `Dword`, `Qword`, and `Binary`.
    #[test]
    fn test_parse_and_serialize_roundtrip() -> Result<()> {
        let mut orig = WineRegHive::new();
        let mut key = WineRegKey {
            timestamp: 1_234_567,
            values: BTreeMap::new(),
        };
        key.values
            .insert(String::new(), RegistryValue::Sz("Default".to_string()));
        key.values
            .insert("Test".to_string(), RegistryValue::Sz("Value".to_string()));
        key.values
            .insert("Num".to_string(), RegistryValue::Dword(10));
        key.values.insert(
            "Exp".to_string(),
            RegistryValue::ExpandSz("%PATH%".to_string()),
        );
        key.values.insert(
            "Multi".to_string(),
            RegistryValue::MultiSz(vec!["A".to_string(), "B".to_string()]),
        );
        key.values.insert(
            "Qw".to_string(),
            RegistryValue::Qword(0x1122_3344_5566_7788),
        );
        key.values
            .insert("Bin".to_string(), RegistryValue::Binary(vec![1, 2, 0xFF]));
        orig.keys.insert(r"Software\Acme".to_string(), key);

        let mut out = Vec::new();
        orig.serialize(&mut out)?;
        let reparsed = WineRegHive::parse_reader(Cursor::new(&out))?;
        crate::check_eq!(reparsed, orig);
        Ok(())
    }

    /// Verifies malformed lines, comments, unquoted names, and fallback branches in `parse_reader`.
    #[test]
    fn test_parse_various_keys_and_values() -> Result<()> {
        let content = r#"WINE REGISTRY Version 2

; comment
"BeforeAnyKey"="123"
[NoTimestamp]
@="DefaultValue"
"MissingQuote=String
BareKey="UnclosedRhs
"DwordInvalid"=dword:invalid
"HexData"=hex:01,02,zz
"BrokenHexTyped"=hex(3
[UnclosedKey
[Key] 123
"Another"="Value"
NoEqualsHere
@=unknown_rhs
[BadTs] not_a_number
"#;

        let hive = WineRegHive::parse_reader(Cursor::new(content))?;
        let key1 = crate::error::btree_get(&hive.keys, "NoTimestamp")?;
        crate::check_eq!(key1.timestamp, 0);
        crate::check_eq!(
            key1.values.get(""),
            Some(&RegistryValue::Sz("DefaultValue".to_string()))
        );
        crate::check_eq!(
            key1.values.get("DwordInvalid"),
            Some(&RegistryValue::Dword(0))
        );
        crate::check_eq!(
            key1.values.get("HexData"),
            Some(&RegistryValue::Binary(vec![1, 2]))
        );
        crate::check_eq!(
            key1.values.get("BrokenHexTyped"),
            Some(&RegistryValue::Binary(Vec::new()))
        );
        crate::check!(hive.keys.contains_key("UnclosedKe"));
        crate::check_eq!(crate::error::btree_get(&hive.keys, "Key")?.timestamp, 123);
        crate::check_eq!(
            crate::error::btree_get(&hive.keys, "Key")?.values.get(""),
            Some(&RegistryValue::Binary(Vec::new()))
        );
        crate::check_eq!(crate::error::btree_get(&hive.keys, "BadTs")?.timestamp, 0);

        let mut out = Vec::new();
        hive.serialize(&mut out)?;
        let serialized = String::from_utf8_lossy(&out);
        crate::check!(serialized.contains("[NoTimestamp]"));
        crate::check!(serialized.contains(r#"@="DefaultValue""#));
        Ok(())
    }

    /// Mock reader/writer returning `ErrorKind::BrokenPipe` to exercise I/O `?` branches.
    struct FailStream {
        /// Bytes emitted before failing on read/write.
        prefix: &'static [u8],
        /// Offset consumed so far.
        pos: usize,
        /// Byte budget allowed on writes before failing.
        write_budget: usize,
    }

    impl std::io::Read for FailStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.pos < self.prefix.len() {
                let n = buf.len().min(self.prefix.len().saturating_sub(self.pos));
                crate::error::slice_copy(
                    &mut *buf,
                    ..n,
                    self.prefix
                        .get(self.pos..self.pos.saturating_add(n))
                        .unwrap_or_default(),
                );
                self.pos = self.pos.saturating_add(n);
                Ok(n)
            } else {
                Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "boom"))
            }
        }
    }

    impl Write for FailStream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.write_budget >= buf.len() {
                self.write_budget = self.write_budget.saturating_sub(buf.len());
                Ok(buf.len())
            } else {
                Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "boom"))
            }
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "boom"))
        }
    }

    /// Verifies `parse_reader` and `serialize` propagate underlying stream read/write/flush errors.
    #[test]
    fn test_parse_and_serialize_io_errors() {
        assert!(WineRegHive::parse_reader(BufReader::new(FailStream {
            prefix: b"",
            pos: 0,
            write_budget: 0,
        }))
        .is_err());
        assert!(WineRegHive::parse_reader(BufReader::new(FailStream {
            prefix: b"WINE REGISTRY Version 2\n",
            pos: 0,
            write_budget: 0,
        }))
        .is_err());

        let mut hive = WineRegHive::new();
        let mut key = WineRegKey {
            timestamp: 1,
            values: BTreeMap::new(),
        };
        key.values
            .insert("S".to_string(), RegistryValue::Sz("V".to_string()));
        key.values.insert("D".to_string(), RegistryValue::Dword(1));
        key.values
            .insert("B".to_string(), RegistryValue::Binary(vec![1]));
        key.values.insert("Q".to_string(), RegistryValue::Qword(2));
        hive.keys.insert("K1".to_string(), key);
        hive.keys.insert("K2".to_string(), WineRegKey::default());

        for budget in [0, 10, 26, 40, 55, 70, 85, 110, 4096] {
            assert!(hive
                .serialize(&mut FailStream {
                    prefix: b"",
                    pos: 0,
                    write_budget: budget,
                })
                .is_err());
        }
    }
}
