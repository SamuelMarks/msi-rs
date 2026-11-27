//! Unit tests for [`X11DisplaySpec`], [`X11Session`], keycode translation, and live socket connections.

use super::create_test_engine;
use crate::error::{MsiError, Result};
use crate::ui::events::{ControlEvent, ControlEventType, DialogReturnCode};
use crate::ui::layout::{DluRect, FontMetrics};
use crate::ui::renderer::{DisplayBackendType, SoftwareBuffer};
use crate::ui::theme::WizardTheme;
use crate::ui::window::x11_presenter::translate_x11_keycode;
use crate::ui::window::{
    connect_x11_display, GuiDesktopRuntime, GuiInputEvent, X11DisplaySpec, X11Session,
};
use std::io::{Cursor, ErrorKind, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;

/// In-memory duplex stream recording client writes and replaying scripted X11 server bytes.
#[derive(Debug)]
struct MockX11Stream {
    /// Scripted server->client bytes.
    rx: Cursor<Vec<u8>>,
    /// Recorded client->server bytes.
    tx: Vec<u8>,
    /// Optional forced read error kind once `rx` is exhausted.
    read_err_on_eof: Option<ErrorKind>,
}

impl MockX11Stream {
    /// Creates a new [`MockX11Stream`] preloaded with server bytes.
    ///
    /// # Arguments
    ///
    /// * `server_bytes` - Scripted X11 server setup and event bytes.
    ///
    /// # Returns
    ///
    /// Initialized [`MockX11Stream`].
    fn new(server_bytes: Vec<u8>) -> Self {
        Self {
            rx: Cursor::new(server_bytes),
            tx: Vec::new(),
            read_err_on_eof: None,
        }
    }
}

impl Read for MockX11Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.rx.read(buf)?;
        if n == 0 {
            if let Some(kind) = self.read_err_on_eof {
                return Err(std::io::Error::new(kind, "simulated socket read error"));
            }
        }
        Ok(n)
    }
}

impl Write for MockX11Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.tx.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Builds a valid X11R6 `ConnSetup` server success reply (status `1`, 1 screen, depth 24).
///
/// # Arguments
///
/// * `res_mask` - 32-bit `resource_id_mask` advertised by the mock X11 server.
/// * `roots_len` - Number of `SCREEN` descriptors (`1` for valid servers).
///
/// # Returns
///
/// Complete X11 setup response byte vector (8-byte header + padded body).
fn build_valid_x11_setup(res_mask: u32, roots_len: u8) -> Vec<u8> {
    let mut body = vec![0u8; 32];
    crate::error::slice_copy(body.as_mut(), 4..8, &0x0200_0000u32.to_le_bytes()); // res_base
    crate::error::slice_copy(body.as_mut(), 8..12, &res_mask.to_le_bytes());
    crate::error::slice_copy(body.as_mut(), 16..18, &4u16.to_le_bytes()); // vendor_len = 4 ("Test")
    crate::error::slice_set(body.as_mut(), 20, 1); // 1 pixmap format (8 bytes)
    crate::error::slice_set(body.as_mut(), 21, roots_len);
    body.extend_from_slice(b"Test");
    body.extend_from_slice(&[24, 32, 32, 0, 0, 0, 0, 0]); // FORMAT: depth 24, bpp 32

    if roots_len > 0 {
        let mut screen = [0u8; 40];
        screen[0..4].copy_from_slice(&0x0000_0100u32.to_le_bytes()); // root_window
        screen[8..12].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes()); // white_pixel
        screen[32..36].copy_from_slice(&0x0000_0021u32.to_le_bytes()); // root_visual
        screen[38] = 24; // root_depth
        body.extend_from_slice(&screen);
    }

    let words = u16::try_from(body.len() / 4).unwrap_or(0);
    let mut pkt = Vec::with_capacity(body.len().saturating_add(8));
    pkt.push(1); // Success
    pkt.push(0);
    pkt.extend_from_slice(&11u16.to_le_bytes());
    pkt.extend_from_slice(&0u16.to_le_bytes());
    pkt.extend_from_slice(&words.to_le_bytes());
    pkt.extend_from_slice(&body);
    pkt
}

