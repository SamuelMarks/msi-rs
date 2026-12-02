//! PE/ELF/Mach-O/font binary inspection, CLR assembly binding, `WixExtension` hook, and error propagation tests.

use super::super::binary_inspect::inspect_font_title;
use super::super::{
    inspect_binary_architecture, inspect_pe_metadata, inspect_pe_version, ElfMachineType,
    ExtensionRegistry, LinkedDatabase, Linker, MachOCpuType, PeMachineType, WixExtension,
};
use crate::database::catalogs::TableSchema;
use crate::database::column::{ColumnDef, DataType};
use crate::database::summary_info::Architecture;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::wix::compiler::Compiler;
use crate::wix::localization::{LocalizationCatalog, WixLocalization};
use crate::wix::wixobj::{
    IntermediateSection, IntermediateTable, Reference, SectionType, SourceSpan, WixObject,
};
use crate::wix::xml::{XmlNode, XmlParser};
use std::collections::HashMap;
use std::sync::Arc;

/// Synthetic `WixExtension` test fixture that fails during `compile_node` and `link_database`.
#[derive(Debug)]
struct FailingLinkExtension;

impl WixExtension for FailingLinkExtension {
    fn id(&self) -> &'static str {
        "FailingLinkExtension"
    }

    fn supported_namespaces(&self) -> &[&'static str] {
        &["http://example.com/fail"]
    }

    fn compile_node(
        &self,
        _node: &XmlNode,
        _parent_id: Option<&str>,
        _section: &mut IntermediateSection,
        _tables: &mut HashMap<String, IntermediateTable>,
    ) -> Result<()> {
        Err(MsiError::WixExtension {
            extension: "FailingLinkExtension".to_string(),
            message: "compile failure".to_string(),
        })
    }

    fn link_database(&self, _db: &mut LinkedDatabase) -> Result<()> {
        Err(MsiError::WixExtension {
            extension: "FailingLinkExtension".to_string(),
            message: "extension link failure".to_string(),
        })
    }
}

/// Builds a synthetic 64-bit PE32+ image containing `VS_FIXEDFILEINFO` version `3.1.4.2`.
///
/// # Returns
///
/// Raw 1024-byte PE32+ byte vector.
fn build_pe64_with_version() -> Vec<u8> {
    let mut pe64 = vec![0u8; 1024];
    crate::error::slice_set(pe64.as_mut(), 0, b'M');
    crate::error::slice_set(pe64.as_mut(), 1, b'Z');
    crate::error::slice_copy(pe64.as_mut(), 0x3C..0x40, &64u32.to_le_bytes());
    crate::error::slice_copy(pe64.as_mut(), 64..68, b"PE\0\0");
    crate::error::slice_copy(pe64.as_mut(), 64 + 6..64 + 8, &1u16.to_le_bytes());
    crate::error::slice_copy(pe64.as_mut(), 64 + 20..64 + 22, &240u16.to_le_bytes());
    let opt64 = 64 + 24;
    crate::error::slice_copy(pe64.as_mut(), opt64..opt64 + 2, &0x20Bu16.to_le_bytes());
    let rsrc_dir_entry64 = (opt64 + 112).saturating_add(16);
    crate::error::slice_copy(
        pe64.as_mut(),
        rsrc_dir_entry64..rsrc_dir_entry64.saturating_add(4),
        &0x1000u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        pe64.as_mut(),
        rsrc_dir_entry64.saturating_add(4)..rsrc_dir_entry64.saturating_add(8),
        &512u32.to_le_bytes(),
    );
    let sec_hdr64 = opt64 + 240;
    crate::error::slice_copy(
        pe64.as_mut(),
        sec_hdr64.saturating_add(8)..sec_hdr64.saturating_add(12),
        &512u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        pe64.as_mut(),
        sec_hdr64.saturating_add(12)..sec_hdr64.saturating_add(16),
        &0x1000u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        pe64.as_mut(),
        sec_hdr64.saturating_add(20)..sec_hdr64.saturating_add(24),
        &512u32.to_le_bytes(),
    );
    let root = 512;
    crate::error::slice_copy(pe64.as_mut(), root + 14..root + 16, &1u16.to_le_bytes());
    crate::error::slice_copy(pe64.as_mut(), root + 16..root + 20, &16u32.to_le_bytes());
    crate::error::slice_copy(
        pe64.as_mut(),
        root + 20..root + 24,
        &(0x8000_0020u32).to_le_bytes(),
    );
    crate::error::slice_copy(pe64.as_mut(), 576..580, &0xFEEF_04BDu32.to_le_bytes());
    let ms64 = (3u32 << 16) | 1;
    let ls64 = (4u32 << 16) | 2;
    crate::error::slice_copy(pe64.as_mut(), 584..588, &ms64.to_le_bytes());
    crate::error::slice_copy(pe64.as_mut(), 588..592, &ls64.to_le_bytes());
    pe64
}

/// Builds a synthetic Windows UTF-16BE TrueType font binary with family name `"TestFont"`.
///
/// # Returns
///
/// Raw `.ttf` byte vector.
fn build_utf16_ttf() -> Vec<u8> {
    let mut font16_data = vec![0u8, 1, 0, 0];
    font16_data.extend_from_slice(&1u16.to_be_bytes());
    font16_data.extend_from_slice(&[0; 6]);
    font16_data.extend_from_slice(b"name");
    font16_data.extend_from_slice(&0u32.to_be_bytes());
    font16_data.extend_from_slice(&28u32.to_be_bytes());
    font16_data.extend_from_slice(&34u32.to_be_bytes());
    font16_data.extend_from_slice(&0u16.to_be_bytes());
    font16_data.extend_from_slice(&1u16.to_be_bytes());
    font16_data.extend_from_slice(&18u16.to_be_bytes());
    font16_data.extend_from_slice(&3u16.to_be_bytes());
    font16_data.extend_from_slice(&1u16.to_be_bytes());
    font16_data.extend_from_slice(&0x0409u16.to_be_bytes());
    font16_data.extend_from_slice(&1u16.to_be_bytes());
    font16_data.extend_from_slice(&16u16.to_be_bytes());
    font16_data.extend_from_slice(&0u16.to_be_bytes());
    for c in "TestFont".encode_utf16() {
        font16_data.extend_from_slice(&c.to_be_bytes());
    }
    font16_data
}

