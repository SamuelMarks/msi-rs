//! Unit tests for `msi-gui` CLI parsing, runtime creation, X11 presentation, and PNG screenshot capture.

use crate::{
    apply_capture_options, create_package_runtime, create_standalone_runtime, export_runtime_state,
    main, run_gui, run_gui_with_options, run_with_args, CliBackend, CliTheme, GuiCaptureOptions,
    GuiCli,
};
use clap::{CommandFactory, FromArgMatches, Parser};
use msi::execution::EvaluationContext;
use msi::ui::{DisplayBackendType, GuiDesktopRuntime, WizardStyle, WizardTheme};
#[cfg(unix)]
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Mutex;
#[cfg(unix)]
use std::thread;

/// Process-wide mutex serializing `DISPLAY` and `MSI_GUI_*` environment variable mutations in tests.
static ENV_LOCK: Mutex<()> = Mutex::new(());

/// Builds a default [`GuiCli`] test instance in headless software mode.
///
/// # Returns
///
/// Default [`GuiCli`] configured for deterministic unit testing.
fn base_cli() -> GuiCli {
    GuiCli {
        package: None,
        theme: CliTheme::Mondo,
        backend: CliBackend::Software,
        width: None,
        height: None,
        headless: true,
        script_events: None,
        display: None,
        dialog: None,
        progress: None,
        action_text: None,
        action_logs: Vec::new(),
        screenshot: None,
        dump_state: None,
    }
}

/// Verifies [`GuiCli`] argument parsing, `ValueEnum` conversions, and `clap` trait derivations.
#[test]
fn test_gui_cli_parsing_and_enum_conversions() {
    let cli = GuiCli::parse_from([
        "msi-gui",
        "package.msi",
        "--theme",
        "mondo",
        "--backend",
        "native",
        "--width",
        "600",
        "--height",
        "450",
        "--headless",
        "--script-events",
        "tab-next;cancel",
        "--dialog",
        "WelcomeDlg",
        "--progress",
        "65",
        "--action-text",
        "Copying files",
        "--action-log",
        "Step 1",
    ]);

    assert_eq!(cli.package, Some(PathBuf::from("package.msi")));
    assert_eq!(cli.theme, CliTheme::Mondo);
    assert_eq!(cli.backend, CliBackend::Native);
    assert_eq!(cli.width, Some(600));
    assert_eq!(cli.height, Some(450));
    assert!(cli.headless);
    assert_eq!(cli.script_events.as_deref(), Some("tab-next;cancel"));
    assert_eq!(cli.dialog.as_deref(), Some("WelcomeDlg"));
    assert_eq!(cli.progress, Some(65));
    assert_eq!(cli.action_text.as_deref(), Some("Copying files"));
    assert_eq!(cli.action_logs, vec!["Step 1".to_string()]);
    assert_eq!(cli, cli.clone());
    assert!(format!("{cli:?}").contains("GuiCli"));

    assert_eq!(WizardStyle::from(CliTheme::Mondo), WizardStyle::Mondo);
    assert_eq!(
        WizardStyle::from(CliTheme::InstallDir),
        WizardStyle::InstallDir
    );
    assert_eq!(
        WizardStyle::from(CliTheme::FeatureTree),
        WizardStyle::FeatureTree
    );
    assert_eq!(WizardStyle::from(CliTheme::Minimal), WizardStyle::Minimal);

    assert_eq!(
        DisplayBackendType::from(CliBackend::Native),
        DisplayBackendType::NativeWindow
    );
    assert_eq!(
        DisplayBackendType::from(CliBackend::Software),
        DisplayBackendType::SoftwareFramebuffer
    );
    assert_eq!(
        DisplayBackendType::from(CliBackend::Tui),
        DisplayBackendType::TerminalTui
    );

    let cmd = GuiCli::command();
    assert_eq!(cmd.get_name(), "msi-gui");
    if let Ok(mut m) =
        GuiCli::command().try_get_matches_from(["msi-gui", "--backend", "softbuffer"])
    {
        if let Ok(mut parsed) = GuiCli::from_arg_matches_mut(&mut m) {
            assert_eq!(parsed.backend, CliBackend::Software);
            if let Ok(mut m2) =
                GuiCli::command().try_get_matches_from(["msi-gui", "--theme", "minimal"])
            {
                assert!(parsed.update_from_arg_matches_mut(&mut m2).is_ok());
                assert_eq!(parsed.theme, CliTheme::Minimal);
            }
        }
    }
}

