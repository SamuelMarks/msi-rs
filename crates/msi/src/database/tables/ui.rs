//! UI and Presentation tables for Windows Installer database.
//!
//! Implements schemas for:
//! - `Dialog`
//! - `Control`
//! - `ControlCondition`
//! - `ControlEvent`
//! - `EventMapping`
//! - `TextStyle`
//! - `RadioButton`
//! - `CheckBox`
//! - `ComboBox`
//! - `ListBox`
//! - `ListView`
//! - `Billboard`
//! - `BBControl`
//! - `ActionText`
//! - `Error`

use crate::database::catalogs::TableSchema;
use crate::database::column::{ColumnDef, DataType};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};

/// Row in the `Dialog` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogRow {
    /// Dialog identifier (primary key, max 72 chars).
    pub dialog: String,
    /// Horizontal centering (50 = centered).
    pub h_centering: i16,
    /// Vertical centering (50 = centered).
    pub v_centering: i16,
    /// Dialog width in installer dialog units.
    pub width: i16,
    /// Dialog height in installer dialog units.
    pub height: i16,
    /// Dialog window attributes bitmask.
    pub attributes: i32,
    /// Dialog window title (nullable, localizable, max 128 chars).
    pub title: Option<String>,
    /// Identifier of first control to receive focus.
    pub control_first: String,
    /// Default button control (nullable).
    pub control_default: Option<String>,
    /// Cancel button control (nullable).
    pub control_cancel: Option<String>,
}

impl DialogRow {
    /// Converts this row into a generic [`Record`].
    ///
    /// # Returns
    ///
    /// A generic [`Record`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.dialog.clone()),
            FieldValue::Short(self.h_centering),
            FieldValue::Short(self.v_centering),
            FieldValue::Short(self.width),
            FieldValue::Short(self.height),
            FieldValue::Long(self.attributes),
            self.title
                .as_ref()
                .map_or(FieldValue::Null, |t| FieldValue::String(t.clone())),
            FieldValue::String(self.control_first.clone()),
            self.control_default
                .as_ref()
                .map_or(FieldValue::Null, |d| FieldValue::String(d.clone())),
            self.control_cancel
                .as_ref()
                .map_or(FieldValue::Null, |c| FieldValue::String(c.clone())),
        ])
    }

    /// Parses a [`DialogRow`] from a generic [`Record`].
    ///
    /// # Arguments
    ///
    /// * `rec` - Generic record.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] or [`MsiError::RecordLengthMismatch`].
    ///
    /// # Returns
    ///
    /// Parsed [`DialogRow`] extracted from `rec`.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 10 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 10,
                actual: rec.len(),
            });
        }
        let dialog = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "Dialog.Dialog".to_string(),
                    reason: "missing Dialog PK".to_string(),
                })
            }
        };
        let h_centering = match rec.get(1) {
            Some(FieldValue::Short(s)) => *s,
            _ => 50,
        };
        let v_centering = match rec.get(2) {
            Some(FieldValue::Short(s)) => *s,
            _ => 50,
        };
        let width = match rec.get(3) {
            Some(FieldValue::Short(s)) => *s,
            _ => 370,
        };
        let height = match rec.get(4) {
            Some(FieldValue::Short(s)) => *s,
            _ => 270,
        };
        let attributes = match rec.get(5) {
            Some(FieldValue::Long(l)) => *l,
            _ => 3,
        };
        let title = match rec.get(6) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let control_first = match rec.get(7) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "Dialog.Control_First".to_string(),
                    reason: "missing Control_First".to_string(),
                })
            }
        };
        let control_default = match rec.get(8) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let control_cancel = match rec.get(9) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        Ok(Self {
            dialog,
            h_centering,
            v_centering,
            width,
            height,
            attributes,
            title,
            control_first,
            control_default,
            control_cancel,
        })
    }
}

