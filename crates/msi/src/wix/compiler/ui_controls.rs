//! UI `<Dialog>`, `<Control>`, `<TextStyle>`, `<UIRef>`, `<Publish>`, `<ControlCondition>`, `<Subscribe>`, `<Billboard>`, `<ProgressText>`, and `<Error>` compilers.

use super::Compiler;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::wix::wixobj::{IntermediateSection, IntermediateTable, Reference, Symbol};
use crate::wix::xml::XmlNode;
use std::collections::HashMap;

/// Converts plain text into a valid RTF 1.x document string for MSI `ScrollableText` controls.
///
/// If `text` already begins with `{\rtf`, it is returned unchanged.
///
/// # Arguments
///
/// * `text` - Plain text or existing RTF content.
///
/// # Returns
///
/// Valid RTF 1.x document string using Tahoma 8pt (`\fs16`).
#[must_use]
pub fn convert_text_to_rtf(text: &str) -> String {
    if text.trim_start().starts_with("{\\rtf") {
        return text.to_string();
    }
    let mut out = String::from(
        "{\\rtf1\\ansi\\ansicpg1252\\deff0\\nouicompat{\\fonttbl{\\f0\\fnil\\fcharset0 Tahoma;}}{\\colortbl ;\\red0\\green0\\blue0;}\\viewkind4\\uc1\\pard\\cf1\\f0\\fs16 ",
    );
    let mut utf16_buf = [0u16; 2];
    for c in text.chars() {
        match c {
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\\' => out.push_str("\\\\"),
            '\x0d' => {}
            '\x0a' => out.push_str("\\par "),
            c if c.is_ascii() => out.push(c),
            c => {
                for unit in c.encode_utf16(&mut utf16_buf) {
                    let signed = i16::from_ne_bytes(unit.to_ne_bytes());
                    out.push_str("\\u");
                    out.push_str(&signed.to_string());
                    out.push('?');
                }
            }
        }
    }
    out.push_str("\\par}");
    out
}

/// Compiles a `<Dialog>` element into `Dialog` table.
///
/// # Arguments
///
/// * `child` - `<Dialog>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `Dialog` row is emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_dialog(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let dlg_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "Dialog".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let width: i16 = child
        .attribute("Width")
        .and_then(|w| w.parse().ok())
        .unwrap_or(370);
    let height: i16 = child
        .attribute("Height")
        .and_then(|h| h.parse().ok())
        .unwrap_or(270);

    let mut first_ctrl = None;
    let mut fallback_first_ctrl = None;
    let mut default_ctrl = None;
    let mut cancel_ctrl = None;
    for c in &child.children {
        if c.tag == "Control" {
            if let Some(cid) = c.attribute("Id") {
                if fallback_first_ctrl.is_none() {
                    fallback_first_ctrl = Some(cid.to_string());
                }
                let ctype = c.attribute("Type").unwrap_or("PushButton");
                let tab_skip = c
                    .attribute("TabSkip")
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
                let hidden = c
                    .attribute("Hidden")
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
                let is_focusable = !tab_skip
                    && !hidden
                    && !matches!(
                        ctype,
                        "Text"
                            | "Line"
                            | "Bitmap"
                            | "Icon"
                            | "GroupBox"
                            | "ProgressBar"
                            | "Billboard"
                            | "VolumeCostList"
                    );
                if first_ctrl.is_none() && is_focusable {
                    first_ctrl = Some(cid.to_string());
                }
                if c.attribute("Default")
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
                {
                    default_ctrl = Some(cid.to_string());
                }
                if c.attribute("Cancel")
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
                {
                    cancel_ctrl = Some(cid.to_string());
                }
            }
        }
    }

    section.add_symbol(Symbol::new("Dialog", dlg_id));
    tables
        .entry("Dialog".to_string())
        .or_insert_with(|| IntermediateTable::new("Dialog"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(dlg_id.to_string()),
            FieldValue::Short(50),
            FieldValue::Short(50),
            FieldValue::Short(width),
            FieldValue::Short(height),
            FieldValue::Long(3),
            child
                .attribute("Title")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            FieldValue::String(
                first_ctrl
                    .or(fallback_first_ctrl)
                    .unwrap_or_else(|| "FirstControl".to_string()),
            ),
            default_ctrl.map_or(FieldValue::Null, FieldValue::String),
            cancel_ctrl.map_or(FieldValue::Null, FieldValue::String),
        ]));
    Ok(())
}

