//! Host-independent PE, ELF, Mach-O, and TrueType/OpenType binary metadata inspectors.

use crate::database::summary_info::Architecture;

/// Strongly-typed COFF/PE `IMAGE_FILE_HEADER.Machine` identifier (`[MS-PECOFF]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PeMachineType {
    /// Intel 386 (`IMAGE_FILE_MACHINE_I386 = 0x014C`).
    I386,
    /// x64 / AMD64 (`IMAGE_FILE_MACHINE_AMD64 = 0x8664`).
    Amd64,
    /// ARM Thumb-2 Little-Endian (`IMAGE_FILE_MACHINE_ARMNT = 0x01C4`, `0x01C0`, `0x01C2`).
    ArmNt,
    /// ARM64 Little-Endian (`IMAGE_FILE_MACHINE_ARM64 = 0xAA64`).
    Arm64,
    /// ARM64EC (`IMAGE_FILE_MACHINE_ARM64EC = 0xA641`).
    Arm64Ec,
    /// Intel Itanium (`IMAGE_FILE_MACHINE_IA64 = 0x0200`).
    Ia64,
    /// Unrecognized COFF machine constant.
    Unknown(u16),
}

impl PeMachineType {
    /// Parses a raw 16-bit COFF `Machine` constant into [`PeMachineType`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw little-endian `u16` COFF machine value.
    ///
    /// # Returns
    ///
    /// Corresponding [`PeMachineType`].
    #[must_use]
    pub const fn from_raw(raw: u16) -> Self {
        match raw {
            0x014C => Self::I386,
            0x8664 => Self::Amd64,
            0x01C0 | 0x01C2 | 0x01C4 => Self::ArmNt,
            0xAA64 => Self::Arm64,
            0xA641 => Self::Arm64Ec,
            0x0200 => Self::Ia64,
            other => Self::Unknown(other),
        }
    }

    /// Returns the raw 16-bit COFF `Machine` constant.
    ///
    /// # Returns
    ///
    /// Raw `u16` machine value.
    #[must_use]
    pub const fn to_raw(self) -> u16 {
        match self {
            Self::I386 => 0x014C,
            Self::Amd64 => 0x8664,
            Self::ArmNt => 0x01C4,
            Self::Arm64 => 0xAA64,
            Self::Arm64Ec => 0xA641,
            Self::Ia64 => 0x0200,
            Self::Unknown(v) => v,
        }
    }

    /// Maps this PE machine type to a Windows Installer [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Some(Architecture)` for known PE machine types; `None` for `Unknown`.
    #[must_use]
    pub const fn architecture(self) -> Option<Architecture> {
        match self {
            Self::I386 => Some(Architecture::X86),
            Self::Amd64 => Some(Architecture::X64),
            Self::ArmNt => Some(Architecture::Arm),
            Self::Arm64 | Self::Arm64Ec => Some(Architecture::Arm64),
            Self::Ia64 => Some(Architecture::Ia64),
            Self::Unknown(_) => None,
        }
    }

    /// Returns the `MsiAssemblyName` `processorArchitecture` string for this machine type.
    ///
    /// # Returns
    ///
    /// Canonical `processorArchitecture` attribute value (`"x86"`, `"amd64"`, `"arm"`, `"arm64"`, `"ia64"`, or `"neutral"`).
    #[must_use]
    pub const fn processor_architecture_str(self) -> &'static str {
        match self {
            Self::I386 => "x86",
            Self::Amd64 => "amd64",
            Self::ArmNt => "arm",
            Self::Arm64 | Self::Arm64Ec => "arm64",
            Self::Ia64 => "ia64",
            Self::Unknown(_) => "neutral",
        }
    }
}

/// Strongly-typed ELF `e_machine` identifier for cross-platform POSIX payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElfMachineType {
    /// Intel 80386 (`EM_386 = 3`).
    Em386,
    /// AMD x86-64 (`EM_X86_64 = 62`).
    EmX86_64,
    /// ARM 32-bit (`EM_ARM = 40`).
    EmArm,
    /// ARM 64-bit (`EM_AARCH64 = 183`).
    EmAarch64,
    /// Intel IA-64 (`EM_IA_64 = 50`).
    EmIa64,
    /// RISC-V (`EM_RISCV = 243`).
    EmRiscv,
    /// `PowerPC` 64-bit (`EM_PPC64 = 21`).
    EmPpc64,
    /// IBM S/390 (`EM_S390 = 22`).
    EmS390,
    /// `LoongArch` (`EM_LOONGARCH = 258`).
    EmLoongArch,
    /// Unrecognized ELF machine value.
    Unknown(u16),
}

