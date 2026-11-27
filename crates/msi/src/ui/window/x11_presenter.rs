//! Pure-Rust X11R6 Core Protocol Window Presenter (`PutImage` Software Blitter).
//!
//! Connects directly to X11 / `XQuartz` servers over Unix domain sockets (`/tmp/.X11-unix/X*`
//! or launchd socket paths) or TCP (`host:6000+display`) without linking C `libX11`:
//! 1. Performs the X11R6 little-endian connection setup handshake and parses screen 0 root visual/depth.
//! 2. Creates a top-level `InputOutput` window (`CreateWindow`), sets `WM_NAME` (`ChangeProperty`),
//!    creates a graphics context (`CreateGC`), and maps the window (`MapWindow`).
//! 3. Blits [`SoftwareBuffer`](crate::ui::renderer::SoftwareBuffer) RGBA scanlines via band-chunked `PutImage` (`ZPixmap` BGRX).
//! 4. Pumps 32-byte X11 server events (`Expose`, `ButtonPress`, `KeyPress`, `DestroyNotify`,
//!    `ClientMessage`), forwarding translated [`GuiInputEvent`]s into [`GuiDesktopRuntime`].

use crate::error::{MsiError, Result};
use crate::ui::events::DialogReturnCode;
use crate::ui::renderer::SoftwareBuffer;
use crate::ui::window::{GuiDesktopRuntime, GuiInputEvent, WindowLifecycleEvent};
use std::fmt::Debug;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;

/// Combined bidirectional byte stream trait for X11 wire protocol transports.
pub trait X11Transport: Read + Write + Debug {}

impl<T: Read + Write + Debug> X11Transport for T {}

/// Parsed X11 `$DISPLAY` endpoint specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum X11DisplaySpec {
    /// Local POSIX Unix domain socket path (e.g. `/tmp/.X11-unix/X0` or launchd `XQuartz` socket).
    UnixSocket(PathBuf),
    /// Remote or loopback TCP endpoint (`host`, `6000 + display_number`).
    Tcp {
        /// Target hostname or IP literal.
        host: String,
        /// Target TCP port (`6000 + display_number`).
        port: u16,
    },
}

impl X11DisplaySpec {
    /// Parses an X11 `DISPLAY` string (`:0`, `unix:0.0`, `/tmp/launchd/org.xquartz:0`, `127.0.0.1:1`).
    ///
    /// # Arguments
    ///
    /// * `display` - Raw `DISPLAY` environment string.
    ///
    /// # Returns
    ///
    /// Resolved [`X11DisplaySpec`] socket or TCP target.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::GuiRuntime`] if `display` is empty, lacks `:`, or has an invalid display number.
    pub fn parse(display: &str) -> Result<Self> {
        let trimmed = display.trim();
        if trimmed.is_empty() {
            return Err(MsiError::GuiRuntime {
                reason: "X11 DISPLAY string is empty".to_string(),
            });
        }

        let (host_part, rest) = trimmed
            .split_once(':')
            .ok_or_else(|| MsiError::GuiRuntime {
                reason: format!("invalid X11 DISPLAY '{trimmed}': missing ':' separator"),
            })?;

        let num_str = rest.split('.').next().unwrap_or(rest);
        let display_num = num_str.parse::<u16>().map_err(|_| MsiError::GuiRuntime {
            reason: format!("invalid X11 display number '{num_str}' in '{trimmed}'"),
        })?;

        if host_part.starts_with('/') {
            Ok(Self::UnixSocket(PathBuf::from(format!(
                "{host_part}:{display_num}"
            ))))
        } else if host_part.is_empty() || host_part == "unix" {
            Ok(Self::UnixSocket(PathBuf::from(format!(
                "/tmp/.X11-unix/X{display_num}"
            ))))
        } else {
            let port = 6000u16
                .checked_add(display_num)
                .ok_or_else(|| MsiError::GuiRuntime {
                    reason: format!("X11 TCP port overflow for display {display_num}"),
                })?;
            Ok(Self::Tcp {
                host: host_part.to_string(),
                port,
            })
        }
    }
}

/// Active X11R6 client window session over a byte stream `S`.
#[derive(Debug)]
pub struct X11Session<S: Read + Write> {
    /// Underlying X11 byte stream (Unix socket, TCP socket, or in-memory test transport).
    stream: S,
    /// Allocated X11 `WINDOW` resource identifier.
    window_id: u32,
    /// Allocated X11 `GCONTEXT` resource identifier.
    gc_id: u32,
    /// Root screen color depth in bits per pixel (typically `24` or `32`).
    root_depth: u8,
}