/// Compiles a `<Control>` element and its nested event/condition/radio-button children.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance used for relative `SourceFile` lookup.
/// * `child` - `<Control>` [`XmlNode`].
/// * `parent_id` - Enclosing dialog identifier, if any.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
///
/// # Returns
///
/// `Ok(())` when `Control` and child event/condition rows are emitted.
///
/// # Errors
///
/// Returns [`MsiError::WixCompiler`] if `Id` is missing.
pub(super) fn compile_control(
    compiler: &Compiler,
    child: &XmlNode,
    parent_id: Option<&str>,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) -> Result<()> {
    let ctrl_id = child.attribute("Id").ok_or_else(|| MsiError::WixCompiler {
        element: "Control".to_string(),
        message: "missing required 'Id' attribute".to_string(),
    })?;
    let ctrl_type = child.attribute("Type").unwrap_or("PushButton");
    let x: i16 = child
        .attribute("X")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let y: i16 = child
        .attribute("Y")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let w: i16 = child
        .attribute("Width")
        .and_then(|v| v.parse().ok())
        .unwrap_or(56);
    let h: i16 = child
        .attribute("Height")
        .and_then(|v| v.parse().ok())
        .unwrap_or(17);

    let resolved_text = resolve_control_text(compiler, child, ctrl_type);
    let dlg_name = parent_id.unwrap_or("DefaultDialog");
    section.add_symbol(Symbol::new("Control", format!("{dlg_name}.{ctrl_id}")));

    tables
        .entry("Control".to_string())
        .or_insert_with(|| IntermediateTable::new("Control"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(dlg_name.to_string()),
            FieldValue::String(ctrl_id.to_string()),
            FieldValue::String(ctrl_type.to_string()),
            FieldValue::Short(x),
            FieldValue::Short(y),
            FieldValue::Short(w),
            FieldValue::Short(h),
            FieldValue::Long(parse_control_attributes(child)),
            child
                .attribute("Property")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            resolved_text.map_or(FieldValue::Null, FieldValue::String),
            FieldValue::Null,
            FieldValue::Null,
        ]));

    compile_control_children(child, dlg_name, ctrl_id, w, section, tables);
    Ok(())
}

/// Resolves inline or external text/RTF content for a `<Control>` element.
///
/// # Arguments
///
/// * `compiler` - Active [`Compiler`] instance providing optional `source_dir`.
/// * `child` - `<Control>` [`XmlNode`].
/// * `ctrl_type` - Control type string (for example `"ScrollableText"` or `"Text"`).
///
/// # Returns
///
/// Resolved `Control.Text` string if configured; `None` otherwise.
fn resolve_control_text(compiler: &Compiler, child: &XmlNode, ctrl_type: &str) -> Option<String> {
    let mut resolved_text = child.attribute("Text").map(ToString::to_string);
    if resolved_text.is_none() {
        if let Some(text_sub) = child.children.iter().find(|c| c.tag == "Text") {
            if let Some(src) = text_sub.attribute("SourceFile") {
                let src_norm = src.replace('\\', "/");
                let candidate_content = compiler
                    .source_dir
                    .as_ref()
                    .and_then(|dir| std::fs::read_to_string(dir.join(&src_norm)).ok())
                    .or_else(|| std::fs::read_to_string(&src_norm).ok());
                if let Some(content) = candidate_content {
                    if std::path::Path::new(&src_norm)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("rtf"))
                    {
                        resolved_text = Some(content);
                    } else {
                        resolved_text = Some(convert_text_to_rtf(&content));
                    }
                } else if ctrl_type.eq_ignore_ascii_case("ScrollableText") {
                    resolved_text = Some(format!("!(bindpath.rtf:{src_norm})"));
                } else {
                    resolved_text = Some(src.to_string());
                }
            } else if !text_sub.text.is_empty() {
                if ctrl_type.eq_ignore_ascii_case("ScrollableText")
                    && !text_sub.text.trim_start().starts_with("{\x5crtf")
                    && !text_sub.text.trim_start().starts_with("!(wix.")
                {
                    resolved_text = Some(convert_text_to_rtf(&text_sub.text));
                } else {
                    resolved_text = Some(text_sub.text.clone());
                }
            }
        }
    } else if ctrl_type.eq_ignore_ascii_case("ScrollableText") {
        let attr_val = resolved_text.as_deref().unwrap_or("");
        let trimmed = attr_val.trim_start();
        if !trimmed.is_empty()
            && !trimmed.starts_with("{\x5crtf")
            && !trimmed.starts_with("!(wix.")
            && !trimmed.starts_with("!(bindpath.rtf:")
        {
            resolved_text = Some(convert_text_to_rtf(attr_val));
        }
    }
    resolved_text
}