/// Verifies `run_with_args`, `--help`, invalid CLI flags, `main()`, and standalone dimension overrides.
#[test]
fn test_standalone_runtime_and_entrypoints() {
    let sized = create_standalone_runtime(
        WizardStyle::Mondo,
        DisplayBackendType::SoftwareFramebuffer,
        Some(640),
        Some(420),
    );
    assert_eq!(sized.window_config().width, 640);
    assert_eq!(sized.window_config().height, 420);
    assert_eq!(
        sized.theme().banner_width,
        WizardTheme::mondo().banner_width
    );

    for style in [
        WizardStyle::InstallDir,
        WizardStyle::FeatureTree,
        WizardStyle::Minimal,
    ] {
        let rt =
            create_standalone_runtime(style, DisplayBackendType::SoftwareFramebuffer, None, None);
        assert_eq!(rt.theme().style, style);
    }

    assert_eq!(run_with_args(["msi-gui", "--help"]), ExitCode::SUCCESS);
    assert_eq!(run_with_args(["msi-gui", "--version"]), ExitCode::SUCCESS);
    assert_eq!(
        run_with_args(["msi-gui", "--unknown-flag"]),
        ExitCode::FAILURE
    );
    assert_eq!(
        run_with_args([
            "msi-gui",
            "--headless",
            "--script-events",
            "tab-next;tab-prev;cancel"
        ]),
        ExitCode::SUCCESS
    );
    assert_eq!(
        run_with_args(["msi-gui", "--headless", "--script-events", "invalid_token"]),
        ExitCode::FAILURE
    );

    // Non-headless fallback when DISPLAY is unset, nonexistent Unix socket, or unforced env TCP
    let _guard = ENV_LOCK.lock();
    let prev_disp = std::env::var_os("DISPLAY");
    for env_disp in [":98", "127.0.0.1:98"] {
        std::env::set_var("DISPLAY", env_disp);
        let mut nh_native = base_cli();
        nh_native.headless = false;
        nh_native.backend = CliBackend::Native;
        assert_eq!(run_gui(&nh_native), ExitCode::SUCCESS);
    }
    std::env::remove_var("DISPLAY");

    let mut non_headless = base_cli();
    non_headless.headless = false;
    non_headless.backend = CliBackend::Software;
    assert_eq!(run_gui(&non_headless), ExitCode::SUCCESS);

    // Exercise non-headless short-circuit branches for script_events, screenshot, and dump_state
    if let Ok(dir) = tempfile::tempdir() {
        let mut nh_script = non_headless.clone();
        nh_script.script_events = Some("cancel".to_string());
        assert_eq!(run_gui(&nh_script), ExitCode::SUCCESS);

        let mut nh_shot = non_headless.clone();
        nh_shot.screenshot = Some(dir.path().join("nh.png"));
        assert_eq!(run_gui(&nh_shot), ExitCode::SUCCESS);

        let mut nh_dump = non_headless;
        nh_dump.dump_state = Some(dir.path().join("nh.txt"));
        assert_eq!(run_gui(&nh_dump), ExitCode::SUCCESS);
    }

    let _main_code = main();
    if let Some(d) = prev_disp {
        std::env::set_var("DISPLAY", d);
    }
}

