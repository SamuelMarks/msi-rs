//! OLE Property Set Summary Information Stream implementation ([MS-OLEPS]).

use crate::error::{MsiError, Result};
use std::fmt;
use std::str::FromStr;

/// OLE Property Set byte order marker (0xFFFE).
pub const OLEPS_BYTE_ORDER: u16 = 0xFFFE;

/// Standard Format ID for Summary Information (`{F29F85E0-4FF9-1068-AB91-08002B27B3D9}`).
pub const FMTID_SUMMARY_INFORMATION: [u8; 16] = [
    0xE0, 0x85, 0x9F, 0xF2, 0xF9, 0x4F, 0x68, 0x10, 0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9,
];

/// Property ID for code page (`PID_CODEPAGE`).
pub const PID_CODEPAGE: u32 = 0x0001;

/// Property ID for title (`PID_TITLE`).
pub const PID_TITLE: u32 = 0x0002;

/// Property ID for subject (`PID_SUBJECT`).
pub const PID_SUBJECT: u32 = 0x0003;

/// Property ID for author (`PID_AUTHOR`).
pub const PID_AUTHOR: u32 = 0x0004;

/// Property ID for keywords (`PID_KEYWORDS`).
pub const PID_KEYWORDS: u32 = 0x0005;

/// Property ID for comments (`PID_COMMENTS`).
pub const PID_COMMENTS: u32 = 0x0006;

/// Property ID for template target platform and languages (`PID_TEMPLATE`).
pub const PID_TEMPLATE: u32 = 0x0007;

/// Property ID for last author / transform author (`PID_LASTAUTHOR`).
pub const PID_LASTAUTHOR: u32 = 0x0008;

/// Property ID for package revision GUID (`PID_REVNUMBER`).
pub const PID_REVNUMBER: u32 = 0x0009;

/// Property ID for last printed timestamp (`PID_LASTPRINTED`).
pub const PID_LASTPRINTED: u32 = 0x000B;

/// Property ID for creation timestamp (`PID_CREATE_DTM`).
pub const PID_CREATE_DTM: u32 = 0x000C;

/// Property ID for last save timestamp (`PID_LASTSAVE_DTM`).
pub const PID_LASTSAVE_DTM: u32 = 0x000D;

/// Property ID for minimum installer version / page count (`PID_PAGECOUNT`).
pub const PID_PAGECOUNT: u32 = 0x000E;

/// Property ID for package flags / word count (`PID_WORDCOUNT`).
pub const PID_WORDCOUNT: u32 = 0x000F;

/// Property ID for character count (`PID_CHARCOUNT`).
pub const PID_CHARCOUNT: u32 = 0x0010;

/// Property ID for authoring application name (`PID_APPNAME`).
pub const PID_APPNAME: u32 = 0x0012;

/// Property ID for security flags (`PID_SECURITY`).
pub const PID_SECURITY: u32 = 0x0013;

/// OLE Property Set Variant type for 16-bit integer (`VT_I2`).
pub const VT_I2: u32 = 2;

/// OLE Property Set Variant type for 32-bit integer (`VT_I4`).
pub const VT_I4: u32 = 3;

/// OLE Property Set Variant type for byte string (`VT_LPSTR`).
pub const VT_LPSTR: u32 = 30;

/// OLE Property Set Variant type for 64-bit Windows `FILETIME` (`VT_FILETIME`).
pub const VT_FILETIME: u32 = 64;

/// Processor bitness classification for Windows Installer packages, components, and locators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Bitness {
    /// 32-bit processor architecture (`x86`, `arm`).
    #[default]
    Bit32,
    /// 64-bit processor architecture (`x64`, `arm64`, `ia64`).
    Bit64,
    /// Architecture-independent / neutral bitness.
    Neutral,
}

impl Bitness {
    /// Determines whether this bitness is 64-bit.
    ///
    /// # Returns
    ///
    /// `true` if `self` is [`Bitness::Bit64`]; `false` otherwise.
    #[must_use]
    pub const fn is_64bit(self) -> bool {
        matches!(self, Self::Bit64)
    }

    /// Determines whether this bitness is 32-bit.
    ///
    /// # Returns
    ///
    /// `true` if `self` is [`Bitness::Bit32`]; `false` otherwise.
    #[must_use]
    pub const fn is_32bit(self) -> bool {
        matches!(self, Self::Bit32)
    }
}

impl fmt::Display for Bitness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Bit32 => "32-bit",
            Self::Bit64 => "64-bit",
            Self::Neutral => "neutral",
        };
        write!(f, "{s}")
    }
}

/// Component or locator bitness rule (`Win64="yes|no"` or `Bitness="default|always32|always64"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ComponentBitnessRule {
    /// Inherit bitness from the target package [`Architecture`] (`64-bit` for `x64`/`arm64`/`ia64`, `32-bit` for `x86`/`arm`/`neutral`).
    #[default]
    Default,
    /// Force 32-bit component/locator bitness regardless of target package architecture (`Win64="no"` / `Bitness="always32"`).
    Always32,
    /// Force 64-bit component/locator bitness (`msidbComponentAttributes64bit = 0x0100` / `msidbLocatorType64bit = 0x0010`, `Win64="yes"` / `Bitness="always64"`).
    Always64,
}

impl ComponentBitnessRule {
    /// Parses a [`ComponentBitnessRule`] from optional `Win64` (`yes`/`no`) and `Bitness` (`default`/`always32`/`always64`) attributes.
    ///
    /// If `bitness_attr` is provided, it takes precedence over `win64_attr`.
    ///
    /// # Arguments
    ///
    /// * `element` - XML element or API context name for error reporting.
    /// * `win64_attr` - Optional `Win64` attribute string (`"yes"`, `"no"`, `"true"`, `"false"`).
    /// * `bitness_attr` - Optional `Bitness` attribute string (`"default"`, `"always32"`, `"always64"`).
    ///
    /// # Returns
    ///
    /// Parsed [`ComponentBitnessRule`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidBitness`] if an unrecognized attribute value is provided.
    pub fn parse_from_attributes(
        element: &str,
        win64_attr: Option<&str>,
        bitness_attr: Option<&str>,
    ) -> Result<Self> {
        if let Some(bitness) = bitness_attr {
            let lower = bitness.trim().to_ascii_lowercase();
            return match lower.as_str() {
                "default" => Ok(Self::Default),
                "always32" | "32" | "32bit" | "x86" => Ok(Self::Always32),
                "always64" | "64" | "64bit" | "x64" => Ok(Self::Always64),
                _ => Err(MsiError::InvalidBitness {
                    element: element.to_string(),
                    value: bitness.to_string(),
                }),
            };
        }
        if let Some(win64) = win64_attr {
            let lower = win64.trim().to_ascii_lowercase();
            return match lower.as_str() {
                "yes" | "true" | "1" => Ok(Self::Always64),
                "no" | "false" | "0" => Ok(Self::Always32),
                _ => Err(MsiError::InvalidBitness {
                    element: element.to_string(),
                    value: win64.to_string(),
                }),
            };
        }
        Ok(Self::Default)
    }

    /// Resolves whether the effective bitness is 64-bit given a target package [`Architecture`].
    ///
    /// # Arguments
    ///
    /// * `target_arch` - Target package [`Architecture`].
    ///
    /// # Returns
    ///
    /// `true` if 64-bit attribute bitflags should be set; `false` otherwise.
    #[must_use]
    pub const fn resolve_is_64bit(self, target_arch: Architecture) -> bool {
        match self {
            Self::Always64 => true,
            Self::Always32 => false,
            Self::Default => target_arch.is_64bit(),
        }
    }
}

impl fmt::Display for ComponentBitnessRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Default => "default",
            Self::Always32 => "always32",
            Self::Always64 => "always64",
        };
        write!(f, "{s}")
    }
}

impl FromStr for ComponentBitnessRule {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse_from_attributes("ComponentBitnessRule", None, Some(s))
    }
}

/// Target platform architecture for Windows Installer packages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Architecture {
    /// 32-bit x86 architecture (`Intel` / `x86`).
    #[default]
    X86,
    /// 32-bit ARM architecture (`Arm`).
    Arm,
    /// 64-bit x86-64 / AMD64 architecture (`x64`).
    X64,
    /// 64-bit ARM architecture (`Arm64`).
    Arm64,
    /// 64-bit Intel Itanium architecture (`Intel64` / `Ia64`).
    Ia64,
    /// Architecture-independent / neutral package (empty platform in `PID_TEMPLATE`, e.g., `;1033`).
    Neutral,
}