/// Verifies `inspect_pe_version` extracts PE32+ version strings and safely rejects malformed/truncated PE images.
#[test]
fn test_inspect_pe_version_pe64_and_corrupt_headers() {
    assert_eq!(inspect_pe_version(&[]), None);
    assert_eq!(inspect_pe_version(b"MZ"), None);

    let pe64 = build_pe64_with_version();
    assert_eq!(
        inspect_pe_version(&pe64),
        Some(("3.1.4.2".to_string(), "1033".to_string()))
    );

    let sec_hdr_bad = 64 + 24 + 240;
    let mut pe_bad_sec = pe64.clone();
    crate::error::slice_copy(
        pe_bad_sec.as_mut(),
        sec_hdr_bad + 12..sec_hdr_bad + 16,
        &0x5000u32.to_le_bytes(),
    );
    assert_eq!(inspect_pe_version(&pe_bad_sec), None);

    let mut pe_rva_past_sec = pe64.clone();
    crate::error::slice_copy(
        pe_rva_past_sec.as_mut(),
        sec_hdr_bad + 8..sec_hdr_bad + 12,
        &256u32.to_le_bytes(),
    );
    let rsrc_dir_past = 64 + 24 + 112 + 16;
    crate::error::slice_copy(
        pe_rva_past_sec.as_mut(),
        rsrc_dir_past..rsrc_dir_past + 4,
        &0x1200u32.to_le_bytes(),
    );
    assert_eq!(inspect_pe_version(&pe_rva_past_sec), None);

    let mut pe_no_ver = pe64.clone();
    crate::error::slice_copy(pe_no_ver.as_mut(), 512 + 16..512 + 20, &1u32.to_le_bytes());
    assert_eq!(inspect_pe_version(&pe_no_ver), None);

    let mut pe_rsrc_zero = vec![0u8; 512];
    crate::error::slice_set(pe_rsrc_zero.as_mut(), 0, b'M');
    crate::error::slice_set(pe_rsrc_zero.as_mut(), 1, b'Z');
    crate::error::slice_set(pe_rsrc_zero.as_mut(), 0x3C, 64);
    crate::error::slice_copy(pe_rsrc_zero.as_mut(), 64..68, b"PE\0\0");
    crate::error::slice_copy(
        pe_rsrc_zero.as_mut(),
        64 + 24..64 + 26,
        &0x10Bu16.to_le_bytes(),
    );
    assert_eq!(inspect_pe_version(&pe_rsrc_zero), None);

    let mut pe_no_sig = pe64.clone();
    crate::error::slice_copy(pe_no_sig.as_mut(), 576..580, &[0; 4]);
    assert_eq!(inspect_pe_version(&pe_no_sig), None);

    let mut pe_truncated = pe64.clone();
    pe_truncated.truncate(576 + 10);
    assert_eq!(inspect_pe_version(&pe_truncated), None);

    let mut pe_bad_magic = pe64.clone();
    crate::error::slice_copy(pe_bad_magic.as_mut(), 88..90, &0x30Bu16.to_le_bytes());
    assert_eq!(inspect_pe_version(&pe_bad_magic), None);

    assert_eq!(
        inspect_pe_version(pe64.get(..=88).unwrap_or_default()),
        None
    );
    assert_eq!(
        inspect_pe_version(pe64.get(..rsrc_dir_past + 2).unwrap_or_default()),
        None
    );
    assert_eq!(
        inspect_pe_version(pe64.get(..sec_hdr_bad + 20).unwrap_or_default()),
        None
    );
    assert_eq!(
        inspect_pe_version(pe64.get(..522).unwrap_or_default()),
        None
    );
    assert_eq!(
        inspect_pe_version(pe64.get(..532).unwrap_or_default()),
        None
    );
}

