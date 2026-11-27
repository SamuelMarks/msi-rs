//! Native Desktop Windowing Runtime, Semantic Accessibility Tree & X11 Presenter.
//!
//! Implements the interactive desktop GUI runtime for Windows Installer (`.msi`) wizard
//! dialogs without external GUI toolkit dependencies:
//! - [`WindowConfig`] and [`WindowLifecycleEvent`] for modal dialog sizing and window events.
//! - [`GuiInputEvent`] with deterministic script parsing (`--script-events`) for headless CI.
//! - [`AccessibilityTree`], [`AccessibleNode`], and [`AccessibleRole`] publishing semantic UI
//!   focus, bounds, and state metadata per rendered frame.
//! - [`BackgroundTransactionWorker`] for non-blocking background installation progress and
//!   cancellation signaling.
//! - [`GuiDesktopRuntime`] driving [`crate::ui::ImmediateLayoutMapper`] and
//!   [`crate::ui::SoftwareBuffer`] rasterization.
//! - [`X11Session`] and [`connect_x11_display`] presenting [`crate::ui::SoftwareBuffer`] frames
//!   directly to X11 / `XQuartz` servers via the X11R6 Core Protocol (`PutImage`).

/// Semantic UI accessibility node and tree types.
pub mod accessibility;
/// Immediate-mode desktop GUI runtime and input dispatcher.
pub mod runtime;
/// Non-blocking background transaction progress worker.
pub mod worker;
/// Pure-Rust X11R6 Core Protocol window presenter and event loop.
pub mod x11_presenter;

#[cfg(test)]
mod tests;

pub use accessibility::{AccessibilityTree, AccessibleNode, AccessibleRole};
pub use runtime::GuiDesktopRuntime;
pub use worker::{BackgroundTransactionWorker, TransactionProgressTick, TransactionWorkerCommand};
pub use x11_presenter::{connect_x11_display, X11DisplaySpec, X11Session, X11Transport};

use crate::error::{MsiError, Result};

/// Window creation configuration specifying desktop window properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowConfig {
    /// Window title text displayed in the OS title bar.
    pub title: String,
    /// Window client width in pixels.
    pub width: u32,
    /// Window client height in pixels.
    pub height: u32,
    /// Whether the window is user-resizable (standard MSI dialogs are non-resizable).
    pub resizable: bool,
    /// Whether the window should be centered on screen when mapped.
    pub center_on_screen: bool,
    /// Whether caller-supplied pixel dimensions override automatic dialog DLU sizing.
    pub explicit_dimensions: bool,
    /// Optional raw window icon payload (PNG or ICO bytes).
    pub icon_bytes: Option<Vec<u8>>,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Windows Installer Setup".to_string(),
            width: 493,
            height: 360,
            resizable: false,
            center_on_screen: true,
            explicit_dimensions: false,
            icon_bytes: None,
        }
    }
}

/// Window lifecycle and OS window-manager state transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowLifecycleEvent {
    /// Window was created and mapped onto the display surface.
    Opened,
    /// Window gained keyboard input focus.
    Focused,
    /// Window lost keyboard input focus.
    Unfocused,
    /// Window was minimized / iconified.
    Minimized,
    /// Window was restored from minimized state.
    Restored,
    /// Window manager requested a client area resize.
    ResizeRequested {
        /// Requested client width in pixels.
        width: u32,
        /// Requested client height in pixels.
        height: u32,
    },
    /// User clicked the window close (`X`) button or requested window destruction.
    CloseRequested,
}

