//! Runtime Construction, State Export, Screenshot Rendering & X11 Window Execution.

use crate::GuiCli;
use msi::execution::EvaluationContext;
use msi::ui::{
    connect_x11_display, DialogDefinition, DisplayBackendType, GuiDesktopRuntime, GuiInputEvent,
    WizardStyle, WizardTheme, X11DisplaySpec,
};
use std::path::PathBuf;
use std::process::ExitCode;

/// Creates a standalone default `WelcomeDlg` [`GuiDesktopRuntime`] when launched without an `.msi` file.
///
/// # Arguments
///
/// * `theme_style` - Selected [`WizardStyle`] visual preset.
/// * `backend` - Selected [`DisplayBackendType`] presentation target.
/// * `width_override` - Optional explicit client width in pixels.
/// * `height_override` - Optional explicit client height in pixels.
///
/// # Returns
///
/// Initialized [`GuiDesktopRuntime`] with `WelcomeDlg` active.
#[must_use]
pub fn create_standalone_runtime(
    theme_style: WizardStyle,
    backend: DisplayBackendType,
    width_override: Option<u32>,
    height_override: Option<u32>,
) -> GuiDesktopRuntime {
    let mut context = EvaluationContext::new();
    context.set_property("ProductName", "Sample Application");
    context.set_property("ProductVersion", "1.0.0");
    context.set_property("Manufacturer", "Example Corp");

    let mut engine = msi::ui::UiEngine::new(context);
    engine.add_dialog(DialogDefinition {
        name: "WelcomeDlg".to_string(),
        h_centering: 50,
        v_centering: 50,
        width: 370,
        height: 270,
        attributes: msi::ui::DIALOG_ATTR_VISIBLE | msi::ui::DIALOG_ATTR_MODAL,
        title: Some("Welcome to [ProductName] Setup".to_string()),
        control_first: "NextButton".to_string(),
        control_default: Some("NextButton".to_string()),
        control_cancel: Some("CancelButton".to_string()),
    });

    engine.add_control(
        msi::ui::ControlDefinition::new(
            "WelcomeDlg",
            "NextButton",
            msi::ui::ControlType::PushButton,
            msi::ui::DluRect::new(236, 243, 56, 17),
            3,
        )
        .text("Next >"),
    );
    engine.add_control(
        msi::ui::ControlDefinition::new(
            "WelcomeDlg",
            "CancelButton",
            msi::ui::ControlType::PushButton,
            msi::ui::DluRect::new(304, 243, 56, 17),
            3,
        )
        .text("Cancel"),
    );
    engine.add_event(msi::ui::ControlEvent::new(
        "WelcomeDlg",
        "CancelButton",
        msi::ui::ControlEventType::EndDialog(msi::ui::DialogReturnCode::Exit),
        None,
        1,
    ));
    drop(engine.set_active_dialog("WelcomeDlg"));

    let theme = match theme_style {
        WizardStyle::Mondo => WizardTheme::mondo(),
        WizardStyle::InstallDir => WizardTheme::install_dir(),
        WizardStyle::FeatureTree => WizardTheme::feature_tree(),
        WizardStyle::Minimal => WizardTheme::minimal(),
    };

    let mut runtime = GuiDesktopRuntime::new(engine, theme, backend);
    runtime.set_window_dimensions(width_override, height_override);
    runtime
}