impl<S: Read + Write> X11Session<S> {
    /// Performs the X11R6 connection handshake over `stream`, creates and maps a window of `(width, height)`.
    ///
    /// # Arguments
    ///
    /// * `stream` - Connected bidirectional transport to an X11 server.
    /// * `width` - Initial client window width in pixels (`>= 1`).
    /// * `height` - Initial client window height in pixels (`>= 1`).
    /// * `title` - Window title string assigned to `WM_NAME`.
    ///
    /// # Returns
    ///
    /// Initialized [`X11Session`] with its top-level window mapped.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::GuiRuntime`] or [`MsiError::Io`] if handshake, screen validation, or I/O fails.
    pub fn connect_stream(mut stream: S, width: u16, height: u16, title: &str) -> Result<Self> {
        let setup_req = [b'l', 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        stream.write_all(&setup_req)?;
        stream.flush()?;

        let mut hdr = [0u8; 8];
        stream.read_exact(&mut hdr)?;
        let status = hdr[0];
        let reason_len = usize::from(hdr[1]);
        let additional_bytes = usize::from(u16::from_le_bytes([hdr[6], hdr[7]])) * 4;

        let mut body = vec![0u8; additional_bytes];
        stream.read_exact(&mut body)?;

        if status != 1 {
            let msg_end = reason_len.min(body.len());
            let reason = String::from_utf8_lossy(body.get(..msg_end).unwrap_or(&[]));
            return Err(MsiError::GuiRuntime {
                reason: format!("X11 server rejected connection (status {status}): {reason}"),
            });
        }

        let (res_base, res_mask, root_window, white_pixel, root_visual, root_depth) =
            parse_x11_setup_body(&body)?;

        let low_bit = res_mask & res_mask.wrapping_neg();
        let second_bit = low_bit.wrapping_mul(2) & res_mask;
        if second_bit == 0 {
            return Err(MsiError::GuiRuntime {
                reason: format!("insufficient X11 resource_id_mask {res_mask:#010x}"),
            });
        }
        let window_id = res_base | low_bit;
        let gc_id = res_base | second_bit;

        send_initial_window_requests(
            &mut stream,
            window_id,
            gc_id,
            root_window,
            white_pixel,
            root_visual,
            root_depth,
            width.max(1),
            height.max(1),
            title,
        )?;

        Ok(Self {
            stream,
            window_id,
            gc_id,
            root_depth,
        })
    }

    /// Returns the allocated X11 `WINDOW` identifier.
    ///
    /// # Returns
    ///
    /// 32-bit X11 window XID.
    #[must_use]
    pub const fn window_id(&self) -> u32 {
        self.window_id
    }

    /// Blits a [`SoftwareBuffer`] to the mapped X11 window via band-chunked `PutImage` requests.
    ///
    /// # Arguments
    ///
    /// * `buffer` - Rendered RGBA [`SoftwareBuffer`] frame.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all scanline bands have been flushed to the X11 server.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if writing scanlines to the X11 transport fails.
    pub fn present_buffer(&mut self, buffer: &SoftwareBuffer) -> Result<()> {
        let w = u16::try_from(buffer.width).unwrap_or(u16::MAX);
        let h = u16::try_from(buffer.height).unwrap_or(u16::MAX);
        if w == 0 || h == 0 {
            return Ok(());
        }

        let row_bytes = usize::from(w).saturating_mul(4);
        let rows_per_band = 65_500_usize.checked_div(row_bytes).unwrap_or(0).max(1);
        let mut y_offset: u16 = 0;

        while y_offset < h {
            let remaining = usize::from(h.saturating_sub(y_offset));
            let band_h = u16::try_from(remaining.min(rows_per_band)).unwrap_or(1);
            let payload_len = usize::from(band_h).saturating_mul(row_bytes);
            let req_words = u16::try_from((payload_len / 4).saturating_add(6)).unwrap_or(u16::MAX);

            let mut req = Vec::with_capacity(payload_len.saturating_add(24));
            req.push(72); // Opcode 72: PutImage
            req.push(2); // Format 2: ZPixmap
            req.extend_from_slice(&req_words.to_le_bytes());
            req.extend_from_slice(&self.window_id.to_le_bytes());
            req.extend_from_slice(&self.gc_id.to_le_bytes());
            req.extend_from_slice(&w.to_le_bytes());
            req.extend_from_slice(&band_h.to_le_bytes());
            req.extend_from_slice(&0i16.to_le_bytes()); // dst-x
            req.extend_from_slice(&y_offset.to_le_bytes()); // dst-y
            req.push(0); // left-pad
            req.push(self.root_depth);
            req.extend_from_slice(&0u16.to_le_bytes()); // pad

            for row in 0..band_h {
                let py = u32::from(y_offset.saturating_add(row));
                for px_x in 0..u32::from(w) {
                    let c = buffer
                        .get_pixel(px_x, py)
                        .unwrap_or(crate::ui::theme::Color32::BLACK);
                    req.extend_from_slice(&[c.b, c.g, c.r, 0]);
                }
            }

            self.stream.write_all(&req)?;
            y_offset = y_offset.saturating_add(band_h);
        }
        self.stream.flush()?;
        Ok(())
    }

    /// Runs the interactive X11 event loop, blitting frames and dispatching keyboard/mouse events.
    ///
    /// # Arguments
    ///
    /// * `runtime` - Mutable [`GuiDesktopRuntime`] driving the active MSI wizard dialog.
    ///
    /// # Returns
    ///
    /// `Ok(Some(DialogReturnCode))` when the user completes or cancels the wizard.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::GuiRuntime`] on X11 protocol error packets, or [`MsiError::Io`] on socket failure.
    pub fn run_interactive_loop(
        &mut self,
        runtime: &mut GuiDesktopRuntime,
    ) -> Result<Option<DialogReturnCode>> {
        runtime.process_lifecycle_event(WindowLifecycleEvent::Opened);
        runtime.process_lifecycle_event(WindowLifecycleEvent::Focused);

        let initial_frame = runtime.render_software_buffer();
        self.present_buffer(&initial_frame)?;

        let mut pkt = [0u8; 32];
        loop {
            match self.stream.read_exact(&mut pkt) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => {
                    return Ok(
                        runtime.process_lifecycle_event(WindowLifecycleEvent::CloseRequested)
                    );
                }
                Err(e) => return Err(e.into()),
            }

            let code = pkt[0] & 0x7F;
            match code {
                0 => {
                    return Err(MsiError::GuiRuntime {
                        reason: format!("X11 server error packet (error code {})", pkt[1]),
                    });
                }
                12 => {
                    if u16::from_le_bytes([pkt[16], pkt[17]]) == 0 {
                        let frame = runtime.render_software_buffer();
                        self.present_buffer(&frame)?;
                    }
                }
                4 => {
                    let x = i32::from(i16::from_le_bytes([pkt[24], pkt[25]]));
                    let y = i32::from(i16::from_le_bytes([pkt[26], pkt[27]]));
                    if let Some(ret) = runtime.process_event(GuiInputEvent::MouseClick { x, y })? {
                        self.send_destroy_window()?;
                        return Ok(Some(ret));
                    }
                    let frame = runtime.render_software_buffer();
                    self.present_buffer(&frame)?;
                }
                2 => {
                    let shift = (u16::from_le_bytes([pkt[28], pkt[29]]) & 1) != 0;
                    if let Some(ev) = translate_x11_keycode(pkt[1], shift) {
                        if let Some(ret) = runtime.process_event(ev)? {
                            self.send_destroy_window()?;
                            return Ok(Some(ret));
                        }
                        let frame = runtime.render_software_buffer();
                        self.present_buffer(&frame)?;
                    }
                }
                17 | 33 => {
                    return Ok(
                        runtime.process_lifecycle_event(WindowLifecycleEvent::CloseRequested)
                    );
                }
                _ => {}
            }
        }
    }

