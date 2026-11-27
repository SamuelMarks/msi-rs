//! Alternative Terminal TUI Backend (`msi-gui-tui`).
//!
//! Grounded directly in POSIX terminal standards, ANSI/VT100 cell-grid rendering, and Windows Installer SDK specifications:
//! - Headless interactive terminal text wizard backed by the exact same `msi-ui-core` state machine.
//! - Keyboard navigation: `Tab` / `BackTab` focus cycles, `Enter` default action, `Escape` cancel dialog, `Space` toggle.
//! - Box-drawing character borders, progress bars, edit fields, and focus highlighting.

use crate::error::Result;
use crate::ui::controls::{ControlDefinition, ControlRuntimeState, ControlType};
use crate::ui::engine::{DialogDefinition, UiEngine};
use crate::ui::events::DialogReturnCode;

/// Terminal keyboard input event for driving TUI wizard interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TuiKey {
    /// Forward tab navigation to next control.
    Tab,
    /// Reverse tab navigation to previous control (`Shift+Tab`).
    BackTab,
    /// Enter / Return key triggering default or focused action.
    Enter,
    /// Escape key triggering cancel action.
    Escape,
    /// Space key toggling checkbox or radio selection.
    Space,
    /// Up arrow navigation.
    Up,
    /// Down arrow navigation.
    Down,
    /// Left arrow navigation.
    Left,
    /// Right arrow navigation.
    Right,
    /// Printable character input for text edit boxes.
    Char(char),
    /// Function key (F1 through F12).
    F(u8),
    /// Home navigation key.
    Home,
    /// End navigation key.
    End,
    /// Page Up navigation key.
    PageUp,
    /// Page Down navigation key.
    PageDown,
    /// Backspace deletion key.
    Backspace,
}

/// Terminal input and window events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalEvent {
    /// Keyboard key press event.
    Key(TuiKey),
    /// Terminal window resize event.
    Resize {
        /// Updated number of columns.
        cols: u16,
        /// Updated number of rows.
        rows: u16,
    },
}

/// ANSI terminal controller generating standard escape sequences for raw mode and screen switching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TerminalController;

impl TerminalController {
    /// ANSI sequence to enter the alternate screen buffer.
    pub const ENTER_ALTERNATE_SCREEN: &'static str = "\x1b[?1049h";
    /// ANSI sequence to leave the alternate screen buffer and return to user shell.
    pub const LEAVE_ALTERNATE_SCREEN: &'static str = "\x1b[?1049l";
    /// ANSI sequence to hide terminal cursor.
    pub const HIDE_CURSOR: &'static str = "\x1b[?25l";
    /// ANSI sequence to show terminal cursor.
    pub const SHOW_CURSOR: &'static str = "\x1b[?25h";
    /// ANSI sequence to clear the screen and home the cursor.
    pub const CLEAR_SCREEN: &'static str = "\x1b[2J\x1b[H";

    /// Generates ANSI sequence to position cursor at zero-based coordinates `(col, row)`.
    ///
    /// # Arguments
    ///
    /// * `col` - Zero-based column index.
    /// * `row` - Zero-based row index.
    ///
    /// # Returns
    ///
    /// Formatted ANSI cursor positioning string.
    #[must_use]
    pub fn move_cursor(col: u16, row: u16) -> String {
        format!("\x1b[{};{}H", row.saturating_add(1), col.saturating_add(1))
    }

    /// Parses a raw ANSI byte sequence into a [`TuiKey`] and the number of consumed bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw byte buffer received from stdin.
    ///
    /// # Returns
    ///
    /// Tuple of `(TuiKey, consumed_byte_count)` if a valid key was parsed, or `None`.
    #[must_use]
    pub const fn parse_key(bytes: &[u8]) -> Option<(TuiKey, usize)> {
        match bytes {
            [b'\t', ..] => Some((TuiKey::Tab, 1)),
            [b'\r' | b'\n', ..] => Some((TuiKey::Enter, 1)),
            [b' ', ..] => Some((TuiKey::Space, 1)),
            [0x1B, b'[', code, ..] => match *code {
                b'A' => Some((TuiKey::Up, 3)),
                b'B' => Some((TuiKey::Down, 3)),
                b'C' => Some((TuiKey::Right, 3)),
                b'D' => Some((TuiKey::Left, 3)),
                b'Z' => Some((TuiKey::BackTab, 3)),
                _ => Some((TuiKey::Escape, 1)),
            },
            [0x1B, ..] => Some((TuiKey::Escape, 1)),
            [b, ..] if b.is_ascii_graphic() => Some((TuiKey::Char(*b as char), 1)),
            _ => None,
        }
    }
}

/// RAII terminal safety guard ensuring cursor visibility and alternate screen teardown on panic.
#[derive(Debug, Default)]
pub struct TerminalSafetyGuard {
    /// Active state flag.
    active: bool,
}

impl TerminalSafetyGuard {
    /// Creates a new active [`TerminalSafetyGuard`].
    ///
    /// # Returns
    ///
    /// A new [`TerminalSafetyGuard`].
    #[must_use]
    pub const fn new() -> Self {
        Self { active: true }
    }

    /// Disarms the guard, indicating clean manual teardown.
    pub const fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TerminalSafetyGuard {
    fn drop(&mut self) {
        if self.active {
            let mut stdout = std::io::stdout();
            drop(std::io::Write::write_all(
                &mut stdout,
                TerminalController::SHOW_CURSOR.as_bytes(),
            ));
            drop(std::io::Write::write_all(
                &mut stdout,
                TerminalController::LEAVE_ALTERNATE_SCREEN.as_bytes(),
            ));
            drop(std::io::Write::flush(&mut stdout));
        }
    }
}

/// In-memory terminal character grid canvas for text UI rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalBuffer {
    /// Width in character columns.
    pub width: u16,
    /// Height in character rows.
    pub height: u16,
    /// Character grid cells.
    pub cells: Vec<char>,
}

impl TerminalBuffer {
    /// Creates a new [`TerminalBuffer`] filled with space characters.
    ///
    /// # Arguments
    ///
    /// * `width` - Grid columns.
    /// * `height` - Grid rows.
    ///
    /// # Returns
    ///
    /// A new [`TerminalBuffer`].
    #[must_use]
    pub fn new(width: u16, height: u16) -> Self {
        let size = (width as usize).saturating_mul(height as usize);
        Self {
            width,
            height,
            cells: vec![' '; size],
        }
    }

    /// Sets a character at grid coordinates `(x, y)` if within boundaries.
    ///
    /// # Arguments
    ///
    /// * `x` - Horizontal coordinate in dialog units or pixels.
    /// * `y` - Vertical coordinate in dialog units or pixels.
    /// * `ch` - Unicode character to inspect or render.
    pub fn set_char(&mut self, x: u16, y: u16, ch: char) {
        if x < self.width && y < self.height {
            let idx = (y as usize)
                .saturating_mul(self.width as usize)
                .saturating_add(x as usize);
            crate::error::slice_set(self.cells.as_mut(), idx, ch);
        }
    }

    /// Writes a horizontal string at `(x, y)`.
    ///
    /// # Arguments
    ///
    /// * `x` - Horizontal coordinate in dialog units or pixels.
    /// * `y` - Vertical coordinate in dialog units or pixels.
    /// * `text` - Display text or template string.
    pub fn draw_string(&mut self, x: u16, y: u16, text: &str) {
        for (i, ch) in text.chars().enumerate() {
            let col = x.saturating_add(u16::try_from(i).unwrap_or(u16::MAX));
            self.set_char(col, y, ch);
        }
    }

    /// Draws an outlined box using Unicode box-drawing characters.
    ///
    /// # Arguments
    ///
    /// * `x` - Horizontal coordinate in dialog units or pixels.
    /// * `y` - Vertical coordinate in dialog units or pixels.
    /// * `w` - Width in dialog units or pixels.
    /// * `h` - Height in dialog units or pixels.
    /// * `title` - Dialog or window title string.
    pub fn draw_box(&mut self, x: u16, y: u16, w: u16, h: u16, title: Option<&str>) {
        if w < 2 || h < 2 {
            return;
        }

        // Corners
        self.set_char(x, y, '┌');
        self.set_char(x.saturating_add(w).saturating_sub(1), y, '┐');
        self.set_char(x, y.saturating_add(h).saturating_sub(1), '└');
        self.set_char(
            x.saturating_add(w).saturating_sub(1),
            y.saturating_add(h).saturating_sub(1),
            '┘',
        );

        // Horizontal borders
        for col in x.saturating_add(1)..x.saturating_add(w).saturating_sub(1) {
            self.set_char(col, y, '─');
            self.set_char(col, y.saturating_add(h).saturating_sub(1), '─');
        }

        // Vertical borders
        for row in y.saturating_add(1)..y.saturating_add(h).saturating_sub(1) {
            self.set_char(x, row, '│');
            self.set_char(x.saturating_add(w).saturating_sub(1), row, '│');
        }

        // Title text centered on top border
        if let Some(t) = title {
            let title_fmt = format!(" {t} ");
            let title_len = u16::try_from(title_fmt.len()).unwrap_or(u16::MAX);
            let start_x = x.saturating_add(w.saturating_sub(title_len) / 2);
            self.draw_string(start_x, y, &title_fmt);
        }
    }

    /// Converts the character buffer into a multiline formatted string for terminal output.
    ///
    /// # Returns
    ///
    /// Newline-delimited UTF-8 grid snapshot of size `height` rows by `width` columns.
    #[must_use]
    pub fn render_to_string(&self) -> String {
        let mut out =
            String::with_capacity((self.width as usize + 1).saturating_mul(self.height as usize));
        for row in 0..self.height {
            for col in 0..self.width {
                let idx = (row as usize)
                    .saturating_mul(self.width as usize)
                    .saturating_add(col as usize);
                out.push(self.cells.get(idx).copied().unwrap_or_default());
            }
            out.push('\n');
        }
        out
    }
}

/// Interactive terminal wizard controller backed by [`UiEngine`].
#[derive(Debug)]
pub struct TerminalWizard {
    /// Underlying headless UI state machine.
    engine: UiEngine,
    /// Currently focused control index within the active dialog.
    focused_index: usize,
    /// Vertical scroll offset for scrollable controls (lines).
    scroll_offset: usize,
    /// Cursor character index within the active edit field.
    cursor_pos: usize,
    /// Whether the real-time live diagnostics log view is toggled open (F2).
    diagnostics_log_open: bool,
    /// Real-time step description text displayed during installation progress.
    action_text: Option<String>,
}

