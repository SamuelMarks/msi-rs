//! Media layout, multi-cabinet disk partitioning, compression codec, and payload binding tests.

use super::super::{LinkedDatabase, Linker};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::wix::compiler::Compiler;
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, SectionType, WixObject};
use crate::wix::xml::XmlParser;

/// Builds a synthetic TrueType font binary containing a Mac UTF-8 `TestFont` title record.
///
/// # Returns
///
/// Raw `.ttf` byte vector whose `name` table resolves to `"TestFont"`.
fn build_sample_mac_ttf() -> Vec<u8> {
    let mut font_data = vec![0u8, 1, 0, 0];
    font_data.extend_from_slice(&1u16.to_be_bytes());
    font_data.extend_from_slice(&[0; 6]);
    font_data.extend_from_slice(b"name");
    font_data.extend_from_slice(&0u32.to_be_bytes());
    font_data.extend_from_slice(&28u32.to_be_bytes());
    font_data.extend_from_slice(&26u32.to_be_bytes());
    font_data.extend_from_slice(&0u16.to_be_bytes());
    font_data.extend_from_slice(&1u16.to_be_bytes());
    font_data.extend_from_slice(&18u16.to_be_bytes());
    font_data.extend_from_slice(&1u16.to_be_bytes());
    font_data.extend_from_slice(&0u16.to_be_bytes());
    font_data.extend_from_slice(&0u16.to_be_bytes());
    font_data.extend_from_slice(&4u16.to_be_bytes());
    font_data.extend_from_slice(&8u16.to_be_bytes());
    font_data.extend_from_slice(&0u16.to_be_bytes());
    font_data.extend_from_slice(b"TestFont");
    font_data
}

/// Builds a synthetic 32-bit PE image containing a `VS_FIXEDFILEINFO` version `1.2.3.4`.
///
/// # Returns
///
/// Raw 1024-byte PE32 executable image.
fn build_sample_pe32_with_version() -> Vec<u8> {
    let mut pe_data = vec![0u8; 1024];
    crate::error::slice_set(pe_data.as_mut(), 0, b'M');
    crate::error::slice_set(pe_data.as_mut(), 1, b'Z');
    crate::error::slice_copy(pe_data.as_mut(), 0x3C..0x40, &64u32.to_le_bytes());
    crate::error::slice_copy(pe_data.as_mut(), 64..68, b"PE\0\0");
    crate::error::slice_copy(pe_data.as_mut(), 64 + 6..64 + 8, &1u16.to_le_bytes());
    crate::error::slice_copy(pe_data.as_mut(), 64 + 20..64 + 22, &224u16.to_le_bytes());
    let opt = 64 + 24;
    crate::error::slice_copy(pe_data.as_mut(), opt..opt + 2, &0x10Bu16.to_le_bytes());
    let rsrc_dir_entry = (opt + 96).saturating_add(16);
    crate::error::slice_copy(
        pe_data.as_mut(),
        rsrc_dir_entry..rsrc_dir_entry.saturating_add(4),
        &0x1000u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        pe_data.as_mut(),
        rsrc_dir_entry.saturating_add(4)..rsrc_dir_entry.saturating_add(8),
        &512u32.to_le_bytes(),
    );
    let sec_hdr = opt + 224;
    crate::error::slice_copy(
        pe_data.as_mut(),
        sec_hdr.saturating_add(8)..sec_hdr.saturating_add(12),
        &512u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        pe_data.as_mut(),
        sec_hdr.saturating_add(12)..sec_hdr.saturating_add(16),
        &0x1000u32.to_le_bytes(),
    );
    crate::error::slice_copy(
        pe_data.as_mut(),
        sec_hdr.saturating_add(20)..sec_hdr.saturating_add(24),
        &512u32.to_le_bytes(),
    );
    let root = 512;
    crate::error::slice_copy(pe_data.as_mut(), root + 14..root + 16, &1u16.to_le_bytes());
    crate::error::slice_copy(pe_data.as_mut(), root + 16..root + 20, &16u32.to_le_bytes());
    crate::error::slice_copy(
        pe_data.as_mut(),
        root + 20..root + 24,
        &(0x8000_0020u32).to_le_bytes(),
    );
    let sig_pos = 576;
    crate::error::slice_copy(
        pe_data.as_mut(),
        sig_pos..sig_pos + 4,
        &0xFEEF_04BDu32.to_le_bytes(),
    );
    let ms = (1u32 << 16) | 2;
    let ls = (3u32 << 16) | 4;
    crate::error::slice_copy(
        pe_data.as_mut(),
        sig_pos + 8..sig_pos + 12,
        &ms.to_le_bytes(),
    );
    crate::error::slice_copy(
        pe_data.as_mut(),
        sig_pos + 12..sig_pos + 16,
        &ls.to_le_bytes(),
    );
    pe_data
}