/// Verifies [`X11DisplaySpec::parse`] across local Unix sockets, launchd paths, TCP hosts, and invalid inputs.
#[test]
fn test_x11_display_spec_parsing() -> Result<()> {
    crate::check_eq!(
        X11DisplaySpec::parse(":0")?,
        X11DisplaySpec::UnixSocket(PathBuf::from("/tmp/.X11-unix/X0"))
    );
    crate::check_eq!(
        X11DisplaySpec::parse("unix:2.0")?,
        X11DisplaySpec::UnixSocket(PathBuf::from("/tmp/.X11-unix/X2"))
    );
    crate::check_eq!(
        X11DisplaySpec::parse("/private/tmp/com.apple.launchd.abc/org.xquartz:0.0")?,
        X11DisplaySpec::UnixSocket(PathBuf::from(
            "/private/tmp/com.apple.launchd.abc/org.xquartz:0"
        ))
    );
    let tcp_spec = X11DisplaySpec::parse("127.0.0.1:5")?;
    crate::check_eq!(
        tcp_spec,
        X11DisplaySpec::Tcp {
            host: "127.0.0.1".to_string(),
            port: 6005,
        }
    );
    crate::check_eq!(tcp_spec, tcp_spec.clone());
    crate::check!(format!("{tcp_spec:?}").contains("127.0.0.1"));

    for bad in ["", "   ", "no_colon", ":notanumber", "host:60000"] {
        crate::check!(
            matches!(X11DisplaySpec::parse(bad), Err(MsiError::GuiRuntime { .. })),
            "expected error for DISPLAY='{bad}'"
        );
    }
    Ok(())
}

/// Verifies [`translate_x11_keycode`] across navigation keys, shifted symbols, digits, and unmapped keys.
#[test]
fn test_translate_x11_keycodes() {
    assert_eq!(
        translate_x11_keycode(9, false),
        Some(GuiInputEvent::CancelEscape)
    );
    assert_eq!(
        translate_x11_keycode(22, false),
        Some(GuiInputEvent::TextBackspace)
    );
    assert_eq!(
        translate_x11_keycode(23, false),
        Some(GuiInputEvent::TabNext)
    );
    assert_eq!(
        translate_x11_keycode(23, true),
        Some(GuiInputEvent::TabPrev)
    );
    assert_eq!(
        translate_x11_keycode(36, false),
        Some(GuiInputEvent::SubmitDefault)
    );
    assert_eq!(
        translate_x11_keycode(65, false),
        Some(GuiInputEvent::TextInput(' '))
    );
    assert_eq!(
        translate_x11_keycode(10, false),
        Some(GuiInputEvent::TextInput('1'))
    );
    assert_eq!(
        translate_x11_keycode(19, false),
        Some(GuiInputEvent::TextInput('0'))
    );
    assert_eq!(
        translate_x11_keycode(20, false),
        Some(GuiInputEvent::TextInput('-'))
    );
    assert_eq!(
        translate_x11_keycode(20, true),
        Some(GuiInputEvent::TextInput('_'))
    );
    assert_eq!(
        translate_x11_keycode(24, false),
        Some(GuiInputEvent::TextInput('q'))
    );
    assert_eq!(
        translate_x11_keycode(24, true),
        Some(GuiInputEvent::TextInput('Q'))
    );
    assert_eq!(
        translate_x11_keycode(38, false),
        Some(GuiInputEvent::TextInput('a'))
    );
    assert_eq!(
        translate_x11_keycode(52, true),
        Some(GuiInputEvent::TextInput('Z'))
    );
    assert_eq!(
        translate_x11_keycode(60, false),
        Some(GuiInputEvent::TextInput('.'))
    );
    assert_eq!(
        translate_x11_keycode(61, false),
        Some(GuiInputEvent::TextInput('/'))
    );
    assert_eq!(translate_x11_keycode(200, false), None);
}

