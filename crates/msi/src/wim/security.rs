//! WIM Security Block & Self-Relative `SECURITY_DESCRIPTOR` Parsing (`[MS-WIM]` 2.4, `[MS-DTYP]` 2.4.6).
//!
//! Decodes the `SECURITYBLOCK_DISK` size table and binary Windows self-relative
//! `SECURITY_DESCRIPTOR` records (revision, owner/group `SID`s, `DACL`, and `SACL` `ACE`s)
//! into [`AclEntry`] representations compatible with [`crate::platform::permissions`].

use crate::error::{MsiError, Result};
use crate::platform::permissions::{AclAccessType, AclEntry, AclPrincipalType};

/// `SECURITY_DESCRIPTOR` control bit indicating a discretionary ACL (`DACL`) is present.
const SE_DACL_PRESENT: u16 = 0x0004;

/// `SECURITY_DESCRIPTOR` control bit indicating a system audit ACL (`SACL`) is present.
const SE_SACL_PRESENT: u16 = 0x0010;

/// Windows ACE header type for `ACCESS_ALLOWED_ACE`.
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0x00;

/// Windows ACE header type for `ACCESS_DENIED_ACE`.
const ACCESS_DENIED_ACE_TYPE: u8 = 0x01;

/// Windows ACE header type for `SYSTEM_AUDIT_ACE`.
const SYSTEM_AUDIT_ACE_TYPE: u8 = 0x02;

/// Windows generic/file access mask bits mapped to read permission.
const READ_RIGHTS_MASK: u32 = 0x1000_0000 | 0x8000_0000 | 0x0002_0000 | 0x0000_0001;

/// Windows generic/file access mask bits mapped to write permission.
const WRITE_RIGHTS_MASK: u32 = 0x1000_0000 | 0x4000_0000 | 0x0000_0002 | 0x0000_0004;

/// Windows generic/file access mask bits mapped to execute permission.
const EXECUTE_RIGHTS_MASK: u32 = 0x1000_0000 | 0x2000_0000 | 0x0000_0020;

/// Decoded self-relative Windows `SECURITY_DESCRIPTOR` (`[MS-DTYP]` Section 2.4.6).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecurityDescriptor {
    /// Binary `SECURITY_DESCRIPTOR` revision (`1` when populated).
    pub revision: u8,
    /// Self-relative control bitmask (`SE_DACL_PRESENT`, `SE_SACL_PRESENT`, `SE_SELF_RELATIVE`).
    pub control: u16,
    /// Decoded canonical owner SID string (e.g. `S-1-5-32-544`), if present.
    pub owner_sid: Option<String>,
    /// Decoded canonical primary group SID string (e.g. `S-1-5-18`), if present.
    pub group_sid: Option<String>,
    /// Discretionary ACL (`DACL`) entries mapped to [`AclEntry`].
    pub dacl: Vec<AclEntry>,
    /// System ACL (`SACL`) entries mapped to [`AclEntry`].
    pub sacl: Vec<AclEntry>,
}