impl TerminalWizard {
    /// Creates a new [`TerminalWizard`] wrapping a [`UiEngine`].
    ///
    /// # Arguments
    ///
    /// * `engine` - Pre-configured [`UiEngine`].
    ///
    /// # Returns
    ///
    /// A new [`TerminalWizard`].
    #[must_use]
    pub fn new(engine: UiEngine) -> Self {
        let focused_index = engine.active_dialog().map_or(0, |dlg| {
            engine
                .get_dialog_controls(&dlg.name)
                .iter()
                .position(|c| c.control() == dlg.control_first)
                .unwrap_or(0)
        });
        Self {
            engine,
            focused_index,
            scroll_offset: 0,
            cursor_pos: 0,
            diagnostics_log_open: false,
            action_text: None,
        }
    }

    /// Returns a reference to the underlying [`UiEngine`].
    ///
    /// # Returns
    ///
    /// Immutable reference to the inner [`UiEngine`] state machine.
    #[must_use]
    pub const fn engine(&self) -> &UiEngine {
        &self.engine
    }

    /// Returns a mutable reference to the underlying [`UiEngine`].
    ///
    /// # Returns
    ///
    /// Mutable reference to the inner [`UiEngine`] state machine.
    pub const fn engine_mut(&mut self) -> &mut UiEngine {
        &mut self.engine
    }

    /// Returns whether the diagnostics log view is toggled open.
    ///
    /// # Returns
    ///
    /// `true` if the `F2` live diagnostics overlay is currently displayed.
    #[must_use]
    pub const fn is_diagnostics_log_open(&self) -> bool {
        self.diagnostics_log_open
    }

    /// Toggles the diagnostics log view.
    pub const fn toggle_diagnostics_log(&mut self) {
        self.diagnostics_log_open = !self.diagnostics_log_open;
    }

    /// Sets the real-time action description text.
    ///
    /// # Arguments
    ///
    /// * `text` - Action description string (e.g. `"Installing service MySQL..."`).
    pub fn set_action_text(&mut self, text: impl Into<String>) {
        self.action_text = Some(text.into());
    }

    /// Returns the current real-time action description text, if set.
    ///
    /// # Returns
    ///
    /// `Some(&str)` if found, or `None` if absent.
    #[must_use]
    pub fn action_text(&self) -> Option<&str> {
        self.action_text.as_deref()
    }

    /// Returns the active vertical scroll offset.
    ///
    /// # Returns
    ///
    /// Zero-based top line offset applied to scrollable license/text boxes.
    #[must_use]
    pub const fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    /// Sets the vertical scroll offset.
    ///
    /// # Arguments
    ///
    /// * `offset` - Vertical scroll offset in lines.
    pub const fn set_scroll_offset(&mut self, offset: usize) {
        self.scroll_offset = offset;
    }

    /// Returns the current text cursor position within the active edit control.
    ///
    /// # Returns
    ///
    /// Zero-based character index of the insertion caret within the focused edit field.
    #[must_use]
    pub const fn cursor_pos(&self) -> usize {
        self.cursor_pos
    }

    /// Processes keyboard input, updating control focus or triggering dialog events.
    ///
    /// # Arguments
    ///
    /// * `key` - Pressed [`TuiKey`].
    ///
    /// # Returns
    ///
    /// `Some(DialogReturnCode)` if installer execution finishes, or `None` if interaction continues.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] on event execution failure.
    pub fn handle_key(&mut self, key: TuiKey) -> Result<Option<DialogReturnCode>> {
        let Some(dialog) = self.engine.active_dialog().cloned() else {
            return Ok(None);
        };
        let controls = self.engine.get_dialog_controls(&dialog.name).to_vec();
        if controls.is_empty() {
            return Ok(None);
        }

        match key {
            TuiKey::Tab => {
                self.focused_index = self
                    .focused_index
                    .saturating_add(1)
                    .checked_rem(controls.len())
                    .unwrap_or(0);
                self.cursor_pos = 0;
                Ok(None)
            }
            TuiKey::BackTab => {
                self.focused_index = if self.focused_index == 0 {
                    controls.len().saturating_sub(1)
                } else {
                    self.focused_index.saturating_sub(1)
                };
                self.cursor_pos = 0;
                Ok(None)
            }
            TuiKey::Enter => self.handle_enter_key(&dialog, &controls),
            TuiKey::Escape => {
                if let Some(ref cancel_name) = dialog.control_cancel {
                    self.engine.click_control(&dialog.name, cancel_name)
                } else {
                    Ok(None)
                }
            }
            TuiKey::Space => self.handle_space_key(&dialog.name, controls.get(self.focused_index)),
            TuiKey::Char(c) => {
                self.handle_edit_char(&dialog.name, controls.get(self.focused_index), c)?;
                Ok(None)
            }
            TuiKey::Backspace => {
                self.handle_edit_backspace(&dialog.name, controls.get(self.focused_index))?;
                Ok(None)
            }
            TuiKey::Left | TuiKey::Right | TuiKey::Home | TuiKey::End => {
                self.handle_cursor_motion(key, &dialog.name, controls.get(self.focused_index));
                Ok(None)
            }
            TuiKey::Up | TuiKey::Down => {
                self.handle_vertical_key(
                    key == TuiKey::Up,
                    &dialog.name,
                    controls.get(self.focused_index),
                )?;
                Ok(None)
            }
            TuiKey::PageUp => {
                self.scroll_offset = self.scroll_offset.saturating_sub(10);
                Ok(None)
            }
            TuiKey::PageDown => {
                self.scroll_offset = self.scroll_offset.saturating_add(10);
                Ok(None)
            }
            TuiKey::F(2) => {
                self.toggle_diagnostics_log();
                Ok(None)
            }
            TuiKey::F(_) => Ok(None),
        }
    }

    /// Dispatches `Enter` on the focused button or default dialog button.
    ///
    /// # Arguments
    ///
    /// * `dialog` - Snapshot of the currently active dialog definition.
    /// * `controls` - Ordered controls belonging to `dialog`.
    ///
    /// # Returns
    ///
    /// Optional completion [`DialogReturnCode`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if control click dispatch fails.
    fn handle_enter_key(
        &mut self,
        dialog: &DialogDefinition,
        controls: &[ControlDefinition],
    ) -> Result<Option<DialogReturnCode>> {
        let target_ctrl = controls.get(self.focused_index).map_or_else(
            || dialog.control_default.as_deref().unwrap_or(""),
            |ctrl| {
                if ctrl.control_type() == ControlType::PushButton {
                    ctrl.control()
                } else {
                    dialog
                        .control_default
                        .as_deref()
                        .unwrap_or_else(|| ctrl.control())
                }
            },
        );
        if target_ctrl.is_empty() {
            return Ok(None);
        }
        self.scroll_offset = 0;
        self.cursor_pos = 0;
        let prev_dlg = dialog.name.clone();
        let res = self.engine.click_control(&dialog.name, target_ctrl)?;
        if let Some(d) = self.engine.active_dialog().filter(|d| d.name != prev_dlg) {
            self.focused_index = self
                .engine
                .get_dialog_controls(&d.name)
                .iter()
                .position(|c| c.control() == d.control_first)
                .unwrap_or(0);
        }
        Ok(res)
    }

    /// Dispatches `Space` on a focused checkbox, radio button, or push button.
    ///
    /// # Arguments
    ///
    /// * `dialog_name` - Name of the active dialog.
    /// * `focused` - Focused control definition if `focused_index` is in bounds.
    ///
    /// # Returns
    ///
    /// Optional completion [`DialogReturnCode`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if toggling or clicking fails.
    fn handle_space_key(
        &mut self,
        dialog_name: &str,
        focused: Option<&ControlDefinition>,
    ) -> Result<Option<DialogReturnCode>> {
        if let Some(ctrl) = focused {
            match ctrl.control_type() {
                ControlType::CheckBox => {
                    self.engine.toggle_checkbox(dialog_name, ctrl.control())?;
                }
                ControlType::RadioButtonGroup => {
                    let val = ctrl.text_template().unwrap_or("").to_string();
                    self.engine
                        .select_radio_button(dialog_name, ctrl.control(), &val)?;
                }
                ControlType::PushButton => {
                    return self.engine.click_control(dialog_name, ctrl.control());
                }
                _ => {}
            }
        }
        Ok(None)
    }

    /// Inserts printable character `c` into a focused `Edit` control.
    ///
    /// # Arguments
    ///
    /// * `dialog_name` - Name of the active dialog.
    /// * `focused` - Focused control definition if `focused_index` is in bounds.
    /// * `c` - Character to insert at `self.cursor_pos`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if updating the bound property fails.
    fn handle_edit_char(
        &mut self,
        dialog_name: &str,
        focused: Option<&ControlDefinition>,
        c: char,
    ) -> Result<()> {
        if let Some(ctrl) = focused.filter(|ct| ct.control_type() == ControlType::Edit) {
            let mut new_text = self
                .engine
                .get_control_state(dialog_name, ctrl.control())
                .map_or_else(
                    || ctrl.text_template().unwrap_or("").to_string(),
                    |s| s.current_text.clone(),
                );
            if self.cursor_pos >= new_text.len() {
                new_text.push(c);
                self.cursor_pos = new_text.len();
            } else {
                new_text.insert(self.cursor_pos, c);
                self.cursor_pos = self.cursor_pos.saturating_add(1);
            }
            self.engine
                .update_control_value(dialog_name, ctrl.control(), &new_text)?;
        }
        Ok(())
    }

    /// Deletes the character preceding `self.cursor_pos` in a focused `Edit` control.
    ///
    /// # Arguments
    ///
    /// * `dialog_name` - Name of the active dialog.
    /// * `focused` - Focused control definition if `focused_index` is in bounds.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if updating the bound property fails.
    fn handle_edit_backspace(
        &mut self,
        dialog_name: &str,
        focused: Option<&ControlDefinition>,
    ) -> Result<()> {
        if let Some(ctrl) = focused.filter(|ct| ct.control_type() == ControlType::Edit) {
            let mut new_text = self
                .engine
                .get_control_state(dialog_name, ctrl.control())
                .map_or_else(
                    || ctrl.text_template().unwrap_or("").to_string(),
                    |s| s.current_text.clone(),
                );
            if self.cursor_pos > 0 && !new_text.is_empty() {
                let remove_idx = self
                    .cursor_pos
                    .saturating_sub(1)
                    .min(new_text.len().saturating_sub(1));
                new_text.remove(remove_idx);
                self.cursor_pos = remove_idx;
                self.engine
                    .update_control_value(dialog_name, ctrl.control(), &new_text)?;
            }
        }
        Ok(())
    }