/// Verifies X11 connection setup failure diagnostics (auth rejection, truncated setup, zero screens, tiny mask).
#[test]
fn test_x11_connect_stream_error_paths() {
    // 1. Server status = 0 rejection
    let mut reject = vec![0, 6];
    reject.extend_from_slice(&11u16.to_le_bytes());
    reject.extend_from_slice(&0u16.to_le_bytes());
    reject.extend_from_slice(&2u16.to_le_bytes());
    reject.extend_from_slice(b"NoAuth\0\0");
    assert!(matches!(
        X11Session::connect_stream(MockX11Stream::new(reject), 320, 200, "T"),
        Err(MsiError::GuiRuntime { .. })
    ));

    // 2. Truncated setup body (< 32 bytes)
    let mut short_setup = vec![1, 0];
    short_setup.extend_from_slice(&11u16.to_le_bytes());
    short_setup.extend_from_slice(&0u16.to_le_bytes());
    short_setup.extend_from_slice(&2u16.to_le_bytes());
    short_setup.extend_from_slice(&[0u8; 8]);
    assert!(matches!(
        X11Session::connect_stream(MockX11Stream::new(short_setup), 320, 200, "T"),
        Err(MsiError::GuiRuntime { .. })
    ));

    // 3. Zero screens
    let zero_screens = build_valid_x11_setup(0x001F_FFFF, 0);
    assert!(matches!(
        X11Session::connect_stream(MockX11Stream::new(zero_screens), 320, 200, "T"),
        Err(MsiError::GuiRuntime { .. })
    ));

    // 4. Truncated SCREEN descriptor
    let mut trunc_screen = build_valid_x11_setup(0x001F_FFFF, 1);
    trunc_screen.truncate(trunc_screen.len() - 12);
    let body_words = u16::try_from((trunc_screen.len() - 8) / 4).unwrap_or(0);
    crate::error::slice_copy(trunc_screen.as_mut(), 6..8, &body_words.to_le_bytes());
    assert!(matches!(
        X11Session::connect_stream(MockX11Stream::new(trunc_screen), 320, 200, "T"),
        Err(MsiError::GuiRuntime { .. })
    ));

    // 5. Insufficient 1-bit resource_id_mask
    let one_bit_mask = build_valid_x11_setup(0x0000_0001, 1);
    assert!(matches!(
        X11Session::connect_stream(MockX11Stream::new(one_bit_mask), 320, 200, "T"),
        Err(MsiError::GuiRuntime { .. })
    ));
}