impl Architecture {
    /// Returns the processor [`Bitness`] classification for this architecture.
    ///
    /// # Returns
    ///
    /// [`Bitness::Bit32`] for `X86`/`Arm`, [`Bitness::Bit64`] for `X64`/`Arm64`/`Ia64`, or [`Bitness::Neutral`] for `Neutral`.
    #[must_use]
    pub const fn bitness(self) -> Bitness {
        match self {
            Self::X86 | Self::Arm => Bitness::Bit32,
            Self::X64 | Self::Arm64 | Self::Ia64 => Bitness::Bit64,
            Self::Neutral => Bitness::Neutral,
        }
    }

    /// Returns the canonical MSI `PID_TEMPLATE` platform string for this architecture (`Intel`, `Arm`, `x64`, `Arm64`, `Intel64`, or `""` for `Neutral`).
    ///
    /// # Returns
    ///
    /// The template architecture name string.
    #[must_use]
    pub const fn as_template_str(self) -> &'static str {
        match self {
            Self::X86 => "Intel",
            Self::Arm => "Arm",
            Self::X64 => "x64",
            Self::Arm64 => "Arm64",
            Self::Ia64 => "Intel64",
            Self::Neutral => "",
        }
    }

    /// Returns the canonical WiX/MSI template name string for this architecture (`Intel`, `Arm`, `x64`, `Arm64`, `Intel64`, or `""` for `Neutral`).
    ///
    /// # Returns
    ///
    /// The template architecture name string.
    #[must_use]
    pub const fn template_name(&self) -> &'static str {
        self.as_template_str()
    }

    /// Returns the canonical `WiX` lowercase CLI identifier for this architecture (`x86`, `arm`, `x64`, `arm64`, `ia64`, `neutral`).
    ///
    /// # Returns
    ///
    /// The canonical `WiX` architecture identifier string.
    #[must_use]
    pub const fn as_wix_str(self) -> &'static str {
        match self {
            Self::X86 => "x86",
            Self::Arm => "arm",
            Self::X64 => "x64",
            Self::Arm64 => "arm64",
            Self::Ia64 => "ia64",
            Self::Neutral => "neutral",
        }
    }

    /// Returns the lowercase CLI flag / identifier for this architecture (`x86`, `arm`, `x64`, `arm64`, `ia64`, `neutral`).
    ///
    /// # Returns
    ///
    /// The lowercase architecture name.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        self.as_wix_str()
    }

    /// Returns the short `WiX` preprocessor `$(sys.BUILDARCHSHORT)` identifier (`x86`, `arm`, `x64`, `a64`, `ia64`, `neu`).
    ///
    /// # Returns
    ///
    /// The short `WiX` architecture string.
    #[must_use]
    pub const fn as_wix_short_str(self) -> &'static str {
        match self {
            Self::X86 => "x86",
            Self::Arm => "arm",
            Self::X64 => "x64",
            Self::Arm64 => "a64",
            Self::Ia64 => "ia64",
            Self::Neutral => "neu",
        }
    }

    /// Determines whether this architecture is 64-bit.
    ///
    /// # Returns
    ///
    /// `true` for `x64`, `arm64`, or `ia64`; `false` for `x86`, `arm`, or `neutral`.
    #[must_use]
    pub const fn is_64bit(self) -> bool {
        self.bitness().is_64bit()
    }

    /// Determines whether this architecture is 64-bit (reference receiver alias).
    ///
    /// # Returns
    ///
    /// `true` for `x64`, `arm64`, or `ia64`; `false` for `x86`, `arm`, or `neutral`.
    #[must_use]
    pub const fn is_64_bit(&self) -> bool {
        self.is_64bit()
    }

    /// Determines whether this architecture is 32-bit.
    ///
    /// # Returns
    ///
    /// `true` for `x86` or `arm`; `false` for `x64`, `arm64`, `ia64`, or `neutral`.
    #[must_use]
    pub const fn is_32bit(self) -> bool {
        self.bitness().is_32bit()
    }

    /// Returns the minimum required Windows Installer schema version (`PID_PAGECOUNT`) for this architecture.
    ///
    /// Per the Windows Installer specification:
    /// - `x86` and `Neutral` require at least `100` (MSI 1.0).
    /// - `x64` and `Ia64` require at least `200` (MSI 2.0).
    /// - `Arm` and `Arm64` require at least `500` (MSI 5.0).
    ///
    /// # Returns
    ///
    /// Minimum required `PID_PAGECOUNT` integer (`100`, `200`, or `500`).
    #[must_use]
    pub const fn min_installer_version(self) -> i32 {
        match self {
            Self::X86 | Self::Neutral => 100,
            Self::X64 | Self::Ia64 => 200,
            Self::Arm | Self::Arm64 => 500,
        }
    }

    /// Returns the default standard `ProgramFiles` directory identifier for this architecture.
    ///
    /// # Returns
    ///
    /// `"ProgramFiles64Folder"` for 64-bit architectures; `"ProgramFilesFolder"` for 32-bit or neutral architectures.
    #[must_use]
    pub const fn default_program_files_folder_id(self) -> &'static str {
        if self.is_64bit() {
            "ProgramFiles64Folder"
        } else {
            "ProgramFilesFolder"
        }
    }

    /// Returns the default standard `CommonFiles` directory identifier for this architecture.
    ///
    /// # Returns
    ///
    /// `"CommonFiles64Folder"` for 64-bit architectures; `"CommonFilesFolder"` for 32-bit or neutral architectures.
    #[must_use]
    pub const fn default_common_files_folder_id(self) -> &'static str {
        if self.is_64bit() {
            "CommonFiles64Folder"
        } else {
            "CommonFilesFolder"
        }
    }

    /// Returns the default standard `System` directory identifier for this architecture.
    ///
    /// # Returns
    ///
    /// `"System64Folder"` for 64-bit architectures; `"SystemFolder"` for 32-bit or neutral architectures.
    #[must_use]
    pub const fn default_system_folder_id(self) -> &'static str {
        if self.is_64bit() {
            "System64Folder"
        } else {
            "SystemFolder"
        }
    }

    /// Parses an architecture string into an [`Architecture`] enum.
    ///
    /// # Arguments
    ///
    /// * `s` - Architecture string (e.g. `x64`, `x86`, `arm`, `amd64`, `intel`, `arm64`, `neutral`).
    ///
    /// # Returns
    ///
    /// A parsed [`Architecture`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArchitecture`] if the string is unrecognized.
    pub fn parse(s: &str) -> Result<Self> {
        let lower = s.trim().to_ascii_lowercase();
        match lower.as_str() {
            "x86" | "intel" | "i386" | "i586" | "i686" | "ia32" | "win32" => Ok(Self::X86),
            "arm" | "armv7" | "armv7l" | "arm32" | "thumbv7neon" | "armnt" => Ok(Self::Arm),
            "x64" | "x86_64" | "amd64" | "em64t" | "win64" => Ok(Self::X64),
            "arm64" | "aarch64" | "arm64ec" => Ok(Self::Arm64),
            "ia64" | "intel64" | "itanium" => Ok(Self::Ia64),
            "neutral" | "all" | "any" | "msil" => Ok(Self::Neutral),
            _ => Err(MsiError::InvalidArchitecture {
                name: s.to_string(),
            }),
        }
    }
}

impl fmt::Display for Architecture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for Architecture {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// Strongly-typed numeric Windows Locale Identifier (LCID) for MSI `PID_TEMPLATE` and `Language` columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LanguageId(u16);

impl LanguageId {
    /// Language-neutral LCID (`0`).
    pub const NEUTRAL: Self = Self(0);
    /// English (United States) LCID (`1033` / `0x0409`).
    pub const EN_US: Self = Self(1033);

    /// Creates a new [`LanguageId`] from a numeric 16-bit LCID.
    ///
    /// # Arguments
    ///
    /// * `lcid` - Numeric Windows locale identifier.
    ///
    /// # Returns
    ///
    /// A new [`LanguageId`].
    #[must_use]
    pub const fn new(lcid: u16) -> Self {
        Self(lcid)
    }

    /// Returns the underlying numeric `u16` LCID value.
    ///
    /// # Returns
    ///
    /// Numeric 16-bit LCID.
    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }
}

impl Default for LanguageId {
    fn default() -> Self {
        Self::EN_US
    }
}

impl From<u16> for LanguageId {
    fn from(value: u16) -> Self {
        Self(value)
    }
}

impl From<LanguageId> for u16 {
    fn from(value: LanguageId) -> Self {
        value.0
    }
}

impl fmt::Display for LanguageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for LanguageId {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        let trimmed = s.trim();
        let lcid = trimmed
            .parse::<u16>()
            .map_err(|_| MsiError::InvalidArgument {
                argument: "language_id".to_string(),
                reason: format!("invalid numeric LCID '{trimmed}'"),
            })?;
        Ok(Self(lcid))
    }
}

