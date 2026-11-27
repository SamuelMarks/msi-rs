//! Headless MSI UI State Machine Engine (`msi-ui-core`).
//!
//! Grounded directly in official Windows Installer UI specifications:
//! - Pure, headless state machine managing:
//!   - Dialog navigation (history stack, active dialog, modal spawn dialog stack).
//!   - Dynamic property binding and formatted text resolution.
//!   - `ControlCondition` evaluation automatically updating control visibility and enabled state.
//!   - Control event dispatching handling clicks, text changes, selections, tree state toggles.
//!   - Deterministic frame simulation testable in headless CI environments.

use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::execution::custom_action::{CustomActionDefinition, CustomActionExecutor};
use crate::execution::properties::EvaluationContext;
use crate::ui::controls::{ControlDefinition, ControlRuntimeState, ControlType};
use crate::ui::events::{
    ControlCondition, ControlConditionAction, ControlEvent, ControlEventType, DialogReturnCode,
    EventMapping,
};
use crate::ui::layout::{DluRect, FontMetrics, PixelRect};
use crate::wix::linker::LinkedDatabase;
use std::collections::HashMap;

/// Dialog attribute flag: Dialog is visible (`0x0001`).
pub const DIALOG_ATTR_VISIBLE: u32 = 0x0001;

/// Dialog attribute flag: Dialog is modal (`0x0002`).
pub const DIALOG_ATTR_MODAL: u32 = 0x0002;

/// Dialog attribute flag: Dialog displays minimize button (`0x0004`).
pub const DIALOG_ATTR_MINIMIZE: u32 = 0x0004;

/// Dialog attribute flag: Tracks disk space on selection changes (`0x0100`).
pub const DIALOG_ATTR_TRACK_DISK_SPACE: u32 = 0x0100;

/// Static definition of an MSI Dialog loaded from the `Dialog` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogDefinition {
    /// Dialog identifier name.
    pub name: String,
    /// Horizontal centering percentage (0 for absolute, 50 for center).
    pub h_centering: i16,
    /// Vertical centering percentage.
    pub v_centering: i16,
    /// Width in dialog units.
    pub width: i16,
    /// Height in dialog units.
    pub height: i16,
    /// Dialog attribute flags bitmask.
    pub attributes: u32,
    /// Optional dialog title text.
    pub title: Option<String>,
    /// First control in tab order receiving initial keyboard focus.
    pub control_first: String,
    /// Optional default push button control name.
    pub control_default: Option<String>,
    /// Optional cancel button control name triggered by Escape key.
    pub control_cancel: Option<String>,
}

impl DialogDefinition {
    /// Returns the dialog bounding rect in dialog units (DLUs).
    ///
    /// # Returns
    ///
    /// Origin-anchored [`DluRect`] `(0, 0, width, height)` for this dialog.
    #[must_use]
    pub const fn rect(&self) -> DluRect {
        DluRect::new(0, 0, self.width, self.height)
    }

    /// Computes pixel bounds centered in a target container window.
    ///
    /// # Arguments
    ///
    /// * `container_width` - Container width in pixels.
    /// * `container_height` - Container height in pixels.
    /// * `metrics` - Font metrics used for conversion.
    ///
    /// # Returns
    ///
    /// Centered [`PixelRect`].
    #[must_use]
    pub fn pixel_bounds(
        &self,
        container_width: i32,
        container_height: i32,
        metrics: &FontMetrics,
    ) -> PixelRect {
        self.rect().to_pixel_rect(metrics).apply_centering(
            container_width,
            container_height,
            self.h_centering,
            self.v_centering,
        )
    }

    /// Returns true if dialog has modal attribute set.
    ///
    /// # Returns
    ///
    /// `true` when `DIALOG_ATTR_MODAL` is set on this dialog.
    #[must_use]
    pub const fn is_modal(&self) -> bool {
        self.attributes & DIALOG_ATTR_MODAL != 0
    }
}

/// Headless MSI UI Engine managing active dialogs, control states, and event dispatching.
#[derive(Debug, Clone)]
pub struct UiEngine {
    /// Registered dialog definitions by dialog name.
    dialogs: HashMap<String, DialogDefinition>,
    /// Registered control definitions grouped by dialog name.
    controls: HashMap<String, Vec<ControlDefinition>>,
    /// Active runtime state for all controls, keyed by `(dialog_name, control_name)`.
    control_states: HashMap<(String, String), ControlRuntimeState>,
    /// Registered control conditions.
    conditions: Vec<ControlCondition>,
    /// Registered control event handlers.
    events: Vec<ControlEvent>,
    /// Registered event mappings.
    event_mappings: Vec<EventMapping>,
    /// Active property evaluation context.
    context: EvaluationContext,
    /// Initial property snapshot for `Reset` events.
    initial_properties: HashMap<String, String>,
    /// Name of currently active dialog.
    active_dialog: Option<String>,
    /// Dialog navigation history stack (for Back button navigation).
    history_stack: Vec<String>,
    /// Modal dialog stack (for `SpawnDialog`).
    modal_stack: Vec<String>,
    /// Active modal wait dialog if any.
    wait_dialog: Option<String>,
    /// Log of executed actions.
    action_log: Vec<String>,
    /// Registered custom actions by action name.
    custom_actions: HashMap<String, CustomActionDefinition>,
    /// Coordinator for synchronous custom action execution during the UI phase.
    custom_action_executor: Option<CustomActionExecutor>,
}

impl UiEngine {
    /// Creates a new empty [`UiEngine`] with an evaluation context.
    ///
    /// # Arguments
    ///
    /// * `context` - Initial execution property context.
    ///
    /// # Returns
    ///
    /// A new [`UiEngine`].
    #[must_use]
    pub fn new(context: EvaluationContext) -> Self {
        let mut initial_props = HashMap::new();
        // Capture initial public/private properties
        for (k, v) in context.properties() {
            initial_props.insert(k.clone(), v.clone());
        }

        Self {
            dialogs: HashMap::new(),
            controls: HashMap::new(),
            control_states: HashMap::new(),
            conditions: Vec::new(),
            events: Vec::new(),
            event_mappings: Vec::new(),
            context,
            initial_properties: initial_props,
            active_dialog: None,
            history_stack: Vec::new(),
            modal_stack: Vec::new(),
            wait_dialog: None,
            action_log: Vec::new(),
            custom_actions: HashMap::new(),
            custom_action_executor: None,
        }
    }

    /// Registers a dialog definition.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Name or definition of the UI dialog.
    pub fn add_dialog(&mut self, dialog: DialogDefinition) {
        self.dialogs.insert(dialog.name.clone(), dialog);
    }

    /// Registers a control definition and initializes its runtime state.
    ///
    /// # Arguments
    ///
    /// * `def` - [`ControlDefinition`] to register under its enclosing dialog.
    pub fn add_control(&mut self, def: ControlDefinition) {
        let state = ControlRuntimeState::from_definition(&def);
        let key = (def.dialog().to_string(), def.control().to_string());
        self.control_states.insert(key, state);
        self.controls
            .entry(def.dialog().to_string())
            .or_default()
            .push(def);
    }

    /// Registers a control condition.
    ///
    /// # Arguments
    ///
    /// * `condition` - Dynamic [`ControlCondition`] rule governing control state transitions.
    pub fn add_condition(&mut self, condition: ControlCondition) {
        self.conditions.push(condition);
    }

    /// Registers a control event trigger.
    ///
    /// # Arguments
    ///
    /// * `event` - UI or service control event.
    pub fn add_event(&mut self, event: ControlEvent) {
        self.events.push(event);
    }

    /// Registers an event mapping.
    ///
    /// # Arguments
    ///
    /// * `mapping` - [`EventMapping`] subscription routing action data/text updates to a control attribute.
    pub fn add_event_mapping(&mut self, mapping: EventMapping) {
        self.event_mappings.push(mapping);
    }

    /// Returns the currently active dialog definition, if any.
    ///
    /// # Returns
    ///
    /// `Some(&DialogDefinition)` if found, or `None` if absent.
    #[must_use]
    pub fn active_dialog(&self) -> Option<&DialogDefinition> {
        self.active_dialog
            .as_ref()
            .and_then(|name| self.dialogs.get(name))
    }

    /// Sets the active dialog by name, updating control conditions and formatting text.
    ///
    /// # Arguments
    ///
    /// * `dialog_name` - Target dialog name.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::UiError`] if dialog is not registered.
    ///
    /// # Returns
    ///
    /// `Ok(())` once `dialog_name` is active and its initial control conditions are evaluated.
    pub fn set_active_dialog(&mut self, dialog_name: &str) -> Result<()> {
        if !self.dialogs.contains_key(dialog_name) {
            return Err(MsiError::UiError {
                dialog: dialog_name.to_string(),
                control: String::new(),
                reason: format!("Dialog '{dialog_name}' not found"),
            });
        }

        self.active_dialog = Some(dialog_name.to_string());
        self.evaluate_conditions_and_formatting()?;
        Ok(())
    }

    /// Returns a reference to the active property evaluation context.
    ///
    /// # Returns
    ///
    /// Immutable reference to the session [`EvaluationContext`].
    #[must_use]
    pub const fn context(&self) -> &EvaluationContext {
        &self.context
    }

    /// Returns a mutable reference to the property evaluation context.
    ///
    /// # Returns
    ///
    /// Mutable reference to the session [`EvaluationContext`].
    pub const fn context_mut(&mut self) -> &mut EvaluationContext {
        &mut self.context
    }

    /// Returns runtime state of a control if present.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Name or definition of the UI dialog.
    /// * `control` - UI control definition or identifier.
    ///
    /// # Returns
    ///
    /// `Some(&ControlRuntimeState)` if found, or `None` if absent.
    #[must_use]
    pub fn get_control_state(&self, dialog: &str, control: &str) -> Option<&ControlRuntimeState> {
        self.control_states
            .get(&(dialog.to_string(), control.to_string()))
    }

    /// Returns a mutable reference to the runtime state of a control.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Name or definition of the UI dialog.
    /// * `control` - UI control definition or identifier.
    ///
    /// # Returns
    ///
    /// `Some(&mut ControlRuntimeState)` if found, or `None` if absent.
    pub fn get_control_state_mut(
        &mut self,
        dialog: &str,
        control: &str,
    ) -> Option<&mut ControlRuntimeState> {
        self.control_states
            .get_mut(&(dialog.to_string(), control.to_string()))
    }