/// Parses `Control.Attributes` bitflags for a `<Control>` element.
///
/// # Arguments
///
/// * `child` - `<Control>` [`XmlNode`].
///
/// # Returns
///
/// Combined `i32` bitmask for `Control.Attributes`.
fn parse_control_attributes(child: &XmlNode) -> i32 {
    let mut attributes: i32 = 3;
    if child
        .attribute("Hidden")
        .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
    {
        attributes &= !1;
    }
    if child
        .attribute("Disabled")
        .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
    {
        attributes &= !2;
    }
    for (attr, bit) in [
        ("Sunken", 0x0000_0004),
        ("Transparent", 0x0001_0000),
        ("RightAligned", 0x0000_0040),
        ("FormatSize", 0x0008_0000),
        ("HasBorder", 0x0100_0000),
        ("Multiline", 0x0001_0000),
        ("Password", 0x0020_0000),
        ("NoPrefix", 0x0002_0000),
        ("NoWrap", 0x0000_1000),
        ("FixedSize", 0x0010_0000),
        ("IconSize16", 0x0020_0000),
        ("IconSize32", 0x0040_0000),
    ] {
        if child
            .attribute(attr)
            .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
        {
            attributes |= bit;
        }
    }
    attributes
}

/// Compiles child elements (`Publish`, `Condition`, `Subscribe`, `RadioButtonGroup`, `RadioButton`) inside `<Control>`.
///
/// # Arguments
///
/// * `child` - `<Control>` [`XmlNode`].
/// * `dlg_name` - Enclosing dialog identifier.
/// * `ctrl_id` - Enclosing control identifier.
/// * `w` - Default control width inherited by radio buttons.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
fn compile_control_children(
    child: &XmlNode,
    dlg_name: &str,
    ctrl_id: &str,
    w: i16,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    for sub in &child.children {
        match sub.tag.as_str() {
            "Publish" | "ControlEvent" => {
                let event = sub.attribute("Property").map_or_else(
                    || sub.attribute("Event").unwrap_or("NewDialog").to_string(),
                    |target_prop| format!("[{target_prop}]"),
                );
                let arg = sub
                    .attribute("Argument")
                    .or_else(|| sub.attribute("Value"))
                    .unwrap_or("");
                let cond = sub
                    .attribute("Condition")
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .or_else(|| {
                        let trimmed = sub.text.trim();
                        (!trimmed.is_empty()).then(|| trimmed.to_string())
                    })
                    .unwrap_or_else(|| "1".to_string());
                let order: Option<i16> = sub.attribute("Order").and_then(|o| o.parse().ok());
                tables
                    .entry("ControlEvent".to_string())
                    .or_insert_with(|| IntermediateTable::new("ControlEvent"))
                    .push_record(Record::with_fields(vec![
                        FieldValue::String(dlg_name.to_string()),
                        FieldValue::String(ctrl_id.to_string()),
                        FieldValue::String(event),
                        FieldValue::String(arg.to_string()),
                        FieldValue::String(cond),
                        order.map_or(FieldValue::Short(1), FieldValue::Short),
                    ]));
            }
            "Condition" | "ControlCondition" => {
                let action = canonicalize_control_condition_action(
                    sub.attribute("Action").unwrap_or("Enable"),
                );
                let cond = sub
                    .attribute("Condition")
                    .unwrap_or(if sub.text.is_empty() { "1" } else { &sub.text });
                tables
                    .entry("ControlCondition".to_string())
                    .or_insert_with(|| IntermediateTable::new("ControlCondition"))
                    .push_record(Record::with_fields(vec![
                        FieldValue::String(dlg_name.to_string()),
                        FieldValue::String(ctrl_id.to_string()),
                        FieldValue::String(action.to_string()),
                        FieldValue::String(cond.to_string()),
                    ]));
            }
            "Subscribe" => {
                tables
                    .entry("EventMapping".to_string())
                    .or_insert_with(|| IntermediateTable::new("EventMapping"))
                    .push_record(Record::with_fields(vec![
                        FieldValue::String(dlg_name.to_string()),
                        FieldValue::String(ctrl_id.to_string()),
                        FieldValue::String(
                            sub.attribute("Event").unwrap_or("SetProgress").to_string(),
                        ),
                        FieldValue::String(
                            sub.attribute("Attribute").unwrap_or("Progress").to_string(),
                        ),
                    ]));
            }
            "RadioButtonGroup" => {
                let rbg_prop = sub
                    .attribute("Property")
                    .or_else(|| child.attribute("Property"))
                    .unwrap_or("");
                for (idx, rb) in sub
                    .children
                    .iter()
                    .filter(|c| c.tag == "RadioButton")
                    .enumerate()
                {
                    let order = i16::try_from(idx.saturating_add(1)).unwrap_or(1);
                    push_radio_button_record(rb, rbg_prop, order, w, section, tables);
                }
            }
            "RadioButton" => {
                let rbg_prop = child.attribute("Property").unwrap_or("");
                let order: i16 = sub
                    .attribute("Order")
                    .and_then(|o| o.parse().ok())
                    .unwrap_or(1);
                push_radio_button_record(sub, rbg_prop, order, w, section, tables);
            }
            _ => {}
        }
    }
}