/// Strongly-typed ANSI or UTF-8 Windows code page (`PID_CODEPAGE` / `_ForceCodepage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CodePage(u16);

impl CodePage {
    /// Language-neutral ASCII code page (`0`).
    pub const NEUTRAL: Self = Self(0);
    /// Western European Windows-1252 ANSI code page (`1252`).
    pub const WINDOWS_1252: Self = Self(1252);
    /// Unicode UTF-8 code page (`65001`).
    pub const UTF8: Self = Self(65001);

    /// Creates a [`CodePage`] from a numeric 16-bit code page identifier.
    ///
    /// # Arguments
    ///
    /// * `code_page` - Numeric Windows code page ID.
    ///
    /// # Returns
    ///
    /// Newly constructed [`CodePage`].
    #[must_use]
    pub const fn new(code_page: u16) -> Self {
        Self(code_page)
    }

    /// Returns the numeric `u16` code page value.
    ///
    /// # Returns
    ///
    /// Raw 16-bit code page ID.
    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }

    /// Returns `true` when this code page denotes UTF-8 (`65001`).
    ///
    /// # Returns
    ///
    /// `true` iff `self.value() == 65001`.
    #[must_use]
    pub const fn is_utf8(self) -> bool {
        self.0 == 65001
    }
}

impl Default for CodePage {
    fn default() -> Self {
        Self::WINDOWS_1252
    }
}

impl From<u16> for CodePage {
    fn from(value: u16) -> Self {
        Self(value)
    }
}

impl From<CodePage> for u16 {
    fn from(value: CodePage) -> Self {
        value.0
    }
}

impl fmt::Display for CodePage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for CodePage {
    type Err = MsiError;

    fn from_str(s: &str) -> Result<Self> {
        let trimmed = s.trim();
        let cp = trimmed
            .parse::<u16>()
            .map_err(|_| MsiError::InvalidArgument {
                argument: "code_page".to_string(),
                reason: format!("invalid numeric code page '{trimmed}'"),
            })?;
        Ok(Self(cp))
    }
}

/// Strongly-typed Windows Installer schema version (`PID_PAGECOUNT`, e.g., `200` for MSI 2.0, `500` for MSI 5.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstallerVersion(i32);

impl InstallerVersion {
    /// Windows Installer 1.0 (`100`).
    pub const MSI_10: Self = Self(100);
    /// Windows Installer 2.0 (`200`, minimum for `x64` and `ia64`).
    pub const MSI_20: Self = Self(200);
    /// Windows Installer 3.0 (`300`).
    pub const MSI_30: Self = Self(300);
    /// Windows Installer 4.0 (`400`).
    pub const MSI_40: Self = Self(400);
    /// Windows Installer 5.0 (`500`, minimum for `arm` and `arm64`).
    pub const MSI_50: Self = Self(500);

    /// Creates a validated [`InstallerVersion`].
    ///
    /// # Arguments
    ///
    /// * `version` - Integer installer version (must be `>= 100`).
    ///
    /// # Returns
    ///
    /// A validated [`InstallerVersion`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidInstallerVersion`] if `version < 100`.
    pub fn new(version: i32) -> Result<Self> {
        if version < 100 {
            return Err(MsiError::InvalidInstallerVersion {
                version,
                architecture: "x86".to_string(),
                minimum_required: 100,
            });
        }
        Ok(Self(version))
    }

    /// Creates an [`InstallerVersion`] without range checking.
    ///
    /// # Arguments
    ///
    /// * `version` - Raw integer installer version.
    ///
    /// # Returns
    ///
    /// A new [`InstallerVersion`].
    #[must_use]
    pub const fn new_unchecked(version: i32) -> Self {
        Self(version)
    }

    /// Returns the raw `i32` `PID_PAGECOUNT` value.
    ///
    /// # Returns
    ///
    /// Integer schema version.
    #[must_use]
    pub const fn value(self) -> i32 {
        self.0
    }

    /// Computes the effective installer version for a given target [`Architecture`], ensuring `PID_PAGECOUNT` meets the architecture's minimum requirement.
    ///
    /// # Arguments
    ///
    /// * `explicit` - Optional caller-specified [`InstallerVersion`].
    /// * `arch` - Target package [`Architecture`].
    ///
    /// # Returns
    ///
    /// Effective [`InstallerVersion`] satisfying `arch.min_installer_version()`.
    #[must_use]
    pub const fn effective_for_architecture(explicit: Option<Self>, arch: Architecture) -> Self {
        let min_req = arch.min_installer_version();
        if let Some(v) = explicit {
            if v.0 < min_req {
                Self(min_req)
            } else {
                v
            }
        } else {
            let default_ver = if min_req < 200 { 200 } else { min_req };
            Self(default_ver)
        }
    }

    /// Validates that this [`InstallerVersion`] satisfies the minimum version required by `arch`.
    ///
    /// # Arguments
    ///
    /// * `arch` - Target package [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Ok(())` if valid.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidInstallerVersion`] if `self.value() < arch.min_installer_version()`.
    pub fn validate_for_architecture(self, arch: Architecture) -> Result<()> {
        let min_req = arch.min_installer_version();
        if self.0 < min_req {
            return Err(MsiError::InvalidInstallerVersion {
                version: self.0,
                architecture: arch.as_wix_str().to_string(),
                minimum_required: min_req,
            });
        }
        Ok(())
    }
}

impl Default for InstallerVersion {
    fn default() -> Self {
        Self::MSI_20
    }
}

impl From<i32> for InstallerVersion {
    fn from(value: i32) -> Self {
        Self(value)
    }
}

impl From<u16> for InstallerVersion {
    fn from(value: u16) -> Self {
        Self(i32::from(value))
    }
}

impl From<InstallerVersion> for i32 {
    fn from(value: InstallerVersion) -> Self {
        value.0
    }
}

impl fmt::Display for InstallerVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Alias for [`SummaryTemplate`] representing the strongly-typed `PID_TEMPLATE` summary property.
pub type TemplateSummary = SummaryTemplate;

/// Strongly-typed `SummaryInformation` Template property (`PID_TEMPLATE`) specifying CPU platform and language LCIDs ([MS-MSI]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SummaryTemplate {
    /// Target CPU architecture.
    pub architecture: Architecture,
    /// Numeric language LCIDs (e.g. 1033 for English US).
    pub languages: Vec<u16>,
}

impl SummaryTemplate {
    /// Creates a new [`SummaryTemplate`] with the specified architecture and language IDs.
    ///
    /// # Arguments
    ///
    /// * `architecture` - The [`Architecture`].
    /// * `languages` - Vector of numeric language IDs.
    ///
    /// # Returns
    ///
    /// A new [`SummaryTemplate`].
    #[must_use]
    pub const fn new(architecture: Architecture, languages: Vec<u16>) -> Self {
        Self {
            architecture,
            languages,
        }
    }

    /// Creates a new [`SummaryTemplate`] from strongly-typed [`LanguageId`] values.
    ///
    /// # Arguments
    ///
    /// * `architecture` - Target [`Architecture`].
    /// * `language_ids` - Slice of [`LanguageId`] entries.
    ///
    /// # Returns
    ///
    /// A new [`SummaryTemplate`].
    #[must_use]
    pub fn with_language_ids(architecture: Architecture, language_ids: &[LanguageId]) -> Self {
        Self {
            architecture,
            languages: language_ids.iter().map(|l| l.value()).collect(),
        }
    }

    /// Returns the template's language list as strongly-typed [`LanguageId`] values.
    ///
    /// # Returns
    ///
    /// Vector of [`LanguageId`] entries.
    #[must_use]
    pub fn language_ids(&self) -> Vec<LanguageId> {
        self.languages
            .iter()
            .copied()
            .map(LanguageId::new)
            .collect()
    }

    /// Parses a raw Windows Installer template string into a [`SummaryTemplate`].
    ///
    /// Standard MSI syntax is `[Platform];[Language1],[Language2],...` (e.g. `x64;1033`, `Intel;1033`, or `;1033`).
    /// If multiple platforms are comma-separated (e.g. `Intel,x64;1033`), the primary platform is parsed.
    ///
    /// # Arguments
    ///
    /// * `s` - Template property string.
    ///
    /// # Returns
    ///
    /// A parsed [`SummaryTemplate`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidSummaryTemplate`] if the platform or language IDs cannot be parsed.
    pub fn parse(s: &str) -> Result<Self> {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(MsiError::InvalidSummaryTemplate {
                template: s.to_string(),
                reason: "template string cannot be empty".to_string(),
            });
        }

