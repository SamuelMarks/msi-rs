//! Embedded `WiX` Standard UI Dialog Library (`WixUIExtension`).
//!
//! Provides complete relational UI table definitions and assets for standard `WiX` wizard dialog sets:
//! - `WixUI_InstallDir`
//! - `WixUI_FeatureTree`
//! - `WixUI_Mondo`
//! - `WixUI_Minimal`
//! - `WixUI_Advanced`
//!
//! Populates `Dialog`, `Control`, `RadioButton`, `ControlEvent`, `ControlCondition`, `EventMapping`,
//! `TextStyle`, `UIText`, `ActionText`, `Error`, `InstallUISequence`, `AdminUISequence`, `Property`,
//! and `Binary` tables (with embedded `.bmp`/`.ico` streams) according to official `WiX` schemas.

use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::wix::linker::LinkedDatabase;
use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

/// Default embedded Rich Text Format EULA used when `WixUILicenseRtf` is not overridden.
const DEFAULT_WIXUI_LICENSE_RTF: &str = "{\x5crtf1\x5cansi\x5cdeff0{\x5cfonttbl{\x5cf0\x5cfnil\x5cfcharset0 Tahoma;}}\x5cviewkind4\x5cuc1\x5cpard\x5clang1033\x5cf0\x5cfs16\x5cb End-User License Agreement\x5cb0\x5cpar\x5cpar Please read the following license terms carefully before installing this software. By clicking Next or Install, you accept the terms of this agreement.\x5cpar}";

/// Standard `WiX` UI dialog set selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WixUiDialogSet {
    /// Single-directory installation wizard (`WixUI_InstallDir`).
    #[default]
    InstallDir,
    /// Hierarchical feature selection tree (`WixUI_FeatureTree`).
    FeatureTree,
    /// Full installation suite with Typical, Custom, Complete choices (`WixUI_Mondo`).
    Mondo,
    /// Single-screen minimal installer (`WixUI_Minimal`).
    Minimal,
    /// Advanced scope-selection wizard (`WixUI_Advanced`).
    Advanced,
}

impl fmt::Display for WixUiDialogSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InstallDir => write!(f, "WixUI_InstallDir"),
            Self::FeatureTree => write!(f, "WixUI_FeatureTree"),
            Self::Mondo => write!(f, "WixUI_Mondo"),
            Self::Minimal => write!(f, "WixUI_Minimal"),
            Self::Advanced => write!(f, "WixUI_Advanced"),
        }
    }
}

impl FromStr for WixUiDialogSet {
    type Err = crate::error::MsiError;

    fn from_str(s: &str) -> Result<Self> {
        match s.to_ascii_lowercase().as_str() {
            "wixui_installdir" | "installdir" => Ok(Self::InstallDir),
            "wixui_featuretree" | "featuretree" => Ok(Self::FeatureTree),
            "wixui_mondo" | "mondo" => Ok(Self::Mondo),
            "wixui_minimal" | "minimal" => Ok(Self::Minimal),
            "wixui_advanced" | "advanced" => Ok(Self::Advanced),
            _ => Err(crate::error::MsiError::WixCompiler {
                element: "UIRef".to_string(),
                message: format!("Unknown WiX UI dialog set '{s}'"),
            }),
        }
    }
}

/// Generates a valid 24-bit uncompressed Windows BMP byte buffer.
///
/// # Arguments
///
/// * `width` - Image width in pixels.
/// * `height` - Image height in pixels.
/// * `red` - Background red component (0..=255).
/// * `green` - Background green component (0..=255).
/// * `blue` - Background blue component (0..=255).
///
/// # Returns
///
/// Valid `.bmp` binary data.
#[must_use]
#[allow(
    clippy::cast_possible_wrap,
    reason = "Unsigned protocol or binary format width intentionally reinterpreted as signed integer"
)]
pub fn generate_placeholder_bmp(width: u32, height: u32, red: u8, green: u8, blue: u8) -> Vec<u8> {
    let row_bytes = width.saturating_mul(3);
    let padding_bytes = 4_u32.saturating_sub(row_bytes % 4) % 4;
    let stride = row_bytes.saturating_add(padding_bytes);
    let image_size = stride.saturating_mul(height);
    let file_size = image_size.saturating_add(54);

    let mut buf = Vec::with_capacity(file_size as usize);

    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes());

    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(width as i32).to_le_bytes());
    buf.extend_from_slice(&(height as i32).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&24u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&image_size.to_le_bytes());
    buf.extend_from_slice(&2835u32.to_le_bytes());
    buf.extend_from_slice(&2835u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    for _ in 0..height {
        for _ in 0..width {
            buf.push(blue);
            buf.push(green);
            buf.push(red);
        }
        buf.extend(std::iter::repeat_n(0, padding_bytes as usize));
    }

    buf
}

/// Generates a valid 32-bit RGBA Windows ICO byte buffer.
///
/// # Arguments
///
/// * `width` - Icon width in pixels (typically 16 or 32).
/// * `height` - Icon height in pixels (typically 16 or 32).
/// * `red` - Foreground red component (0..=255).
/// * `green` - Foreground green component (0..=255).
/// * `blue` - Foreground blue component (0..=255).
///
/// # Returns
///
/// Valid `.ico` binary data.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "Bounded binary format or domain value fits within target integer width"
)]
#[allow(
    clippy::cast_possible_wrap,
    reason = "Unsigned protocol or binary format width intentionally reinterpreted as signed integer"
)]
pub fn generate_placeholder_ico(width: u32, height: u32, red: u8, green: u8, blue: u8) -> Vec<u8> {
    let xor_bytes = width.saturating_mul(height).saturating_mul(4);
    let and_mask_stride = width.div_ceil(32).saturating_mul(4);
    let and_bytes = and_mask_stride.saturating_mul(height);
    let image_size = xor_bytes.saturating_add(40).saturating_add(and_bytes);
    let total_file_size = 22_u32.saturating_add(image_size);

    let mut buf = Vec::with_capacity(total_file_size as usize);

    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());

    buf.push(width as u8);
    buf.push(height as u8);
    buf.push(0);
    buf.push(0);
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&image_size.to_le_bytes());
    buf.extend_from_slice(&22u32.to_le_bytes());

    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(width as i32).to_le_bytes());
    buf.extend_from_slice(&(height.saturating_mul(2) as i32).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&xor_bytes.saturating_add(and_bytes).to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    for _ in 0..height {
        for _ in 0..width {
            buf.push(blue);
            buf.push(green);
            buf.push(red);
            buf.push(255);
        }
    }

    buf.extend(std::iter::repeat_n(0u8, and_bytes as usize));
    buf
}

/// Static `Dialog` table row tuple `(name, width, height, attributes, title, first, default, cancel)`.
type UiDialogSpec = (
    &'static str,
    i16,
    i16,
    i32,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

/// Static `Control` table row tuple `(dialog, id, type, x, y, width, height, attributes, property, text)`.
type UiControlSpec = (
    &'static str,
    &'static str,
    &'static str,
    i16,
    i16,
    i16,
    i16,
    i32,
    Option<&'static str>,
    Option<&'static str>,
);

/// Static `ControlEvent` table row tuple `(dialog, control, event, argument, condition, ordering)`.
type UiEventSpec = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    i16,
);

/// Returns `true` if `dlg_name` belongs to `dialog_set`.
///
/// # Arguments
///
/// * `dialog_set` - Active [`WixUiDialogSet`].
/// * `dlg_name` - Dialog identifier to test.
///
/// # Returns
///
/// `true` when `dlg_name` should be emitted for `dialog_set`.
fn dialog_included_in_set(dialog_set: WixUiDialogSet, dlg_name: &str) -> bool {
    match dlg_name {
        "InstallDirDlg" => matches!(
            dialog_set,
            WixUiDialogSet::InstallDir | WixUiDialogSet::Advanced
        ),
        "CustomizeDlg" => matches!(
            dialog_set,
            WixUiDialogSet::FeatureTree | WixUiDialogSet::Mondo | WixUiDialogSet::Advanced
        ),
        "SetupTypeDlg" => matches!(dialog_set, WixUiDialogSet::Mondo),
        "InstallScopeDlg" => matches!(dialog_set, WixUiDialogSet::Advanced),
        "BrowseDlg" | "LicenseAgreementDlg" => !matches!(dialog_set, WixUiDialogSet::Minimal),
        _ => true,
    }
}

/// Standard `WixUIExtension` dialog specifications.
const STANDARD_UI_DIALOGS: &[UiDialogSpec] = &[
    (
        "PrepareDlg",
        370,
        270,
        1,
        "[ProductName] Setup",
        "Cancel",
        "Cancel",
        "Cancel",
    ),
    (
        "WelcomeDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Next",
        "Next",
        "Cancel",
    ),
    (
        "LicenseAgreementDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Buttons",
        "Next",
        "Cancel",
    ),
    (
        "InstallDirDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Next",
        "Next",
        "Cancel",
    ),
    (
        "BrowseDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "PathEdit",
        "OK",
        "Cancel",
    ),
    (
        "CustomizeDlg",
        370,
        270,
        35,
        "[ProductName] Setup",
        "Tree",
        "Next",
        "Cancel",
    ),
    (
        "VerifyReadyDlg",
        370,
        270,
        35,
        "[ProductName] Setup",
        "Install",
        "Install",
        "Cancel",
    ),
    (
        "ProgressDlg",
        370,
        270,
        1,
        "[ProductName] Setup",
        "Cancel",
        "Cancel",
        "Cancel",
    ),
    (
        "ExitDialog",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Finish",
        "Finish",
        "Finish",
    ),
    (
        "MaintenanceWelcomeDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Next",
        "Next",
        "Cancel",
    ),
    (
        "MaintenanceTypeDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "RepairButton",
        "RepairButton",
        "Cancel",
    ),
    (
        "ResumeDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Install",
        "Install",
        "Cancel",
    ),
    (
        "UserExit",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Finish",
        "Finish",
        "Finish",
    ),
    (
        "FatalError",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Finish",
        "Finish",
        "Finish",
    ),
    (
        "CancelDlg",
        260,
        85,
        3,
        "[ProductName] Setup",
        "No",
        "No",
        "No",
    ),
    (
        "ErrorDlg",
        270,
        105,
        65_539,
        "[ProductName] Setup",
        "ErrorText",
        "O",
        "C",
    ),
    (
        "SetupTypeDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "TypicalButton",
        "TypicalButton",
        "Cancel",
    ),
    (
        "InstallScopeDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "Next",
        "Next",
        "Cancel",
    ),
    (
        "FilesInUse",
        370,
        270,
        19,
        "[ProductName] Setup",
        "Retry",
        "Retry",
        "Exit",
    ),
    (
        "MsiRMFilesInUse",
        370,
        270,
        19,
        "[ProductName] Setup",
        "OK",
        "OK",
        "Cancel",
    ),
    (
        "DiskCostDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "OK",
        "OK",
        "OK",
    ),
    (
        "OutOfDiskDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "OK",
        "OK",
        "OK",
    ),
    (
        "OutOfRbDiskDlg",
        370,
        270,
        3,
        "[ProductName] Setup",
        "No",
        "No",
        "No",
    ),
    (
        "WaitForCostingDlg",
        260,
        85,
        3,
        "[ProductName] Setup",
        "Return",
        "Return",
        "Return",
    ),
];