    /// Sends an X11 `DestroyWindow` (opcode 4) request before closing the session.
    ///
    /// # Returns
    ///
    /// `Ok(())` once flushed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if flushing the destroy request fails.
    fn send_destroy_window(&mut self) -> Result<()> {
        let mut req = [0u8; 8];
        req[0] = 4; // DestroyWindow
        req[2..4].copy_from_slice(&2u16.to_le_bytes());
        req[4..8].copy_from_slice(&self.window_id.to_le_bytes());
        self.stream.write_all(&req)?;
        self.stream.flush()?;
        Ok(())
    }
}

/// Connects to the X11 server identified by `display` and creates a mapped top-level window.
///
/// # Arguments
///
/// * `display` - X11 `DISPLAY` specification (`:0`, `/tmp/.../org.xquartz:0`, or `host:0`).
/// * `width` - Initial client width in pixels.
/// * `height` - Initial client height in pixels.
/// * `title` - Window title string.
///
/// # Returns
///
/// Connected [`X11Session`] backed by a boxed [`X11Transport`].
///
/// # Errors
///
/// Returns [`MsiError::GuiRuntime`] or [`MsiError::Io`] if socket connection or X11 setup fails.
pub fn connect_x11_display(
    display: &str,
    width: u16,
    height: u16,
    title: &str,
) -> Result<X11Session<Box<dyn X11Transport>>> {
    let spec = X11DisplaySpec::parse(display)?;
    let transport: Box<dyn X11Transport> = match spec {
        #[cfg(unix)]
        X11DisplaySpec::UnixSocket(path) => {
            let sock = std::os::unix::net::UnixStream::connect(&path)?;
            Box::new(sock)
        }
        #[cfg(not(unix))]
        X11DisplaySpec::UnixSocket(path) => {
            return Err(MsiError::GuiRuntime {
                reason: format!(
                    "X11 Unix socket '{}' is unsupported on non-POSIX targets",
                    path.display()
                ),
            });
        }
        X11DisplaySpec::Tcp { host, port } => {
            let sock = TcpStream::connect((host.as_str(), port))?;
            Box::new(sock)
        }
    };
    X11Session::connect_stream(transport, width, height, title)
}