/// Verifies loading real and malformed `.msi` packages plus script-event failure handling.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if temporary directory creation, package serialization, or runtime creation fails.
#[test]
fn test_package_loading_and_error_cases() -> msi::Result<()> {
    let dir = tempfile::tempdir()?;
    let pkg_path = dir.path().join("valid.msi");

    let mut db = msi::wix::linker::LinkedDatabase::default();
    db.add_record(
        "Property",
        msi::database::tables::record::Record::with_fields(vec![
            msi::database::tables::record::FieldValue::String("PropA".to_string()),
            msi::database::tables::record::FieldValue::String("ValA".to_string()),
        ]),
    );

    let pkg = msi::package::Package::new(
        msi::package::PackageMetadata::new(
            "Desktop App",
            "Visual Systems",
            msi::package::ProductVersion::new(1, 0, 0),
            "{33333333-4444-5555-6666-777777777777}",
        ),
        db,
        msi::database::summary_info::SummaryInfo::default(),
        std::collections::HashMap::new(),
    );
    pkg.save(&pkg_path)?;

    let mut mem_db = pkg.database().clone();
    mem_db.add_record("Property", msi::database::tables::record::Record::new());
    let mem_pkg = msi::package::Package::new(
        pkg.metadata().clone(),
        mem_db,
        msi::database::summary_info::SummaryInfo::default(),
        std::collections::HashMap::new(),
    );
    let rt = create_package_runtime(
        &mem_pkg,
        WizardStyle::Mondo,
        DisplayBackendType::SoftwareFramebuffer,
        Some(600),
        Some(400),
    )?;
    msi::ensure_eq(&rt.engine().context().get_property("PropA"), &Some("ValA"))?;

    let mut cli_ok = base_cli();
    cli_ok.package = Some(pkg_path);
    cli_ok.theme = CliTheme::FeatureTree;
    cli_ok.width = Some(600);
    cli_ok.height = Some(400);
    msi::ensure_eq(&run_gui(&cli_ok), &ExitCode::SUCCESS)?;

    // Non-existent package
    let mut cli_missing = base_cli();
    cli_missing.package = Some(dir.path().join("missing.msi"));
    msi::ensure_eq(&run_gui(&cli_missing), &ExitCode::FAILURE)?;

    // Corrupt non-CFB file
    let corrupt_path = dir.path().join("corrupt.msi");
    std::fs::write(&corrupt_path, b"not a cfb archive")?;
    let mut cli_corrupt = base_cli();
    cli_corrupt.package = Some(corrupt_path);
    msi::ensure_eq(&run_gui(&cli_corrupt), &ExitCode::FAILURE)?;

    // Malformed ControlCondition table
    let mut bad_db = msi::wix::linker::LinkedDatabase::default();
    bad_db.add_record(
        "ControlCondition",
        msi::database::tables::record::Record::with_fields(vec![
            msi::database::tables::record::FieldValue::String("WelcomeDlg".to_string()),
            msi::database::tables::record::FieldValue::String("NextButton".to_string()),
            msi::database::tables::record::FieldValue::String("Disable".to_string()),
            msi::database::tables::record::FieldValue::String("(".to_string()),
        ]),
    );
    let bad_pkg = msi::package::Package::new(
        msi::package::PackageMetadata::new(
            "BadUi",
            "Mfr",
            msi::package::ProductVersion::new(1, 0, 0),
            "{99999999-9999-9999-9999-999999999999}",
        ),
        bad_db,
        msi::database::summary_info::SummaryInfo::default(),
        std::collections::HashMap::new(),
    );
    let bad_path = dir.path().join("bad_ui.msi");
    bad_pkg.save(&bad_path)?;
    let mut cli_bad = base_cli();
    cli_bad.package = Some(bad_path);
    msi::ensure_eq(&run_gui(&cli_bad), &ExitCode::FAILURE)?;
    Ok(())
}