/// Standard `Control` rows across all `WixUIExtension` dialogs (dialog units: 370x44 banner, 370x234 full bitmap).
const STANDARD_UI_CONTROLS: &[UiControlSpec] = &[
    // PrepareDlg
    ("PrepareDlg", "Bitmap", "Bitmap", 0, 0, 370, 234, 1, None, Some("WixUI_Bmp_Dialog")),
    ("PrepareDlg", "Title", "Text", 135, 20, 220, 60, 196_611, None, Some(r"{\WixUI_Font_Bigger}Welcome to the [ProductName] Setup Wizard")),
    ("PrepareDlg", "Description", "Text", 135, 70, 220, 20, 196_611, None, Some("Please wait while the Setup Wizard prepares to guide you through the installation.")),
    ("PrepareDlg", "ActionText", "Text", 135, 110, 220, 20, 196_611, None, None),
    ("PrepareDlg", "ActionData", "Text", 135, 135, 220, 30, 196_611, None, None),
    ("PrepareDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    ("PrepareDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    // WelcomeDlg
    ("WelcomeDlg", "Bitmap", "Bitmap", 0, 0, 370, 234, 1, None, Some("WixUI_Bmp_Dialog")),
    ("WelcomeDlg", "Title", "Text", 135, 20, 220, 60, 196_611, None, Some(r"{\WixUI_Font_Bigger}Welcome to the [ProductName] Setup Wizard")),
    ("WelcomeDlg", "Description", "Text", 135, 80, 220, 60, 196_611, None, Some("The Setup Wizard will install [ProductName] on your computer. Click Next to continue or Cancel to exit the Setup Wizard.")),
    ("WelcomeDlg", "Next", "PushButton", 236, 243, 56, 17, 3, None, Some("&Next")),
    ("WelcomeDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("WelcomeDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // LicenseAgreementDlg
    ("LicenseAgreementDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("LicenseAgreementDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("LicenseAgreementDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}End-User License Agreement")),
    ("LicenseAgreementDlg", "Description", "Text", 25, 23, 280, 15, 196_611, None, Some("Please read the following license agreement carefully")),
    ("LicenseAgreementDlg", "LicenseText", "ScrollableText", 20, 60, 330, 140, 7, None, Some(DEFAULT_WIXUI_LICENSE_RTF)),
    ("LicenseAgreementDlg", "Buttons", "RadioButtonGroup", 20, 205, 330, 25, 3, Some("LicenseAccepted"), None),
    ("LicenseAgreementDlg", "Back", "PushButton", 180, 243, 56, 17, 3, None, Some("&Back")),
    ("LicenseAgreementDlg", "Next", "PushButton", 236, 243, 56, 17, 3, None, Some("&Next")),
    ("LicenseAgreementDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("LicenseAgreementDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // InstallDirDlg
    ("InstallDirDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("InstallDirDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("InstallDirDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Destination Folder")),
    ("InstallDirDlg", "Description", "Text", 25, 23, 280, 15, 196_611, None, Some("Click Next to install to the default folder or click Change to choose another.")),
    ("InstallDirDlg", "FolderLabel", "Text", 20, 60, 290, 30, 196_611, None, Some("Install [ProductName] to:")),
    ("InstallDirDlg", "Folder", "PathEdit", 20, 100, 320, 18, 3, Some("WIXUI_INSTALLDIR"), None),
    ("InstallDirDlg", "ChangeFolder", "PushButton", 20, 125, 56, 17, 3, None, Some("C&hange...")),
    ("InstallDirDlg", "Back", "PushButton", 180, 243, 56, 17, 3, None, Some("&Back")),
    ("InstallDirDlg", "Next", "PushButton", 236, 243, 56, 17, 3, None, Some("&Next")),
    ("InstallDirDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("InstallDirDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // CustomizeDlg
    ("CustomizeDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("CustomizeDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("CustomizeDlg", "Title", "Text", 15, 6, 210, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Custom Setup")),
    ("CustomizeDlg", "Description", "Text", 25, 23, 280, 15, 196_611, None, Some("Select the way you want features to be installed.")),
    ("CustomizeDlg", "Tree", "SelectionTree", 25, 85, 175, 115, 7, Some("_BrowseProperty"), Some("Tree of selections")),
    ("CustomizeDlg", "Browse", "PushButton", 294, 210, 66, 17, 3, None, Some("&Browse...")),
    ("CustomizeDlg", "Reset", "PushButton", 10, 243, 56, 17, 3, None, Some("Re&set")),
    ("CustomizeDlg", "DiskCost", "PushButton", 72, 243, 56, 17, 3, None, Some("Disk &Usage")),
    ("CustomizeDlg", "Box", "GroupBox", 210, 81, 150, 118, 1, None, None),
    ("CustomizeDlg", "ItemDescription", "Text", 215, 90, 131, 50, 3, None, Some("Multiline description of the currently selected item.")),
    ("CustomizeDlg", "ItemSize", "Text", 215, 145, 131, 50, 3, None, Some("The size of the currently selected item.")),
    ("CustomizeDlg", "Location", "Text", 90, 210, 200, 20, 3, None, Some("<The selection's path>")),
    ("CustomizeDlg", "LocationLabel", "Text", 25, 210, 65, 10, 3, None, Some("Location:")),
    ("CustomizeDlg", "Back", "PushButton", 180, 243, 56, 17, 3, None, Some("&Back")),
    ("CustomizeDlg", "Next", "PushButton", 236, 243, 56, 17, 3, None, Some("&Next")),
    ("CustomizeDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("CustomizeDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // VerifyReadyDlg
    ("VerifyReadyDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("VerifyReadyDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("VerifyReadyDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Ready to install [ProductName]")),
    ("VerifyReadyDlg", "Description", "Text", 25, 23, 280, 15, 196_611, None, Some("Click Install to begin the installation.")),
    ("VerifyReadyDlg", "Back", "PushButton", 180, 243, 56, 17, 3, None, Some("&Back")),
    ("VerifyReadyDlg", "Install", "PushButton", 236, 243, 56, 17, 3, None, Some("&Install")),
    ("VerifyReadyDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("VerifyReadyDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // ProgressDlg
    ("ProgressDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("ProgressDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("ProgressDlg", "Title", "Text", 20, 15, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Installing [ProductName]")),
    ("ProgressDlg", "Text", "Text", 35, 65, 300, 30, 3, None, Some("Please wait while the Setup Wizard installs [ProductName].")),
    ("ProgressDlg", "StatusLabel", "Text", 35, 100, 35, 10, 3, None, Some("Status:")),
    ("ProgressDlg", "ActionText", "Text", 70, 100, 265, 10, 196_611, None, None),
    ("ProgressDlg", "ProgressBar", "ProgressBar", 35, 115, 300, 10, 65_537, None, Some("Progress done")),
    ("ProgressDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("ProgressDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // ExitDialog
    ("ExitDialog", "Bitmap", "Bitmap", 0, 0, 370, 234, 1, None, Some("WixUI_Bmp_Dialog")),
    ("ExitDialog", "Title", "Text", 135, 20, 220, 60, 196_611, None, Some(r"{\WixUI_Font_Bigger}Completed the [ProductName] Setup Wizard")),
    ("ExitDialog", "Description", "Text", 135, 70, 220, 40, 196_611, None, Some("Click the Finish button to exit the Setup Wizard.")),
    ("ExitDialog", "LaunchCheckBox", "CheckBox", 135, 190, 220, 20, 2, Some("WIXUI_EXITDIALOGOPTIONALCHECKBOX"), Some("[WIXUI_EXITDIALOGOPTIONALCHECKBOXTEXT]")),
    ("ExitDialog", "Back", "PushButton", 180, 243, 56, 17, 1, None, Some("&Back")),
    ("ExitDialog", "Finish", "PushButton", 236, 243, 56, 17, 3, None, Some("&Finish")),
    ("ExitDialog", "Cancel", "PushButton", 304, 243, 56, 17, 1, None, Some("Cancel")),
    ("ExitDialog", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // SetupTypeDlg
    ("SetupTypeDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("SetupTypeDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("SetupTypeDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Choose Setup Type")),
    ("SetupTypeDlg", "Description", "Text", 25, 23, 280, 15, 196_611, None, Some("Choose the setup type that best suits your needs.")),
    ("SetupTypeDlg", "TypicalButton", "PushButton", 30, 70, 56, 17, 3, None, Some("&Typical")),
    ("SetupTypeDlg", "TypicalText", "Text", 95, 70, 240, 20, 3, None, Some("Installs the most common program features.")),
    ("SetupTypeDlg", "CustomButton", "PushButton", 30, 110, 56, 17, 3, None, Some("Cu&stom")),
    ("SetupTypeDlg", "CustomText", "Text", 95, 110, 240, 20, 3, None, Some("Allows users to choose which program features will be installed.")),
    ("SetupTypeDlg", "CompleteButton", "PushButton", 30, 150, 56, 17, 3, None, Some("C&omplete")),
    ("SetupTypeDlg", "CompleteText", "Text", 95, 150, 240, 20, 3, None, Some("All program features will be installed.")),
    ("SetupTypeDlg", "Back", "PushButton", 180, 243, 56, 17, 3, None, Some("&Back")),
    ("SetupTypeDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("SetupTypeDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // InstallScopeDlg
    ("InstallScopeDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("InstallScopeDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("InstallScopeDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Installation Scope")),
    ("InstallScopeDlg", "Description", "Text", 25, 23, 280, 15, 196_611, None, Some("Choose the installation scope.")),
    ("InstallScopeDlg", "ScopeButtons", "RadioButtonGroup", 30, 70, 300, 60, 3, Some("WixAppFolder"), None),
    ("InstallScopeDlg", "Back", "PushButton", 180, 243, 56, 17, 3, None, Some("&Back")),
    ("InstallScopeDlg", "Next", "PushButton", 236, 243, 56, 17, 3, None, Some("&Next")),
    ("InstallScopeDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("InstallScopeDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // BrowseDlg
    ("BrowseDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("BrowseDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("BrowseDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Change destination folder")),
    ("BrowseDlg", "Description", "Text", 25, 23, 280, 15, 196_611, None, Some("Browse to the destination folder")),
    ("BrowseDlg", "ComboLabel", "Text", 25, 58, 44, 10, 3, None, Some("&Look in:")),
    ("BrowseDlg", "DirectoryCombo", "DirectoryCombo", 70, 55, 220, 80, 458_755, Some("_BrowseProperty"), None),
    ("BrowseDlg", "Up", "PushButton", 298, 55, 19, 19, 3_670_019, None, Some("WixUI_Bmp_Up")),
    ("BrowseDlg", "NewFolder", "PushButton", 325, 55, 19, 19, 3_670_019, None, Some("WixUI_Bmp_New")),
    ("BrowseDlg", "DirectoryList", "DirectoryList", 25, 83, 320, 98, 7, Some("_BrowseProperty"), None),
    ("BrowseDlg", "PathLabel", "Text", 25, 190, 320, 10, 3, None, Some("&Folder name:")),
    ("BrowseDlg", "PathEdit", "PathEdit", 25, 202, 320, 18, 3, Some("_BrowseProperty"), None),
    ("BrowseDlg", "OK", "PushButton", 240, 243, 56, 17, 3, None, Some("OK")),
    ("BrowseDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("BrowseDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // DiskCostDlg
    ("DiskCostDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("DiskCostDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("DiskCostDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Disk Space Requirements")),
    ("DiskCostDlg", "Description", "Text", 20, 20, 280, 20, 196_611, None, Some("The disk space required for the installation of the selected features.")),
    ("DiskCostDlg", "VolumeList", "VolumeCostList", 20, 70, 330, 150, 393_223, None, Some("{120}{70}{70}{70}{70}")),
    ("DiskCostDlg", "OK", "PushButton", 304, 243, 56, 17, 3, None, Some("OK")),
    ("DiskCostDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // OutOfDiskDlg & OutOfRbDiskDlg
    ("OutOfDiskDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("OutOfDiskDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("OutOfDiskDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Out of Disk Space")),
    ("OutOfDiskDlg", "VolumeList", "VolumeCostList", 20, 70, 330, 150, 393_223, None, Some("{120}{70}{70}{70}{70}")),
    ("OutOfDiskDlg", "OK", "PushButton", 304, 243, 56, 17, 3, None, Some("OK")),
    ("OutOfDiskDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    ("OutOfRbDiskDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("OutOfRbDiskDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("OutOfRbDiskDlg", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Out of Disk Space")),
    ("OutOfRbDiskDlg", "VolumeList", "VolumeCostList", 20, 90, 330, 120, 393_223, None, Some("{120}{70}{70}{70}{70}")),
    ("OutOfRbDiskDlg", "Yes", "PushButton", 240, 243, 56, 17, 3, None, Some("&Yes")),
    ("OutOfRbDiskDlg", "No", "PushButton", 304, 243, 56, 17, 3, None, Some("&No")),
    ("OutOfRbDiskDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // WaitForCostingDlg
    ("WaitForCostingDlg", "Icon", "Icon", 15, 15, 24, 24, 5_242_881, None, Some("WixUI_Ico_Exclam")),
    ("WaitForCostingDlg", "Text", "Text", 48, 15, 194, 30, 3, None, Some("Please wait while the installer finishes determining your disk space requirements.")),
    ("WaitForCostingDlg", "Return", "PushButton", 102, 57, 56, 17, 3, None, Some("&Return")),
    // CancelDlg
    ("CancelDlg", "Icon", "Icon", 15, 15, 24, 24, 5_242_881, None, Some("WixUI_Ico_Info")),
    ("CancelDlg", "Text", "Text", 48, 15, 194, 30, 3, None, Some("Are you sure you want to cancel [ProductName] installation?")),
    ("CancelDlg", "Yes", "PushButton", 72, 57, 56, 17, 3, None, Some("&Yes")),
    ("CancelDlg", "No", "PushButton", 132, 57, 56, 17, 3, None, Some("&No")),
    // ErrorDlg
    ("ErrorDlg", "ErrorIcon", "Icon", 15, 15, 24, 24, 5_242_881, None, Some("WixUI_Ico_Info")),
    ("ErrorDlg", "ErrorText", "Text", 48, 15, 205, 60, 196_611, None, Some("Information text")),
    ("ErrorDlg", "Y", "PushButton", 100, 80, 56, 17, 3, None, Some("&Yes")),
    ("ErrorDlg", "A", "PushButton", 100, 80, 56, 17, 3, None, Some("&Abort")),
    ("ErrorDlg", "C", "PushButton", 100, 80, 56, 17, 3, None, Some("Cancel")),
    ("ErrorDlg", "I", "PushButton", 100, 80, 56, 17, 3, None, Some("&Ignore")),
    ("ErrorDlg", "N", "PushButton", 100, 80, 56, 17, 3, None, Some("&No")),
    ("ErrorDlg", "O", "PushButton", 100, 80, 56, 17, 3, None, Some("OK")),
    ("ErrorDlg", "R", "PushButton", 100, 80, 56, 17, 3, None, Some("&Retry")),
    // FilesInUse & MsiRMFilesInUse
    ("FilesInUse", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("FilesInUse", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("FilesInUse", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Files in Use")),
    ("FilesInUse", "FileListBox", "ListBox", 20, 85, 330, 130, 7, Some("FileInUseProcess"), None),
    ("FilesInUse", "Retry", "PushButton", 180, 243, 56, 17, 3, None, Some("&Retry")),
    ("FilesInUse", "Ignore", "PushButton", 242, 243, 56, 17, 3, None, Some("&Ignore")),
    ("FilesInUse", "Exit", "PushButton", 304, 243, 56, 17, 3, None, Some("E&xit")),
    ("FilesInUse", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    ("MsiRMFilesInUse", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("MsiRMFilesInUse", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("MsiRMFilesInUse", "Title", "Text", 15, 6, 200, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Files in Use")),
    ("MsiRMFilesInUse", "List", "ListBox", 20, 85, 330, 80, 7, Some("FileInUseProcess"), None),
    ("MsiRMFilesInUse", "ShutdownOption", "RadioButtonGroup", 25, 170, 305, 50, 3, Some("MsiRMControl"), None),
    ("MsiRMFilesInUse", "OK", "PushButton", 240, 243, 56, 17, 3, None, Some("OK")),
    ("MsiRMFilesInUse", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("MsiRMFilesInUse", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    // MaintenanceWelcomeDlg & MaintenanceTypeDlg & ResumeDlg & UserExit & FatalError
    ("MaintenanceWelcomeDlg", "Bitmap", "Bitmap", 0, 0, 370, 234, 1, None, Some("WixUI_Bmp_Dialog")),
    ("MaintenanceWelcomeDlg", "Title", "Text", 135, 20, 220, 60, 196_611, None, Some(r"{\WixUI_Font_Bigger}Welcome to the [ProductName] Setup Wizard")),
    ("MaintenanceWelcomeDlg", "Description", "Text", 135, 70, 220, 60, 196_611, None, Some("The Setup Wizard allows you to change the way [ProductName] features are installed on your computer or to remove it from your computer.")),
    ("MaintenanceWelcomeDlg", "Next", "PushButton", 236, 243, 56, 17, 3, None, Some("&Next")),
    ("MaintenanceWelcomeDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("MaintenanceWelcomeDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    ("MaintenanceTypeDlg", "BannerBitmap", "Bitmap", 0, 0, 370, 44, 1, None, Some("WixUI_Bmp_Banner")),
    ("MaintenanceTypeDlg", "BannerLine", "Line", 0, 44, 370, 0, 1, None, None),
    ("MaintenanceTypeDlg", "Title", "Text", 15, 6, 240, 15, 196_611, None, Some(r"{\WixUI_Font_Title}Change, repair, or remove installation")),
    ("MaintenanceTypeDlg", "ChangeButton", "PushButton", 40, 65, 56, 17, 3, None, Some("&Change")),
    ("MaintenanceTypeDlg", "RepairButton", "PushButton", 40, 118, 56, 17, 3, None, Some("Re&pair")),
    ("MaintenanceTypeDlg", "RemoveButton", "PushButton", 40, 171, 56, 17, 3, None, Some("&Remove")),
    ("MaintenanceTypeDlg", "Back", "PushButton", 180, 243, 56, 17, 3, None, Some("&Back")),
    ("MaintenanceTypeDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("MaintenanceTypeDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    ("ResumeDlg", "Bitmap", "Bitmap", 0, 0, 370, 234, 1, None, Some("WixUI_Bmp_Dialog")),
    ("ResumeDlg", "Title", "Text", 135, 20, 220, 60, 196_611, None, Some(r"{\WixUI_Font_Bigger}Resuming the [ProductName] Setup Wizard")),
    ("ResumeDlg", "Install", "PushButton", 236, 243, 56, 17, 3, None, Some("&Install")),
    ("ResumeDlg", "Cancel", "PushButton", 304, 243, 56, 17, 3, None, Some("Cancel")),
    ("ResumeDlg", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    ("UserExit", "Bitmap", "Bitmap", 0, 0, 370, 234, 1, None, Some("WixUI_Bmp_Dialog")),
    ("UserExit", "Title", "Text", 135, 20, 220, 60, 196_611, None, Some(r"{\WixUI_Font_Bigger}[ProductName] Setup Wizard was interrupted")),
    ("UserExit", "Finish", "PushButton", 236, 243, 56, 17, 3, None, Some("&Finish")),
    ("UserExit", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
    ("FatalError", "Bitmap", "Bitmap", 0, 0, 370, 234, 1, None, Some("WixUI_Bmp_Dialog")),
    ("FatalError", "Title", "Text", 135, 20, 220, 60, 196_611, None, Some(r"{\WixUI_Font_Bigger}[ProductName] Setup Wizard ended prematurely")),
    ("FatalError", "Finish", "PushButton", 236, 243, 56, 17, 3, None, Some("&Finish")),
    ("FatalError", "BottomLine", "Line", 0, 234, 370, 0, 1, None, None),
];

/// Wizard transitions for `WixUI_Mondo`.
const MONDO_UI_EVENTS: &[UiEventSpec] = &[
    (
        "WelcomeDlg",
        "Next",
        "NewDialog",
        "LicenseAgreementDlg",
        "NOT Installed",
        1,
    ),
    (
        "WelcomeDlg",
        "Next",
        "NewDialog",
        "VerifyReadyDlg",
        "Installed AND PATCH",
        2,
    ),
    (
        "LicenseAgreementDlg",
        "Back",
        "NewDialog",
        "WelcomeDlg",
        "1",
        1,
    ),
    (
        "LicenseAgreementDlg",
        "Next",
        "NewDialog",
        "SetupTypeDlg",
        r#"LicenseAccepted = "1""#,
        1,
    ),
    (
        "SetupTypeDlg",
        "Back",
        "NewDialog",
        "LicenseAgreementDlg",
        "1",
        1,
    ),
    (
        "SetupTypeDlg",
        "TypicalButton",
        "[WixUI_InstallMode]",
        "InstallTypical",
        "1",
        1,
    ),
    (
        "SetupTypeDlg",
        "TypicalButton",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        2,
    ),
    (
        "SetupTypeDlg",
        "CustomButton",
        "[WixUI_InstallMode]",
        "InstallCustom",
        "1",
        1,
    ),
    (
        "SetupTypeDlg",
        "CustomButton",
        "NewDialog",
        "CustomizeDlg",
        "1",
        2,
    ),
    (
        "SetupTypeDlg",
        "CompleteButton",
        "[WixUI_InstallMode]",
        "InstallComplete",
        "1",
        1,
    ),
    (
        "SetupTypeDlg",
        "CompleteButton",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        2,
    ),
    (
        "CustomizeDlg",
        "Back",
        "NewDialog",
        "MaintenanceTypeDlg",
        "Installed",
        1,
    ),
    (
        "CustomizeDlg",
        "Back",
        "NewDialog",
        "SetupTypeDlg",
        "NOT Installed",
        2,
    ),
    (
        "CustomizeDlg",
        "Next",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        1,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "CustomizeDlg",
        r#"NOT Installed AND WixUI_InstallMode = "InstallCustom""#,
        1,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "SetupTypeDlg",
        r#"NOT Installed AND WixUI_InstallMode <> "InstallCustom""#,
        2,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "MaintenanceTypeDlg",
        "Installed AND NOT PATCH",
        3,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "WelcomeDlg",
        "Installed AND PATCH",
        4,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "[WixUI_InstallMode]",
        "Change",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "NewDialog",
        "CustomizeDlg",
        "1",
        2,
    ),
];

/// Wizard transitions for `WixUI_Advanced`.
const ADVANCED_UI_EVENTS: &[UiEventSpec] = &[
    (
        "WelcomeDlg",
        "Next",
        "NewDialog",
        "LicenseAgreementDlg",
        "NOT Installed",
        1,
    ),
    (
        "WelcomeDlg",
        "Next",
        "NewDialog",
        "VerifyReadyDlg",
        "Installed AND PATCH",
        2,
    ),
    (
        "LicenseAgreementDlg",
        "Back",
        "NewDialog",
        "WelcomeDlg",
        "1",
        1,
    ),
    (
        "LicenseAgreementDlg",
        "Next",
        "NewDialog",
        "InstallScopeDlg",
        r#"LicenseAccepted = "1""#,
        1,
    ),
    (
        "InstallScopeDlg",
        "Back",
        "NewDialog",
        "LicenseAgreementDlg",
        "1",
        1,
    ),
    (
        "InstallScopeDlg",
        "Next",
        "NewDialog",
        "InstallDirDlg",
        "1",
        1,
    ),
    (
        "InstallDirDlg",
        "Back",
        "NewDialog",
        "InstallScopeDlg",
        "1",
        1,
    ),
    (
        "InstallDirDlg",
        "Next",
        "SetTargetPath",
        "[WIXUI_INSTALLDIR]",
        "1",
        1,
    ),
    ("InstallDirDlg", "Next", "NewDialog", "CustomizeDlg", "1", 2),
    (
        "InstallDirDlg",
        "ChangeFolder",
        "[_BrowseProperty]",
        "[WIXUI_INSTALLDIR]",
        "1",
        1,
    ),
    (
        "InstallDirDlg",
        "ChangeFolder",
        "SpawnDialog",
        "BrowseDlg",
        "1",
        2,
    ),
    (
        "CustomizeDlg",
        "Back",
        "NewDialog",
        "MaintenanceTypeDlg",
        "Installed",
        1,
    ),
    (
        "CustomizeDlg",
        "Back",
        "NewDialog",
        "InstallDirDlg",
        "NOT Installed",
        2,
    ),
    (
        "CustomizeDlg",
        "Next",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        1,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "CustomizeDlg",
        "NOT Installed",
        1,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "MaintenanceTypeDlg",
        "Installed AND NOT PATCH",
        2,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "[WixUI_InstallMode]",
        "Change",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "NewDialog",
        "CustomizeDlg",
        "1",
        2,
    ),
];

/// Wizard transitions for `WixUI_FeatureTree`.
const FEATURE_TREE_UI_EVENTS: &[UiEventSpec] = &[
    (
        "WelcomeDlg",
        "Next",
        "NewDialog",
        "LicenseAgreementDlg",
        "NOT Installed",
        1,
    ),
    (
        "WelcomeDlg",
        "Next",
        "NewDialog",
        "VerifyReadyDlg",
        "Installed AND PATCH",
        2,
    ),
    (
        "LicenseAgreementDlg",
        "Back",
        "NewDialog",
        "WelcomeDlg",
        "1",
        1,
    ),
    (
        "LicenseAgreementDlg",
        "Next",
        "NewDialog",
        "CustomizeDlg",
        r#"LicenseAccepted = "1""#,
        2,
    ),
    (
        "CustomizeDlg",
        "Back",
        "NewDialog",
        "MaintenanceTypeDlg",
        "Installed",
        1,
    ),
    (
        "CustomizeDlg",
        "Back",
        "NewDialog",
        "LicenseAgreementDlg",
        "NOT Installed",
        2,
    ),
    (
        "CustomizeDlg",
        "Next",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        1,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "CustomizeDlg",
        r#"NOT Installed OR WixUI_InstallMode = "Change""#,
        1,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "MaintenanceTypeDlg",
        "Installed AND NOT PATCH",
        2,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "WelcomeDlg",
        "Installed AND PATCH",
        3,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "[WixUI_InstallMode]",
        "Change",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "NewDialog",
        "CustomizeDlg",
        "1",
        2,
    ),
];

/// Wizard transitions for `WixUI_Minimal`.
const MINIMAL_UI_EVENTS: &[UiEventSpec] = &[
    ("WelcomeDlg", "Next", "NewDialog", "VerifyReadyDlg", "1", 1),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "WelcomeDlg",
        "NOT Installed",
        1,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "MaintenanceTypeDlg",
        "Installed AND NOT PATCH",
        2,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "[WixUI_InstallMode]",
        "Change",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        2,
    ),
];

/// Wizard transitions for `WixUI_InstallDir`.
const INSTALL_DIR_UI_EVENTS: &[UiEventSpec] = &[
    (
        "WelcomeDlg",
        "Next",
        "NewDialog",
        "LicenseAgreementDlg",
        "NOT Installed",
        1,
    ),
    (
        "WelcomeDlg",
        "Next",
        "NewDialog",
        "VerifyReadyDlg",
        "Installed AND PATCH",
        2,
    ),
    (
        "LicenseAgreementDlg",
        "Back",
        "NewDialog",
        "WelcomeDlg",
        "1",
        1,
    ),
    (
        "LicenseAgreementDlg",
        "Next",
        "NewDialog",
        "InstallDirDlg",
        r#"LicenseAccepted = "1""#,
        2,
    ),
    (
        "InstallDirDlg",
        "Back",
        "NewDialog",
        "LicenseAgreementDlg",
        "1",
        1,
    ),
    (
        "InstallDirDlg",
        "Next",
        "SetTargetPath",
        "[WIXUI_INSTALLDIR]",
        "1",
        1,
    ),
    (
        "InstallDirDlg",
        "Next",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        2,
    ),
    (
        "InstallDirDlg",
        "ChangeFolder",
        "[_BrowseProperty]",
        "[WIXUI_INSTALLDIR]",
        "1",
        1,
    ),
    (
        "InstallDirDlg",
        "ChangeFolder",
        "SpawnDialog",
        "BrowseDlg",
        "1",
        2,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "InstallDirDlg",
        "NOT Installed",
        1,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "MaintenanceTypeDlg",
        "Installed AND NOT PATCH",
        2,
    ),
    (
        "VerifyReadyDlg",
        "Back",
        "NewDialog",
        "WelcomeDlg",
        "Installed AND PATCH",
        3,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "[WixUI_InstallMode]",
        "Change",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "ChangeButton",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        2,
    ),
];

/// Shared maintenance, cancel, browse, and modal dialog transitions across `WixUI` dialog sets.
const COMMON_AUX_UI_EVENTS: &[UiEventSpec] = &[
    ("VerifyReadyDlg", "Install", "EndDialog", "Return", "1", 1),
    ("ExitDialog", "Finish", "EndDialog", "Return", "1", 999),
    ("UserExit", "Finish", "EndDialog", "Exit", "1", 999),
    ("FatalError", "Finish", "EndDialog", "Exit", "1", 999),
    ("PrepareDlg", "Cancel", "SpawnDialog", "CancelDlg", "1", 1),
    ("WelcomeDlg", "Cancel", "SpawnDialog", "CancelDlg", "1", 1),
    (
        "LicenseAgreementDlg",
        "Cancel",
        "SpawnDialog",
        "CancelDlg",
        "1",
        1,
    ),
    (
        "InstallDirDlg",
        "Cancel",
        "SpawnDialog",
        "CancelDlg",
        "1",
        1,
    ),
    (
        "InstallScopeDlg",
        "Cancel",
        "SpawnDialog",
        "CancelDlg",
        "1",
        1,
    ),
    ("SetupTypeDlg", "Cancel", "SpawnDialog", "CancelDlg", "1", 1),
    ("CustomizeDlg", "Cancel", "SpawnDialog", "CancelDlg", "1", 1),
    (
        "CustomizeDlg",
        "Browse",
        "SelectionBrowse",
        "BrowseDlg",
        "1",
        1,
    ),
    ("CustomizeDlg", "Reset", "Reset", "0", "1", 1),
    (
        "CustomizeDlg",
        "DiskCost",
        "SpawnDialog",
        "DiskCostDlg",
        "1",
        1,
    ),
    (
        "VerifyReadyDlg",
        "Cancel",
        "SpawnDialog",
        "CancelDlg",
        "1",
        1,
    ),
    ("ProgressDlg", "Cancel", "SpawnDialog", "CancelDlg", "1", 1),
    (
        "MaintenanceWelcomeDlg",
        "Next",
        "NewDialog",
        "MaintenanceTypeDlg",
        "1",
        1,
    ),
    (
        "MaintenanceWelcomeDlg",
        "Cancel",
        "SpawnDialog",
        "CancelDlg",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "Back",
        "NewDialog",
        "MaintenanceWelcomeDlg",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "RepairButton",
        "[WixUI_InstallMode]",
        "Repair",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "RepairButton",
        "Reinstall",
        "ALL",
        "1",
        2,
    ),
    (
        "MaintenanceTypeDlg",
        "RepairButton",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        3,
    ),
    (
        "MaintenanceTypeDlg",
        "RemoveButton",
        "[WixUI_InstallMode]",
        "Remove",
        "1",
        1,
    ),
    (
        "MaintenanceTypeDlg",
        "RemoveButton",
        "Remove",
        "ALL",
        "1",
        2,
    ),
    (
        "MaintenanceTypeDlg",
        "RemoveButton",
        "NewDialog",
        "VerifyReadyDlg",
        "1",
        3,
    ),
    (
        "MaintenanceTypeDlg",
        "Cancel",
        "SpawnDialog",
        "CancelDlg",
        "1",
        1,
    ),
    ("ResumeDlg", "Install", "EndDialog", "Return", "1", 1),
    ("ResumeDlg", "Cancel", "SpawnDialog", "CancelDlg", "1", 1),
    ("CancelDlg", "No", "EndDialog", "Return", "1", 1),
    ("CancelDlg", "Yes", "EndDialog", "Exit", "1", 2),
    (
        "BrowseDlg",
        "OK",
        "SetTargetPath",
        "[_BrowseProperty]",
        "1",
        1,
    ),
    ("BrowseDlg", "OK", "EndDialog", "Return", "1", 2),
    ("BrowseDlg", "Cancel", "Reset", "0", "1", 1),
    ("BrowseDlg", "Cancel", "EndDialog", "Return", "1", 2),
    ("BrowseDlg", "Up", "DirectoryListUp", "0", "1", 1),
    ("BrowseDlg", "NewFolder", "DirectoryListNew", "0", "1", 1),
    ("DiskCostDlg", "OK", "EndDialog", "Return", "1", 1),
    ("OutOfDiskDlg", "OK", "EndDialog", "Return", "1", 1),
    ("OutOfRbDiskDlg", "No", "EndDialog", "Return", "1", 1),
    ("OutOfRbDiskDlg", "Yes", "EnableRollback", "False", "1", 1),
    ("OutOfRbDiskDlg", "Yes", "EndDialog", "Return", "1", 2),
    ("WaitForCostingDlg", "Return", "EndDialog", "Exit", "1", 1),
    ("FilesInUse", "Retry", "EndDialog", "Retry", "1", 1),
    ("FilesInUse", "Ignore", "EndDialog", "Ignore", "1", 1),
    ("FilesInUse", "Exit", "EndDialog", "Exit", "1", 1),
    (
        "MsiRMFilesInUse",
        "OK",
        "RMShutdownAndRestart",
        "0",
        r#"MsiRMControl = "UseRM""#,
        1,
    ),
    ("MsiRMFilesInUse", "OK", "EndDialog", "Return", "1", 2),
    ("MsiRMFilesInUse", "Cancel", "EndDialog", "Exit", "1", 1),
    ("ErrorDlg", "A", "EndDialog", "ErrorAbort", "1", 1),
    ("ErrorDlg", "C", "EndDialog", "ErrorCancel", "1", 1),
    ("ErrorDlg", "I", "EndDialog", "ErrorIgnore", "1", 1),
    ("ErrorDlg", "N", "EndDialog", "ErrorNo", "1", 1),
    ("ErrorDlg", "O", "EndDialog", "ErrorOk", "1", 1),
    ("ErrorDlg", "R", "EndDialog", "ErrorRetry", "1", 1),
    ("ErrorDlg", "Y", "EndDialog", "ErrorYes", "1", 1),
];

/// Standard Windows Installer `UIText` rows required for `SelectionTree` and `VolumeCostList`.
const STANDARD_UI_TEXT_ROWS: &[(&str, &str)] = &[
    ("AbsentPath", ""),
    ("bytes", "bytes"),
    ("GB", "GB"),
    ("KB", "KB"),
    ("MB", "MB"),
    ("MenuAbsent", "Entire feature will be unavailable"),
    ("MenuAdvertise", "Feature will be installed when required"),
    ("MenuAllCD", "Entire feature will be installed to run from CD"),
    ("MenuAllLocal", "Entire feature will be installed on local hard drive"),
    ("MenuAllNetwork", "Entire feature will be installed to run from network"),
    ("MenuCD", "Will be installed to run from CD"),
    ("MenuLocal", "Will be installed on local hard drive"),
    ("MenuNetwork", "Will be installed to run from network"),
    ("NewFolder", "Fldr|New Folder"),
    ("ScriptInProgress", "Gathering required information..."),
    ("SelAbsentAbsent", "This feature will remain uninstalled"),
    ("SelAbsentAdvertise", "This feature will be set to be installed when required"),
    ("SelAbsentCD", "This feature will be installed to run from CD"),
    ("SelAbsentLocal", "This feature will be installed on the local hard drive"),
    ("SelAbsentNetwork", "This feature will be installed to run from the network"),
    ("SelAdvertiseAbsent", "This feature will become unavailable"),
    ("SelAdvertiseAdvertise", "Will be installed when required"),
    ("SelAdvertiseCD", "This feature will be available to run from CD"),
    ("SelAdvertiseLocal", "This feature will be installed on your local hard drive"),
    ("SelAdvertiseNetwork", "This feature will be available to run from the network"),
    ("SelCDAbsent", "This feature will be uninstalled completely, you won't be able to run it from CD"),
    ("SelCDAdvertise", "This feature will change from run from CD state to set to be installed when required"),
    ("SelCDCD", "This feature will remain to be run from CD"),
    ("SelCDLocal", "This feature will change from run from CD state to be installed on the local hard drive"),
    ("SelChildCostNeg", "This feature frees up [1] on your hard drive."),
    ("SelChildCostPos", "This feature requires [1] on your hard drive."),
    ("SelCostPending", "Compiling cost for this feature..."),
    ("SelLocalAbsent", "This feature will be completely removed"),
    ("SelLocalAdvertise", "This feature will be removed from your local hard drive, but will be set to be installed when required"),
    ("SelLocalCD", "This feature will be removed from your local hard drive, but will be still available to run from CD"),
    ("SelLocalLocal", "This feature will remain on your local hard drive"),
    ("SelLocalNetwork", "This feature will be removed from your local hard drive, but will be still available to run from the network"),
    ("SelNetworkAbsent", "This feature will be uninstalled completely, you won't be able to run it from the network"),
    ("SelNetworkAdvertise", "This feature will change from run from network state to set to be installed when required"),
    ("SelNetworkLocal", "This feature will change from run from network state to be installed on the local hard drive"),
    ("SelNetworkNetwork", "This feature will remain to be run from the network"),
    ("SelParentCostNegNeg", "This feature frees up [1] on your hard drive. It has [2] of [3] subfeatures selected. The subfeatures free up [4] on your hard drive."),
    ("SelParentCostNegPos", "This feature frees up [1] on your hard drive. It has [2] of [3] subfeatures selected. The subfeatures require [4] on your hard drive."),
    ("SelParentCostPosNeg", "This feature requires [1] on your hard drive. It has [2] of [3] subfeatures selected. The subfeatures free up [4] on your hard drive."),
    ("SelParentCostPosPos", "This feature requires [1] on your hard drive. It has [2] of [3] subfeatures selected. The subfeatures require [4] on your hard drive."),
    ("TimeRemaining", "Time remaining: {[1] minutes }{[2] seconds}"),
    ("VolumeCostAvailable", "Available"),
    ("VolumeCostDifference", "Difference"),
    ("VolumeCostRequired", "Required"),
    ("VolumeCostSize", "Disk Size"),
    ("VolumeCostVolume", "Volume"),
];

/// Standard `ActionText` rows for progress dialog display.
const STANDARD_ACTION_TEXT_ROWS: &[(&str, &str, Option<&str>)] = &[
    (
        "AppSearch",
        "Searching for installed applications",
        Some("Property: [1], Signature: [2]"),
    ),
    ("LaunchConditions", "Evaluating launch conditions", None),
    (
        "FindRelatedProducts",
        "Searching for related applications",
        Some("Found application: [1]"),
    ),
    (
        "MigrateFeatureStates",
        "Migrating feature states from related applications",
        Some("Application: [1]"),
    ),
    ("CostInitialize", "Computing space requirements", None),
    ("FileCost", "Computing space requirements", None),
    ("CostFinalize", "Computing space requirements", None),
    ("InstallValidate", "Validating install", None),
    (
        "RemoveExistingProducts",
        "Removing applications",
        Some("Application: [1], Command line: [2]"),
    ),
    (
        "InstallFiles",
        "Copying new files",
        Some("File: [1],  Directory: [9],  Size: [6]"),
    ),
    (
        "RemoveFiles",
        "Removing files",
        Some("File: [1], Directory: [9]"),
    ),
    ("CreateFolders", "Creating folders", Some("Folder: [1]")),
    ("RemoveFolders", "Removing folders", Some("Folder: [1]")),
    (
        "CreateShortcuts",
        "Creating shortcuts",
        Some("Shortcut: [1]"),
    ),
    (
        "RemoveShortcuts",
        "Removing shortcuts",
        Some("Shortcut: [1]"),
    ),
    (
        "WriteRegistryValues",
        "Writing system registry values",
        Some("Key: [1], Name: [2], Value: [3]"),
    ),
    (
        "RemoveRegistryValues",
        "Removing system registry values",
        Some("Key: [1], Name: [2]"),
    ),
    (
        "WriteEnvironmentStrings",
        "Updating environment strings",
        Some("Name: [1], Value: [2], Action [3]"),
    ),
    (
        "RemoveEnvironmentStrings",
        "Updating environment strings",
        Some("Name: [1], Value: [2], Action [3]"),
    ),
    (
        "InstallServices",
        "Installing new services",
        Some("Service: [2]"),
    ),
    ("StartServices", "Starting services", Some("Service: [1]")),
    ("StopServices", "Stopping services", Some("Service: [1]")),
    ("DeleteServices", "Deleting services", Some("Service: [1]")),
    (
        "MsiConfigureServices",
        "Configuring services",
        Some("Service: [1]"),
    ),
    ("RegisterUser", "Registering user", Some("[1]")),
    ("RegisterProduct", "Registering product", Some("[1]")),
    (
        "PublishFeatures",
        "Publishing Product Features",
        Some("Feature: [1]"),
    ),
    ("PublishProduct", "Publishing product information", None),
];

/// Standard Windows Installer `Error` message templates for `ErrorDlg`.
const STANDARD_ERROR_ROWS: &[(i16, &str)] = &[
    (0, "{{Fatal error: }}"),
    (1, "{{Error [1]. }}"),
    (2, "Warning [1]. "),
    (4, "Info [1]. "),
    (5, "The installer has encountered an unexpected error installing this package. This may indicate a problem with this package. The error code is [1]. {{The arguments are: [2], [3], [4]}}"),
    (7, "{{Disk full: }}"),
    (8, "Action [Time]: [1]. [2]"),
    (9, "[ProductName]"),
    (20, "Please wait while Windows configures [ProductName]"),
    (21, "Gathering required information..."),
    (32, "{[ProductName] }Setup completed successfully."),
    (33, "{[ProductName] }Setup failed."),
    (1302, "Please insert the disk: [2]"),
    (1602, "Are you sure you want to cancel?"),
    (1603, "The file [2][3] is being held in use{ by the following process: Name: [4], Id: [5], Window Title: '[6]'}. Close that application and retry."),
    (1707, "Installation completed successfully."),
    (1708, "Installation failed."),
    (1720, "There is a problem with this Windows Installer package. A script required for this install to complete could not be run."),
    (1721, "There is a problem with this Windows Installer package. A program required for this install to complete could not be run."),
    (1722, "There is a problem with this Windows Installer package. A program run as part of the setup did not finish as expected."),
];

/// Appends filtered `Dialog` and `Control` rows into `db`.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`].
/// * `active_dialogs` - Set of dialog names included in the active [`WixUiDialogSet`].
fn inject_dialogs_and_controls(db: &mut LinkedDatabase, active_dialogs: &HashSet<&str>) {
    let existing_dialogs: HashSet<String> = db
        .get_records("Dialog")
        .iter()
        .filter_map(|r| r.get_str(0).map(str::to_string))
        .collect();

    for &(dlg_name, w, h, attrs, title, first, def, cancel) in STANDARD_UI_DIALOGS {
        if !active_dialogs.contains(dlg_name) || existing_dialogs.contains(dlg_name) {
            continue;
        }
        db.add_record(
            "Dialog",
            Record::with_fields(vec![
                FieldValue::String(dlg_name.to_string()),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Short(w),
                FieldValue::Short(h),
                FieldValue::Long(attrs),
                FieldValue::String(title.to_string()),
                FieldValue::String(first.to_string()),
                FieldValue::String(def.to_string()),
                FieldValue::String(cancel.to_string()),
            ]),
        );
    }

    for &(dlg, id, ctype, x, y, w, h, attrs, prop, text) in STANDARD_UI_CONTROLS {
        if !active_dialogs.contains(dlg) || existing_dialogs.contains(dlg) {
            continue;
        }
        db.add_record(
            "Control",
            Record::with_fields(vec![
                FieldValue::String(dlg.to_string()),
                FieldValue::String(id.to_string()),
                FieldValue::String(ctype.to_string()),
                FieldValue::Short(x),
                FieldValue::Short(y),
                FieldValue::Short(w),
                FieldValue::Short(h),
                FieldValue::Long(attrs),
                prop.map_or(FieldValue::Null, |p| FieldValue::String(p.to_string())),
                text.map_or(FieldValue::Null, |t| FieldValue::String(t.to_string())),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
    }
}

/// Appends `RadioButton` rows for `LicenseAccepted` and `MsiRMControl` into `db`.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`].
/// * `active_dialogs` - Set of active dialog identifiers.
fn inject_radio_button_groups(db: &mut LinkedDatabase, active_dialogs: &HashSet<&str>) {
    for (dlg_req, prop, choices) in [
        (
            "LicenseAgreementDlg",
            "LicenseAccepted",
            [
                (
                    1_i16,
                    "1",
                    0_i16,
                    "I &accept the terms in the License Agreement",
                ),
                (
                    2_i16,
                    "0",
                    15_i16,
                    "I &do not accept the terms in the License Agreement",
                ),
            ],
        ),
        (
            "MsiRMFilesInUse",
            "MsiRMControl",
            [
                (
                    1_i16,
                    "UseRM",
                    0_i16,
                    "&Automatically close applications and attempt to restart them.",
                ),
                (
                    2_i16,
                    "DontUseRM",
                    20_i16,
                    "&Do not close applications. (A reboot will be required.)",
                ),
            ],
        ),
        (
            "InstallScopeDlg",
            "WixAppFolder",
            [
                (1_i16, "WixPerUserFolder", 0_i16, "Install just for &me"),
                (
                    2_i16,
                    "WixPerMachineFolder",
                    25_i16,
                    "Install for &all users of this machine",
                ),
            ],
        ),
    ] {
        if active_dialogs.contains(dlg_req) {
            for (order, val, y, text) in choices {
                drop(db.add_or_merge_record(
                    "RadioButton",
                    Record::with_fields(vec![
                        FieldValue::String(prop.to_string()),
                        FieldValue::Short(order),
                        FieldValue::String(val.to_string()),
                        FieldValue::Short(0),
                        FieldValue::Short(y),
                        FieldValue::Short(300),
                        FieldValue::Short(15),
                        FieldValue::String(text.to_string()),
                        FieldValue::Null,
                    ]),
                ));
            }
        }
    }
}

/// Appends filtered `Dialog`, `Control`, `RadioButton`, `ControlEvent`, and `ControlCondition` rows into `db`.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`].
/// * `dialog_set` - Selected [`WixUiDialogSet`].
fn inject_dialogs_controls_and_events(db: &mut LinkedDatabase, dialog_set: WixUiDialogSet) {
    let active_dialogs: HashSet<&str> = STANDARD_UI_DIALOGS
        .iter()
        .map(|d| d.0)
        .filter(|d| dialog_included_in_set(dialog_set, d))
        .collect();

    inject_dialogs_and_controls(db, &active_dialogs);
    inject_radio_button_groups(db, &active_dialogs);

    let set_events = match dialog_set {
        WixUiDialogSet::Mondo => MONDO_UI_EVENTS,
        WixUiDialogSet::Advanced => ADVANCED_UI_EVENTS,
        WixUiDialogSet::FeatureTree => FEATURE_TREE_UI_EVENTS,
        WixUiDialogSet::Minimal => MINIMAL_UI_EVENTS,
        WixUiDialogSet::InstallDir => INSTALL_DIR_UI_EVENTS,
    };

    for &(dlg, ctrl, evt, arg, cond, ord) in set_events.iter().chain(COMMON_AUX_UI_EVENTS.iter()) {
        if !active_dialogs.contains(dlg) {
            continue;
        }
        drop(db.add_or_merge_record(
            "ControlEvent",
            Record::with_fields(vec![
                FieldValue::String(dlg.to_string()),
                FieldValue::String(ctrl.to_string()),
                FieldValue::String(evt.to_string()),
                FieldValue::String(arg.to_string()),
                FieldValue::String(cond.to_string()),
                FieldValue::Short(ord),
            ]),
        ));
    }

    let conditions: &[(&str, &str, &str, &str)] = &[
        (
            "LicenseAgreementDlg",
            "Next",
            "Disable",
            r#"LicenseAccepted <> "1""#,
        ),
        (
            "LicenseAgreementDlg",
            "Next",
            "Enable",
            r#"LicenseAccepted = "1""#,
        ),
        ("CustomizeDlg", "Browse", "Hide", "Installed"),
        (
            "ExitDialog",
            "LaunchCheckBox",
            "Show",
            "WIXUI_EXITDIALOGOPTIONALCHECKBOXTEXT AND NOT Installed",
        ),
    ];

    for &(dlg, ctrl, action, cond) in conditions {
        if active_dialogs.contains(dlg) {
            drop(db.add_or_merge_record(
                "ControlCondition",
                Record::with_fields(vec![
                    FieldValue::String(dlg.to_string()),
                    FieldValue::String(ctrl.to_string()),
                    FieldValue::String(action.to_string()),
                    FieldValue::String(cond.to_string()),
                ]),
            ));
        }
    }
}

/// Appends `EventMapping`, `TextStyle`, and `Property` rows for `dialog_set`.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`].
/// * `dialog_set` - Selected [`WixUiDialogSet`].
fn inject_ui_mappings_and_sequences(db: &mut LinkedDatabase, dialog_set: WixUiDialogSet) {
    let active_dialogs: HashSet<&str> = STANDARD_UI_DIALOGS
        .iter()
        .map(|d| d.0)
        .filter(|d| dialog_included_in_set(dialog_set, d))
        .collect();

    let mappings = [
        ("ProgressDlg", "ProgressBar", "SetProgress", "Progress"),
        ("ProgressDlg", "ActionText", "ActionText", "Text"),
        ("PrepareDlg", "ActionText", "ActionText", "Text"),
        ("PrepareDlg", "ActionData", "ActionData", "Text"),
        (
            "CustomizeDlg",
            "ItemDescription",
            "SelectionDescription",
            "Text",
        ),
        ("CustomizeDlg", "ItemSize", "SelectionSize", "Text"),
        ("CustomizeDlg", "Location", "SelectionPath", "Text"),
        ("CustomizeDlg", "Browse", "SelectionPathOn", "Enabled"),
    ];

    for (dlg, ctrl, evt, attr) in mappings {
        if active_dialogs.contains(dlg) {
            drop(db.add_or_merge_record(
                "EventMapping",
                Record::with_fields(vec![
                    FieldValue::String(dlg.to_string()),
                    FieldValue::String(ctrl.to_string()),
                    FieldValue::String(evt.to_string()),
                    FieldValue::String(attr.to_string()),
                ]),
            ));
        }
    }

    for (name, face, sz, color, bits) in [
        ("WixUI_Font_Normal", "Tahoma", 8_i16, 0_i32, 0_i16),
        ("WixUI_Font_Bigger", "Tahoma", 12, 0, 1),
        ("WixUI_Font_Title", "Tahoma", 9, 0, 1),
        ("WixUI_Font_Bold", "Tahoma", 8, 0, 1),
    ] {
        drop(db.add_or_merge_record(
            "TextStyle",
            Record::with_fields(vec![
                FieldValue::String(name.to_string()),
                FieldValue::String(face.to_string()),
                FieldValue::Short(sz),
                FieldValue::Long(color),
                FieldValue::Short(bits),
            ]),
        ));
    }

    for (k, v, req_dlg) in [
        ("DefaultUIFont", "WixUI_Font_Normal", None),
        ("ErrorDialog", "ErrorDlg", Some("ErrorDlg")),
        ("LicenseAccepted", "0", Some("LicenseAgreementDlg")),
        ("MsiRMControl", "UseRM", Some("MsiRMFilesInUse")),
        (
            "WixAppFolder",
            "WixPerMachineFolder",
            Some("InstallScopeDlg"),
        ),
        ("WIXUI_INSTALLDIR", "INSTALLFOLDER", Some("InstallDirDlg")),
    ] {
        if req_dlg.is_some_and(|d| !active_dialogs.contains(d)) {
            continue;
        }
        if db.get_property_value(k).is_none() {
            db.add_record(
                "Property",
                Record::with_fields(vec![
                    FieldValue::String(k.to_string()),
                    FieldValue::String(v.to_string()),
                ]),
            );
        }
    }

    inject_ui_text_and_sequence_tables(db);
}

/// Appends `UIText`, `ActionText`, `Error`, `InstallUISequence`, and `AdminUISequence` rows into `db`.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`].
fn inject_ui_text_and_sequence_tables(db: &mut LinkedDatabase) {
    for &(key, text) in STANDARD_UI_TEXT_ROWS {
        drop(db.add_or_merge_record(
            "UIText",
            Record::with_fields(vec![
                FieldValue::String(key.to_string()),
                FieldValue::String(text.to_string()),
            ]),
        ));
    }

    for &(act, desc, tmpl) in STANDARD_ACTION_TEXT_ROWS {
        drop(db.add_or_merge_record(
            "ActionText",
            Record::with_fields(vec![
                FieldValue::String(act.to_string()),
                FieldValue::String(desc.to_string()),
                tmpl.map_or(FieldValue::Null, |t| FieldValue::String(t.to_string())),
            ]),
        ));
    }

    for &(err_id, tmpl) in STANDARD_ERROR_ROWS {
        drop(db.add_or_merge_record(
            "Error",
            Record::with_fields(vec![
                FieldValue::Short(err_id),
                FieldValue::String(tmpl.to_string()),
            ]),
        ));
    }

    let ui_sequences: &[(&str, Option<&str>, i16)] = &[
        ("PrepareDlg", None, 49),
        ("WelcomeDlg", Some("NOT Installed OR PATCH"), 1295),
        (
            "ResumeDlg",
            Some("Installed AND (RESUME OR Preselected)"),
            1296,
        ),
        (
            "MaintenanceWelcomeDlg",
            Some("Installed AND NOT RESUME AND NOT Preselected AND NOT PATCH"),
            1298,
        ),
        ("ProgressDlg", None, 1299),
        ("ExecuteAction", None, 1300),
        ("FatalError", None, -3),
        ("UserExit", None, -2),
        ("ExitDialog", None, -1),
    ];

    let existing_ui: HashSet<String> = db
        .get_records("InstallUISequence")
        .iter()
        .filter_map(|r| r.get_str(0).map(str::to_string))
        .collect();
    for &(action, cond, seq) in ui_sequences {
        if !existing_ui.contains(action) {
            drop(db.add_or_merge_record(
                "InstallUISequence",
                Record::with_fields(vec![
                    FieldValue::String(action.to_string()),
                    cond.map_or(FieldValue::Null, |c| FieldValue::String(c.to_string())),
                    FieldValue::Short(seq),
                ]),
            ));
        }
    }

    let admin_ui_sequences: &[(&str, i16)] = &[
        ("PrepareDlg", 49),
        ("ProgressDlg", 1299),
        ("ExecuteAction", 1300),
        ("FatalError", -3),
        ("UserExit", -2),
        ("ExitDialog", -1),
    ];

    let existing_admin_ui: HashSet<String> = db
        .get_records("AdminUISequence")
        .iter()
        .filter_map(|r| r.get_str(0).map(str::to_string))
        .collect();
    for &(action, seq) in admin_ui_sequences {
        if !existing_admin_ui.contains(action) {
            drop(db.add_or_merge_record(
                "AdminUISequence",
                Record::with_fields(vec![
                    FieldValue::String(action.to_string()),
                    FieldValue::Null,
                    FieldValue::Short(seq),
                ]),
            ));
        }
    }
}

/// Injects complete standard `WiX` UI dialog set tables, records, tab orders, and binary streams into `db`.
///
/// # Arguments
///
/// * `db` - Target [`LinkedDatabase`] to receive UI tables and embedded asset streams.
/// * `dialog_set` - `WiX` UI dialog set variant (`InstallDir`, `FeatureTree`, etc.).
/// * `custom_banner_bmp` - Optional custom banner bitmap (493x58 pixels).
/// * `custom_dialog_bmp` - Optional custom dialog watermark bitmap (493x312 pixels).
/// * `custom_product_icon` - Optional product icon binary data.
///
/// # Returns
///
/// `Ok(())` when all UI tables and streams are populated.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] if merging any UI record fails.
pub fn inject_ui_library(
    db: &mut LinkedDatabase,
    dialog_set: WixUiDialogSet,
    custom_banner_bmp: Option<&[u8]>,
    custom_dialog_bmp: Option<&[u8]>,
    custom_product_icon: Option<&[u8]>,
) -> Result<()> {
    inject_dialogs_controls_and_events(db, dialog_set);
    inject_ui_mappings_and_sequences(db, dialog_set);

    let banner_bytes = custom_banner_bmp.map_or_else(
        || generate_placeholder_bmp(493, 58, 240, 240, 240),
        <[u8]>::to_vec,
    );
    let dialog_bytes = custom_dialog_bmp.map_or_else(
        || generate_placeholder_bmp(493, 312, 255, 255, 255),
        <[u8]>::to_vec,
    );
    let info_ico = generate_placeholder_ico(32, 32, 0, 120, 215);
    let exclam_ico = generate_placeholder_ico(32, 32, 240, 180, 0);
    let new_bmp = generate_placeholder_bmp(16, 16, 255, 220, 100);
    let up_bmp = generate_placeholder_bmp(16, 16, 180, 210, 240);

    for (name, payload) in [
        ("WixUI_Bmp_Banner", banner_bytes),
        ("WixUI_Bmp_Dialog", dialog_bytes),
        ("WixUI_Ico_Info", info_ico),
        ("WixUI_Ico_Exclam", exclam_ico),
        ("WixUI_Bmp_New", new_bmp),
        ("WixUI_Bmp_Up", up_bmp),
    ] {
        drop(db.add_or_merge_record(
            "Binary",
            Record::with_fields(vec![
                FieldValue::String(name.to_string()),
                FieldValue::Stream(crate::database::tables::types::StringPoolId::new(1)),
            ]),
        ));
        db.embedded_cabinets
            .entry(format!("Binary.{name}"))
            .or_insert(payload);
    }

    if let Some(ico_bytes) = custom_product_icon {
        drop(db.add_or_merge_record(
            "Icon",
            Record::with_fields(vec![
                FieldValue::String("ARPPRODUCTICON.ico".to_string()),
                FieldValue::Stream(crate::database::tables::types::StringPoolId::new(1)),
            ]),
        ));
        db.embedded_cabinets
            .insert("Icon.ARPPRODUCTICON.ico".to_string(), ico_bytes.to_vec());
        drop(db.add_or_merge_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("ARPPRODUCTICON".to_string()),
                FieldValue::String("ARPPRODUCTICON.ico".to_string()),
            ]),
        ));
    }

    crate::wix::linker::section_merger::wire_dialog_tab_orders(db);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::MsiError;

    #[test]
    fn test_wix_ui_dialog_set_parsing_and_display() {
        assert_eq!(
            WixUiDialogSet::from_str("WixUI_InstallDir"),
            Ok(WixUiDialogSet::InstallDir)
        );
        let set = WixUiDialogSet::InstallDir;
        assert_eq!(format!("{set}"), "WixUI_InstallDir");

        assert_eq!(
            WixUiDialogSet::from_str("featuretree"),
            Ok(WixUiDialogSet::FeatureTree)
        );
        assert_eq!(
            WixUiDialogSet::from_str("WixUI_Mondo"),
            Ok(WixUiDialogSet::Mondo)
        );
        assert_eq!(
            WixUiDialogSet::from_str("minimal"),
            Ok(WixUiDialogSet::Minimal)
        );
        assert_eq!(
            WixUiDialogSet::from_str("advanced"),
            Ok(WixUiDialogSet::Advanced)
        );

        assert_eq!(WixUiDialogSet::default(), WixUiDialogSet::InstallDir);
        assert_eq!(
            format!("{}", WixUiDialogSet::FeatureTree),
            "WixUI_FeatureTree"
        );
        assert_eq!(format!("{}", WixUiDialogSet::Mondo), "WixUI_Mondo");
        assert_eq!(format!("{}", WixUiDialogSet::Minimal), "WixUI_Minimal");
        assert_eq!(format!("{}", WixUiDialogSet::Advanced), "WixUI_Advanced");

        assert!(WixUiDialogSet::from_str("unknown_dialog_set").is_err());
    }

    #[test]
    fn test_placeholder_bmp_generation() {
        let bmp = generate_placeholder_bmp(10, 10, 255, 0, 0);
        assert_eq!(bmp.get(0..2).unwrap_or_default(), b"BM");
        let file_size = crate::error::read_u32_le(&bmp, 2);
        assert_eq!(file_size as usize, bmp.len());
        let width = crate::error::read_i32_le(&bmp, 18);
        let height = crate::error::read_i32_le(&bmp, 22);
        assert_eq!(width, 10);
        assert_eq!(height, 10);
    }

    #[test]
    fn test_inject_ui_library_installdir() {
        for mut db in [
            LinkedDatabase::new(),
            Err(MsiError::Sql {
                message: "simulated".to_string(),
            }),
        ]
        .into_iter()
        .flatten()
        {
            assert!(inject_ui_library(
                &mut db,
                WixUiDialogSet::InstallDir,
                None,
                None,
                Some(b"icon_data"),
            )
            .is_ok());

            assert_ne!(db.get_records("Dialog"), []);
            assert_ne!(db.get_records("Control"), []);
            assert_ne!(db.get_records("RadioButton"), []);
            assert_ne!(db.get_records("ControlEvent"), []);
            assert_ne!(db.get_records("ControlCondition"), []);
            assert_ne!(db.get_records("EventMapping"), []);
            assert_ne!(db.get_records("TextStyle"), []);
            assert_ne!(db.get_records("UIText"), []);
            assert_ne!(db.get_records("ActionText"), []);
            assert_ne!(db.get_records("Error"), []);
            assert_ne!(db.get_records("InstallUISequence"), []);
            assert_ne!(db.get_records("AdminUISequence"), []);
            assert_ne!(db.get_records("Binary"), []);
            assert_ne!(db.get_records("Icon"), []);
            assert!(db.embedded_cabinets.contains_key("Binary.WixUI_Bmp_Banner"));
            assert!(db.embedded_cabinets.contains_key("Binary.WixUI_Bmp_Dialog"));
            assert!(db.embedded_cabinets.contains_key("Binary.WixUI_Ico_Info"));
            assert!(db
                .get_records("Property")
                .iter()
                .any(|r| r.get(0) == Some(&FieldValue::String("ARPPRODUCTICON".to_string()))));
        }
    }

    #[test]
    fn test_inject_ui_library_featuretree_and_minimal() {
        for mut db_feat in [
            LinkedDatabase::new(),
            Err(MsiError::Sql {
                message: "simulated".to_string(),
            }),
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                inject_ui_library(&mut db_feat, WixUiDialogSet::FeatureTree, None, None, None)
                    .is_ok()
            );
            assert!(db_feat
                .get_records("ControlEvent")
                .iter()
                .any(|r| r.get(0) == Some(&FieldValue::String("CustomizeDlg".to_string()))));
            assert!(!db_feat
                .get_records("Dialog")
                .iter()
                .any(|r| r.get(0) == Some(&FieldValue::String("InstallDirDlg".to_string()))));
        }

        for mut db_min in [
            LinkedDatabase::new(),
            Err(MsiError::Sql {
                message: "simulated".to_string(),
            }),
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                inject_ui_library(&mut db_min, WixUiDialogSet::Minimal, None, None, None).is_ok()
            );
            assert!(db_min
                .get_records("ControlEvent")
                .iter()
                .any(|r| r.get(0) == Some(&FieldValue::String("WelcomeDlg".to_string()))));
        }
    }

    #[test]
    fn test_placeholder_ico_generation() {
        let ico = generate_placeholder_ico(32, 32, 255, 128, 0);
        assert_eq!(ico.get(0..2).unwrap_or_default(), &[0, 0]);
        assert_eq!(ico.get(2..4).unwrap_or_default(), &[1, 0]);
        assert_eq!(ico.get(4..6).unwrap_or_default(), &[1, 0]);
        assert_eq!(ico.get(6).copied().unwrap_or_default(), 32);
        assert_eq!(ico.get(7).copied().unwrap_or_default(), 32);
        assert_ne!(ico.len(), 0);
    }

    #[test]
    fn test_inject_ui_library_mondo_and_advanced() {
        for mut db_mondo in [
            LinkedDatabase::new(),
            Err(MsiError::Sql {
                message: "simulated".to_string(),
            }),
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                inject_ui_library(&mut db_mondo, WixUiDialogSet::Mondo, None, None, None).is_ok()
            );

            assert!(db_mondo
                .get_records("ControlEvent")
                .iter()
                .any(|r| r.get(0) == Some(&FieldValue::String("SetupTypeDlg".to_string()))));

            let mut binary_records = db_mondo.get_records("Binary").to_vec();
            binary_records.push(Record::with_fields(vec![FieldValue::Null]));
            let bin_names: Vec<String> = binary_records
                .iter()
                .filter_map(|r| {
                    if let Some(FieldValue::String(n)) = r.get(0) {
                        Some(n.clone())
                    } else {
                        None
                    }
                })
                .collect();
            assert!(bin_names.contains(&"WixUI_Bmp_Banner".to_string()));
            assert!(bin_names.contains(&"WixUI_Bmp_Dialog".to_string()));
            assert!(bin_names.contains(&"WixUI_Ico_Info".to_string()));
            assert!(bin_names.contains(&"WixUI_Ico_Exclam".to_string()));
            assert!(bin_names.contains(&"WixUI_Bmp_New".to_string()));
            assert!(bin_names.contains(&"WixUI_Bmp_Up".to_string()));
        }

        for mut db_adv in [
            LinkedDatabase::new(),
            Err(MsiError::Sql {
                message: "simulated".to_string(),
            }),
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                inject_ui_library(&mut db_adv, WixUiDialogSet::Advanced, None, None, None).is_ok()
            );
            assert!(db_adv
                .get_records("ControlEvent")
                .iter()
                .any(|r| r.get(0) == Some(&FieldValue::String("InstallScopeDlg".to_string()))));

            let mut control_records = db_adv.get_records("Control").to_vec();
            control_records.push(Record::with_fields(vec![FieldValue::Null]));
            let control_types: Vec<String> = control_records
                .iter()
                .filter_map(|r| {
                    if let Some(FieldValue::String(t)) = r.get(2) {
                        Some(t.clone())
                    } else {
                        None
                    }
                })
                .collect();
            assert!(control_types.contains(&"PushButton".to_string()));
            assert!(control_types.contains(&"RadioButtonGroup".to_string()));
            assert!(control_types.contains(&"CheckBox".to_string()));
            assert!(control_types.contains(&"Text".to_string()));
            assert!(control_types.contains(&"PathEdit".to_string()));
            assert!(control_types.contains(&"DirectoryCombo".to_string()));
            assert!(control_types.contains(&"DirectoryList".to_string()));
            assert!(control_types.contains(&"VolumeCostList".to_string()));
            assert!(control_types.contains(&"SelectionTree".to_string()));
            assert!(control_types.contains(&"ScrollableText".to_string()));
            assert!(control_types.contains(&"ProgressBar".to_string()));
            assert!(control_types.contains(&"Bitmap".to_string()));
            assert!(control_types.contains(&"Line".to_string()));
        }
    }

    #[test]
    fn test_inject_ui_library_minimal_existing_dialog_and_custom_bitmaps() {
        let mut db_min = LinkedDatabase::default();
        db_min.add_record("Dialog", Record::with_fields(vec![FieldValue::Null]));
        db_min.add_record(
            "Dialog",
            Record::with_fields(vec![
                FieldValue::String("WelcomeEulaDlg".to_string()),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Short(370),
                FieldValue::Short(270),
                FieldValue::Long(3),
                FieldValue::String("Custom".to_string()),
                FieldValue::String("Install".to_string()),
                FieldValue::String("Install".to_string()),
                FieldValue::String("Cancel".to_string()),
            ]),
        );
        db_min.add_record(
            "Property",
            Record::with_fields(vec![
                FieldValue::String("DefaultUIFont".to_string()),
                FieldValue::String("CustomFont".to_string()),
            ]),
        );
        assert!(inject_ui_library(
            &mut db_min,
            WixUiDialogSet::Minimal,
            Some(&[1, 2, 3]),
            Some(&[4, 5, 6]),
            Some(&[7, 8, 9]),
        )
        .is_ok());
        assert_eq!(
            db_min.get_property_value("ARPPRODUCTICON"),
            Some("ARPPRODUCTICON.ico")
        );
    }
}