impl SecurityDescriptor {
    /// Parses a binary self-relative Windows `SECURITY_DESCRIPTOR` (`[MS-DTYP]` Section 2.4.6).
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw self-relative `SECURITY_DESCRIPTOR` byte slice.
    ///
    /// # Returns
    ///
    /// Decoded [`SecurityDescriptor`] with owner/group SIDs and translated DACL/SACL entries.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimFormat`] if the 20-byte header is truncated, `revision != 1`,
    /// or any referenced SID, ACL, or ACE offset overflows `bytes`.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 20 {
            return Err(MsiError::WimFormat {
                context: "SecurityDescriptor",
                reason: format!(
                    "truncated SECURITY_DESCRIPTOR header ({} bytes, need >= 20)",
                    bytes.len()
                ),
            });
        }

        let revision = bytes.first().copied().unwrap_or_default();
        if revision != 1 {
            return Err(MsiError::WimFormat {
                context: "SecurityDescriptor",
                reason: format!("unsupported SECURITY_DESCRIPTOR revision {revision}"),
            });
        }

        let control = crate::error::read_u16_le(bytes, 2);
        let owner_pos = crate::error::read_u32_le(bytes, 4) as usize;
        let group_pos = crate::error::read_u32_le(bytes, 8) as usize;
        let audit_acl_pos = crate::error::read_u32_le(bytes, 12) as usize;
        let disc_acl_pos = crate::error::read_u32_le(bytes, 16) as usize;

        let owner_sid = if owner_pos > 0 {
            Some(parse_binary_sid(bytes, owner_pos)?)
        } else {
            None
        };

        let group_sid = if group_pos > 0 {
            Some(parse_binary_sid(bytes, group_pos)?)
        } else {
            None
        };

        let dacl = if (control & SE_DACL_PRESENT) != 0 && disc_acl_pos > 0 {
            parse_binary_acl(bytes, disc_acl_pos)?
        } else {
            Vec::new()
        };

        let sacl = if (control & SE_SACL_PRESENT) != 0 && audit_acl_pos > 0 {
            parse_binary_acl(bytes, audit_acl_pos)?
        } else {
            Vec::new()
        };

        Ok(Self {
            revision,
            control,
            owner_sid,
            group_sid,
            dacl,
            sacl,
        })
    }
}