    /// Adjusts `cursor_pos` and `scroll_offset` for `Left`, `Right`, `Home`, and `End` keys.
    ///
    /// # Arguments
    ///
    /// * `key` - Navigation key (`Left`, `Right`, `Home`, or `End`).
    /// * `dialog_name` - Name of the active dialog.
    /// * `focused` - Focused control definition if `focused_index` is in bounds.
    fn handle_cursor_motion(
        &mut self,
        key: TuiKey,
        dialog_name: &str,
        focused: Option<&ControlDefinition>,
    ) {
        match key {
            TuiKey::Left => {
                if self.cursor_pos > 0 {
                    self.cursor_pos = self.cursor_pos.saturating_sub(1);
                }
            }
            TuiKey::Right => {
                if let Some(ctrl) = focused {
                    let len = self
                        .engine
                        .get_control_state(dialog_name, ctrl.control())
                        .map_or_else(
                            || ctrl.text_template().map_or(0, str::len),
                            |s| s.current_text.len(),
                        );
                    if self.cursor_pos < len {
                        self.cursor_pos = self.cursor_pos.saturating_add(1);
                    }
                }
            }
            TuiKey::Home => {
                self.scroll_offset = 0;
                self.cursor_pos = 0;
            }
            _ => {
                if let Some(ctrl) = focused {
                    if ctrl.control_type() == ControlType::Edit {
                        self.cursor_pos = self
                            .engine
                            .get_control_state(dialog_name, ctrl.control())
                            .map_or_else(
                                || ctrl.text_template().map_or(0, str::len),
                                |s| s.current_text.len(),
                            );
                    } else if ctrl.control_type() == ControlType::ScrollableText {
                        let total = ctrl.text_template().unwrap_or("").lines().count();
                        self.scroll_offset = total.saturating_sub(10);
                    }
                }
            }
        }
    }

    /// Handles `Up` and `Down` arrow keys for `ScrollableText` and `RadioButtonGroup`.
    ///
    /// # Arguments
    ///
    /// * `is_up` - `true` for `TuiKey::Up`, `false` for `TuiKey::Down`.
    /// * `dialog_name` - Name of the active dialog.
    /// * `focused` - Focused control definition if `focused_index` is in bounds.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] if radio button selection fails.
    fn handle_vertical_key(
        &mut self,
        is_up: bool,
        dialog_name: &str,
        focused: Option<&ControlDefinition>,
    ) -> Result<()> {
        if let Some(ctrl) = focused {
            if ctrl.control_type() == ControlType::ScrollableText {
                self.scroll_offset = if is_up {
                    self.scroll_offset.saturating_sub(1)
                } else {
                    self.scroll_offset.saturating_add(1)
                };
            } else if ctrl.control_type() == ControlType::RadioButtonGroup {
                let val = ctrl.text_template().unwrap_or("").to_string();
                self.engine
                    .select_radio_button(dialog_name, ctrl.control(), &val)?;
            }
        }
        Ok(())
    }

    /// Handles a high-level [`TerminalEvent`], either dispatching a key or updating dimensions on resize.
    ///
    /// # Arguments
    ///
    /// * `event` - Terminal input or resize event.
    /// * `cols` - Current terminal width in characters.
    /// * `rows` - Current terminal height in characters.
    ///
    /// # Returns
    ///
    /// A tuple of optional completion [`DialogReturnCode`] and the newly rendered [`TerminalBuffer`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] on event dispatch failure.
    pub fn handle_event(
        &mut self,
        event: TerminalEvent,
        cols: u16,
        rows: u16,
    ) -> Result<(Option<DialogReturnCode>, TerminalBuffer)> {
        match event {
            TerminalEvent::Key(key) => {
                let code = self.handle_key(key)?;
                let buf = self.render_frame(cols, rows);
                Ok((code, buf))
            }
            TerminalEvent::Resize {
                cols: new_cols,
                rows: new_rows,
            } => {
                let buf = self.render_frame(new_cols, new_rows);
                Ok((None, buf))
            }
        }
    }

    /// Runs a live interactive terminal event stream reading from an input source and writing frames.
    ///
    /// # Arguments
    ///
    /// * `input` - Character/byte input reader.
    /// * `output` - Output terminal writer.
    /// * `initial_cols` - Terminal columns.
    /// * `initial_rows` - Terminal rows.
    ///
    /// # Returns
    ///
    /// The final [`DialogReturnCode`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] on I/O or execution failure.
    pub fn run_event_stream<R: std::io::Read, W: std::io::Write>(
        &mut self,
        mut input: R,
        mut output: W,
        initial_cols: u16,
        initial_rows: u16,
    ) -> Result<DialogReturnCode> {
        self.run_event_stream_io(&mut input, &mut output, initial_cols, initial_rows)
    }

    /// Runs event stream processing over dynamic reader and writer references.
    ///
    /// # Arguments
    ///
    /// * `input` - Input reader reference.
    /// * `output` - Output writer reference.
    /// * `initial_cols` - Terminal width in characters.
    /// * `initial_rows` - Terminal height in characters.
    ///
    /// # Returns
    ///
    /// Final dialog exit return code.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::MsiError`] on I/O or execution failure.
    fn run_event_stream_io(
        &mut self,
        input: &mut dyn std::io::Read,
        output: &mut dyn std::io::Write,
        initial_cols: u16,
        initial_rows: u16,
    ) -> Result<DialogReturnCode> {
        let mut guard = TerminalSafetyGuard::new();
        output.write_all(TerminalController::ENTER_ALTERNATE_SCREEN.as_bytes())?;
        output.write_all(TerminalController::HIDE_CURSOR.as_bytes())?;
        output.write_all(TerminalController::CLEAR_SCREEN.as_bytes())?;

        let initial_frame = self.render_frame(initial_cols, initial_rows);
        output.write_all(initial_frame.render_to_string().as_bytes())?;
        output.flush()?;

        let mut byte_buf = [0u8; 32];
        let mut return_code = DialogReturnCode::Return;

        loop {
            let bytes_read = match input.read(&mut byte_buf) {
                Ok(n) if n > 0 => n,
                _ => break,
            };

            let mut cursor = 0;
            while cursor < bytes_read {
                if let Some((key, consumed)) = TerminalController::parse_key(
                    byte_buf.get(cursor..bytes_read).unwrap_or_default(),
                ) {
                    cursor = cursor.saturating_add(consumed);
                    let (code_opt, frame) =
                        self.handle_event(TerminalEvent::Key(key), initial_cols, initial_rows)?;
                    output.write_all(TerminalController::CLEAR_SCREEN.as_bytes())?;
                    output.write_all(frame.render_to_string().as_bytes())?;
                    output.flush()?;

                    if let Some(code) = code_opt {
                        return_code = code;
                        guard.disarm();
                        output.write_all(TerminalController::SHOW_CURSOR.as_bytes())?;
                        output.write_all(TerminalController::LEAVE_ALTERNATE_SCREEN.as_bytes())?;
                        output.flush()?;
                        return Ok(return_code);
                    }
                } else {
                    cursor = cursor.saturating_add(1);
                }
            }
        }

        guard.disarm();
        output.write_all(TerminalController::SHOW_CURSOR.as_bytes())?;
        output.write_all(TerminalController::LEAVE_ALTERNATE_SCREEN.as_bytes())?;
        output.flush()?;
        Ok(return_code)
    }

    /// Renders the active dialog into a formatted [`TerminalBuffer`].
    ///
    /// # Arguments
    ///
    /// * `cols` - Terminal width in characters.
    /// * `rows` - Terminal height in characters.
    ///
    /// # Returns
    ///
    /// Rendered [`TerminalBuffer`].
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    pub fn render_frame(&self, cols: u16, rows: u16) -> TerminalBuffer {
        let mut buf = TerminalBuffer::new(cols, rows);

        if self.diagnostics_log_open {
            let log_w = cols.min(76);
            let log_h = rows.min(18);
            let log_x = cols.saturating_sub(log_w) / 2;
            let log_y = rows.saturating_sub(log_h) / 2;
            buf.draw_box(
                log_x,
                log_y,
                log_w,
                log_h,
                Some("Diagnostics Log [F2: Close]"),
            );
            let logs = self.engine.action_log();
            let max_lines = (log_h.saturating_sub(3)) as usize;
            let start = logs.len().saturating_sub(max_lines);
            for (i, entry) in logs.iter().skip(start).enumerate() {
                buf.draw_string(
                    log_x.saturating_add(2),
                    log_y.saturating_add(2).saturating_add(i as u16),
                    entry,
                );
            }
            return buf;
        }

        let Some(dialog) = self.engine.active_dialog() else {
            return buf;
        };

        let box_w = cols.min(70);
        let box_h = rows.min(20);
        let box_x = (cols.saturating_sub(box_w)) / 2;
        let box_y = (rows.saturating_sub(box_h)) / 2;

        let formatted_title = dialog.title.as_deref().map(|t| {
            self.engine
                .context()
                .format_string(t)
                .unwrap_or_else(|_| t.to_string())
        });
        buf.draw_box(box_x, box_y, box_w, box_h, formatted_title.as_deref());

        let mut line_offset: u16 = 2;
        for (idx, ctrl) in self
            .engine
            .get_dialog_controls(&dialog.name)
            .iter()
            .enumerate()
        {
            if line_offset.saturating_add(1) >= box_h.saturating_sub(1) {
                break;
            }
            let state = self.engine.get_control_state(&dialog.name, ctrl.control());
            if !state.map_or_else(|| ctrl.is_visible_by_default(), |s| s.is_visible) {
                continue;
            }
            self.render_tui_control(
                &mut buf,
                (box_x, box_y, box_w, box_h),
                &mut line_offset,
                ctrl,
                state,
                idx == self.focused_index,
            );
        }

        buf
    }

