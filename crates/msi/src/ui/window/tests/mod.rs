//! Modular unit tests for `crate::ui::window` types, script parsing, worker channels, and X11 presentation.

mod runtime_tests;
mod x11_tests;

use crate::error::{MsiError, Result};
use crate::execution::properties::EvaluationContext;
use crate::ui::controls::{ControlDefinition, ControlType};
use crate::ui::engine::{DialogDefinition, UiEngine, DIALOG_ATTR_MODAL, DIALOG_ATTR_VISIBLE};
use crate::ui::events::{ControlEvent, ControlEventType, DialogReturnCode};
use crate::ui::layout::{DluRect, PixelRect};
use crate::ui::window::{
    AccessibilityTree, AccessibleNode, AccessibleRole, BackgroundTransactionWorker, GuiInputEvent,
    TransactionProgressTick, TransactionWorkerCommand, WindowConfig,
};
use std::thread;
use std::time::Duration;

/// Creates a standard `WelcomeDlg` [`UiEngine`] fixture with enabled, disabled, and hidden controls.
///
/// # Returns
///
/// Configured [`UiEngine`] with `WelcomeDlg` active.
///
/// # Errors
///
/// Returns [`MsiError`] if activating `WelcomeDlg` fails.
pub(super) fn create_test_engine() -> Result<UiEngine> {
    let context = EvaluationContext::new();
    let mut engine = UiEngine::new(context);
    engine.add_dialog(DialogDefinition {
        name: "WelcomeDlg".to_string(),
        h_centering: 50,
        v_centering: 50,
        width: 370,
        height: 270,
        attributes: DIALOG_ATTR_VISIBLE | DIALOG_ATTR_MODAL,
        title: Some("Welcome to Setup".to_string()),
        control_first: "NextButton".to_string(),
        control_default: Some("NextButton".to_string()),
        control_cancel: Some("CancelButton".to_string()),
    });

    engine.add_control(
        ControlDefinition::new(
            "WelcomeDlg",
            "NextButton",
            ControlType::PushButton,
            DluRect::new(200, 240, 50, 17),
            3,
        )
        .text("Next >"),
    );
    engine.add_control(
        ControlDefinition::new(
            "WelcomeDlg",
            "CancelButton",
            ControlType::PushButton,
            DluRect::new(260, 240, 50, 17),
            3,
        )
        .text("Cancel"),
    );
    engine.add_control(
        ControlDefinition::new(
            "WelcomeDlg",
            "WelcomeText",
            ControlType::Text,
            DluRect::new(20, 20, 200, 20),
            3,
        )
        .text("Welcome"),
    );
    engine.add_control(
        ControlDefinition::new(
            "WelcomeDlg",
            "DisabledNext",
            ControlType::PushButton,
            DluRect::new(140, 240, 50, 17),
            1,
        )
        .text("Disabled"),
    );
    engine.add_control(
        ControlDefinition::new(
            "WelcomeDlg",
            "HiddenBtn",
            ControlType::PushButton,
            DluRect::new(80, 240, 50, 17),
            2,
        )
        .text("Hidden"),
    );

    engine.add_event(ControlEvent::new(
        "WelcomeDlg",
        "CancelButton",
        ControlEventType::EndDialog(DialogReturnCode::Exit),
        None,
        1,
    ));

    engine.set_active_dialog("WelcomeDlg")?;
    Ok(engine)
}

/// Verifies [`WindowConfig`] default values and [`AccessibilityTree`] node updates.
#[test]
fn test_window_config_and_accessibility_tree() {
    let cfg = WindowConfig::default();
    assert!(!cfg.resizable);
    assert!(cfg.center_on_screen);
    assert!(!cfg.explicit_dimensions);
    assert_eq!(cfg.width, 493);
    assert_eq!(cfg.height, 360);
    assert!(cfg.icon_bytes.is_none());
    assert_eq!(cfg, cfg.clone());
    assert!(format!("{cfg:?}").contains("WindowConfig"));

    let mut tree = AccessibilityTree::new();
    assert_eq!(tree.nodes().len(), 0);

    let node = AccessibleNode {
        id: 1,
        role: AccessibleRole::Dialog,
        label: "Welcome".to_string(),
        description: Some("Installer Step".to_string()),
        bounds: PixelRect::new(0, 0, 100, 100),
        is_focused: true,
        is_enabled: true,
        is_checked: Some(false),
    };
    assert_eq!(node, node.clone());
    assert!(format!("{node:?}").contains("AccessibleNode"));
    assert!(format!("{:?}", AccessibleRole::Window).contains("Window"));

    tree.update_nodes(vec![node]);
    assert_eq!(tree.nodes().len(), 1);
    assert_eq!(tree, tree.clone());
    assert!(format!("{tree:?}").contains("AccessibilityTree"));
}