    /// Clears cached control runtime states, resetting to definition defaults.
    pub fn clear_control_states(&mut self) {
        self.control_states.clear();
    }

    /// Returns the list of control definitions for a dialog.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Name or definition of the UI dialog.
    ///
    /// # Returns
    ///
    /// Slice of [`ControlDefinition`] entries registered for `dialog` (empty if unregistered).
    #[must_use]
    pub fn get_dialog_controls(&self, dialog: &str) -> &[ControlDefinition] {
        self.controls.get(dialog).map_or(&[], Vec::as_slice)
    }

    /// Evaluates all dynamic [`ControlCondition`] records and updates control text formatting.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if condition syntax is invalid.
    ///
    /// # Returns
    ///
    /// `Ok(())` once formatted labels and `ControlCondition` states are synchronized.
    pub fn evaluate_conditions_and_formatting(&mut self) -> Result<()> {
        let Some(active_dlg) = self.active_dialog.clone() else {
            return Ok(());
        };

        // Update control formatted texts and bound values
        if let Some(defs) = self.controls.get(&active_dlg).cloned() {
            for def in defs {
                let key = (active_dlg.clone(), def.control().to_string());
                if let Some(state) = self.control_states.get_mut(&key) {
                    if let Some(val) = def
                        .property_name()
                        .and_then(|p| self.context.get_property(p))
                    {
                        state.bound_value = Some(val.to_string());
                        if def.control_type() == ControlType::Edit {
                            state.current_text = val.to_string();
                        }
                    }
                    if def.control_type() != ControlType::Edit || def.property_name().is_none() {
                        if let Some(tmpl) = def.text_template() {
                            state.current_text = self.context.format_string(tmpl)?;
                        }
                    }
                }
            }
        }

        // Evaluate ControlConditions
        for cond in &self.conditions {
            if cond.dialog == active_dlg {
                let satisfied = self.context.evaluate_condition(&cond.condition)?;
                if satisfied {
                    let key = (cond.dialog.clone(), cond.control.clone());
                    if let Some(state) = self.control_states.get_mut(&key) {
                        match cond.action {
                            ControlConditionAction::Default => state.is_default = true,
                            ControlConditionAction::Enable => state.is_enabled = true,
                            ControlConditionAction::Disable => state.is_enabled = false,
                            ControlConditionAction::Hide => state.is_visible = false,
                            ControlConditionAction::Show => state.is_visible = true,
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Simulates user clicking a control, triggering subscribed [`ControlEvent`] records.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Dialog name.
    /// * `control` - Triggered control name.
    ///
    /// # Returns
    ///
    /// `Some(DialogReturnCode)` if dialog loop terminates, or `None` if interaction continues.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if event execution encounters an error.
    pub fn click_control(
        &mut self,
        dialog: &str,
        control: &str,
    ) -> Result<Option<DialogReturnCode>> {
        let mut matching_events: Vec<ControlEvent> = self
            .events
            .iter()
            .filter(|e| e.dialog() == dialog && e.control() == control)
            .cloned()
            .collect();

        matching_events.sort_by_key(ControlEvent::ordering);

        for event in matching_events {
            if !event.is_satisfied(&self.context)? {
                continue;
            }

            match event.event_type() {
                ControlEventType::EndDialog(code) => {
                    if let Some(modal_parent) = self.modal_stack.pop() {
                        self.active_dialog = Some(modal_parent);
                        self.evaluate_conditions_and_formatting()?;
                    } else {
                        return Ok(Some(*code));
                    }
                }
                ControlEventType::NewDialog(target) => {
                    if let Some(current) = self.active_dialog.take() {
                        self.history_stack.push(current);
                    }
                    self.set_active_dialog(target)?;
                }
                ControlEventType::SpawnDialog(target) => {
                    if let Some(current) = self.active_dialog.clone() {
                        self.modal_stack.push(current);
                    }
                    self.set_active_dialog(target)?;
                }
                ControlEventType::SpawnWaitDialog(target) => {
                    self.wait_dialog = Some(target.clone());
                    self.action_log.push(format!("SpawnWaitDialog({target})"));
                }
                ControlEventType::SetProperty { property, value } => {
                    let formatted_val = self.context.format_string(value)?;
                    self.context.set_property(property, formatted_val);
                    self.evaluate_conditions_and_formatting()?;
                }
                ControlEventType::Reset => {
                    // Revert to initial properties
                    for (k, v) in &self.initial_properties {
                        self.context.set_property(k, v);
                    }
                    self.evaluate_conditions_and_formatting()?;
                }
                ControlEventType::DoAction(action) => {
                    self.action_log.push(format!("DoAction({action})"));
                    if let Some(ca_def) = self.custom_actions.get(action).cloned() {
                        if let Some(ref mut executor) = self.custom_action_executor {
                            executor.execute(&ca_def, &mut self.context)?;
                            self.evaluate_conditions_and_formatting()?;
                        }
                    }
                }
                ControlEventType::SetTargetPath(path) => {
                    self.action_log.push(format!("SetTargetPath({path})"));
                    // Stubs path evaluation updates
                    let current = self
                        .context
                        .get_property(path)
                        .unwrap_or_default()
                        .to_string();
                    self.context.set_property(path, current);
                    self.evaluate_conditions_and_formatting()?;
                }
            }
        }

        Ok(None)
    }

    /// Registers a custom action definition for execution during control events (`DoAction`).
    ///
    /// # Arguments
    ///
    /// * `action` - Custom action definition.
    pub fn add_custom_action(&mut self, action: CustomActionDefinition) {
        self.custom_actions
            .insert(action.name().to_string(), action);
    }

    /// Configures the custom action executor for synchronous action execution.
    ///
    /// # Arguments
    ///
    /// * `executor` - Configured [`CustomActionExecutor`].
    pub fn set_custom_action_executor(&mut self, executor: CustomActionExecutor) {
        self.custom_action_executor = Some(executor);
    }

    /// Returns a reference to the active custom action executor, if configured.
    ///
    /// # Returns
    ///
    /// Optional reference to [`CustomActionExecutor`].
    #[must_use]
    pub const fn custom_action_executor(&self) -> Option<&CustomActionExecutor> {
        self.custom_action_executor.as_ref()
    }

    /// Returns a mutable reference to the active custom action executor, if configured.
    ///
    /// # Returns
    ///
    /// Optional mutable reference to [`CustomActionExecutor`].
    pub const fn custom_action_executor_mut(&mut self) -> Option<&mut CustomActionExecutor> {
        self.custom_action_executor.as_mut()
    }

    /// Updates a control's runtime value and synchronizes its bound MSI property.
    ///
    /// Immediately triggers dynamic [`ControlCondition`] re-evaluation.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Enclosing dialog name.
    /// * `control` - Target control identifier name.
    /// * `value` - Updated text or property value.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if property condition evaluation fails.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the control state, bound MSI property, and dependent conditions are updated.
    pub fn update_control_value(&mut self, dialog: &str, control: &str, value: &str) -> Result<()> {
        let key = (dialog.to_string(), control.to_string());
        if let Some(state) = self.control_states.get_mut(&key) {
            state.bound_value = Some(value.to_string());
            state.current_text = value.to_string();
        }

        let bound_prop = self
            .controls
            .get(dialog)
            .and_then(|defs| defs.iter().find(|d| d.control() == control))
            .and_then(ControlDefinition::property_name)
            .map(ToString::to_string);

        if let Some(prop) = bound_prop {
            self.context.set_property(&prop, value);
        }

        self.evaluate_conditions_and_formatting()?;
        Ok(())
    }

    /// Toggles a checkbox control between `"1"` and `"0"`, updating its bound property.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Enclosing dialog name.
    /// * `control` - Checkbox control identifier name.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if condition evaluation fails.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the checkbox state is inverted and bound conditions are re-evaluated.
    pub fn toggle_checkbox(&mut self, dialog: &str, control: &str) -> Result<()> {
        let key = (dialog.to_string(), control.to_string());
        let cur_val = self
            .control_states
            .get(&key)
            .and_then(|s| s.bound_value.as_deref())
            .unwrap_or("0");
        let next_val = if cur_val == "1" { "0" } else { "1" };
        self.update_control_value(dialog, control, next_val)
    }

    /// Selects an option within a radio button group, updating the group property identifier.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Enclosing dialog name.
    /// * `control` - Radio button group control identifier.
    /// * `value` - Selected option value string.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if condition evaluation fails.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the radio group property is set to `value` and conditions are updated.
    pub fn select_radio_button(&mut self, dialog: &str, control: &str, value: &str) -> Result<()> {
        self.update_control_value(dialog, control, value)
    }

    /// Loads dialog definitions, controls, events, conditions, and actions directly from a [`LinkedDatabase`].
    ///
    /// # Arguments
    ///
    /// * `db` - Compiled or linked MSI database.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if loading or initial condition formatting fails.
    pub fn load_from_database(&mut self, db: &LinkedDatabase) -> Result<()> {
        for rec in db.get_records("Property") {
            if let (Some(FieldValue::String(k)), Some(FieldValue::String(v))) =
                (rec.get(0), rec.get(1))
            {
                if self.context.get_property(k).is_none() {
                    self.context.set_property(k.clone(), v.clone());
                }
            }
        }

        self.load_dialogs_from_db(db);
        self.load_controls_from_db(db);
        self.load_events_and_conditions_from_db(db);
        self.load_custom_actions_from_db(db);
        self.populate_features_from_database(db);

        if let Some(dlg_name) = self.resolve_initial_dialog_name(db) {
            self.set_active_dialog(&dlg_name)?;
        }

        Ok(())
    }

    /// Loads all `Dialog` rows from `db` into `self.dialogs`.
    ///
    /// # Arguments
    ///
    /// * `db` - Source MSI database.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Bounded binary format or domain value fits within target integer width; Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
    )]
    fn load_dialogs_from_db(&mut self, db: &LinkedDatabase) {
        let field_i16 = |rec: &Record, idx: usize, default: i16| match rec.get(idx) {
            Some(FieldValue::Short(v)) => *v,
            Some(FieldValue::Long(v)) => *v as i16,
            _ => default,
        };
        for rec in db.get_records("Dialog") {
            let Some(FieldValue::String(name)) = rec.get(0) else {
                continue;
            };
            let attributes = match rec.get(5) {
                Some(FieldValue::Long(v)) => *v as u32,
                Some(FieldValue::Short(v)) => *v as u32,
                _ => 3,
            };
            let opt_str = |idx: usize| match rec.get(idx) {
                Some(FieldValue::String(s)) => Some(s.clone()),
                _ => None,
            };
            self.add_dialog(DialogDefinition {
                name: name.clone(),
                h_centering: field_i16(rec, 1, 50),
                v_centering: field_i16(rec, 2, 50),
                width: field_i16(rec, 3, 370),
                height: field_i16(rec, 4, 270),
                attributes,
                title: opt_str(6),
                control_first: opt_str(7).unwrap_or_default(),
                control_default: opt_str(8),
                control_cancel: opt_str(9),
            });
        }
    }

    /// Loads all `Control` rows from `db` into `self.controls`.
    ///
    /// # Arguments
    ///
    /// * `db` - Source MSI database.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::many_single_char_names,
        reason = "Bounded binary format or domain value fits within target integer width; Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned; Cryptographic, geometric, or codec state variables follow standard specification notation"
    )]
    fn load_controls_from_db(&mut self, db: &LinkedDatabase) {
        let field_i16 = |rec: &Record, idx: usize, default: i16| match rec.get(idx) {
            Some(FieldValue::Short(v)) => *v,
            Some(FieldValue::Long(v)) => *v as i16,
            _ => default,
        };
        for rec in db.get_records("Control") {
            let (Some(FieldValue::String(dialog)), Some(FieldValue::String(control))) =
                (rec.get(0), rec.get(1))
            else {
                continue;
            };
            let ctype_str = match rec.get(2) {
                Some(FieldValue::String(s)) => s.as_str(),
                _ => "PushButton",
            };
            let control_type = ControlType::from_name(ctype_str).unwrap_or(ControlType::PushButton);
            let rect = DluRect::new(
                field_i16(rec, 3, 0),
                field_i16(rec, 4, 0),
                field_i16(rec, 5, 56),
                field_i16(rec, 6, 17),
            );
            let attributes = match rec.get(7) {
                Some(FieldValue::Long(v)) => *v as u32,
                Some(FieldValue::Short(v)) => *v as u32,
                _ => 3,
            };
            let mut def = ControlDefinition::new(dialog, control, control_type, rect, attributes);
            if let Some(FieldValue::String(p)) = rec.get(8) {
                def = def.property(p.clone());
            }
            if let Some(FieldValue::String(t)) = rec.get(9) {
                def = def.text(t.clone());
            }
            if let Some(FieldValue::String(n)) = rec.get(10) {
                def = def.control_next(n.clone());
            }
            if let Some(FieldValue::String(hp)) = rec.get(11) {
                def = def.help(hp.clone());
            }
            self.add_control(def);
        }
    }

    /// Loads `ControlCondition`, `ControlEvent`, and `EventMapping` rows from `db`.
    ///
    /// # Arguments
    ///
    /// * `db` - Source MSI database.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    fn load_events_and_conditions_from_db(&mut self, db: &LinkedDatabase) {
        for rec in db.get_records("ControlCondition") {
            let (
                Some(FieldValue::String(dialog)),
                Some(FieldValue::String(control)),
                Some(FieldValue::String(action_str)),
                Some(FieldValue::String(condition)),
            ) = (rec.get(0), rec.get(1), rec.get(2), rec.get(3))
            else {
                continue;
            };
            if let Ok(action) = ControlConditionAction::from_action(action_str) {
                self.add_condition(ControlCondition {
                    dialog: dialog.clone(),
                    control: control.clone(),
                    action,
                    condition: condition.clone(),
                });
            }
        }

        for rec in db.get_records("ControlEvent") {
            let (
                Some(FieldValue::String(dialog)),
                Some(FieldValue::String(control)),
                Some(FieldValue::String(event_name)),
                Some(FieldValue::String(arg)),
            ) = (rec.get(0), rec.get(1), rec.get(2), rec.get(3))
            else {
                continue;
            };
            let cond = match rec.get(4) {
                Some(FieldValue::String(s)) if !s.is_empty() => Some(s.clone()),
                _ => None,
            };
            let order = match rec.get(5) {
                Some(FieldValue::Short(v)) => *v,
                Some(FieldValue::Long(v)) => *v as i16,
                _ => 1,
            };
            if let Ok(event_type) = ControlEventType::parse(event_name, arg) {
                self.add_event(ControlEvent::new(dialog, control, event_type, cond, order));
            }
        }

        for rec in db.get_records("EventMapping") {
            let (
                Some(FieldValue::String(dialog)),
                Some(FieldValue::String(control)),
                Some(FieldValue::String(event)),
                Some(FieldValue::String(attr)),
            ) = (rec.get(0), rec.get(1), rec.get(2), rec.get(3))
            else {
                continue;
            };
            self.add_event_mapping(EventMapping {
                dialog: dialog.clone(),
                control: control.clone(),
                event: event.clone(),
                attribute: attr.clone(),
            });
        }
    }

    /// Loads `Binary` payloads and `CustomAction` definitions from `db`.
    ///
    /// # Arguments
    ///
    /// * `db` - Source MSI database.
    #[allow(
        clippy::cast_sign_loss,
        reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
    )]
    fn load_custom_actions_from_db(&mut self, db: &LinkedDatabase) {
        let mut executor = self.custom_action_executor.take().unwrap_or_default();
        for b in db.get_records("Binary") {
            if let Some(FieldValue::String(b_name)) = b.get(0) {
                let b_data = match b.get(1) {
                    Some(FieldValue::String(s)) => s.as_bytes().to_vec(),
                    _ => Vec::new(),
                };
                executor.add_binary(b_name.clone(), b_data);
            }
        }
        for rec in db.get_records("CustomAction") {
            let (
                Some(FieldValue::String(name)),
                Some(FieldValue::String(source)),
                Some(FieldValue::String(target)),
            ) = (rec.get(0), rec.get(2), rec.get(3))
            else {
                continue;
            };
            let raw_type = match rec.get(1) {
                Some(FieldValue::Long(v)) => *v as u32,
                Some(FieldValue::Short(v)) => *v as u32,
                _ => 0,
            };
            if let Ok(ca_def) = CustomActionDefinition::parse(name, raw_type, source, target) {
                self.add_custom_action(ca_def);
            }
        }
        self.custom_action_executor = Some(executor);
    }

    /// Determines the initial active dialog from `InstallUISequence` or standard `WelcomeDlg` fallbacks.
    ///
    /// # Arguments
    ///
    /// * `db` - Source MSI database.
    ///
    /// # Returns
    ///
    /// Initial dialog name if at least one dialog exists in `self.dialogs`.
    fn resolve_initial_dialog_name(&self, db: &LinkedDatabase) -> Option<String> {
        let mut initial_dialog = None;
        let mut min_seq = i32::MAX;
        for rec in db.get_records("InstallUISequence") {
            if let (Some(FieldValue::String(action)), Some(FieldValue::Short(seq))) =
                (rec.get(0), rec.get(2))
            {
                if self.dialogs.contains_key(action) && i32::from(*seq) < min_seq {
                    min_seq = i32::from(*seq);
                    initial_dialog = Some(action.clone());
                }
            }
        }

        if initial_dialog.is_none() {
            if self.dialogs.contains_key("WelcomeDlg") {
                initial_dialog = Some("WelcomeDlg".to_string());
            } else if self.dialogs.contains_key("Welcome") {
                initial_dialog = Some("Welcome".to_string());
            } else {
                initial_dialog = self.dialogs.keys().next().cloned();
            }
        }
        initial_dialog
    }

    /// Computes cumulative byte sizes per `Feature` from `File` and `FeatureComponents` tables.
    ///
    /// # Arguments
    ///
    /// * `db` - Linked MSI database.
    ///
    /// # Returns
    ///
    /// Map of `Feature` ID to cumulative byte size.
    #[allow(
        clippy::cast_sign_loss,
        reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
    )]
    fn compute_feature_sizes(db: &LinkedDatabase) -> HashMap<String, u64> {
        let mut comp_sizes: HashMap<String, u64> = HashMap::new();
        for rec in db.get_records("File") {
            let Some(FieldValue::String(comp_id)) = rec.get(1) else {
                continue;
            };
            let f_size = match rec.get(3) {
                Some(FieldValue::Long(v)) if *v > 0 => *v as u64,
                Some(FieldValue::Short(v)) if *v > 0 => *v as u64,
                _ => 65_536,
            };
            {
                let slot_ref = comp_sizes.entry(comp_id.clone()).or_insert(0);
                *slot_ref = slot_ref.saturating_add(f_size);
            }
        }

        let mut feat_sizes: HashMap<String, u64> = HashMap::new();
        for rec in db.get_records("FeatureComponents") {
            let (Some(FieldValue::String(feat_id)), Some(FieldValue::String(comp_id))) =
                (rec.get(0), rec.get(1))
            else {
                continue;
            };
            let c_size = comp_sizes.get(comp_id).copied().unwrap_or(65_536);
            {
                let slot_ref = feat_sizes.entry(feat_id.clone()).or_insert(0);
                *slot_ref = slot_ref.saturating_add(c_size);
            }
        }
        feat_sizes
    }

    /// Extracts a hierarchical [`crate::ui::controls::SelectionTreeNode`] list from `Feature` records.
    ///
    /// # Arguments
    ///
    /// * `db` - Linked MSI database.
    ///
    /// # Returns
    ///
    /// Root feature tree nodes with nested children.
    fn extract_feature_hierarchy(
        db: &LinkedDatabase,
    ) -> Vec<crate::ui::controls::SelectionTreeNode> {
        use crate::execution::properties::InstallState;
        use crate::ui::controls::SelectionTreeNode;

        let feat_sizes = Self::compute_feature_sizes(db);
        let mut raw_features: Vec<(Option<String>, SelectionTreeNode)> = Vec::new();
        for rec in db.get_records("Feature") {
            let Some(FieldValue::String(feat_id)) = rec.get(0) else {
                continue;
            };
            let parent_id = match rec.get(1) {
                Some(FieldValue::String(p)) if !p.is_empty() => Some(p.clone()),
                _ => None,
            };
            let title = match rec.get(2) {
                Some(FieldValue::String(t)) if !t.is_empty() => t.clone(),
                _ => feat_id.clone(),
            };
            let desc = match rec.get(3) {
                Some(FieldValue::String(d)) if !d.is_empty() => Some(d.clone()),
                _ => None,
            };
            let level = match rec.get(5) {
                Some(FieldValue::Short(v)) => i32::from(*v),
                Some(FieldValue::Long(v)) => *v,
                _ => 1,
            };
            let size_bytes = feat_sizes.get(feat_id).copied().unwrap_or(1_048_576);
            let mut node = SelectionTreeNode::new(feat_id.clone(), title, size_bytes);
            if let Some(d) = desc {
                node = node.description(d);
            }
            node.install_state = if level > 0 && level <= 100 {
                InstallState::Local
            } else {
                InstallState::Absent
            };
            raw_features.push((parent_id, node));
        }

        let mut roots: Vec<SelectionTreeNode> = Vec::new();
        let mut children_by_parent: HashMap<String, Vec<SelectionTreeNode>> = HashMap::new();
        for (parent_opt, node) in raw_features {
            if let Some(parent) = parent_opt {
                children_by_parent.entry(parent).or_default().push(node);
            } else {
                roots.push(node);
            }
        }
        for root in &mut roots {
            if let Some(kids) = children_by_parent.remove(&root.feature) {
                for kid in kids {
                    root.add_child(kid);
                }
            }
        }
        for (_orphan_parent, kids) in children_by_parent {
            roots.extend(kids);
        }
        let mut local_roots = Vec::new();
        let mut absent_roots = Vec::new();
        for r in roots {
            if r.install_state == InstallState::Local {
                local_roots.push(r);
            } else {
                absent_roots.push(r);
            }
        }
        local_roots.extend(absent_roots);
        local_roots
    }

    /// Populates `SelectionTree` and `VolumeCostList` control states from `Feature`,
    /// `FeatureComponents`, and `File` tables in the database.
    ///
    /// # Arguments
    ///
    /// * `db` - Linked MSI database.
    fn populate_features_from_database(&mut self, db: &LinkedDatabase) {
        use crate::execution::properties::InstallState;
        use crate::ui::controls::VolumeCostEntry;

        let roots = Self::extract_feature_hierarchy(db);
        let Some(first) = roots.first() else {
            return;
        };

        let total_required: u64 = roots
            .iter()
            .map(|r| {
                let kids_sum: u64 = r
                    .children
                    .iter()
                    .filter(|c| c.install_state == InstallState::Local)
                    .map(|c| c.size_bytes)
                    .sum();
                if r.install_state == InstallState::Local {
                    r.size_bytes.saturating_add(kids_sum)
                } else {
                    kids_sum
                }
            })
            .sum();

        let desc = first
            .description
            .clone()
            .unwrap_or_else(|| format!("Installs {} components.", first.title));
        self.context.set_property("SelectionDescription", desc);
        let kb = (first.size_bytes / 1024).max(1);
        let total_kb = (total_required / 1024).max(1);
        self.context.set_property(
            "SelectionSize",
            format!("This feature requires {kb} KB (Total: {total_kb} KB)."),
        );

        let vol_entry = VolumeCostEntry {
            volume: "/".to_string(),
            drive_type: "Fixed Disk".to_string(),
            volume_size: 256 * 1024 * 1024 * 1024,
            required_space: total_required.max(65_536),
            free_space: 142 * 1024 * 1024 * 1024,
        };

        let mut tree_keys = Vec::new();
        let mut vol_keys = Vec::new();
        for (dlg_name, defs) in &self.controls {
            for def in defs {
                if def.control_type() == ControlType::SelectionTree {
                    tree_keys.push((dlg_name.clone(), def.control().to_string()));
                } else if def.control_type() == ControlType::VolumeCostList {
                    vol_keys.push((dlg_name.clone(), def.control().to_string()));
                }
            }
        }
        for key in tree_keys {
            if let Some(state) = self.control_states.get_mut(&key) {
                state.tree_nodes.clone_from(&roots);
            }
        }
        for key in vol_keys {
            if let Some(state) = self.control_states.get_mut(&key) {
                state.volume_entries = vec![vol_entry.clone()];
            }
        }
    }

    /// Dispatches a progress event notification updating `ProgressBar` controls.
    ///
    /// # Arguments
    ///
    /// * `percent` - Progress percentage (0..=100).
    pub fn update_progress(&mut self, percent: u32) {
        let clamped = if percent > 100 { 100 } else { percent };
        for state in self.control_states.values_mut() {
            state.progress_percent = clamped;
        }
    }

    /// Returns action log records.
    ///
    /// # Returns
    ///
    /// Chronological slice of executed UI action telemetry lines.
    #[must_use]
    pub fn action_log(&self) -> &[String] {
        &self.action_log
    }

    /// Appends an entry to the action execution log.
    ///
    /// # Arguments
    ///
    /// * `entry` - Description string to log.
    pub fn append_action_log(&mut self, entry: impl Into<String>) {
        self.action_log.push(entry.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::controls::ControlType;

    /// Registers dialog conditions and navigation events on `engine` for [`setup_test_wizard`].
    fn attach_test_wizard_events_and_conditions(engine: &mut UiEngine) {
        engine.add_condition(ControlCondition {
            dialog: "LicenseDlg".to_string(),
            control: "NextBtn".to_string(),
            action: ControlConditionAction::Enable,
            condition: r#"ACCEPT_EULA = "1""#.to_string(),
        });
        engine.add_condition(ControlCondition {
            dialog: "LicenseDlg".to_string(),
            control: "NextBtn".to_string(),
            action: ControlConditionAction::Disable,
            condition: r#"ACCEPT_EULA = "0""#.to_string(),
        });
        for (dlg, ctrl, ev) in [
            (
                "WelcomeDlg",
                "NextBtn",
                ControlEventType::NewDialog("LicenseDlg".to_string()),
            ),
            (
                "WelcomeDlg",
                "CancelBtn",
                ControlEventType::SpawnDialog("CancelDlg".to_string()),
            ),
            (
                "CancelDlg",
                "YesBtn",
                ControlEventType::EndDialog(DialogReturnCode::Exit),
            ),
            (
                "CancelDlg",
                "NoBtn",
                ControlEventType::EndDialog(DialogReturnCode::Return),
            ),
            (
                "LicenseDlg",
                "NextBtn",
                ControlEventType::EndDialog(DialogReturnCode::Return),
            ),
        ] {
            engine.add_event(ControlEvent::new(dlg, ctrl, ev, None, 1));
        }
    }

    /// Adds pushbuttons and EULA checkbox to `engine` for [`setup_test_wizard`].
    fn populate_test_wizard_controls(engine: &mut UiEngine) {
        for (dlg, name, x, y, attr, txt) in [
            ("WelcomeDlg", "NextBtn", 236, 243, 3, "Next >"),
            ("WelcomeDlg", "CancelBtn", 304, 243, 3, "Cancel"),
            ("LicenseDlg", "NextBtn", 236, 243, 1, "Next >"),
            ("CancelDlg", "YesBtn", 70, 50, 3, "Yes"),
            ("CancelDlg", "NoBtn", 134, 50, 3, "No"),
        ] {
            engine.add_control(
                ControlDefinition::new(
                    dlg,
                    name,
                    ControlType::PushButton,
                    DluRect::new(x, y, 56, 17),
                    attr,
                )
                .text(txt),
            );
        }
        engine.add_control(
            ControlDefinition::new(
                "LicenseDlg",
                "AgreementCheckBox",
                ControlType::CheckBox,
                DluRect::new(20, 210, 200, 14),
                3,
            )
            .property("ACCEPT_EULA")
            .text("I accept the license terms"),
        );
    }

    /// Configured [`UiEngine`] test fixture with three linked dialogs.
    fn setup_test_wizard() -> UiEngine {
        let mut context = EvaluationContext::new();
        context.set_property("ProductName", "AcmeApp");
        context.set_property("ACCEPT_EULA", "0");

        let mut engine = UiEngine::new(context);
        for (name, w, h, title, first, def, cancel) in [
            (
                "WelcomeDlg",
                370,
                270,
                "Welcome to [ProductName] Setup",
                "NextBtn",
                "NextBtn",
                "CancelBtn",
            ),
            (
                "LicenseDlg",
                370,
                270,
                "License Agreement",
                "AgreementCheckBox",
                "NextBtn",
                "CancelBtn",
            ),
            (
                "CancelDlg",
                260,
                85,
                "Exit Setup",
                "NoBtn",
                "NoBtn",
                "NoBtn",
            ),
        ] {
            engine.add_dialog(DialogDefinition {
                name: name.to_string(),
                h_centering: 50,
                v_centering: 50,
                width: w,
                height: h,
                attributes: DIALOG_ATTR_VISIBLE | DIALOG_ATTR_MODAL,
                title: Some(title.to_string()),
                control_first: first.to_string(),
                control_default: Some(def.to_string()),
                control_cancel: Some(cancel.to_string()),
            });
        }

        populate_test_wizard_controls(&mut engine);
        attach_test_wizard_events_and_conditions(&mut engine);
        engine
    }

    /// Tests full interactive navigation through dialogs and dynamic condition updates.
    #[test]
    fn test_ui_engine_navigation_and_conditions() {
        let mut engine = setup_test_wizard();
        assert!(engine.set_active_dialog("WelcomeDlg").is_ok());
        assert_eq!(
            engine.active_dialog().map(|d| d.name.as_str()),
            Some("WelcomeDlg")
        );

        // Click CancelBtn -> Spawns CancelDlg modal
        let ret = engine.click_control("WelcomeDlg", "CancelBtn");
        assert_eq!(ret, Ok(None));
        assert_eq!(
            engine.active_dialog().map(|d| d.name.as_str()),
            Some("CancelDlg")
        );

        // Click NoBtn on CancelDlg -> Returns to WelcomeDlg parent
        let ret_no = engine.click_control("CancelDlg", "NoBtn");
        assert_eq!(ret_no, Ok(None));
        assert_eq!(
            engine.active_dialog().map(|d| d.name.as_str()),
            Some("WelcomeDlg")
        );

        // Click NextBtn on WelcomeDlg -> Navigates to LicenseDlg
        let ret_next = engine.click_control("WelcomeDlg", "NextBtn");
        assert_eq!(ret_next, Ok(None));
        assert_eq!(
            engine.active_dialog().map(|d| d.name.as_str()),
            Some("LicenseDlg")
        );

        // In LicenseDlg, NextBtn should initially be disabled because ACCEPT_EULA is "0"
        let next_state = engine.get_control_state("LicenseDlg", "NextBtn");
        assert!(next_state.is_some_and(|s| !s.is_enabled));

        // Simulate checking the box: setting ACCEPT_EULA = "1"
        engine.context_mut().set_property("ACCEPT_EULA", "1");
        assert!(engine.evaluate_conditions_and_formatting().is_ok());

        let next_state_enabled = engine.get_control_state("LicenseDlg", "NextBtn");
        assert!(next_state_enabled.is_some_and(|s| s.is_enabled));

        // Click NextBtn on LicenseDlg -> Ends dialog with Return
        let end_res = engine.click_control("LicenseDlg", "NextBtn");
        assert_eq!(end_res, Ok(Some(DialogReturnCode::Return)));

        // Test progress update
        engine.update_progress(75);
        let cur_state = engine.get_control_state("LicenseDlg", "NextBtn");
        assert_eq!(cur_state.map(|s| s.progress_percent), Some(75));
    }

    /// Tests `SetProperty`, `Reset`, and `DoAction` event handling.
    #[test]
    fn test_process_control_event_set_target_path() {
        let mut engine = UiEngine::new(EvaluationContext::new());
        // Set up dialog and control
        let dialog = DialogDefinition {
            name: "TestDialog".to_string(),
            h_centering: 0,
            v_centering: 0,
            width: 0,
            height: 0,
            attributes: 0,
            title: Some(String::new()),
            control_first: String::new(),
            control_default: Some(String::new()),
            control_cancel: Some(String::new()),
        };
        engine.dialogs.insert("TestDialog".to_string(), dialog);
        engine.active_dialog = Some("TestDialog".to_string());

        let event = ControlEvent::new(
            "TestDialog",
            "TestControl",
            ControlEventType::SetTargetPath("TARGETDIR".to_string()),
            None,
            0,
        );
        engine.events.push(event);

        drop(engine.click_control("TestDialog", "TestControl"));
        assert!(engine
            .action_log
            .contains(&"SetTargetPath(TARGETDIR)".to_string()));
    }

    #[test]
    fn test_ui_engine_events_variety() {
        let mut context = EvaluationContext::new();
        context.set_property("PROP1", "Original");

        let mut engine = UiEngine::new(context);
        engine.add_dialog(DialogDefinition {
            name: "Dlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 300,
            height: 200,
            attributes: DIALOG_ATTR_VISIBLE,
            title: None,
            control_first: "Btn".to_string(),
            control_default: None,
            control_cancel: None,
        });
        engine.add_control(ControlDefinition::new(
            "Dlg",
            "SetBtn",
            ControlType::PushButton,
            DluRect::new(10, 10, 50, 20),
            3,
        ));
        engine.add_control(ControlDefinition::new(
            "Dlg",
            "ResetBtn",
            ControlType::PushButton,
            DluRect::new(70, 10, 50, 20),
            3,
        ));

        // SetProperty event
        engine.add_event(ControlEvent::new(
            "Dlg",
            "SetBtn",
            ControlEventType::SetProperty {
                property: "PROP1".to_string(),
                value: "Modified".to_string(),
            },
            None,
            1,
        ));
        // DoAction event
        engine.add_event(ControlEvent::new(
            "Dlg",
            "SetBtn",
            ControlEventType::DoAction("CustomAction1".to_string()),
            None,
            2,
        ));
        // Reset event
        engine.add_event(ControlEvent::new(
            "Dlg",
            "ResetBtn",
            ControlEventType::Reset,
            None,
            1,
        ));

        assert!(engine.set_active_dialog("Dlg").is_ok());
        assert_eq!(engine.context().get_property("PROP1"), Some("Original"));

        // Click SetBtn
        assert_eq!(engine.click_control("Dlg", "SetBtn"), Ok(None));
        assert_eq!(engine.context().get_property("PROP1"), Some("Modified"));
        assert_eq!(engine.action_log(), &["DoAction(CustomAction1)"]);

        // Click ResetBtn
        assert_eq!(engine.click_control("Dlg", "ResetBtn"), Ok(None));
        assert_eq!(engine.context().get_property("PROP1"), Some("Original"));

        engine.append_action_log("ManualLogEntry");
        assert_eq!(
            engine.action_log(),
            &["DoAction(CustomAction1)", "ManualLogEntry"]
        );
    }

    /// Exercises headless `NewDialog`/`SpawnDialog`, progress clamping, and state clearing on `engine`.
    fn assert_headless_navigation_and_progress_clamping(engine: &mut UiEngine) {
        engine.add_dialog(DialogDefinition {
            name: "EmptyDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 200,
            height: 100,
            attributes: DIALOG_ATTR_VISIBLE,
            title: None,
            control_first: String::new(),
            control_default: None,
            control_cancel: None,
        });
        assert!(engine.set_active_dialog("EmptyDlg").is_ok());

        for (dlg, btn, ev) in [
            (
                "Dlg1",
                "NewBtn",
                ControlEventType::NewDialog("Dlg1".to_string()),
            ),
            (
                "Dlg2",
                "SpawnBtn",
                ControlEventType::SpawnDialog("Dlg2".to_string()),
            ),
        ] {
            let mut headless = UiEngine::new(EvaluationContext::new());
            headless.add_dialog(DialogDefinition {
                name: dlg.to_string(),
                h_centering: 50,
                v_centering: 50,
                width: 200,
                height: 100,
                attributes: DIALOG_ATTR_VISIBLE,
                title: None,
                control_first: String::new(),
                control_default: None,
                control_cancel: None,
            });
            headless.add_event(ControlEvent::new("Dummy", btn, ev, None, 1));
            assert!(headless.click_control("Dummy", btn).is_ok());
        }

        engine.context_mut().set_property("FOO", "BAR");
        assert_eq!(engine.context().get_property("FOO"), Some("BAR"));
        assert!(engine.get_control_state_mut("NonModal", "Btn").is_some());
        assert!(engine
            .get_control_state_mut("NoSuchDlg", "NoSuchCtrl")
            .is_none());

        engine.update_progress(150);
        assert_eq!(
            engine
                .get_control_state("NonModal", "Btn")
                .map(|s| s.progress_percent),
            Some(100)
        );

        assert!(engine.set_active_dialog("NonModal").is_ok());
        engine.clear_control_states();
        assert!(engine.get_control_state("NonModal", "Btn").is_none());
        assert!(engine.evaluate_conditions_and_formatting().is_ok());
    }

    /// Populates `NonModal` controls, conditions, events, and event mappings on `engine`.
    fn populate_non_modal_edge_case_dialog(engine: &mut UiEngine) {
        engine.add_control(
            ControlDefinition::new(
                "NonModal",
                "UnboundEdit",
                ControlType::Edit,
                DluRect::new(0, 0, 10, 10),
                0,
            )
            .property("UNSET_PROP"),
        );
        engine.add_control(
            ControlDefinition::new(
                "NonModal",
                "BoundEdit",
                ControlType::Edit,
                DluRect::new(0, 0, 10, 10),
                0,
            )
            .property("BOUND_PROP"),
        );
        engine.add_control(
            ControlDefinition::new(
                "NonModal",
                "TemplatedText",
                ControlType::Text,
                DluRect::new(0, 0, 10, 10),
                0,
            )
            .text("Value is [PROP1]"),
        );
        engine.add_control(ControlDefinition::new(
            "NonModal",
            "Btn",
            ControlType::PushButton,
            DluRect::new(0, 0, 10, 10),
            0,
        ));

        for (ctrl, action, cond) in [
            ("Btn", ControlConditionAction::Default, "1 = 1"),
            ("Btn", ControlConditionAction::Show, "1 = 1"),
            ("Btn", ControlConditionAction::Hide, "1 = 1"),
            ("Btn", ControlConditionAction::Disable, "1 = 0"),
            (
                "NonExistentControl",
                ControlConditionAction::Enable,
                "1 = 1",
            ),
        ] {
            engine.add_condition(ControlCondition {
                dialog: "NonModal".to_string(),
                control: ctrl.to_string(),
                action,
                condition: cond.to_string(),
            });
        }
        engine.add_event(ControlEvent::new(
            "NonModal",
            "Btn",
            ControlEventType::DoAction("UnsatisfiedAction".to_string()),
            Some("1 = 0".to_string()),
            1,
        ));
        engine.add_event(ControlEvent::new(
            "NonModal",
            "Btn",
            ControlEventType::SpawnWaitDialog("WaitDlg".to_string()),
            None,
            2,
        ));
        engine.add_event_mapping(EventMapping {
            dialog: "NonModal".to_string(),
            control: "Btn".to_string(),
            event: "SetProgress".to_string(),
            attribute: "Progress".to_string(),
        });
    }

    /// Tests edge cases: `is_modal`, unbound properties, `Default` and `Show` conditions, `SpawnWaitDialog`, progress clamping, and state mutations.
    #[test]
    fn test_ui_engine_edge_cases() {
        assert!(make_minimal_dialog("ModalDlg", DIALOG_ATTR_MODAL).is_modal());
        let non_modal = make_minimal_dialog("NonModal", DIALOG_ATTR_VISIBLE);
        assert!(!non_modal.is_modal());

        let mut engine = UiEngine::new(EvaluationContext::new());
        assert!(engine.active_dialog().is_none());
        assert!(engine.evaluate_conditions_and_formatting().is_ok());
        engine.add_dialog(non_modal);
        populate_non_modal_edge_case_dialog(&mut engine);

        assert!(engine.set_active_dialog("NoSuchDlg").is_err());
        engine.context_mut().set_property("PROP1", "Hello");
        engine
            .context_mut()
            .set_property("BOUND_PROP", "BoundValue");
        assert!(engine.set_active_dialog("NonModal").is_ok());
        assert!(engine.active_dialog().is_some());
        assert_eq!(
            engine
                .get_control_state("NonModal", "BoundEdit")
                .and_then(|s| s.bound_value.as_deref()),
            Some("BoundValue")
        );
        let btn_st = engine.get_control_state("NonModal", "Btn");
        assert_eq!(btn_st.map(|s| s.is_default), Some(true));
        assert_eq!(btn_st.map(|s| s.is_visible), Some(false));
        assert_eq!(engine.click_control("NonModal", "Btn"), Ok(None));
        assert_eq!(
            engine.action_log().last().map(String::as_str),
            Some("SpawnWaitDialog(WaitDlg)")
        );

        assert_headless_navigation_and_progress_clamping(&mut engine);
    }

    /// Constructs a minimal `100x100` [`DialogDefinition`] named `name` with `attributes`.
    fn make_minimal_dialog(name: &str, attributes: u32) -> DialogDefinition {
        DialogDefinition {
            name: name.to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 100,
            height: 100,
            attributes,
            title: None,
            control_first: String::new(),
            control_default: None,
            control_cancel: None,
        }
    }

    /// Exercises modal-return and post-mutation condition evaluation errors in `UiEngine`.
    fn assert_modal_return_and_set_property_errors() {
        let mut engine5 = UiEngine::new(EvaluationContext::new());
        engine5.add_dialog(make_minimal_dialog("ParentDlg", DIALOG_ATTR_VISIBLE));
        engine5.add_dialog(make_minimal_dialog("ChildDlg", DIALOG_ATTR_MODAL));
        assert!(engine5.set_active_dialog("ParentDlg").is_ok());
        engine5.add_event(ControlEvent::new(
            "ParentDlg",
            "OpenChildBtn",
            ControlEventType::SpawnDialog("ChildDlg".to_string()),
            None,
            1,
        ));
        assert!(engine5.click_control("ParentDlg", "OpenChildBtn").is_ok());
        engine5.add_condition(ControlCondition {
            dialog: "ParentDlg".to_string(),
            control: "C".to_string(),
            action: ControlConditionAction::Enable,
            condition: "A === B".to_string(),
        });
        engine5.add_event(ControlEvent::new(
            "ChildDlg",
            "ExitBtn",
            ControlEventType::EndDialog(DialogReturnCode::Return),
            None,
            1,
        ));
        assert!(engine5.click_control("ChildDlg", "ExitBtn").is_err());

        let mut engine6 = UiEngine::new(EvaluationContext::new());
        engine6.add_dialog(make_minimal_dialog("SetPropErrDlg", DIALOG_ATTR_VISIBLE));
        assert!(engine6.set_active_dialog("SetPropErrDlg").is_ok());
        engine6.add_condition(ControlCondition {
            dialog: "SetPropErrDlg".to_string(),
            control: "C".to_string(),
            action: ControlConditionAction::Enable,
            condition: "A === B".to_string(),
        });
        engine6.add_event(ControlEvent::new(
            "SetPropErrDlg",
            "SetBtn",
            ControlEventType::SetProperty {
                property: "P".to_string(),
                value: "valid".to_string(),
            },
            None,
            1,
        ));
        assert!(engine6.click_control("SetPropErrDlg", "SetBtn").is_err());
        engine6.add_event(ControlEvent::new(
            "SetPropErrDlg",
            "ResetBtn",
            ControlEventType::Reset,
            None,
            1,
        ));
        assert!(engine6.click_control("SetPropErrDlg", "ResetBtn").is_err());
    }

    /// Tests error branches for invalid property formatting, condition evaluation errors, and missing navigation targets.
    #[test]
    fn test_ui_engine_error_paths() {
        let mut engine1 = UiEngine::new(EvaluationContext::new());
        let mut dlg1 = make_minimal_dialog("ErrorDlg", DIALOG_ATTR_VISIBLE);
        dlg1.control_first = "BadFmt".to_string();
        engine1.add_dialog(dlg1);
        engine1.add_control(
            ControlDefinition::new(
                "ErrorDlg",
                "BadFmt",
                ControlType::Text,
                DluRect::new(0, 0, 10, 10),
                0,
            )
            .text("[Unclosed"),
        );
        assert!(engine1.set_active_dialog("ErrorDlg").is_err());

        let mut engine2 = UiEngine::new(EvaluationContext::new());
        engine2.add_dialog(make_minimal_dialog("CondErrDlg", DIALOG_ATTR_VISIBLE));
        engine2.add_condition(ControlCondition {
            dialog: "CondErrDlg".to_string(),
            control: "Btn".to_string(),
            action: ControlConditionAction::Enable,
            condition: "A === B".to_string(),
        });
        assert!(engine2.set_active_dialog("CondErrDlg").is_err());

        let mut engine3 = UiEngine::new(EvaluationContext::new());
        engine3.add_dialog(make_minimal_dialog("SatisfyErrDlg", DIALOG_ATTR_VISIBLE));
        assert!(engine3.set_active_dialog("SatisfyErrDlg").is_ok());
        engine3.add_event(ControlEvent::new(
            "SatisfyErrDlg",
            "Btn",
            ControlEventType::Reset,
            Some("A === B".to_string()),
            1,
        ));
        assert!(engine3.click_control("SatisfyErrDlg", "Btn").is_err());

        let mut engine4 = UiEngine::new(EvaluationContext::new());
        engine4.add_dialog(make_minimal_dialog("NavErrDlg", DIALOG_ATTR_VISIBLE));
        assert!(engine4.set_active_dialog("NavErrDlg").is_ok());
        for (btn, ev) in [
            (
                "NewDlgBtn",
                ControlEventType::NewDialog("GhostDlg".to_string()),
            ),
            (
                "SpawnDlgBtn",
                ControlEventType::SpawnDialog("GhostDlg".to_string()),
            ),
            (
                "SetPropBtn",
                ControlEventType::SetProperty {
                    property: "P".to_string(),
                    value: "[Unclosed".to_string(),
                },
            ),
        ] {
            engine4.add_event(ControlEvent::new("NavErrDlg", btn, ev, None, 1));
            assert!(engine4.click_control("NavErrDlg", btn).is_err());
        }

        assert_modal_return_and_set_property_errors();
    }

    /// Exercises `SpawnDialog` modal stack popping and `SpawnWaitDialog` tracking on `engine`.
    fn assert_modal_stack_pop_and_wait_dialog(engine: &mut UiEngine) {
        let mut modal_dlg = make_minimal_dialog("ModalDlg", 3);
        modal_dlg.control_first = "CloseBtn".to_string();
        engine.add_dialog(modal_dlg);
        engine.add_control(ControlDefinition::new(
            "ModalDlg",
            "CloseBtn",
            ControlType::PushButton,
            DluRect::new(10, 10, 50, 15),
            3,
        ));
        engine.add_event(ControlEvent::new(
            "ModalDlg",
            "CloseBtn",
            ControlEventType::EndDialog(DialogReturnCode::Return),
            None,
            1,
        ));
        engine.add_event(ControlEvent::new(
            "BindingDlg",
            "ActionBtn",
            ControlEventType::SpawnDialog("ModalDlg".to_string()),
            None,
            3,
        ));
        engine.add_event(ControlEvent::new(
            "BindingDlg",
            "ActionBtn",
            ControlEventType::SpawnWaitDialog("WaitDlg".to_string()),
            None,
            4,
        ));

        let mut ok_executor = CustomActionExecutor::new();
        ok_executor.set_mock_result("ValidateAction", 0);
        ok_executor.set_mock_result("FailAction", 0);
        engine.set_custom_action_executor(ok_executor);

        assert_eq!(engine.click_control("BindingDlg", "ActionBtn"), Ok(None));
        assert_eq!(
            engine.active_dialog().map(|d| d.name.as_str()),
            Some("ModalDlg")
        );
        assert_eq!(engine.wait_dialog.as_deref(), Some("WaitDlg"));
        assert_eq!(engine.click_control("ModalDlg", "CloseBtn"), Ok(None));
        assert_eq!(
            engine.active_dialog().map(|d| d.name.as_str()),
            Some("BindingDlg")
        );
    }

    /// Exercises `DoAction` custom action execution, modal dialog stack popping, and no-executor fallback on `engine`.
    fn assert_custom_action_and_modal_stack_events(engine: &mut UiEngine) {
        let mut executor = CustomActionExecutor::new();
        executor.set_mock_result("ValidateAction", 0);
        engine.set_custom_action_executor(executor);
        assert!(engine.custom_action_executor().is_some());
        assert!(engine.custom_action_executor_mut().is_some());

        for ca in [
            CustomActionDefinition::parse("ValidateAction", 1, "BinarySrc", "ValidateFn"),
            CustomActionDefinition::parse("", 0, "", ""),
        ]
        .into_iter()
        .flatten()
        {
            engine.add_custom_action(ca);
        }

        engine.add_control(ControlDefinition::new(
            "BindingDlg",
            "ActionBtn",
            ControlType::PushButton,
            DluRect::new(10, 90, 50, 15),
            3,
        ));
        engine.add_event(ControlEvent::new(
            "BindingDlg",
            "ActionBtn",
            ControlEventType::DoAction("ValidateAction".to_string()),
            None,
            1,
        ));
        assert_eq!(engine.click_control("BindingDlg", "ActionBtn"), Ok(None));
        assert!(engine
            .action_log()
            .iter()
            .any(|a| a.contains("ValidateAction")));

        let mut fail_executor = CustomActionExecutor::new();
        fail_executor.set_mock_result("FailAction", 1603);
        engine.set_custom_action_executor(fail_executor);
        for ca in [
            CustomActionDefinition::parse("FailAction", 1, "BinarySrc", "FailFn"),
            CustomActionDefinition::parse("", 0, "", ""),
        ]
        .into_iter()
        .flatten()
        {
            engine.add_custom_action(ca);
        }
        engine.add_event(ControlEvent::new(
            "BindingDlg",
            "ActionBtn",
            ControlEventType::DoAction("FailAction".to_string()),
            None,
            2,
        ));
        assert!(engine.click_control("BindingDlg", "ActionBtn").is_err());

        assert_modal_stack_pop_and_wait_dialog(engine);
    }

    /// Exercises `DoAction` when `custom_action_executor` is `None`.
    fn assert_no_executor_do_action_fallback() {
        let mut no_exec_engine = UiEngine::new(EvaluationContext::new());
        let mut dlg = make_minimal_dialog("NoExecDlg", 3);
        dlg.control_first = "Btn".to_string();
        no_exec_engine.add_dialog(dlg);
        no_exec_engine.add_control(ControlDefinition::new(
            "NoExecDlg",
            "Btn",
            ControlType::PushButton,
            DluRect::new(10, 10, 50, 15),
            3,
        ));
        for ca in [
            CustomActionDefinition::parse("ActionNoExec", 1, "BinarySrc", "Fn"),
            CustomActionDefinition::parse("", 0, "", ""),
        ]
        .into_iter()
        .flatten()
        {
            no_exec_engine.add_custom_action(ca);
        }
        no_exec_engine.add_event(ControlEvent::new(
            "NoExecDlg",
            "Btn",
            ControlEventType::DoAction("ActionNoExec".to_string()),
            None,
            1,
        ));
        assert!(no_exec_engine.set_active_dialog("NoExecDlg").is_ok());
        assert_eq!(no_exec_engine.click_control("NoExecDlg", "Btn"), Ok(None));
    }

    /// Tests two-way data binding, checkbox toggling, radio selection, and custom actions execution.
    #[test]
    fn test_ui_engine_two_way_binding_and_custom_actions() {
        let mut context = EvaluationContext::new();
        context.set_property("EDIT_PROP", "InitialText");
        context.set_property("CHECK_PROP", "0");
        context.set_property("RADIO_PROP", "OptA");

        let mut engine = UiEngine::new(context);
        let mut dlg = make_minimal_dialog("BindingDlg", DIALOG_ATTR_VISIBLE);
        dlg.control_first = "Edit1".to_string();
        engine.add_dialog(dlg);
        for (name, ctype, y, prop, txt) in [
            ("Edit1", ControlType::Edit, 10, "EDIT_PROP", "InitialText"),
            (
                "Check1",
                ControlType::CheckBox,
                30,
                "CHECK_PROP",
                "Enable Feature",
            ),
            (
                "RadioGroup",
                ControlType::RadioButtonGroup,
                50,
                "RADIO_PROP",
                "OptA",
            ),
        ] {
            engine.add_control(
                ControlDefinition::new("BindingDlg", name, ctype, DluRect::new(10, y, 100, 15), 3)
                    .property(prop)
                    .text(txt),
            );
        }
        assert!(engine.set_active_dialog("BindingDlg").is_ok());

        assert!(engine
            .update_control_value("BindingDlg", "Edit1", "UpdatedText")
            .is_ok());
        assert_eq!(
            engine.context().get_property("EDIT_PROP"),
            Some("UpdatedText")
        );
        assert_eq!(
            engine
                .get_control_state("BindingDlg", "Edit1")
                .map(|s| s.current_text.as_str()),
            Some("UpdatedText")
        );

        assert!(engine.toggle_checkbox("BindingDlg", "Check1").is_ok());
        assert_eq!(engine.context().get_property("CHECK_PROP"), Some("1"));
        assert!(engine.toggle_checkbox("BindingDlg", "Check1").is_ok());
        assert_eq!(engine.context().get_property("CHECK_PROP"), Some("0"));
        assert!(engine
            .select_radio_button("BindingDlg", "RadioGroup", "OptB")
            .is_ok());
        assert_eq!(engine.context().get_property("RADIO_PROP"), Some("OptB"));

        assert_custom_action_and_modal_stack_events(&mut engine);
        assert_no_executor_do_action_fallback();

        engine.add_condition(ControlCondition {
            dialog: "BindingDlg".to_string(),
            control: "ActionBtn".to_string(),
            action: ControlConditionAction::Enable,
            condition: "INVALID ===".to_string(),
        });
        assert!(engine.click_control("BindingDlg", "ActionBtn").is_err());
    }

    /// Tests `load_from_database` populating dialogs, controls, conditions, events, and actions.
    #[test]
    fn test_ui_engine_load_from_database() {
        let mut db = LinkedDatabase::new().unwrap_or_default();
        let s = |v: &str| FieldValue::String(v.to_string());
        db.add_record(
            "Dialog",
            Record::with_fields(vec![
                s("WelcomeDlg"),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Short(370),
                FieldValue::Short(270),
                FieldValue::Long(3),
                s("Welcome to [ProductName]"),
                s("NextBtn"),
                s("NextBtn"),
                s("CancelBtn"),
            ]),
        );
        for (btn, x, txt) in [("NextBtn", 236, "Next"), ("CancelBtn", 304, "Cancel")] {
            db.add_record(
                "Control",
                Record::with_fields(vec![
                    s("WelcomeDlg"),
                    s(btn),
                    s("PushButton"),
                    FieldValue::Short(x),
                    FieldValue::Short(243),
                    FieldValue::Short(56),
                    FieldValue::Short(17),
                    FieldValue::Long(3),
                    FieldValue::Null,
                    s(txt),
                    FieldValue::Null,
                    FieldValue::Null,
                ]),
            );
        }
        db.add_record(
            "ControlEvent",
            Record::with_fields(vec![
                s("WelcomeDlg"),
                s("NextBtn"),
                s("EndDialog"),
                s("Return"),
                s("1"),
                FieldValue::Short(1),
            ]),
        );
        db.add_record(
            "ControlCondition",
            Record::with_fields(vec![s("WelcomeDlg"), s("NextBtn"), s("Enable"), s("1")]),
        );
        db.add_record(
            "EventMapping",
            Record::with_fields(vec![
                s("WelcomeDlg"),
                s("NextBtn"),
                s("SetProgress"),
                s("Progress"),
            ]),
        );
        db.add_record("Binary", Record::with_fields(vec![s("TestBin"), s("data")]));
        db.add_record(
            "CustomAction",
            Record::with_fields(vec![
                s("TestAction"),
                FieldValue::Long(1),
                s("TestBin"),
                s("Entry"),
            ]),
        );
        db.add_record(
            "InstallUISequence",
            Record::with_fields(vec![s("WelcomeDlg"), s("1"), FieldValue::Short(100)]),
        );

        let mut context = EvaluationContext::new();
        context.set_property("ProductName", "LoadedApp");
        let mut engine = UiEngine::new(context);
        assert!(engine.load_from_database(&db).is_ok());
        assert_eq!(
            engine.active_dialog().map(|d| d.name.as_str()),
            Some("WelcomeDlg")
        );
        assert_eq!(engine.get_dialog_controls("WelcomeDlg").len(), 2);
        assert_eq!(
            engine.click_control("WelcomeDlg", "NextBtn"),
            Ok(Some(DialogReturnCode::Return))
        );
    }

    /// Populates `db` with `Long`/`Short`/`Null` and malformed UI rows for [`test_ui_engine_load_from_database_coverage_matrix`].
    fn populate_ui_database_field_matrix(db: &mut LinkedDatabase) {
        db.add_record(
            "Dialog",
            Record::with_fields(vec![
                FieldValue::String("DlgLong".to_string()),
                FieldValue::Long(60),
                FieldValue::Long(70),
                FieldValue::Long(400),
                FieldValue::Long(300),
                FieldValue::Short(7),
                FieldValue::String("Title".to_string()),
                FieldValue::String("FirstCtrl".to_string()),
                FieldValue::String("DefCtrl".to_string()),
                FieldValue::String("CancelCtrl".to_string()),
            ]),
        );
        let mut dlg_def = vec![FieldValue::String("DlgDefaults".to_string())];
        dlg_def.extend(std::iter::repeat_n(FieldValue::Null, 9));
        db.add_record("Dialog", Record::with_fields(dlg_def));
        db.add_record("Dialog", Record::with_fields(vec![FieldValue::Short(123)]));

        db.add_record(
            "Control",
            Record::with_fields(vec![
                FieldValue::String("DlgLong".to_string()),
                FieldValue::String("CtrlLong".to_string()),
                FieldValue::String("Edit".to_string()),
                FieldValue::Long(10),
                FieldValue::Long(20),
                FieldValue::Long(100),
                FieldValue::Long(20),
                FieldValue::Short(3),
                FieldValue::String("MY_PROP".to_string()),
                FieldValue::String("Initial".to_string()),
                FieldValue::String("NextCtrl".to_string()),
                FieldValue::String("HelpText".to_string()),
            ]),
        );
        let mut ctrl_def = vec![
            FieldValue::String("DlgLong".to_string()),
            FieldValue::String("CtrlDef".to_string()),
        ];
        ctrl_def.extend(std::iter::repeat_n(FieldValue::Null, 10));
        db.add_record("Control", Record::with_fields(ctrl_def));
        db.add_record("Control", Record::with_fields(vec![FieldValue::Short(1)]));
        db.add_record(
            "Control",
            Record::with_fields(vec![
                FieldValue::String("DlgLong".to_string()),
                FieldValue::Short(2),
            ]),
        );

        for (action, cond) in [("Disable", "PROP = 1"), ("InvalidActionName", "1")] {
            db.add_record(
                "ControlCondition",
                Record::with_fields(vec![
                    FieldValue::String("DlgLong".to_string()),
                    FieldValue::String("CtrlLong".to_string()),
                    FieldValue::String(action.to_string()),
                    FieldValue::String(cond.to_string()),
                ]),
            );
        }
        db.add_record(
            "ControlCondition",
            Record::with_fields(vec![FieldValue::String("DlgLong".to_string())]),
        );
    }

    /// Populates `ControlEvent`, `EventMapping`, `Binary`, `CustomAction`, and `InstallUISequence` matrix rows in `db`.
    fn populate_ui_database_events_and_sequences(db: &mut LinkedDatabase) {
        for (ev, arg, cond, ord) in [
            (
                "EndDialog",
                "Return",
                FieldValue::String(String::new()),
                FieldValue::Long(5),
            ),
            ("EndDialog", "Exit", FieldValue::Null, FieldValue::Null),
            (
                "NonexistentEvent",
                "Arg",
                FieldValue::Null,
                FieldValue::Null,
            ),
        ] {
            db.add_record(
                "ControlEvent",
                Record::with_fields(vec![
                    FieldValue::String("DlgLong".to_string()),
                    FieldValue::String("CtrlLong".to_string()),
                    FieldValue::String(ev.to_string()),
                    FieldValue::String(arg.to_string()),
                    cond,
                    ord,
                ]),
            );
        }
        db.add_record(
            "ControlEvent",
            Record::with_fields(vec![FieldValue::String("DlgLong".to_string())]),
        );
        db.add_record(
            "EventMapping",
            Record::with_fields(vec![FieldValue::String("DlgLong".to_string())]),
        );
        db.add_record(
            "Binary",
            Record::with_fields(vec![
                FieldValue::String("BinNonString".to_string()),
                FieldValue::Short(99),
            ]),
        );
        db.add_record("Binary", Record::with_fields(vec![FieldValue::Short(1)]));

        for (name, ty) in [
            ("CAShort", FieldValue::Short(1)),
            ("CANullType", FieldValue::Null),
        ] {
            db.add_record(
                "CustomAction",
                Record::with_fields(vec![
                    FieldValue::String(name.to_string()),
                    ty,
                    FieldValue::String("BinNonString".to_string()),
                    FieldValue::String("Entry".to_string()),
                ]),
            );
        }
        db.add_record(
            "CustomAction",
            Record::with_fields(vec![FieldValue::String("CAIncomplete".to_string())]),
        );

        for (act, seq) in [("DlgLong", 50), ("DlgLong", 150), ("NotInDialogs", 10)] {
            db.add_record(
                "InstallUISequence",
                Record::with_fields(vec![
                    FieldValue::String(act.to_string()),
                    FieldValue::Null,
                    FieldValue::Short(seq),
                ]),
            );
        }
        db.add_record(
            "InstallUISequence",
            Record::with_fields(vec![FieldValue::String("DlgLong".to_string())]),
        );
    }

    /// Exercises initial dialog fallback selection (`Welcome`, arbitrary, empty, `WelcomeDlg`, invalid condition).
    fn assert_ui_database_initial_dialog_fallbacks() {
        for dlg_name in ["Welcome", "CustomDialog", "WelcomeDlg"] {
            let mut db = LinkedDatabase::new().unwrap_or_default();
            db.add_record(
                "Dialog",
                Record::with_fields(vec![
                    FieldValue::String(dlg_name.to_string()),
                    FieldValue::Short(50),
                    FieldValue::Short(50),
                    FieldValue::Short(300),
                    FieldValue::Short(200),
                    FieldValue::Short(3),
                    FieldValue::String(dlg_name.to_string()),
                    FieldValue::String("Btn".to_string()),
                    FieldValue::Null,
                    FieldValue::Null,
                ]),
            );
            let mut engine = UiEngine::new(EvaluationContext::new());
            assert!(engine.load_from_database(&db).is_ok());
            assert_eq!(
                engine.active_dialog().map(|d| d.name.as_str()),
                Some(dlg_name)
            );
        }

        let db_empty = LinkedDatabase::new().unwrap_or_default();
        let mut engine_empty = UiEngine::new(EvaluationContext::new());
        assert!(engine_empty.load_from_database(&db_empty).is_ok());
        assert!(engine_empty.active_dialog().is_none());

        let mut db_err_cond = LinkedDatabase::new().unwrap_or_default();
        db_err_cond.add_record(
            "Dialog",
            Record::with_fields(vec![
                FieldValue::String("ErrDlg".to_string()),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Short(300),
                FieldValue::Short(200),
                FieldValue::Short(3),
                FieldValue::String("Err".to_string()),
                FieldValue::String("Btn".to_string()),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        db_err_cond.add_record(
            "ControlCondition",
            Record::with_fields(vec![
                FieldValue::String("ErrDlg".to_string()),
                FieldValue::String("Btn".to_string()),
                FieldValue::String("Enable".to_string()),
                FieldValue::String("INVALID ===".to_string()),
            ]),
        );
        assert!(UiEngine::new(EvaluationContext::new())
            .load_from_database(&db_err_cond)
            .is_err());
    }

    /// Populates `File`, `FeatureComponents`, and `Feature` hierarchy rows in `db_feat`.
    fn populate_ui_database_files_and_features(db_feat: &mut LinkedDatabase) {
        let s = |v: &str| FieldValue::String(v.to_string());
        for (fk, comp, name, sz) in [
            ("F1", "C1", "app.exe", FieldValue::Long(131_072)),
            ("F2", "C2", "lib.dll", FieldValue::Short(16_384)),
            ("F3", "C3", "empty.dat", FieldValue::Null),
        ] {
            db_feat.add_record(
                "File",
                Record::with_fields(vec![s(fk), s(comp), s(name), sz]),
            );
        }
        db_feat.add_record("File", Record::with_fields(vec![FieldValue::Short(1)]));
        for (feat, comp) in [("RootFeat", "C1"), ("ChildFeat", "C2")] {
            db_feat.add_record(
                "FeatureComponents",
                Record::with_fields(vec![s(feat), s(comp)]),
            );
        }
        db_feat.add_record(
            "FeatureComponents",
            Record::with_fields(vec![FieldValue::Short(1)]),
        );
        for (feat, parent, title, desc, disp, lvl) in [
            (
                "RootFeat",
                None,
                Some("Core Runtime"),
                Some("Core runtime binaries"),
                1,
                FieldValue::Short(1),
            ),
            (
                "ChildFeat",
                Some("RootFeat"),
                None,
                None,
                2,
                FieldValue::Long(1),
            ),
            (
                "DisabledFeat",
                Some("OrphanParent"),
                Some("Optional SDK"),
                None,
                3,
                FieldValue::Null,
            ),
            (
                "AbsentFeat",
                None,
                Some("Debug Symbols"),
                None,
                4,
                FieldValue::Short(0),
            ),
        ] {
            db_feat.add_record(
                "Feature",
                Record::with_fields(vec![
                    s(feat),
                    parent.map_or(FieldValue::Null, s),
                    title.map_or(FieldValue::Null, s),
                    desc.map_or(FieldValue::Null, s),
                    FieldValue::Short(disp),
                    lvl,
                ]),
            );
        }
        db_feat.add_record("Feature", Record::with_fields(vec![FieldValue::Short(1)]));
    }

    /// Populates `db_feat` with `Property`, `Dialog`, `Control`, `File`, `FeatureComponents`, and `Feature` hierarchy rows.
    fn populate_ui_database_feature_hierarchy(db_feat: &mut LinkedDatabase) {
        let s = |v: &str| FieldValue::String(v.to_string());
        for (k, v) in [("ProductName", "FeatApp"), ("PreSetProp", "Ignored")] {
            db_feat.add_record("Property", Record::with_fields(vec![s(k), s(v)]));
        }
        db_feat.add_record("Property", Record::with_fields(vec![FieldValue::Short(1)]));
        db_feat.add_record(
            "Dialog",
            Record::with_fields(vec![
                s("CustomizeDlg"),
                FieldValue::Short(50),
                FieldValue::Short(50),
                FieldValue::Short(370),
                FieldValue::Short(270),
                FieldValue::Short(3),
                s("Custom Setup"),
                s("Tree"),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        for (ctrl, ctype, x, y, w, h, prop) in [
            (
                "Tree",
                "SelectionTree",
                25,
                85,
                175,
                115,
                Some("_BrowseProperty"),
            ),
            ("VolumeList", "VolumeCostList", 15, 35, 340, 180, None),
        ] {
            db_feat.add_record(
                "Control",
                Record::with_fields(vec![
                    s("CustomizeDlg"),
                    s(ctrl),
                    s(ctype),
                    FieldValue::Short(x),
                    FieldValue::Short(y),
                    FieldValue::Short(w),
                    FieldValue::Short(h),
                    FieldValue::Long(7),
                    prop.map_or(FieldValue::Null, s),
                    FieldValue::Null,
                    FieldValue::Null,
                    FieldValue::Null,
                ]),
            );
        }
        populate_ui_database_files_and_features(db_feat);
    }

    /// Tests `load_from_database` covering all `FieldValue` variants (`Short`, `Long`, `Null`),
    /// fallback defaults, invalid rows, and sequence ordering.
    #[test]
    fn test_ui_engine_load_from_database_coverage_matrix() {
        let mut db = LinkedDatabase::new().unwrap_or_default();
        populate_ui_database_field_matrix(&mut db);
        populate_ui_database_events_and_sequences(&mut db);

        let mut engine = UiEngine::new(EvaluationContext::new());
        assert!(engine.load_from_database(&db).is_ok());
        assert_eq!(
            engine.active_dialog().map(|d| d.name.as_str()),
            Some("DlgLong")
        );

        assert_ui_database_initial_dialog_fallbacks();

        let mut db_feat = LinkedDatabase::new().unwrap_or_default();
        populate_ui_database_feature_hierarchy(&mut db_feat);

        let mut ctx_feat = EvaluationContext::new();
        ctx_feat.set_property("PreSetProp", "Kept");
        let mut engine_feat = UiEngine::new(ctx_feat);
        assert!(engine_feat.load_from_database(&db_feat).is_ok());
        assert_eq!(
            engine_feat.context().get_property("ProductName"),
            Some("FeatApp")
        );
        assert_eq!(
            engine_feat.context().get_property("PreSetProp"),
            Some("Kept")
        );
        assert!(engine_feat
            .get_control_state("CustomizeDlg", "Tree")
            .is_some_and(|s| !s.tree_nodes.is_empty()));
        assert!(engine_feat
            .get_control_state("CustomizeDlg", "VolumeList")
            .is_some_and(|s| !s.volume_entries.is_empty()));
        engine_feat.control_states.clear();
        engine_feat.populate_features_from_database(&db_feat);

        let mut db_nodesc = LinkedDatabase::new().unwrap_or_default();
        db_nodesc.add_record(
            "Control",
            Record::with_fields(vec![
                FieldValue::String("BareDlg".to_string()),
                FieldValue::String("Next".to_string()),
                FieldValue::String("PushButton".to_string()),
                FieldValue::Short(10),
                FieldValue::Short(10),
                FieldValue::Short(50),
                FieldValue::Short(17),
                FieldValue::Long(3),
                FieldValue::Null,
                FieldValue::String("Next".to_string()),
                FieldValue::Null,
                FieldValue::Null,
            ]),
        );
        for (fk, sz) in [
            ("ZeroLongFile", FieldValue::Long(0)),
            ("ZeroShortFile", FieldValue::Short(0)),
        ] {
            db_nodesc.add_record(
                "File",
                Record::with_fields(vec![
                    FieldValue::String(fk.to_string()),
                    FieldValue::String("CompZero".to_string()),
                    FieldValue::String("z.txt".to_string()),
                    sz,
                ]),
            );
        }
        db_nodesc.add_record(
            "Feature",
            Record::with_fields(vec![
                FieldValue::String("BareFeat".to_string()),
                FieldValue::String(String::new()),
                FieldValue::String(String::new()),
                FieldValue::String(String::new()),
                FieldValue::Short(1),
                FieldValue::Short(200),
            ]),
        );
        let mut engine_nodesc = UiEngine::new(EvaluationContext::new());
        assert!(engine_nodesc.load_from_database(&db_nodesc).is_ok());
        assert!(engine_nodesc
            .context()
            .get_property("SelectionDescription")
            .is_some());
    }
}