    /// Renders a `ProgressBar` widget and optional action status line into `buf`.
    ///
    /// # Arguments
    ///
    /// * `buf` - Destination [`TerminalBuffer`].
    /// * `col_x` - Horizontal column position.
    /// * `box_y` - Dialog box top row.
    /// * `line_offset` - Mutable vertical cursor offset inside the dialog box.
    /// * `state` - Optional runtime control state containing `progress_percent`.
    fn render_tui_progress_bar(
        &self,
        buf: &mut TerminalBuffer,
        col_x: u16,
        box_y: u16,
        line_offset: &mut u16,
        state: Option<&ControlRuntimeState>,
    ) {
        let row_y = box_y.saturating_add(*line_offset);
        let pct = state.map_or(0, |s| s.progress_percent);
        let filled = usize::try_from(pct).unwrap_or(0).saturating_mul(30) / 100;
        let bar = format!(
            "{}{}",
            "█".repeat(filled),
            "░".repeat(30usize.saturating_sub(filled))
        );
        buf.draw_string(col_x, row_y, &format!("[{bar}] {pct}%"));
        *line_offset = (*line_offset).saturating_add(1);
        if let Some(ref action) = self.action_text {
            buf.draw_string(col_x, box_y.saturating_add(*line_offset), action);
            *line_offset = (*line_offset).saturating_add(1);
        }
        *line_offset = (*line_offset).saturating_add(1);
    }

    /// Renders an `Edit`, `MaskedEdit`, or `PathEdit` row into `buf`.
    ///
    /// # Arguments
    ///
    /// * `buf` - Destination [`TerminalBuffer`].
    /// * `col_x` - Horizontal column position.
    /// * `row_y` - Vertical row position.
    /// * `focus_cursor` - Focus marker character (`'>'` or `' '`).
    /// * `ctrl` - Control definition inspected for password/port flags.
    /// * `text` - Current string value.
    fn render_tui_edit_control(
        buf: &mut TerminalBuffer,
        col_x: u16,
        row_y: u16,
        focus_cursor: char,
        ctrl: &ControlDefinition,
        text: &str,
    ) {
        let display = if ctrl.is_password_input() {
            "*".repeat(text.len())
        } else {
            text.to_string()
        };
        let invalid = if ctrl.property_name().is_some_and(|p| p.contains("PORT"))
            && !text.is_empty()
            && text.parse::<u16>().is_err()
        {
            " [!] Invalid port"
        } else {
            ""
        };
        buf.draw_string(
            col_x,
            row_y,
            &format!("{focus_cursor} [ {display} ]{invalid}"),
        );
    }

    /// Renders a single MSI dialog control into `buf`.
    ///
    /// # Arguments
    ///
    /// * `buf` - Destination [`TerminalBuffer`].
    /// * `bounds` - Dialog box `(box_x, box_y, box_w, box_h)` coordinates.
    /// * `line_offset` - Mutable vertical cursor offset inside the dialog box.
    /// * `ctrl` - Control definition being rendered.
    /// * `state` - Optional runtime control state.
    /// * `is_focused` - Whether `ctrl` currently holds keyboard focus.
    fn render_tui_control(
        &self,
        buf: &mut TerminalBuffer,
        bounds: (u16, u16, u16, u16),
        line_offset: &mut u16,
        ctrl: &ControlDefinition,
        state: Option<&ControlRuntimeState>,
        is_focused: bool,
    ) {
        let (box_x, box_y, box_w, box_h) = bounds;
        let text = state.map_or_else(
            || ctrl.text_template().unwrap_or("").to_string(),
            |s| s.current_text.clone(),
        );
        let row_y = box_y.saturating_add(*line_offset);
        let col_x = box_x.saturating_add(4);
        let focus_cursor = if is_focused { '>' } else { ' ' };

        match ctrl.control_type() {
            ControlType::PushButton => {
                let clean = crate::ui::font_rasterizer::strip_accelerator(&text);
                let btn = if is_focused {
                    format!("[> {clean} <]")
                } else {
                    format!("[ {clean} ]")
                };
                buf.draw_string(col_x, row_y, &btn);
                *line_offset = (*line_offset).saturating_add(2);
            }
            ControlType::CheckBox => {
                let clean = crate::ui::font_rasterizer::strip_accelerator(&text);
                let mark = if state.is_some_and(|s| s.bound_value.as_deref() == Some("1")) {
                    'X'
                } else {
                    ' '
                };
                buf.draw_string(col_x, row_y, &format!("{focus_cursor} [{mark}] {clean}"));
                *line_offset = (*line_offset).saturating_add(2);
            }
            ControlType::RadioButtonGroup => {
                let clean = crate::ui::font_rasterizer::strip_accelerator(&text);
                let mark = if state.is_some_and(|s| s.bound_value.as_deref() == Some(&text)) {
                    "(•)"
                } else {
                    "( )"
                };
                buf.draw_string(col_x, row_y, &format!("{focus_cursor} {mark} {clean}"));
                *line_offset = (*line_offset).saturating_add(2);
            }
            ControlType::Edit | ControlType::MaskedEdit | ControlType::PathEdit => {
                Self::render_tui_edit_control(buf, col_x, row_y, focus_cursor, ctrl, &text);
                *line_offset = (*line_offset).saturating_add(2);
            }
            ControlType::ScrollableText => {
                self.render_tui_scrollable(buf, col_x, box_y, box_h, line_offset, &text);
            }
            ControlType::SelectionTree => {
                let nodes = state.map_or_else(Vec::new, |s| s.tree_nodes.clone());
                buf.draw_string(
                    col_x,
                    row_y,
                    &format!("{focus_cursor} Components Checklist:"),
                );
                *line_offset = (*line_offset).saturating_add(1);
                for node in nodes.iter().take(4) {
                    if (*line_offset).saturating_add(1) >= box_h.saturating_sub(1) {
                        break;
                    }
                    buf.draw_string(
                        col_x.saturating_add(2),
                        box_y.saturating_add(*line_offset),
                        &format!("├─ [X] {}", node.title),
                    );
                    *line_offset = (*line_offset).saturating_add(1);
                }
                *line_offset = (*line_offset).saturating_add(1);
            }
            ControlType::ProgressBar => {
                self.render_tui_progress_bar(buf, col_x, box_y, line_offset, state);
            }
            ControlType::Bitmap | ControlType::Icon | ControlType::Line => {}
            ControlType::Billboard
            | ControlType::Text
            | ControlType::GroupBox
            | ControlType::ComboBox
            | ControlType::DirectoryCombo
            | ControlType::VolumeSelectCombo
            | ControlType::ListBox
            | ControlType::DirectoryList
            | ControlType::ListView
            | ControlType::VolumeCostList => {
                let (clean_text, _, _) = crate::ui::font_rasterizer::strip_wix_font_tags(&text);
                Self::draw_wrapped_text(buf, col_x, box_y, box_w, box_h, line_offset, &clean_text);
            }
        }
    }

    /// Renders a `ScrollableText` region and scroll indicator into `buf`.
    ///
    /// # Arguments
    ///
    /// * `buf` - Destination [`TerminalBuffer`].
    /// * `col_x` - Left column coordinate.
    /// * `box_y` - Dialog box top row coordinate.
    /// * `box_h` - Dialog box height in rows.
    /// * `line_offset` - Mutable vertical cursor offset inside the dialog box.
    /// * `text` - Raw RTF or plain text payload.
    fn render_tui_scrollable(
        &self,
        buf: &mut TerminalBuffer,
        col_x: u16,
        box_y: u16,
        box_h: u16,
        line_offset: &mut u16,
        text: &str,
    ) {
        let clean_doc = crate::ui::font_rasterizer::strip_rtf_to_plaintext(text);
        let all_lines: Vec<&str> = clean_doc.lines().collect();
        let total_lines = all_lines.len();
        let max_display_lines = (box_h.saturating_sub((*line_offset).saturating_add(3))) as usize;
        let start = self.scroll_offset.min(total_lines.saturating_sub(1));
        let end = start.saturating_add(max_display_lines).min(total_lines);
        for line in all_lines.get(start..end).unwrap_or_default() {
            buf.draw_string(col_x, box_y.saturating_add(*line_offset), line);
            *line_offset = (*line_offset).saturating_add(1);
        }
        buf.draw_string(
            col_x,
            box_y.saturating_add(*line_offset),
            &format!(
                "[Lines {}-{end} of {total_lines} - Up/Down/PageDown to scroll]",
                start.saturating_add(1)
            ),
        );
        *line_offset = (*line_offset).saturating_add(2);
    }

    /// Word-wraps and draws a static text block inside the terminal box bounds.
    ///
    /// # Arguments
    ///
    /// * `buf` - Target terminal buffer.
    /// * `col_x` - Starting column coordinate.
    /// * `box_y` - Top row coordinate of the dialog box.
    /// * `box_w` - Width of the dialog box in columns.
    /// * `box_h` - Height of the dialog box in rows.
    /// * `line_offset` - Mutable vertical line offset counter inside the box.
    /// * `text` - Cleaned text string to wrap and draw.
    fn draw_wrapped_text(
        buf: &mut TerminalBuffer,
        col_x: u16,
        box_y: u16,
        box_w: u16,
        box_h: u16,
        line_offset: &mut u16,
        text: &str,
    ) {
        let max_w = (box_w.saturating_sub(8) as usize).max(16);
        let mut cur_line = String::new();
        for word in text.split_whitespace() {
            if !cur_line.is_empty()
                && cur_line.len().saturating_add(1).saturating_add(word.len()) > max_w
            {
                if *line_offset < box_h.saturating_sub(1) {
                    buf.draw_string(col_x, box_y.saturating_add(*line_offset), &cur_line);
                    *line_offset = (*line_offset).saturating_add(1);
                }
                cur_line = word.to_string();
            } else {
                if !cur_line.is_empty() {
                    cur_line.push(' ');
                }
                cur_line.push_str(word);
            }
        }
        if !cur_line.is_empty() && *line_offset < box_h.saturating_sub(1) {
            buf.draw_string(col_x, box_y.saturating_add(*line_offset), &cur_line);
            *line_offset = (*line_offset).saturating_add(1);
        }
    }

