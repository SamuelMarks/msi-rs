//! `WixVariable`, branding bitmap/icon, localization token, and `ScrollableText` EULA binding tests.

use super::super::{LinkedDatabase, Linker};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::wix::localization::{LocalizationCatalog, WixLocString, WixLocalization};

/// Builds a `ScrollableText` `Control` record with optional initial text at column 9.
///
/// # Arguments
///
/// * `ctrl_id` - Control primary key identifier on `LicenseAgreementDlg`.
/// * `text` - Initial `Text` column value (`FieldValue::Null`, `FieldValue::String`, etc.).
///
/// # Returns
///
/// 12-column `Control` table [`Record`].
fn make_scrollable_control(ctrl_id: &str, text: FieldValue) -> Record {
    Record::with_fields(vec![
        FieldValue::String("LicenseAgreementDlg".to_string()),
        FieldValue::String(ctrl_id.to_string()),
        FieldValue::String("ScrollableText".to_string()),
        FieldValue::Short(20),
        FieldValue::Short(60),
        FieldValue::Short(330),
        FieldValue::Short(140),
        FieldValue::Long(7),
        FieldValue::Null,
        text,
        FieldValue::Null,
        FieldValue::Null,
    ])
}

/// Verifies `resolve_wix_variables` binds `WixUIExclamationIco`, inline RTF, `.rtf` files, and `WixUILicenseTxt`.
///
/// # Returns
///
/// `Ok(())` when icon streams and RTF `ScrollableText` contents are bound accurately.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary fixture creation fails.
#[test]
fn test_resolve_wix_variables_exclamation_ico_and_inline_rtf() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_vars_inline_test");
    std::fs::create_dir_all(&temp_dir)?;

    let ico_path = temp_dir.join("excl.ico");
    std::fs::write(&ico_path, b"\x00\x00\x01\x00")?;
    let rtf_path = temp_dir.join("license.rtf");
    std::fs::write(&rtf_path, "{\x5crtf1\x5cansi File RTF EULA}")?;

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);

    let mut db_raw = LinkedDatabase::default();
    db_raw.add_record(
        "WixVariable",
        Record::with_fields(vec![
            FieldValue::String("WixUILicenseRtf".to_string()),
            FieldValue::String("{\x5crtf1\x5cansi Inline RTF}".to_string()),
        ]),
    );
    db_raw.add_record(
        "WixVariable",
        Record::with_fields(vec![
            FieldValue::String("WixUIExclamationIco".to_string()),
            FieldValue::String(ico_path.to_string_lossy().to_string()),
        ]),
    );
    db_raw.add_record(
        "Control",
        make_scrollable_control("AgreementText", FieldValue::Null),
    );
    db_raw.add_record(
        "Control",
        make_scrollable_control(
            "AlreadyRtfText",
            FieldValue::String("{\x5crtf1\x5cansi Existing}".to_string()),
        ),
    );
    db_raw.add_record(
        "Control",
        make_scrollable_control("NonStringText", FieldValue::Short(1)),
    );
    linker.resolve_wix_variables(&mut db_raw);
    crate::check!(linker
        .embedded_cabinets()
        .contains_key("WixUIExclamationIco"));
    crate::check_eq!(
        crate::error::slice_get(db_raw.get_records("Control"), 0)?.get(9),
        Some(&FieldValue::String(
            "{\x5crtf1\x5cansi Inline RTF}".to_string()
        ))
    );
    crate::check_eq!(
        crate::error::slice_get(db_raw.get_records("Control"), 1)?.get(9),
        Some(&FieldValue::String(
            "{\x5crtf1\x5cansi Existing}".to_string()
        ))
    );

    let mut db_rtf_file = LinkedDatabase::default();
    db_rtf_file.add_record(
        "WixVariable",
        Record::with_fields(vec![
            FieldValue::String("WixUILicenseRtf".to_string()),
            FieldValue::String(rtf_path.to_string_lossy().to_string()),
        ]),
    );
    db_rtf_file.add_record(
        "Control",
        make_scrollable_control(
            "PlaceholderRtf",
            FieldValue::String("!(wix.WixUILicenseRtf)".to_string()),
        ),
    );
    db_rtf_file.add_record(
        "Control",
        Record::with_fields(vec![
            FieldValue::String("LicenseAgreementDlg".to_string()),
            FieldValue::String("CancelBtn".to_string()),
            FieldValue::String("PushButton".to_string()),
        ]),
    );
    linker.resolve_wix_variables(&mut db_rtf_file);
    crate::check_eq!(
        crate::error::slice_get(db_rtf_file.get_records("Control"), 0)?.get(9),
        Some(&FieldValue::String(
            "{\x5crtf1\x5cansi File RTF EULA}".to_string()
        ))
    );

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies `WixUIBannerBmp`, `WixUIDialogBmp`, `WixUILicenseTxt`, and `!(loc.*)` localization expansion.
///
/// # Returns
///
/// `Ok(())` when branding bitmaps, localized properties, and converted plain-text EULAs are populated.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary fixture creation or localization token expansion fails.
#[test]
fn test_resolve_wix_variables_banners_icons_and_txt_eula() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_banners_loc_test");
    std::fs::create_dir_all(&temp_dir)?;

    let banner_file = temp_dir.join("banner.bmp");
    std::fs::write(&banner_file, b"BMfakebanner")?;
    let dialog_file = temp_dir.join("dialog.bmp");
    std::fs::write(&dialog_file, b"BMfakedialog")?;
    let txt_license_file = temp_dir.join("license.txt");
    std::fs::write(&txt_license_file, b"Plain text license agreement.")?;

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);

    let mut wxl = WixLocalization::new();
    wxl.culture = Some("en-US".to_string());
    wxl.add_string(WixLocString::new(
        "MyLocString".to_string(),
        "Resolved Loc String".to_string(),
        true,
    ));
    let mut loc_catalog = LocalizationCatalog::new();
    loc_catalog.add_document(wxl);
    linker.set_localization_catalog(loc_catalog);

    let mut var_db = LinkedDatabase::default();
    var_db.add_record(
        "WixVariable",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );
    for (var_key, var_val) in [
        ("UnusedVar", "UnusedVal".to_string()),
        ("WixUIBannerBmp", banner_file.to_string_lossy().to_string()),
        ("WixUIDialogBmp", dialog_file.to_string_lossy().to_string()),
        ("WixUILicenseRtf", "license.txt".to_string()),
    ] {
        var_db.add_record(
            "WixVariable",
            Record::with_fields(vec![
                FieldValue::String(var_key.to_string()),
                FieldValue::String(var_val),
            ]),
        );
    }
    var_db.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("TESTPROP".to_string()),
            FieldValue::String("ValueWith!(wix.WixUILicenseRtf)".to_string()),
            FieldValue::Short(1),
        ]),
    );
    var_db.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("LOC_PROP".to_string()),
            FieldValue::String("!(loc.MyLocString)".to_string()),
        ]),
    );
    var_db.add_record(
        "Control",
        make_scrollable_control("AgreementText", FieldValue::Null),
    );
    var_db.add_record(
        "Control",
        Record::with_fields(vec![
            FieldValue::String("LicenseAgreementDlg".to_string()),
            FieldValue::String("ShortControl".to_string()),
            FieldValue::String("ScrollableText".to_string()),
        ]),
    );

    linker.expand_localization_tokens(&mut var_db)?;
    linker.resolve_wix_variables(&mut var_db);

    let binaries = var_db.get_records("Binary");
    crate::check!(binaries
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("WixUIBannerBmp".to_string()))));
    crate::check!(binaries
        .iter()
        .any(|r| r.get(0) == Some(&FieldValue::String("WixUIDialogBmp".to_string()))));
    crate::check_eq!(
        crate::error::slice_get(var_db.get_records("Property"), 1)?.get(1),
        Some(&FieldValue::String("Resolved Loc String".to_string()))
    );
    crate::check!(format!(
        "{:?}",
        crate::error::slice_get(var_db.get_records("Control"), 0)?.get(9)
    )
    .contains("Plain text license agreement."));

    verify_inline_wix_ui_license_txt(&mut linker);
    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies `WixUILicenseTxt` inline plain-text EULA substitution into `ScrollableText` controls.
