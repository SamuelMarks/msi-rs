//! Unit tests for [`GuiDesktopRuntime`] rendering, focus rings, window constraints, and event dispatch.

use super::create_test_engine;
use crate::error::Result;
use crate::execution::properties::EvaluationContext;
use crate::ui::controls::{
    ControlDefinition, ControlType, CONTROL_ATTR_ENABLED, CONTROL_ATTR_PASSWORD_INPUT,
    CONTROL_ATTR_VISIBLE,
};
use crate::ui::engine::{DialogDefinition, UiEngine, DIALOG_ATTR_MODAL, DIALOG_ATTR_VISIBLE};
use crate::ui::events::{
    ControlCondition, ControlConditionAction, ControlEvent, ControlEventType, DialogReturnCode,
};
use crate::ui::layout::{DluRect, FontMetrics};
use crate::ui::renderer::DisplayBackendType;
use crate::ui::theme::{WizardStyle, WizardTheme};
use crate::ui::window::{GuiDesktopRuntime, GuiInputEvent, WindowLifecycleEvent};

/// Verifies [`GuiDesktopRuntime::select_backend_with_fallback`] across all availability permutations.
#[test]
fn test_backend_fallback_selection() {
    assert_eq!(
        GuiDesktopRuntime::select_backend_with_fallback(
            DisplayBackendType::NativeWindow,
            true,
            true
        ),
        DisplayBackendType::NativeWindow
    );
    assert_eq!(
        GuiDesktopRuntime::select_backend_with_fallback(
            DisplayBackendType::NativeWindow,
            false,
            true,
        ),
        DisplayBackendType::TerminalTui
    );
    assert_eq!(
        GuiDesktopRuntime::select_backend_with_fallback(
            DisplayBackendType::NativeWindow,
            false,
            false,
        ),
        DisplayBackendType::SoftwareFramebuffer
    );
    assert_eq!(
        GuiDesktopRuntime::select_backend_with_fallback(
            DisplayBackendType::TerminalTui,
            false,
            true
        ),
        DisplayBackendType::TerminalTui
    );
    assert_eq!(
        GuiDesktopRuntime::select_backend_with_fallback(
            DisplayBackendType::TerminalTui,
            true,
            false,
        ),
        DisplayBackendType::SoftwareFramebuffer
    );
    assert_eq!(
        GuiDesktopRuntime::select_backend_with_fallback(
            DisplayBackendType::SoftwareFramebuffer,
            true,
            true,
        ),
        DisplayBackendType::SoftwareFramebuffer
    );
}

/// Verifies frame rendering, focus ring emission, explicit window dimensions, and `render_software_buffer`.
#[test]
fn test_render_frame_explicit_dimensions_and_software_buffer() -> Result<()> {
    let engine = create_test_engine()?;
    let mut runtime = GuiDesktopRuntime::new(
        engine,
        WizardTheme::mondo(),
        DisplayBackendType::NativeWindow,
    );

    crate::check_eq!(runtime.display_backend(), DisplayBackendType::NativeWindow);
    crate::check_eq!(
        runtime.engine().active_dialog().map(|d| d.name.as_str()),
        Some("WelcomeDlg")
    );
    crate::check_eq!(runtime.engine_mut().action_log().len(), 0);
    crate::check!(format!("{runtime:?}").contains("GuiDesktopRuntime"));

    let (bounds, widgets, draws) = runtime.render_frame();
    crate::check!(bounds.width > 0);
    crate::check_eq!(widgets.len(), 4);
    crate::check_ne!(draws.len(), 0);

    runtime.focused_tab_index = 999;
    let (_, _, draws_no_focus) = runtime.render_frame();
    crate::check_eq!(draws.len(), draws_no_focus.len() + 1);
    crate::check!(runtime.accessibility_tree().nodes().len() >= 2);

    // Explicit width/height override must survive subsequent render_frame calls!
    runtime.set_window_dimensions(Some(640), None);
    crate::check_eq!(runtime.window_config().width, 640);
    runtime.set_window_dimensions(None, Some(480));
    let buf = runtime.render_software_buffer();
    crate::check_eq!(buf.width, 640);
    crate::check_eq!(buf.height, 480);

    // 1x1 and 10x1 buffers skip 2px border stroke cleanly
    runtime.set_window_dimensions(Some(1), Some(1));
    let tiny = runtime.render_software_buffer();
    crate::check_eq!(tiny.width, 1);
    crate::check_eq!(tiny.height, 1);
    runtime.set_window_dimensions(Some(10), Some(1));
    let wide_thin = runtime.render_software_buffer();
    crate::check_eq!(wide_thin.height, 1);

    // Non-interactive WelcomeText skipped when traversing past index 1
    runtime.focused_tab_index = 2;
    crate::check_eq!(runtime.process_event(GuiInputEvent::TextBackspace)?, None);

    // Resizable window skips automatic DLU clamping in render_frame
    runtime.window_config_mut().resizable = true;
    runtime.render_frame();
    Ok(())
}

