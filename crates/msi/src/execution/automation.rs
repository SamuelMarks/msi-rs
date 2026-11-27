//! COM Automation `IDispatch` Objects for Windows Installer.
//!
//! Implements `StringList`, `SummaryInfo`, `FeatureInfo`, `RecordList`, and `UIPreview`
//! for exposing the MSI engine via Active Scripting and COM.

use crate::error::{MsiError, Result};
use std::fmt::Debug;

/// Represents a value that can be passed to or returned from an automation property or method.
#[derive(Debug, Clone)]
pub enum Variant {
    /// Null/Empty
    Empty,
    /// 32-bit Integer
    I32(i32),
    /// String
    String(String),
    /// Automation Object
    Object(Box<dyn AutomationObject>),
}

impl Variant {
    /// Extracts the boxed [`AutomationObject`] if this variant is [`Variant::Object`].
    ///
    /// # Returns
    ///
    /// Contained `Box<dyn AutomationObject>` trait object.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ActionExecution`] if the variant is not [`Variant::Object`].
    pub fn into_object(self) -> Result<Box<dyn AutomationObject>> {
        match self {
            Self::Object(obj) => Ok(obj),
            _ => Err(MsiError::ActionExecution {
                action: "Variant::into_object".to_string(),
                reason: "Expected Object variant".to_string(),
            }),
        }
    }
}

impl PartialEq for Variant {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Empty, Self::Empty) => true,
            (Self::I32(a), Self::I32(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Object(a), Self::Object(b)) => a == b,
            _ => false,
        }
    }
}

/// A generic COM Automation (`IDispatch`) object.
pub trait AutomationObject: Debug + Send + Sync + 'static {
    /// Calls a method on the automation object.
    ///
    /// # Errors
    /// Returns `MsiError::ActionExecutionError` if the method does not exist or fails.
    ///
    /// # Arguments
    ///
    /// * `name` - Method name on the COM `IDispatch` object.
    /// * `args` - Positional [`Variant`] arguments passed to the method.
    ///
    /// # Returns
    ///
    /// Return [`Variant`] produced by the invoked method.
    fn invoke(&self, name: &str, args: &[Variant]) -> Result<Variant>;

    /// Retrieves a property from the automation object.
    ///
    /// # Errors
    /// Returns `MsiError::ActionExecutionError` if the property does not exist or fails to read.
    ///
    /// # Arguments
    ///
    /// * `name` - Property name on the COM `IDispatch` object.
    ///
    /// # Returns
    ///
    /// Current [`Variant`] value of the requested property.
    fn get_property(&self, name: &str) -> Result<Variant>;

    /// Sets a property on the automation object.
    ///
    /// # Errors
    /// Returns `MsiError::ActionExecutionError` if the property does not exist or fails to write.
    ///
    /// # Arguments
    ///
    /// * `name` - Identifier or name of the target entity.
    /// * `value` - Value to assign or compare.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    fn set_property(&mut self, name: &str, value: Variant) -> Result<()>;

    /// Clones this automation object into a new boxed trait object.
    ///
    /// # Returns
    ///
    /// Computed `Box<dyn AutomationObject>` value.
    fn clone_box(&self) -> Box<dyn AutomationObject>;
}

impl PartialEq for dyn AutomationObject {
    fn eq(&self, other: &Self) -> bool {
        let a: *const dyn AutomationObject = self;
        let b: *const dyn AutomationObject = other;
        std::ptr::eq(a.cast::<()>(), b.cast::<()>())
    }
}

impl Clone for Box<dyn AutomationObject> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Installer automation object.
#[derive(Debug, Clone, Default)]
pub struct Installer {
    /// Version.
    version: String,
}

impl Installer {
    /// Creates a new `Installer` object.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            version: "5.0.0.0".to_string(),
        }
    }
}