impl ElfMachineType {
    /// Parses a raw 16-bit ELF `e_machine` value into [`ElfMachineType`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw `u16` ELF `e_machine` constant.
    ///
    /// # Returns
    ///
    /// Parsed [`ElfMachineType`].
    #[must_use]
    pub const fn from_raw(raw: u16) -> Self {
        match raw {
            3 => Self::Em386,
            62 => Self::EmX86_64,
            40 => Self::EmArm,
            183 => Self::EmAarch64,
            50 => Self::EmIa64,
            243 => Self::EmRiscv,
            21 => Self::EmPpc64,
            22 => Self::EmS390,
            258 => Self::EmLoongArch,
            other => Self::Unknown(other),
        }
    }

    /// Maps this ELF machine type to an [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Some(Architecture)` for recognized ELF machine types; `None` for `Unknown`.
    #[must_use]
    pub const fn architecture(self) -> Option<Architecture> {
        match self {
            Self::Em386 => Some(Architecture::X86),
            Self::EmX86_64 => Some(Architecture::X64),
            Self::EmArm => Some(Architecture::Arm),
            Self::EmAarch64 => Some(Architecture::Arm64),
            Self::EmIa64 => Some(Architecture::Ia64),
            Self::EmRiscv | Self::EmPpc64 | Self::EmS390 | Self::EmLoongArch => {
                Some(Architecture::Neutral)
            }
            Self::Unknown(_) => None,
        }
    }
}

/// Strongly-typed Mach-O `cputype` identifier for macOS/Darwin binary payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MachOCpuType {
    /// 32-bit x86 (`CPU_TYPE_X86 = 7`).
    X86,
    /// 64-bit x86-64 (`CPU_TYPE_X86_64 = 0x0100_0007`).
    X86_64,
    /// 32-bit ARM (`CPU_TYPE_ARM = 12`).
    Arm,
    /// 64-bit ARM64 (`CPU_TYPE_ARM64 = 0x0100_000C`).
    Arm64,
    /// Universal (`FAT_MAGIC = 0xCAFE_BABE`).
    Universal,
    /// Unrecognized Mach-O `cputype`.
    Unknown(u32),
}

impl MachOCpuType {
    /// Parses a raw 32-bit Mach-O `cputype` value into [`MachOCpuType`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw `u32` Mach-O `cputype`.
    ///
    /// # Returns
    ///
    /// Parsed [`MachOCpuType`].
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        match raw {
            7 => Self::X86,
            0x0100_0007 => Self::X86_64,
            12 => Self::Arm,
            0x0100_000C => Self::Arm64,
            0xCAFE_BABE => Self::Universal,
            other => Self::Unknown(other),
        }
    }

    /// Maps this Mach-O CPU type to an [`Architecture`].
    ///
    /// # Returns
    ///
    /// `Some(Architecture)` for recognized CPU types; `None` for `Unknown`.
    #[must_use]
    pub const fn architecture(self) -> Option<Architecture> {
        match self {
            Self::X86 => Some(Architecture::X86),
            Self::X86_64 => Some(Architecture::X64),
            Self::Arm => Some(Architecture::Arm),
            Self::Arm64 => Some(Architecture::Arm64),
            Self::Universal => Some(Architecture::Neutral),
            Self::Unknown(_) => None,
        }
    }
}

/// Extracted metadata from a Portable Executable (`PE32` or `PE32+`) binary header and resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeMetadata {
    /// COFF machine type (`IMAGE_FILE_HEADER.Machine`).
    pub machine: PeMachineType,
    /// Resolved Windows Installer [`Architecture`].
    pub architecture: Option<Architecture>,
    /// Whether the optional header uses `PE32+` (64-bit, magic `0x020B`).
    pub is_pe32_plus: bool,
    /// Whether the image contains a .NET CLR COM Descriptor directory (entry 14).
    pub is_clr_assembly: bool,
    /// Extracted `VS_FIXEDFILEINFO` file version string (if present).
    pub version: Option<String>,
    /// Extracted `VS_FIXEDFILEINFO` language LCID string (if present).
    pub language: Option<String>,
}

