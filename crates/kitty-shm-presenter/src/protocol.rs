use std::io::{self, IsTerminal, Write};
use std::time::{Duration, Instant};

use crossterm::terminal::{disable_raw_mode, enable_raw_mode, window_size};

use crate::shm_transport::{TransportMode, encode_delete_all};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalGeometry {
    pub cols: u16,
    pub rows: u16,
    pub raw_width_px: u32,
    pub raw_height_px: u32,
    pub logical_width: f32,
    pub logical_height: f32,
    pub render_width_px: u32,
    pub render_height_px: u32,
    pub render_scale: f32,
    pub render_cell_w_px: u32,
    pub render_cell_h_px: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalCapabilities {
    pub transport: TransportMode,
    pub sgr_pixels: bool,
}

impl TerminalGeometry {
    pub fn query() -> Self {
        Self::query_for_transport(TransportMode::PosixShm)
    }

    pub fn query_for_transport(transport: TransportMode) -> Self {
        let (cols, rows, raw_width_px, raw_height_px) = if let Ok(ws) = window_size() {
            let cols = ws.columns.max(40);
            let rows = ws.rows.max(12);
            let raw_w = if ws.width > 0 {
                ws.width as u32
            } else {
                cols as u32 * 9
            };
            let raw_h = if ws.height > 0 {
                ws.height as u32
            } else {
                rows as u32 * 18
            };
            (cols, rows, raw_w, raw_h)
        } else {
            (120, 40, 1080, 720)
        };

        let raw_cell_h = (raw_height_px as f32 / rows as f32).max(1.0);
        let backing_div = if raw_cell_h >= 26.0 { 2.0 } else { 1.0 };
        let base_logical_w = (raw_width_px as f32 / backing_div).max(320.0);
        let base_logical_h = (raw_height_px as f32 / backing_div).max(240.0);

        let (scale_candidates, max_pixels): (&[f32], f32) = match transport {
            TransportMode::PosixShm => (&[2.0, 1.5, 1.25, 1.0], 2_700_000.0),
            TransportMode::ZlibInline => (&[2.0, 1.5, 1.25, 1.0], 2_400_000.0),
        };
        let render_scale = scale_candidates
            .iter()
            .copied()
            .find(|&s| {
                let w = base_logical_w * s;
                let h = base_logical_h * s;
                w * h <= max_pixels && w <= 3840.0 && h <= 2400.0
            })
            .unwrap_or(1.0);

        let render_width_px = (base_logical_w * render_scale).round().max(64.0) as u32;
        let render_height_px = (base_logical_h * render_scale).round().max(64.0) as u32;
        let logical_width = render_width_px as f32 / render_scale;
        let logical_height = render_height_px as f32 / render_scale;
        let render_cell_w_px = (render_width_px / cols as u32).max(1);
        let render_cell_h_px = (render_height_px / rows as u32).max(1);

        Self {
            cols,
            rows,
            raw_width_px,
            raw_height_px,
            logical_width,
            logical_height,
            render_width_px,
            render_height_px,
            render_scale,
            render_cell_w_px,
            render_cell_h_px,
        }
    }

    pub fn geometry_signature(&self) -> (u16, u16, u32, u32) {
        (self.cols, self.rows, self.raw_width_px, self.raw_height_px)
    }

    pub fn mouse_to_logical(&self, col_or_px: u16, row_or_py: u16, sgr_pixels: bool) -> (f32, f32) {
        if sgr_pixels && self.raw_width_px > 0 && self.raw_height_px > 0 {
            let x = (col_or_px as f32 / self.raw_width_px as f32).clamp(0.0, 1.0) * self.logical_width;
            let y = (row_or_py as f32 / self.raw_height_px as f32).clamp(0.0, 1.0) * self.logical_height;
            (x, y)
        } else {
            let x = ((col_or_px as f32 + 0.5) / self.cols.max(1) as f32).clamp(0.0, 1.0) * self.logical_width;
            let y = ((row_or_py as f32 + 0.5) / self.rows.max(1) as f32).clamp(0.0, 1.0) * self.logical_height;
            (x, y)
        }
    }

    pub fn px_to_cell_and_offset(&self, px_x: u32, px_y: u32) -> (u16, u16, u16, u16) {
        let cell_w = self.render_cell_w_px.max(1);
        let cell_h = self.render_cell_h_px.max(1);
        let col_1idx = ((px_x / cell_w) as u16 + 1).clamp(1, self.cols);
        let row_1idx = ((px_y / cell_h) as u16 + 1).clamp(1, self.rows);
        let sub_x = (px_x % cell_w) as u16;
        let sub_y = (px_y % cell_h) as u16;
        (row_1idx, col_1idx, sub_x, sub_y)
    }
}

pub struct TerminalSessionGuard {
    active: bool,
}

impl TerminalSessionGuard {
    pub fn enter() -> io::Result<Self> {
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "rex-stage terminal UI requires an interactive TTY",
            ));
        }
        enable_raw_mode()?;
        let mut stdout = io::stdout().lock();
        stdout.write_all(b"\x1b[?1049h\x1b[?7l\x1b[?25l\x1b[?1016h\x1b[2J\x1b[H")?;
        stdout.flush()?;
        Ok(Self { active: true })
    }

    pub fn enable_input_reporting(&self, sgr_pixels: bool) -> io::Result<()> {
        let mut stdout = io::stdout().lock();
        if sgr_pixels {
            stdout.write_all(b"\x1b[?1000h\x1b[?1002h\x1b[?1004h\x1b[?1006h\x1b[?1016h")?;
        } else {
            stdout.write_all(b"\x1b[?1016l\x1b[?1000h\x1b[?1002h\x1b[?1004h\x1b[?1006h")?;
        }
        stdout.flush()
    }

    pub fn leave(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        let mut buf = Vec::with_capacity(144);
        encode_delete_all(&mut buf);
        buf.extend_from_slice(
            b"\x1b[?2026l\x1b[?1016l\x1b[?1006l\x1b[?1004l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?7h\x1b[?25h\x1b[?1049l",
        );
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(&buf);
        let _ = stdout.flush();
        let _ = disable_raw_mode();
    }
}