    /// Renders an exit summary screen displaying final installation status, ports, and services.
    ///
    /// # Arguments
    ///
    /// * `cols` - Terminal width in characters.
    /// * `rows` - Terminal height in characters.
    /// * `product_name` - Product name string.
    /// * `ports` - Service and listening port mappings.
    /// * `services` - Active service names.
    ///
    /// # Returns
    ///
    /// Rendered [`TerminalBuffer`].
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    pub fn render_exit_summary(
        &self,
        cols: u16,
        rows: u16,
        product_name: &str,
        ports: &[(String, u16)],
        services: &[String],
    ) -> TerminalBuffer {
        let mut buf = TerminalBuffer::new(cols, rows);
        let box_w = cols.min(72);
        let box_h = rows.min(22);
        let box_x = cols.saturating_sub(box_w) / 2;
        let box_y = rows.saturating_sub(box_h) / 2;

        let title = format!("{product_name} - Setup Complete");
        buf.draw_box(box_x, box_y, box_w, box_h, Some(&title));

        buf.draw_string(
            box_x.saturating_add(3),
            box_y.saturating_add(2),
            "Installation finished successfully!",
        );
        buf.draw_string(
            box_x.saturating_add(3),
            box_y.saturating_add(4),
            "Active Services:",
        );
        for (i, s) in services.iter().enumerate().take(5) {
            buf.draw_string(
                box_x.saturating_add(5),
                box_y.saturating_add(5).saturating_add(i as u16),
                &format!("• {s} (running)"),
            );
        }

        let port_y = box_y
            .saturating_add(6)
            .saturating_add(services.len().min(5) as u16);
        buf.draw_string(box_x.saturating_add(3), port_y, "Listening Endpoints:");
        for (i, (svc, port)) in ports.iter().enumerate().take(5) {
            buf.draw_string(
                box_x.saturating_add(5),
                port_y.saturating_add(1).saturating_add(i as u16),
                &format!("• {svc}: http://localhost:{port}"),
            );
        }

        buf.draw_string(
            box_x.saturating_add(3),
            box_y.saturating_add(box_h).saturating_sub(2),
            "Press Enter or Finish to exit.",
        );
        buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::MsiError;
    use crate::execution::properties::EvaluationContext;
    use crate::ui::controls::ControlDefinition;
    use crate::ui::engine::{DialogDefinition, DIALOG_ATTR_VISIBLE};
    use crate::ui::events::{
        ControlCondition, ControlConditionAction, ControlEvent, ControlEventType,
    };
    use crate::ui::layout::DluRect;

    /// Tests `TerminalBuffer` dimensions, string rendering, and box drawing.
    #[test]
    fn test_terminal_buffer() {
        let mut buf = TerminalBuffer::new(40, 10);
        assert_eq!(buf.width, 40);
        assert_eq!(buf.height, 10);

        buf.draw_box(0, 0, 40, 10, Some("Wizard Setup"));
        assert_eq!(buf.cells.first().copied().unwrap_or_default(), '┌');
        assert_eq!(buf.cells.get(39).copied().unwrap_or_default(), '┐');

        // Test draw_box with title = None on a second buffer
        let mut buf2 = TerminalBuffer::new(30, 10);
        buf2.draw_box(0, 0, 20, 10, None);
        assert!(buf2.render_to_string().contains('┌'));

        // Test out of bounds set_char: x out of bounds, y out of bounds, and x in bounds with y out of bounds
        buf.set_char(100, 100, 'X');
        buf.set_char(10, 100, 'Y');

        // Test draw_box too small (returns early)
        buf.draw_box(0, 0, 1, 1, None);
        buf.draw_box(0, 0, 10, 1, None);

        let rendered = buf.render_to_string();
        assert!(rendered.contains("Wizard Setup"));
        assert!(rendered.contains('│'));
    }

    /// Exercises dialogs without default/cancel controls, cleared states, and empty/inactive dialogs in `TerminalWizard`.
    fn assert_terminal_wizard_nodefault_and_empty_dialogs(wizard: &mut TerminalWizard) {
        let mut engine_nodef = UiEngine::new(EvaluationContext::new());
        engine_nodef.add_dialog(DialogDefinition {
            name: "NoDefDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 300,
            height: 200,
            attributes: DIALOG_ATTR_VISIBLE,
            title: None,
            control_first: "Btn1".to_string(),
            control_default: None,
            control_cancel: None,
        });
        engine_nodef.add_control(
            ControlDefinition::new(
                "NoDefDlg",
                "Btn1",
                ControlType::PushButton,
                DluRect::new(10, 10, 50, 20),
                0,
            )
            .text("ClickMe"),
        );
        engine_nodef.add_event(ControlEvent::new(
            "NoDefDlg",
            "Btn1",
            ControlEventType::EndDialog(DialogReturnCode::Retry),
            None,
            1,
        ));
        assert!(engine_nodef.set_active_dialog("NoDefDlg").is_ok());
        let mut wiz_nodef = TerminalWizard::new(engine_nodef);

        assert_eq!(
            wiz_nodef.handle_key(TuiKey::Enter),
            Ok(Some(DialogReturnCode::Retry))
        );
        wiz_nodef.focused_index = 999;
        assert_eq!(wiz_nodef.handle_key(TuiKey::Enter), Ok(None));
        wiz_nodef.focused_index = 0;
        assert_eq!(
            wiz_nodef.handle_key(TuiKey::Enter),
            Ok(Some(DialogReturnCode::Retry))
        );

        assert!(wiz_nodef.engine_mut().set_active_dialog("NoDefDlg").is_ok());
        wiz_nodef.engine_mut().add_control(ControlDefinition::new(
            "NoDefDlg",
            "EditNoDef",
            ControlType::Edit,
            DluRect::new(10, 10, 80, 15),
            3,
        ));
        wiz_nodef.focused_index = 1;
        assert_eq!(wiz_nodef.handle_key(TuiKey::Enter), Ok(None));

        assert!(wiz_nodef.engine_mut().set_active_dialog("NoDefDlg").is_ok());
        assert_eq!(wiz_nodef.handle_key(TuiKey::Escape), Ok(None));

        wizard.engine_mut().clear_control_states();
        assert_ne!(wizard.render_frame(80, 24).render_to_string(), "");

        let mut engine_empty_ctrls = UiEngine::new(EvaluationContext::new());
        engine_empty_ctrls.add_dialog(DialogDefinition {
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
        assert!(engine_empty_ctrls.set_active_dialog("EmptyDlg").is_ok());
        let mut wiz_empty = TerminalWizard::new(engine_empty_ctrls);
        assert_eq!(wiz_empty.handle_key(TuiKey::Tab), Ok(None));

        let mut wiz_no_dlg = TerminalWizard::new(UiEngine::new(EvaluationContext::new()));
        assert_eq!(wiz_no_dlg.handle_key(TuiKey::Tab), Ok(None));
        assert_eq!(wiz_no_dlg.render_frame(80, 24).width, 80);
    }

    /// Builds the 4-control `WelcomeDlg` fixture for [`test_terminal_wizard_navigation`].
    fn setup_welcome_tui_wizard() -> TerminalWizard {
        let mut engine = UiEngine::new(EvaluationContext::new());
        engine.add_dialog(DialogDefinition {
            name: "WelcomeDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 300,
            height: 200,
            attributes: DIALOG_ATTR_VISIBLE,
            title: Some("Welcome".to_string()),
            control_first: "EulaCheck".to_string(),
            control_default: Some("NextBtn".to_string()),
            control_cancel: Some("CancelBtn".to_string()),
        });
        engine.add_control(
            ControlDefinition::new(
                "WelcomeDlg",
                "EulaCheck",
                ControlType::CheckBox,
                DluRect::new(10, 10, 100, 20),
                3,
            )
            .property("ACCEPT_EULA")
            .text("I accept"),
        );
        engine.add_control(
            ControlDefinition::new(
                "WelcomeDlg",
                "NextBtn",
                ControlType::PushButton,
                DluRect::new(10, 40, 50, 20),
                3,
            )
            .text("Next"),
        );
        engine.add_control(
            ControlDefinition::new(
                "WelcomeDlg",
                "CancelBtn",
                ControlType::PushButton,
                DluRect::new(70, 40, 50, 20),
                3,
            )
            .text("Cancel"),
        );
        engine.add_control(
            ControlDefinition::new(
                "WelcomeDlg",
                "UnboundCheck",
                ControlType::CheckBox,
                DluRect::new(10, 70, 100, 20),
                3,
            )
            .text("Unbound Checkbox"),
        );
        engine.add_event(ControlEvent::new(
            "WelcomeDlg",
            "NextBtn",
            ControlEventType::EndDialog(DialogReturnCode::Return),
            None,
            1,
        ));
        engine.add_event(ControlEvent::new(
            "WelcomeDlg",
            "CancelBtn",
            ControlEventType::EndDialog(DialogReturnCode::Exit),
            None,
            1,
        ));
        assert!(engine.set_active_dialog("WelcomeDlg").is_ok());
        TerminalWizard::new(engine)
    }

    /// Tests `TerminalWizard` keyboard navigation, control types rendering, and event handling.
    #[test]
    fn test_terminal_wizard_navigation() {
        let mut wizard = setup_welcome_tui_wizard();

        let rendered_str = wizard.render_frame(80, 24).render_to_string();
        assert!(rendered_str.contains("Welcome"));
        assert!(rendered_str.contains("[ ] I accept"));

        assert_eq!(wizard.handle_key(TuiKey::Space), Ok(None));
        assert_eq!(
            wizard.engine().context().get_property("ACCEPT_EULA"),
            Some("1")
        );
        assert!(wizard
            .render_frame(80, 24)
            .render_to_string()
            .contains("[X] I accept"));

        assert_eq!(wizard.handle_key(TuiKey::Space), Ok(None));
        assert_eq!(
            wizard.engine().context().get_property("ACCEPT_EULA"),
            Some("0")
        );
        assert!(wizard
            .render_frame(80, 24)
            .render_to_string()
            .contains("[ ] I accept"));

        assert_eq!(wizard.handle_key(TuiKey::Tab), Ok(None));
        assert_eq!(wizard.focused_index, 1);
        assert_eq!(
            wizard.handle_key(TuiKey::Space),
            Ok(Some(DialogReturnCode::Return))
        );

        assert!(wizard.engine_mut().set_active_dialog("WelcomeDlg").is_ok());
        assert_eq!(wizard.handle_key(TuiKey::Tab), Ok(None));
        assert_eq!(wizard.focused_index, 2);
        assert_eq!(wizard.handle_key(TuiKey::BackTab), Ok(None));
        assert_eq!(wizard.focused_index, 1);
        wizard.focused_index = 0;
        assert_eq!(wizard.handle_key(TuiKey::BackTab), Ok(None));
        assert_eq!(wizard.focused_index, 3);
        assert_eq!(wizard.handle_key(TuiKey::Space), Ok(None));

        wizard.focused_index = 999;
        assert_eq!(wizard.handle_key(TuiKey::Space), Ok(None));
        assert_eq!(
            wizard.handle_key(TuiKey::Enter),
            Ok(Some(DialogReturnCode::Return))
        );

        assert!(wizard.engine_mut().set_active_dialog("WelcomeDlg").is_ok());
        assert_eq!(
            wizard.handle_key(TuiKey::Escape),
            Ok(Some(DialogReturnCode::Exit))
        );

        for key in [
            TuiKey::Up,
            TuiKey::Down,
            TuiKey::Left,
            TuiKey::Right,
            TuiKey::Char('q'),
        ] {
            assert_eq!(wizard.handle_key(key), Ok(None));
        }

        assert_terminal_wizard_nodefault_and_empty_dialogs(&mut wizard);
    }

    /// Asserts `ScrollableText` rendering and scroll hint footer in `TerminalWizard`.
    fn assert_scrollable_text_tui_rendering() {
        let mut scroll_engine = UiEngine::new(EvaluationContext::new());
        scroll_engine.add_dialog(DialogDefinition {
            name: "ScrollDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 300,
            height: 200,
            attributes: DIALOG_ATTR_VISIBLE,
            title: Some("License Terms".to_string()),
            control_first: "LicenseText".to_string(),
            control_default: None,
            control_cancel: None,
        });
        let license_body = "Line 1: Terms\nLine 2: Conditions\nLine 3: Permissions\nLine 4: Liability\nLine 5: Warranty\nLine 6: Termination\nLine 7: End";
        scroll_engine.add_control(
            ControlDefinition::new(
                "ScrollDlg",
                "LicenseText",
                ControlType::ScrollableText,
                DluRect::new(10, 10, 80, 80),
                3,
            )
            .text(license_body),
        );
        assert!(scroll_engine.set_active_dialog("ScrollDlg").is_ok());
        let scroll_str = TerminalWizard::new(scroll_engine)
            .render_frame(80, 24)
            .render_to_string();
        assert!(scroll_str.contains("Line 1: Terms"));
        assert!(scroll_str.contains("Up/Down/PageDown to scroll"));
    }

    /// Tests rendering all supported control types, hidden controls, progress bar, edit, and overflow.
    #[test]
    fn test_terminal_wizard_render_all_control_types() {
        let mut engine = UiEngine::new(EvaluationContext::new());
        engine.add_dialog(DialogDefinition {
            name: "AllControlsDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 300,
            height: 200,
            attributes: DIALOG_ATTR_VISIBLE,
            title: Some("All Controls".to_string()),
            control_first: "Edit1".to_string(),
            control_default: None,
            control_cancel: None,
        });
        for (name, ctype, y, attr, txt) in [
            ("Edit1", ControlType::Edit, 10, 3, "EditableText"),
            ("Prog1", ControlType::ProgressBar, 30, 3, ""),
            ("Text1", ControlType::Text, 50, 3, "Static Label"),
            ("Radio1", ControlType::RadioButtonGroup, 70, 3, "Option 1"),
            ("Hidden1", ControlType::PushButton, 90, 0, "Hidden"),
            (
                "Pwd1",
                ControlType::Edit,
                85,
                3 | crate::ui::controls::CONTROL_ATTR_PASSWORD_INPUT,
                "secret",
            ),
        ] {
            engine.add_control(
                ControlDefinition::new(
                    "AllControlsDlg",
                    name,
                    ctype,
                    DluRect::new(10, y, 80, 20),
                    attr,
                )
                .text(txt),
            );
        }
        for i in 0..15 {
            engine.add_control(
                ControlDefinition::new(
                    "AllControlsDlg",
                    format!("ExtraCtrl{i}"),
                    ControlType::Text,
                    DluRect::new(10, 100 + i * 10, 80, 20),
                    3,
                )
                .text(format!("Extra Label {i}")),
            );
        }

        assert!(engine.set_active_dialog("AllControlsDlg").is_ok());
        engine.update_progress(50);

        let mut wizard = TerminalWizard::new(engine);
        let s = wizard.render_frame(80, 20).render_to_string();
        for needle in ["EditableText", "******", "50%", "Static Label"] {
            assert!(s.contains(needle));
        }
        assert!(!s.contains("Hidden"));

        wizard.focused_index = 1;
        assert!(wizard
            .render_frame(80, 20)
            .render_to_string()
            .contains("  [ EditableText ]"));
        wizard.focused_index = 0;
        assert_eq!(wizard.handle_key(TuiKey::Space), Ok(None));

        assert_scrollable_text_tui_rendering();
    }

    /// Tests `TerminalController`, key parsing, ANSI sequences, and `TerminalSafetyGuard`.
    #[test]
    fn test_terminal_controller_and_safety_guard() {
        // ANSI constants
        assert_eq!(TerminalController::ENTER_ALTERNATE_SCREEN, "\x1b[?1049h");
        assert_eq!(TerminalController::LEAVE_ALTERNATE_SCREEN, "\x1b[?1049l");
        assert_eq!(TerminalController::HIDE_CURSOR, "\x1b[?25l");
        assert_eq!(TerminalController::SHOW_CURSOR, "\x1b[?25h");
        assert_eq!(TerminalController::CLEAR_SCREEN, "\x1b[2J\x1b[H");

        // Cursor movement
        assert_eq!(TerminalController::move_cursor(0, 0), "\x1b[1;1H");
        assert_eq!(TerminalController::move_cursor(10, 5), "\x1b[6;11H");

        // Key parsing
        assert_eq!(TerminalController::parse_key(b""), None);
        assert_eq!(TerminalController::parse_key(b"\t"), Some((TuiKey::Tab, 1)));
        assert_eq!(
            TerminalController::parse_key(b"\r"),
            Some((TuiKey::Enter, 1))
        );
        assert_eq!(
            TerminalController::parse_key(b"\n"),
            Some((TuiKey::Enter, 1))
        );
        assert_eq!(
            TerminalController::parse_key(b" "),
            Some((TuiKey::Space, 1))
        );
        assert_eq!(
            TerminalController::parse_key(b"\x1b"),
            Some((TuiKey::Escape, 1))
        );
        assert_eq!(
            TerminalController::parse_key(b"\x1b[A"),
            Some((TuiKey::Up, 3))
        );
        assert_eq!(
            TerminalController::parse_key(b"\x1b[B"),
            Some((TuiKey::Down, 3))
        );
        assert_eq!(
            TerminalController::parse_key(b"\x1b[C"),
            Some((TuiKey::Right, 3))
        );
        assert_eq!(
            TerminalController::parse_key(b"\x1b[D"),
            Some((TuiKey::Left, 3))
        );
        assert_eq!(
            TerminalController::parse_key(b"\x1b[Z"),
            Some((TuiKey::BackTab, 3))
        );
        assert_eq!(
            TerminalController::parse_key(b"\x1b[X"),
            Some((TuiKey::Escape, 1))
        );
        assert_eq!(
            TerminalController::parse_key(b"\x1bO"),
            Some((TuiKey::Escape, 1))
        );
        assert_eq!(
            TerminalController::parse_key(b"a"),
            Some((TuiKey::Char('a'), 1))
        );
        assert_eq!(TerminalController::parse_key(b"\x00"), None);

        // TerminalEvent
        let key_ev = TerminalEvent::Key(TuiKey::Tab);
        let resize_ev = TerminalEvent::Resize {
            cols: 120,
            rows: 40,
        };
        assert_eq!(key_ev, TerminalEvent::Key(TuiKey::Tab));
        assert_eq!(
            resize_ev,
            TerminalEvent::Resize {
                cols: 120,
                rows: 40
            }
        );

        // TerminalSafetyGuard: drop when disarmed
        let mut guard = TerminalSafetyGuard::new();
        guard.disarm();
        drop(guard);

        let default_guard = TerminalSafetyGuard::default();
        drop(default_guard);

        // TerminalSafetyGuard: drop when active
        let armed_guard = TerminalSafetyGuard::new();
        drop(armed_guard);
    }

    /// Tests `handle_event` and `run_event_stream` on `TerminalWizard`.
    #[test]
    #[allow(
        clippy::manual_flatten,
        reason = "Explicit pattern match preserves clear error or control-flow handling inside loop"
    )]
    fn test_terminal_wizard_event_stream() {
        struct FailingReader;
        impl std::io::Read for FailingReader {
            fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("read error"))
            }
        }