/// Verifies `layout_media_and_files` preserves higher explicit `Media.LastSequence` and handles short `File` records.
#[test]
fn test_linker_media_layout_edge_cases() {
    let mut db = LinkedDatabase::default();
    db.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("ShortFileRecord".to_string()),
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    db.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(1), FieldValue::Long(50)]),
    );
    Linker::layout_media_and_files(&mut db);
    assert_eq!(
        db.get_records("Media")
            .first()
            .cloned()
            .unwrap_or_default()
            .get(1),
        Some(&FieldValue::Long(50))
    );

    let mut db2 = LinkedDatabase::default();
    db2.add_record(
        "File",
        Record::with_fields(vec![FieldValue::String("F1".to_string())]),
    );
    db2.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(1), FieldValue::Null]),
    );
    Linker::layout_media_and_files(&mut db2);
    assert_eq!(
        db2.get_records("Media")
            .first()
            .cloned()
            .unwrap_or_default()
            .get(1),
        Some(&FieldValue::Null)
    );
}

/// Verifies file payload binding harvests MD5 `FileHash`, `Font` titles, PE versions, and per-component cabinets.
///
/// # Returns
///
/// `Ok(())` when `#comp_Comp1.cab` and `#comp_Comp2.cab` are generated along with `FileHash` and `Font` rows.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary fixture creation or linking fails.
#[test]
fn test_linker_file_binding_cab_per_component() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_cab_per_comp_test");
    std::fs::create_dir_all(&temp_dir)?;

    std::fs::write(temp_dir.join("sample.txt"), b"Hello Cabinet Binding")?;
    std::fs::write(temp_dir.join("versioned.txt"), b"Already versioned")?;
    std::fs::write(temp_dir.join("testfont.ttf"), build_sample_mac_ttf())?;
    let pe_file = temp_dir.join("testapp.exe");
    std::fs::write(&pe_file, build_sample_pe32_with_version())?;

    let mut sec = IntermediateSection::new(
        SectionType::Product,
        Some("{11111111-1111-1111-1111-111111111111}".to_string()),
    );

    let mut file_tbl = IntermediateTable::new("File");
    for (fid, cid, fname, ver, seq) in [
        (
            "SampleFileKey",
            "Comp1",
            "sample.txt",
            FieldValue::Null,
            1i16,
        ),
        ("FontFileKey", "Comp1", "testfont.ttf", FieldValue::Null, 2),
        ("PeFileKey", "Comp2", "testapp.exe", FieldValue::Null, 3),
        (
            "VersionedKey",
            "Comp1",
            "versioned.txt",
            FieldValue::String("2.0.0".to_string()),
            4,
        ),
    ] {
        file_tbl.push_record(Record::with_fields(vec![
            FieldValue::String(fid.to_string()),
            FieldValue::String(cid.to_string()),
            FieldValue::String(fname.to_string()),
            FieldValue::Long(0),
            ver,
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::Short(seq),
        ]));
    }
    for malformed in [
        vec![FieldValue::Null, FieldValue::String("Comp1".to_string())],
        vec![
            FieldValue::String("NullCompKey".to_string()),
            FieldValue::Null,
        ],
        vec![
            FieldValue::String("NoSourceKey".to_string()),
            FieldValue::String("Comp1".to_string()),
        ],
    ] {
        file_tbl.push_record(Record::with_fields(malformed));
    }
    sec.tables.push(file_tbl);

    let mut wix_file_tbl = IntermediateTable::new("WixFile");
    for (fid, src) in [
        ("SampleFileKey", "sample.txt".to_string()),
        ("FontFileKey", "[MyBind]/testfont.ttf".to_string()),
        ("PeFileKey", pe_file.to_string_lossy().to_string()),
        ("VersionedKey", "versioned.txt".to_string()),
    ] {
        wix_file_tbl.push_record(Record::with_fields(vec![
            FieldValue::String(fid.to_string()),
            FieldValue::String(src),
        ]));
    }
    wix_file_tbl.push_record(Record::with_fields(vec![
        FieldValue::Null,
        FieldValue::Null,
    ]));
    sec.tables.push(wix_file_tbl);

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);
    linker.add_bind_path("MyBind", &temp_dir);
    linker.set_cab_per_component(true);
    linker.set_suppress_ice(true);

    let mut obj = WixObject::new();
    obj.add_section(sec);
    linker.add_object(obj);
    let db = linker.link()?;

    crate::check!(linker.embedded_cabinets().contains_key("#comp_Comp1.cab"));
    crate::check!(linker.embedded_cabinets().contains_key("#comp_Comp2.cab"));
    crate::check_ne!(db.get_records("MsiFileHash").len(), 0);
    crate::check_eq!(
        crate::error::slice_get(db.get_records("Font"), 0)?.get(1),
        Some(&FieldValue::String("TestFont".to_string()))
    );
    crate::check!(db.get_records("File").iter().any(|r| {
        r.get(0) == Some(&FieldValue::String("PeFileKey".to_string()))
            && r.get(4) == Some(&FieldValue::String("1.2.3.4".to_string()))
    }));
    let taken = linker.take_embedded_cabinets();
    crate::check_eq!(taken.len(), 2);

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies missing payload detection when `-b` is configured, silent skipping without `-b`, and relative CWD lookup.
#[test]
fn test_linker_missing_file_and_resolve_source_path() {
    let mut sec = IntermediateSection::new(SectionType::Product, Some("P1".to_string()));
    let mut file_tbl = IntermediateTable::new("File");
    file_tbl.push_record(Record::with_fields(vec![
        FieldValue::String("MissingKey".to_string()),
        FieldValue::String("Comp1".to_string()),
        FieldValue::String("missing.bin".to_string()),
        FieldValue::Long(0),
        FieldValue::Null,
        FieldValue::Null,
        FieldValue::Short(0),
        FieldValue::Short(1),
    ]));
    sec.tables.push(file_tbl);

    let mut wf_tbl = IntermediateTable::new("WixFile");
    wf_tbl.push_record(Record::with_fields(vec![
        FieldValue::String("MissingKey".to_string()),
        FieldValue::String("nonexistent_12345.bin".to_string()),
    ]));
    sec.tables.push(wf_tbl);

    let mut obj = WixObject::new();
    obj.add_section(sec.clone());

    let mut linker_with_base = Linker::new();
    linker_with_base.add_base_dir(std::env::temp_dir());
    linker_with_base.set_suppress_ice(true);
    linker_with_base.add_object(obj);
    assert!(matches!(
        linker_with_base.link(),
        Err(MsiError::WixLinker { .. })
    ));

    let mut obj2 = WixObject::new();
    obj2.add_section(sec);
    let mut linker_no_base = Linker::new();
    linker_no_base.set_suppress_ice(true);
    linker_no_base.set_pedantic(true);
    linker_no_base.set_cultures(vec!["en-US".to_string()]);
    linker_no_base.add_object(obj2);
    assert!(linker_no_base.link().is_ok());

    assert!(linker_no_base.resolve_source_path("Cargo.toml").is_some());

    let mut bind_miss_linker = Linker::new();
    bind_miss_linker.add_bind_path("OtherId", std::env::temp_dir());
    assert!(bind_miss_linker
        .resolve_source_path("[OtherId]/nonexistent_file_xyz.bin")
        .is_none());
    assert!(bind_miss_linker
        .resolve_source_path("!(bindpath.OtherId)/nonexistent_file_xyz.bin")
        .is_none());
}