        let (has_semicolon, platform_str, lang_str) = match trimmed.split_once(';') {
            Some((p, l)) => (true, p.trim(), l.trim()),
            None => (false, "", trimmed),
        };

        let architecture = if platform_str.is_empty() {
            if has_semicolon {
                Architecture::Neutral
            } else {
                Architecture::X86
            }
        } else {
            let primary_platform = platform_str
                .split(',')
                .next()
                .map_or(platform_str, str::trim);
            Architecture::parse(primary_platform).map_err(|e| MsiError::InvalidSummaryTemplate {
                template: s.to_string(),
                reason: format!("{e}"),
            })?
        };

        let mut languages = Vec::new();
        if !lang_str.is_empty() {
            for part in lang_str.split(',') {
                let trimmed_part = part.trim();
                if trimmed_part.is_empty() {
                    continue;
                }
                let lcid =
                    trimmed_part
                        .parse::<u16>()
                        .map_err(|_| MsiError::InvalidSummaryTemplate {
                            template: s.to_string(),
                            reason: format!("invalid numeric language ID '{trimmed_part}'"),
                        })?;
                languages.push(lcid);
            }
        }

        if languages.is_empty() {
            languages.push(1033);
        }

        Ok(Self {
            architecture,
            languages,
        })
    }

    /// Formats this template into the standard Windows Installer template string (e.g. `x64;1033` or `;1033`).
    ///
    /// # Returns
    ///
    /// Formatted template string.
    #[must_use]
    pub fn to_template_string(&self) -> String {
        let langs_str = if self.languages.is_empty() {
            "1033".to_string()
        } else {
            self.languages
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        format!("{};{}", self.architecture.template_name(), langs_str)
    }
}

impl fmt::Display for SummaryTemplate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_template_string())
    }
}

/// Strongly-typed representation of an MSI package's Summary Information stream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SummaryInfo {
    /// ANSI or UTF-8 code page (`PID_CODEPAGE`).
    pub codepage: Option<u16>,
    /// Package title (`PID_TITLE`).
    pub title: Option<String>,
    /// Product subject / name (`PID_SUBJECT`).
    pub subject: Option<String>,
    /// Manufacturer / Author (`PID_AUTHOR`).
    pub author: Option<String>,
    /// Search keywords (`PID_KEYWORDS`).
    pub keywords: Option<String>,
    /// Description comments (`PID_COMMENTS`).
    pub comments: Option<String>,
    /// Target platform and languages string, e.g. `x64;1033` (`PID_TEMPLATE`).
    pub template: Option<String>,
    /// Transform or patch author (`PID_LASTAUTHOR`).
    pub last_author: Option<String>,
    /// Package GUID (`PID_REVNUMBER`).
    pub rev_number: Option<String>,
    /// Administrative installation timestamp (`PID_LASTPRINTED`).
    pub last_printed: Option<u64>,
    /// Package creation timestamp (`PID_CREATE_DTM`).
    pub create_time: Option<u64>,
    /// Package modification timestamp (`PID_LASTSAVE_DTM`).
    pub last_save_time: Option<u64>,
    /// Minimum installer version, e.g. 500 for MSI 5.0 (`PID_PAGECOUNT`).
    pub page_count: Option<i32>,
    /// Package flags (1=compressed, 2=short names, 4=elevation required) (`PID_WORDCOUNT`).
    pub word_count: Option<i32>,
    /// Unused/reserved character count (`PID_CHARCOUNT`).
    pub char_count: Option<i32>,
    /// Authoring application name (`PID_APPNAME`).
    pub app_name: Option<String>,
    /// Security restriction flags (`PID_SECURITY`).
    pub security: Option<i32>,
}

impl SummaryInfo {
    /// Creates an empty [`SummaryInfo`].
    ///
    /// # Returns
    ///
    /// An empty initialized [`SummaryInfo`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the parsed [`SummaryTemplate`] if the `template` property is present and valid.
    ///
    /// # Returns
    ///
    /// An [`Option<SummaryTemplate>`].
    #[must_use]
    pub fn template_summary(&self) -> Option<SummaryTemplate> {
        self.template
            .as_deref()
            .and_then(|t| SummaryTemplate::parse(t).ok())
    }

    /// Sets the `template` property from a [`SummaryTemplate`].
    ///
    /// # Arguments
    ///
    /// * `template` - The [`SummaryTemplate`] to set.
    pub fn set_template_summary(&mut self, template: &SummaryTemplate) {
        self.template = Some(template.to_template_string());
    }

    /// Returns the strongly-typed [`CodePage`] (`PID_CODEPAGE`), if present.
    ///
    /// # Returns
    ///
    /// `Some(CodePage)` when `PID_CODEPAGE` is populated, or `None` otherwise.
    #[must_use]
    pub fn code_page(&self) -> Option<CodePage> {
        self.codepage.map(CodePage::new)
    }

    /// Sets `PID_CODEPAGE` from a strongly-typed [`CodePage`].
    ///
    /// # Arguments
    ///
    /// * `cp` - Target [`CodePage`].
    pub const fn set_code_page(&mut self, cp: CodePage) {
        self.codepage = Some(cp.value());
    }

    /// Returns strongly-typed [`crate::database::tables::SummarySecurityFlags`] (`PID_SECURITY`), if present.
    ///
    /// # Returns
    ///
    /// `Some(SummarySecurityFlags)` when `PID_SECURITY` is populated, or `None` otherwise.
    #[must_use]
    pub fn security_flags(&self) -> Option<crate::database::tables::SummarySecurityFlags> {
        self.security
            .map(crate::database::tables::SummarySecurityFlags::from_bits_retain)
    }

    /// Sets `PID_SECURITY` from strongly-typed [`crate::database::tables::SummarySecurityFlags`].
    ///
    /// # Arguments
    ///
    /// * `flags` - Target security restriction flags.
    pub const fn set_security_flags(
        &mut self,
        flags: crate::database::tables::SummarySecurityFlags,
    ) {
        self.security = Some(flags.bits());
    }

    /// Returns the number of populated summary information properties.
    ///
    /// # Returns
    ///
    /// Count of non-`None` properties in this [`SummaryInfo`].
    #[must_use]
    pub const fn property_count(&self) -> u32 {
        (self.codepage.is_some() as u32)
            .saturating_add(self.title.is_some() as u32)
            .saturating_add(self.subject.is_some() as u32)
            .saturating_add(self.author.is_some() as u32)
            .saturating_add(self.keywords.is_some() as u32)
            .saturating_add(self.comments.is_some() as u32)
            .saturating_add(self.template.is_some() as u32)
            .saturating_add(self.last_author.is_some() as u32)
            .saturating_add(self.rev_number.is_some() as u32)
            .saturating_add(self.last_printed.is_some() as u32)
            .saturating_add(self.create_time.is_some() as u32)
            .saturating_add(self.last_save_time.is_some() as u32)
            .saturating_add(self.page_count.is_some() as u32)
            .saturating_add(self.word_count.is_some() as u32)
            .saturating_add(self.char_count.is_some() as u32)
            .saturating_add(self.app_name.is_some() as u32)
            .saturating_add(self.security.is_some() as u32)
    }

    /// Serializes this [`SummaryInfo`] into standard OLE Property Set binary stream format.
    ///
    /// # Returns
    ///
    /// Byte vector containing the serialized `\005SummaryInformation` stream payload.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut props: Vec<(u32, u32, Vec<u8>)> = Vec::new(); // (propid, vt, raw_val)