        let mut engine = UiEngine::new(EvaluationContext::new());
        engine.add_dialog(DialogDefinition {
            name: "MainDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 300,
            height: 200,
            attributes: DIALOG_ATTR_VISIBLE,
            title: Some("Main Dialog".to_string()),
            control_first: "FinishBtn".to_string(),
            control_default: Some("FinishBtn".to_string()),
            control_cancel: None,
        });
        engine.add_control(
            ControlDefinition::new(
                "MainDlg",
                "FinishBtn",
                ControlType::PushButton,
                DluRect::new(10, 10, 50, 20),
                3,
            )
            .text("Finish"),
        );
        engine.add_event(ControlEvent::new(
            "MainDlg",
            "FinishBtn",
            ControlEventType::EndDialog(DialogReturnCode::Exit),
            None,
            1,
        ));
        assert!(engine.set_active_dialog("MainDlg").is_ok());

        let mut wizard = TerminalWizard::new(engine);

        // Test handle_event resize
        let handle_res = wizard.handle_event(
            TerminalEvent::Resize {
                cols: 100,
                rows: 30,
            },
            100,
            30,
        );
        assert!(handle_res.is_ok());
        for h in [
            handle_res,
            Err(MsiError::CfbCorrupted {
                offset: 0,
                reason: "err".to_string(),
            }),
        ] {
            if let Ok((res, buf)) = h {
                assert_eq!(res, None);
                assert_eq!(buf.width, 100);
                assert_eq!(buf.height, 30);
            }
        }

        // Test run_event_stream with Tab key followed by unparseable byte and Enter key
        let input_bytes = b"\t\x1b\xff\r";
        let mut output_bytes = Vec::new();
        let code = wizard.run_event_stream(&input_bytes[..], &mut output_bytes, 80, 24);
        assert_eq!(code, Ok(DialogReturnCode::Exit));
        assert_ne!(output_bytes.len(), 0);

