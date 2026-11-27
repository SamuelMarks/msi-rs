//! Immediate-Mode Desktop GUI Runtime & Input Event Dispatcher.
//!
//! Coordinates [`UiEngine`](crate::ui::engine::UiEngine), [`ImmediateLayoutMapper`](crate::ui::renderer::ImmediateLayoutMapper), [`SoftwareBuffer`](crate::ui::renderer::SoftwareBuffer), and
//! [`AccessibilityTree`] across frame rendering, keyboard tab navigation, pointer hit-testing,
//! and modal window lifecycle management.

use crate::error::Result;
use crate::ui::controls::{ControlDefinition, ControlType};
use crate::ui::engine::UiEngine;
use crate::ui::events::DialogReturnCode;
use crate::ui::layout::{FontMetrics, PixelRect};
use crate::ui::renderer::{
    DisplayBackendType, DrawCommand, ImmediateLayoutMapper, SoftwareBuffer, UiWidget,
};
use crate::ui::theme::{Color32, WizardStyle, WizardTheme};
use crate::ui::window::accessibility::{build_frame_accessibility, AccessibilityTree};
use crate::ui::window::{GuiInputEvent, WindowConfig, WindowLifecycleEvent};

/// Desktop GUI runtime coupling [`UiEngine`] state evaluation with immediate-mode rasterization.
#[derive(Debug)]
pub struct GuiDesktopRuntime {
    /// Core MSI dialog/control/property evaluation engine.
    engine: UiEngine,
    /// Immediate-mode DLU-to-pixel layout mapper.
    mapper: ImmediateLayoutMapper,
    /// Active visual wizard theme (`Mondo`, `InstallDir`, `FeatureTree`, `Minimal`).
    theme: WizardTheme,
    /// Desktop window geometry and title configuration.
    window_config: WindowConfig,
    /// Selected display presentation backend.
    display_backend: DisplayBackendType,
    /// Zero-based index of the currently focused interactive tab stop.
    pub(crate) focused_tab_index: usize,
    /// Semantic accessibility tree published during the most recent frame.
    accessibility_tree: AccessibilityTree,
}

impl GuiDesktopRuntime {
    /// Creates a new [`GuiDesktopRuntime`] for the given engine, theme, and display backend.
    ///
    /// # Arguments
    ///
    /// * `engine` - Initialized MSI [`UiEngine`] containing dialogs, controls, and properties.
    /// * `theme` - Visual [`WizardTheme`] preset governing fonts, banners, and colors.
    /// * `display_backend` - Target [`DisplayBackendType`] presentation mode.
    ///
    /// # Returns
    ///
    /// Configured [`GuiDesktopRuntime`] ready to render frames or process events.
    #[must_use]
    pub fn new(engine: UiEngine, theme: WizardTheme, display_backend: DisplayBackendType) -> Self {
        let font_metrics = FontMetrics::default();
        let mapper = ImmediateLayoutMapper::new(theme.clone(), font_metrics);
        let window_config = WindowConfig {
            width: theme.banner_width,
            height: 360,
            ..WindowConfig::default()
        };

        Self {
            engine,
            mapper,
            theme,
            window_config,
            display_backend,
            focused_tab_index: 0,
            accessibility_tree: AccessibilityTree::new(),
        }
    }

    /// Selects an effective [`DisplayBackendType`] given runtime display-server and TTY availability.
    ///
    /// - When [`DisplayBackendType::NativeWindow`] is requested, falls back to
    ///   [`DisplayBackendType::TerminalTui`] if no GUI display server is reachable but an interactive
    ///   TTY is attached, or to [`DisplayBackendType::SoftwareFramebuffer`] when headless.
    /// - When [`DisplayBackendType::TerminalTui`] is requested without an interactive TTY, falls back
    ///   to [`DisplayBackendType::SoftwareFramebuffer`].
    /// - [`DisplayBackendType::SoftwareFramebuffer`] is always available without external resources.
    ///
    /// # Arguments
    ///
    /// * `requested` - Preferred [`DisplayBackendType`] requested by CLI or configuration.
    /// * `display_server_available` - Whether a native window server (e.g., X11 `DISPLAY` or Win32 desktop) is reachable.
    /// * `tty_available` - Whether standard input/output are attached to an interactive terminal.
    ///
    /// # Returns
    ///
    /// Resolved [`DisplayBackendType`] guaranteed to operate in the detected environment.
    #[must_use]
    pub const fn select_backend_with_fallback(
        requested: DisplayBackendType,
        display_server_available: bool,
        tty_available: bool,
    ) -> DisplayBackendType {
        match requested {
            DisplayBackendType::NativeWindow => {
                if display_server_available {
                    DisplayBackendType::NativeWindow
                } else if tty_available {
                    DisplayBackendType::TerminalTui
                } else {
                    DisplayBackendType::SoftwareFramebuffer
                }
            }
            DisplayBackendType::TerminalTui => {
                if tty_available {
                    DisplayBackendType::TerminalTui
                } else {
                    DisplayBackendType::SoftwareFramebuffer
                }
            }
            DisplayBackendType::SoftwareFramebuffer => DisplayBackendType::SoftwareFramebuffer,
        }
    }