/// Creates a [`GuiDesktopRuntime`] populated from an opened [`msi::Package`]'s `Property` and UI tables.
///
/// # Arguments
///
/// * `package` - Opened `.msi` [`msi::Package`] instance.
/// * `theme_style` - Selected [`WizardStyle`] visual preset.
/// * `backend` - Selected [`DisplayBackendType`] presentation target.
/// * `width_override` - Optional explicit client width in pixels.
/// * `height_override` - Optional explicit client height in pixels.
///
/// # Returns
///
/// Configured [`GuiDesktopRuntime`] loaded with all package UI dialogs, controls, events, and conditions.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if any package UI table or `ControlCondition` expression is malformed.
pub fn create_package_runtime(
    package: &msi::Package,
    theme_style: WizardStyle,
    backend: DisplayBackendType,
    width_override: Option<u32>,
    height_override: Option<u32>,
) -> msi::Result<GuiDesktopRuntime> {
    let mut context = EvaluationContext::new();
    for rec in package.database().get_records("Property") {
        if let (
            Some(msi::database::tables::record::FieldValue::String(k)),
            Some(msi::database::tables::record::FieldValue::String(v)),
        ) = (rec.get(0), rec.get(1))
        {
            context.set_property(k, v);
        }
    }
    let mut runtime =
        create_standalone_runtime(theme_style, backend, width_override, height_override);
    *runtime.engine_mut().context_mut() = context;
    runtime
        .engine_mut()
        .load_from_database(package.database())?;
    Ok(runtime)
}

/// Dialog targeting, progress telemetry, state export, and PNG screenshot options for `msi-gui`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuiCaptureOptions {
    /// Optional dialog identifier to activate prior to rendering (`WelcomeDlg`, `CustomizeDlg`, etc.).
    pub dialog: Option<String>,
    /// Optional determinate progress bar percentage (`0..=100`).
    pub progress: Option<u32>,
    /// Optional `ActionText` status description override.
    pub action_text: Option<String>,
    /// Optional action telemetry log lines rendered inside `ProgressDlg`.
    pub action_logs: Vec<String>,
    /// Optional output PNG file path written directly from [`msi::ui::SoftwareBuffer`].
    pub screenshot_path: Option<PathBuf>,
    /// Optional output file path receiving the structured [`export_runtime_state`] report.
    pub dump_state_path: Option<PathBuf>,
}

impl GuiCaptureOptions {
    /// Reads capture options from `MSI_GUI_*` environment variables.
    ///
    /// # Returns
    ///
    /// Populated [`GuiCaptureOptions`] from the process environment.
    #[must_use]
    pub fn from_env() -> Self {
        let dialog = std::env::var("MSI_GUI_DIALOG")
            .ok()
            .filter(|s| !s.is_empty());
        let progress = std::env::var("MSI_GUI_PROGRESS")
            .ok()
            .and_then(|s| s.parse::<u32>().ok());
        let action_text = std::env::var("MSI_GUI_ACTION_TEXT")
            .ok()
            .filter(|s| !s.is_empty());
        let raw_logs = std::env::var("MSI_GUI_ACTION_LOG").unwrap_or_default();
        let action_logs = raw_logs
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(ToString::to_string)
            .collect();
        let screenshot_path = std::env::var_os("MSI_GUI_SCREENSHOT")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let dump_state_path = std::env::var_os("MSI_GUI_DUMP_STATE")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        Self {
            dialog,
            progress,
            action_text,
            action_logs,
            screenshot_path,
            dump_state_path,
        }
    }

    /// Merges CLI flags over environment defaults (`cli` fields take precedence when `Some`/non-empty).
    ///
    /// # Arguments
    ///
    /// * `cli` - Parsed [`GuiCli`] command-line flags.
    ///
    /// # Returns
    ///
    /// Combined [`GuiCaptureOptions`].
    #[must_use]
    pub fn from_cli_and_env(cli: &GuiCli) -> Self {
        let env_opts = Self::from_env();
        let action_logs = if cli.action_logs.is_empty() {
            env_opts.action_logs
        } else {
            cli.action_logs.clone()
        };
        Self {
            dialog: cli.dialog.clone().or(env_opts.dialog),
            progress: cli.progress.or(env_opts.progress),
            action_text: cli.action_text.clone().or(env_opts.action_text),
            action_logs,
            screenshot_path: cli.screenshot.clone().or(env_opts.screenshot_path),
            dump_state_path: cli.dump_state.clone().or(env_opts.dump_state_path),
        }
    }
}