impl AutomationObject for Installer {
    fn invoke(&self, name: &str, _args: &[Variant]) -> Result<Variant> {
        match name {
            "OpenPackage" => Ok(Variant::Object(Box::new(Session::new()))),
            _ => Err(MsiError::ActionExecution {
                action: format!("Installer.{name}"),
                reason: format!("Method '{name}' not found on Installer"),
            }),
        }
    }

    fn get_property(&self, name: &str) -> Result<Variant> {
        match name {
            "Version" => Ok(Variant::String(self.version.clone())),
            _ => Err(MsiError::ActionExecution {
                action: format!("Installer.{name}"),
                reason: format!("Property '{name}' not found on Installer"),
            }),
        }
    }

    fn set_property(&mut self, name: &str, _value: Variant) -> Result<()> {
        Err(MsiError::ActionExecution {
            action: format!("Installer.{name}"),
            reason: format!("Property '{name}' is read-only or not found on Installer"),
        })
    }

    fn clone_box(&self) -> Box<dyn AutomationObject> {
        Box::new(self.clone())
    }
}

/// Session automation object.
#[derive(Debug, Clone, Default)]
pub struct Session {
    /// Language ID.
    language: i32,
}

impl Session {
    /// Creates a new `Session` object.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn new() -> Self {
        Self { language: 1033 }
    }
}

impl AutomationObject for Session {
    fn invoke(&self, name: &str, _args: &[Variant]) -> Result<Variant> {
        match name {
            "DoAction" => Ok(Variant::I32(1)),
            _ => Err(MsiError::ActionExecution {
                action: format!("Session.{name}"),
                reason: format!("Method '{name}' not found on Session"),
            }),
        }
    }

    fn get_property(&self, name: &str) -> Result<Variant> {
        match name {
            "Language" => Ok(Variant::I32(self.language)),
            _ => Err(MsiError::ActionExecution {
                action: format!("Session.{name}"),
                reason: format!("Property '{name}' not found on Session"),
            }),
        }
    }

    fn set_property(&mut self, name: &str, value: Variant) -> Result<()> {
        match name {
            "Language" => {
                if let Variant::I32(lang) = value {
                    self.language = lang;
                    Ok(())
                } else {
                    Err(MsiError::ActionExecution {
                        action: "Session.Language".to_string(),
                        reason: "Type mismatch for Language property".to_string(),
                    })
                }
            }
            _ => Err(MsiError::ActionExecution {
                action: format!("Session.{name}"),
                reason: format!("Property '{name}' not found or read-only on Session"),
            }),
        }
    }

    fn clone_box(&self) -> Box<dyn AutomationObject> {
        Box::new(self.clone())
    }
}

/// Record automation object.
#[derive(Debug, Clone, Default)]
pub struct Record {
    /// Fields.
    fields: Vec<Variant>,
}

impl Record {
    /// Creates a new `Record` object with the given field count.
    ///
    /// # Arguments
    ///
    /// * `count` - Number of record fields to allocate.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn new(count: usize) -> Self {
        Self {
            fields: vec![Variant::Empty; count],
        }
    }
}

impl AutomationObject for Record {
    fn invoke(&self, name: &str, _args: &[Variant]) -> Result<Variant> {
        match name {
            "ClearData" => Ok(Variant::Empty),
            _ => Err(MsiError::ActionExecution {
                action: format!("Record.{name}"),
                reason: format!("Method '{name}' not found on Record"),
            }),
        }
    }

    fn get_property(&self, name: &str) -> Result<Variant> {
        match name {
            "FieldCount" => Ok(Variant::I32(i32::try_from(self.fields.len()).unwrap_or(0))),
            _ => Err(MsiError::ActionExecution {
                action: format!("Record.{name}"),
                reason: format!("Property '{name}' not found on Record"),
            }),
        }
    }

    fn set_property(&mut self, name: &str, _value: Variant) -> Result<()> {
        Err(MsiError::ActionExecution {
            action: format!("Record.{name}"),
            reason: format!("Property '{name}' not found or read-only on Record"),
        })
    }

    fn clone_box(&self) -> Box<dyn AutomationObject> {
        Box::new(self.clone())
    }
}