/// Parses the X11 `ConnSetup` body and extracts resource ID parameters and Screen 0 root visual metadata.
///
/// # Arguments
///
/// * `body` - Raw X11 connection setup body following the 8-byte header.
///
/// # Returns
///
/// Tuple `(resource_id_base, resource_id_mask, root_window, white_pixel, root_visual, root_depth)`.
///
/// # Errors
///
/// Returns [`MsiError::GuiRuntime`] if the body is truncated or contains zero screens.
fn parse_x11_setup_body(body: &[u8]) -> Result<(u32, u32, u32, u32, u32, u8)> {
    if body.len() < 32 {
        return Err(MsiError::GuiRuntime {
            reason: format!("truncated X11 setup response ({} bytes)", body.len()),
        });
    }
    let res_base = crate::error::read_u32_le(body, 4);
    let res_mask = crate::error::read_u32_le(body, 8);
    let vendor_len = usize::from(crate::error::read_u16_le(body, 16));
    let num_formats = usize::from(body.get(20).copied().unwrap_or_default());
    let roots_len = body.get(21).copied().unwrap_or_default();
    if roots_len == 0 {
        return Err(MsiError::GuiRuntime {
            reason: "X11 setup response contains zero screens".to_string(),
        });
    }

    let vendor_padded = (vendor_len + 3) & !3;
    let screen_off = vendor_padded
        .saturating_add(32)
        .saturating_add(num_formats * 8);
    let Some(screen) = body.get(screen_off..screen_off.saturating_add(40)) else {
        return Err(MsiError::GuiRuntime {
            reason: "truncated X11 SCREEN descriptor in setup response".to_string(),
        });
    };

    let root_window = crate::error::read_u32_le(screen, 0);
    let white_pixel = crate::error::read_u32_le(screen, 8);
    let root_visual = crate::error::read_u32_le(screen, 32);
    let root_depth = screen.get(38).copied().unwrap_or_default();
    Ok((
        res_base,
        res_mask,
        root_window,
        white_pixel,
        root_visual,
        root_depth,
    ))
}