/// User input events dispatched into [`GuiDesktopRuntime`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuiInputEvent {
    /// Primary mouse button click at `(x, y)` client pixel coordinates.
    MouseClick {
        /// Horizontal client pixel coordinate.
        x: i32,
        /// Vertical client pixel coordinate.
        y: i32,
    },
    /// Keyboard `Tab` key advancing focus to the next interactive control.
    TabNext,
    /// Keyboard `Shift+Tab` key moving focus to the previous interactive control.
    TabPrev,
    /// Keyboard `Enter` key activating the active dialog's default push button.
    SubmitDefault,
    /// Keyboard `Escape` key invoking the active dialog's cancel action.
    CancelEscape,
    /// Printable character typed into the currently focused `Edit` control.
    TextInput(char),
    /// `Backspace` key deleting the trailing character of the focused `Edit` control.
    TextBackspace,
    /// Direct text/property value assignment on a named `Edit` control.
    ValueChange {
        /// Target control identifier in the active dialog.
        control: String,
        /// Replacement text value to store.
        value: String,
    },
    /// Checkbox toggle on a named `CheckBox` control.
    ToggleCheckBox {
        /// Target checkbox control identifier in the active dialog.
        control: String,
    },
    /// Radio option selection on a named `RadioButtonGroup` control.
    SelectRadio {
        /// Target radio group control identifier.
        group: String,
        /// Selected radio button value string.
        value: String,
    },
    /// Vertical mouse-wheel or keyboard scroll delta in lines.
    Scroll {
        /// Signed line delta (positive scrolls downward, negative upward).
        delta_lines: i32,
    },
    /// Native directory/file browse selection updating a path control or property.
    BrowsePath {
        /// Target `PathEdit` control identifier or MSI property name.
        control_or_property: String,
        /// Newly selected filesystem path.
        selected_path: String,
    },
}

impl GuiInputEvent {
    /// Parses a single deterministic script token into a [`GuiInputEvent`].
    ///
    /// Supported token syntax:
    /// - `tab` or `tab-next` -> [`Self::TabNext`]
    /// - `shift-tab` or `tab-prev` -> [`Self::TabPrev`]
    /// - `enter` or `submit` -> [`Self::SubmitDefault`]
    /// - `esc`, `escape`, or `cancel` -> [`Self::CancelEscape`]
    /// - `backspace` -> [`Self::TextBackspace`]
    /// - `click:<x>,<y>` -> [`Self::MouseClick`]
    /// - `char:<c>` -> [`Self::TextInput`]
    /// - `value:<control>=<text>` -> [`Self::ValueChange`]
    /// - `toggle:<control>` -> [`Self::ToggleCheckBox`]
    /// - `radio:<group>=<value>` -> [`Self::SelectRadio`]
    /// - `scroll:<delta>` -> [`Self::Scroll`]
    /// - `browse:<target>=<path>` -> [`Self::BrowsePath`]
    ///
    /// # Arguments
    ///
    /// * `token` - Trimmed event token specification string.
    ///
    /// # Returns
    ///
    /// Parsed [`GuiInputEvent`] instance.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::GuiRuntime`] if `token` has an unknown prefix or malformed arguments.
    pub fn parse_script_token(token: &str) -> Result<Self> {
        let trimmed = token.trim();
        match trimmed {
            "tab" | "tab-next" => return Ok(Self::TabNext),
            "shift-tab" | "tab-prev" => return Ok(Self::TabPrev),
            "enter" | "submit" => return Ok(Self::SubmitDefault),
            "esc" | "escape" | "cancel" => return Ok(Self::CancelEscape),
            "backspace" => return Ok(Self::TextBackspace),
            _ => {}
        }

        let (kind, arg) = trimmed
            .split_once(':')
            .ok_or_else(|| MsiError::GuiRuntime {
                reason: format!("unrecognized GUI script event token '{trimmed}'"),
            })?;

        Self::parse_parameterized_token(kind, arg)
    }