/// Formats the live evaluated dialog, control, feature tree, and property state of a [`GuiDesktopRuntime`].
///
/// # Arguments
///
/// * `runtime` - Active [`GuiDesktopRuntime`] to inspect.
///
/// # Returns
///
/// Structured multi-line key-value report suitable for inspection and automated assertions.
#[must_use]
pub fn export_runtime_state(runtime: &GuiDesktopRuntime) -> String {
    use std::fmt::Write;

    let mut out = String::new();
    let engine = runtime.engine();
    let ctx = engine.context();

    let product_name = ctx
        .get_property("ProductName")
        .unwrap_or("Sample Application");
    writeln!(out, "WINDOW_TITLE={product_name} Setup - msi-gui").unwrap_or(());
    writeln!(out, "THEME_STYLE={:?}", runtime.theme().style).unwrap_or(());

    for key in [
        "ProductName",
        "ProductVersion",
        "Manufacturer",
        "ProductCode",
        "SelectionDescription",
        "SelectionSize",
    ] {
        if let Some(val) = ctx.get_property(key) {
            writeln!(out, "PROP:{key}={val}").unwrap_or(());
        }
    }

    if let Some(dlg) = engine.active_dialog() {
        write_active_dialog_state(&mut out, engine, &dlg.name, dlg.title.as_deref());
    }

    for entry in engine.action_log() {
        writeln!(out, "ACTION_LOG:{entry}").unwrap_or(());
    }
    out
}

/// Appends active dialog controls, feature tree nodes, and volume costs to `out`.
///
/// # Arguments
///
/// * `out` - Destination string buffer.
/// * `engine` - Active [`msi::ui::UiEngine`].
/// * `dlg_name` - Active dialog identifier.
/// * `raw_title` - Optional unformatted dialog title template.
fn write_active_dialog_state(
    out: &mut String,
    engine: &msi::ui::UiEngine,
    dlg_name: &str,
    raw_title: Option<&str>,
) {
    use std::fmt::Write;

    let formatted_title = engine
        .context()
        .format_string(raw_title.unwrap_or(dlg_name))
        .unwrap_or_default();
    writeln!(out, "ACTIVE_DIALOG={dlg_name}").unwrap_or(());
    writeln!(out, "DIALOG_TITLE={formatted_title}").unwrap_or(());

    for def in engine.get_dialog_controls(dlg_name) {
        let state = engine.get_control_state(dlg_name, def.control());
        let (vis, en, def_btn, pct, txt) = state.map_or_else(
            || {
                (
                    def.is_visible_by_default(),
                    def.is_enabled_by_default(),
                    false,
                    0,
                    def.text_template().unwrap_or("").to_string(),
                )
            },
            |s| {
                (
                    s.is_visible,
                    s.is_enabled,
                    s.is_default,
                    s.progress_percent,
                    s.current_text.clone(),
                )
            },
        );
        let r = def.rect();
        let escaped_txt = txt.replace('\x0d', "").replace('\x0a', r"\n");
        writeln!(
            out,
            "CONTROL:{}|{}|{},{},{},{}|visible={vis}|enabled={en}|default={def_btn}|progress={pct}|text={escaped_txt}",
            def.control(),
            def.control_type().as_str(),
            r.x,
            r.y,
            r.width,
            r.height
        )
        .unwrap_or(());
        if let Some(st) = state {
            for node in &st.tree_nodes {
                let desc = node.description.as_deref().unwrap_or("");
                writeln!(
                    out,
                    "TREE_NODE:0|{}|{}|{}|{:?}|{desc}",
                    node.feature, node.title, node.size_bytes, node.install_state
                )
                .unwrap_or(());
                for child in &node.children {
                    let cdesc = child.description.as_deref().unwrap_or("");
                    writeln!(
                        out,
                        "TREE_NODE:1|{}|{}|{}|{:?}|{cdesc}",
                        child.feature, child.title, child.size_bytes, child.install_state
                    )
                    .unwrap_or(());
                }
            }
            for vol in &st.volume_entries {
                writeln!(
                    out,
                    "VOLUME_COST:{}|{}|{}|{}|{}",
                    vol.volume, vol.drive_type, vol.volume_size, vol.required_space, vol.free_space
                )
                .unwrap_or(());
            }
        }
    }
}