/// Verifies valid [`GuiInputEvent::parse_script`] and [`GuiInputEvent::parse_script_token`] inputs.
#[test]
fn test_gui_input_event_script_parsing_valid() -> Result<()> {
    crate::check_eq!(GuiInputEvent::parse_script("   ")?, Vec::new());

    let comma_events = GuiInputEvent::parse_script("tab, shift-tab, backspace, enter, esc")?;
    crate::check_eq!(
        comma_events,
        vec![
            GuiInputEvent::TabNext,
            GuiInputEvent::TabPrev,
            GuiInputEvent::TextBackspace,
            GuiInputEvent::SubmitDefault,
            GuiInputEvent::CancelEscape,
        ]
    );

    let rich = GuiInputEvent::parse_script(
        "tab-next; tab-prev; submit; escape; cancel; click:120,240; char:A; toggle:AgreeBox; value:PortEdit=8080; radio:Mode=Custom; browse:INSTALLDIR=/opt/app; scroll:-3;",
    )?;
    crate::check_eq!(
        rich,
        vec![
            GuiInputEvent::TabNext,
            GuiInputEvent::TabPrev,
            GuiInputEvent::SubmitDefault,
            GuiInputEvent::CancelEscape,
            GuiInputEvent::CancelEscape,
            GuiInputEvent::MouseClick { x: 120, y: 240 },
            GuiInputEvent::TextInput('A'),
            GuiInputEvent::ToggleCheckBox {
                control: "AgreeBox".to_string(),
            },
            GuiInputEvent::ValueChange {
                control: "PortEdit".to_string(),
                value: "8080".to_string(),
            },
            GuiInputEvent::SelectRadio {
                group: "Mode".to_string(),
                value: "Custom".to_string(),
            },
            GuiInputEvent::BrowsePath {
                control_or_property: "INSTALLDIR".to_string(),
                selected_path: "/opt/app".to_string(),
            },
            GuiInputEvent::Scroll { delta_lines: -3 },
        ]
    );

    let single_click = GuiInputEvent::parse_script("click:10,20")?;
    crate::check_eq!(
        single_click,
        vec![GuiInputEvent::MouseClick { x: 10, y: 20 }]
    );
    Ok(())
}

/// Verifies error branches in [`GuiInputEvent::parse_script_token`] for malformed script tokens.
#[test]
fn test_gui_input_event_script_parsing_errors() {
    let invalid_cases = [
        "unknown_word",
        "click:120",
        "click:not_x,20",
        "click:10,not_y",
        "char:",
        "char:AB",
        "toggle:   ",
        "value:missing_equals",
        "value:=empty_lhs",
        "radio:no_eq",
        "browse:=bad",
        "scroll:nan",
        "unsupported:arg",
    ];
    for bad in invalid_cases {
        let res = GuiInputEvent::parse_script(bad);
        assert!(
            matches!(res, Err(MsiError::GuiRuntime { .. })),
            "expected GuiRuntime error for '{bad}', got {res:?}"
        );
    }
}

/// Verifies [`BackgroundTransactionWorker`] progress polling, cancellation, panic boundary, and join states.
#[test]
fn test_background_transaction_worker_lifecycle() -> Result<()> {
    let mut worker = BackgroundTransactionWorker::spawn(|tx, rx| {
        thread::sleep(Duration::from_millis(5));
        crate::check!(tx
            .send(TransactionProgressTick {
                percent: 40,
                time_remaining_secs: Some(30),
                progress1: 2,
                progress2: 5,
                action_text: "Extracting files".to_string(),
            })
            .is_ok());
        crate::check!(tx
            .send(TransactionProgressTick {
                percent: 100,
                time_remaining_secs: Some(0),
                progress1: 5,
                progress2: 5,
                action_text: "Done".to_string(),
            })
            .is_ok());
        Ok(rx.try_recv().is_err())
    });

    while worker.poll_progress().is_none() {
        thread::yield_now();
    }
    crate::check!(worker.current_percent() >= 40);
    crate::check_ne!(worker.current_action_text().len(), 0);
    crate::check!(!worker.is_cancelled());
    crate::check!(format!("{worker:?}").contains("BackgroundTransactionWorker"));
    crate::check!(worker.join()?);

    let mut cancel_worker = BackgroundTransactionWorker::spawn(|tx, rx| {
        crate::check!(tx
            .send(TransactionProgressTick {
                percent: 10,
                time_remaining_secs: None,
                progress1: 1,
                progress2: 10,
                action_text: "Starting".to_string(),
            })
            .is_ok());
        loop {
            if rx.try_recv() == Ok(TransactionWorkerCommand::Cancel) {
                return Ok(false);
            }
            thread::sleep(Duration::from_millis(5));
        }
    });
    while cancel_worker.poll_progress().is_none() {
        thread::yield_now();
    }
    cancel_worker.request_cancel()?;
    crate::check!(cancel_worker.is_cancelled());
    crate::check!(!cancel_worker.join()?);

    let mut closed_rx_worker = BackgroundTransactionWorker::spawn(|_tx, rx| {
        drop(rx);
        thread::sleep(Duration::from_millis(10));
        Ok(true)
    });
    thread::sleep(Duration::from_millis(20));
    crate::check!(matches!(
        closed_rx_worker.request_cancel(),
        Err(MsiError::WorkerIpcError { .. })
    ));
    crate::check!(closed_rx_worker.join()?);

    let panic_worker = BackgroundTransactionWorker::spawn(|_tx, _rx| {
        std::panic::resume_unwind(Box::new("worker panic"))
    });
    crate::check!(matches!(
        panic_worker.join(),
        Err(MsiError::PanicBoundary { .. })
    ));

    let mut taken_handle_worker = BackgroundTransactionWorker::spawn(|_tx, _rx| Ok(true));
    if let Some(h) = taken_handle_worker.worker_handle.take() {
        crate::check!(h.join().is_ok());
    }
    crate::check!(!taken_handle_worker.join()?);
    Ok(())
}