/// Emits a `RadioButton` table record.
///
/// # Arguments
///
/// * `rb` - `<RadioButton>` [`XmlNode`].
/// * `rbg_prop` - Bound `RadioButton.Property` identifier.
/// * `order` - 1-based `Order` within the group.
/// * `default_w` - Fallback width when `Width` is omitted.
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
fn push_radio_button_record(
    rb: &XmlNode,
    rbg_prop: &str,
    order: i16,
    default_w: i16,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let val = rb.attribute("Value").unwrap_or("");
    let rx: i16 = rb.attribute("X").and_then(|v| v.parse().ok()).unwrap_or(0);
    let ry: i16 = rb.attribute("Y").and_then(|v| v.parse().ok()).unwrap_or(0);
    let rw: i16 = rb
        .attribute("Width")
        .and_then(|v| v.parse().ok())
        .unwrap_or(default_w);
    let rh: i16 = rb
        .attribute("Height")
        .and_then(|v| v.parse().ok())
        .unwrap_or(14);
    let rtext = rb.attribute("Text").unwrap_or(rb.text.as_str());

    section.add_symbol(Symbol::new("RadioButton", format!("{rbg_prop}.{val}")));
    tables
        .entry("RadioButton".to_string())
        .or_insert_with(|| IntermediateTable::new("RadioButton"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(rbg_prop.to_string()),
            FieldValue::Short(order),
            FieldValue::String(val.to_string()),
            FieldValue::Short(rx),
            FieldValue::Short(ry),
            FieldValue::Short(rw),
            FieldValue::Short(rh),
            FieldValue::String(rtext.to_string()),
            rb.attribute("Help")
                .map_or(FieldValue::Null, |h| FieldValue::String(h.to_string())),
        ]));
}

/// Compiles a `<TextStyle>` element into `TextStyle` table.
///
/// # Arguments
///
/// * `child` - `<TextStyle>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_text_style(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let style_id = child.attribute("Id").unwrap_or("DefaultStyle");
    let face = child.attribute("FaceName").unwrap_or("Tahoma");
    let size: i16 = child
        .attribute("Size")
        .and_then(|s| s.parse().ok())
        .unwrap_or(9);

    section.add_symbol(Symbol::new("TextStyle", style_id));
    tables
        .entry("TextStyle".to_string())
        .or_insert_with(|| IntermediateTable::new("TextStyle"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(style_id.to_string()),
            FieldValue::String(face.to_string()),
            FieldValue::Short(size),
            FieldValue::Null,
            FieldValue::Null,
        ]));
}