/// Verifies `inspect_font_title` handles TrueType, OpenType (`OTTO`), UTF-16BE, Mac UTF-8, and truncated font tables.
#[test]
fn test_inspect_font_title_ttf_otto_and_corrupt_tables() {
    assert_eq!(inspect_font_title(&[]), None);
    assert_eq!(inspect_font_title(b"NOTFONT00000"), None);
    assert_eq!(
        inspect_font_title(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        None
    );

    let mut font_multi = vec![0u8, 1, 0, 0];
    font_multi.extend_from_slice(&2u16.to_be_bytes());
    font_multi.extend_from_slice(&[0; 6]);
    font_multi.extend_from_slice(b"head");
    font_multi.extend_from_slice(&0u32.to_be_bytes());
    font_multi.extend_from_slice(&100u32.to_be_bytes());
    font_multi.extend_from_slice(&20u32.to_be_bytes());
    font_multi.extend_from_slice(b"name");
    font_multi.extend_from_slice(&0u32.to_be_bytes());
    font_multi.extend_from_slice(&44u32.to_be_bytes());
    font_multi.extend_from_slice(&26u32.to_be_bytes());
    font_multi.extend_from_slice(&0u16.to_be_bytes());
    font_multi.extend_from_slice(&1u16.to_be_bytes());
    font_multi.extend_from_slice(&18u16.to_be_bytes());
    font_multi.extend_from_slice(&1u16.to_be_bytes());
    font_multi.extend_from_slice(&0u16.to_be_bytes());
    font_multi.extend_from_slice(&0u16.to_be_bytes());
    font_multi.extend_from_slice(&2u16.to_be_bytes());
    font_multi.extend_from_slice(&8u16.to_be_bytes());
    font_multi.extend_from_slice(&0u16.to_be_bytes());
    font_multi.extend_from_slice(b"BoldName");
    assert_eq!(inspect_font_title(&font_multi), None);
    assert_eq!(
        inspect_font_title(font_multi.get(..20).unwrap_or_default()),
        None
    );
    assert_eq!(
        inspect_font_title(font_multi.get(..46).unwrap_or_default()),
        None
    );
    assert_eq!(
        inspect_font_title(font_multi.get(..54).unwrap_or_default()),
        None
    );
    assert_eq!(
        inspect_font_title(font_multi.get(..66).unwrap_or_default()),
        None
    );

    let font16 = build_utf16_ttf();
    assert_eq!(inspect_font_title(&font16), Some("TestFont".to_string()));
    assert_eq!(
        inspect_font_title(font16.get(..font16.len() - 10).unwrap_or_default()),
        None
    );

    let mut otto = font16.clone();
    crate::error::slice_copy(otto.as_mut(), 0..4, b"OTTO");
    assert_eq!(inspect_font_title(&otto), Some("TestFont".to_string()));

    let plat_off = 34;
    let len_off = 42;
    let mut font_plat0 = font16.clone();
    crate::error::slice_copy(
        font_plat0.as_mut(),
        plat_off..plat_off + 2,
        &0u16.to_be_bytes(),
    );
    assert_eq!(
        inspect_font_title(&font_plat0),
        Some("TestFont".to_string())
    );

    let mut font_empty = font16.clone();
    crate::error::slice_copy(
        font_empty.as_mut(),
        len_off..len_off + 2,
        &0u16.to_be_bytes(),
    );
    assert_eq!(inspect_font_title(&font_empty), None);

    let mut font_utf8_empty = font16.clone();
    crate::error::slice_copy(
        font_utf8_empty.as_mut(),
        plat_off..plat_off + 2,
        &1u16.to_be_bytes(),
    );
    crate::error::slice_copy(
        font_utf8_empty.as_mut(),
        len_off..len_off + 2,
        &0u16.to_be_bytes(),
    );
    assert_eq!(inspect_font_title(&font_utf8_empty), None);

    let mut font_bad_utf16 = font16;
    crate::error::slice_copy(font_bad_utf16.as_mut(), 46..48, &[0xD8, 0x00]);
    assert_eq!(inspect_font_title(&font_bad_utf16), None);
}

/// Verifies `PeMachineType`, `ElfMachineType`, `MachOCpuType`, and `inspect_binary_architecture` mappings.
#[test]
fn test_pe_elf_and_macho_architecture_inspection() {
    for (raw, expected_pe, canon_raw, expected_arch, arch_str) in [
        (
            0x014Cu16,
            PeMachineType::I386,
            0x014C,
            Some(Architecture::X86),
            "x86",
        ),
        (
            0x8664,
            PeMachineType::Amd64,
            0x8664,
            Some(Architecture::X64),
            "amd64",
        ),
        (
            0x01C4,
            PeMachineType::ArmNt,
            0x01C4,
            Some(Architecture::Arm),
            "arm",
        ),
        (
            0xAA64,
            PeMachineType::Arm64,
            0xAA64,
            Some(Architecture::Arm64),
            "arm64",
        ),
        (
            0xA641,
            PeMachineType::Arm64Ec,
            0xA641,
            Some(Architecture::Arm64),
            "arm64",
        ),
        (
            0x0200,
            PeMachineType::Ia64,
            0x0200,
            Some(Architecture::Ia64),
            "ia64",
        ),
        (
            0xFFFF,
            PeMachineType::Unknown(0xFFFF),
            0xFFFF,
            None,
            "neutral",
        ),
    ] {
        let m = PeMachineType::from_raw(raw);
        assert_eq!(m, expected_pe);
        assert_eq!(m.to_raw(), canon_raw);
        assert_eq!(m.architecture(), expected_arch);
        assert_eq!(m.processor_architecture_str(), arch_str);
    }

    for (raw, expected_elf, expected_arch) in [
        (3u16, ElfMachineType::Em386, Some(Architecture::X86)),
        (62, ElfMachineType::EmX86_64, Some(Architecture::X64)),
        (40, ElfMachineType::EmArm, Some(Architecture::Arm)),
        (183, ElfMachineType::EmAarch64, Some(Architecture::Arm64)),
        (50, ElfMachineType::EmIa64, Some(Architecture::Ia64)),
        (243, ElfMachineType::EmRiscv, Some(Architecture::Neutral)),
        (21, ElfMachineType::EmPpc64, Some(Architecture::Neutral)),
        (22, ElfMachineType::EmS390, Some(Architecture::Neutral)),
        (
            258,
            ElfMachineType::EmLoongArch,
            Some(Architecture::Neutral),
        ),
        (999, ElfMachineType::Unknown(999), None),
    ] {
        let e = ElfMachineType::from_raw(raw);
        assert_eq!(e, expected_elf);
        assert_eq!(e.architecture(), expected_arch);
    }
}

/// Verifies `MachOCpuType` raw mappings and `inspect_binary_architecture` over ELF and Mach-O headers.
#[test]
fn test_macho_cpu_and_binary_header_architecture_inspection() {
    for (raw, expected_macho, expected_arch) in [
        (7u32, MachOCpuType::X86, Some(Architecture::X86)),
        (0x0100_0007, MachOCpuType::X86_64, Some(Architecture::X64)),
        (12, MachOCpuType::Arm, Some(Architecture::Arm)),
        (0x0100_000C, MachOCpuType::Arm64, Some(Architecture::Arm64)),
        (
            0xCAFE_BABE,
            MachOCpuType::Universal,
            Some(Architecture::Neutral),
        ),
        (99, MachOCpuType::Unknown(99), None),
    ] {
        let c = MachOCpuType::from_raw(raw);
        assert_eq!(c, expected_macho);
        assert_eq!(c.architecture(), expected_arch);
    }

    let mut elf_little = vec![0u8; 24];
    crate::error::slice_copy(elf_little.as_mut(), 0..4, &[0x7F, b'E', b'L', b'F']);
    crate::error::slice_set(elf_little.as_mut(), 5, 1);
    crate::error::slice_copy(elf_little.as_mut(), 18..20, &183u16.to_le_bytes());
    assert_eq!(
        inspect_binary_architecture(&elf_little),
        Some(Architecture::Arm64)
    );

    let mut elf_big = elf_little;
    crate::error::slice_set(elf_big.as_mut(), 5, 2);
    crate::error::slice_copy(elf_big.as_mut(), 18..20, &62u16.to_be_bytes());
    assert_eq!(
        inspect_binary_architecture(&elf_big),
        Some(Architecture::X64)
    );
    crate::error::slice_set(elf_big.as_mut(), 5, 9);
    assert_eq!(inspect_binary_architecture(&elf_big), None);

    let mut macho_little = vec![0u8; 16];
    crate::error::slice_copy(macho_little.as_mut(), 0..4, &0xFEED_FACFu32.to_le_bytes());
    crate::error::slice_copy(macho_little.as_mut(), 4..8, &0x0100_000Cu32.to_le_bytes());
    assert_eq!(
        inspect_binary_architecture(&macho_little),
        Some(Architecture::Arm64)
    );

    let mut macho_big = vec![0u8; 16];
    crate::error::slice_copy(macho_big.as_mut(), 0..4, &0xFEED_FACEu32.to_be_bytes());
    crate::error::slice_copy(macho_big.as_mut(), 4..8, &7u32.to_be_bytes());
    assert_eq!(
        inspect_binary_architecture(&macho_big),
        Some(Architecture::X86)
    );

    let mut fat_macho = vec![0u8; 16];
    crate::error::slice_copy(fat_macho.as_mut(), 0..4, &0xCAFE_BABEu32.to_be_bytes());
    assert_eq!(
        inspect_binary_architecture(&fat_macho),
        Some(Architecture::Neutral)
    );

    assert_eq!(inspect_binary_architecture(b"short"), None);
    assert_eq!(inspect_binary_architecture(&[0u8; 32]), None);
    assert_eq!(inspect_pe_metadata(b"MZ"), None);
}

/// Verifies CLR PE assembly metadata updates `MsiAssemblyName.processorArchitecture` to `"msil"` or `"amd64"`.
///
/// # Returns
///
/// `Ok(())` when `MsiAssemblyName` rows receive inspected CLR and native processor architectures.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary fixture setup or cabinet binding fails.
#[test]
fn test_clr_assembly_processor_architecture_binding() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_clr_asm_test");
    std::fs::create_dir_all(&temp_dir)?;

    let mut clr32 = vec![0u8; 512];
    crate::error::slice_copy(clr32.as_mut(), 0..2, b"MZ");
    crate::error::slice_set(clr32.as_mut(), 0x3C, 64);
    crate::error::slice_copy(clr32.as_mut(), 64..68, b"PE\0\0");
    crate::error::slice_copy(clr32.as_mut(), 68..70, &0x014Cu16.to_le_bytes());
    crate::error::slice_copy(clr32.as_mut(), 84..86, &224u16.to_le_bytes());
    crate::error::slice_copy(clr32.as_mut(), 88..90, &0x010Bu16.to_le_bytes());
    let clr_off = 88 + 96 + 14 * 8;
    crate::error::slice_copy(
        clr32.as_mut(),
        clr_off..clr_off + 4,
        &0x2000u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        clr32.as_mut(),
        clr_off + 4..clr_off + 8,
        &72u32.to_le_bytes(),
    );

    let meta = inspect_pe_metadata(&clr32);
    crate::check!(
        meta.is_some_and(|m| m.is_clr_assembly && m.architecture == Some(Architecture::X86))
    );
    crate::check_eq!(inspect_binary_architecture(&clr32), Some(Architecture::X86));

    let clr_path = temp_dir.join("managed.dll");
    std::fs::write(&clr_path, &clr32)?;

    let mut pe64 = build_pe64_with_version();
    crate::error::slice_copy(pe64.as_mut(), 68..70, &0x8664u16.to_le_bytes());
    let nat_path = temp_dir.join("native64.dll");
    std::fs::write(&nat_path, &pe64)?;

    let mut db = LinkedDatabase::default();
    for (fid, cid, path) in [
        ("ManagedFile", "CompManaged", &clr_path),
        ("NativeFile", "CompNative", &nat_path),
    ] {
        db.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String(fid.to_string()),
                FieldValue::String(cid.to_string()),
                FieldValue::String(format!("{fid}.dll")),
                FieldValue::Long(0),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(1),
            ]),
        );
        db.add_record(
            "WixFile",
            Record::with_fields(vec![
                FieldValue::String(fid.to_string()),
                FieldValue::String(path.to_string_lossy().to_string()),
                FieldValue::Short(1),
            ]),
        );
    }
    db.add_record(
        "MsiAssembly",
        Record::with_fields(vec![FieldValue::String("CompManaged".to_string())]),
    );
    for (comp_id, attr_name, val) in [
        ("CompManaged", "processorArchitecture", "x86"),
        ("CompNative", "processorArchitecture", "x86"),
        ("CompManaged", "name", "ManagedAsm"),
    ] {
        db.add_record(
            "MsiAssemblyName",
            Record::with_fields(vec![
                FieldValue::String(comp_id.to_string()),
                FieldValue::String(attr_name.to_string()),
                FieldValue::String(val.to_string()),
            ]),
        );
    }

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);
    linker.bind_files_and_pack_cabinets(&mut db)?;

    let asm_names = db.get_records("MsiAssemblyName");
    crate::check_eq!(
        crate::error::slice_get(asm_names, 0)?.get(2),
        Some(&FieldValue::String("msil".to_string()))
    );
    crate::check_eq!(
        crate::error::slice_get(asm_names, 1)?.get(2),
        Some(&FieldValue::String("amd64".to_string()))
    );

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies `add_or_merge_record` primary-key deduplication/conflict rules and `bind_binaries` stream loading.
///
/// # Returns
///
/// `Ok(())` when `Binary.*` and `Icon.*` streams bind and primary-key conflicts return [`MsiError::WixLinker`].
///
/// # Errors
///
/// Returns [`MsiError`] if temporary fixture creation or non-conflicting merging fails.
#[test]
fn test_linker_add_or_merge_and_bind_binaries_edge_cases() -> Result<()> {
    let mut db = LinkedDatabase::default();
    db.catalog.add_table(TableSchema {
        name: "NoPkTable".to_string(),
        columns: vec![ColumnDef {
            name: "Data".to_string(),
            data_type: DataType::String { max_len: 50 },
            nullable: true,
            primary_key: false,
            localizable: false,
        }],
    })?;
    let r_nopk = Record::with_fields(vec![FieldValue::String("Value1".to_string())]);
    db.add_or_merge_record("NoPkTable", r_nopk.clone())?;
    db.add_or_merge_record("NoPkTable", r_nopk)?;
    crate::check_eq!(db.get_records("NoPkTable").len(), 1);

    let r_targetdir = Record::with_fields(vec![
        FieldValue::String("TARGETDIR".to_string()),
        FieldValue::Null,
        FieldValue::String("SourceDir".to_string()),
    ]);
    db.add_or_merge_record("Directory", r_targetdir.clone())?;
    db.add_or_merge_record("Directory", r_targetdir)?;
    crate::check!(matches!(
        db.add_or_merge_record(
            "Directory",
            Record::with_fields(vec![
                FieldValue::String("TARGETDIR".to_string()),
                FieldValue::Null,
                FieldValue::String("ConflictingDir".to_string()),
            ])
        ),
        Err(MsiError::WixLinker { .. })
    ));

    let temp_dir = std::env::temp_dir().join("msi_linker_bind_bins_test");
    std::fs::create_dir_all(&temp_dir)?;
    std::fs::write(temp_dir.join("helper.dll"), b"DLLDATA")?;
    std::fs::write(temp_dir.join("app.ico"), b"ICODATA")?;

    let mut bin_db = LinkedDatabase::default();
    for (tbl, id, src) in [
        ("WixBinary", "HelperDll", "helper.dll"),
        ("WixIcon", "AppIcon.ico", "app.ico"),
    ] {
        bin_db.add_record(
            tbl,
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::String(src.to_string()),
            ]),
        );
    }
    bin_db.add_record(
        "WixBinary",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );
    bin_db.add_record(
        "WixIcon",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);
    linker.bind_binaries(&mut bin_db)?;
    crate::check!(linker.embedded_cabinets().contains_key("Binary.HelperDll"));
    crate::check!(!linker.embedded_cabinets().contains_key("HelperDll"));
    crate::check!(linker.embedded_cabinets().contains_key("Icon.AppIcon.ico"));
    crate::check!(!linker.embedded_cabinets().contains_key("AppIcon.ico"));

    for (tbl, id, src) in [
        ("WixBinary", "MissingBin", "missing_bin.dll"),
        ("WixIcon", "MissingIcon", "missing_ico.ico"),
    ] {
        let mut miss_db = LinkedDatabase::default();
        miss_db.add_record(
            tbl,
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::String(src.to_string()),
            ]),
        );
        crate::check!(matches!(
            linker.bind_binaries(&mut miss_db),
            Err(MsiError::WixLinker { .. })
        ));
    }

    let mut nobase_db = LinkedDatabase::default();
    for (tbl, id, src) in [
        ("WixBinary", "MissingBin", "missing_bin.dll"),
        ("WixIcon", "MissingIcon", "missing_ico.ico"),
    ] {
        nobase_db.add_record(
            tbl,
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                FieldValue::String(src.to_string()),
            ]),
        );
    }
    let mut nobase_linker = Linker::new();
    nobase_linker.bind_binaries(&mut nobase_db)?;

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies `Linker::link` propagates span-annotated unresolved references, missing `!(loc.*)` keys, duplicate CAB entries, and I/O errors.
///
/// # Returns
///
/// `Ok(())` when every pipeline stage error propagates cleanly.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary directory creation fails.
#[test]
fn test_linker_link_pipeline_error_propagation() -> Result<()> {
    let mut span_obj = WixObject::new();
    let mut span_sec = IntermediateSection::new(SectionType::Product, Some("P1".to_string()));
    span_sec.add_reference(Reference::with_span(
        "Component",
        "MissingWithSpan",
        SourceSpan {
            line: 42,
            column: 9,
        },
    ));
    span_obj.add_section(span_sec);
    let mut span_linker = Linker::new();
    span_linker.add_object(span_obj);
    crate::check!(matches!(
        span_linker.link(),
        Err(MsiError::WixLinker { ref message }) if message.contains("line 42, column 9")
    ));

    let wxs_loc = r#"
    <Wix>
        <Product Id="{11111111-1111-1111-1111-111111111111}" Name="!(loc.MissingTitle)" Language="1033" Version="1.0.0" Manufacturer="Corp" UpgradeCode="{22222222-2222-2222-2222-222222222222}" />
    </Wix>
    "#;
    let loc_obj = Compiler::new().compile(&XmlParser::new().parse(wxs_loc)?)?;
    let mut loc_linker = Linker::new();
    let mut cat = LocalizationCatalog::new();
    cat.add_document(WixLocalization::new());
    loc_linker.set_localization_catalog(cat);
    loc_linker.add_object(loc_obj);
    crate::check!(loc_linker.link().is_err());

    let temp_dir = std::env::temp_dir().join("msi_linker_io_err_test");
    let sub_dir = temp_dir.join("dir_instead_of_file");
    std::fs::create_dir_all(&sub_dir)?;
    let dup_payload = temp_dir.join("dup.txt");
    std::fs::write(&dup_payload, b"payload")?;

    verify_linker_io_and_dup_file_errors(&sub_dir, &dup_payload);
    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies directory-as-file I/O errors and duplicate cabinet file entry errors in `Linker`.
///
/// # Arguments
///
/// * `sub_dir` - Directory path passed where a regular file is expected.
/// * `dup_payload` - Existing file path referenced by duplicate `File` rows.
fn verify_linker_io_and_dup_file_errors(sub_dir: &std::path::Path, dup_payload: &std::path::Path) {
    let mut io_linker = Linker::new();
    for tbl in ["WixBinary", "WixIcon"] {
        let mut err_db = LinkedDatabase::default();
        err_db.add_record(
            tbl,
            Record::with_fields(vec![
                FieldValue::String("BadStream".to_string()),
                FieldValue::String(sub_dir.to_string_lossy().to_string()),
            ]),
        );
        assert!(matches!(
            io_linker.bind_binaries(&mut err_db),
            Err(MsiError::Io(_))
        ));
    }

    let mut file_err_db = LinkedDatabase::default();
    file_err_db.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("BadFile".to_string()),
            FieldValue::String("Comp1".to_string()),
            FieldValue::String("bad.bin".to_string()),
            FieldValue::Long(0),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::Short(1),
        ]),
    );
    file_err_db.add_record(
        "WixFile",
        Record::with_fields(vec![
            FieldValue::String("BadFile".to_string()),
            FieldValue::String(sub_dir.to_string_lossy().to_string()),
        ]),
    );
    assert!(matches!(
        io_linker.bind_files_and_pack_cabinets(&mut file_err_db),
        Err(MsiError::Io(_))
    ));

    let mut db_dup_file = LinkedDatabase::default();
    for seq in [1i16, 2] {
        db_dup_file.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String("FileDup1".to_string()),
                FieldValue::String("Comp1".to_string()),
                FieldValue::String("dup.txt".to_string()),
                FieldValue::Long(7),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(seq),
            ]),
        );
    }
    db_dup_file.add_record(
        "WixFile",
        Record::with_fields(vec![
            FieldValue::String("FileDup1".to_string()),
            FieldValue::String(dup_payload.to_string_lossy().to_string()),
            FieldValue::Short(1),
        ]),
    );
    assert!(io_linker
        .bind_files_and_pack_cabinets(&mut db_dup_file)
        .is_err());
}

