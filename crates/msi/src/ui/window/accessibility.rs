//! Semantic UI Accessibility Tree for MSI Dialogs.
//!
//! Publishes a per-frame hierarchy of [`AccessibleNode`] entries describing window bounds,
//! control roles ([`AccessibleRole`]), keyboard focus state, enabled state, and checked state
//! for assistive inspection and automated UI verification.

use crate::ui::layout::PixelRect;
use crate::ui::renderer::UiWidget;

/// Semantic UI control role in an [`AccessibilityTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessibleRole {
    /// Top-level installer window container.
    Window,
    /// Modal or modeless wizard dialog surface.
    Dialog,
    /// Push button control.
    Button,
    /// Two-state checkbox control.
    CheckBox,
    /// Mutually exclusive radio button option.
    RadioButton,
    /// Editable text or path input box.
    TextInput,
    /// Read-only static text, scrollable license text, or list summary.
    StaticText,
    /// Determinate progress bar indicator.
    ProgressIndicator,
    /// Decorative or branding bitmap/icon graphic.
    Image,
}

/// Semantic accessibility node representing a single rendered window or control element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibleNode {
    /// Unique numeric node identifier within the current frame (`1` = root window).
    pub id: u64,
    /// Semantic assistive role of this UI element.
    pub role: AccessibleRole,
    /// Human-readable control label or title announced to assistive clients.
    pub label: String,
    /// Optional secondary value or status description (e.g., percentage or masked state).
    pub description: Option<String>,
    /// Bounding pixel rectangle in client coordinates.
    pub bounds: PixelRect,
    /// Whether this node currently holds keyboard tab focus.
    pub is_focused: bool,
    /// Whether user interaction is currently enabled on this node.
    pub is_enabled: bool,
    /// Tri-state checked/selected flag (`Some(bool)` for checkboxes and radio buttons, `None` otherwise).
    pub is_checked: Option<bool>,
}

/// Per-frame semantic accessibility tree synchronized with [`crate::ui::GuiDesktopRuntime`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccessibilityTree {
    /// Ordered list of semantic nodes published for the most recently rendered frame.
    nodes: Vec<AccessibleNode>,
}

impl AccessibilityTree {
    /// Creates an empty [`AccessibilityTree`].
    ///
    /// # Returns
    ///
    /// Newly initialized empty [`AccessibilityTree`].
    #[must_use]
    pub const fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Replaces the published accessibility node list for the current frame.
    ///
    /// # Arguments
    ///
    /// * `nodes` - Complete ordered node list beginning with the root window node.
    pub fn update_nodes(&mut self, nodes: Vec<AccessibleNode>) {
        self.nodes = nodes;
    }

    /// Returns the slice of published [`AccessibleNode`] entries for the current frame.
    ///
    /// # Returns
    ///
    /// Slice of active [`AccessibleNode`] records.
    #[must_use]
    pub fn nodes(&self) -> &[AccessibleNode] {
        &self.nodes
    }
}

/// Builds the frame's [`AccessibilityTree`] and interactive tab-stop list from mapped widgets.
///
/// # Arguments
///
/// * `window_title` - Evaluated title bar string for the root window node.
/// * `width` - Root window width in pixels.
/// * `height` - Root window height in pixels.
/// * `widgets` - Slice of `(bounds, widget)` pairs produced by [`crate::ui::ImmediateLayoutMapper`].
/// * `focused_tab_index` - Zero-based index of the currently focused interactive tab stop.
///
/// # Returns
///
/// Tuple `(nodes, tab_stops)` where `tab_stops` pairs `(widget_index, bounds)` for focusable controls.
#[must_use]
pub(crate) fn build_frame_accessibility(
    window_title: &str,
    width: u32,
    height: u32,
    widgets: &[(PixelRect, UiWidget)],
    focused_tab_index: usize,
) -> (Vec<AccessibleNode>, Vec<(usize, PixelRect)>) {
    let mut tab_stops: Vec<(usize, PixelRect)> = Vec::new();
    for (idx, (rect, widget)) in widgets.iter().enumerate() {
        if is_focusable_widget(widget) {
            tab_stops.push((idx, *rect));
        }
    }

    let focused_widget_idx = tab_stops.get(focused_tab_index).map(|(idx, _)| *idx);

    let mut nodes = Vec::with_capacity(widgets.len().saturating_add(1));
    nodes.push(AccessibleNode {
        id: 1,
        role: AccessibleRole::Window,
        label: window_title.to_string(),
        description: None,
        bounds: PixelRect::new(
            0,
            0,
            i32::try_from(width).unwrap_or(i32::MAX),
            i32::try_from(height).unwrap_or(i32::MAX),
        ),
        is_focused: false,
        is_enabled: true,
        is_checked: None,
    });

    for (idx, (rect, widget)) in widgets.iter().enumerate() {
        let is_focused = focused_widget_idx == Some(idx);
        if let Some(node) =
            widget_to_accessible_node((idx as u64).saturating_add(2), *rect, widget, is_focused)
        {
            nodes.push(node);
        }
    }

    (nodes, tab_stops)
}