/// Compiles a `<UIRef>` element, recording a `UI` symbol reference.
///
/// # Arguments
///
/// * `child` - `<UIRef>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
pub(super) fn compile_ui_ref(child: &XmlNode, section: &mut IntermediateSection) {
    let id = child.attribute("Id").unwrap_or("WixUI_InstallDir");
    section.add_reference(Reference::new("UI", id));
}

/// Compiles a `WiX` v4 `<WixUI>` / `<ui:WixUI>` element, recording a `UI` reference and optional `InstallDirectory`.
///
/// # Arguments
///
/// * `child` - `<WixUI>` or `<ui:WixUI>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map receiving optional `WIXUI_INSTALLDIR` `Property` row.
pub(super) fn compile_wix_ui_element(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("WixUI_InstallDir");
    section.add_reference(Reference::new("UI", id));
    if let Some(inst_dir) = child
        .attribute("InstallDirectory")
        .filter(|s| !s.is_empty())
    {
        tables
            .entry("Property".to_string())
            .or_insert_with(|| IntermediateTable::new("Property"))
            .push_record(Record::with_fields(vec![
                FieldValue::String("WIXUI_INSTALLDIR".to_string()),
                FieldValue::String(inst_dir.to_string()),
            ]));
    }
}

/// Compiles a standalone `<ControlEvent>` or `<Publish>` element into `ControlEvent` table.
///
/// # Arguments
///
/// * `child` - `<ControlEvent>` or `<Publish>` [`XmlNode`].
/// * `parent_id` - Enclosing control identifier, if any.
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_control_event(
    child: &XmlNode,
    parent_id: Option<&str>,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let dialog = child.attribute("Dialog").unwrap_or("Dialog1");
    let control = parent_id
        .or_else(|| child.attribute("Control"))
        .unwrap_or("BtnNext");
    let event = child.attribute("Property").map_or_else(
        || child.attribute("Event").unwrap_or("NewDialog").to_string(),
        |target_prop| format!("[{target_prop}]"),
    );
    let arg = child
        .attribute("Argument")
        .or_else(|| child.attribute("Value"))
        .unwrap_or("");
    let cond = child
        .attribute("Condition")
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            let trimmed = child.text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
        .unwrap_or_else(|| "1".to_string());
    let order: Option<i16> = child.attribute("Order").and_then(|o| o.parse().ok());

    tables
        .entry("ControlEvent".to_string())
        .or_insert_with(|| IntermediateTable::new("ControlEvent"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(dialog.to_string()),
            FieldValue::String(control.to_string()),
            FieldValue::String(event),
            FieldValue::String(arg.to_string()),
            FieldValue::String(cond),
            order.map_or(FieldValue::Short(1), FieldValue::Short),
        ]));
}

/// Normalizes a `ControlCondition.Action` string to MSI `PascalCase` (`Disable`, `Enable`, `Hide`, `Show`, `Default`).
///
/// # Arguments
///
/// * `raw` - Authored `Action` attribute value.
///
/// # Returns
///
/// Canonical `PascalCase` action literal.
pub(super) fn canonicalize_control_condition_action(raw: &str) -> &'static str {
    if raw.eq_ignore_ascii_case("disable") {
        "Disable"
    } else if raw.eq_ignore_ascii_case("hide") {
        "Hide"
    } else if raw.eq_ignore_ascii_case("show") {
        "Show"
    } else if raw.eq_ignore_ascii_case("default") {
        "Default"
    } else {
        "Enable"
    }
}