/// Populates `WelcomeDlg` with text, feature tree, and volume cost controls for capture tests.
///
/// # Arguments
///
/// * `runtime` - Mutable [`GuiDesktopRuntime`] whose `WelcomeDlg` controls are populated.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if activating `WelcomeDlg` fails.
fn populate_welcome_capture_controls(runtime: &mut GuiDesktopRuntime) -> msi::Result<()> {
    runtime.engine_mut().add_control(
        msi::ui::ControlDefinition::new(
            "WelcomeDlg",
            "ActionText",
            msi::ui::ControlType::Text,
            msi::ui::DluRect::new(10, 10, 200, 15),
            3,
        )
        .text("Initial"),
    );
    for (name, ctype, y, h) in [
        ("Tree", msi::ui::ControlType::SelectionTree, 30, 80),
        ("VolList", msi::ui::ControlType::VolumeCostList, 120, 40),
    ] {
        runtime
            .engine_mut()
            .add_control(msi::ui::ControlDefinition::new(
                "WelcomeDlg",
                name,
                ctype,
                msi::ui::DluRect::new(10, y, 150, h),
                3,
            ));
    }
    runtime.engine_mut().set_active_dialog("WelcomeDlg")?;
    if let Some(st) = runtime
        .engine_mut()
        .get_control_state_mut("WelcomeDlg", "Tree")
    {
        let mut root =
            msi::ui::SelectionTreeNode::new("Root", "Root Feat", 2048).description("Root Desc");
        root.add_child(msi::ui::SelectionTreeNode::new("Child", "Child Feat", 1024));
        st.tree_nodes = vec![root];
    }
    if let Some(st) = runtime
        .engine_mut()
        .get_control_state_mut("WelcomeDlg", "VolList")
    {
        st.volume_entries = vec![msi::ui::VolumeCostEntry {
            volume: "/".to_string(),
            drive_type: "Fixed Disk".to_string(),
            volume_size: 1000,
            required_space: 100,
            free_space: 900,
        }];
    }
    Ok(())
}

/// Verifies `GuiCaptureOptions`, `export_runtime_state`, and `--screenshot` PNG generation.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if temporary directory creation, dialog activation, or PNG/state file capture fails.
#[test]
fn test_capture_options_state_export_and_screenshot() -> msi::Result<()> {
    let dir = tempfile::tempdir()?;
    let png_path = dir.path().join("dialog.png");
    let dump_path = dir.path().join("state.txt");

    let mut runtime = create_standalone_runtime(
        WizardStyle::Mondo,
        DisplayBackendType::SoftwareFramebuffer,
        Some(540),
        Some(420),
    );
    populate_welcome_capture_controls(&mut runtime)?;

    let opts = GuiCaptureOptions {
        dialog: Some("WelcomeDlg".to_string()),
        progress: Some(75),
        action_text: Some("Installing services...".to_string()),
        action_logs: vec!["Step 1: Costing".to_string()],
        screenshot_path: Some(png_path.clone()),
        dump_state_path: Some(dump_path.clone()),
    };
    msi::ensure_eq(&opts, &opts.clone())?;
    msi::ensure(
        format!("{opts:?}").contains("WelcomeDlg"),
        "debug format contains dialog",
    )?;

    apply_capture_options(&mut runtime, &opts)?;
    let png_bytes = std::fs::read(&png_path)?;
    msi::ensure(
        png_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
        "valid png header",
    )?;
    let dump_text = std::fs::read_to_string(&dump_path)?;
    msi::ensure(dump_text.contains("TREE_NODE:0|Root"), "root tree node")?;
    msi::ensure(dump_text.contains("TREE_NODE:1|Child"), "child tree node")?;
    msi::ensure(
        dump_text.contains("VOLUME_COST:/|Fixed Disk"),
        "volume cost entry",
    )?;
    msi::ensure(
        dump_text.contains("ACTION_LOG:Step 1: Costing"),
        "action log entry",
    )?;

    runtime.engine_mut().clear_control_states();
    msi::ensure(
        export_runtime_state(&runtime).contains("ACTIVE_DIALOG=WelcomeDlg"),
        "active dialog exported",
    )?;

    let mut empty_rt = GuiDesktopRuntime::new(
        msi::ui::UiEngine::new(EvaluationContext::new()),
        WizardTheme::mondo(),
        DisplayBackendType::SoftwareFramebuffer,
    );
    msi::ensure(
        export_runtime_state(&empty_rt).contains("WINDOW_TITLE="),
        "window title exported",
    )?;
    apply_capture_options(
        &mut empty_rt,
        &GuiCaptureOptions {
            action_text: Some("Ignored".to_string()),
            ..GuiCaptureOptions::default()
        },
    )?;

    let cli = base_cli();
    msi::ensure_eq(&run_gui_with_options(&cli, &opts), &ExitCode::SUCCESS)?;
    Ok(())
}