        if let Some(cp) = self.codepage {
            props.push((PID_CODEPAGE, VT_I2, cp.to_le_bytes().to_vec()));
        }
        if let Some(ref title) = self.title {
            props.push((PID_TITLE, VT_LPSTR, Self::encode_lpstr(title)));
        }
        if let Some(ref subject) = self.subject {
            props.push((PID_SUBJECT, VT_LPSTR, Self::encode_lpstr(subject)));
        }
        if let Some(ref author) = self.author {
            props.push((PID_AUTHOR, VT_LPSTR, Self::encode_lpstr(author)));
        }
        if let Some(ref keywords) = self.keywords {
            props.push((PID_KEYWORDS, VT_LPSTR, Self::encode_lpstr(keywords)));
        }
        if let Some(ref comments) = self.comments {
            props.push((PID_COMMENTS, VT_LPSTR, Self::encode_lpstr(comments)));
        }
        if let Some(ref template) = self.template {
            props.push((PID_TEMPLATE, VT_LPSTR, Self::encode_lpstr(template)));
        }
        if let Some(ref last_author) = self.last_author {
            props.push((PID_LASTAUTHOR, VT_LPSTR, Self::encode_lpstr(last_author)));
        }
        if let Some(ref rev) = self.rev_number {
            props.push((PID_REVNUMBER, VT_LPSTR, Self::encode_lpstr(rev)));
        }
        if let Some(ts) = self.last_printed {
            props.push((PID_LASTPRINTED, VT_FILETIME, ts.to_le_bytes().to_vec()));
        }
        if let Some(ts) = self.create_time {
            props.push((PID_CREATE_DTM, VT_FILETIME, ts.to_le_bytes().to_vec()));
        }
        if let Some(ts) = self.last_save_time {
            props.push((PID_LASTSAVE_DTM, VT_FILETIME, ts.to_le_bytes().to_vec()));
        }
        if let Some(val) = self.page_count {
            props.push((PID_PAGECOUNT, VT_I4, val.to_le_bytes().to_vec()));
        }
        if let Some(val) = self.word_count {
            props.push((PID_WORDCOUNT, VT_I4, val.to_le_bytes().to_vec()));
        }
        if let Some(val) = self.char_count {
            props.push((PID_CHARCOUNT, VT_I4, val.to_le_bytes().to_vec()));
        }
        if let Some(ref app) = self.app_name {
            props.push((PID_APPNAME, VT_LPSTR, Self::encode_lpstr(app)));
        }
        if let Some(val) = self.security {
            props.push((PID_SECURITY, VT_I4, val.to_le_bytes().to_vec()));
        }

        // Stream layout:
        // 0..28: Header (28 bytes)
        // 28..48: Section entry (20 bytes)
        // 48..: Section body
        let header_len = 48usize;
        let mut section_data = Vec::new();

        let num_props = props.len() as u32;
        // Section header: 4 bytes cbSection, 4 bytes cProperties
        // Followed by property identifier + offset table (8 bytes per property)
        let prop_table_len = ((num_props as usize) * 8).saturating_add(8);
        let mut values_data = Vec::new();
        let mut prop_entries = Vec::new();

        for (propid, vt, raw_val) in props {
            let val_offset = prop_table_len.saturating_add(values_data.len()) as u32;
            prop_entries.extend_from_slice(&propid.to_le_bytes());
            prop_entries.extend_from_slice(&val_offset.to_le_bytes());

            values_data.extend_from_slice(&vt.to_le_bytes());
            values_data.extend_from_slice(&raw_val);
            // Pad value to 4 bytes if not already aligned
            let rem = values_data.len() % 4;
            if rem != 0 {
                values_data.extend_from_slice(&vec![0; 4_usize.saturating_sub(rem)]);
            }
        }

        let section_len = prop_entries
            .len()
            .saturating_add(8)
            .saturating_add(values_data.len()) as u32;
        section_data.extend_from_slice(&section_len.to_le_bytes());
        section_data.extend_from_slice(&num_props.to_le_bytes());
        section_data.extend_from_slice(&prop_entries);
        section_data.extend_from_slice(&values_data);

        let mut output = Vec::with_capacity(header_len.saturating_add(section_data.len()));
        // Header (28 bytes)
        output.extend_from_slice(&OLEPS_BYTE_ORDER.to_le_bytes()); // wByteOrder
        output.extend_from_slice(&0u16.to_le_bytes()); // wFormat
        output.extend_from_slice(&0x0002_0105u32.to_le_bytes()); // dwOSVer
        output.extend_from_slice(&[0u8; 16]); // clsid (null)
        output.extend_from_slice(&1u32.to_le_bytes()); // cSections (1)

        // Section Entry (20 bytes)
        output.extend_from_slice(&FMTID_SUMMARY_INFORMATION); // fmtid
        output.extend_from_slice(&(header_len as u32).to_le_bytes()); // dwOffset