/// Compiles a standalone `<ControlCondition>` element into `ControlCondition` table.
///
/// # Arguments
///
/// * `child` - `<ControlCondition>` [`XmlNode`].
/// * `parent_id` - Enclosing control identifier, if any.
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_control_condition(
    child: &XmlNode,
    parent_id: Option<&str>,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let dialog = child.attribute("Dialog").unwrap_or("Dialog1");
    let control = parent_id
        .or_else(|| child.attribute("Control"))
        .unwrap_or("Control1");
    let action =
        canonicalize_control_condition_action(child.attribute("Action").unwrap_or("Enable"));
    let cond = child
        .attribute("Condition")
        .unwrap_or(if child.text.is_empty() {
            "1"
        } else {
            &child.text
        });

    tables
        .entry("ControlCondition".to_string())
        .or_insert_with(|| IntermediateTable::new("ControlCondition"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(dialog.to_string()),
            FieldValue::String(control.to_string()),
            FieldValue::String(action.to_string()),
            FieldValue::String(cond.to_string()),
        ]));
}

/// Compiles a standalone `<Subscribe>` element into `EventMapping` table.
///
/// # Arguments
///
/// * `child` - `<Subscribe>` [`XmlNode`].
/// * `parent_id` - Enclosing control identifier, if any.
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_subscribe(
    child: &XmlNode,
    parent_id: Option<&str>,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let dialog = child.attribute("Dialog").unwrap_or("Dialog1");
    let control = parent_id
        .or_else(|| child.attribute("Control"))
        .unwrap_or("Control1");
    tables
        .entry("EventMapping".to_string())
        .or_insert_with(|| IntermediateTable::new("EventMapping"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(dialog.to_string()),
            FieldValue::String(control.to_string()),
            FieldValue::String(
                child
                    .attribute("Event")
                    .unwrap_or("SetProgress")
                    .to_string(),
            ),
            FieldValue::String(
                child
                    .attribute("Attribute")
                    .unwrap_or("Progress")
                    .to_string(),
            ),
        ]));
}

/// Compiles `<Billboard>` and `<BillboardControl>` elements into `Billboard` table.
///
/// # Arguments
///
/// * `child` - `<Billboard>` [`XmlNode`].
/// * `section` - Active [`IntermediateSection`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_billboard(
    child: &XmlNode,
    section: &mut IntermediateSection,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let id = child.attribute("Id").unwrap_or("BB1");
    let ordering: Option<i16> = child.attribute("Ordering").and_then(|o| o.parse().ok());
    section.add_symbol(Symbol::new("Billboard", id));
    tables
        .entry("Billboard".to_string())
        .or_insert_with(|| IntermediateTable::new("Billboard"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(id.to_string()),
            FieldValue::String(child.attribute("Feature").unwrap_or("Main").to_string()),
            FieldValue::String(
                child
                    .attribute("Action")
                    .unwrap_or("InstallFiles")
                    .to_string(),
            ),
            ordering.map_or(FieldValue::Null, FieldValue::Short),
        ]));
}

/// Compiles a `<ProgressText>` element into `ActionText` table.
///
/// # Arguments
///
/// * `child` - `<ProgressText>` [`XmlNode`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_progress_text(
    child: &XmlNode,
    tables: &mut HashMap<String, IntermediateTable>,
) {
    let action = child.attribute("Action").unwrap_or("InstallFiles");
    let desc = if child.text.is_empty() {
        action.to_string()
    } else {
        child.text.clone()
    };
    tables
        .entry("ActionText".to_string())
        .or_insert_with(|| IntermediateTable::new("ActionText"))
        .push_record(Record::with_fields(vec![
            FieldValue::String(action.to_string()),
            FieldValue::String(desc),
            child
                .attribute("Template")
                .map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
        ]));
}

/// Compiles an `<Error>` element into `Error` table.
///
/// # Arguments
///
/// * `child` - `<Error>` [`XmlNode`].
/// * `tables` - Mutable intermediate table map.
pub(super) fn compile_error(child: &XmlNode, tables: &mut HashMap<String, IntermediateTable>) {
    let id: i16 = child
        .attribute("Id")
        .and_then(|i| i.parse().ok())
        .unwrap_or(1001);
    let message = child
        .attribute("Message")
        .unwrap_or(if child.text.is_empty() {
            "Error occurred"
        } else {
            &child.text
        });
    tables
        .entry("Error".to_string())
        .or_insert_with(|| IntermediateTable::new("Error"))
        .push_record(Record::with_fields(vec![
            FieldValue::Short(id),
            FieldValue::String(message.to_string()),
        ]));
}