/// Verifies all [`WizardStyle`] presets and [`WindowLifecycleEvent`] transitions.
#[test]
fn test_style_presets_and_lifecycle_events() -> Result<()> {
    let engine = create_test_engine()?;
    let mut runtime = GuiDesktopRuntime::new(
        engine,
        WizardTheme::mondo(),
        DisplayBackendType::SoftwareFramebuffer,
    );

    for style in [
        WizardStyle::InstallDir,
        WizardStyle::FeatureTree,
        WizardStyle::Mondo,
        WizardStyle::Minimal,
    ] {
        runtime.apply_style_preset(style);
        crate::check_eq!(runtime.theme().style, style);
    }

    crate::check_eq!(
        runtime.enforce_window_constraints(800, 600),
        (
            runtime.window_config().width,
            runtime.window_config().height
        )
    );
    runtime.window_config_mut().resizable = true;
    crate::check_eq!(runtime.enforce_window_constraints(1024, 768), (1024, 768));

    for ev in [
        WindowLifecycleEvent::Opened,
        WindowLifecycleEvent::Focused,
        WindowLifecycleEvent::Unfocused,
        WindowLifecycleEvent::Minimized,
        WindowLifecycleEvent::Restored,
        WindowLifecycleEvent::ResizeRequested {
            width: 800,
            height: 600,
        },
    ] {
        crate::check_eq!(runtime.process_lifecycle_event(ev), None);
        let copied = ev;
        crate::check_eq!(ev, copied);
        crate::check_ne!(format!("{ev:?}").len(), 0);
    }
    crate::check_eq!(runtime.window_config().width, 800);
    crate::check_eq!(
        runtime.process_lifecycle_event(WindowLifecycleEvent::CloseRequested),
        Some(DialogReturnCode::Exit)
    );

    // CloseRequested when cancel button has Retry event
    let mut retry_engine = create_test_engine()?;
    retry_engine.add_event(ControlEvent::new(
        "WelcomeDlg",
        "CancelButton",
        ControlEventType::EndDialog(DialogReturnCode::Retry),
        None,
        0,
    ));
    let mut retry_rt = GuiDesktopRuntime::new(
        retry_engine,
        WizardTheme::mondo(),
        DisplayBackendType::SoftwareFramebuffer,
    );
    crate::check_eq!(
        retry_rt.process_lifecycle_event(WindowLifecycleEvent::CloseRequested),
        Some(DialogReturnCode::Retry)
    );

    // CloseRequested with missing cancel control falls back to DialogReturnCode::Exit
    let mut err_cancel_engine = UiEngine::new(EvaluationContext::new());
    err_cancel_engine.add_dialog(DialogDefinition {
        name: "ErrCancelDlg".to_string(),
        h_centering: 50,
        v_centering: 50,
        width: 200,
        height: 100,
        attributes: DIALOG_ATTR_VISIBLE,
        title: None,
        control_first: String::new(),
        control_default: None,
        control_cancel: Some("NonExistentCancel".to_string()),
    });
    err_cancel_engine.set_active_dialog("ErrCancelDlg")?;
    let mut err_cancel_rt = GuiDesktopRuntime::new(
        err_cancel_engine,
        WizardTheme::mondo(),
        DisplayBackendType::SoftwareFramebuffer,
    );
    crate::check_eq!(
        err_cancel_rt.process_lifecycle_event(WindowLifecycleEvent::CloseRequested),
        Some(DialogReturnCode::Exit)
    );
    Ok(())
}