/// Inspects a Windows PE (`PE32` or `PE32+`) binary payload in a host-independent, endian-safe manner.
///
/// # Arguments
///
/// * `data` - Raw PE executable or DLL byte slice.
///
/// # Returns
///
/// `Some(PeMetadata)` if `data` is a valid PE image; `None` otherwise.
#[must_use]
pub fn inspect_pe_metadata(data: &[u8]) -> Option<PeMetadata> {
    if data.len() < 64 || data.get(0..2) != Some(b"MZ") {
        return None;
    }
    let lfanew = usize::try_from(crate::error::read_u32_le(data, 0x3C)).unwrap_or(0);

    if data.len() < lfanew.saturating_add(24)
        || data.get(lfanew..lfanew.saturating_add(4)) != Some(&[b'P', b'E', 0, 0])
    {
        return None;
    }

    let raw_machine = crate::error::read_u16_le(data, lfanew.saturating_add(4));
    let machine = PeMachineType::from_raw(raw_machine);
    let architecture = machine.architecture();

    let size_of_opt = usize::from(crate::error::read_u16_le(data, lfanew.saturating_add(20)));
    let opt_offset = lfanew.saturating_add(24);
    if data.len() < opt_offset.saturating_add(2) {
        return None;
    }
    let magic = crate::error::read_u16_le(data, opt_offset);
    if magic != 0x010B && magic != 0x020B {
        return None;
    }
    let is_pe32_plus = magic == 0x020B;
    let data_dirs_offset = if is_pe32_plus {
        opt_offset.saturating_add(112)
    } else {
        opt_offset.saturating_add(96)
    };

    let clr_dir_offset = data_dirs_offset.saturating_add(14 * 8);
    let is_clr_assembly = if size_of_opt
        >= clr_dir_offset.saturating_add(8).saturating_sub(opt_offset)
        && data.len() >= clr_dir_offset.saturating_add(8)
    {
        let clr_rva = crate::error::read_u32_le(data, clr_dir_offset);
        let clr_size = crate::error::read_u32_le(data, clr_dir_offset.saturating_add(4));
        clr_rva != 0 && clr_size != 0
    } else {
        false
    };

    let rsrc_dir_offset = data_dirs_offset.saturating_add(2 * 8);
    let mut version = None;
    let mut language = None;
    if data.len() >= rsrc_dir_offset.saturating_add(4) {
        let rsrc_rva = crate::error::read_u32_le(data, rsrc_dir_offset);
        if rsrc_rva != 0 {
            let num_sections =
                usize::from(crate::error::read_u16_le(data, lfanew.saturating_add(6)));
            let section_headers_offset = opt_offset.saturating_add(size_of_opt);
            if let Some(root_rsrc) =
                find_rsrc_section_offset(data, section_headers_offset, num_sections, rsrc_rva)
            {
                if let Some((ver, lang)) = extract_vs_fixed_file_info(data, root_rsrc) {
                    version = Some(ver);
                    language = Some(lang);
                }
            }
        }
    }

    Some(PeMetadata {
        machine,
        architecture,
        is_pe32_plus,
        is_clr_assembly,
        version,
        language,
    })
}

/// Inspects a PE, ELF, or Mach-O binary image to detect its target [`Architecture`].
///
/// # Arguments
///
/// * `data` - Raw binary payload bytes.
///
/// # Returns
///
/// `Some(Architecture)` if a supported PE, ELF, or Mach-O header is recognized; `None` otherwise.
#[must_use]
pub fn inspect_binary_architecture(data: &[u8]) -> Option<Architecture> {
    if let Some(pe) = inspect_pe_metadata(data) {
        return pe.architecture;
    }
    if data.len() >= 20 && data.get(0..4) == Some(&[0x7F, b'E', b'L', b'F']) {
        let ei_data = data.get(5).copied().unwrap_or_default();
        let raw_machine = if ei_data == 2 {
            u16::from_be_bytes([
                data.get(18).copied().unwrap_or_default(),
                data.get(19).copied().unwrap_or_default(),
            ])
        } else {
            crate::error::read_u16_le(data, 18)
        };
        return ElfMachineType::from_raw(raw_machine).architecture();
    }
    if data.len() >= 8 {
        let big_endian_magic = crate::error::read_u32_be(data, 0);
        if big_endian_magic == 0xCAFE_BABE || big_endian_magic == 0xBEBA_FECA {
            return MachOCpuType::Universal.architecture();
        }
        let little_endian_magic = crate::error::read_u32_le(data, 0);
        if little_endian_magic == 0xFEED_FACE || little_endian_magic == 0xFEED_FACF {
            let cputype = crate::error::read_u32_le(data, 4);
            return MachOCpuType::from_raw(cputype).architecture();
        }
        if big_endian_magic == 0xFEED_FACE || big_endian_magic == 0xFEED_FACF {
            let cputype = crate::error::read_u32_be(data, 4);
            return MachOCpuType::from_raw(cputype).architecture();
        }
    }
    None
}