    /// Overrides the desktop window client width and/or height in pixels without altering theme banner layout.
    ///
    /// When either `width` or `height` is `Some`, marks `window_config.explicit_dimensions = true`
    /// so subsequent [`Self::render_frame`] calls preserve the caller-supplied window dimensions.
    ///
    /// # Arguments
    ///
    /// * `width` - Optional explicit client width in pixels.
    /// * `height` - Optional explicit client height in pixels.
    pub const fn set_window_dimensions(&mut self, width: Option<u32>, height: Option<u32>) {
        if let Some(w) = width {
            self.window_config.width = w;
            self.window_config.explicit_dimensions = true;
        }
        if let Some(h) = height {
            self.window_config.height = h;
            self.window_config.explicit_dimensions = true;
        }
    }

    /// Enforces modal MSI window sizing constraints on a requested resize dimension pair.
    ///
    /// # Arguments
    ///
    /// * `requested_width` - Candidate width in pixels requested by the window manager.
    /// * `requested_height` - Candidate height in pixels requested by the window manager.
    ///
    /// # Returns
    ///
    /// Constrained `(width, height)` pixel tuple (clamped to configured size when non-resizable).
    #[must_use]
    pub const fn enforce_window_constraints(
        &self,
        requested_width: u32,
        requested_height: u32,
    ) -> (u32, u32) {
        if self.window_config.resizable {
            (requested_width, requested_height)
        } else {
            (self.window_config.width, self.window_config.height)
        }
    }

    /// Processes a [`WindowLifecycleEvent`] and maps window close requests to dialog cancellation.
    ///
    /// # Arguments
    ///
    /// * `event` - Window lifecycle event delivered by the host presentation layer.
    ///
    /// # Returns
    ///
    /// `Some(DialogReturnCode)` if the lifecycle event terminates the modal wizard, or `None`.
    pub fn process_lifecycle_event(
        &mut self,
        event: WindowLifecycleEvent,
    ) -> Option<DialogReturnCode> {
        match event {
            WindowLifecycleEvent::ResizeRequested { width, height } => {
                let (w, h) = self.enforce_window_constraints(width, height);
                self.window_config.width = w;
                self.window_config.height = h;
                None
            }
            WindowLifecycleEvent::CloseRequested => {
                let cancel_pair = self
                    .engine
                    .active_dialog()
                    .and_then(|d| d.control_cancel.clone().map(|c| (d.name.clone(), c)));
                if let Some((dlg_name, ctrl_name)) = cancel_pair {
                    if let Ok(Some(code)) = self.engine.click_control(&dlg_name, &ctrl_name) {
                        return Some(code);
                    }
                }
                Some(DialogReturnCode::Exit)
            }
            WindowLifecycleEvent::Opened
            | WindowLifecycleEvent::Focused
            | WindowLifecycleEvent::Unfocused
            | WindowLifecycleEvent::Minimized
            | WindowLifecycleEvent::Restored => None,
        }
    }

    /// Returns an immutable reference to the active [`WindowConfig`].
    ///
    /// # Returns
    ///
    /// Reference to the current [`WindowConfig`].
    #[must_use]
    pub const fn window_config(&self) -> &WindowConfig {
        &self.window_config
    }

    /// Returns a mutable reference to the active [`WindowConfig`].
    ///
    /// # Returns
    ///
    /// Mutable reference to the current [`WindowConfig`].
    pub const fn window_config_mut(&mut self) -> &mut WindowConfig {
        &mut self.window_config
    }