/// Verifies widget accessibility mapping across all [`ControlType`] variants including password fields.
#[test]
fn test_all_widget_accessibility_roles() -> Result<()> {
    let mut engine = create_test_engine()?;
    let extra_controls = [
        ControlDefinition::new(
            "WelcomeDlg",
            "AgreeCheck",
            ControlType::CheckBox,
            DluRect::new(20, 90, 100, 15),
            3,
        )
        .text("I agree"),
        ControlDefinition::new(
            "WelcomeDlg",
            "NameEdit",
            ControlType::Edit,
            DluRect::new(20, 110, 100, 15),
            3,
        )
        .text("Alice"),
        ControlDefinition::new(
            "WelcomeDlg",
            "SecretEdit",
            ControlType::Edit,
            DluRect::new(20, 130, 100, 15),
            CONTROL_ATTR_VISIBLE | CONTROL_ATTR_ENABLED | CONTROL_ATTR_PASSWORD_INPUT,
        )
        .text("topsecret"),
        ControlDefinition::new(
            "WelcomeDlg",
            "InstallPath",
            ControlType::PathEdit,
            DluRect::new(20, 150, 120, 15),
            3,
        )
        .property("INSTALLDIR")
        .text("/opt/app"),
        ControlDefinition::new(
            "WelcomeDlg",
            "InstallProgress",
            ControlType::ProgressBar,
            DluRect::new(20, 170, 200, 15),
            3,
        ),
        ControlDefinition::new(
            "WelcomeDlg",
            "SepLine",
            ControlType::Line,
            DluRect::new(20, 190, 200, 2),
            3,
        ),
        ControlDefinition::new(
            "WelcomeDlg",
            "BmpImg",
            ControlType::Bitmap,
            DluRect::new(20, 200, 40, 30),
            3,
        ),
        ControlDefinition::new(
            "WelcomeDlg",
            "Tree",
            ControlType::SelectionTree,
            DluRect::new(150, 90, 100, 40),
            3,
        ),
        ControlDefinition::new(
            "WelcomeDlg",
            "VolCost",
            ControlType::VolumeCostList,
            DluRect::new(150, 135, 100, 30),
            3,
        ),
    ];
    for ctrl in extra_controls {
        engine.add_control(ctrl);
    }

    let mut runtime = GuiDesktopRuntime::new(
        engine,
        WizardTheme::mondo(),
        DisplayBackendType::SoftwareFramebuffer,
    );
    let (_, widgets, _) = runtime.render_frame();
    crate::check_eq!(widgets.len(), 13);
    crate::check!(runtime
        .accessibility_tree()
        .nodes()
        .iter()
        .any(|n| n.description.as_deref() == Some("Password field")));
    Ok(())
}