/// Creates official schema for `Dialog` table.
///
/// # Returns
///
/// [`TableSchema`] for `Dialog`.
#[must_use]
pub fn dialog_schema() -> TableSchema {
    TableSchema::new("Dialog")
        .with_column(ColumnDef::new("Dialog", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("HCentering", DataType::Short))
        .with_column(ColumnDef::new("VCentering", DataType::Short))
        .with_column(ColumnDef::new("Width", DataType::Short))
        .with_column(ColumnDef::new("Height", DataType::Short))
        .with_column(ColumnDef::new("Attributes", DataType::Long))
        .with_column(
            ColumnDef::new("Title", DataType::String { max_len: 128 })
                .nullable()
                .localizable(),
        )
        .with_column(ColumnDef::new(
            "Control_First",
            DataType::String { max_len: 50 },
        ))
        .with_column(ColumnDef::new("Control_Default", DataType::String { max_len: 50 }).nullable())
        .with_column(ColumnDef::new("Control_Cancel", DataType::String { max_len: 50 }).nullable())
}

/// Strongly-typed row representing an entry in the `Control` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlRow {
    /// Parent dialog identifier (`Dialog_`, primary key part 1, max 72 characters).
    pub dialog_: String,
    /// Control identifier (`Control`, primary key part 2, max 50 characters).
    pub control: String,
    /// Control widget type name (`Type`, e.g., `"PushButton"`, `"Text"`, `"PathEdit"`).
    pub control_type: String,
    /// Horizontal position in installer dialog units (`X`).
    pub x: i16,
    /// Vertical position in installer dialog units (`Y`).
    pub y: i16,
    /// Width in installer dialog units (`Width`).
    pub width: i16,
    /// Height in installer dialog units (`Height`).
    pub height: i16,
    /// Control style and behavior bitmask (`Attributes`, default `3` = visible + enabled).
    pub attributes: i32,
    /// Optional bound MSI property identifier (`Property`, max 50 characters).
    pub property: Option<String>,
    /// Optional localizable label, title, or icon/bitmap identifier (`Text`).
    pub text: Option<String>,
    /// Optional next control in the dialog tab chain (`Control_Next`, max 50 characters).
    pub control_next: Option<String>,
    /// Optional tooltip and help string (`Help`, max 50 characters).
    pub help: Option<String>,
}

impl ControlRow {
    /// Creates a new [`ControlRow`] with default visible+enabled attributes (`3`).
    ///
    /// # Arguments
    ///
    /// * `dialog_` - Parent `Dialog` identifier (`1..=72` characters).
    /// * `control` - Control identifier (`1..=50` characters).
    /// * `control_type` - Control widget type (`1..=20` characters).
    /// * `bounds` - `(x, y, width, height)` in installer dialog units.
    ///
    /// # Returns
    ///
    /// Validated [`ControlRow`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] if `dialog_`, `control`, or `control_type` violates schema length bounds.
    pub fn new(
        dialog_: impl Into<String>,
        control: impl Into<String>,
        control_type: impl Into<String>,
        bounds: (i16, i16, i16, i16),
    ) -> Result<Self> {
        Self::new_inner(dialog_.into(), control.into(), control_type.into(), bounds)
    }

    /// Non-generic constructor validating [`ControlRow`] schema constraints.
    fn new_inner(
        dlg: String,
        ctrl: String,
        ctype: String,
        bounds: (i16, i16, i16, i16),
    ) -> Result<Self> {
        if dlg.is_empty() || dlg.len() > 72 {
            return Err(MsiError::Validation {
                element: "Control.Dialog_".to_string(),
                reason: "Dialog_ must be 1..=72 characters".to_string(),
            });
        }
        if ctrl.is_empty() || ctrl.len() > 50 {
            return Err(MsiError::Validation {
                element: "Control.Control".to_string(),
                reason: "Control must be 1..=50 characters".to_string(),
            });
        }
        if ctype.is_empty() || ctype.len() > 20 {
            return Err(MsiError::Validation {
                element: "Control.Type".to_string(),
                reason: "Type must be 1..=20 characters".to_string(),
            });
        }
        Ok(Self {
            dialog_: dlg,
            control: ctrl,
            control_type: ctype,
            x: bounds.0,
            y: bounds.1,
            width: bounds.2,
            height: bounds.3,
            attributes: 3,
            property: None,
            text: None,
            control_next: None,
            help: None,
        })
    }