    /// Returns the configured [`DisplayBackendType`].
    ///
    /// # Returns
    ///
    /// Active [`DisplayBackendType`] enum value.
    #[must_use]
    pub const fn display_backend(&self) -> DisplayBackendType {
        self.display_backend
    }

    /// Returns an immutable reference to the underlying [`UiEngine`].
    ///
    /// # Returns
    ///
    /// Reference to the [`UiEngine`] state machine.
    #[must_use]
    pub const fn engine(&self) -> &UiEngine {
        &self.engine
    }

    /// Returns a mutable reference to the underlying [`UiEngine`].
    ///
    /// # Returns
    ///
    /// Mutable reference to the [`UiEngine`] state machine.
    pub const fn engine_mut(&mut self) -> &mut UiEngine {
        &mut self.engine
    }

    /// Returns an immutable reference to the active [`WizardTheme`].
    ///
    /// # Returns
    ///
    /// Reference to the current [`WizardTheme`].
    #[must_use]
    pub const fn theme(&self) -> &WizardTheme {
        &self.theme
    }

    /// Returns an immutable reference to the latest frame's [`AccessibilityTree`].
    ///
    /// # Returns
    ///
    /// Reference to the current [`AccessibilityTree`].
    #[must_use]
    pub const fn accessibility_tree(&self) -> &AccessibilityTree {
        &self.accessibility_tree
    }

    /// Switches the runtime's visual style preset (`Mondo`, `InstallDir`, `FeatureTree`, `Minimal`).
    ///
    /// # Arguments
    ///
    /// * `style` - Target [`WizardStyle`] preset to apply.
    pub fn apply_style_preset(&mut self, style: WizardStyle) {
        self.theme = match style {
            WizardStyle::Mondo => WizardTheme::mondo(),
            WizardStyle::InstallDir => WizardTheme::install_dir(),
            WizardStyle::FeatureTree => WizardTheme::feature_tree(),
            WizardStyle::Minimal => WizardTheme {
                style: WizardStyle::Minimal,
                ..WizardTheme::mondo()
            },
        };
        self.mapper = ImmediateLayoutMapper::new(self.theme.clone(), FontMetrics::default());
    }