/// Verifies `UIRef` built-in dialog injection, ICE warning suppression (`-sw`, `-wx`, `-ice`), and `Property` references.
///
/// # Returns
///
/// `Ok(())` when `WixUI_Minimal` injects dialogs and ICE flags filter warnings accurately.
///
/// # Errors
///
/// Returns [`MsiError`] if `.wxs` compilation or linking fails.
#[test]
fn test_linker_standard_ui_and_property_references() -> Result<()> {
    let wxs = r#"
    <Wix>
        <Product Id="{11111111-1111-1111-1111-111111111111}" Name="UIApp" Language="1033" Version="1.0.0" Manufacturer="Corp" UpgradeCode="{22222222-2222-2222-2222-222222222222}">
            <UIRef Id="WixUI_Minimal" />
            <Directory Id="TARGETDIR" Name="SourceDir">
                <Component Id="C1" Guid="{33333333-3333-3333-3333-333333333333}">
                    <File Id="F1" Source="f1.txt" KeyPath="yes" />
                </Component>
            </Directory>
            <Feature Id="Feat" Title="Main" Level="1">
                <ComponentRef Id="C1" />
            </Feature>
        </Product>
    </Wix>
    "#;
    let obj = Compiler::new().compile(&XmlParser::new().parse(wxs)?)?;
    let mut linker = Linker::new();
    linker.select_ice("ICE01");
    linker.suppress_ice("ICE33");
    linker.suppress_warning("ICE33");
    linker.set_warnings_as_errors(true);
    linker.add_object(obj);

    let db = linker.link()?;
    crate::check_ne!(db.get_records("Dialog").len(), 0);
    crate::check_ne!(db.get_records("TextStyle").len(), 0);

    let mut warn_ice_db = LinkedDatabase::default();
    warn_ice_db.add_record(
        "Registry",
        Record::with_fields(vec![
            FieldValue::String("Reg1".to_string()),
            FieldValue::Short(0),
            FieldValue::String(r"CLSID\MyCom".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::String("Comp1".to_string()),
        ]),
    );
    let mut warn_linker = Linker::new();
    warn_linker.set_suppress_all_warnings(true);
    warn_linker.run_filtered_ice_validations(&warn_ice_db)?;

    let mut wx_linker = Linker::new();
    wx_linker.set_warnings_as_errors(true);
    crate::check!(matches!(
        wx_linker.run_filtered_ice_validations(&warn_ice_db),
        Err(MsiError::IceValidation { .. })
    ));
    Ok(())
}

/// Verifies multi-cabinet disk partitioning (`DiskId = 1` vs `DiskId = 2`) orders files and `Media.LastSequence`.
///
/// # Returns
///
/// `Ok(())` when both `#cab1.cab` and `#cab2.cab` are generated with monotonic `LastSequence`.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary fixture creation, `.wxs` compilation, or linking fails.
#[test]
fn test_multi_cabinet_disk_partitioning_layout() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_multicab_test");
    std::fs::create_dir_all(&temp_dir)?;
    std::fs::write(temp_dir.join("d1.bin"), b"disk1-payload")?;
    std::fs::write(temp_dir.join("d2.bin"), b"disk2-payload")?;

    let wxs = r##"
    <Wix>
        <Product Id="{11111111-1111-1111-1111-111111111111}" Name="MultiCab" Language="1033" Version="1.0.0" Manufacturer="Corp" UpgradeCode="{22222222-2222-2222-2222-222222222222}">
            <Media Id="1" Cabinet="#cab1.cab" EmbedCab="yes" />
            <Media Id="2" Cabinet="#cab2.cab" EmbedCab="yes" />
            <Directory Id="TARGETDIR" Name="SourceDir">
                <Component Id="C1" Guid="{33333333-3333-3333-3333-333333333333}">
                    <File Id="F2" Source="!(bindpath.Payload)/d2.bin" DiskId="2" KeyPath="yes" />
                </Component>
                <Component Id="C2" Guid="{44444444-4444-4444-4444-444444444444}">
                    <File Id="F1" Source="!(bindpath.Payload)/d1.bin" DiskId="1" KeyPath="yes" />
                </Component>
            </Directory>
            <Feature Id="Feat" Title="Main" Level="1">
                <ComponentRef Id="C1" />
                <ComponentRef Id="C2" />
            </Feature>
        </Product>
    </Wix>
    "##;

    let obj = Compiler::new().compile(&XmlParser::new().parse(wxs)?)?;
    let mut linker = Linker::new();
    linker.add_bind_path("Payload", &temp_dir);
    linker.add_object(obj);
    let db = linker.link()?;

    crate::check!(linker.embedded_cabinets().contains_key("#cab1.cab"));
    crate::check!(linker.embedded_cabinets().contains_key("#cab2.cab"));
    let media = db.get_records("Media");
    crate::check_eq!(media.len(), 2);
    crate::check_eq!(
        crate::error::slice_get(media, 0)?.get(1),
        Some(&FieldValue::Long(1))
    );
    crate::check_eq!(
        crate::error::slice_get(media, 1)?.get(1),
        Some(&FieldValue::Long(2))
    );

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies `bind_files_and_pack_cabinets` across `none`, `high`, `lzx:18`, `quantum`, and `medium` codecs and external media.
///
/// # Returns
///
/// `Ok(())` when embedded `#mycab1.cab`, `#cab2.cab`, `#cab99.cab` and external `myextcab4.cab`, `cab5.cab` are generated.
///
/// # Errors
///
/// Returns [`MsiError`] if payload writing or cabinet packing fails.
#[test]
fn test_bind_files_compression_codecs_and_external_cabinets() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_codecs_ext_test");
    std::fs::create_dir_all(&temp_dir)?;

    let mut bind_db = LinkedDatabase::default();
    for (did, lvl) in [
        (1i16, "none"),
        (2, "high"),
        (4, "lzx:18"),
        (5, "quantum"),
        (99, "medium"),
    ] {
        bind_db.add_record(
            "WixMediaCompression",
            Record::with_fields(vec![
                FieldValue::Short(did),
                FieldValue::String(lvl.to_string()),
            ]),
        );
    }
    bind_db.add_record(
        "WixMediaCompression",
        Record::with_fields(vec![
            FieldValue::String("not_short".to_string()),
            FieldValue::String("none".to_string()),
        ]),
    );
    for ext_field in [
        FieldValue::Short(4),
        FieldValue::Short(5),
        FieldValue::String("not_short".to_string()),
    ] {
        bind_db.add_record("WixExternalMedia", Record::with_fields(vec![ext_field]));
    }

    for (idx, (fid, did)) in [
        ("FileA", 1i16),
        ("FileB", 2),
        ("FileC", 99),
        ("FileD", 4),
        ("FileE", 5),
    ]
    .into_iter()
    .enumerate()
    {
        let p = temp_dir.join(format!("payload_{idx}.bin"));
        std::fs::write(&p, format!("payload-{fid}"))?;
        bind_db.add_record(
            "WixFile",
            Record::with_fields(vec![
                FieldValue::String(fid.to_string()),
                FieldValue::String(p.to_string_lossy().to_string()),
                FieldValue::Short(did),
            ]),
        );
        bind_db.add_record(
            "File",
            Record::with_fields(vec![
                FieldValue::String(fid.to_string()),
                FieldValue::String("Comp1".to_string()),
                FieldValue::String(format!("{fid}.bin")),
                FieldValue::Long(12),
                FieldValue::Null,
                FieldValue::Null,
                FieldValue::Short(0),
                FieldValue::Short(1),
            ]),
        );
    }

    populate_codec_media_rows(&mut bind_db);

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);
    linker.bind_files_and_pack_cabinets(&mut bind_db)?;

    crate::check!(linker.embedded_cabinets().contains_key("#mycab1.cab"));
    crate::check!(linker.embedded_cabinets().contains_key("#cab2.cab"));
    crate::check!(linker.embedded_cabinets().contains_key("#cab99.cab"));
    crate::check!(linker.external_cabinets().contains_key("myextcab4.cab"));
    crate::check!(linker.external_cabinets().contains_key("cab5.cab"));
    let taken_ext = linker.take_external_cabinets();
    crate::check_eq!(taken_ext.len(), 2);

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Populates `Media` table rows covering explicit, null, empty, and non-`Short` disk entries.
///
/// # Arguments
///
/// * `bind_db` - Mutable [`LinkedDatabase`].
fn populate_codec_media_rows(bind_db: &mut LinkedDatabase) {
    for (did, last_seq, cab) in [
        (
            FieldValue::Short(1),
            FieldValue::Long(10),
            FieldValue::String("mycab1.cab".to_string()),
        ),
        (
            FieldValue::Short(6),
            FieldValue::Long(60),
            FieldValue::String(String::new()),
        ),
        (FieldValue::Short(2), FieldValue::Long(20), FieldValue::Null),
        (
            FieldValue::Short(4),
            FieldValue::Long(40),
            FieldValue::String("#myextcab4.cab".to_string()),
        ),
        (FieldValue::Short(5), FieldValue::Long(50), FieldValue::Null),
        (FieldValue::Null, FieldValue::Null, FieldValue::Null),
        (FieldValue::Short(3), FieldValue::Long(30), FieldValue::Null),
        (
            FieldValue::String("non_short_b".to_string()),
            FieldValue::Null,
            FieldValue::Null,
        ),
    ] {
        bind_db.add_record(
            "Media",
            Record::with_fields(vec![did, last_seq, FieldValue::Null, cab]),
        );
    }
}