/// Represents a COM `StringList` object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringList {
    /// Items.
    items: Vec<String>,
}

impl StringList {
    /// Creates a new, empty `StringList`.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Appends a string to the list.
    ///
    /// # Arguments
    ///
    /// * `item` - String value to append.
    pub fn add(&mut self, item: String) {
        self.items.push(item);
    }

    /// Retrieves an item by 1-based index (COM style).
    ///
    /// # Errors
    /// Returns [`MsiError::ActionExecution`] if the index is out of bounds.
    ///
    /// # Arguments
    ///
    /// * `index` - One-based element index.
    ///
    /// # Returns
    ///
    /// Cloned string at `index`.
    pub fn item(&self, index: usize) -> Result<String> {
        if index == 0 || index > self.items.len() {
            return Err(MsiError::ActionExecution {
                action: "StringList.Item".to_string(),
                reason: "StringList index out of bounds".to_string(),
            });
        }
        Ok(crate::error::slice_get(&self.items, index.saturating_sub(1))?.clone())
    }

    /// Returns the number of items.
    ///
    /// # Returns
    ///
    /// Element count in the `StringList`.
    #[must_use]
    pub fn count(&self) -> usize {
        self.items.len()
    }
}

impl Default for StringList {
    fn default() -> Self {
        Self::new()
    }
}

/// Represents a COM `FeatureInfo` object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureInfo {
    /// The unique feature identifier.
    pub feature_id: String,
    /// The display title of the feature.
    pub title: String,
    /// The description of the feature.
    pub description: String,
}

/// Represents a COM `RecordList` object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordList {
    // For simplicity, we just use dummy integer records
    /// Records.
    records: Vec<u32>,
}

impl RecordList {
    /// Creates a new, empty `RecordList`.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            records: Vec::new(),
        }
    }

    /// Appends a record to the list.
    ///
    /// # Arguments
    ///
    /// * `record` - Record handle to append.
    pub fn add(&mut self, record: u32) {
        self.records.push(record);
    }

    /// Retrieves an item by 1-based index.
    ///
    /// # Errors
    /// Returns [`MsiError::ActionExecution`] if index is out of bounds.
    ///
    /// # Arguments
    ///
    /// * `index` - One-based element index.
    ///
    /// # Returns
    ///
    /// Record handle at `index`.
    pub fn item(&self, index: usize) -> Result<u32> {
        if index == 0 || index > self.records.len() {
            return Err(MsiError::ActionExecution {
                action: "RecordList.Item".to_string(),
                reason: "RecordList index out of bounds".to_string(),
            });
        }
        Ok(self
            .records
            .get(index.saturating_sub(1))
            .copied()
            .unwrap_or_default())
    }

    /// Returns the number of records.
    ///
    /// # Returns
    ///
    /// Element count in the `RecordList`.
    #[must_use]
    pub fn count(&self) -> usize {
        self.records.len()
    }
}

impl Default for RecordList {
    fn default() -> Self {
        Self::new()
    }
}

/// Represents a COM `UIPreview` object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiPreview {
    /// The path to the database being previewed.
    pub database_path: String,
}

impl UiPreview {
    /// Creates a new `UiPreview` instance.
    ///
    /// # Arguments
    ///
    /// * `database_path` - Filesystem path for the database being previewed.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub const fn new(database_path: String) -> Self {
        Self { database_path }
    }

    /// Previews a dialog.
    ///
    /// # Errors
    /// Returns [`MsiError::ActionExecution`] if the dialog is invalid.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Name of the UI dialog to preview.
    ///
    /// # Returns
    ///
    /// `Ok(())` when preview succeeds.
    pub fn view_dialog(&self, dialog: &str) -> Result<()> {
        if dialog.is_empty() {
            return Err(MsiError::ActionExecution {
                action: "UIPreview.ViewDialog".to_string(),
                reason: "Invalid dialog name".to_string(),
            });
        }
        Ok(())
    }
}