/// Verifies [`X11Session::run_interactive_loop`] across `Expose`, `KeyPress`, `ButtonPress`, `DestroyNotify`, EOF, and errors.
#[test]
fn test_x11_interactive_loop_events_and_putimage() -> Result<()> {
    let mut server_bytes = build_valid_x11_setup(0x001F_FFFF, 1);

    // Event 1: Expose with count=1 (ignored until count=0)
    let mut expose_nonzero = [0u8; 32];
    expose_nonzero[0] = 12;
    expose_nonzero[16..18].copy_from_slice(&1u16.to_le_bytes());
    server_bytes.extend_from_slice(&expose_nonzero);

    // Event 2: Expose with count=0 (triggers redraw)
    let mut expose_zero = [0u8; 32];
    expose_zero[0] = 12;
    server_bytes.extend_from_slice(&expose_zero);

    // Event 3: MapNotify (19, ignored notification)
    let mut map_notify = [0u8; 32];
    map_notify[0] = 19;
    server_bytes.extend_from_slice(&map_notify);

    // Event 4: Unmapped KeyPress (keycode 200)
    let mut key_unmapped = [0u8; 32];
    key_unmapped[0] = 2;
    key_unmapped[1] = 200;
    server_bytes.extend_from_slice(&key_unmapped);

    // Event 5: KeyPress Tab (keycode 23)
    let mut key_tab = [0u8; 32];
    key_tab[0] = 2;
    key_tab[1] = 23;
    server_bytes.extend_from_slice(&key_tab);

    // Event 6: ButtonPress missing controls at (1, 1)
    let mut click_miss = [0u8; 32];
    click_miss[0] = 4;
    click_miss[24..26].copy_from_slice(&1i16.to_le_bytes());
    click_miss[26..28].copy_from_slice(&1i16.to_le_bytes());
    server_bytes.extend_from_slice(&click_miss);

    // Event 7: KeyPress Escape (keycode 9 -> CancelButton -> EndDialog(Exit) + DestroyWindow)
    let mut key_esc = [0u8; 32];
    key_esc[0] = 2;
    key_esc[1] = 9;
    server_bytes.extend_from_slice(&key_esc);

    let mut session =
        X11Session::connect_stream(MockX11Stream::new(server_bytes), 493, 360, "Installer")?;
    crate::check_eq!(session.window_id(), 0x0200_0001);
    crate::check!(format!("{session:?}").contains("X11Session"));

    // Zero-sized present_buffer no-op check
    session.present_buffer(&SoftwareBuffer::new(0, 10))?;
    session.present_buffer(&SoftwareBuffer::new(10, 0))?;

    let engine = create_test_engine()?;
    let mut runtime = GuiDesktopRuntime::new(
        engine,
        WizardTheme::mondo(),
        DisplayBackendType::NativeWindow,
    );
    crate::check_eq!(
        session.run_interactive_loop(&mut runtime)?,
        Some(DialogReturnCode::Exit)
    );
    Ok(())
}

/// Verifies `ButtonPress` wizard completion, `DestroyNotify`, `UnexpectedEof`, protocol error, and socket error exits.
#[test]
fn test_x11_loop_termination_variants() -> Result<()> {
    // 1. ButtonPress hitting NextButton -> EndDialog(Return)
    let mut engine = create_test_engine()?;
    engine.add_event(ControlEvent::new(
        "WelcomeDlg",
        "NextButton",
        ControlEventType::EndDialog(DialogReturnCode::Return),
        None,
        1,
    ));
    let mut rt = GuiDesktopRuntime::new(
        engine,
        WizardTheme::mondo(),
        DisplayBackendType::NativeWindow,
    );
    rt.render_frame();
    let next_px = DluRect::new(200, 240, 50, 17).to_pixel_rect(&FontMetrics::default());

    let mut click_bytes = build_valid_x11_setup(0x001F_FFFF, 1);
    let mut click_next = [0u8; 32];
    click_next[0] = 4;
    click_next[24..26].copy_from_slice(&i16::try_from(next_px.x + 4).unwrap_or(0).to_le_bytes());
    click_next[26..28].copy_from_slice(&i16::try_from(next_px.y + 4).unwrap_or(0).to_le_bytes());
    click_bytes.extend_from_slice(&click_next);

    let mut s_click = X11Session::connect_stream(MockX11Stream::new(click_bytes), 493, 360, "T")?;
    crate::check_eq!(
        s_click.run_interactive_loop(&mut rt)?,
        Some(DialogReturnCode::Return)
    );

    // 2. DestroyNotify (17)
    let mut destroy_bytes = build_valid_x11_setup(0x001F_FFFF, 1);
    let mut destroy_ev = [0u8; 32];
    destroy_ev[0] = 17;
    destroy_bytes.extend_from_slice(&destroy_ev);
    let mut s_destroy =
        X11Session::connect_stream(MockX11Stream::new(destroy_bytes), 320, 200, "T")?;
    crate::check_eq!(
        s_destroy.run_interactive_loop(&mut rt)?,
        Some(DialogReturnCode::Exit)
    );

    // 3. Immediate EOF -> graceful CloseRequested
    let eof_bytes = build_valid_x11_setup(0x001F_FFFF, 1);
    let mut s_eof = X11Session::connect_stream(MockX11Stream::new(eof_bytes), 320, 200, "T")?;
    crate::check_eq!(
        s_eof.run_interactive_loop(&mut rt)?,
        Some(DialogReturnCode::Exit)
    );

    // 4. X11 Error packet (code 0)
    let mut err_pkt_bytes = build_valid_x11_setup(0x001F_FFFF, 1);
    let mut err_pkt = [0u8; 32];
    err_pkt[1] = 3; // BadWindow
    err_pkt_bytes.extend_from_slice(&err_pkt);
    let mut s_err_pkt =
        X11Session::connect_stream(MockX11Stream::new(err_pkt_bytes), 320, 200, "T")?;
    crate::check!(matches!(
        s_err_pkt.run_interactive_loop(&mut rt),
        Err(MsiError::GuiRuntime { .. })
    ));

    // 5. Non-EOF I/O socket error (ConnectionReset)
    let mut reset_stream = MockX11Stream::new(build_valid_x11_setup(0x001F_FFFF, 1));
    reset_stream.read_err_on_eof = Some(ErrorKind::ConnectionReset);
    let mut s_reset = X11Session::connect_stream(reset_stream, 320, 200, "T")?;
    crate::check!(matches!(
        s_reset.run_interactive_loop(&mut rt),
        Err(MsiError::Io(_))
    ));
    Ok(())
}