pub fn set_any_motion_mouse_tracking(enabled: bool) {
    let seq: &[u8] = if enabled {
        b"\x1b[?1003h"
    } else {
        b"\x1b[?1003l"
    };
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(seq);
    let _ = stdout.flush();
}

impl Drop for TerminalSessionGuard {
    fn drop(&mut self) {
        self.leave();
    }
}

pub fn probe_kitty_transport() -> TransportMode {
    probe_terminal_capabilities().transport
}

pub fn has_complete_da1_reply(buf: &[u8]) -> bool {
    let mut i = 0usize;
    while i + 3 <= buf.len() {
        if buf[i] == 0x1b && buf[i + 1] == b'[' && buf[i + 2] == b'?' {
            let mut j = i + 3;
            while j < buf.len() && (buf[j].is_ascii_digit() || buf[j] == b';') {
                j += 1;
            }
            if j > i + 3 && j < buf.len() && buf[j] == b'c' {
                return true;
            }
        }
        i += 1;
    }
    false
}

#[cfg(unix)]
pub fn probe_terminal_capabilities() -> TerminalCapabilities {
    use std::ffi::CString;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return TerminalCapabilities {
            transport: TransportMode::ZlibInline,
            sgr_pixels: false,
        };
    }

    let shm_name = format!("/visioner-probe-{}", std::process::id());
    let c_name = CString::new(shm_name.as_str()).ok();

    let shm_created = c_name.as_ref().is_some_and(|c_name| unsafe {
        libc::shm_unlink(c_name.as_ptr());
        let fd = libc::shm_open(
            c_name.as_ptr(),
            libc::O_CREAT | libc::O_EXCL | libc::O_RDWR,
            0o600,
        );
        if fd < 0 {
            false
        } else if libc::ftruncate(fd, 4) != 0 {
            libc::close(fd);
            libc::shm_unlink(c_name.as_ptr());
            false
        } else {
            let ptr = libc::mmap(
                std::ptr::null_mut(),
                4,
                libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            libc::close(fd);
            if ptr == libc::MAP_FAILED {
                libc::shm_unlink(c_name.as_ptr());
                false
            } else {
                std::ptr::write_bytes(ptr.cast::<u8>(), 0, 4);
                libc::munmap(ptr, 4);
                true
            }
        }
    });

    let mut stdout = io::stdout().lock();
    if shm_created {
        let b64 = STANDARD.encode(shm_name.as_bytes());
        let _ = write!(
            stdout,
            "\x1b_Gi=4207,a=q,t=s,f=32,s=1,v=1;{b64}\x1b\\\x1b[?1016$p\x1b[c"
        );
    } else {
        let _ = write!(stdout, "\x1b[?1016$p\x1b[c");
    }
    let _ = stdout.flush();
    drop(stdout);

    let mut deadline = Instant::now() + Duration::from_millis(160);
    let mut da1_seen = false;
    let mut response = Vec::with_capacity(128);
    let mut chunk = [0u8; 256];

    while Instant::now() < deadline {
        let remaining_ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .clamp(1, 25) as libc::c_int;
        let mut pfd = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut pfd, 1, remaining_ms) };
        if ready < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if ready == 0 {
            if da1_seen {
                break;
            }
            continue;
        }
        if (pfd.revents & libc::POLLIN) != 0 {
            let n = unsafe {
                libc::read(
                    libc::STDIN_FILENO,
                    chunk.as_mut_ptr().cast::<libc::c_void>(),
                    chunk.len(),
                )
            };
            if n > 0 {
                response.extend_from_slice(&chunk[..n as usize]);
                if !da1_seen && has_complete_da1_reply(&response) {
                    da1_seen = true;
                    let has_kitty = !shm_created
                        || response
                            .windows(7)
                            .any(|w| w == b"i=4207;");
                    if has_kitty {
                        break;
                    }
                    deadline = deadline.min(Instant::now() + Duration::from_millis(18));
                } else if da1_seen
                    && response.windows(7).any(|w| w == b"i=4207;")
                {
                    break;
                }
            } else if n == 0 {
                break;
            } else {
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::Interrupted
                    && err.kind() != io::ErrorKind::WouldBlock
                {
                    break;
                }
            }
        } else if (pfd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
            break;
        }
    }

    if let Some(c_name) = c_name {
        unsafe {
            libc::shm_unlink(c_name.as_ptr());
        }
    }

    let text = String::from_utf8_lossy(&response);
    let transport = if shm_created && text.contains("i=4207;OK") {
        TransportMode::PosixShm
    } else {
        TransportMode::ZlibInline
    };
    let sgr_pixels = text.contains("?1016;1$y") || text.contains("?1016;2$y");
    if !sgr_pixels {
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(b"\x1b[?1016l");
        let _ = stdout.flush();
    }
    TerminalCapabilities {
        transport,
        sgr_pixels,
    }
}

#[cfg(not(unix))]
pub fn probe_terminal_capabilities() -> TerminalCapabilities {
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(b"\x1b[?1016l");
    let _ = stdout.flush();
    TerminalCapabilities {
        transport: TransportMode::ZlibInline,
        sgr_pixels: false,
    }
}