/// Applies dialog selection, progress updates, state export, and PNG screenshot rendering to `runtime`.
///
/// # Arguments
///
/// * `runtime` - Mutable [`GuiDesktopRuntime`] to update and render.
/// * `opts` - Capture configuration specifying dialog, telemetry, dump path, and PNG path.
///
/// # Returns
///
/// `Ok(())` when all requested state updates and file exports complete.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if `opts.dialog` is missing or writing state/PNG files fails.
pub fn apply_capture_options(
    runtime: &mut GuiDesktopRuntime,
    opts: &GuiCaptureOptions,
) -> msi::Result<()> {
    apply_runtime_mutations(runtime, opts)?;
    export_capture_artifacts(runtime, opts)
}

/// Applies pre-event-loop dialog, progress, `ActionText`, and action-log overrides to `runtime`.
///
/// # Arguments
///
/// * `runtime` - Mutable [`GuiDesktopRuntime`].
/// * `opts` - Capture options containing dialog and progress overrides.
///
/// # Returns
///
/// `Ok(())` once dialog and telemetry mutations are applied.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if `opts.dialog` does not exist in the UI engine.
fn apply_runtime_mutations(
    runtime: &mut GuiDesktopRuntime,
    opts: &GuiCaptureOptions,
) -> msi::Result<()> {
    if let Some(ref dlg_name) = opts.dialog {
        runtime.engine_mut().set_active_dialog(dlg_name)?;
    }
    if let Some(pct) = opts.progress {
        runtime.engine_mut().update_progress(pct);
    }
    if let Some(ref act_txt) = opts.action_text {
        if let Some(dlg_name) = runtime.engine().active_dialog().map(|d| d.name.clone()) {
            if let Some(st) = runtime
                .engine_mut()
                .get_control_state_mut(&dlg_name, "ActionText")
            {
                st.current_text.clone_from(act_txt);
            }
        }
    }
    for log_entry in &opts.action_logs {
        runtime.engine_mut().append_action_log(log_entry.clone());
    }
    Ok(())
}

/// Writes optional state dump and `SoftwareBuffer` PNG screenshot artifacts to disk.
///
/// # Arguments
///
/// * `runtime` - Mutable [`GuiDesktopRuntime`] to snapshot.
/// * `opts` - Capture options containing output file paths.
///
/// # Returns
///
/// `Ok(())` once all requested files are written.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if writing the state dump or PNG file fails.
fn export_capture_artifacts(
    runtime: &mut GuiDesktopRuntime,
    opts: &GuiCaptureOptions,
) -> msi::Result<()> {
    if let Some(ref dump_path) = opts.dump_state_path {
        let state_report = export_runtime_state(runtime);
        std::fs::write(dump_path, state_report)?;
    }
    if let Some(ref png_path) = opts.screenshot_path {
        let buf = runtime.render_software_buffer();
        buf.save_png(png_path)?;
    }
    Ok(())
}

/// Probes whether a reachable X11 display endpoint is configured.
///
/// # Arguments
///
/// * `explicit_display` - Optional `--display` CLI flag override.
///
/// # Returns
///
/// `Some(display_string)` if a valid X11 socket/TCP endpoint is configured and reachable, or `None`.
fn resolve_available_display(explicit_display: Option<&str>) -> Option<String> {
    let raw =
        explicit_display.map_or_else(|| std::env::var("DISPLAY").ok(), |d| Some(d.to_string()))?;
    let spec = X11DisplaySpec::parse(&raw).ok()?;
    match spec {
        X11DisplaySpec::UnixSocket(path) if path.exists() => Some(raw),
        X11DisplaySpec::Tcp { .. } if explicit_display.is_some() => Some(raw),
        _ => None,
    }
}