/// Inspects executable file binary data to extract Windows PE `VS_FIXEDFILEINFO` version and language.
///
/// # Arguments
///
/// * `data` - Raw PE executable or DLL byte slice.
///
/// # Returns
///
/// Optional tuple of `(version_string, language_id_string)`.
#[must_use]
pub fn inspect_pe_version(data: &[u8]) -> Option<(String, String)> {
    let meta = inspect_pe_metadata(data)?;
    match (meta.version, meta.language) {
        (Some(ver), Some(lang)) => Some((ver, lang)),
        _ => None,
    }
}

/// Finds the file offset corresponding to `rsrc_rva` in the PE section headers.
///
/// # Arguments
///
/// * `data` - Raw PE image byte buffer.
/// * `section_headers_offset` - Byte offset of the first 40-byte `IMAGE_SECTION_HEADER`.
/// * `num_sections` - Total number of COFF section headers in the PE image.
/// * `rsrc_rva` - Relative virtual address of the `.rsrc` data directory.
///
/// # Returns
///
/// `Some(file_offset)` when a section covers `rsrc_rva`; `None` otherwise.
fn find_rsrc_section_offset(
    data: &[u8],
    section_headers_offset: usize,
    num_sections: usize,
    rsrc_rva: u32,
) -> Option<usize> {
    for i in 0..num_sections {
        let sec_offset = section_headers_offset.saturating_add(i.saturating_mul(40));
        if data.len() < sec_offset.saturating_add(40) {
            break;
        }
        let virt_size = u32::from_le_bytes([
            data.get(sec_offset.saturating_add(8))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(9))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(10))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(11))
                .copied()
                .unwrap_or_default(),
        ]);
        let virt_addr = u32::from_le_bytes([
            data.get(sec_offset.saturating_add(12))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(13))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(14))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(15))
                .copied()
                .unwrap_or_default(),
        ]);
        let raw_ptr = u32::from_le_bytes([
            data.get(sec_offset.saturating_add(20))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(21))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(22))
                .copied()
                .unwrap_or_default(),
            data.get(sec_offset.saturating_add(23))
                .copied()
                .unwrap_or_default(),
        ]);

        if rsrc_rva >= virt_addr && rsrc_rva < virt_addr.saturating_add(virt_size) {
            return usize::try_from(raw_ptr.saturating_add(rsrc_rva.saturating_sub(virt_addr)))
                .ok();
        }
    }
    None
}

/// Extracts the `VS_FIXEDFILEINFO` version string from the PE `.rsrc` directory.
///
/// # Arguments
///
/// * `data` - Raw PE image byte buffer.
/// * `root_rsrc` - File offset of the root `.rsrc` resource directory table.
///
/// # Returns
///
/// `Some((version, language))` if an `RT_VERSION` (`16`) resource with `VS_FIXEDFILEINFO` (`0xFEEF04BD`) is found; `None` otherwise.
fn extract_vs_fixed_file_info(data: &[u8], root_rsrc: usize) -> Option<(String, String)> {
    if data.len() < root_rsrc.saturating_add(16) {
        return None;
    }
    let num_named = usize::from(u16::from_le_bytes([
        data.get(root_rsrc.saturating_add(12))
            .copied()
            .unwrap_or_default(),
        data.get(root_rsrc.saturating_add(13))
            .copied()
            .unwrap_or_default(),
    ]));
    let num_id = usize::from(u16::from_le_bytes([
        data.get(root_rsrc.saturating_add(14))
            .copied()
            .unwrap_or_default(),
        data.get(root_rsrc.saturating_add(15))
            .copied()
            .unwrap_or_default(),
    ]));

    for i in 0..num_named.saturating_add(num_id) {
        let entry_offset = root_rsrc
            .saturating_add(16)
            .saturating_add(i.saturating_mul(8));
        if data.len() < entry_offset.saturating_add(8) {
            break;
        }
        let id_val = u32::from_le_bytes([
            data.get(entry_offset).copied().unwrap_or_default(),
            data.get(entry_offset.saturating_add(1))
                .copied()
                .unwrap_or_default(),
            data.get(entry_offset.saturating_add(2))
                .copied()
                .unwrap_or_default(),
            data.get(entry_offset.saturating_add(3))
                .copied()
                .unwrap_or_default(),
        ]);

        if id_val == 16 {
            if let Some(pos) = data
                .get(root_rsrc..data.len().min(root_rsrc.saturating_add(1024)))
                .unwrap_or_default()
                .windows(4)
                .position(|w| w == 0xFEEF_04BDu32.to_le_bytes())
            {
                let sig_pos = root_rsrc.saturating_add(pos);
                if sig_pos.saturating_add(20) <= data.len() {
                    let ms = u32::from_le_bytes([
                        data.get(sig_pos.saturating_add(8))
                            .copied()
                            .unwrap_or_default(),
                        data.get(sig_pos.saturating_add(9))
                            .copied()
                            .unwrap_or_default(),
                        data.get(sig_pos.saturating_add(10))
                            .copied()
                            .unwrap_or_default(),
                        data.get(sig_pos.saturating_add(11))
                            .copied()
                            .unwrap_or_default(),
                    ]);
                    let ls = u32::from_le_bytes([
                        data.get(sig_pos.saturating_add(12))
                            .copied()
                            .unwrap_or_default(),
                        data.get(sig_pos.saturating_add(13))
                            .copied()
                            .unwrap_or_default(),
                        data.get(sig_pos.saturating_add(14))
                            .copied()
                            .unwrap_or_default(),
                        data.get(sig_pos.saturating_add(15))
                            .copied()
                            .unwrap_or_default(),
                    ]);
                    let major = ms >> 16;
                    let minor = ms & 0xFFFF;
                    let build = ls >> 16;
                    let rev = ls & 0xFFFF;
                    return Some((format!("{major}.{minor}.{build}.{rev}"), "1033".to_string()));
                }
            }
        }
    }
    None
}