///
/// # Arguments
///
/// * `linker` - Mutable [`Linker`] instance.
fn verify_inline_wix_ui_license_txt(linker: &mut Linker) {
    let mut txt_var_db = LinkedDatabase::default();
    txt_var_db.add_record(
        "WixVariable",
        Record::with_fields(vec![
            FieldValue::String("WixUILicenseTxt".to_string()),
            FieldValue::String("Inline Plain Text License".to_string()),
        ]),
    );
    txt_var_db.add_record(
        "Control",
        make_scrollable_control(
            "TxtCtrl",
            FieldValue::String("!(wix.WixUILicenseTxt)".to_string()),
        ),
    );
    linker.resolve_wix_variables(&mut txt_var_db);
    assert!(format!(
        "{:?}",
        txt_var_db
            .get_records("Control")
            .first()
            .cloned()
            .unwrap_or_default()
            .get(9)
    )
    .contains("Inline Plain Text License"));
}

/// Verifies `resolve_wix_variables` gracefully handles missing or directory-backed bitmap, icon, and license paths.
///
/// # Returns
///
/// `Ok(())` when unreadable/missing variable paths fall back without panicking.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary directory creation fails.
#[test]
fn test_resolve_wix_variables_unreadable_and_missing_assets() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_unreadable_vars_test");
    let unreadable_dir = temp_dir.join("dir_asset");
    std::fs::create_dir_all(&unreadable_dir)?;

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);

    let mut empty_var_db = LinkedDatabase::default();
    linker.resolve_wix_variables(&mut empty_var_db);

    let mut no_ctrl_db = LinkedDatabase::default();
    no_ctrl_db.add_record(
        "WixVariable",
        Record::with_fields(vec![
            FieldValue::String("WixUILicenseRtf".to_string()),
            FieldValue::String("missing_eula_12345.rtf".to_string()),
        ]),
    );
    linker.resolve_wix_variables(&mut no_ctrl_db);

    let mut unresolved_db = LinkedDatabase::default();
    unresolved_db.add_record(
        "WixVariable",
        Record::with_fields(vec![
            FieldValue::String("WixUILicenseRtf".to_string()),
            FieldValue::String("missing_eula_12345.rtf".to_string()),
        ]),
    );
    unresolved_db.add_record(
        "WixVariable",
        Record::with_fields(vec![
            FieldValue::String("WixUIBannerBmp".to_string()),
            FieldValue::String("missing_banner_12345.bmp".to_string()),
        ]),
    );
    unresolved_db.add_record(
        "Control",
        make_scrollable_control("AgreementText", FieldValue::String(String::new())),
    );
    linker.resolve_wix_variables(&mut unresolved_db);
    crate::check_eq!(
        crate::error::slice_get(unresolved_db.get_records("Control"), 0)?.get(9),
        Some(&FieldValue::String("missing_eula_12345.rtf".to_string()))
    );

    let mut dir_err_db = LinkedDatabase::default();
    for var_name in [
        "WixUIBannerBmp",
        "WixUIDialogBmp",
        "WixUILicenseRtf",
        "WixUIInfoIco",
    ] {
        dir_err_db.add_record(
            "WixVariable",
            Record::with_fields(vec![
                FieldValue::String(var_name.to_string()),
                FieldValue::String(unreadable_dir.to_string_lossy().to_string()),
            ]),
        );
    }
    dir_err_db.add_record(
        "WixVariable",
        Record::with_fields(vec![
            FieldValue::String("WixUIExclamationIco".to_string()),
            FieldValue::String("missing_ico_12345.ico".to_string()),
        ]),
    );
    dir_err_db.add_record(
        "Control",
        make_scrollable_control(
            "AgreementText",
            FieldValue::String("Plain Override".to_string()),
        ),
    );
    linker.resolve_wix_variables(&mut dir_err_db);
    crate::check_eq!(
        crate::error::slice_get(dir_err_db.get_records("Control"), 0)?.get(9),
        Some(&FieldValue::String(
            unreadable_dir.to_string_lossy().to_string()
        ))
    );

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies `bind_text_sources` resolves `.rtf`, `.txt`, and `!(bindpath.rtf:...)` `ScrollableText` controls.
///
/// # Returns
///
/// `Ok(())` when valid text sources convert to RTF and non-file literal text is preserved.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary fixture setup or valid text binding fails.
#[test]
fn test_bind_text_sources_valid_rtf_and_txt_controls() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_bind_text_ok_test");
    std::fs::create_dir_all(&temp_dir)?;

    let rtf_file = temp_dir.join("eula.rtf");
    std::fs::write(&rtf_file, "{\x5crtf1\x5cansi Bound RTF}")?;
    let txt_file = temp_dir.join("eula.txt");
    std::fs::write(&txt_file, "Bound Plain Text")?;

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);

    let mut db = LinkedDatabase::default();
    linker.bind_text_sources(&mut db)?;

    db.add_record(
        "Control",
        make_scrollable_control(
            "RtfCtrl",
            FieldValue::String(format!("!(bindpath.rtf:{})", rtf_file.display())),
        ),
    );
    db.add_record(
        "Control",
        make_scrollable_control("TxtCtrl", FieldValue::String("eula.txt".to_string())),
    );
    db.add_record(
        "Control",
        make_scrollable_control("EmptyCtrl", FieldValue::String("   ".to_string())),
    );
    db.add_record(
        "Control",
        make_scrollable_control(
            "InlineLiteralCtrl",
            FieldValue::String("Plain non-path inline description".to_string()),
        ),
    );
    db.add_record(
        "Control",
        make_scrollable_control("NullCtrl", FieldValue::Null),
    );
    db.add_record(
        "Control",
        Record::with_fields(vec![
            FieldValue::String("LicenseAgreementDlg".to_string()),
            FieldValue::String("NextBtn".to_string()),
            FieldValue::String("PushButton".to_string()),
        ]),
    );

    linker.bind_text_sources(&mut db)?;
    let ctrls = db.get_records("Control");
    crate::check_eq!(
        crate::error::slice_get(ctrls, 0)?.get(9),
        Some(&FieldValue::String(
            "{\x5crtf1\x5cansi Bound RTF}".to_string()
        ))
    );
    crate::check!(
        format!("{:?}", crate::error::slice_get(ctrls, 1)?.get(9)).contains("Bound Plain Text")
    );
    crate::check_eq!(
        crate::error::slice_get(ctrls, 3)?.get(9),
        Some(&FieldValue::String(
            "Plain non-path inline description".to_string()
        ))
    );

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies `bind_text_sources` returns [`MsiError::WixLinker`] on missing or unreadable `.rtf`/`.txt` files.
///
/// # Returns
///
/// `Ok(())` when both missing and directory-backed `ScrollableText` file paths fail cleanly.
///
/// # Errors
///
/// Returns [`MsiError`] if temporary directory setup fails.
#[test]
fn test_bind_text_sources_icons_and_error_branches() -> Result<()> {
    let temp_dir = std::env::temp_dir().join("msi_linker_bind_text_err_test");
    let bad_rtf_dir = temp_dir.join("unreadable.rtf");
    std::fs::create_dir_all(&bad_rtf_dir)?;

    let mut linker = Linker::new();
    linker.add_base_dir(&temp_dir);

    let mut missing_db = LinkedDatabase::default();
    missing_db.add_record(
        "Control",
        make_scrollable_control(
            "MissingRtf",
            FieldValue::String("missing_eula_xyz.rtf".to_string()),
        ),
    );
    crate::check!(matches!(
        linker.bind_text_sources(&mut missing_db),
        Err(MsiError::WixLinker { ref message }) if message.contains("unresolved ScrollableText")
    ));

    let mut explicit_missing_db = LinkedDatabase::default();
    explicit_missing_db.add_record(
        "Control",
        make_scrollable_control(
            "MissingBindRtf",
            FieldValue::String("!(bindpath.rtf:missing_no_ext)".to_string()),
        ),
    );
    crate::check!(matches!(
        linker.bind_text_sources(&mut explicit_missing_db),
        Err(MsiError::WixLinker { .. })
    ));

    let mut unreadable_db = LinkedDatabase::default();
    unreadable_db.add_record(
        "Control",
        make_scrollable_control(
            "DirRtf",
            FieldValue::String(bad_rtf_dir.to_string_lossy().to_string()),
        ),
    );
    crate::check!(matches!(
        linker.bind_text_sources(&mut unreadable_db),
        Err(MsiError::WixLinker { ref message }) if message.contains("failed reading ScrollableText")
    ));

    drop(std::fs::remove_dir_all(&temp_dir));
    Ok(())
}