/// Verifies [`connect_x11_display`] over a real local Unix domain socket and TCP error path.
#[test]
fn test_connect_x11_display_live_sockets() -> Result<()> {
    #[cfg(unix)]
    {
        let dir = tempfile::tempdir()?;
        let sock_prefix = dir.path().join("xquartz_mock");
        let sock_path = PathBuf::from(format!("{}:0", sock_prefix.display()));
        let listener = std::os::unix::net::UnixListener::bind(&sock_path)?;

        let server_thread = thread::spawn(move || -> Result<()> {
            let (mut conn, _) = listener.accept()?;
            let mut client_hello = [0u8; 12];
            conn.read_exact(&mut client_hello)?;
            let reply = build_valid_x11_setup(0x001F_FFFF, 1);
            conn.write_all(&reply)?;
            conn.flush()?;
            let mut init_buf = [0u8; 128];
            let read_len = conn.read(&mut init_buf)?;
            crate::check!(read_len > 0);
            Ok(())
        });

        let display_str = format!("{}:0", sock_prefix.display());
        let session = connect_x11_display(&display_str, 320, 240, "LiveSocket")?;
        crate::check_eq!(session.window_id(), 0x0200_0001);
        crate::check!(server_thread.join().is_ok());
    }

    // Live TCP X11 handshake over 127.0.0.1 ephemeral listener (port >= 6000)
    let tcp_listener = TcpListener::bind("127.0.0.1:0")?;
    let tcp_port = tcp_listener.local_addr()?.port();
    if let Some(disp_num) = tcp_port.checked_sub(6000) {
        let tcp_srv = thread::spawn(move || -> Result<()> {
            let (mut conn, _) = tcp_listener.accept()?;
            let mut hello = [0u8; 12];
            conn.read_exact(&mut hello)?;
            let reply = build_valid_x11_setup(0x001F_FFFF, 1);
            conn.write_all(&reply)?;
            conn.flush()?;
            let mut init_buf = [0u8; 128];
            let read_len = conn.read(&mut init_buf)?;
            crate::check!(read_len > 0);
            Ok(())
        });
        let tcp_sess = connect_x11_display(&format!("127.0.0.1:{disp_num}"), 320, 200, "TcpOk")?;
        crate::check_eq!(tcp_sess.window_id(), 0x0200_0001);
        crate::check!(tcp_srv.join().is_ok());
    }

    crate::check!(connect_x11_display("127.0.0.1:59", 320, 240, "TcpClosed").is_err());
    Ok(())
}