/// Verifies `Linker::with_extensions` invokes `WixExtension::link_database` and propagates [`MsiError::WixExtension`].
#[test]
fn test_linker_extension_failure() {
    let mut registry = ExtensionRegistry::new();
    registry.register(Arc::new(FailingLinkExtension));

    let mut obj = WixObject::new();
    obj.add_section(IntermediateSection::new(
        SectionType::Product,
        Some("P1".to_string()),
    ));

    let mut linker = Linker::with_extensions(registry);
    linker.add_object(obj);
    assert!(matches!(
        linker.link(),
        Err(MsiError::WixExtension { ref message, .. }) if message.contains("extension link failure")
    ));

    let ext = FailingLinkExtension;
    assert_eq!(ext.id(), "FailingLinkExtension");
    assert_eq!(ext.supported_namespaces(), &["http://example.com/fail"]);
    let mut section = IntermediateSection::new(SectionType::Product, None);
    let mut tables = HashMap::new();
    assert!(matches!(
        ext.compile_node(&XmlNode::default(), None, &mut section, &mut tables),
        Err(MsiError::WixExtension { .. })
    ));

    let empty_db = LinkedDatabase::default();
    assert!(Linker::run_ice_validations(&empty_db).is_ok());
}

/// Verifies PE/Mach-O/Font binary inspection edge cases (`BEBA_FECA`, `FEED_FACE`, `FEED_FACF` BE, non-PE `lfanew`, empty UTF-16 font name).
#[test]
fn test_binary_inspect_macho_pe_and_empty_utf16_font() {
    use crate::database::summary_info::Architecture;
    use crate::wix::linker::binary_inspect::{
        inspect_binary_architecture, inspect_font_title, inspect_pe_metadata,
    };

    assert!(inspect_pe_metadata(&[b'X'; 64]).is_none());

    let mut short_lfanew = vec![0u8; 80];
    crate::error::slice_set(short_lfanew.as_mut(), 0, b'M');
    crate::error::slice_set(short_lfanew.as_mut(), 1, b'Z');
    crate::error::slice_set(short_lfanew.as_mut(), 0x3C, 70);
    assert!(inspect_pe_metadata(&short_lfanew).is_none());

    let mut bad_sig_pe = vec![0u8; 96];
    crate::error::slice_set(bad_sig_pe.as_mut(), 0, b'M');
    crate::error::slice_set(bad_sig_pe.as_mut(), 1, b'Z');
    crate::error::slice_set(bad_sig_pe.as_mut(), 0x3C, 0x40);
    crate::error::slice_copy(bad_sig_pe.as_mut(), 0x40..0x44, b"NOPE");
    assert!(inspect_pe_metadata(&bad_sig_pe).is_none());

    let mut non_pe = vec![0u8; 96];
    crate::error::slice_set(non_pe.as_mut(), 0, b'M');
    crate::error::slice_set(non_pe.as_mut(), 1, b'Z');
    crate::error::slice_set(non_pe.as_mut(), 0x3C, 0x40);
    crate::error::slice_copy(non_pe.as_mut(), 0x40..0x44, b"PE\0\0");
    crate::error::slice_copy(non_pe.as_mut(), 0x58..0x5A, &0x9999u16.to_le_bytes());
    assert!(inspect_pe_metadata(&non_pe).is_none());

    let fat_be_swap = [0xBE, 0xBA, 0xFE, 0xCA, 0, 0, 0, 0];
    assert_eq!(
        inspect_binary_architecture(&fat_be_swap),
        Some(Architecture::Neutral)
    );

    let mut little_32 = [0u8; 8];
    little_32[0..4].copy_from_slice(&0xFEED_FACEu32.to_le_bytes());
    little_32[4..8].copy_from_slice(&7u32.to_le_bytes());
    assert_eq!(
        inspect_binary_architecture(&little_32),
        Some(Architecture::X86)
    );

    let mut big_endian_32 = [0u8; 8];
    big_endian_32[0..4].copy_from_slice(&0xFEED_FACEu32.to_be_bytes());
    big_endian_32[4..8].copy_from_slice(&7u32.to_be_bytes());
    assert_eq!(
        inspect_binary_architecture(&big_endian_32),
        Some(Architecture::X86)
    );

    let mut header_be64 = [0u8; 8];
    header_be64[0..4].copy_from_slice(&0xFEED_FACFu32.to_be_bytes());
    header_be64[4..8].copy_from_slice(&0x0100_000Cu32.to_be_bytes());
    assert_eq!(
        inspect_binary_architecture(&header_be64),
        Some(Architecture::Arm64)
    );

    let mut ttf = vec![0u8; 64];
    crate::error::slice_copy(ttf.as_mut(), 0..4, &[0x00, 0x01, 0x00, 0x00]);
    crate::error::slice_copy(ttf.as_mut(), 4..6, &1u16.to_be_bytes());
    crate::error::slice_copy(ttf.as_mut(), 12..16, b"name");
    crate::error::slice_copy(ttf.as_mut(), 20..24, &28u32.to_be_bytes());
    crate::error::slice_copy(ttf.as_mut(), 24..28, &18u32.to_be_bytes());
    crate::error::slice_copy(ttf.as_mut(), 30..32, &1u16.to_be_bytes());
    crate::error::slice_copy(ttf.as_mut(), 32..34, &18u16.to_be_bytes());
    crate::error::slice_copy(ttf.as_mut(), 34..36, &1u16.to_be_bytes());
    crate::error::slice_copy(ttf.as_mut(), 40..42, &4u16.to_be_bytes());
    crate::error::slice_copy(ttf.as_mut(), 42..44, &0u16.to_be_bytes());
    assert!(inspect_font_title(&ttf).is_none());

    crate::error::slice_copy(ttf.as_mut(), 42..44, &2u16.to_be_bytes());
    crate::error::slice_copy(ttf.as_mut(), 46..48, &[0xFF, 0xFE]);
    assert!(inspect_font_title(&ttf).is_none());
}