        output.extend_from_slice(&section_data);
        output
    }

    /// Helper to encode a string into `VT_LPSTR` format (4-byte length + string + null byte + padding).
    ///
    /// # Arguments
    ///
    /// * `s` - String value to serialize.
    ///
    /// # Returns
    ///
    /// 4-byte aligned `VT_LPSTR` byte vector.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    fn encode_lpstr(s: &str) -> Vec<u8> {
        let bytes = s.as_bytes();
        let len_with_null = bytes.len().saturating_add(1) as u32;
        let mut buf = Vec::with_capacity(bytes.len().saturating_add(4).saturating_add(1));
        buf.extend_from_slice(&len_with_null.to_le_bytes());
        buf.extend_from_slice(bytes);
        buf.push(0); // null terminator
        let rem = buf.len() % 4;
        if rem != 0 {
            buf.extend_from_slice(&vec![0; 4_usize.saturating_sub(rem)]);
        }
        buf
    }

    /// Parses an OLE Property Set Summary Information stream.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw stream bytes.
    ///
    /// # Returns
    ///
    /// A parsed [`SummaryInfo`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidSummaryInfo`] if the stream header or property set is malformed.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 48 {
            return Err(MsiError::InvalidSummaryInfo {
                reason: format!(
                    "stream truncated: {} bytes (expected at least 48)",
                    bytes.len()
                ),
            });
        }

        let byte_order = crate::error::read_u16_le(bytes, 0);
        if byte_order != OLEPS_BYTE_ORDER {
            return Err(MsiError::InvalidSummaryInfo {
                reason: format!("invalid byte order mark 0x{byte_order:04X}"),
            });
        }

        let num_sections = crate::error::read_u32_le(bytes, 24);
        if num_sections == 0 {
            return Err(MsiError::InvalidSummaryInfo {
                reason: "zero sections in property set".to_string(),
            });
        }

        let section_offset = crate::error::read_u32_le(bytes, 44) as usize;
        if section_offset >= bytes.len() {
            return Err(MsiError::InvalidSummaryInfo {
                reason: "section offset extends beyond stream boundary".to_string(),
            });
        }

        let section_bytes = bytes.get(section_offset..).unwrap_or_default();
        if section_bytes.len() < 8 {
            return Err(MsiError::InvalidSummaryInfo {
                reason: "section header truncated".to_string(),
            });
        }

        let num_props = crate::error::read_u32_le(section_bytes, 4) as usize;

        let mut summary = Self::new();
        for i in 0..num_props {
            let entry_offset = i.saturating_mul(8).saturating_add(8);
            if entry_offset.saturating_add(8) > section_bytes.len() {
                break;
            }
            let propid = u32::from_le_bytes([
                section_bytes.get(entry_offset).copied().unwrap_or_default(),
                section_bytes
                    .get(entry_offset.saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
                section_bytes
                    .get(entry_offset.saturating_add(2))
                    .copied()
                    .unwrap_or_default(),
                section_bytes
                    .get(entry_offset.saturating_add(3))
                    .copied()
                    .unwrap_or_default(),
            ]);
            let prop_offset = u32::from_le_bytes([
                section_bytes
                    .get(entry_offset.saturating_add(4))
                    .copied()
                    .unwrap_or_default(),
                section_bytes
                    .get(entry_offset.saturating_add(5))
                    .copied()
                    .unwrap_or_default(),
                section_bytes
                    .get(entry_offset.saturating_add(6))
                    .copied()
                    .unwrap_or_default(),
                section_bytes
                    .get(entry_offset.saturating_add(7))
                    .copied()
                    .unwrap_or_default(),
            ]) as usize;

            if prop_offset + 4 > section_bytes.len() {
                continue;
            }

            let vt = u32::from_le_bytes([
                section_bytes.get(prop_offset).copied().unwrap_or_default(),
                section_bytes
                    .get(prop_offset + 1)
                    .copied()
                    .unwrap_or_default(),
                section_bytes
                    .get(prop_offset + 2)
                    .copied()
                    .unwrap_or_default(),
                section_bytes
                    .get(prop_offset + 3)
                    .copied()
                    .unwrap_or_default(),
            ]);
            summary.apply_parsed_property(
                propid,
                vt,
                section_bytes.get(prop_offset + 4..).unwrap_or_default(),
            );
        }

        Ok(summary)
    }

    /// Applies a single decoded OLE property value onto `self`.
    ///
    /// # Arguments
    ///
    /// * `propid` - OLE property identifier (`PID_*`).
    /// * `vt` - Variant type tag (`VT_I2`, `VT_I4`, `VT_FILETIME`, `VT_LPSTR`).
    /// * `val_bytes` - Raw property payload slice following the 4-byte `vt` tag.
    fn apply_parsed_property(&mut self, propid: u32, vt: u32, val_bytes: &[u8]) {
        match vt {
            VT_I2 if val_bytes.len() >= 2 && propid == PID_CODEPAGE => {
                self.codepage = Some(crate::error::read_u16_le(val_bytes, 0));
            }
            VT_I4 if val_bytes.len() >= 4 => {
                let val = crate::error::read_i32_le(val_bytes, 0);
                match propid {
                    PID_PAGECOUNT => self.page_count = Some(val),
                    PID_WORDCOUNT => self.word_count = Some(val),
                    PID_CHARCOUNT => self.char_count = Some(val),
                    PID_SECURITY => self.security = Some(val),
                    _ => {}
                }
            }
            VT_FILETIME if val_bytes.len() >= 8 => {
                let mut ts = [0u8; 8];
                ts.copy_from_slice(val_bytes.get(0..8).unwrap_or_default());
                let val = u64::from_le_bytes(ts);
                match propid {
                    PID_LASTPRINTED => self.last_printed = Some(val),
                    PID_CREATE_DTM => self.create_time = Some(val),
                    PID_LASTSAVE_DTM => self.last_save_time = Some(val),
                    _ => {}
                }
            }
            VT_LPSTR if val_bytes.len() >= 4 => {
                self.apply_lpstr_property(propid, val_bytes);
            }
            _ => {}
        }
    }

    /// Decodes and assigns a `VT_LPSTR` OLE summary property value.
    ///
    /// # Arguments
    ///
    /// * `propid` - OLE string property identifier (`PID_TITLE`..`PID_APPNAME`).
    /// * `val_bytes` - Length-prefixed byte payload (`>= 4` bytes).
    fn apply_lpstr_property(&mut self, propid: u32, val_bytes: &[u8]) {
        let str_len = crate::error::read_u32_le(val_bytes, 0) as usize;
        let text_end = (4 + str_len).min(val_bytes.len());
        let raw_text = val_bytes.get(4..text_end).unwrap_or_default();
        let clean_text = if raw_text.ends_with(&[0]) {
            raw_text
                .get(0..raw_text.len().saturating_sub(1))
                .unwrap_or_default()
        } else {
            raw_text
        };
        let val = String::from_utf8_lossy(clean_text).to_string();
        match propid {
            PID_TITLE => self.title = Some(val),
            PID_SUBJECT => self.subject = Some(val),
            PID_AUTHOR => self.author = Some(val),
            PID_KEYWORDS => self.keywords = Some(val),
            PID_COMMENTS => self.comments = Some(val),
            PID_TEMPLATE => self.template = Some(val),
            PID_LASTAUTHOR => self.last_author = Some(val),
            PID_REVNUMBER => self.rev_number = Some(val),
            PID_APPNAME => self.app_name = Some(val),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests serialization and parsing roundtrip of complete [`SummaryInfo`].
    #[test]
    fn test_summary_info_roundtrip() {
        let mut info = SummaryInfo::new();
        info.codepage = Some(1252);
        info.title = Some("Installation Database".to_string());
        info.subject = Some("Sample Product".to_string());
        info.author = Some("Acme Corp".to_string());
        info.keywords = Some("Installer, MSI".to_string());
        info.comments = Some("Product Description".to_string());
        info.template = Some("x64;1033".to_string());
        info.last_author = Some("Packager".to_string());
        info.rev_number = Some("{12345678-1234-1234-1234-1234567890AB}".to_string());
        info.last_printed = Some(100_000);
        info.create_time = Some(200_000);
        info.last_save_time = Some(300_000);
        info.page_count = Some(500);
        info.word_count = Some(2);
        info.char_count = Some(0);
        info.app_name = Some("msi-rs".to_string());
        info.security = Some(0);
        assert_eq!(info.property_count(), 17);

        let bytes = info.to_bytes();
        let parsed_res = SummaryInfo::parse(&bytes);
        assert_eq!(parsed_res, Ok(info));

        // Also test empty SummaryInfo roundtrip (covers None branches in to_bytes)
        let empty_info = SummaryInfo::default();
        assert_eq!(empty_info.property_count(), 0);
        let empty_bytes = empty_info.to_bytes();
        let parsed_empty = SummaryInfo::parse(&empty_bytes);
        assert_eq!(parsed_empty, Ok(empty_info));
    }

    /// Tests summary information error handling for truncated or corrupted streams.
    #[test]
    fn test_summary_info_errors() {
        // Truncated (< 48 bytes)
        assert!(SummaryInfo::parse(&[0; 20]).is_err());

        // Bad byte order
        let mut bad_bo = [0u8; 48];
        bad_bo[0] = 0x00;
        bad_bo[1] = 0x00;
        assert!(SummaryInfo::parse(&bad_bo).is_err());

        // Zero sections
        let mut zero_sections = [0u8; 48];
        zero_sections[0] = 0xFE;
        zero_sections[1] = 0xFF; // Valid OLEPS byte order
        zero_sections[24] = 0; // 0 sections
        assert!(SummaryInfo::parse(&zero_sections).is_err());

        // Section offset out of bounds
        let mut oob_sec = [0u8; 48];
        oob_sec[0] = 0xFE;
        oob_sec[1] = 0xFF;
        oob_sec[24] = 1; // 1 section
        oob_sec[44] = 0xFF; // Section offset = 0xFF000000
        assert!(SummaryInfo::parse(&oob_sec).is_err());

        // Section header truncated (< 8 bytes)
        let mut trunc_sec_hdr = vec![0u8; 50];
        crate::error::slice_set(trunc_sec_hdr.as_mut(), 0, 0xFE);
        crate::error::slice_set(trunc_sec_hdr.as_mut(), 1, 0xFF);
        crate::error::slice_set(trunc_sec_hdr.as_mut(), 24, 1);
        crate::error::slice_set(trunc_sec_hdr.as_mut(), 44, 48); // section starts at 48, so section_bytes.len() is 2 (< 8)
        assert!(SummaryInfo::parse(&trunc_sec_hdr).is_err());

        // Synthesize valid stream with unknown property types and partial entries
        let mut custom_stream = vec![0u8; 48];
        crate::error::slice_set(custom_stream.as_mut(), 0, 0xFE);
        crate::error::slice_set(custom_stream.as_mut(), 1, 0xFF);
        crate::error::slice_set(custom_stream.as_mut(), 24, 1);
        crate::error::slice_set(custom_stream.as_mut(), 44, 48); // Section offset = 48

        // Section header: cbSection = 120, cProperties = 6
        let mut section = Vec::new();
        section.extend_from_slice(&120u32.to_le_bytes());
        section.extend_from_slice(&6u32.to_le_bytes());

        // Entry 0: propid 0x9999 (unknown), offset 64 (in section) -> vt 0x9999 (unknown)
        section.extend_from_slice(&0x9999u32.to_le_bytes());
        section.extend_from_slice(&64u32.to_le_bytes());

        // Entry 1: propid 0x8888, offset out of bounds
        section.extend_from_slice(&0x8888u32.to_le_bytes());
        section.extend_from_slice(&500u32.to_le_bytes());

        // Entry 2: propid 0x7777 (unknown I4), offset 72
        section.extend_from_slice(&0x7777u32.to_le_bytes());
        section.extend_from_slice(&72u32.to_le_bytes());

        // Entry 3: propid 0x6666 (unknown FILETIME), offset 80
        section.extend_from_slice(&0x6666u32.to_le_bytes());
        section.extend_from_slice(&80u32.to_le_bytes());

        // Entry 4: propid 0x5555 (unknown LPSTR without null terminator), offset 92
        section.extend_from_slice(&0x5555u32.to_le_bytes());
        section.extend_from_slice(&92u32.to_le_bytes());

        // Entry 5: propid 0x1111 (VT_I2 with non-codepage propid), offset 104
        section.extend_from_slice(&0x1111u32.to_le_bytes());
        section.extend_from_slice(&104u32.to_le_bytes());

        // Pad up to offset 64 in section
        while section.len() < 64 {
            section.push(0);
        }
        // At offset 64: unknown vt
        section.extend_from_slice(&0x9999u32.to_le_bytes());
        section.extend_from_slice(&[1, 2, 3, 4]);

        // At offset 72: VT_I4 with unknown propid
        section.extend_from_slice(&VT_I4.to_le_bytes());
        section.extend_from_slice(&42i32.to_le_bytes());

        // At offset 80: VT_FILETIME with unknown propid
        section.extend_from_slice(&VT_FILETIME.to_le_bytes());
        section.extend_from_slice(&12345u64.to_le_bytes());

        // At offset 92: VT_LPSTR without trailing null
        section.extend_from_slice(&VT_LPSTR.to_le_bytes());
        section.extend_from_slice(&4u32.to_le_bytes()); // string len 4
        section.extend_from_slice(b"test"); // no trailing 0

        // At offset 104: VT_I2 with non-codepage propid
        section.extend_from_slice(&VT_I2.to_le_bytes());
        section.extend_from_slice(&42u16.to_le_bytes());

        custom_stream.extend_from_slice(&section);
        let parsed_custom = SummaryInfo::parse(&custom_stream);
        assert!(parsed_custom.is_ok());

        // Also test entry offset overflow: cProperties = 1000 but stream ends
        let mut entry_overflow = vec![0u8; 48];
        crate::error::slice_set(entry_overflow.as_mut(), 0, 0xFE);
        crate::error::slice_set(entry_overflow.as_mut(), 1, 0xFF);
        crate::error::slice_set(entry_overflow.as_mut(), 24, 1);
        crate::error::slice_set(entry_overflow.as_mut(), 44, 48);
        entry_overflow.extend_from_slice(&100u32.to_le_bytes());
        entry_overflow.extend_from_slice(&1000u32.to_le_bytes());
        assert!(SummaryInfo::parse(&entry_overflow).is_ok());
    }

    /// Tests parsing properties whose value bytes are truncated near the end of the section.
    #[test]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    fn test_summary_info_truncated_property_payloads() {
        for (vt, extra_bytes) in [(VT_I2, 1), (VT_I4, 2), (VT_FILETIME, 4), (VT_LPSTR, 2)] {
            let mut stream = vec![0u8; 48];
            crate::error::slice_set(stream.as_mut(), 0, 0xFE);
            crate::error::slice_set(stream.as_mut(), 1, 0xFF);
            crate::error::slice_set(stream.as_mut(), 24, 1);
            crate::error::slice_set(stream.as_mut(), 44, 48);

            let section_len = 16 + 4 + extra_bytes;
            let mut section = Vec::new();
            section.extend_from_slice(&(section_len as u32).to_le_bytes());
            section.extend_from_slice(&1u32.to_le_bytes()); // 1 property
            section.extend_from_slice(&PID_TITLE.to_le_bytes());
            section.extend_from_slice(&16u32.to_le_bytes()); // offset 16

            section.extend_from_slice(&vt.to_le_bytes());
            section.extend_from_slice(&vec![0u8; extra_bytes]);

            stream.extend_from_slice(&section);
            assert!(SummaryInfo::parse(&stream).is_ok());
        }
    }

    /// Verifies [`Bitness`] and [`ComponentBitnessRule`] parsing, formatting, and resolution.
    fn assert_bitness_and_component_rules() {
        assert_eq!(Bitness::default(), Bitness::Bit32);
        assert!(Bitness::Bit32.is_32bit());
        assert!(!Bitness::Bit32.is_64bit());
        assert!(Bitness::Bit64.is_64bit());
        assert!(!Bitness::Bit64.is_32bit());
        assert!(!Bitness::Neutral.is_32bit());
        assert!(!Bitness::Neutral.is_64bit());
        assert_eq!(format!("{}", Bitness::Bit32), "32-bit");
        assert_eq!(format!("{}", Bitness::Bit64), "64-bit");
        assert_eq!(format!("{}", Bitness::Neutral), "neutral");

        assert_eq!(
            ComponentBitnessRule::default(),
            ComponentBitnessRule::Default
        );
        assert_eq!(format!("{}", ComponentBitnessRule::Default), "default");
        assert_eq!(format!("{}", ComponentBitnessRule::Always32), "always32");
        assert_eq!(format!("{}", ComponentBitnessRule::Always64), "always64");
        assert_eq!(
            "default".parse::<ComponentBitnessRule>(),
            Ok(ComponentBitnessRule::Default)
        );
        assert_eq!(
            "always32".parse::<ComponentBitnessRule>(),
            Ok(ComponentBitnessRule::Always32)
        );
        assert_eq!(
            "always64".parse::<ComponentBitnessRule>(),
            Ok(ComponentBitnessRule::Always64)
        );
        assert!("bad".parse::<ComponentBitnessRule>().is_err());
        assert_eq!(
            ComponentBitnessRule::parse_from_attributes("Component", None, None),
            Ok(ComponentBitnessRule::Default)
        );
        assert_eq!(
            ComponentBitnessRule::parse_from_attributes("Component", Some("yes"), None),
            Ok(ComponentBitnessRule::Always64)
        );
        assert_eq!(
            ComponentBitnessRule::parse_from_attributes("Component", Some("no"), None),
            Ok(ComponentBitnessRule::Always32)
        );
        assert!(
            ComponentBitnessRule::parse_from_attributes("Component", Some("invalid"), None)
                .is_err()
        );
        assert!(ComponentBitnessRule::Default.resolve_is_64bit(Architecture::X64));
        assert!(!ComponentBitnessRule::Default.resolve_is_64bit(Architecture::X86));
        assert!(ComponentBitnessRule::Always64.resolve_is_64bit(Architecture::X86));
        assert!(!ComponentBitnessRule::Always32.resolve_is_64bit(Architecture::X64));
    }

    /// Verifies [`Architecture`] alias parsing, [`LanguageId`], and [`InstallerVersion`] invariants.
    fn assert_architecture_aliases_and_versions() {
        for alias in [
            "x86", "intel", "i386", "i586", "i686", "ia32", "win32", "  X86  ",
        ] {
            assert_eq!(Architecture::parse(alias), Ok(Architecture::X86));
            assert_eq!(alias.trim().parse::<Architecture>(), Ok(Architecture::X86));
        }
        for alias in [
            "arm",
            "armv7",
            "armv7l",
            "arm32",
            "thumbv7neon",
            "armnt",
            "ARM",
        ] {
            assert_eq!(Architecture::parse(alias), Ok(Architecture::Arm));
            assert_eq!(alias.trim().parse::<Architecture>(), Ok(Architecture::Arm));
        }
        for alias in ["x64", "x86_64", "amd64", "em64t", "win64", "X64"] {
            assert_eq!(Architecture::parse(alias), Ok(Architecture::X64));
        }
        for alias in ["arm64", "aarch64", "arm64ec", "ARM64"] {
            assert_eq!(Architecture::parse(alias), Ok(Architecture::Arm64));
        }
        for alias in ["ia64", "intel64", "itanium", "IA64"] {
            assert_eq!(Architecture::parse(alias), Ok(Architecture::Ia64));
        }
        for alias in ["neutral", "all", "any", "msil", "NEUTRAL"] {
            assert_eq!(Architecture::parse(alias), Ok(Architecture::Neutral));
        }
        assert!(Architecture::parse("unknown_arch").is_err());
        assert!(Architecture::parse("mips").is_err());

        assert_eq!(LanguageId::default(), LanguageId::EN_US);
        assert_eq!(LanguageId::NEUTRAL.value(), 0);
        assert_eq!(LanguageId::EN_US.value(), 1033);
        let lang_from_u16 = LanguageId::from(1036u16);
        assert_eq!(u16::from(lang_from_u16), 1036u16);
        assert_eq!(format!("{lang_from_u16}"), "1036");
        assert_eq!("1033".parse::<LanguageId>(), Ok(LanguageId::EN_US));
        assert!("not_a_lang".parse::<LanguageId>().is_err());

        assert_eq!(InstallerVersion::default(), InstallerVersion::MSI_20);
        assert_eq!(InstallerVersion::new_unchecked(150).value(), 150);
        assert_eq!(format!("{}", InstallerVersion::MSI_50), "500");
        assert_eq!(InstallerVersion::new(200), Ok(InstallerVersion::MSI_20));
        assert!(InstallerVersion::new(50).is_err());
        assert_eq!(
            InstallerVersion::effective_for_architecture(None, Architecture::X86),
            InstallerVersion::MSI_20
        );
        assert_eq!(
            InstallerVersion::effective_for_architecture(None, Architecture::Arm64),
            InstallerVersion::MSI_50
        );
        assert_eq!(
            InstallerVersion::effective_for_architecture(
                Some(InstallerVersion::MSI_10),
                Architecture::X64
            ),
            InstallerVersion::MSI_20
        );
        assert_eq!(
            InstallerVersion::effective_for_architecture(
                Some(InstallerVersion::MSI_40),
                Architecture::X64
            ),
            InstallerVersion::MSI_40
        );
        assert!(InstallerVersion::MSI_20
            .validate_for_architecture(Architecture::X64)
            .is_ok());
        assert!(InstallerVersion::MSI_20
            .validate_for_architecture(Architecture::Arm64)
            .is_err());
    }

    /// Tests [`Architecture`], [`Bitness`], [`LanguageId`], and [`InstallerVersion`] parsing, canonical template names, display, and bitness.
    #[test]
    fn test_architecture() {
        assert_bitness_and_component_rules();

        assert_eq!(Architecture::default(), Architecture::X86);
        assert_eq!(Architecture::X86.bitness(), Bitness::Bit32);
        assert_eq!(Architecture::Arm.bitness(), Bitness::Bit32);
        assert_eq!(Architecture::X64.bitness(), Bitness::Bit64);
        assert_eq!(Architecture::Arm64.bitness(), Bitness::Bit64);
        assert_eq!(Architecture::Ia64.bitness(), Bitness::Bit64);
        assert_eq!(Architecture::Neutral.bitness(), Bitness::Neutral);

        assert!(!Architecture::X86.is_64_bit());
        assert!(!Architecture::X86.is_64bit());
        assert!(Architecture::X86.is_32bit());
        assert!(!Architecture::Arm.is_64_bit());
        assert!(Architecture::Arm.is_32bit());
        assert!(Architecture::X64.is_64_bit());
        assert!(Architecture::X64.is_64bit());
        assert!(!Architecture::X64.is_32bit());
        assert!(Architecture::Arm64.is_64_bit());
        assert!(Architecture::Ia64.is_64_bit());
        assert!(!Architecture::Neutral.is_64_bit());
        assert!(!Architecture::Neutral.is_32bit());

        assert_eq!(Architecture::X86.template_name(), "Intel");
        assert_eq!(Architecture::Arm.template_name(), "Arm");
        assert_eq!(Architecture::X64.template_name(), "x64");
        assert_eq!(Architecture::Arm64.template_name(), "Arm64");
        assert_eq!(Architecture::Ia64.template_name(), "Intel64");
        assert_eq!(Architecture::Neutral.template_name(), "");
        assert_eq!(Architecture::Neutral.as_template_str(), "");

        assert_eq!(Architecture::X86.as_str(), "x86");
        assert_eq!(Architecture::Arm.as_str(), "arm");
        assert_eq!(Architecture::X64.as_str(), "x64");
        assert_eq!(Architecture::Arm64.as_str(), "arm64");
        assert_eq!(Architecture::Ia64.as_str(), "ia64");
        assert_eq!(Architecture::Neutral.as_str(), "neutral");
        assert_eq!(Architecture::Neutral.as_wix_str(), "neutral");

        assert_eq!(Architecture::X86.as_wix_short_str(), "x86");
        assert_eq!(Architecture::Arm.as_wix_short_str(), "arm");
        assert_eq!(Architecture::X64.as_wix_short_str(), "x64");
        assert_eq!(Architecture::Arm64.as_wix_short_str(), "a64");
        assert_eq!(Architecture::Ia64.as_wix_short_str(), "ia64");
        assert_eq!(Architecture::Neutral.as_wix_short_str(), "neu");

        assert_eq!(Architecture::X86.min_installer_version(), 100);
        assert_eq!(Architecture::Neutral.min_installer_version(), 100);
        assert_eq!(Architecture::X64.min_installer_version(), 200);
        assert_eq!(Architecture::Ia64.min_installer_version(), 200);
        assert_eq!(Architecture::Arm.min_installer_version(), 500);
        assert_eq!(Architecture::Arm64.min_installer_version(), 500);

        assert_eq!(
            Architecture::X86.default_program_files_folder_id(),
            "ProgramFilesFolder"
        );
        assert_eq!(
            Architecture::X64.default_program_files_folder_id(),
            "ProgramFiles64Folder"
        );
        assert_eq!(
            Architecture::X86.default_common_files_folder_id(),
            "CommonFilesFolder"
        );
        assert_eq!(
            Architecture::Arm64.default_common_files_folder_id(),
            "CommonFiles64Folder"
        );
        assert_eq!(Architecture::X86.default_system_folder_id(), "SystemFolder");
        assert_eq!(
            Architecture::X64.default_system_folder_id(),
            "System64Folder"
        );
        assert_eq!(format!("{}", Architecture::X64), "x64");
        assert_eq!(format!("{}", Architecture::Arm), "arm");
        assert_eq!(format!("{}", Architecture::Neutral), "neutral");

        assert_architecture_aliases_and_versions();
    }

    /// Tests [`SummaryTemplate`] parsing, formatting, and [`SummaryInfo`] integration.
    #[test]
    fn test_summary_template() {
        let t1 = SummaryTemplate::new(Architecture::X64, vec![1033]);
        assert_eq!(t1.to_template_string(), "x64;1033");
        assert_eq!(format!("{t1}"), "x64;1033");

        let t_with_ids =
            TemplateSummary::with_language_ids(Architecture::Arm64, &[LanguageId::EN_US]);
        assert_eq!(t_with_ids.language_ids(), vec![LanguageId::EN_US]);
        assert_eq!(t_with_ids.to_template_string(), "Arm64;1033");

        let t2 = SummaryTemplate::parse("x64;1033");
        assert_eq!(t2, Ok(SummaryTemplate::new(Architecture::X64, vec![1033])));

        let t_intel = SummaryTemplate::parse("Intel;1033");
        assert_eq!(
            t_intel,
            Ok(SummaryTemplate::new(Architecture::X86, vec![1033]))
        );

        let t_multi_platform = SummaryTemplate::parse("Intel,x64;1033");
        assert_eq!(
            t_multi_platform,
            Ok(SummaryTemplate::new(Architecture::X86, vec![1033]))
        );

        let t_empty_arch = SummaryTemplate::parse(";1033");
        assert_eq!(
            t_empty_arch,
            Ok(SummaryTemplate::new(Architecture::Neutral, vec![1033]))
        );
        assert_eq!(
            t_empty_arch.map(|t| t.to_template_string()),
            Ok(";1033".to_string())
        );

        let t_multi = SummaryTemplate::parse("x64;1033,1036");
        assert_eq!(
            t_multi,
            Ok(SummaryTemplate::new(Architecture::X64, vec![1033, 1036]))
        );
        assert_eq!(
            t_multi.map(|t| t.to_template_string()),
            Ok("x64;1033,1036".to_string())
        );

        let t_multi_empty_part = SummaryTemplate::parse("x64;1033,,1036");
        assert_eq!(
            t_multi_empty_part,
            Ok(SummaryTemplate::new(Architecture::X64, vec![1033, 1036]))
        );

        let t_only_num = SummaryTemplate::parse("1033");
        assert_eq!(
            t_only_num,
            Ok(SummaryTemplate::new(Architecture::X86, vec![1033]))
        );

        let t_no_lang = SummaryTemplate::parse("x64;");
        assert_eq!(
            t_no_lang,
            Ok(SummaryTemplate::new(Architecture::X64, vec![1033]))
        );

        let t_empty_langs = SummaryTemplate::new(Architecture::Arm64, vec![]);
        assert_eq!(t_empty_langs.to_template_string(), "Arm64;1033");

        // Error branches
        assert!(SummaryTemplate::parse("").is_err());
        assert!(SummaryTemplate::parse("   ").is_err());
        assert!(SummaryTemplate::parse("invalidarch;1033").is_err());
        assert!(SummaryTemplate::parse("x64;notanumber").is_err());

        // SummaryInfo integration
        let mut info = SummaryInfo::default();
        assert_eq!(info.template_summary(), None);

        info.set_template_summary(&t1);
        assert_eq!(info.template, Some("x64;1033".to_string()));
        assert_eq!(info.template_summary(), Some(t1));

        info.template = Some("invalid_template".to_string());
        assert_eq!(info.template_summary(), None);

        // CodePage & SummaryInfo typed accessors
        let cp_def = CodePage::default();
        assert_eq!(cp_def, CodePage::WINDOWS_1252);
        assert!(!cp_def.is_utf8());
        assert!(CodePage::UTF8.is_utf8());
        assert_eq!(u16::from(CodePage::from(65001_u16)), 65001);
        assert_eq!(CodePage::UTF8.to_string(), "65001");
        assert_eq!("1252".parse::<CodePage>(), Ok(CodePage::WINDOWS_1252));
        assert!("bad_cp".parse::<CodePage>().is_err());

        assert_eq!(InstallerVersion::from(200_u16), InstallerVersion::MSI_20);
        assert_eq!(InstallerVersion::from(500_i32), InstallerVersion::MSI_50);
        assert_eq!(i32::from(InstallerVersion::MSI_50), 500);

        assert_eq!(info.code_page(), None);
        info.set_code_page(CodePage::UTF8);
        assert_eq!(info.code_page(), Some(CodePage::UTF8));

        assert_eq!(info.security_flags(), None);
        info.set_security_flags(crate::database::tables::SummarySecurityFlags::READ_ONLY_ENFORCED);
        assert_eq!(
            info.security_flags(),
            Some(crate::database::tables::SummarySecurityFlags::READ_ONLY_ENFORCED)
        );
    }
}