/// Verifies `layout_media_and_files` handles empty `File` tables, zero-file disks, and non-`Short` `Media` rows.
#[test]
fn test_layout_media_and_files_empty_and_multicab_alignment() {
    let mut empty_layout_db = LinkedDatabase::default();
    Linker::layout_media_and_files(&mut empty_layout_db);
    assert_eq!(empty_layout_db.get_records("Media").len(), 0);

    let mut zero_media_db = LinkedDatabase::default();
    zero_media_db.add_record(
        "_FileDiskId",
        Record::with_fields(vec![
            FieldValue::String("FileZero".to_string()),
            FieldValue::Short(2),
        ]),
    );
    zero_media_db.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("FileZero".to_string()),
            FieldValue::String("CompZero".to_string()),
            FieldValue::String("filezero.bin".to_string()),
            FieldValue::Long(10),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::Short(1),
        ]),
    );
    zero_media_db.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(1), FieldValue::Long(0)]),
    );
    zero_media_db.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(2), FieldValue::Long(10)]),
    );
    Linker::layout_media_and_files(&mut zero_media_db);
    assert_eq!(zero_media_db.get_records("Media").len(), 2);

    let mut layout_db = LinkedDatabase::default();
    layout_db.add_record(
        "_FileDiskId",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );
    layout_db.add_record(
        "_FileDiskId",
        Record::with_fields(vec![
            FieldValue::String("FileX".to_string()),
            FieldValue::Short(1),
        ]),
    );
    layout_db.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::Null,
            FieldValue::String("CompX".to_string()),
        ]),
    );
    layout_db.add_record(
        "File",
        Record::with_fields(vec![
            FieldValue::String("FileX".to_string()),
            FieldValue::String("CompX".to_string()),
            FieldValue::String("fileX.bin".to_string()),
            FieldValue::Long(10),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(0),
            FieldValue::Short(1),
        ]),
    );
    layout_db.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Long(50)]),
    );
    layout_db.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(2), FieldValue::Null]),
    );
    layout_db.add_record(
        "Media",
        Record::with_fields(vec![FieldValue::Short(1), FieldValue::Long(10)]),
    );
    Linker::layout_media_and_files(&mut layout_db);
    assert_eq!(layout_db.get_records("Media").len(), 3);
}