/// Verifies capture file I/O error paths, invalid dialog failures, and `MSI_GUI_*` env merging.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if temporary directory setup fails.
#[test]
fn test_capture_error_paths_and_env_precedence() -> msi::Result<()> {
    let dir = tempfile::tempdir()?;
    let png_path = dir.path().join("env.png");
    let dump_path = dir.path().join("env.txt");
    let mut runtime = create_standalone_runtime(
        WizardStyle::Mondo,
        DisplayBackendType::SoftwareFramebuffer,
        None,
        None,
    );

    msi::ensure(
        apply_capture_options(
            &mut runtime,
            &GuiCaptureOptions {
                dump_state_path: Some(PathBuf::from("/nonexistent_msi_gui_dir_999/s.txt")),
                ..GuiCaptureOptions::default()
            },
        )
        .is_err(),
        "invalid dump state path fails",
    )?;
    msi::ensure(
        apply_capture_options(
            &mut runtime,
            &GuiCaptureOptions {
                screenshot_path: Some(PathBuf::from("/nonexistent_msi_gui_dir_999/s.png")),
                ..GuiCaptureOptions::default()
            },
        )
        .is_err(),
        "invalid screenshot path fails",
    )?;

    msi::ensure_eq(
        &run_gui_with_options(
            &base_cli(),
            &GuiCaptureOptions {
                dialog: Some("MissingDlg".to_string()),
                ..GuiCaptureOptions::default()
            },
        ),
        &ExitCode::FAILURE,
    )?;

    let _guard = ENV_LOCK.lock();
    std::env::set_var("MSI_GUI_DIALOG", "EnvDlg");
    std::env::set_var("MSI_GUI_PROGRESS", "50");
    std::env::set_var("MSI_GUI_ACTION_TEXT", "Env status");
    std::env::set_var("MSI_GUI_ACTION_LOG", "Log A\n\nLog B");
    std::env::set_var("MSI_GUI_SCREENSHOT", &png_path);
    std::env::set_var("MSI_GUI_DUMP_STATE", &dump_path);

    let env_merged = GuiCaptureOptions::from_cli_and_env(&base_cli());
    msi::ensure_eq(&env_merged.dialog.as_deref(), &Some("EnvDlg"))?;
    msi::ensure_eq(&env_merged.action_logs.len(), &2)?;

    let mut cli_override = base_cli();
    cli_override.action_logs = vec!["CliLog".to_string()];
    let cli_merged = GuiCaptureOptions::from_cli_and_env(&cli_override);
    msi::ensure_eq(&cli_merged.action_logs, &vec!["CliLog".to_string()])?;

    for var in [
        "MSI_GUI_DIALOG",
        "MSI_GUI_PROGRESS",
        "MSI_GUI_ACTION_TEXT",
        "MSI_GUI_ACTION_LOG",
        "MSI_GUI_SCREENSHOT",
        "MSI_GUI_DUMP_STATE",
    ] {
        std::env::remove_var(var);
    }
    Ok(())
}