/// Reads a big-endian `u16` at `offset` from `bytes`.
///
/// # Arguments
///
/// * `bytes` - Source byte slice.
/// * `offset` - Starting byte offset.
///
/// # Returns
///
/// Decoded big-endian `u16`, or `0` if out of bounds.
fn read_u16_be(bytes: &[u8], offset: usize) -> u16 {
    bytes
        .get(offset..offset.saturating_add(2))
        .and_then(|s| <[u8; 2]>::try_from(s).ok())
        .map_or(0, u16::from_be_bytes)
}

/// Inspects font file binary data (`.ttf`, `.otf`) to extract its `name` table title.
///
/// # Arguments
///
/// * `data` - Raw TrueType (`0x00010000`) or OpenType (`OTTO`) font file bytes.
///
/// # Returns
///
/// `Some(title)` when a non-empty full font name (`nameID = 4`) or family name (`nameID = 1`) is decoded; `None` otherwise.
pub(super) fn inspect_font_title(data: &[u8]) -> Option<String> {
    if data.len() < 12 {
        return None;
    }
    let is_font = data.starts_with(&[0, 1, 0, 0]) || data.starts_with(b"OTTO");
    if !is_font {
        return None;
    }

    let num_tables = usize::from(read_u16_be(data, 4));
    let mut name_offset = None;

    for i in 0..num_tables {
        let rec = i.saturating_mul(16).saturating_add(12);
        if data.len() < rec.saturating_add(16) {
            break;
        }
        if data.get(rec..rec.saturating_add(4)).unwrap_or_default() == b"name" {
            let off =
                usize::try_from(crate::error::read_u32_be(data, rec.saturating_add(8))).ok()?;
            name_offset = Some(off);
            break;
        }
    }

    let name_tbl = name_offset?;
    if data.len() < name_tbl.saturating_add(6) {
        return None;
    }
    let count = usize::from(read_u16_be(data, name_tbl.saturating_add(2)));
    let str_offset = usize::from(read_u16_be(data, name_tbl.saturating_add(4)));

    for i in 0..count {
        let rec = name_tbl
            .saturating_add(6)
            .saturating_add(i.saturating_mul(12));
        if data.len() < rec.saturating_add(12) {
            break;
        }
        let name_id = read_u16_be(data, rec.saturating_add(6));
        if name_id == 4 || name_id == 1 {
            let length = usize::from(read_u16_be(data, rec.saturating_add(8)));
            let offset = usize::from(read_u16_be(data, rec.saturating_add(10)));
            let start = name_tbl.saturating_add(str_offset).saturating_add(offset);
            if let Some(bytes) = data.get(start..start.saturating_add(length)) {
                let platform_id = read_u16_be(data, rec);
                if platform_id == 0 || platform_id == 3 {
                    let u16s: Vec<u16> = bytes.chunks_exact(2).map(|c| read_u16_be(c, 0)).collect();
                    if let Ok(s) = String::from_utf16(&u16s) {
                        if !s.is_empty() {
                            return Some(s);
                        }
                    }
                } else if let Ok(s) = std::str::from_utf8(bytes) {
                    if !s.is_empty() {
                        return Some(s.to_string());
                    }
                }
            }
        }
    }

    None
}