/// Emits `CreateWindow`, `ChangeProperty(WM_NAME)`, `CreateGC`, and `MapWindow` in a single batch.
///
/// # Arguments
///
/// * `stream` - Writable X11 transport.
/// * `window_id` - Allocated window XID.
/// * `gc_id` - Allocated graphics context XID.
/// * `root_window` - Parent root window XID.
/// * `white_pixel` - Screen white pixel value.
/// * `root_visual` - Screen root visual ID.
/// * `root_depth` - Screen depth in bits.
/// * `width` - Window width in pixels.
/// * `height` - Window height in pixels.
/// * `title` - Window title bar text.
///
/// # Returns
///
/// `Ok(())` once the batched window setup requests are flushed.
///
/// # Errors
///
/// Returns [`MsiError::Io`] if writing to `stream` fails.
#[allow(
    clippy::too_many_arguments,
    reason = "Function signature mirrors multi-column MSI table schema or Win32/C-ABI export contract"
)]
fn send_initial_window_requests<W: Write>(
    stream: &mut W,
    window_id: u32,
    gc_id: u32,
    root_window: u32,
    white_pixel: u32,
    root_visual: u32,
    root_depth: u8,
    width: u16,
    height: u16,
    title: &str,
) -> Result<()> {
    let mut batch = Vec::with_capacity(128);

    // 1. CreateWindow (opcode 1, 10 words = 40 bytes)
    batch.push(1);
    batch.push(root_depth);
    batch.extend_from_slice(&10u16.to_le_bytes());
    batch.extend_from_slice(&window_id.to_le_bytes());
    batch.extend_from_slice(&root_window.to_le_bytes());
    batch.extend_from_slice(&80i16.to_le_bytes());
    batch.extend_from_slice(&80i16.to_le_bytes());
    batch.extend_from_slice(&width.to_le_bytes());
    batch.extend_from_slice(&height.to_le_bytes());
    batch.extend_from_slice(&1u16.to_le_bytes()); // border_width
    batch.extend_from_slice(&1u16.to_le_bytes()); // InputOutput class
    batch.extend_from_slice(&root_visual.to_le_bytes());
    batch.extend_from_slice(&0x0000_0802u32.to_le_bytes()); // CWBackPixel | CWEventMask
    batch.extend_from_slice(&white_pixel.to_le_bytes());
    batch.extend_from_slice(&0x0002_8005u32.to_le_bytes()); // KeyPress | ButtonPress | Exposure | StructureNotify

    // 2. ChangeProperty WM_NAME (opcode 18)
    let title_bytes = title.as_bytes();
    let padded_len = title_bytes.len().saturating_add(3) & !3;
    let prop_words = u16::try_from((padded_len / 4).saturating_add(6)).unwrap_or(6);
    batch.push(18);
    batch.push(0); // Replace
    batch.extend_from_slice(&prop_words.to_le_bytes());
    batch.extend_from_slice(&window_id.to_le_bytes());
    batch.extend_from_slice(&39u32.to_le_bytes()); // XA_WM_NAME
    batch.extend_from_slice(&31u32.to_le_bytes()); // XA_STRING
    batch.push(8); // 8-bit format
    batch.extend_from_slice(&[0, 0, 0]);
    batch.extend_from_slice(&u32::try_from(title_bytes.len()).unwrap_or(0).to_le_bytes());
    batch.extend_from_slice(title_bytes);
    batch.resize(
        batch
            .len()
            .saturating_add(padded_len.saturating_sub(title_bytes.len())),
        0,
    );

    // 3. CreateGC (opcode 55, 4 words = 16 bytes)
    batch.push(55);
    batch.push(0);
    batch.extend_from_slice(&4u16.to_le_bytes());
    batch.extend_from_slice(&gc_id.to_le_bytes());
    batch.extend_from_slice(&window_id.to_le_bytes());
    batch.extend_from_slice(&0u32.to_le_bytes());

    // 4. MapWindow (opcode 8, 2 words = 8 bytes)
    batch.push(8);
    batch.push(0);
    batch.extend_from_slice(&2u16.to_le_bytes());
    batch.extend_from_slice(&window_id.to_le_bytes());

    stream.write_all(&batch)?;
    stream.flush()?;
    Ok(())
}

/// Translates standard X11 evdev hardware keycodes into [`GuiInputEvent`] values.
///
/// # Arguments
///
/// * `keycode` - X11 hardware keycode from a `KeyPress` packet.
/// * `shift` - Whether the `Shift` modifier mask bit (`0x0001`) was active.
///
/// # Returns
///
/// `Some(GuiInputEvent)` for mapped navigation and printable keys, or `None` for modifier-only keys.
#[must_use]
pub(crate) fn translate_x11_keycode(keycode: u8, shift: bool) -> Option<GuiInputEvent> {
    match keycode {
        9 => return Some(GuiInputEvent::CancelEscape),
        22 => return Some(GuiInputEvent::TextBackspace),
        23 => {
            return Some(if shift {
                GuiInputEvent::TabPrev
            } else {
                GuiInputEvent::TabNext
            });
        }
        36 => return Some(GuiInputEvent::SubmitDefault),
        65 => return Some(GuiInputEvent::TextInput(' ')),
        _ => {}
    }

    let base_ch = match keycode {
        10..=18 => char::from(b'1'.saturating_add(keycode.saturating_sub(10))),
        19 => '0',
        20 => '-',
        24..=33 => b"qwertyuiop"
            .get(usize::from(keycode.saturating_sub(24)))
            .copied()
            .unwrap_or_default() as char,
        38..=46 => b"asdfghjkl"
            .get(usize::from(keycode.saturating_sub(38)))
            .copied()
            .unwrap_or_default() as char,
        52..=58 => b"zxcvbnm"
            .get(usize::from(keycode.saturating_sub(52)))
            .copied()
            .unwrap_or_default() as char,
        60 => '.',
        61 => '/',
        _ => return None,
    };

    let ch = if shift {
        match base_ch {
            '-' => '_',
            c => c.to_ascii_uppercase(),
        }
    } else {
        base_ch
    };
    Some(GuiInputEvent::TextInput(ch))
}