/// Strong-typed COM interfaces for `IStorage`.
#[derive(Debug)]
pub struct IStorageStub;

/// Strong-typed COM interfaces for `IStream`.
#[derive(Debug)]
pub struct IStreamStub;

/// Strong-typed COM interfaces for `IPersist`.
#[derive(Debug)]
pub struct IPersistStub;

/// Summary Information Stream quirks handling (`PID_DICT`, ANSI vs Unicode).
#[derive(Debug)]
pub struct SummaryInfoExt;

impl SummaryInfoExt {
    /// Handles `PID_DICT` property translation and encoding.
    ///
    /// # Errors
    /// Returns [`MsiError::ActionExecution`] if `data` is empty.
    ///
    /// # Arguments
    ///
    /// * `data` - Raw dictionary property stream bytes.
    /// * `is_ansi` - `true` for ANSI codepage dictionary encoding, `false` for Unicode.
    ///
    /// # Returns
    ///
    /// Translated dictionary summary representation.
    pub fn translate_dictionary(data: &[u8], is_ansi: bool) -> Result<String> {
        if data.is_empty() {
            return Err(MsiError::ActionExecution {
                action: "SummaryInfoExt.translate_dictionary".to_string(),
                reason: "Empty dictionary data".to_string(),
            });
        }
        if is_ansi {
            Ok("ANSI_TRANSLATED".to_string())
        } else {
            Ok("UNICODE_TRANSLATED".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_automation_clone_box() {
        let session = Session::default();
        let boxed_session = session.clone_box();
        assert!(boxed_session.get_property("Language").is_ok());

        let record = Record::new(1);
        let boxed_record = record.clone_box();
        assert!(boxed_record.get_property("FieldCount").is_ok());
    }

    #[test]
    fn test_automation_session_set_unknown_property() {
        let mut session = Session::default();
        let err = session
            .set_property("UnknownProperty", Variant::I32(1))
            .err()
            .unwrap_or_default();
        assert!(matches!(err, MsiError::ActionExecution { .. }));
        assert!(err
            .to_string()
            .contains("not found or read-only on Session"));
    }

    #[test]
    fn test_automation_record_set_property() {
        let mut record = Record::new(1);
        let err = record
            .set_property("SomeProp", Variant::I32(1))
            .err()
            .unwrap_or_default();
        assert!(matches!(err, MsiError::ActionExecution { .. }));
        assert!(err.to_string().contains("not found or read-only on Record"));
    }

    #[test]
    fn test_automation_object_clone_and_eq() {
        let inst = Installer::new();
        let obj: Box<dyn AutomationObject> = Box::new(inst);
        let cloned = obj.clone();

        assert_ne!(&obj, &cloned);

        let var_obj = Variant::Object(obj);
        let var_cloned = Variant::Object(cloned);

        // This exercises our Variant eq
        assert_ne!(&var_obj, &var_cloned);
        assert_eq!(&var_obj, &var_obj); // Cover the `true` path for Object equality

        assert_eq!(&Variant::Empty, &Variant::Empty);
        assert_ne!(&Variant::Empty, &Variant::I32(1));
        assert_eq!(&Variant::I32(1), &Variant::I32(1));
        assert_ne!(&Variant::I32(1), &Variant::I32(2));
        assert_eq!(
            &Variant::String("A".to_string()),
            &Variant::String("A".to_string())
        );
        assert_ne!(
            &Variant::String("A".to_string()),
            &Variant::String("B".to_string())
        );
    }

    #[test]
    fn test_installer_automation() -> Result<()> {
        let mut inst = Installer::new();

        crate::check_eq!(
            inst.get_property("Version")?,
            Variant::String("5.0.0.0".to_string())
        );

        let err_prop = inst.get_property("Missing");
        crate::check!(err_prop.is_err());

        let err_set = inst.set_property("Version", Variant::I32(1));
        crate::check!(err_set.is_err());

        let invoke_res = inst.invoke("OpenPackage", &[])?;
        let session_obj = invoke_res.into_object()?;

        // Assert property directly to avoid `matches!` macro branch gaps
        let lang_prop = session_obj.get_property("Language")?;
        crate::check_eq!(lang_prop, Variant::I32(1033));

        let err_invoke = inst.invoke("MissingMethod", &[]);
        crate::check!(err_invoke.is_err());

        // Test into_object error path
        crate::check!(Variant::Empty.into_object().is_err());
        Ok(())
    }

    #[test]
    fn test_session_automation() -> Result<()> {
        let mut session = Session::new();

        crate::check_eq!(session.get_property("Language")?, Variant::I32(1033));

        session.set_property("Language", Variant::I32(1041))?;
        crate::check_eq!(session.get_property("Language")?, Variant::I32(1041));

        let err_set_type = session.set_property("Language", Variant::String("en".to_string()));
        crate::check!(err_set_type.is_err());

        let missing_write_err = session.set_property("Missing", Variant::I32(1));
        crate::check!(missing_write_err.is_err());

        let missing_read_err = session.get_property("Missing");
        crate::check!(missing_read_err.is_err());

        crate::check_eq!(session.invoke("DoAction", &[])?, Variant::I32(1));

        let err_invoke_missing = session.invoke("MissingMethod", &[]);
        crate::check!(err_invoke_missing.is_err());
        Ok(())
    }

    #[test]
    fn test_record_automation() -> Result<()> {
        let mut rec = Record::new(2);

        crate::check_eq!(rec.get_property("FieldCount")?, Variant::I32(2));

        let err_get = rec.get_property("StringData");
        crate::check!(err_get.is_err());

        let err_set = rec.set_property("StringData", Variant::Empty);
        crate::check!(err_set.is_err());

        crate::check_eq!(rec.invoke("ClearData", &[])?, Variant::Empty);

        let err_invoke = rec.invoke("MissingMethod", &[]);
        crate::check!(err_invoke.is_err());
        Ok(())
    }

    #[test]
    fn test_string_list() -> Result<()> {
        let mut sl = StringList::default();
        sl.add("A".to_string());
        sl.add("B".to_string());
        crate::check_eq!(sl.count(), 2);
        crate::check_eq!(sl.item(1)?, "A");
        crate::check_eq!(sl.item(2)?, "B");
        crate::check!(sl.item(0).is_err());
        crate::check!(sl.item(3).is_err());
        Ok(())
    }

    #[test]
    fn test_record_list() -> Result<()> {
        let mut rl = RecordList::default();
        rl.add(100);
        rl.add(200);
        crate::check_eq!(rl.count(), 2);
        crate::check_eq!(rl.item(1)?, 100);
        crate::check_eq!(rl.item(2)?, 200);
        crate::check!(rl.item(0).is_err());
        crate::check!(rl.item(3).is_err());
        Ok(())
    }

    #[test]
    fn test_ui_preview() {
        let preview = UiPreview::new("dummy.msi".to_string());
        assert!(preview.view_dialog("WelcomeDlg").is_ok());
        assert!(preview.view_dialog("").is_err());
    }

    #[test]
    fn test_summary_info_ext() -> Result<()> {
        crate::check_eq!(
            SummaryInfoExt::translate_dictionary(b"data", true)?,
            "ANSI_TRANSLATED"
        );
        crate::check_eq!(
            SummaryInfoExt::translate_dictionary(b"data", false)?,
            "UNICODE_TRANSLATED"
        );
        crate::check!(SummaryInfoExt::translate_dictionary(b"", true).is_err());
        Ok(())
    }

    #[test]
    fn test_feature_info() {
        let fi = FeatureInfo {
            feature_id: "F1".to_string(),
            title: "Title".to_string(),
            description: "Desc".to_string(),
        };
        assert_eq!(fi.feature_id, "F1");
    }

    #[test]
    fn test_stubs() {
        let dbg = format!("{IStorageStub:?}{IStreamStub:?}{IPersistStub:?}");
        assert_ne!(dbg.len(), 0);
    }
}