/// Builds a rich interactive `RichDlg` fixture for input and error-path tests.
///
/// # Returns
///
/// Configured [`GuiDesktopRuntime`] with `RichDlg` active.
///
/// # Errors
///
/// Returns [`MsiError`] if activating `RichDlg` fails.
fn create_rich_runtime() -> Result<GuiDesktopRuntime> {
    let mut ctx = EvaluationContext::new();
    ctx.set_property("ProductName", "SuperApp");
    ctx.set_property("TARGET_PORT", "80");
    ctx.set_property("ENABLE_LOGGING", "0");
    ctx.set_property("MODE", "Simple");

    let mut engine = UiEngine::new(ctx);
    engine.add_dialog(DialogDefinition {
        name: "RichDlg".to_string(),
        h_centering: 50,
        v_centering: 50,
        width: 370,
        height: 270,
        attributes: DIALOG_ATTR_VISIBLE | DIALOG_ATTR_MODAL,
        title: Some("[ProductName] Setup".to_string()),
        control_first: "PortEdit".to_string(),
        control_default: Some("NextBtn".to_string()),
        control_cancel: Some("CancelBtn".to_string()),
    });

    for ctrl in [
        ControlDefinition::new(
            "RichDlg",
            "PortEdit",
            ControlType::Edit,
            DluRect::new(20, 20, 60, 15),
            3,
        )
        .property("TARGET_PORT")
        .text("80"),
        ControlDefinition::new(
            "RichDlg",
            "LogCheck",
            ControlType::CheckBox,
            DluRect::new(20, 45, 120, 15),
            3,
        )
        .property("ENABLE_LOGGING")
        .text("Enable Logging"),
        ControlDefinition::new(
            "RichDlg",
            "ModeRadio",
            ControlType::RadioButtonGroup,
            DluRect::new(20, 70, 100, 25),
            3,
        )
        .property("MODE")
        .text("Advanced"),
        ControlDefinition::new(
            "RichDlg",
            "NoTextEdit",
            ControlType::Edit,
            DluRect::new(20, 200, 100, 15),
            3,
        ),
        ControlDefinition::new(
            "RichDlg",
            "NoTextRadio",
            ControlType::RadioButtonGroup,
            DluRect::new(20, 220, 100, 15),
            3,
        ),
        ControlDefinition::new(
            "RichDlg",
            "NextBtn",
            ControlType::PushButton,
            DluRect::new(200, 240, 50, 17),
            3,
        )
        .text("Next >"),
        ControlDefinition::new(
            "RichDlg",
            "CancelBtn",
            ControlType::PushButton,
            DluRect::new(260, 240, 50, 17),
            3,
        )
        .text("Cancel"),
    ] {
        engine.add_control(ctrl);
    }

    engine.add_event(ControlEvent::new(
        "RichDlg",
        "NextBtn",
        ControlEventType::EndDialog(DialogReturnCode::Return),
        None,
        1,
    ));
    engine.add_event(ControlEvent::new(
        "RichDlg",
        "CancelBtn",
        ControlEventType::EndDialog(DialogReturnCode::Exit),
        None,
        1,
    ));
    engine.set_active_dialog("RichDlg")?;

    Ok(GuiDesktopRuntime::new(
        engine,
        WizardTheme::mondo(),
        DisplayBackendType::SoftwareFramebuffer,
    ))
}