    /// Parses a `kind:arg` parameterized GUI script token.
    ///
    /// # Arguments
    ///
    /// * `kind` - Event verb before the `:` delimiter.
    /// * `arg` - Event payload after the `:` delimiter.
    ///
    /// # Returns
    ///
    /// Parsed [`GuiInputEvent`] instance.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::GuiRuntime`] if coordinates, character counts, or key-value pairs are invalid.
    fn parse_parameterized_token(kind: &str, arg: &str) -> Result<Self> {
        match kind {
            "click" => {
                let (xs, ys) = arg.split_once(',').ok_or_else(|| MsiError::GuiRuntime {
                    reason: format!("click event requires 'x,y' coordinates, got '{arg}'"),
                })?;
                let x = xs.trim().parse::<i32>().map_err(|_| MsiError::GuiRuntime {
                    reason: format!("invalid click X coordinate '{xs}'"),
                })?;
                let y = ys.trim().parse::<i32>().map_err(|_| MsiError::GuiRuntime {
                    reason: format!("invalid click Y coordinate '{ys}'"),
                })?;
                Ok(Self::MouseClick { x, y })
            }
            "char" => {
                let mut chars = arg.chars();
                let ch = chars.next().ok_or_else(|| MsiError::GuiRuntime {
                    reason: "char event requires a single character".to_string(),
                })?;
                if chars.next().is_some() {
                    return Err(MsiError::GuiRuntime {
                        reason: format!("char event expects exactly 1 character, got '{arg}'"),
                    });
                }
                Ok(Self::TextInput(ch))
            }
            "toggle" if !arg.trim().is_empty() => Ok(Self::ToggleCheckBox {
                control: arg.trim().to_string(),
            }),
            "value" => {
                let (ctrl, val) = parse_non_empty_pair(arg, "value")?;
                Ok(Self::ValueChange {
                    control: ctrl,
                    value: val,
                })
            }
            "radio" => {
                let (grp, val) = parse_non_empty_pair(arg, "radio")?;
                Ok(Self::SelectRadio {
                    group: grp,
                    value: val,
                })
            }
            "browse" => {
                let (target, path) = parse_non_empty_pair(arg, "browse")?;
                Ok(Self::BrowsePath {
                    control_or_property: target,
                    selected_path: path,
                })
            }
            "scroll" => {
                let delta_lines = arg
                    .trim()
                    .parse::<i32>()
                    .map_err(|_| MsiError::GuiRuntime {
                        reason: format!("invalid scroll line delta '{arg}'"),
                    })?;
                Ok(Self::Scroll { delta_lines })
            }
            _ => Err(MsiError::GuiRuntime {
                reason: format!("unsupported GUI script event '{kind}:{arg}'"),
            }),
        }
    }

    /// Parses a semicolon- or comma-delimited sequence of script tokens (using `;` when tokens contain `,`).
    ///
    /// Whitespace-only segments are skipped. If the script contains `;`, `;` is used as the
    /// event separator so `click:120,240` coordinates remain intact; otherwise `,` is used.
    ///
    /// # Arguments
    ///
    /// * `script` - Delimited event sequence specification.
    ///
    /// # Returns
    ///
    /// Ordered vector of parsed [`GuiInputEvent`] values.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::GuiRuntime`] if any non-empty token is malformed.
    pub fn parse_script(script: &str) -> Result<Vec<Self>> {
        let trimmed = script.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let sep = if trimmed.contains(';') || trimmed.contains("click:") {
            ';'
        } else {
            ','
        };
        let mut events = Vec::new();
        for part in trimmed.split(sep) {
            if !part.trim().is_empty() {
                events.push(Self::parse_script_token(part)?);
            }
        }
        Ok(events)
    }
}

/// Splits a `key=value` payload and validates that the left-hand key is non-empty.
///
/// # Arguments
///
/// * `raw` - Raw `key=value` string slice.
/// * `event_kind` - Event verb name used in error diagnostics.
///
/// # Returns
///
/// Tuple `(trimmed_key, value)`.
///
/// # Errors
///
/// Returns [`MsiError::GuiRuntime`] if `=` is absent or the left-hand identifier is empty.
fn parse_non_empty_pair(raw: &str, event_kind: &str) -> Result<(String, String)> {
    let (lhs, rhs) = raw.split_once('=').ok_or_else(|| MsiError::GuiRuntime {
        reason: format!("{event_kind} event requires '<target>=<value>', got '{raw}'"),
    })?;
    let key = lhs.trim();
    if key.is_empty() {
        return Err(MsiError::GuiRuntime {
            reason: format!("{event_kind} event target identifier cannot be empty"),
        });
    }
    Ok((key.to_string(), rhs.to_string()))
}