/// Verifies interactive X11 window presentation in `msi-gui` over a real Unix domain socket.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if temporary directory creation or Unix domain socket binding fails.
#[test]
fn test_interactive_x11_window_execution() -> msi::Result<()> {
    #[cfg(unix)]
    {
        let dir = tempfile::tempdir()?;
        let sock_prefix = dir.path().join("x11_gui_srv");
        let sock_path = PathBuf::from(format!("{}:0", sock_prefix.display()));
        let listener = std::os::unix::net::UnixListener::bind(&sock_path)?;

        let server = thread::spawn(move || -> std::io::Result<()> {
            let (mut conn, _) = listener.accept()?;
            let mut hello = [0u8; 12];
            conn.read_exact(&mut hello)?;

            let mut body_hdr = [0u8; 32];
            body_hdr[4..8].copy_from_slice(&0x0200_0000u32.to_le_bytes());
            body_hdr[8..12].copy_from_slice(&0x001F_FFFFu32.to_le_bytes());
            body_hdr[16..18].copy_from_slice(&4u16.to_le_bytes());
            body_hdr[20] = 1;
            body_hdr[21] = 1;
            let mut body = Vec::from(body_hdr);
            body.extend_from_slice(b"Test");
            body.extend_from_slice(&[24, 32, 32, 0, 0, 0, 0, 0]);
            let mut screen = [0u8; 40];
            screen[0..4].copy_from_slice(&0x0000_0100u32.to_le_bytes());
            screen[8..12].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
            screen[32..36].copy_from_slice(&0x0000_0021u32.to_le_bytes());
            screen[38] = 24;
            body.extend_from_slice(&screen);

            let words = u16::try_from(body.len() / 4).unwrap_or(0);
            let mut reply = Vec::with_capacity(body.len().saturating_add(8));
            reply.push(1);
            reply.push(0);
            reply.extend_from_slice(&11u16.to_le_bytes());
            reply.extend_from_slice(&0u16.to_le_bytes());
            reply.extend_from_slice(&words.to_le_bytes());
            reply.extend_from_slice(&body);
            conn.write_all(&reply)?;

            // Send Escape KeyPress (keycode 9) to close the interactive window cleanly
            let mut esc_ev = [0u8; 32];
            esc_ev[0] = 2;
            esc_ev[1] = 9;
            conn.write_all(&esc_ev)?;
            conn.flush()?;

            // Drain PutImage / DestroyWindow client bytes until client closes
            let mut drain = [0u8; 4096];
            while conn.read(&mut drain).unwrap_or(0) > 0 {}
            Ok(())
        });

        let disp = format!("{}:0", sock_prefix.display());
        let mut cli_x11 = base_cli();
        cli_x11.headless = false;
        cli_x11.backend = CliBackend::Native;
        cli_x11.display = Some(disp);
        cli_x11.width = Some(120);
        cli_x11.height = Some(90);
        msi::ensure_eq(&run_gui(&cli_x11), &ExitCode::SUCCESS)?;
        msi::ensure(server.join().is_ok(), "x11 server thread joined")?;

        // Also test via $DISPLAY environment auto-detection (cli.display = None)
        let sock_prefix2 = dir.path().join("x11_env_srv");
        let sock_path2 = PathBuf::from(format!("{}:0", sock_prefix2.display()));
        let listener2 = std::os::unix::net::UnixListener::bind(&sock_path2)?;
        let server2 = thread::spawn(move || -> std::io::Result<()> {
            let (mut conn, _) = listener2.accept()?;
            let mut hello = [0u8; 12];
            conn.read_exact(&mut hello)?;
            // Close immediately after rejecting to test X11 error exit code via auto-detected DISPLAY
            conn.write_all(&[0, 4, 11, 0, 0, 0, 1, 0, b'F', b'a', b'i', b'l'])?;
            conn.flush()?;
            Ok(())
        });
        let _guard = ENV_LOCK.lock();
        let prev = std::env::var_os("DISPLAY");
        std::env::set_var("DISPLAY", format!("{}:0", sock_prefix2.display()));
        let mut cli_env_x11 = base_cli();
        cli_env_x11.headless = false;
        cli_env_x11.backend = CliBackend::Native;
        cli_env_x11.width = Some(80);
        cli_env_x11.height = Some(60);
        msi::ensure_eq(&run_gui(&cli_env_x11), &ExitCode::FAILURE)?;
        if let Some(p) = prev {
            std::env::set_var("DISPLAY", p);
        } else {
            std::env::remove_var("DISPLAY");
        }
        msi::ensure(server2.join().is_ok(), "x11 reject server joined")?;
    }

    // Explicit TCP --display to closed port returns FAILURE
    let mut cli_bad_tcp = base_cli();
    cli_bad_tcp.headless = false;
    cli_bad_tcp.backend = CliBackend::Native;
    cli_bad_tcp.display = Some("127.0.0.1:58".to_string());
    msi::ensure_eq(&run_gui(&cli_bad_tcp), &ExitCode::FAILURE)?;
    Ok(())
}