/// Verifies keyboard editing, mouse hit-testing, and event loops on `RichDlg`.
#[test]
fn test_rich_input_events_and_mouse_hits() -> Result<()> {
    let mut runtime = create_rich_runtime()?;
    let (_b, _w, _d) = runtime.render_frame();
    crate::check_eq!(runtime.window_config().title, "SuperApp Setup");

    crate::check_eq!(runtime.process_event(GuiInputEvent::TextInput('8'))?, None);
    crate::check_eq!(runtime.process_event(GuiInputEvent::TextBackspace)?, None);
    crate::check_eq!(
        runtime.engine().context().get_property("TARGET_PORT"),
        Some("80")
    );

    crate::check_eq!(
        runtime.process_event(GuiInputEvent::ValueChange {
            control: "PortEdit".to_string(),
            value: "9000".to_string(),
        })?,
        None
    );
    crate::check_eq!(
        runtime.engine().context().get_property("TARGET_PORT"),
        Some("9000")
    );

    crate::check_eq!(
        runtime.process_event(GuiInputEvent::ToggleCheckBox {
            control: "LogCheck".to_string(),
        })?,
        None
    );
    crate::check_eq!(
        runtime.engine().context().get_property("ENABLE_LOGGING"),
        Some("1")
    );

    crate::check_eq!(
        runtime.process_event(GuiInputEvent::SelectRadio {
            group: "ModeRadio".to_string(),
            value: "Advanced".to_string(),
        })?,
        None
    );
    crate::check_eq!(
        runtime.process_event(GuiInputEvent::Scroll { delta_lines: 3 })?,
        None
    );

    let metrics = FontMetrics::default();
    let check_px = DluRect::new(20, 45, 120, 15).to_pixel_rect(&metrics);
    crate::check_eq!(
        runtime.process_event(GuiInputEvent::MouseClick {
            x: check_px.x + 2,
            y: check_px.y + 2,
        })?,
        None
    );
    crate::check_eq!(
        runtime.engine().context().get_property("ENABLE_LOGGING"),
        Some("0")
    );

    for pt in [
        DluRect::new(20, 70, 100, 25).to_pixel_rect(&metrics),
        DluRect::new(20, 220, 100, 15).to_pixel_rect(&metrics),
    ] {
        crate::check_eq!(
            runtime.process_event(GuiInputEvent::MouseClick {
                x: pt.x + 2,
                y: pt.y + 2,
            })?,
            None
        );
    }
    for miss in [(check_px.x + 2, 1), (check_px.x + 2, 9999), (1, 1)] {
        crate::check_eq!(
            runtime.process_event(GuiInputEvent::MouseClick {
                x: miss.0,
                y: miss.1,
            })?,
            None
        );
    }

    let cancel_px = DluRect::new(260, 240, 50, 17).to_pixel_rect(&metrics);
    crate::check_eq!(
        runtime.process_event(GuiInputEvent::MouseClick {
            x: cancel_px.x + 2,
            y: cancel_px.y + 2,
        })?,
        Some(DialogReturnCode::Exit)
    );

    runtime.focused_tab_index = 0;
    crate::check_eq!(runtime.process_event(GuiInputEvent::TabPrev)?, None);
    let prev_idx = runtime.focused_tab_index;
    crate::check_eq!(runtime.process_event(GuiInputEvent::TabPrev)?, None);
    crate::check_eq!(runtime.focused_tab_index, prev_idx - 1);

    crate::check_eq!(
        runtime.run_event_loop([GuiInputEvent::TabNext, GuiInputEvent::SubmitDefault])?,
        Some(DialogReturnCode::Return)
    );
    crate::check_eq!(runtime.run_event_loop([GuiInputEvent::TabNext])?, None);
    Ok(())
}