        // Test run_event_stream with empty input (reaches EOF without DialogReturnCode)
        let empty_input: &[u8] = b"";
        let mut out2 = Vec::new();
        let code2 = wizard.run_event_stream(empty_input, &mut out2, 80, 24);
        assert_eq!(code2, Ok(DialogReturnCode::Return));

        // Test run_event_stream with Tab key only (exercises cursor < bytes_read exiting inner loop)
        let tab_input = b"\t";
        let mut out4 = Vec::new();
        let code4 = wizard.run_event_stream(&tab_input[..], &mut out4, 80, 24);
        assert_eq!(code4, Ok(DialogReturnCode::Return));

        // Test run_event_stream with reader returning an I/O error
        let mut out3 = Vec::new();
        let code3 = wizard.run_event_stream(&mut FailingReader, &mut out3, 80, 24);
        assert_eq!(code3, Ok(DialogReturnCode::Return));
    }

    /// Exercises `FailingWriter` step-by-step write/flush failure points in `run_event_stream`.
    fn assert_terminal_wizard_failing_writer_steps() {
        struct FailingWriter {
            successful_writes_before_fail: usize,
            current_writes: usize,
        }
        impl std::io::Write for FailingWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                if self.current_writes >= self.successful_writes_before_fail {
                    return Err(std::io::Error::other("write error"));
                }
                self.current_writes = self.current_writes.saturating_add(1);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                if self.current_writes >= self.successful_writes_before_fail {
                    return Err(std::io::Error::other("flush error"));
                }
                self.current_writes = self.current_writes.saturating_add(1);
                Ok(())
            }
        }

        for fail_step in 0..12 {
            let mut engine = UiEngine::new(EvaluationContext::new());
            engine.add_dialog(DialogDefinition {
                name: "MainDlg".to_string(),
                h_centering: 50,
                v_centering: 50,
                width: 300,
                height: 200,
                attributes: DIALOG_ATTR_VISIBLE,
                title: Some("Main".to_string()),
                control_first: "Btn".to_string(),
                control_default: Some("Btn".to_string()),
                control_cancel: None,
            });
            engine.add_control(
                ControlDefinition::new(
                    "MainDlg",
                    "Btn",
                    ControlType::PushButton,
                    DluRect::new(10, 10, 50, 20),
                    3,
                )
                .text("Finish"),
            );
            engine.add_event(ControlEvent::new(
                "MainDlg",
                "Btn",
                ControlEventType::EndDialog(DialogReturnCode::Exit),
                None,
                1,
            ));
            assert!(engine.set_active_dialog("MainDlg").is_ok());
            let mut wizard = TerminalWizard::new(engine);

            let mut writer1 = FailingWriter {
                successful_writes_before_fail: fail_step,
                current_writes: 0,
            };
            assert_eq!(
                wizard
                    .run_event_stream(&b"\r"[..], &mut writer1, 80, 24)
                    .is_ok(),
                fail_step >= 11
            );

            let mut writer2 = FailingWriter {
                successful_writes_before_fail: fail_step,
                current_writes: 0,
            };
            assert_eq!(
                wizard
                    .run_event_stream(&b""[..], &mut writer2, 80, 24)
                    .is_ok(),
                fail_step >= 8
            );
        }
    }

    /// Tests error propagation in `handle_key`, `handle_event`, and `run_event_stream`.
    #[test]
    fn test_terminal_wizard_error_paths() {
        assert_terminal_wizard_failing_writer_steps();

        let mut engine = UiEngine::new(EvaluationContext::new());
        engine.add_dialog(DialogDefinition {
            name: "ErrDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 300,
            height: 200,
            attributes: DIALOG_ATTR_VISIBLE,
            title: Some("Error Dialog".to_string()),
            control_first: "MyEdit".to_string(),
            control_default: Some("MyBtn".to_string()),
            control_cancel: None,
        });
        engine.add_control(
            ControlDefinition::new(
                "ErrDlg",
                "MyEdit",
                ControlType::Edit,
                DluRect::new(10, 10, 80, 15),
                3,
            )
            .property("EDIT_PROP"),
        );
        engine.add_control(
            ControlDefinition::new(
                "ErrDlg",
                "MyCheck",
                ControlType::CheckBox,
                DluRect::new(10, 30, 80, 15),
                3,
            )
            .property("CHECK_PROP"),
        );
        engine.add_control(
            ControlDefinition::new(
                "ErrDlg",
                "MyRadio",
                ControlType::RadioButtonGroup,
                DluRect::new(10, 50, 80, 15),
                3,
            )
            .property("RADIO_PROP")
            .text("OptA"),
        );
        engine.add_control(
            ControlDefinition::new(
                "ErrDlg",
                "MyBtn",
                ControlType::PushButton,
                DluRect::new(10, 70, 50, 15),
                3,
            )
            .text("Click"),
        );
        assert!(engine.set_active_dialog("ErrDlg").is_ok());
        let mut wizard = TerminalWizard::new(engine);

        wizard.engine_mut().add_event(ControlEvent::new(
            "ErrDlg",
            "MyBtn",
            ControlEventType::EndDialog(DialogReturnCode::Return),
            Some("=".to_string()),
            1,
        ));
        wizard.engine_mut().add_condition(ControlCondition {
            dialog: "ErrDlg".to_string(),
            control: "MyBtn".to_string(),
            action: ControlConditionAction::Hide,
            condition: "=".to_string(),
        });

        for (idx, key) in [
            (3, TuiKey::Enter),
            (1, TuiKey::Space),
            (2, TuiKey::Space),
            (0, TuiKey::Char('z')),
        ] {
            wizard.focused_index = idx;
            assert!(wizard.handle_key(key).is_err());
        }
        wizard.cursor_pos = 1;
        assert!(wizard.handle_key(TuiKey::Backspace).is_err());

        wizard.focused_index = 2;
        assert!(wizard.handle_key(TuiKey::Up).is_err());
        assert!(wizard.handle_key(TuiKey::Down).is_err());

        wizard.focused_index = 3;
        assert!(wizard
            .handle_event(TerminalEvent::Key(TuiKey::Enter), 80, 24)
            .is_err());
        let mut out = Vec::new();
        assert!(wizard
            .run_event_stream(&b"\r"[..], &mut out, 80, 24)
            .is_err());
    }

    /// Adds the 9 controls and `EndDialog` events to `RichDlg` on `engine`.
    fn populate_rich_controls_dialog(engine: &mut UiEngine) {
        for (name, ctype, y, prop, txt) in [
            ("PortInput", ControlType::Edit, 10, Some("MY_PORT"), "abc"),
            (
                "UserInput",
                ControlType::Edit,
                25,
                Some("USER_NAME"),
                "admin",
            ),
            ("CompTree", ControlType::SelectionTree, 45, None, ""),
            ("Progress", ControlType::ProgressBar, 70, None, ""),
            (
                "ModeOpt",
                ControlType::RadioButtonGroup,
                90,
                None,
                "Option X",
            ),
            (
                "LogOpt",
                ControlType::CheckBox,
                110,
                Some("ENABLE_LOGGING"),
                "Enable Logging",
            ),
        ] {
            let mut ctrl =
                ControlDefinition::new("RichDlg", name, ctype, DluRect::new(10, y, 80, 15), 3)
                    .text(txt);
            if let Some(p) = prop {
                ctrl = ctrl.property(p);
            }
            engine.add_control(ctrl);
        }
        for (btn, x, txt, code) in [
            ("OkBtn", 10, "OK", DialogReturnCode::Return),
            ("CancelBtn", 70, "Cancel", DialogReturnCode::Exit),
        ] {
            engine.add_control(
                ControlDefinition::new(
                    "RichDlg",
                    btn,
                    ControlType::PushButton,
                    DluRect::new(x, 130, 50, 15),
                    3,
                )
                .text(txt),
            );
            engine.add_event(ControlEvent::new(
                "RichDlg",
                btn,
                ControlEventType::EndDialog(code),
                None,
                1,
            ));
        }
        let scroll_lines = (1..=20)
            .map(|i| format!("Line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        engine.add_control(
            ControlDefinition::new(
                "RichDlg",
                "ScrollDoc",
                ControlType::ScrollableText,
                DluRect::new(10, 150, 80, 40),
                3,
            )
            .text(scroll_lines),
        );
    }

    /// Builds the `RichDlg` fixture for [`test_terminal_wizard_rich_controls_and_diagnostics`].
    fn setup_rich_controls_wizard() -> TerminalWizard {
        let mut context = EvaluationContext::new();
        context.set_property("MY_PORT", "abc");
        context.set_property("SECRET_PWD", "pass");
        let mut engine = UiEngine::new(context);

        engine.add_dialog(DialogDefinition {
            name: "RichDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 300,
            height: 200,
            attributes: DIALOG_ATTR_VISIBLE,
            title: Some("Rich Controls".to_string()),
            control_first: "PortInput".to_string(),
            control_default: Some("OkBtn".to_string()),
            control_cancel: Some("CancelBtn".to_string()),
        });
        populate_rich_controls_dialog(&mut engine);

        for name in ["CompTree", "Nonexistent"] {
            if let Some(tree_state) = engine.get_control_state_mut("RichDlg", name) {
                tree_state
                    .tree_nodes
                    .push(crate::ui::controls::SelectionTreeNode::new(
                        "Feat",
                        "Core Feature",
                        1024,
                    ));
                tree_state
                    .tree_nodes
                    .push(crate::ui::controls::SelectionTreeNode::new(
                        "Extra",
                        "Extra Feature",
                        2048,
                    ));
            }
        }
        engine.update_progress(60);
        assert!(engine.set_active_dialog("RichDlg").is_ok());
        TerminalWizard::new(engine)
    }

    /// Exercises `ScrollableText`, `SelectionTree`, `RadioButtonGroup`, `PushButton`, and default/cancel activation on `wizard`.
    fn assert_rich_controls_scroll_tree_and_buttons(wizard: &mut TerminalWizard) {
        wizard.focused_index = 8;
        assert_eq!(wizard.scroll_offset(), 0);
        wizard.set_scroll_offset(2);
        assert_eq!(wizard.scroll_offset(), 2);
        assert_eq!(wizard.handle_key(TuiKey::Up), Ok(None));
        assert_eq!(wizard.scroll_offset(), 1);
        assert_eq!(wizard.handle_key(TuiKey::Down), Ok(None));
        assert_eq!(wizard.scroll_offset(), 2);
        assert_eq!(wizard.handle_key(TuiKey::PageDown), Ok(None));
        assert_eq!(wizard.scroll_offset(), 12);
        assert_eq!(wizard.handle_key(TuiKey::PageUp), Ok(None));
        assert_eq!(wizard.scroll_offset(), 2);
        assert_eq!(wizard.handle_key(TuiKey::Home), Ok(None));
        assert_eq!(wizard.scroll_offset(), 0);
        assert_eq!(wizard.handle_key(TuiKey::End), Ok(None));
        assert!(wizard.scroll_offset() > 0);

        wizard.focused_index = 2;
        assert_eq!(wizard.render_frame(80, 50).width, 80);
        assert_eq!(wizard.render_frame(80, 10).height, 10);

        wizard.focused_index = 4;
        assert_eq!(wizard.render_frame(80, 50).width, 80);
        for k in [TuiKey::Up, TuiKey::Down, TuiKey::Space] {
            assert_eq!(wizard.handle_key(k), Ok(None));
        }

        wizard.focused_index = 5;
        assert_eq!(wizard.handle_key(TuiKey::Space), Ok(None));

        wizard.focused_index = 6;
        for k in [
            TuiKey::Left,
            TuiKey::Home,
            TuiKey::PageUp,
            TuiKey::PageDown,
            TuiKey::End,
            TuiKey::Up,
            TuiKey::Down,
            TuiKey::Backspace,
        ] {
            assert_eq!(wizard.handle_key(k), Ok(None));
        }
        assert_eq!(wizard.render_frame(80, 50).width, 80);
        assert_eq!(
            wizard.handle_key(TuiKey::Escape),
            Ok(Some(DialogReturnCode::Exit))
        );

        for (focus, key) in [(0, TuiKey::Enter), (999, TuiKey::Enter), (6, TuiKey::Space)] {
            assert!(wizard.engine_mut().set_active_dialog("RichDlg").is_ok());
            wizard.focused_index = focus;
            assert_eq!(wizard.handle_key(key), Ok(Some(DialogReturnCode::Return)));
        }
    }

    /// Exercises empty-dialog wizard fallbacks and `TerminalBuffer` out-of-bounds/word-wrap invariants.
    fn assert_terminal_buffer_bounds_and_wrapping() {
        let mut no_dlg_wizard = TerminalWizard::new(UiEngine::new(EvaluationContext::new()));
        assert_eq!(no_dlg_wizard.render_frame(80, 24).width, 80);
        assert_eq!(no_dlg_wizard.handle_key(TuiKey::Enter), Ok(None));
        assert_eq!(no_dlg_wizard.handle_key(TuiKey::Escape), Ok(None));

        let mut tbuf = TerminalBuffer::new(10, 10);
        tbuf.draw_box(0, 0, 1, 1, None);
        tbuf.draw_string(20, 20, "out of bounds");
        tbuf.set_char(20, 20, 'X');
        let mut wrap_offset = 0u16;
        TerminalWizard::draw_wrapped_text(
            &mut tbuf,
            0,
            0,
            24,
            2,
            &mut wrap_offset,
            "firstlineoverflowing secondlineoverflowing thirdlineoverflowing",
        );
        assert_eq!(wrap_offset, 1);
        TerminalWizard::draw_wrapped_text(&mut tbuf, 0, 0, 24, 5, &mut wrap_offset, "   ");
        assert_eq!(wrap_offset, 1);
    }

    /// Exercises `NewDialog` transitions, small-buffer wrapping, diagnostics overlay, and exit summary rendering on `wizard`.
    fn assert_rich_controls_transitions_and_diagnostics(wizard: &mut TerminalWizard) {
        assert!(wizard.engine_mut().set_active_dialog("RichDlg").is_ok());
        assert!(wizard
            .engine_mut()
            .update_control_value("RichDlg", "PortInput", "")
            .is_ok());
        wizard.focused_index = 0;
        wizard.cursor_pos = 5;
        assert_eq!(wizard.handle_key(TuiKey::Backspace), Ok(None));
        assert!(!wizard
            .render_frame(80, 50)
            .render_to_string()
            .contains("[!] Invalid port"));

        wizard.focused_index = 999;
        assert_eq!(wizard.handle_key(TuiKey::Backspace), Ok(None));
        assert_eq!(wizard.handle_key(TuiKey::End), Ok(None));

        wizard.engine_mut().clear_control_states();
        wizard.focused_index = 0;
        wizard.cursor_pos = 0;
        for k in [
            TuiKey::Right,
            TuiKey::End,
            TuiKey::Char('X'),
            TuiKey::Backspace,
        ] {
            assert_eq!(wizard.handle_key(k), Ok(None));
        }

        wizard.engine_mut().add_dialog(DialogDefinition {
            name: "NextDlg".to_string(),
            h_centering: 50,
            v_centering: 50,
            width: 200,
            height: 150,
            attributes: DIALOG_ATTR_VISIBLE,
            title: Some("[Unclosed".to_string()),
            control_first: "NextFirst".to_string(),
            control_default: None,
            control_cancel: None,
        });
        wizard.engine_mut().add_control(ControlDefinition::new(
            "NextDlg",
            "NextFirst",
            ControlType::PushButton,
            DluRect::new(10, 10, 50, 15),
            3,
        ));
        wizard.engine_mut().add_control(
            ControlDefinition::new("NextDlg", "LongDesc", ControlType::Text, DluRect::new(10, 30, 300, 40), 3)
                .text("This is a very long description sentence that exceeds the width of the terminal dialog box and wraps onto a second line."),
        );
        wizard.engine_mut().add_control(ControlDefinition::new(
            "NextDlg",
            "BmpCtrl",
            ControlType::Bitmap,
            DluRect::new(0, 0, 100, 40),
            3,
        ));
        wizard.engine_mut().add_control(ControlDefinition::new(
            "RichDlg",
            "NavBtn",
            ControlType::PushButton,
            DluRect::new(10, 180, 50, 15),
            3,
        ));
        wizard.engine_mut().add_event(ControlEvent::new(
            "RichDlg",
            "NavBtn",
            ControlEventType::NewDialog("NextDlg".to_string()),
            None,
            1,
        ));

        wizard.focused_index = 9;
        assert_eq!(wizard.handle_key(TuiKey::Enter), Ok(None));
        assert_eq!(
            wizard.engine().active_dialog().map(|d| d.name.as_str()),
            Some("NextDlg")
        );
        assert_eq!(wizard.focused_index, 0);
        assert!(wizard
            .render_frame(80, 24)
            .render_to_string()
            .contains("[Unclosed"));
        assert_eq!(wizard.handle_key(TuiKey::Char('A')), Ok(None));
        assert_eq!(wizard.render_frame(10, 5).height, 5);
        assert_terminal_buffer_bounds_and_wrapping();
    }

    /// Tests rich controls (`ScrollableText`, `SelectionTree`, Radio, Edit cursor, diagnostics log, summary).
    #[test]
    fn test_terminal_wizard_rich_controls_and_diagnostics() {
        let mut wizard = setup_rich_controls_wizard();

        assert_eq!(wizard.cursor_pos(), 0);
        assert_eq!(wizard.handle_key(TuiKey::Right), Ok(None));
        assert_eq!(wizard.cursor_pos(), 1);
        assert_eq!(wizard.handle_key(TuiKey::Left), Ok(None));
        assert_eq!(wizard.cursor_pos(), 0);
        assert_eq!(wizard.handle_key(TuiKey::Left), Ok(None));
        assert_eq!(wizard.handle_key(TuiKey::Backspace), Ok(None));
        assert_eq!(wizard.cursor_pos(), 0);
        assert_eq!(wizard.handle_key(TuiKey::Char('9')), Ok(None));
        assert_eq!(wizard.cursor_pos(), 1);
        assert_eq!(wizard.handle_key(TuiKey::Home), Ok(None));
        assert_eq!(wizard.cursor_pos(), 0);
        assert_eq!(wizard.handle_key(TuiKey::Char('1')), Ok(None));
        assert_eq!(wizard.cursor_pos(), 1);
        assert_eq!(wizard.handle_key(TuiKey::End), Ok(None));
        assert!(wizard.cursor_pos() > 1);
        assert_eq!(wizard.handle_key(TuiKey::Right), Ok(None));

        assert_eq!(wizard.handle_key(TuiKey::F(2)), Ok(None));
        assert!(wizard.is_diagnostics_log_open());
        assert_eq!(wizard.handle_key(TuiKey::F(2)), Ok(None));
        assert!(!wizard.is_diagnostics_log_open());
        assert_eq!(wizard.handle_key(TuiKey::F(5)), Ok(None));

        wizard.set_action_text("Copying files...");
        let invalid_buf = wizard.render_frame(80, 50).render_to_string();
        assert!(invalid_buf.contains("[!] Invalid port"));
        assert!(invalid_buf.contains("Core Feature"));
        assert!(invalid_buf.contains("60%"));
        assert!(invalid_buf.contains("Copying files..."));

        assert!(wizard
            .engine_mut()
            .update_control_value("RichDlg", "PortInput", "8080")
            .is_ok());
        assert!(!wizard
            .render_frame(80, 50)
            .render_to_string()
            .contains("[!] Invalid port"));

        assert_rich_controls_scroll_tree_and_buttons(&mut wizard);
        assert_rich_controls_transitions_and_diagnostics(&mut wizard);

        wizard.set_action_text("Step 1 of 5");
        assert_eq!(wizard.action_text(), Some("Step 1 of 5"));
        assert!(!wizard.is_diagnostics_log_open());
        wizard
            .engine_mut()
            .append_action_log("Action log diagnostic entry");
        wizard.toggle_diagnostics_log();
        assert!(wizard.is_diagnostics_log_open());
        let diag_buf = wizard.render_frame(80, 24).render_to_string();
        assert!(diag_buf.contains("Diagnostics Log [F2: Close]"));
        assert!(diag_buf.contains("Action log diagnostic entry"));
        wizard.toggle_diagnostics_log();
        assert!(!wizard.is_diagnostics_log_open());

        let exit_str = wizard
            .render_exit_summary(
                80,
                24,
                "MyProduct",
                &[("Web".to_string(), 8080)],
                &["service1".to_string()],
            )
            .render_to_string();
        assert!(exit_str.contains("MyProduct - Setup Complete"));
        assert!(exit_str.contains("service1 (running)"));
        assert!(exit_str.contains("Web: http://localhost:8080"));
    }
}