    /// Sets the `Attributes` bitmask on this [`ControlRow`].
    ///
    /// # Arguments
    ///
    /// * `attributes` - 32-bit control attribute flags.
    ///
    /// # Returns
    ///
    /// Updated [`ControlRow`].
    #[must_use]
    pub const fn with_attributes(mut self, attributes: i32) -> Self {
        self.attributes = attributes;
        self
    }

    /// Sets the bound `Property` identifier on this [`ControlRow`].
    ///
    /// # Arguments
    ///
    /// * `property` - Property name bound to this control.
    ///
    /// # Returns
    ///
    /// Updated [`ControlRow`].
    #[must_use]
    pub fn with_property(mut self, property: impl Into<String>) -> Self {
        self.property = Some(property.into());
        self
    }

    /// Sets the `Text` caption on this [`ControlRow`].
    ///
    /// # Arguments
    ///
    /// * `text` - Display text or resource name.
    ///
    /// # Returns
    ///
    /// Updated [`ControlRow`].
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Sets the `Control_Next` tab-order link on this [`ControlRow`].
    ///
    /// # Arguments
    ///
    /// * `control_next` - Next focusable control identifier.
    ///
    /// # Returns
    ///
    /// Updated [`ControlRow`].
    #[must_use]
    pub fn with_control_next(mut self, control_next: impl Into<String>) -> Self {
        self.control_next = Some(control_next.into());
        self
    }

    /// Sets the `Help` tooltip string on this [`ControlRow`].
    ///
    /// # Arguments
    ///
    /// * `help` - Help tooltip text.
    ///
    /// # Returns
    ///
    /// Updated [`ControlRow`].
    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Converts this [`ControlRow`] into a generic 12-column [`Record`].
    ///
    /// # Returns
    ///
    /// [`Record`] conforming to [`control_schema`].
    #[must_use]
    pub fn to_record(&self) -> Record {
        Record::with_fields(vec![
            FieldValue::String(self.dialog_.clone()),
            FieldValue::String(self.control.clone()),
            FieldValue::String(self.control_type.clone()),
            FieldValue::Short(self.x),
            FieldValue::Short(self.y),
            FieldValue::Short(self.width),
            FieldValue::Short(self.height),
            FieldValue::Long(self.attributes),
            self.property
                .as_ref()
                .map_or(FieldValue::Null, |p| FieldValue::String(p.clone())),
            self.text
                .as_ref()
                .map_or(FieldValue::Null, |t| FieldValue::String(t.clone())),
            self.control_next
                .as_ref()
                .map_or(FieldValue::Null, |n| FieldValue::String(n.clone())),
            self.help
                .as_ref()
                .map_or(FieldValue::Null, |h| FieldValue::String(h.clone())),
        ])
    }

    /// Parses a [`ControlRow`] from a generic [`Record`].
    ///
    /// # Arguments
    ///
    /// * `rec` - Source [`Record`] from the `Control` table.
    ///
    /// # Returns
    ///
    /// Parsed [`ControlRow`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RecordLengthMismatch`] if `rec.len() < 12` or [`MsiError::Validation`]
    /// if required string columns (`Dialog_`, `Control`, `Type`) are missing or invalid.
    pub fn from_record(rec: &Record) -> Result<Self> {
        if rec.len() < 12 {
            return Err(MsiError::RecordLengthMismatch {
                expected: 12,
                actual: rec.len(),
            });
        }
        let dialog_ = match rec.get(0) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "Control.Dialog_".to_string(),
                    reason: "missing Dialog_ PK".to_string(),
                });
            }
        };
        let control = match rec.get(1) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "Control.Control".to_string(),
                    reason: "missing Control PK".to_string(),
                });
            }
        };
        let control_type = match rec.get(2) {
            Some(FieldValue::String(s)) => s.clone(),
            _ => {
                return Err(MsiError::Validation {
                    element: "Control.Type".to_string(),
                    reason: "missing Control Type".to_string(),
                });
            }
        };
        let x = match rec.get(3) {
            Some(FieldValue::Short(v)) => *v,
            _ => 0,
        };
        let y = match rec.get(4) {
            Some(FieldValue::Short(v)) => *v,
            _ => 0,
        };
        let width = match rec.get(5) {
            Some(FieldValue::Short(v)) => *v,
            _ => 0,
        };
        let height = match rec.get(6) {
            Some(FieldValue::Short(v)) => *v,
            _ => 0,
        };
        let attributes = match rec.get(7) {
            Some(FieldValue::Long(v)) => *v,
            Some(FieldValue::Short(v)) => i32::from(*v),
            _ => 3,
        };
        let opt_str = |idx: usize| match rec.get(idx) {
            Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let mut row = Self::new(dialog_, control, control_type, (x, y, width, height))?;
        row.attributes = attributes;
        row.property = opt_str(8);
        row.text = opt_str(9);
        row.control_next = opt_str(10);
        row.help = opt_str(11);
        Ok(row)
    }
}