/// Executes `msi-gui` using explicit [`GuiCli`] and [`GuiCaptureOptions`].
///
/// # Arguments
///
/// * `cli` - Parsed command-line options.
/// * `capture` - Dialog targeting, state export, and screenshot capture options.
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] on clean wizard exit or artifact export, [`ExitCode::FAILURE`] on error.
#[must_use = "process exit code must be handled"]
pub fn run_gui_with_options(cli: &GuiCli, capture: &GuiCaptureOptions) -> ExitCode {
    match execute_gui(cli, capture) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// Fallible core driver backing [`run_gui_with_options`].
///
/// # Arguments
///
/// * `cli` - Parsed command-line options.
/// * `capture` - Capture options.
///
/// # Returns
///
/// `Ok(())` on successful interactive session or headless export.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if package loading, script parsing, X11 presentation, or artifact I/O fails.
fn execute_gui(cli: &GuiCli, capture: &GuiCaptureOptions) -> msi::Result<()> {
    let active_display = if cli.headless {
        None
    } else {
        resolve_available_display(cli.display.as_deref())
    };
    let resolved_backend = GuiDesktopRuntime::select_backend_with_fallback(
        cli.backend.into(),
        active_display.is_some(),
        false,
    );

    let mut runtime = if let Some(ref pkg_path) = cli.package {
        let pkg = msi::Package::open(pkg_path)?;
        create_package_runtime(
            &pkg,
            cli.theme.into(),
            resolved_backend,
            cli.width,
            cli.height,
        )?
    } else {
        create_standalone_runtime(cli.theme.into(), resolved_backend, cli.width, cli.height)
    };

    let (req_w, req_h) = (
        cli.width.unwrap_or_else(|| runtime.window_config().width),
        cli.height.unwrap_or_else(|| runtime.window_config().height),
    );
    let _clamped_dims: (u32, u32) = runtime.enforce_window_constraints(req_w, req_h);

    apply_runtime_mutations(&mut runtime, capture)?;

    if let Some(ref script) = cli.script_events {
        let events = GuiInputEvent::parse_script(script)?;
        runtime.run_event_loop(events)?;
    }

    export_capture_artifacts(&mut runtime, capture)?;

    if cli.headless
        || cli.script_events.is_some()
        || capture.screenshot_path.is_some()
        || capture.dump_state_path.is_some()
    {
        runtime.render_software_buffer();
        return Ok(());
    }

    let target_x11 = if cli.backend == crate::CliBackend::Native {
        cli.display.clone().or(active_display)
    } else {
        None
    };
    if let Some(disp) = target_x11 {
        return run_x11_window(&disp, &mut runtime);
    }

    runtime.render_software_buffer();
    Ok(())
}

/// Connects to `display` via X11R6 and drives `runtime` interactively until dialog completion.
///
/// # Arguments
///
/// * `display` - X11 `DISPLAY` specification string.
/// * `runtime` - Mutable [`GuiDesktopRuntime`] to present and pump.
///
/// # Returns
///
/// `Ok(())` when the interactive X11 wizard closes cleanly.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if X11 connection setup or event loop execution fails.
fn run_x11_window(display: &str, runtime: &mut GuiDesktopRuntime) -> msi::Result<()> {
    runtime.render_frame();
    let w = u16::try_from(runtime.window_config().width).unwrap_or(493);
    let h = u16::try_from(runtime.window_config().height).unwrap_or(360);
    let title = runtime.window_config().title.clone();
    let mut session = connect_x11_display(display, w, h, &title)?;
    session.run_interactive_loop(runtime)?;
    Ok(())
}

/// Executes `msi-gui` merging [`GuiCli`] flags with `MSI_GUI_*` environment options.
///
/// # Arguments
///
/// * `cli` - Parsed command-line options.
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] on clean exit, [`ExitCode::FAILURE`] on error.
#[must_use = "process exit code must be handled"]
pub fn run_gui(cli: &GuiCli) -> ExitCode {
    let capture = GuiCaptureOptions::from_cli_and_env(cli);
    run_gui_with_options(cli, &capture)
}