/// Verifies shared cabinet names, `bind_paths` missing source error, x64 CLR PE metadata, and `Media.LastSequence` updates.
#[test]
fn test_linker_cabinet_media_ui_and_symbol_edge_branches() -> Result<()> {
    use crate::wix::Symbol;

    let temp_dir = tempfile::tempdir()?;
    let pe_x64_clr = build_minimal_x64_clr_pe();
    let pe_path = temp_dir.path().join("clr64.dll");
    std::fs::write(&pe_path, &pe_x64_clr)?;

    let mut prod_sec = IntermediateSection::new(SectionType::Product, Some("P1".to_string()));
    prod_sec.add_symbol(Symbol::new("Feature", "Feat1"));
    prod_sec.add_symbol(Symbol::new("Feature", "Feat1"));
    prod_sec.add_reference(Reference::new("UI", "UnknownCustomUiSet"));
    prod_sec.add_reference(Reference::new("UI", "WixUI_Minimal"));
    for disk_id in [1i16, 2] {
        prod_sec.tables.push(IntermediateTable {
            name: "Media".to_string(),
            records: vec![Record::with_fields(vec![
                FieldValue::Short(disk_id),
                FieldValue::Long(0),
                FieldValue::Null,
                FieldValue::String("#shared.cab".to_string()),
                FieldValue::Null,
                FieldValue::Null,
            ])],
        });
    }
    for (tbl_name, rec) in [
        (
            "Dialog",
            Record::with_fields(vec![
                FieldValue::String("CustomDlg".to_string()),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Short(200),
                FieldValue::Short(150),
                FieldValue::Long(3),
                FieldValue::Null,
                FieldValue::String("Ok".to_string()),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        ),
        (
            "File",
            Record::with_fields(vec![
                FieldValue::String("ClrFile".to_string()),
                FieldValue::String("Comp1".to_string()),
                FieldValue::String("clr64.dll".to_string()),
                FieldValue::Long(0),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(1),
            ]),
        ),
        (
            "WixFile",
            Record::with_fields(vec![
                FieldValue::String("ClrFile".to_string()),
                FieldValue::String(pe_path.to_string_lossy().to_string()),
                FieldValue::Short(1),
            ]),
        ),
        (
            "_ComponentGroupMember",
            Record::with_fields(vec![
                FieldValue::String("OrphanGrp".to_string()),
                FieldValue::String("Comp1".to_string()),
            ]),
        ),
    ] {
        prod_sec.tables.push(IntermediateTable {
            name: tbl_name.to_string(),
            records: vec![rec],
        });
    }

    let mut frag_a = IntermediateSection::new(SectionType::Fragment, Some("FA".to_string()));
    frag_a.add_symbol(Symbol::new("UI", "UnknownCustomUiSet"));
    frag_a.add_symbol(Symbol::new("ComponentGroup", "SharedGrp"));
    frag_a.add_symbol(Symbol::new("CustomAction", "CA_Shared"));
    frag_a.add_reference(Reference::new("Feature", "Feat1"));
    frag_a.tables.push(IntermediateTable {
        name: "FeatureComponents".to_string(),
        records: vec![Record::with_fields(vec![
            FieldValue::String("Feat1".to_string()),
            FieldValue::String("Comp1".to_string()),
        ])],
    });
    prod_sec.add_reference(Reference::new("CustomAction", "CA_Shared"));

    let mut frag_b = IntermediateSection::new(SectionType::Fragment, Some("FB".to_string()));
    frag_b.add_symbol(Symbol::new("ComponentGroup", "SharedGrp"));

    let mut obj = WixObject::new();
    obj.add_section(prod_sec);
    obj.add_section(frag_a);
    obj.add_section(frag_b);

    let mut linker = Linker::new();
    linker.add_object(obj);
    let db = linker.link()?;
    crate::check!(linker.embedded_cabinets().contains_key("#shared.cab"));
    crate::check_ne!(db.get_records("File").len(), 0);

    verify_bind_path_missing_file_error(temp_dir.path());
    verify_single_media_dialog_and_duplicate_symbols()?;
    Ok(())
}

/// Builds a synthetic `Product` [`IntermediateSection`] with `Media`, `File`, `Dialog`, and `Control` tables.
///
/// # Returns
///
/// Populated [`IntermediateSection`].
fn build_single_media_product_section() -> IntermediateSection {
    use crate::wix::Symbol;

    let mut sec = IntermediateSection::new(SectionType::Product, Some("PSingle".to_string()));
    sec.symbols.push(Symbol::new("Feature", "F1"));
    sec.symbols.push(Symbol::new("Feature", "F1"));
    sec.symbols.push(Symbol::new("Feature", "F2"));
    sec.symbols.push(Symbol::new("Directory", "SharedD"));
    let s = |v: &str| FieldValue::String(v.to_string());
    for (name, rec) in [
        (
            "WixVariable",
            Record::with_fields(vec![s("OtherVar"), s("1"), FieldValue::Short(0)]),
        ),
        (
            "Media",
            Record::with_fields(vec![
                FieldValue::Short(1),
                FieldValue::Long(0),
                FieldValue::Null,
                s("#one.cab"),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        ),
        (
            "File",
            Record::with_fields(vec![
                s("F1"),
                s("C1"),
                s("a.txt"),
                FieldValue::Long(10),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(1),
            ]),
        ),
        (
            "Dialog",
            Record::with_fields(vec![
                s("D1"),
                FieldValue::Short(0),
                FieldValue::Short(0),
                FieldValue::Short(100),
                FieldValue::Short(100),
                FieldValue::Long(3),
                FieldValue::Null,
                s("Ok"),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        ),
        (
            "Control",
            Record::with_fields(vec![
                s("D1"),
                s("ScNonStr"),
                s("ScrollableText"),
                FieldValue::Short(0),
                FieldValue::Short(0),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Long(0),
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        ),
        (
            "Control",
            Record::with_fields(vec![
                s("D1"),
                s("ScPreRtf"),
                s("ScrollableText"),
                FieldValue::Short(0),
                FieldValue::Short(0),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Long(0),
                FieldValue::Null,
                s(r"{\rtf1 Prebound}"),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        ),
    ] {
        sec.tables.push(IntermediateTable {
            name: name.to_string(),
            records: vec![rec],
        });
    }
    sec
}

/// Verifies single-`Media` `LastSequence` promotion, `Dialog` without license variable, non-string `ScrollableText` col 9, and symbol resolver duplicates.
///
/// # Returns
///
/// `Ok(())` when both synthetic object graphs link with expected `Media` and `Control` state.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] if linking fails.
fn verify_single_media_dialog_and_duplicate_symbols() -> Result<()> {
    use crate::wix::Symbol;

    let sec = build_single_media_product_section();
    let s = |v: &str| FieldValue::String(v.to_string());

    let mut dir_frag = IntermediateSection::new(SectionType::Fragment, Some("FDir".to_string()));
    dir_frag.symbols.push(Symbol::new("Directory", "SharedD"));
    dir_frag.add_reference(Reference::new("Feature", "F1"));
    dir_frag.add_reference(Reference::new("Feature", "F2"));
    dir_frag.tables.push(IntermediateTable {
        name: "Property".to_string(),
        records: Vec::new(),
    });
    dir_frag.tables.push(IntermediateTable {
        name: "_FeatureComponentGroupRef".to_string(),
        records: vec![Record::with_fields(vec![s("F1"), s("GrpNone")])],
    });
    dir_frag.tables.push(IntermediateTable {
        name: "FeatureComponents".to_string(),
        records: vec![Record::with_fields(vec![s("F2"), s("C1")])],
    });

    let mut obj = WixObject::new();
    obj.add_section(sec.clone());
    obj.add_section(dir_frag);
    let mut linker_no_lic = Linker::new();
    linker_no_lic.set_suppress_ice(true);
    linker_no_lic.add_object(obj);
    let db_no_lic = linker_no_lic.link()?;
    crate::check_eq!(
        crate::error::slice_get(db_no_lic.get_records("Media"), 0)?.get(1),
        Some(&FieldValue::Long(1))
    );

    let mut sec_lic = sec;
    sec_lic.tables.push(IntermediateTable {
        name: "WixVariable".to_string(),
        records: vec![Record::with_fields(vec![
            FieldValue::String("WixUILicenseRtf".to_string()),
            FieldValue::String(r"{\rtf1 Custom}".to_string()),
            FieldValue::Short(1),
        ])],
    });
    let mut obj_lic = WixObject::new();
    obj_lic.add_section(sec_lic);
    let mut linker_lic = Linker::new();
    linker_lic.set_suppress_ice(true);
    linker_lic.add_object(obj_lic);
    let db_lic = linker_lic.link()?;
    crate::check_eq!(
        crate::error::slice_get(db_lic.get_records("Control"), 0)?.get(9),
        Some(&FieldValue::Short(0))
    );
    Ok(())
}

/// Constructs a minimal 64-bit (`IMAGE_FILE_MACHINE_AMD64`) PE32+ image with a non-zero CLR runtime header RVA.
///
/// # Returns
///
/// Synthesized PE32+ byte buffer.
fn build_minimal_x64_clr_pe() -> Vec<u8> {
    let mut pe = vec![0u8; 320];
    crate::error::slice_set(pe.as_mut(), 0, b'M');
    crate::error::slice_set(pe.as_mut(), 1, b'Z');
    crate::error::slice_set(pe.as_mut(), 0x3C, 0x40);
    crate::error::slice_copy(pe.as_mut(), 0x40..0x44, b"PE\0\0");
    crate::error::slice_copy(pe.as_mut(), 0x44..0x46, &0x8664u16.to_le_bytes());
    crate::error::slice_copy(pe.as_mut(), 0x54..0x56, &240u16.to_le_bytes());
    let opt = 0x58;
    crate::error::slice_copy(pe.as_mut(), opt..opt + 2, &0x020Bu16.to_le_bytes());
    crate::error::slice_copy(pe.as_mut(), opt + 108..opt + 112, &16u32.to_le_bytes());
    let clr_dd = (opt + 112).saturating_add(14 * 8);
    crate::error::slice_copy(
        pe.as_mut(),
        clr_dd..clr_dd.saturating_add(4),
        &0x2000u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        pe.as_mut(),
        clr_dd.saturating_add(4)..clr_dd.saturating_add(8),
        &72u32.to_le_bytes(),
    );
    pe
}

/// Verifies `bind_file_records_into_cabinets` returns `Err` when `bind_paths` is set (with empty `base_directories`) and a relative/missing absolute file cannot be found.
///
/// # Arguments
///
/// * `bind_root` - Existing temporary directory registered as a named bind path.
fn verify_bind_path_missing_file_error(bind_root: &std::path::Path) {
    let mut sec = IntermediateSection::new(SectionType::Product, Some("PBind".to_string()));
    sec.tables.push(IntermediateTable {
        name: "File".to_string(),
        records: vec![Record::with_fields(vec![
            FieldValue::String("FMiss".to_string()),
            FieldValue::String("C1".to_string()),
            FieldValue::String("miss.dll".to_string()),
            FieldValue::Long(0),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::Short(1),
        ])],
    });
    sec.tables.push(IntermediateTable {
        name: "WixFile".to_string(),
        records: vec![Record::with_fields(vec![
            FieldValue::String("FMiss".to_string()),
            FieldValue::String("/nonexistent_abs_msi_rs_test/miss.dll".to_string()),
            FieldValue::Short(1),
        ])],
    });
    let mut obj = WixObject::new();
    obj.add_section(sec);
    let mut linker = Linker::new();
    linker.add_bind_path("mybind", bind_root);
    linker.add_object(obj);
    assert!(linker.link().is_err());
}