/// Parses a binary Windows `SID` (`[MS-DTYP]` Section 2.4.2) at `offset` into `S-1-...` notation.
///
/// # Arguments
///
/// * `bytes` - Parent `SECURITY_DESCRIPTOR` or ACE slice.
/// * `offset` - Byte offset where the binary `SID` begins.
///
/// # Returns
///
/// Canonical textual SID string (e.g. `S-1-5-32-544`).
///
/// # Errors
///
/// Returns [`MsiError::WimFormat`] if the 8-byte SID header or `SubAuthority` array is
/// truncated or `Revision != 1`.
fn parse_binary_sid(bytes: &[u8], offset: usize) -> Result<String> {
    let hdr_end = offset.checked_add(8).ok_or_else(|| MsiError::WimFormat {
        context: "SID",
        reason: "SID offset arithmetic overflow".to_string(),
    })?;
    if hdr_end > bytes.len() {
        return Err(MsiError::WimFormat {
            context: "SID",
            reason: "truncated binary SID header".to_string(),
        });
    }

    let sid_rev = bytes.get(offset).copied().unwrap_or_default();
    if sid_rev != 1 {
        return Err(MsiError::WimFormat {
            context: "SID",
            reason: format!("unsupported SID revision {sid_rev}"),
        });
    }

    let sub_count = usize::from(
        bytes
            .get(offset.saturating_add(1))
            .copied()
            .unwrap_or_default(),
    );
    let subs_end = hdr_end.saturating_add(sub_count * 4);
    if subs_end > bytes.len() {
        return Err(MsiError::WimFormat {
            context: "SID",
            reason: "truncated binary SID sub-authorities".to_string(),
        });
    }

    let authority = u64::from_be_bytes([
        0,
        0,
        bytes
            .get(offset.saturating_add(2))
            .copied()
            .unwrap_or_default(),
        bytes
            .get(offset.saturating_add(3))
            .copied()
            .unwrap_or_default(),
        bytes
            .get(offset.saturating_add(4))
            .copied()
            .unwrap_or_default(),
        bytes
            .get(offset.saturating_add(5))
            .copied()
            .unwrap_or_default(),
        bytes
            .get(offset.saturating_add(6))
            .copied()
            .unwrap_or_default(),
        bytes
            .get(offset.saturating_add(7))
            .copied()
            .unwrap_or_default(),
    ]);

    let mut sid_text = format!("S-1-{authority}");
    for idx in 0..sub_count {
        let base = hdr_end.saturating_add(idx.saturating_mul(4));
        let sub = u32::from_le_bytes([
            bytes.get(base).copied().unwrap_or_default(),
            bytes
                .get(base.saturating_add(1))
                .copied()
                .unwrap_or_default(),
            bytes
                .get(base.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            bytes
                .get(base.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);
        sid_text.push('-');
        sid_text.push_str(&sub.to_string());
    }
    Ok(sid_text)
}

/// Maps a canonical Windows SID string onto a POSIX [`AclPrincipalType`] and principal name.
///
/// # Arguments
///
/// * `sid` - Canonical SID string formatted by [`parse_binary_sid`].
///
/// # Returns
///
/// Tuple of `(principal_type, principal_name)` aligned with [`crate::platform::permissions`].
fn map_sid_to_principal(sid: &str) -> (AclPrincipalType, String) {
    match sid {
        "S-1-1-0" => (AclPrincipalType::Other, String::new()),
        "S-1-5-18" | "S-1-5-32-544" => (AclPrincipalType::User, "root".to_string()),
        "S-1-5-11" | "S-1-5-32-545" => (AclPrincipalType::Group, "users".to_string()),
        s if s.ends_with("-512") || s.ends_with("-513") => (AclPrincipalType::Group, s.to_string()),
        other => (AclPrincipalType::User, other.to_string()),
    }
}

/// Parses a binary Windows `ACL` (`[MS-DTYP]` Section 2.4.5) and its `ACE` records at `offset`.
///
/// # Arguments
///
/// * `bytes` - Parent `SECURITY_DESCRIPTOR` byte slice.
/// * `offset` - Byte offset of the 8-byte `ACL` header.
///
/// # Returns
///
/// Vector of translated [`AclEntry`] structures in ACE evaluation order.
///
/// # Errors
///
/// Returns [`MsiError::WimFormat`] if the `ACL` header, `AclSize`, or any constituent `ACE`
/// record or embedded `SID` is truncated or malformed.
fn parse_binary_acl(bytes: &[u8], offset: usize) -> Result<Vec<AclEntry>> {
    let hdr_end = offset.checked_add(8).ok_or_else(|| MsiError::WimFormat {
        context: "ACL",
        reason: "ACL offset overflow".to_string(),
    })?;
    if hdr_end > bytes.len() {
        return Err(MsiError::WimFormat {
            context: "ACL",
            reason: "truncated binary ACL header".to_string(),
        });
    }

    let acl_size = usize::from(crate::error::read_u16_le(bytes, offset.saturating_add(2)));
    if acl_size < 8 || offset.saturating_add(acl_size) > bytes.len() {
        return Err(MsiError::WimFormat {
            context: "ACL",
            reason: format!("invalid binary ACL size {acl_size}"),
        });
    }
    let acl_end = offset.saturating_add(acl_size);

    let ace_count = usize::from(crate::error::read_u16_le(bytes, offset.saturating_add(4)));
    let mut entries = Vec::with_capacity(ace_count.min(acl_size.saturating_sub(8) / 8));
    let mut pos = hdr_end;

    for _ in 0..ace_count {
        if pos.saturating_add(8) > acl_end {
            return Err(MsiError::WimFormat {
                context: "ACE",
                reason: "truncated binary ACE header".to_string(),
            });
        }
        let ace_type = bytes.get(pos).copied().unwrap_or_default();
        let entry_size = usize::from(crate::error::read_u16_le(bytes, pos.saturating_add(2)));
        if entry_size < 8 || pos.saturating_add(entry_size) > acl_end {
            return Err(MsiError::WimFormat {
                context: "ACE",
                reason: format!("invalid binary ACE size {entry_size}"),
            });
        }
        let entry_end = pos.saturating_add(entry_size);
        let maybe_access = match ace_type {
            ACCESS_ALLOWED_ACE_TYPE | SYSTEM_AUDIT_ACE_TYPE => Some(AclAccessType::Allow),
            ACCESS_DENIED_ACE_TYPE => Some(AclAccessType::Deny),
            _ => None,
        };
        if let Some(access) = maybe_access {
            let mask = crate::error::read_u32_le(bytes, pos.saturating_add(4));
            let sid = parse_binary_sid(
                bytes.get(..entry_end).unwrap_or_default(),
                pos.saturating_add(8),
            )?;
            let (principal_type, principal_name) = map_sid_to_principal(&sid);
            entries.push(AclEntry {
                access,
                principal_type,
                principal_name,
                read: (mask & READ_RIGHTS_MASK) != 0,
                write: (mask & WRITE_RIGHTS_MASK) != 0,
                execute: (mask & EXECUTE_RIGHTS_MASK) != 0,
            });
        }
        pos = entry_end;
    }

    Ok(entries)
}

/// Security Data Block (`SECURITYBLOCK_DISK`, `[MS-WIM]` Section 2.4) holding Security Descriptors for files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecurityData {
    /// Total byte length of the `SECURITYBLOCK_DISK` structure.
    pub total_length: u32,
    /// Number of security descriptor entries in the table.
    pub num_entries: u32,
    /// Decoded DACL entries mapped to POSIX [`AclEntry`] representation per descriptor index.
    pub descriptors: Vec<Vec<AclEntry>>,
    /// Full decoded [`SecurityDescriptor`] records (revision, owner/group SIDs, DACL, and SACL).
    pub parsed_descriptors: Vec<SecurityDescriptor>,
}

impl SecurityData {
    /// Parses the WIM `SECURITYBLOCK_DISK` table and all embedded self-relative `SECURITY_DESCRIPTOR`s.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw binary payload byte slice starting at offset `0` of the WIM metadata resource.
    ///
    /// # Returns
    ///
    /// Parsed [`SecurityData`] instance (or empty default when `total_length == 0` or `< 8` bytes).
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimFormat`] if `total_length` exceeds `bytes.len()`, is non-zero
    /// yet smaller than the 8-byte header, declares a `num_entries` `u64` size table larger
    /// than `total_length`, or contains a truncated/invalid binary `SECURITY_DESCRIPTOR`.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 8 {
            return Ok(Self::default());
        }

        let total_length = crate::error::read_u32_le(bytes, 0);
        let num_entries = crate::error::read_u32_le(bytes, 4);

        if total_length == 0 {
            if num_entries != 0 {
                return Err(MsiError::WimFormat {
                    context: "SecurityData",
                    reason: "zero total_length with non-zero num_entries".to_string(),
                });
            }
            return Ok(Self::default());
        }

        let total_usize = total_length as usize;
        if total_usize < 8 || total_usize > bytes.len() {
            return Err(MsiError::WimFormat {
                context: "SecurityData",
                reason: format!(
                    "invalid or truncated SecurityData total_length {total_length} (buffer {} bytes)",
                    bytes.len()
                ),
            });
        }

        let count = num_entries as usize;
        let sizes_bytes = count.saturating_mul(8);
        if sizes_bytes > total_usize.saturating_sub(8) {
            return Err(MsiError::WimFormat {
                context: "SecurityData",
                reason: format!(
                    "SecurityData num_entries ({num_entries}) exceeds block capacity ({total_length} bytes)"
                ),
            });
        }

        let mut sizes = Vec::with_capacity(count);
        for idx in 0..count {
            let off = idx.saturating_mul(8).saturating_add(8);
            let raw_sd_size = crate::error::read_u64_le(bytes, off);
            let sd_size = usize::try_from(raw_sd_size).unwrap_or(usize::MAX);
            sizes.push(sd_size);
        }

        let mut data_pos = sizes_bytes.saturating_add(8);
        let mut descriptors = Vec::with_capacity(count);
        let mut parsed_descriptors = Vec::with_capacity(count);

        for sd_size in sizes {
            let sd_end = data_pos.saturating_add(sd_size);
            if sd_end > total_usize {
                return Err(MsiError::WimFormat {
                    context: "SecurityData",
                    reason: format!(
                        "SecurityDescriptor length {sd_size} overflows SecurityData total_length {total_length}"
                    ),
                });
            }
            if sd_size == 0 {
                descriptors.push(Vec::new());
                parsed_descriptors.push(SecurityDescriptor::default());
            } else {
                let parsed =
                    SecurityDescriptor::parse(bytes.get(data_pos..sd_end).unwrap_or_default())?;
                descriptors.push(parsed.dacl.clone());
                parsed_descriptors.push(parsed);
            }
            data_pos = sd_end;
        }

        Ok(Self {
            total_length,
            num_entries,
            descriptors,
            parsed_descriptors,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encodes a binary Windows `SID` (`Revision = 1`, big-endian `authority`, LE `subs`).
    fn build_sid(authority: u64, subs: &[u32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(subs.len().saturating_mul(4).saturating_add(8));
        out.push(1);
        out.push(u8::try_from(subs.len()).unwrap_or(0));
        let auth_be = authority.to_be_bytes();
        out.extend_from_slice(&auth_be[2..8]);
        for &sub in subs {
            out.extend_from_slice(&sub.to_le_bytes());
        }
        out
    }

    /// Encodes a binary Windows `ACE` (`type`, `mask`, `sid`).
    fn build_ace(ace_type: u8, mask: u32, sid: &[u8]) -> Vec<u8> {
        let ace_len = u16::try_from(sid.len().saturating_add(8)).unwrap_or(8);
        let mut out = Vec::with_capacity(usize::from(ace_len));
        out.push(ace_type);
        out.push(0);
        out.extend_from_slice(&ace_len.to_le_bytes());
        out.extend_from_slice(&mask.to_le_bytes());
        out.extend_from_slice(sid);
        out
    }

    /// Encodes a binary Windows `ACL` wrapping `aces`.
    fn build_acl(aces: &[Vec<u8>]) -> Vec<u8> {
        let body_len: usize = aces.iter().map(Vec::len).sum();
        let acl_size = u16::try_from(body_len.saturating_add(8)).unwrap_or(8);
        let ace_count = u16::try_from(aces.len()).unwrap_or(0);
        let mut out = Vec::with_capacity(usize::from(acl_size));
        out.push(2);
        out.push(0);
        out.extend_from_slice(&acl_size.to_le_bytes());
        out.extend_from_slice(&ace_count.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        for ace in aces {
            out.extend_from_slice(ace);
        }
        out
    }

    /// Verifies `SecurityData` and self-relative `SECURITY_DESCRIPTOR` parsing across SIDs, DACLs, SACLs, and permissions.
    #[test]
    fn test_security_data_and_descriptor_parsing() -> Result<()> {
        let sid_admin = build_sid(5, &[32, 544]);
        let sid_sys = build_sid(5, &[18]);
        let sid_users = build_sid(5, &[32, 545]);
        let sid_auth = build_sid(5, &[11]);
        let sid_world = build_sid(1, &[0]);
        let sid_dom_grp = build_sid(5, &[21, 100, 512]);
        let sid_dom_usr = build_sid(5, &[21, 100, 1001]);
        let sid_dom_513 = build_sid(5, &[21, 100, 513]);

        let dacl = build_acl(&[
            build_ace(ACCESS_ALLOWED_ACE_TYPE, 0x1000_0000, &sid_admin),
            build_ace(ACCESS_ALLOWED_ACE_TYPE, 0x0000_0020, &sid_sys),
            build_ace(ACCESS_DENIED_ACE_TYPE, 0x0000_0002, &sid_world),
            build_ace(ACCESS_ALLOWED_ACE_TYPE, 0x8000_0000, &sid_users),
            build_ace(ACCESS_ALLOWED_ACE_TYPE, 0x0000_0000, &sid_auth),
            build_ace(ACCESS_ALLOWED_ACE_TYPE, 0x0000_0000, &sid_dom_grp),
            build_ace(0x09, 0x1000_0000, &sid_dom_usr),
        ]);
        let sacl = build_acl(&[
            build_ace(SYSTEM_AUDIT_ACE_TYPE, 0x0000_0001, &sid_dom_usr),
            build_ace(SYSTEM_AUDIT_ACE_TYPE, 0x4000_0000, &sid_dom_513),
        ]);

        let owner_off = 20u32;
        let group_off = owner_off + u32::try_from(sid_admin.len()).unwrap_or(0);
        let sacl_off = group_off + u32::try_from(sid_users.len()).unwrap_or(0);
        let dacl_off = sacl_off + u32::try_from(sacl.len()).unwrap_or(0);

        let mut sd_bytes = Vec::new();
        sd_bytes.push(1);
        sd_bytes.push(0);
        sd_bytes.extend_from_slice(&(0x8000u16 | SE_DACL_PRESENT | SE_SACL_PRESENT).to_le_bytes());
        sd_bytes.extend_from_slice(&owner_off.to_le_bytes());
        sd_bytes.extend_from_slice(&group_off.to_le_bytes());
        sd_bytes.extend_from_slice(&sacl_off.to_le_bytes());
        sd_bytes.extend_from_slice(&dacl_off.to_le_bytes());
        sd_bytes.extend_from_slice(&sid_admin);
        sd_bytes.extend_from_slice(&sid_users);
        sd_bytes.extend_from_slice(&sacl);
        sd_bytes.extend_from_slice(&dacl);

        let mut empty_sd = vec![0u8; 20];
        crate::error::slice_set(empty_sd.as_mut(), 0, 1);

        let total_len = u32::try_from(8 + 3 * 8 + sd_bytes.len() + empty_sd.len()).unwrap_or(0);
        let mut block = Vec::new();
        block.extend_from_slice(&total_len.to_le_bytes());
        block.extend_from_slice(&3u32.to_le_bytes());
        block.extend_from_slice(&(sd_bytes.len() as u64).to_le_bytes());
        block.extend_from_slice(&0u64.to_le_bytes());
        block.extend_from_slice(&(empty_sd.len() as u64).to_le_bytes());
        block.extend_from_slice(&sd_bytes);
        block.extend_from_slice(&empty_sd);

        let sec = SecurityData::parse(&block)?;
        crate::check_eq!(sec.num_entries, 3);
        crate::check_eq!(sec.descriptors.len(), 3);
        crate::check_eq!(
            crate::error::slice_get(&sec.parsed_descriptors, 0)?
                .owner_sid
                .as_deref(),
            Some("S-1-5-32-544")
        );
        crate::check_eq!(
            crate::error::slice_get(&sec.parsed_descriptors, 0)?
                .group_sid
                .as_deref(),
            Some("S-1-5-32-545")
        );
        let d0 = crate::error::slice_get(&sec.descriptors, 0)?;
        crate::check_eq!(d0.len(), 6);
        let ace0 = crate::error::slice_get(d0, 0)?;
        crate::check_eq!(ace0.principal_name, "root");
        crate::check!(ace0.read);
        crate::check!(ace0.write);
        crate::check!(ace0.execute);
        let ace2 = crate::error::slice_get(d0, 2)?;
        crate::check_eq!(ace2.access, AclAccessType::Deny);
        crate::check_eq!(ace2.principal_type, AclPrincipalType::Other);
        crate::check_eq!(
            crate::error::slice_get(&sec.parsed_descriptors, 0)?
                .sacl
                .len(),
            2
        );
        crate::check_eq!(crate::error::slice_get(&sec.descriptors, 1)?.len(), 0);
        crate::check_eq!(
            crate::error::slice_get(&sec.parsed_descriptors, 2)?.owner_sid,
            None
        );
        crate::check_eq!(
            crate::error::slice_get(&sec.parsed_descriptors, 2)?.group_sid,
            None
        );
        Ok(())
    }

    /// Verifies all `SecurityData`, `SecurityDescriptor`, `SID`, `ACL`, and `ACE` error/DoS branches.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if zero-offset or empty descriptor fixtures fail to parse.
    #[test]
    fn test_security_data_error_and_dos_branches() -> Result<()> {
        crate::check_eq!(SecurityData::parse(&[0u8; 4])?, SecurityData::default());
        crate::check_eq!(SecurityData::parse(&[0u8; 8])?, SecurityData::default());
        crate::check!(SecurityData::parse(&[0, 0, 0, 0, 1, 0, 0, 0]).is_err());
        crate::check!(SecurityData::parse(&[4, 0, 0, 0, 0, 0, 0, 0]).is_err());
        crate::check!(SecurityData::parse(&[32, 0, 0, 0, 0, 0, 0, 0]).is_err());

        let mut oom_bomb = [0u8; 8];
        oom_bomb[0..4].copy_from_slice(&8u32.to_le_bytes());
        oom_bomb[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        crate::check!(SecurityData::parse(&oom_bomb).is_err());

        let mut overflow_entry = Vec::new();
        overflow_entry.extend_from_slice(&16u32.to_le_bytes());
        overflow_entry.extend_from_slice(&1u32.to_le_bytes());
        overflow_entry.extend_from_slice(&99u64.to_le_bytes());
        crate::check!(SecurityData::parse(&overflow_entry).is_err());

        crate::check!(SecurityDescriptor::parse(&[1; 10]).is_err());
        let mut bad_rev = [0u8; 20];
        bad_rev[0] = 2;
        crate::check!(SecurityDescriptor::parse(&bad_rev).is_err());

        let mut present_zero_off = [0u8; 20];
        present_zero_off[0] = 1;
        present_zero_off[2..4].copy_from_slice(&(SE_DACL_PRESENT | SE_SACL_PRESENT).to_le_bytes());
        let parsed_zero = SecurityDescriptor::parse(&present_zero_off)?;
        crate::check_eq!(parsed_zero.dacl.len(), 0);
        crate::check_eq!(parsed_zero.sacl.len(), 0);

        let mut bad_owner_sd = [0u8; 20];
        bad_owner_sd[0] = 1;
        bad_owner_sd[4..8].copy_from_slice(&99u32.to_le_bytes());
        crate::check!(SecurityDescriptor::parse(&bad_owner_sd).is_err());

        let mut bad_group_sd = [0u8; 20];
        bad_group_sd[0] = 1;
        bad_group_sd[8..12].copy_from_slice(&99u32.to_le_bytes());
        crate::check!(SecurityDescriptor::parse(&bad_group_sd).is_err());

        let mut trunc_disc_sd = [0u8; 20];
        trunc_disc_sd[0] = 1;
        trunc_disc_sd[2..4].copy_from_slice(&SE_DACL_PRESENT.to_le_bytes());
        trunc_disc_sd[16..20].copy_from_slice(&99u32.to_le_bytes());
        crate::check!(SecurityDescriptor::parse(&trunc_disc_sd).is_err());

        let mut trunc_audit_sd = [0u8; 20];
        trunc_audit_sd[0] = 1;
        trunc_audit_sd[2..4].copy_from_slice(&SE_SACL_PRESENT.to_le_bytes());
        trunc_audit_sd[12..16].copy_from_slice(&99u32.to_le_bytes());
        crate::check!(SecurityDescriptor::parse(&trunc_audit_sd).is_err());

        crate::check!(parse_binary_sid(&[1, 0], 0).is_err());
        crate::check!(parse_binary_sid(&[2, 0, 0, 0, 0, 0, 0, 0], 0).is_err());
        crate::check!(parse_binary_sid(&[1, 3, 0, 0, 0, 0, 0, 5], 0).is_err());
        crate::check!(parse_binary_sid(&[1; 8], usize::MAX).is_err());

        crate::check!(parse_binary_acl(&[2, 0, 8, 0], 0).is_err());
        crate::check!(parse_binary_acl(&[2, 0, 8, 0, 0, 0, 0, 0], usize::MAX).is_err());
        crate::check!(parse_binary_acl(&[2, 0, 4, 0, 0, 0, 0, 0], 0).is_err());
        crate::check!(parse_binary_acl(&[2, 0, 32, 0, 0, 0, 0, 0], 0).is_err());
        crate::check!(parse_binary_acl(&[2, 0, 12, 0, 1, 0, 0, 0, 0, 0, 0, 0], 0).is_err());
        crate::check!(
            parse_binary_acl(&[2, 0, 16, 0, 1, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0], 0).is_err()
        );
        crate::check!(
            parse_binary_acl(&[2, 0, 16, 0, 1, 0, 0, 0, 0, 0, 24, 0, 0, 0, 0, 0], 0).is_err()
        );
        crate::check!(
            parse_binary_acl(&[2, 0, 16, 0, 1, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0], 0).is_err()
        );
        Ok(())
    }
}