    /// Evaluates the active dialog into absolute pixel widgets, draw commands, focus rings, and accessibility nodes.
    ///
    /// # Returns
    ///
    /// Tuple `(dialog_bounds, widgets, draw_commands)` for the current frame.
    #[allow(
        clippy::cast_sign_loss,
        reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
    )]
    pub fn render_frame(&mut self) -> (PixelRect, Vec<(PixelRect, UiWidget)>, Vec<DrawCommand>) {
        if let Some(dlg) = self.engine.active_dialog().cloned() {
            if let Some(ref title_tmpl) = dlg.title {
                if let Ok(formatted) = self.engine.context().format_string(title_tmpl) {
                    self.window_config.title = formatted;
                }
            }
            if !self.window_config.resizable && !self.window_config.explicit_dimensions {
                let metrics = FontMetrics::default();
                let w_px = metrics.dlu_to_pixel_x(i32::from(dlg.width)) as u32;
                let h_px = metrics.dlu_to_pixel_y(i32::from(dlg.height)) as u32;
                if w_px > 0 && h_px > 0 {
                    self.window_config.width = w_px;
                    self.window_config.height = h_px;
                }
            }
        }

        let (bounds, widgets, mut draws) = self.mapper.map_active_dialog(
            &self.engine,
            i32::try_from(self.window_config.width).unwrap_or(i32::MAX),
            i32::try_from(self.window_config.height).unwrap_or(i32::MAX),
        );

        let (nodes, tab_stops) = build_frame_accessibility(
            &self.window_config.title,
            self.window_config.width,
            self.window_config.height,
            &widgets,
            self.focused_tab_index,
        );

        if let Some((_, focus_rect)) = tab_stops.get(self.focused_tab_index) {
            let expanded = PixelRect::new(
                focus_rect.x.saturating_sub(2),
                focus_rect.y.saturating_sub(2),
                focus_rect.width.saturating_add(4),
                focus_rect.height.saturating_add(4),
            );
            draws.push(DrawCommand::StrokeRect {
                rect: expanded,
                color: Color32::FOCUS_RING,
                width: 2.0,
            });
        }

        self.accessibility_tree.update_nodes(nodes);
        (bounds, widgets, draws)
    }

    /// Rasterizes the active dialog and window frame into a pure-Rust RGBA [`SoftwareBuffer`].
    ///
    /// # Returns
    ///
    /// Populated [`SoftwareBuffer`] containing the rendered dialog pixels and outer window border.
    pub fn render_software_buffer(&mut self) -> SoftwareBuffer {
        let (_bounds, _widgets, draws) = self.render_frame();
        let width = self.window_config.width;
        let height = self.window_config.height;
        let mut buffer = SoftwareBuffer::new(width, height);
        buffer.clear(Color32::from_rgb(236, 239, 244));
        buffer.render_commands(&draws);
        let w_i32 = i32::try_from(width).unwrap_or(0);
        let h_i32 = i32::try_from(height).unwrap_or(0);
        if w_i32 > 1 && h_i32 > 1 {
            buffer.stroke_rect(
                PixelRect::new(0, 0, w_i32, h_i32),
                Color32::from_rgb(172, 178, 190),
            );
        }
        buffer
    }

    /// Dispatches a single [`GuiInputEvent`] against the active dialog and updates control/property state.
    ///
    /// # Arguments
    ///
    /// * `event` - User keyboard, mouse, or programmatic control event.
    ///
    /// # Returns
    ///
    /// `Ok(Some(DialogReturnCode))` if the event triggered dialog completion, or `Ok(None)`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if control event dispatch or condition evaluation fails.
    pub fn process_event(&mut self, event: GuiInputEvent) -> Result<Option<DialogReturnCode>> {
        let Some(dlg) = self.engine.active_dialog().cloned() else {
            return Ok(None);
        };
        let active_dlg = dlg.name.clone();

        match event {
            GuiInputEvent::TabNext => {
                let count = self.get_interactive_control_count(&active_dlg);
                if count > 0 {
                    self.focused_tab_index = self
                        .focused_tab_index
                        .saturating_add(1)
                        .checked_rem(count)
                        .unwrap_or(0);
                }
                Ok(None)
            }
            GuiInputEvent::TabPrev => {
                let count = self.get_interactive_control_count(&active_dlg);
                if count > 0 {
                    self.focused_tab_index = if self.focused_tab_index == 0 {
                        count.saturating_sub(1)
                    } else {
                        self.focused_tab_index.saturating_sub(1)
                    };
                }
                Ok(None)
            }
            GuiInputEvent::SubmitDefault => {
                if let Some(ctrl_name) = dlg.control_default {
                    return self.engine.click_control(&active_dlg, &ctrl_name);
                }
                Ok(None)
            }
            GuiInputEvent::CancelEscape => {
                if let Some(ctrl_name) = dlg.control_cancel {
                    return self.engine.click_control(&active_dlg, &ctrl_name);
                }
                Ok(Some(DialogReturnCode::Exit))
            }
            GuiInputEvent::MouseClick { x, y } => self.handle_mouse_click(&dlg, x, y),
            GuiInputEvent::TextInput(ch) => {
                self.append_char_to_focused_edit(&active_dlg, ch)?;
                Ok(None)
            }
            GuiInputEvent::TextBackspace => {
                self.backspace_focused_edit(&active_dlg)?;
                Ok(None)
            }
            GuiInputEvent::ValueChange { control, value } => {
                self.engine
                    .update_control_value(&active_dlg, &control, &value)?;
                Ok(None)
            }
            GuiInputEvent::ToggleCheckBox { control } => {
                self.engine.toggle_checkbox(&active_dlg, &control)?;
                Ok(None)
            }
            GuiInputEvent::SelectRadio { group, value } => {
                self.engine
                    .select_radio_button(&active_dlg, &group, &value)?;
                Ok(None)
            }
            GuiInputEvent::Scroll { .. } => Ok(None),
            GuiInputEvent::BrowsePath {
                control_or_property,
                selected_path,
            } => {
                if self
                    .engine
                    .get_control_state(&active_dlg, &control_or_property)
                    .is_some()
                {
                    self.engine.update_control_value(
                        &active_dlg,
                        &control_or_property,
                        &selected_path,
                    )?;
                } else {
                    self.engine
                        .context_mut()
                        .set_property(&control_or_property, &selected_path);
                }
                Ok(None)
            }
        }
    }

    /// Hit-tests a client-space mouse click `(x, y)` against visible interactive controls.
    ///
    /// # Arguments
    ///
    /// * `dlg` - Active [`crate::ui::engine::DialogDefinition`].
    /// * `x` - Horizontal click coordinate in client pixels.
    /// * `y` - Vertical click coordinate in client pixels.
    ///
    /// # Returns
    ///
    /// `Ok(Some(DialogReturnCode))` if a clicked button ended the dialog, or `Ok(None)`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if the activated control's event handler fails.
    fn handle_mouse_click(
        &mut self,
        dlg: &crate::ui::engine::DialogDefinition,
        x: i32,
        y: i32,
    ) -> Result<Option<DialogReturnCode>> {
        let metrics = FontMetrics::default();
        let dlg_w = metrics.dlu_to_pixel_x(i32::from(dlg.width));
        let dlg_h = metrics.dlu_to_pixel_y(i32::from(dlg.height));
        let dialog_bounds = PixelRect::new(0, 0, dlg_w, dlg_h).apply_centering(
            i32::try_from(self.window_config.width).unwrap_or(dlg_w),
            i32::try_from(self.window_config.height).unwrap_or(dlg_h),
            dlg.h_centering,
            dlg.v_centering,
        );

        let controls: Vec<ControlDefinition> = self.engine.get_dialog_controls(&dlg.name).to_vec();

        for ctrl in controls {
            let rel = ctrl.rect().to_pixel_rect(&metrics);
            let bounds = PixelRect::new(
                dialog_bounds.x.saturating_add(rel.x),
                dialog_bounds.y.saturating_add(rel.y),
                rel.width,
                rel.height,
            );
            if x >= bounds.x
                && x <= bounds.x.saturating_add(bounds.width)
                && y >= bounds.y
                && y <= bounds.y.saturating_add(bounds.height)
            {
                match ctrl.control_type() {
                    ControlType::CheckBox => {
                        self.engine.toggle_checkbox(&dlg.name, ctrl.control())?;
                        return Ok(None);
                    }
                    ControlType::RadioButtonGroup => {
                        let val = ctrl.text_template().unwrap_or("1").to_string();
                        self.engine
                            .select_radio_button(&dlg.name, ctrl.control(), &val)?;
                        return Ok(None);
                    }
                    _ => return self.engine.click_control(&dlg.name, ctrl.control()),
                }
            }
        }
        Ok(None)
    }

    /// Reads the current text of the focused `Edit` control, if an `Edit` control is focused.
    ///
    /// # Arguments
    ///
    /// * `active_dlg` - Active dialog identifier.
    ///
    /// # Returns
    ///
    /// `Some((control_name, current_text))` if the focused tab stop is an `Edit` control.
    fn focused_edit_text(&self, active_dlg: &str) -> Option<(String, String)> {
        let ctrl_def = self.get_interactive_control_at_index(active_dlg, self.focused_tab_index)?;
        if ctrl_def.control_type() != ControlType::Edit {
            return None;
        }
        let current = self
            .engine
            .get_control_state(active_dlg, ctrl_def.control())
            .map_or_else(
                || ctrl_def.text_template().unwrap_or("").to_string(),
                |s| s.current_text.clone(),
            );
        Some((ctrl_def.control().to_string(), current))
    }

    /// Appends `ch` to the currently focused `Edit` control, if any.
    ///
    /// # Arguments
    ///
    /// * `active_dlg` - Active dialog identifier.
    /// * `ch` - Character to append.
    ///
    /// # Returns
    ///
    /// `Ok(())` once updated.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if condition re-evaluation fails.
    fn append_char_to_focused_edit(&mut self, active_dlg: &str, ch: char) -> Result<()> {
        if let Some((ctrl_name, mut current)) = self.focused_edit_text(active_dlg) {
            current.push(ch);
            self.engine
                .update_control_value(active_dlg, &ctrl_name, &current)?;
        }
        Ok(())
    }

    /// Deletes the trailing character of the currently focused `Edit` control, if any.
    ///
    /// # Arguments
    ///
    /// * `active_dlg` - Active dialog identifier.
    ///
    /// # Returns
    ///
    /// `Ok(())` once updated.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if condition re-evaluation fails.
    fn backspace_focused_edit(&mut self, active_dlg: &str) -> Result<()> {
        if let Some((ctrl_name, mut current)) = self.focused_edit_text(active_dlg) {
            current.pop();
            self.engine
                .update_control_value(active_dlg, &ctrl_name, &current)?;
        }
        Ok(())
    }

    /// Executes a deterministic immediate-mode event loop over an input event sequence.
    ///
    /// Renders an initial [`SoftwareBuffer`] frame, processes each [`GuiInputEvent`] sequentially
    /// while re-rasterizing the software frame after every state transition, and returns as soon
    /// as a [`DialogReturnCode`] terminates the wizard or all events are consumed.
    ///
    /// # Arguments
    ///
    /// * `events` - Ordered sequence of [`GuiInputEvent`] values to dispatch.
    ///
    /// # Returns
    ///
    /// `Ok(Some(DialogReturnCode))` if a dialog exit action fired, or `Ok(None)` when `events` exhausted.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if any dispatched control event or action fails.
    pub fn run_event_loop(
        &mut self,
        events: impl IntoIterator<Item = GuiInputEvent>,
    ) -> Result<Option<DialogReturnCode>> {
        let event_vec: Vec<GuiInputEvent> = events.into_iter().collect();
        self.run_event_loop_slice(&event_vec)
    }

    /// Non-generic slice runner backing [`Self::run_event_loop`].
    ///
    /// # Arguments
    ///
    /// * `events` - Slice of [`GuiInputEvent`] values to dispatch sequentially.
    ///
    /// # Returns
    ///
    /// `Ok(Some(DialogReturnCode))` on wizard termination, or `Ok(None)` if all events finished.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if event processing fails.
    fn run_event_loop_slice(
        &mut self,
        events: &[GuiInputEvent],
    ) -> Result<Option<DialogReturnCode>> {
        self.process_lifecycle_event(WindowLifecycleEvent::Opened);
        self.process_lifecycle_event(WindowLifecycleEvent::Focused);

        let _initial_buf = self.render_software_buffer();

        for event in events {
            if let Some(code) = self.process_event(event.clone())? {
                self.process_lifecycle_event(WindowLifecycleEvent::CloseRequested);
                return Ok(Some(code));
            }
            let _next_buf = self.render_software_buffer();
        }

        self.process_lifecycle_event(WindowLifecycleEvent::CloseRequested);
        Ok(None)
    }

    /// Counts visible, enabled interactive controls participating in tab-stop order on `dialog`.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Dialog identifier to inspect.
    ///
    /// # Returns
    ///
    /// Number of focusable controls in `dialog`.
    fn get_interactive_control_count(&self, dialog: &str) -> usize {
        let mut count = 0_usize;
        for ctrl in self.engine.get_dialog_controls(dialog) {
            if self.is_control_tab_stop(dialog, ctrl) {
                count = count.saturating_add(1);
            }
        }
        count
    }

    /// Retrieves the interactive control definition at zero-based tab-stop `target_idx`.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Dialog identifier to inspect.
    /// * `target_idx` - Zero-based tab-stop index.
    ///
    /// # Returns
    ///
    /// `Some(ControlDefinition)` at `target_idx`, or `None` if `target_idx` is out of bounds.
    pub(crate) fn get_interactive_control_at_index(
        &self,
        dialog: &str,
        target_idx: usize,
    ) -> Option<ControlDefinition> {
        let mut current_idx = 0;
        for ctrl in self.engine.get_dialog_controls(dialog) {
            if self.is_control_tab_stop(dialog, ctrl) {
                if current_idx == target_idx {
                    return Some(ctrl.clone());
                }
                current_idx = current_idx.saturating_add(1);
            }
        }
        None
    }

    /// Checks whether `ctrl` is currently visible, enabled, and keyboard-interactive.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Parent dialog identifier.
    /// * `ctrl` - Candidate control definition.
    ///
    /// # Returns
    ///
    /// `true` if `ctrl` accepts keyboard tab focus.
    fn is_control_tab_stop(&self, dialog: &str, ctrl: &ControlDefinition) -> bool {
        let is_interactive = matches!(
            ctrl.control_type(),
            ControlType::PushButton
                | ControlType::CheckBox
                | ControlType::Edit
                | ControlType::RadioButtonGroup
        );
        let state = self.engine.get_control_state(dialog, ctrl.control());
        let (is_enabled, is_visible) = state.map_or_else(
            || (ctrl.is_enabled_by_default(), ctrl.is_visible_by_default()),
            |s| (s.is_enabled, s.is_visible),
        );
        is_interactive && is_enabled && is_visible
    }
}