/// Verifies cleared-state edit fallbacks, `BrowsePath`, and condition error propagation on `RichDlg`.
#[test]
fn test_rich_browse_fallbacks_and_condition_errors() -> Result<()> {
    let mut runtime = create_rich_runtime()?;
    runtime.render_frame();
    let metrics = FontMetrics::default();
    let check_px = DluRect::new(20, 45, 120, 15).to_pixel_rect(&metrics);
    let radio_px = DluRect::new(20, 70, 100, 25).to_pixel_rect(&metrics);

    crate::check_eq!(
        runtime.process_event(GuiInputEvent::BrowsePath {
            control_or_property: "PortEdit".to_string(),
            selected_path: "8443".to_string(),
        })?,
        None
    );
    crate::check_eq!(
        runtime.process_event(GuiInputEvent::BrowsePath {
            control_or_property: "CUSTOM_DIR".to_string(),
            selected_path: "/srv/app".to_string(),
        })?,
        None
    );
    crate::check_eq!(
        runtime.engine().context().get_property("CUSTOM_DIR"),
        Some("/srv/app")
    );

    runtime.engine_mut().clear_control_states();
    runtime.focused_tab_index = 0;
    crate::check_eq!(runtime.process_event(GuiInputEvent::TextInput('X'))?, None);
    runtime.engine_mut().clear_control_states();
    runtime.focused_tab_index = 3;
    crate::check_eq!(runtime.process_event(GuiInputEvent::TextInput('Z'))?, None);
    runtime.focused_tab_index = 5;
    crate::check_eq!(runtime.process_event(GuiInputEvent::TextInput('Q'))?, None);
    runtime.focused_tab_index = 99;
    crate::check_eq!(runtime.process_event(GuiInputEvent::TextBackspace)?, None);

    let mut err_rt = create_rich_runtime()?;
    err_rt.render_frame();
    err_rt.engine_mut().add_condition(ControlCondition {
        dialog: "RichDlg".to_string(),
        control: "NextBtn".to_string(),
        action: ControlConditionAction::Enable,
        condition: "INVALID ===".to_string(),
    });
    err_rt.focused_tab_index = 0;
    for failing_ev in [
        GuiInputEvent::TextInput('1'),
        GuiInputEvent::TextBackspace,
        GuiInputEvent::ValueChange {
            control: "PortEdit".to_string(),
            value: "1".to_string(),
        },
        GuiInputEvent::ToggleCheckBox {
            control: "LogCheck".to_string(),
        },
        GuiInputEvent::SelectRadio {
            group: "ModeRadio".to_string(),
            value: "Advanced".to_string(),
        },
        GuiInputEvent::BrowsePath {
            control_or_property: "PortEdit".to_string(),
            selected_path: "bad".to_string(),
        },
        GuiInputEvent::MouseClick {
            x: check_px.x + 2,
            y: check_px.y + 2,
        },
        GuiInputEvent::MouseClick {
            x: radio_px.x + 2,
            y: radio_px.y + 2,
        },
    ] {
        crate::check!(err_rt.process_event(failing_ev).is_err());
    }
    crate::check!(err_rt
        .run_event_loop([GuiInputEvent::ToggleCheckBox {
            control: "LogCheck".to_string(),
        }])
        .is_err());
    Ok(())
}

/// Verifies edge-case dialogs (no active dialog, zero width/height, missing default/cancel, unclosed format string).
#[test]
fn test_dialog_geometry_and_empty_dialog_edge_cases() -> Result<()> {
    let mut no_dlg_rt = GuiDesktopRuntime::new(
        UiEngine::new(EvaluationContext::new()),
        WizardTheme::mondo(),
        DisplayBackendType::SoftwareFramebuffer,
    );
    let (empty_bounds, empty_widgets, _) = no_dlg_rt.render_frame();
    crate::check_eq!(empty_bounds.width, 0);
    crate::check_eq!(empty_widgets.len(), 0);
    crate::check_eq!(no_dlg_rt.process_event(GuiInputEvent::TabNext)?, None);
    crate::check_eq!(
        no_dlg_rt.process_lifecycle_event(WindowLifecycleEvent::CloseRequested),
        Some(DialogReturnCode::Exit)
    );

    for (name, w, h, title) in [
        ("ZeroDlg", 0, 0, Some("[Unclosed".to_string())),
        ("ZeroHDlg", 100, 0, None),
        ("BareDlg", 120, 80, None),
    ] {
        let mut eng = UiEngine::new(EvaluationContext::new());
        eng.add_dialog(DialogDefinition {
            name: name.to_string(),
            h_centering: 50,
            v_centering: 50,
            width: w,
            height: h,
            attributes: DIALOG_ATTR_VISIBLE,
            title,
            control_first: String::new(),
            control_default: None,
            control_cancel: None,
        });
        eng.set_active_dialog(name)?;
        let mut rt = GuiDesktopRuntime::new(
            eng,
            WizardTheme::mondo(),
            DisplayBackendType::SoftwareFramebuffer,
        );
        let (_, w_list, _) = rt.render_frame();
        crate::check_eq!(w_list.len(), 0);
        crate::check_eq!(rt.process_event(GuiInputEvent::TabNext)?, None);
        crate::check_eq!(rt.process_event(GuiInputEvent::TabPrev)?, None);
        crate::check_eq!(rt.process_event(GuiInputEvent::SubmitDefault)?, None);
        crate::check_eq!(
            rt.process_event(GuiInputEvent::CancelEscape)?,
            Some(DialogReturnCode::Exit)
        );
    }
    Ok(())
}