/// Creates official schema for `Control` table.
///
/// # Returns
///
/// [`TableSchema`] for `Control`.
#[must_use]
pub fn control_schema() -> TableSchema {
    TableSchema::new("Control")
        .with_column(ColumnDef::new("Dialog_", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Control", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("Type", DataType::String { max_len: 20 }))
        .with_column(ColumnDef::new("X", DataType::Short))
        .with_column(ColumnDef::new("Y", DataType::Short))
        .with_column(ColumnDef::new("Width", DataType::Short))
        .with_column(ColumnDef::new("Height", DataType::Short))
        .with_column(ColumnDef::new("Attributes", DataType::Long))
        .with_column(ColumnDef::new("Property", DataType::String { max_len: 50 }).nullable())
        .with_column(
            ColumnDef::new("Text", DataType::String { max_len: 0 })
                .nullable()
                .localizable(),
        )
        .with_column(ColumnDef::new("Control_Next", DataType::String { max_len: 50 }).nullable())
        .with_column(
            ColumnDef::new("Help", DataType::String { max_len: 50 })
                .nullable()
                .localizable(),
        )
}

/// Creates official schema for `ControlCondition` table.
///
/// # Returns
///
/// [`TableSchema`] for `ControlCondition`.
#[must_use]
pub fn control_condition_schema() -> TableSchema {
    TableSchema::new("ControlCondition")
        .with_column(ColumnDef::new("Dialog_", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Control_", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("Action", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("Condition", DataType::String { max_len: 0 }).primary_key())
}

/// Creates official schema for `ControlEvent` table.
///
/// # Returns
///
/// [`TableSchema`] for `ControlEvent`.
#[must_use]
pub fn control_event_schema() -> TableSchema {
    TableSchema::new("ControlEvent")
        .with_column(ColumnDef::new("Dialog_", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Control_", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("Event", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("Argument", DataType::String { max_len: 0 }).primary_key())
        .with_column(ColumnDef::new("Condition", DataType::String { max_len: 0 }).primary_key())
        .with_column(ColumnDef::new("Ordering", DataType::Short).nullable())
}

/// Creates official schema for `EventMapping` table.
///
/// # Returns
///
/// [`TableSchema`] for `EventMapping`.
#[must_use]
pub fn event_mapping_schema() -> TableSchema {
    TableSchema::new("EventMapping")
        .with_column(ColumnDef::new("Dialog_", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Control_", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("Event", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new(
            "Attribute",
            DataType::String { max_len: 50 },
        ))
}

/// Creates official schema for `TextStyle` table.
///
/// # Returns
///
/// [`TableSchema`] for `TextStyle`.
#[must_use]
pub fn text_style_schema() -> TableSchema {
    TableSchema::new("TextStyle")
        .with_column(ColumnDef::new("TextStyle", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("FaceName", DataType::String { max_len: 32 }))
        .with_column(ColumnDef::new("Size", DataType::Short))
        .with_column(ColumnDef::new("Color", DataType::Long).nullable())
        .with_column(ColumnDef::new("StyleBits", DataType::Short).nullable())
}

/// Creates official schema for `WixVariable` table.
///
/// # Returns
///
/// [`TableSchema`] for `WixVariable`.
#[must_use]
pub fn wix_variable_schema() -> TableSchema {
    TableSchema::new("WixVariable")
        .with_column(ColumnDef::new("WixVariable", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 0 }).nullable())
        .with_column(ColumnDef::new("Overridable", DataType::Short).nullable())
}

/// Creates official schema for `RadioButton` table.
///
/// # Returns
///
/// [`TableSchema`] for `RadioButton`.
#[must_use]
pub fn radio_button_schema() -> TableSchema {
    TableSchema::new("RadioButton")
        .with_column(ColumnDef::new("Property", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Order", DataType::Short).primary_key())
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 64 }))
        .with_column(ColumnDef::new("X", DataType::Short))
        .with_column(ColumnDef::new("Y", DataType::Short))
        .with_column(ColumnDef::new("Width", DataType::Short))
        .with_column(ColumnDef::new("Height", DataType::Short))
        .with_column(ColumnDef::new("Text", DataType::String { max_len: 0 }).localizable())
        .with_column(
            ColumnDef::new("Help", DataType::String { max_len: 50 })
                .nullable()
                .localizable(),
        )
}

/// Creates official schema for `CheckBox` table.
///
/// # Returns
///
/// [`TableSchema`] for `CheckBox`.
#[must_use]
pub fn check_box_schema() -> TableSchema {
    TableSchema::new("CheckBox")
        .with_column(ColumnDef::new("Property", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 64 }))
}

/// Creates official schema for `ComboBox` table.
///
/// # Returns
///
/// [`TableSchema`] for `ComboBox`.
#[must_use]
pub fn combo_box_schema() -> TableSchema {
    TableSchema::new("ComboBox")
        .with_column(ColumnDef::new("Property", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Order", DataType::Short).primary_key())
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 64 }))
        .with_column(ColumnDef::new("Text", DataType::String { max_len: 64 }).localizable())
}

/// Creates official schema for `ListBox` table.
///
/// # Returns
///
/// [`TableSchema`] for `ListBox`.
#[must_use]
pub fn list_box_schema() -> TableSchema {
    TableSchema::new("ListBox")
        .with_column(ColumnDef::new("Property", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Order", DataType::Short).primary_key())
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 64 }))
        .with_column(ColumnDef::new("Text", DataType::String { max_len: 64 }).localizable())
}

/// Creates official schema for `ListView` table.
///
/// # Returns
///
/// [`TableSchema`] for `ListView`.
#[must_use]
pub fn list_view_schema() -> TableSchema {
    TableSchema::new("ListView")
        .with_column(ColumnDef::new("Property", DataType::String { max_len: 72 }).primary_key())
        .with_column(ColumnDef::new("Order", DataType::Short).primary_key())
        .with_column(ColumnDef::new("Value", DataType::String { max_len: 64 }))
        .with_column(ColumnDef::new("Text", DataType::String { max_len: 64 }).localizable())
        .with_column(ColumnDef::new("Binary_", DataType::String { max_len: 72 }).nullable())
}

/// Creates official schema for `Billboard` table.
///
/// # Returns
///
/// [`TableSchema`] for `Billboard`.
#[must_use]
pub fn billboard_schema() -> TableSchema {
    TableSchema::new("Billboard")
        .with_column(ColumnDef::new("Billboard", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("Feature_", DataType::String { max_len: 38 }))
        .with_column(ColumnDef::new("Action_", DataType::String { max_len: 50 }))
        .with_column(ColumnDef::new("Ordering", DataType::Short).nullable())
}

/// Creates official schema for `BBControl` table.
///
/// # Returns
///
/// [`TableSchema`] for `BBControl`.
#[must_use]
pub fn bb_control_schema() -> TableSchema {
    TableSchema::new("BBControl")
        .with_column(ColumnDef::new("Billboard_", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("BBControl", DataType::String { max_len: 50 }).primary_key())
        .with_column(ColumnDef::new("Type", DataType::String { max_len: 50 }))
        .with_column(ColumnDef::new("X", DataType::Short))
        .with_column(ColumnDef::new("Y", DataType::Short))
        .with_column(ColumnDef::new("Width", DataType::Short))
        .with_column(ColumnDef::new("Height", DataType::Short))
        .with_column(ColumnDef::new("Attributes", DataType::Long))
        .with_column(ColumnDef::new("Text", DataType::String { max_len: 50 }).localizable())
}

/// Creates official schema for `ActionText` table.
///
/// # Returns
///
/// [`TableSchema`] for `ActionText`.
#[must_use]
pub fn action_text_schema() -> TableSchema {
    TableSchema::new("ActionText")
        .with_column(ColumnDef::new("Action", DataType::String { max_len: 72 }).primary_key())
        .with_column(
            ColumnDef::new("Description", DataType::String { max_len: 0 })
                .nullable()
                .localizable(),
        )
        .with_column(
            ColumnDef::new("Template", DataType::String { max_len: 0 })
                .nullable()
                .localizable(),
        )
}

/// Creates official schema for `Error` table.
///
/// # Returns
///
/// [`TableSchema`] for `Error`.
#[must_use]
pub fn error_schema() -> TableSchema {
    TableSchema::new("Error")
        .with_column(ColumnDef::new("Error", DataType::Short).primary_key())
        .with_column(
            ColumnDef::new("Message", DataType::String { max_len: 0 })
                .nullable()
                .localizable(),
        )
}

/// Creates official schema for `UIText` table.
///
/// # Returns
///
/// [`TableSchema`] for `UIText`.
#[must_use]
pub fn ui_text_schema() -> TableSchema {
    TableSchema::new("UIText")
        .with_column(ColumnDef::new("Key", DataType::String { max_len: 72 }).primary_key())
        .with_column(
            ColumnDef::new("Text", DataType::String { max_len: 255 })
                .nullable()
                .localizable(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dialog_row_roundtrip() {
        let row = DialogRow {
            dialog: "InstallDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 370,
            height: 270,
            attributes: 3,
            title: Some("Installer Wizard".to_string()),
            control_first: "NextButton".to_string(),
            control_default: Some("NextButton".to_string()),
            control_cancel: Some("CancelButton".to_string()),
        };

        let rec = row.to_record();
        assert_eq!(rec.len(), 10);
        let parsed = DialogRow::from_record(&rec);
        assert_eq!(parsed, Ok(row));

        // Minimal (all Optionals are None)
        let min_row = DialogRow {
            dialog: "MinDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 370,
            height: 270,
            attributes: 3,
            title: None,
            control_first: "FirstCtrl".to_string(),
            control_default: None,
            control_cancel: None,
        };
        let min_rec = min_row.to_record();
        assert_eq!(DialogRow::from_record(&min_rec), Ok(min_row));

        // Defaults fallback and empty string options
        let fallback_rec = Record::with_fields(vec![
            FieldValue::String("DlgFallback".to_string()),
            FieldValue::Null,                  // h_centering fallback to 50
            FieldValue::Null,                  // v_centering fallback to 50
            FieldValue::Null,                  // width fallback to 370
            FieldValue::Null,                  // height fallback to 270
            FieldValue::Null,                  // attributes fallback to 3
            FieldValue::String(String::new()), // title empty string -> None
            FieldValue::String("Ctrl1".to_string()),
            FieldValue::String(String::new()), // control_default empty string -> None
            FieldValue::String(String::new()), // control_cancel empty string -> None
        ]);
        let fallback_row = DialogRow::from_record(&fallback_rec);
        assert_eq!(
            fallback_row,
            Ok(DialogRow {
                dialog: "DlgFallback".to_string(),
                h_centering: 50,
                v_centering: 50,
                width: 370,
                height: 270,
                attributes: 3,
                title: None,
                control_first: "Ctrl1".to_string(),
                control_default: None,
                control_cancel: None,
            })
        );

        assert!(DialogRow::from_record(&Record::new()).is_err());
        assert!(DialogRow::from_record(&Record::with_fields(vec![FieldValue::Null; 10])).is_err());
        let bad_first = Record::with_fields(vec![
            FieldValue::String("Dlg".to_string()),
            FieldValue::Short(50),
            FieldValue::Short(50),
            FieldValue::Short(300),
            FieldValue::Short(200),
            FieldValue::Long(3),
            FieldValue::Null,
            FieldValue::Null, // Control_First is null
            FieldValue::Null,
            FieldValue::Null,
        ]);
        assert!(DialogRow::from_record(&bad_first).is_err());
    }

    #[test]
    fn test_ui_schemas() {
        assert_eq!(dialog_schema().name, "Dialog");
        assert_eq!(control_schema().name, "Control");
        assert_eq!(control_condition_schema().name, "ControlCondition");
        assert_eq!(control_event_schema().name, "ControlEvent");
        assert_eq!(event_mapping_schema().name, "EventMapping");
        assert_eq!(text_style_schema().name, "TextStyle");
        assert_eq!(wix_variable_schema().name, "WixVariable");
        assert_eq!(radio_button_schema().name, "RadioButton");
        assert_eq!(check_box_schema().name, "CheckBox");
        assert_eq!(combo_box_schema().name, "ComboBox");
        assert_eq!(list_box_schema().name, "ListBox");
        assert_eq!(list_view_schema().name, "ListView");
        assert_eq!(billboard_schema().name, "Billboard");
        assert_eq!(bb_control_schema().name, "BBControl");
        assert_eq!(action_text_schema().name, "ActionText");
        assert_eq!(error_schema().name, "Error");
        assert_eq!(ui_text_schema().name, "UIText");
    }

    /// Verifies `ControlRow` construction, builders, record round-trip, fallbacks, and error paths.
    #[test]
    fn test_control_row_roundtrip_and_errors() -> Result<()> {
        let row = ControlRow::new("WelcomeDlg", "Next", "PushButton", (236, 243, 56, 17))?
            .with_attributes(7)
            .with_property("WIXUI_INSTALLDIR")
            .with_text("&Next >")
            .with_control_next("Cancel")
            .with_help("Proceed|Proceed to next page");
        let rec = row.to_record();
        crate::check_eq!(ControlRow::from_record(&rec)?, row);

        let fallback_rec = Record::with_fields(vec![
            FieldValue::String("Dlg".to_string()),
            FieldValue::String("Btn".to_string()),
            FieldValue::String("PushButton".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(1),
            FieldValue::String(String::new()),
            FieldValue::Null,
            FieldValue::String(String::new()),
            FieldValue::Null,
        ]);
        let fb = ControlRow::from_record(&fallback_rec)?;
        crate::check_eq!(
            (fb.x, fb.y, fb.width, fb.height, fb.attributes),
            (0, 0, 0, 0, 1)
        );
        crate::check_eq!(fb.property, None);
        crate::check_eq!(fb.control_next, None);

        let null_attr_rec = Record::with_fields(vec![
            FieldValue::String("Dlg".to_string()),
            FieldValue::String("Btn".to_string()),
            FieldValue::String("PushButton".to_string()),
            FieldValue::Short(1),
            FieldValue::Short(2),
            FieldValue::Short(3),
            FieldValue::Short(4),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
        ]);
        crate::check_eq!(ControlRow::from_record(&null_attr_rec)?.attributes, 3);

        crate::check!(ControlRow::new("", "Btn", "PushButton", (0, 0, 10, 10)).is_err());
        crate::check!(
            ControlRow::new("D".repeat(73), "Btn", "PushButton", (0, 0, 10, 10)).is_err()
        );
        crate::check!(ControlRow::new("Dlg", "", "PushButton", (0, 0, 10, 10)).is_err());
        crate::check!(
            ControlRow::new("Dlg", "C".repeat(51), "PushButton", (0, 0, 10, 10)).is_err()
        );
        crate::check!(ControlRow::new("Dlg", "Btn", "", (0, 0, 10, 10)).is_err());
        crate::check!(ControlRow::new("Dlg", "Btn", "T".repeat(21), (0, 0, 10, 10)).is_err());
        crate::check!(ControlRow::from_record(&Record::new()).is_err());
        for bad_col in 0..3 {
            let mut fields = vec![
                FieldValue::String("Dlg".to_string()),
                FieldValue::String("Btn".to_string()),
                FieldValue::String("Text".to_string()),
            ];
            crate::error::slice_set(fields.as_mut(), bad_col, FieldValue::Null);
            fields.resize(12, FieldValue::Null);
            crate::check!(ControlRow::from_record(&Record::with_fields(fields)).is_err());
        }
        Ok(())
    }
}
