//! Pure-Rust strongly-typed bitmask newtypes for Windows Installer database and runtime flags.
//!
//! Replaces raw integer bitmasks (`i16`, `u16`, `i32`, `u32`) with zero-dependency
//! `#[repr(transparent)]` const bitflag structs providing named constants, bitwise
//! operators, human-readable `Display` formatting, and active-flag iteration.

use std::fmt;
use std::ops::{BitAnd, BitOr, BitOrAssign};

/// Iterator yielding `(bit_mask, flag_name)` pairs for all active named flags in a bitmask.
#[derive(Debug, Clone)]
pub struct BitflagNamesIter<'a> {
    ///Unsigned 64-bit representation of the active bitmask.
    bits: u64,
    /// Remaining `(flag_mask, flag_name)` entries from the type's static flag table.
    entries: std::slice::Iter<'a, (u64, &'static str)>,
}

impl Iterator for BitflagNamesIter<'_> {
    type Item = (u64, &'static str);

    fn next(&mut self) -> Option<Self::Item> {
        for &(mask, name) in self.entries.by_ref() {
            if mask != 0 && (self.bits & mask) == mask {
                return Some((mask, name));
            }
        }
        None
    }
}

/// Shared human-readable `Display` formatter for bitmask newtypes.
fn format_bitflags(
    bits: u64,
    flags: &[(u64, &'static str)],
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    if bits == 0 {
        return f.write_str("0x0");
    }
    let mut wrote_any = false;
    let mut covered = 0u64;
    for &(mask, name) in flags {
        if mask != 0 && (bits & mask) == mask {
            if wrote_any {
                f.write_str(" | ")?;
            }
            f.write_str(name)?;
            wrote_any = true;
            covered |= mask;
        }
    }
    let remainder = bits & !covered;
    if remainder != 0 {
        if wrote_any {
            f.write_str(" | ")?;
        }
        write!(f, "0x{remainder:X}")?;
    }
    Ok(())
}

/// Generates a `#[repr(transparent)]` pure-Rust bitflags newtype over `$raw`.
macro_rules! define_msi_bitflags {
    (
        $(#[$meta:meta])*
        pub struct $name:ident($raw:ty, $unsigned:ty) {
            $(
                $(#[$cmeta:meta])*
                const $cname:ident = $cval:expr;
            )*
        }
    ) => {
        $(#[$meta])*
        #[repr(transparent)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
        pub struct $name(pub $raw);

        impl $name {
            /// Empty bitmask with zero flags set (`0`).
            pub const EMPTY: Self = Self(0);

            $(
                $(#[$cmeta])*
                pub const $cname: Self = Self($cval);
            )*

            /// Static lookup table of `(mask, name)` pairs for formatting and iteration.
            const NAMED_FLAGS: &'static [(u64, &'static str)] = &[
                $(
                    (Self::raw_to_u64($cval), stringify!($cname)),
                )*
            ];

            /// Widens `$raw` losslessly (preserving bit pattern via `$unsigned`) into `u64`.
            #[must_use]
            const fn raw_to_u64(val: $raw) -> u64 {
                let u = <$unsigned>::from_ne_bytes(val.to_ne_bytes());
                u as u64
            }

            /// Constructs a bitmask retaining all raw bits.
            ///
            /// # Arguments
            ///
            /// * `bits` - Raw integer bitmask value.
            ///
            /// # Returns
            ///
            /// Strongly-typed bitmask wrapper.
            #[must_use]
            pub const fn from_bits_retain(bits: $raw) -> Self {
                Self(bits)
            }

            /// Returns the underlying raw integer bitmask.
            ///
            /// # Returns
            ///
            /// Raw integer value.
            #[must_use]
            pub const fn bits(self) -> $raw {
                self.0
            }

            /// Returns `true` when zero bits are set.
            ///
            /// # Returns
            ///
            /// `true` iff `self.bits() == 0`.
            #[must_use]
            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }

            /// Returns `true` when all bits in `other` are set in `self`.
            ///
            /// # Arguments
            ///
            /// * `other` - Bitmask flag(s) to test.
            ///
            /// # Returns
            ///
            /// `true` iff `(self & other) == other`.
            #[must_use]
            pub const fn contains(self, other: Self) -> bool {
                (self.0 & other.0) == other.0
            }

            /// Returns the bitwise OR union of `self` and `other`.
            ///
            /// # Arguments
            ///
            /// * `other` - Additional flags to set.
            ///
            /// # Returns
            ///
            /// Combined bitmask.
            #[must_use]
            pub const fn union(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }

            /// Returns the bitwise AND intersection of `self` and `other`.
            ///
            /// # Arguments
            ///
            /// * `other` - Mask of flags to retain.
            ///
            /// # Returns
            ///
            /// Intersected bitmask.
            #[must_use]
            pub const fn intersection(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }

            /// Returns `self` with all bits from `other` cleared.
            ///
            /// # Arguments
            ///
            /// * `other` - Flags to clear.
            ///
            /// # Returns
            ///
            /// Bitmask with `other` removed.
            #[must_use]
            pub const fn without(self, other: Self) -> Self {
                Self(self.0 & !other.0)
            }

            /// Iterates over all non-zero named flags set in `self`.
            ///
            /// # Returns
            ///
            /// [`BitflagNamesIter`] yielding `(mask_u64, flag_name)` pairs.
            #[must_use]
            pub fn iter_names(self) -> BitflagNamesIter<'static> {
                BitflagNamesIter {
                    bits: Self::raw_to_u64(self.0),
                    entries: Self::NAMED_FLAGS.iter(),
                }
            }
        }

        impl From<$raw> for $name {
            fn from(value: $raw) -> Self {
                Self(value)
            }
        }

        impl From<$name> for $raw {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl BitOr for $name {
            type Output = Self;

            fn bitor(self, rhs: Self) -> Self::Output {
                Self(self.0 | rhs.0)
            }
        }

        impl BitAnd for $name {
            type Output = Self;

            fn bitand(self, rhs: Self) -> Self::Output {
                Self(self.0 & rhs.0)
            }
        }

        impl BitOrAssign for $name {
            fn bitor_assign(&mut self, rhs: Self) {
                self.0 |= rhs.0;
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                format_bitflags(Self::raw_to_u64(self.0), Self::NAMED_FLAGS, f)
            }
        }
    };
}

define_msi_bitflags! {
    /// Strongly-typed `Component.Attributes` bitflags (`msidbComponentAttributes*`, `i16`).
    pub struct ComponentAttributes(i16, u16) {
        /// Component runs locally only (`0x0000`).
        const LOCALONLY = 0x0000;
        /// Component runs only from source (`0x0001`).
        const SOURCEONLY = 0x0001;
        /// Component can run locally or from source (`0x0002`).
        const OPTIONAL = 0x0002;
        /// `KeyPath` references the `Registry` table (`0x0004`).
        const REGISTRYKEYPATH = 0x0004;
        /// Increments `SharedDLLs` reference count (`0x0008`).
        const SHAREDDLLREFCOUNT = 0x0008;
        /// Component is never removed during uninstall (`0x0010`).
        const PERMANENT = 0x0010;
        /// `KeyPath` references the `ODBCDataSource` table (`0x0020`).
        const ODBCDATASOURCE = 0x0020;
        /// Re-evaluates component condition on reinstall (`0x0040`).
        const TRANSITIVE = 0x0040;
        /// Never overwrites an existing `KeyPath` file/registry value (`0x0080`).
        const NEVEROVERWRITE = 0x0080;
        /// 64-bit component targeting 64-bit filesystem/registry (`0x0100`).
        const SIXTY_FOUR_BIT = 0x0100;
        /// Disables `WoW64` registry reflection (`0x0200`).
        const DISABLE_REGISTRY_REFLECTION = 0x0200;
        /// Uninstalls superseded component on patch/upgrade (`0x0400`).
        const UNINSTALL_ON_SUPERCEDENCE = 0x0400;
        /// Shared across all packages (`0x0800`).
        const SHARED = 0x0800;
    }
}

define_msi_bitflags! {
    /// Strongly-typed `File.Attributes` bitflags (`msidbFileAttributes*`, `i16`).
    pub struct MsiFileAttributes(i16, u16) {
        /// Read-only file (`0x0001`).
        const READONLY = 0x0001;
        /// Hidden file (`0x0002`).
        const HIDDEN = 0x0002;
        /// System file (`0x0004`).
        const SYSTEM = 0x0004;
        /// Vital file required for installation success (`0x0200`).
        const VITAL = 0x0200;
        /// File carries a verified PE checksum (`0x0400`).
        const CHECKSUM = 0x0400;
        /// File was added by a patch (`0x1000`).
        const PATCHADDED = 0x1000;
        /// File is stored uncompressed on source media (`0x2000`).
        const NONCOMPRESSED = 0x2000;
        /// File is stored compressed inside a cabinet (`0x4000`).
        const COMPRESSED = 0x4000;
    }
}

define_msi_bitflags! {
    /// Strongly-typed `Feature.Attributes` bitflags (`msidbFeatureAttributes*`, `i16`).
    pub struct FeatureAttributes(i16, u16) {
        /// Favor local installation (`0x0000`).
        const FAVORLOCAL = 0x0000;
        /// Favor run-from-source installation (`0x0001`).
        const FAVORSOURCE = 0x0001;
        /// Follow parent feature state (`0x0002`).
        const FOLLOWPARENT = 0x0002;
        /// Favor advertise state (`0x0004`).
        const FAVORADVERTISE = 0x0004;
        /// Disallow advertise state (`0x0008`).
        const DISALLOWADVERTISE = 0x0008;
        /// Disallow absent/uninstalled state in UI (`0x0010`).
        const UIDISALLOWABSENT = 0x0010;
        /// Disallow advertise if platform lacks COM advertisement support (`0x0020`).
        const NOUNSUPPORTEDADVERTISE = 0x0020;
    }
}

define_msi_bitflags! {
    /// Strongly-typed `Dialog.Attributes` bitflags (`msidbDialogAttributes*`, `i32`).
    pub struct DialogAttributes(i32, u32) {
        /// Dialog is visible when created (`0x0001`).
        const VISIBLE = 0x0001;
        /// Modal dialog blocking parent progression (`0x0002`).
        const MODAL = 0x0002;
        /// Dialog carries a minimize button (`0x0004`).
        const MINIMIZE = 0x0004;
        /// System-modal dialog (`0x0008`).
        const SYSMODAL = 0x0008;
        /// Keep modeless dialogs alive while shown (`0x0010`).
        const KEEPMODELESS = 0x0010;
        /// Periodically query disk space (`0x0020`).
        const TRACKDISKSPACE = 0x0020;
        /// Use custom palette from first bitmap (`0x0040`).
        const USECUSTOMPALETTE = 0x0040;
        /// Right-to-left reading order (`0x0080`).
        const RTLRO = 0x0080;
        /// Right-aligned text layout (`0x0100`).
        const RIGHTALIGNED = 0x0100;
        /// Left-aligned scrollbar (`0x0200`).
        const LEFTSCROLL = 0x0200;
        /// Error dialog (`0x0001_0000`).
        const ERROR = 0x0001_0000;
    }
}

define_msi_bitflags! {
    /// Strongly-typed `Control.Attributes` bitflags (`msidbControlAttributes*`, `i32`).
    pub struct ControlAttributes(i32, u32) {
        /// Control is visible (`0x0001`).
        const VISIBLE = 0x0001;
        /// Control is enabled for user input (`0x0002`).
        const ENABLED = 0x0002;
        /// Control displays a sunken 3D border (`0x0004`).
        const SUNKEN = 0x0004;
        /// Property column names an indirect property (`0x0008`).
        const INDIRECT = 0x0008;
        /// Property stores a numeric integer (`0x0010`).
        const INTEGER = 0x0010;
        /// Progress bar renders continuous blocks (`0x0020`).
        const PROGRESS95 = 0x0020;
        /// Text background is transparent (`0x0001_0000`).
        const TRANSPARENT = 0x0001_0000;
        /// Picture is not stretched to control bounds (`0x0004_0000`).
        const NORESIZE = 0x0004_0000;
        /// Control renders an icon resource (`0x0008_0000`).
        const ICON = 0x0008_0000;
        /// Icon uses fixed dimensions (`0x0010_0000`).
        const FIXEDSIZE = 0x0010_0000;
        /// Edit control masks characters as password input (`0x0020_0000`).
        const PASSWORDINPUT = 0x0020_0000;
        /// `RadioButtonGroup` displays a group frame border (`0x0100_0000`).
        const HASBORDER = 0x0100_0000;
    }
}

define_msi_bitflags! {
    /// Strongly-typed `CustomAction.Type` bitflags (`msidbCustomActionType*`, `u32`).
    pub struct CustomActionTypeFlags(u32, u32) {
        /// Native DLL stored in `Binary` table (`0x0001`).
        const DLL = 0x0001;
        /// Executable stored in `Binary` table (`0x0002`).
        const EXE = 0x0002;
        /// `JScript` source (`0x0005`).
        const JSCRIPT = 0x0005;
        /// `VBScript` source (`0x0006`).
        const VBSCRIPT = 0x0006;
        /// Fatal error message custom action (`0x0013` = `19`).
        const ERROR = 0x0013;
        /// Formatted property assignment (`0x0033` = `51`).
        const PROPERTY_SET = 0x0033;
        /// Ignore custom action return code (`0x0040`).
        const CONTINUE = 0x0040;
        /// Execute asynchronously without waiting (`0x0080`).
        const ASYNC = 0x0080;
        /// Execute during rollback script unwinding (`0x0100`).
        const ROLLBACK = 0x0100;
        /// Execute during commit finalization (`0x0200`).
        const COMMIT = 0x0200;
        /// Deferred execution inside installation script (`0x0400`).
        const IN_SCRIPT = 0x0400;
        /// Run elevated as `LocalSystem` without user impersonation (`0x0800`).
        const NO_IMPERSONATE = 0x0800;
        /// 64-bit script host (`0x1000`).
        const SIXTY_FOUR_BIT_SCRIPT = 0x1000;
        /// Redact `CustomActionData` target from installer logs (`0x2000`).
        const HIDE_TARGET = 0x2000;
        /// Terminal-Server aware user impersonation (`0x4000`).
        const TS_AWARE = 0x4000;
        /// Execute only when a patch is being uninstalled (`0x8000`).
        const PATCH_UNINSTALL = 0x8000;
    }
}

define_msi_bitflags! {
    /// Strongly-typed `PID_SECURITY` summary stream flags (`i32`).
    pub struct SummarySecurityFlags(i32, u32) {
        /// No security restriction (`0`).
        const NONE = 0x0000;
        /// Read-only recommended (`2`).
        const READ_ONLY_RECOMMENDED = 0x0002;
        /// Read-only enforced (`4`).
        const READ_ONLY_ENFORCED = 0x0004;
    }
}

define_msi_bitflags! {
    /// Strongly-typed `.mst` transform error suppression flags (`MSITRANSFORM_ERROR_*`, `u16`).
    pub struct TransformErrorFlags(u16, u16) {
        /// Suppress adding a row that already exists (`0x0001`).
        const ADD_EXISTING_ROW = 0x0001;
        /// Suppress deleting a row that does not exist (`0x0002`).
        const DEL_MISSING_ROW = 0x0002;
        /// Suppress adding a table that already exists (`0x0004`).
        const ADD_EXISTING_TABLE = 0x0004;
        /// Suppress dropping a table that does not exist (`0x0008`).
        const DEL_MISSING_TABLE = 0x0008;
        /// Suppress updating a row that does not exist (`0x0010`).
        const UPDATE_MISSING_ROW = 0x0010;
        /// Suppress changing database code page (`0x0020`).
        const CHANGE_CODEPAGE = 0x0020;
        /// Record transform operations into `_TransformView` table (`0x0100`).
        const VIEW_TRANSFORM = 0x0100;
    }
}

define_msi_bitflags! {
    /// Strongly-typed `.mst` transform target validation flags (`MSITRANSFORM_VALIDATE_*`, `u16`).
    pub struct TransformValidationFlags(u16, u16) {
        /// Validate default language matches (`0x0001`).
        const LANGUAGE = 0x0001;
        /// Validate `ProductCode` matches (`0x0002`).
        const PRODUCT = 0x0002;
        /// Validate target platform matches (`0x0004`).
        const PLATFORM = 0x0004;
        /// Validate `Major` version component (`0x0008`).
        const MAJOR_VER = 0x0008;
        /// Validate `Minor` version component (`0x0010`).
        const MINOR_VER = 0x0010;
        /// Validate `Build`/`Update` version component (`0x0020`).
        const UPDATE_VER = 0x0020;
        /// Installed version `<` base version (`0x0040`).
        const NEW_LESS_BASE_VER = 0x0040;
        /// Installed version `<=` base version (`0x0080`).
        const NEW_LESS_EQUAL_BASE_VER = 0x0080;
        /// Installed version `==` base version (`0x0100`).
        const NEW_EQUAL_BASE_VER = 0x0100;
        /// Installed version `>=` base version (`0x0200`).
        const NEW_GREATER_EQUAL_BASE_VER = 0x0200;
        /// Installed version `>` base version (`0x0400`).
        const NEW_GREATER_BASE_VER = 0x0400;
        /// Validate `UpgradeCode` matches (`0x0800`).
        const UPGRADE_CODE = 0x0800;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `ComponentAttributes`, `MsiFileAttributes`, and `FeatureAttributes` bitwise operations.
    #[test]
    fn test_core_table_bitflags() {
        let mut comp = ComponentAttributes::EMPTY;
        assert!(comp.is_empty());
        assert_eq!(comp.to_string(), "0x0");
        comp |= ComponentAttributes::SIXTY_FOUR_BIT | ComponentAttributes::REGISTRYKEYPATH;
        assert!(!comp.is_empty());
        assert!(comp.contains(ComponentAttributes::SIXTY_FOUR_BIT));
        assert_eq!(
            comp.intersection(ComponentAttributes::SIXTY_FOUR_BIT),
            ComponentAttributes::SIXTY_FOUR_BIT
        );
        assert_eq!(
            comp.without(ComponentAttributes::REGISTRYKEYPATH),
            ComponentAttributes::SIXTY_FOUR_BIT
        );
        assert_eq!(
            comp.union(ComponentAttributes::DISABLE_REGISTRY_REFLECTION)
                .bits(),
            0x0304
        );
        assert_eq!(i16::from(ComponentAttributes::from(0x0104_i16)), 0x0104);
        assert_eq!(comp.to_string(), "REGISTRYKEYPATH | SIXTY_FOUR_BIT");
        assert_eq!(
            ComponentAttributes::from_bits_retain(0x4000).to_string(),
            "0x4000"
        );
        assert_eq!(
            (ComponentAttributes::SIXTY_FOUR_BIT | ComponentAttributes::from_bits_retain(0x4000))
                .to_string(),
            "SIXTY_FOUR_BIT | 0x4000"
        );
        let names: Vec<&str> = comp.iter_names().map(|(_, n)| n).collect();
        assert_eq!(names, vec!["REGISTRYKEYPATH", "SIXTY_FOUR_BIT"]);

        let file_f = MsiFileAttributes::from_bits_retain(0)
            .union(MsiFileAttributes::VITAL | MsiFileAttributes::COMPRESSED);
        assert!(file_f.contains(MsiFileAttributes::VITAL));
        assert!(!file_f.is_empty());
        assert_eq!(i16::from(MsiFileAttributes::from(file_f.bits())), 0x4200);
        assert_eq!(
            (file_f & MsiFileAttributes::VITAL).without(MsiFileAttributes::VITAL),
            MsiFileAttributes::EMPTY
        );
        assert_eq!(file_f.iter_names().count(), 2);
        assert_eq!(file_f.to_string(), "VITAL | COMPRESSED");
        let mut f_mut = MsiFileAttributes::EMPTY;
        f_mut |= MsiFileAttributes::READONLY;
        assert_eq!(
            f_mut.intersection(MsiFileAttributes::READONLY),
            MsiFileAttributes::READONLY
        );

        let mut feat_f = FeatureAttributes::from_bits_retain(0);
        feat_f |= FeatureAttributes::FOLLOWPARENT | FeatureAttributes::UIDISALLOWABSENT;
        assert!(feat_f.contains(FeatureAttributes::FOLLOWPARENT));
        assert!(!feat_f.is_empty());
        assert_eq!(
            i16::from(FeatureAttributes::from(
                feat_f.union(FeatureAttributes::FAVORSOURCE).bits()
            )),
            0x0013
        );
        assert_eq!(
            (feat_f & FeatureAttributes::FOLLOWPARENT)
                .intersection(FeatureAttributes::FOLLOWPARENT)
                .without(FeatureAttributes::FOLLOWPARENT),
            FeatureAttributes::EMPTY
        );
        assert_eq!(feat_f.iter_names().count(), 2);
        assert_eq!(feat_f.to_string(), "FOLLOWPARENT | UIDISALLOWABSENT");
    }

    /// Verifies `DialogAttributes`, `ControlAttributes`, and `CustomActionTypeFlags` bitwise operations.
    #[test]
    fn test_ui_and_custom_action_bitflags() {
        let mut dlg_f = DialogAttributes::from_bits_retain(0);
        dlg_f |= DialogAttributes::VISIBLE | DialogAttributes::MODAL;
        assert!(dlg_f.contains(DialogAttributes::MODAL));
        assert!(!dlg_f.is_empty());
        assert_eq!(
            i32::from(DialogAttributes::from(
                dlg_f.union(DialogAttributes::MINIMIZE).bits()
            )),
            0x0007
        );
        assert_eq!(
            (dlg_f & DialogAttributes::MODAL)
                .intersection(DialogAttributes::MODAL)
                .without(DialogAttributes::MODAL),
            DialogAttributes::EMPTY
        );
        assert_eq!(dlg_f.iter_names().count(), 2);
        assert_eq!(dlg_f.to_string(), "VISIBLE | MODAL");

        let mut ctrl_f = ControlAttributes::from_bits_retain(0);
        ctrl_f |= ControlAttributes::VISIBLE | ControlAttributes::PASSWORDINPUT;
        assert!(ctrl_f.contains(ControlAttributes::PASSWORDINPUT));
        assert!(!ctrl_f.is_empty());
        assert_eq!(
            i32::from(ControlAttributes::from(
                ctrl_f.union(ControlAttributes::ENABLED).bits()
            )),
            0x0020_0003
        );
        assert_eq!(
            (ctrl_f & ControlAttributes::VISIBLE)
                .intersection(ControlAttributes::VISIBLE)
                .without(ControlAttributes::VISIBLE),
            ControlAttributes::EMPTY
        );
        assert_eq!(ctrl_f.iter_names().count(), 2);
        assert_eq!(ctrl_f.to_string(), "VISIBLE | PASSWORDINPUT");

        let mut ca_f = CustomActionTypeFlags::from_bits_retain(0);
        ca_f |= CustomActionTypeFlags::DLL
            | CustomActionTypeFlags::IN_SCRIPT
            | CustomActionTypeFlags::NO_IMPERSONATE;
        assert!(ca_f.contains(CustomActionTypeFlags::NO_IMPERSONATE));
        assert!(!ca_f.is_empty());
        assert_eq!(
            u32::from(CustomActionTypeFlags::from(
                ca_f.union(CustomActionTypeFlags::HIDE_TARGET).bits()
            )),
            0x2C01
        );
        assert_eq!(
            (ca_f & CustomActionTypeFlags::DLL)
                .intersection(CustomActionTypeFlags::DLL)
                .without(CustomActionTypeFlags::DLL),
            CustomActionTypeFlags::EMPTY
        );
        assert_eq!(ca_f.iter_names().count(), 3);
        assert_eq!(ca_f.to_string(), "DLL | IN_SCRIPT | NO_IMPERSONATE");
    }

    /// Verifies `SummarySecurityFlags`, `TransformErrorFlags`, and `TransformValidationFlags`.
    #[test]
    fn test_summary_and_transform_bitflags() {
        let mut sec_f = SummarySecurityFlags::from_bits_retain(0);
        sec_f |= SummarySecurityFlags::READ_ONLY_ENFORCED;
        assert!(sec_f.contains(SummarySecurityFlags::READ_ONLY_ENFORCED));
        assert!(!sec_f.is_empty());
        assert_eq!(
            i32::from(SummarySecurityFlags::from(
                sec_f
                    .union(SummarySecurityFlags::READ_ONLY_RECOMMENDED)
                    .bits()
            )),
            6
        );
        assert_eq!(
            (sec_f & SummarySecurityFlags::READ_ONLY_ENFORCED)
                .intersection(SummarySecurityFlags::READ_ONLY_ENFORCED)
                .without(SummarySecurityFlags::READ_ONLY_ENFORCED),
            SummarySecurityFlags::EMPTY
        );
        assert_eq!(sec_f.iter_names().count(), 1);
        assert_eq!(sec_f.to_string(), "READ_ONLY_ENFORCED");

        let mut error_mask = TransformErrorFlags::from_bits_retain(0);
        error_mask |= TransformErrorFlags::ADD_EXISTING_ROW | TransformErrorFlags::VIEW_TRANSFORM;
        assert!(error_mask.contains(TransformErrorFlags::VIEW_TRANSFORM));
        assert!(!error_mask.is_empty());
        assert_eq!(
            u16::from(TransformErrorFlags::from(
                error_mask
                    .union(TransformErrorFlags::DEL_MISSING_ROW)
                    .bits()
            )),
            0x0103
        );
        assert_eq!(
            (error_mask & TransformErrorFlags::VIEW_TRANSFORM)
                .intersection(TransformErrorFlags::VIEW_TRANSFORM)
                .without(TransformErrorFlags::VIEW_TRANSFORM),
            TransformErrorFlags::EMPTY
        );
        assert_eq!(error_mask.iter_names().count(), 2);
        assert_eq!(error_mask.to_string(), "ADD_EXISTING_ROW | VIEW_TRANSFORM");

        let mut validation_mask = TransformValidationFlags::from_bits_retain(0);
        validation_mask |=
            TransformValidationFlags::PRODUCT | TransformValidationFlags::UPGRADE_CODE;
        assert!(validation_mask.contains(TransformValidationFlags::UPGRADE_CODE));
        assert!(!validation_mask.is_empty());
        assert_eq!(
            u16::from(TransformValidationFlags::from(
                validation_mask
                    .union(TransformValidationFlags::LANGUAGE)
                    .bits()
            )),
            0x0803
        );
        assert_eq!(
            (validation_mask & TransformValidationFlags::PRODUCT)
                .intersection(TransformValidationFlags::PRODUCT)
                .without(TransformValidationFlags::PRODUCT),
            TransformValidationFlags::EMPTY
        );
        assert_eq!(validation_mask.iter_names().count(), 2);
        assert_eq!(validation_mask.to_string(), "PRODUCT | UPGRADE_CODE");
    }
}