/// Determines whether a [`UiWidget`] is an enabled keyboard-focusable tab stop.
///
/// # Arguments
///
/// * `widget` - Rendered immediate-mode widget descriptor.
///
/// # Returns
///
/// `true` if the widget participates in `Tab` / `Shift+Tab` keyboard focus traversal.
const fn is_focusable_widget(widget: &UiWidget) -> bool {
    match widget {
        UiWidget::Button { is_enabled, .. }
        | UiWidget::CheckBox { is_enabled, .. }
        | UiWidget::Edit { is_enabled, .. }
        | UiWidget::PathEdit { is_enabled, .. }
        | UiWidget::RadioButton { is_enabled, .. } => *is_enabled,
        UiWidget::Label { .. }
        | UiWidget::ProgressBar { .. }
        | UiWidget::Separator { .. }
        | UiWidget::Image { .. }
        | UiWidget::ScrollableText { .. }
        | UiWidget::SelectionTree { .. }
        | UiWidget::VolumeCostList { .. } => false,
    }
}

/// Maps a single [`UiWidget`] to its semantic [`AccessibleNode`], or `None` for purely decorative separators.
///
/// # Arguments
///
/// * `node_id` - Unique numeric node identifier (`>= 2`).
/// * `bounds` - Control bounding rectangle in client pixels.
/// * `widget` - Rendered widget variant.
/// * `is_focused` - Whether this widget currently owns keyboard focus.
///
/// # Returns
///
/// `Some(AccessibleNode)` for semantic widgets, or `None` for [`UiWidget::Separator`].
fn widget_to_accessible_node(
    node_id: u64,
    bounds: PixelRect,
    widget: &UiWidget,
    is_focused: bool,
) -> Option<AccessibleNode> {
    let (role, label, description, is_enabled, is_checked) = match widget {
        UiWidget::Button {
            text, is_enabled, ..
        } => (
            AccessibleRole::Button,
            text.clone(),
            None,
            *is_enabled,
            None,
        ),
        UiWidget::CheckBox {
            text,
            checked,
            is_enabled,
        } => (
            AccessibleRole::CheckBox,
            text.clone(),
            None,
            *is_enabled,
            Some(*checked),
        ),
        UiWidget::RadioButton {
            text,
            selected,
            is_enabled,
            ..
        } => (
            AccessibleRole::RadioButton,
            text.clone(),
            None,
            *is_enabled,
            Some(*selected),
        ),
        UiWidget::Edit {
            text,
            is_password,
            is_enabled,
        } => {
            let desc = if *is_password {
                "Password field".to_string()
            } else {
                text.clone()
            };
            (
                AccessibleRole::TextInput,
                "Edit Field".to_string(),
                Some(desc),
                *is_enabled,
                None,
            )
        }
        UiWidget::PathEdit { path, is_enabled } => (
            AccessibleRole::TextInput,
            "Target Path".to_string(),
            Some(path.clone()),
            *is_enabled,
            None,
        ),
        other => {
            let meta = static_widget_metadata(other)?;
            (meta.role, meta.label, meta.description, true, None)
        }
    };

    Some(AccessibleNode {
        id: node_id,
        role,
        label,
        description,
        bounds,
        is_focused,
        is_enabled,
        is_checked,
    })
}

/// Role, label, and optional description for read-only [`UiWidget`] variants.
struct StaticWidgetMeta {
    /// Semantic role assigned to the widget.
    role: AccessibleRole,
    /// Primary accessible label string.
    label: String,
    /// Optional secondary status or count description.
    description: Option<String>,
}

/// Extracts [`StaticWidgetMeta`] for non-interactive [`UiWidget`] variants.
///
/// # Arguments
///
/// * `widget` - Read-only or decorative [`UiWidget`] variant.
///
/// # Returns
///
/// `Some(StaticWidgetMeta)`, or `None` for [`UiWidget::Separator`].
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Bounded binary format or domain value fits within target integer width; Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
)]
fn static_widget_metadata(widget: &UiWidget) -> Option<StaticWidgetMeta> {
    match widget {
        UiWidget::Label { text, .. } | UiWidget::ScrollableText { text, .. } => {
            Some(StaticWidgetMeta {
                role: AccessibleRole::StaticText,
                label: text.clone(),
                description: None,
            })
        }
        UiWidget::SelectionTree { nodes } => Some(StaticWidgetMeta {
            role: AccessibleRole::StaticText,
            label: format!("Feature Selection Tree ({} root features)", nodes.len()),
            description: None,
        }),
        UiWidget::VolumeCostList { entries } => Some(StaticWidgetMeta {
            role: AccessibleRole::StaticText,
            label: format!("Disk Cost Table ({} volumes)", entries.len()),
            description: None,
        }),
        UiWidget::ProgressBar { fraction } => Some(StaticWidgetMeta {
            role: AccessibleRole::ProgressIndicator,
            label: "Installation Progress".to_string(),
            description: Some(format!("{}%", (fraction.clamp(0.0, 1.0) * 100.0) as u32)),
        }),
        UiWidget::Image { .. } => Some(StaticWidgetMeta {
            role: AccessibleRole::Image,
            label: "Installer Graphic".to_string(),
            description: None,
        }),
        _ => None,
    }
}
