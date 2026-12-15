use std::io::{self, Write};
use std::time::{Duration, Instant};

use crossterm::terminal::{disable_raw_mode, enable_raw_mode, window_size};

use crate::shm_transport::{TransportMode, encode_delete_all};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalGeometry {
    pub cols: u16,
    pub rows: u16,
    pub width_px: u32,
    pub height_px: u32,
    pub cell_width_px: u32,
    pub cell_height_px: u32,
}

impl TerminalGeometry {
    pub fn query() -> Self {
        if let Ok(ws) = window_size() {
            let cols = ws.columns.max(40);
            let rows = ws.rows.max(12);
            let width_px = if ws.width > 0 {
                ws.width as u32
            } else {
                cols as u32 * 10
            };
            let height_px = if ws.height > 0 {
                ws.height as u32
            } else {
                rows as u32 * 20
            };
            let cell_width_px = (width_px / cols as u32).max(1);
            let cell_height_px = (height_px / rows as u32).max(1);
            return Self {
                cols,
                rows,
                width_px,
                height_px,
                cell_width_px,
                cell_height_px,
            };
        }
        Self {
            cols: 120,
            rows: 40,
            width_px: 1200,
            height_px: 800,
            cell_width_px: 10,
            cell_height_px: 20,
        }
    }

    pub fn px_to_cell_and_offset(&self, px_x: u32, px_y: u32) -> (u16, u16, u16, u16) {
        let col_1idx = ((px_x / self.cell_width_px) as u16 + 1).clamp(1, self.cols);
        let row_1idx = ((px_y / self.cell_height_px) as u16 + 1).clamp(1, self.rows);
        let sub_x = (px_x % self.cell_width_px) as u16;
        let sub_y = (px_y % self.cell_height_px) as u16;
        (row_1idx, col_1idx, sub_x, sub_y)
    }
}

pub struct TerminalSessionGuard {
    active: bool,
}

impl TerminalSessionGuard {
    pub fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout().lock();
        stdout.write_all(
            b"\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h\x1b[?1016h\x1b[>1u\x1b[2J\x1b[H",
        )?;
        stdout.flush()?;
        Ok(Self { active: true })
    }

    pub fn leave(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        let mut buf = Vec::with_capacity(128);
        encode_delete_all(&mut buf);
        buf.extend_from_slice(
            b"\x1b[<u\x1b[?1016l\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?25h\x1b[?1049l",
        );
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(&buf);
        let _ = stdout.flush();
        let _ = disable_raw_mode();
    }
}

impl Drop for TerminalSessionGuard {
    fn drop(&mut self) {
        self.leave();
    }
}

#[cfg(unix)]
pub fn probe_kitty_transport() -> TransportMode {
    use std::ffi::CString;
    use std::io::Read;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    let shm_name = format!("/rex-stage-probe-{}", std::process::id());
    let Ok(c_name) = CString::new(shm_name.as_str()) else {
        return TransportMode::ZlibInline;
    };

    // SAFETY: POSIX shm_open/ftruncate/mmap with 4-byte probe pixel.
    let created = unsafe {
        let fd = libc::shm_open(c_name.as_ptr(), libc::O_CREAT | libc::O_RDWR, 0o600);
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
    };
    if !created {
        return TransportMode::ZlibInline;
    }

    let b64 = STANDARD.encode(shm_name.as_bytes());
    let mut stdout = io::stdout().lock();
    let _ = write!(
        stdout,
        "\x1b_Gi=4207,a=q,t=s,f=32,s=1,v=1;{b64}\x1b\\\x1b[c"
    );
    let _ = stdout.flush();
    drop(stdout);

    let deadline = Instant::now() + Duration::from_millis(400);
    let mut response = Vec::with_capacity(128);
    let mut stdin = io::stdin();
    let mut byte = [0u8; 1];

    while Instant::now() < deadline {
        let mut pfd = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: poll on valid STDIN_FILENO with single pollfd.
        let ready = unsafe { libc::poll(&mut pfd, 1, 25) };
        if ready > 0 && (pfd.revents & libc::POLLIN) != 0 {
            if stdin.read(&mut byte).ok() == Some(1) {
                response.push(byte[0]);
                if response.ends_with(b"c") && response.windows(3).any(|w| w == b"\x1b[?") {
                    break;
                }
            }
        }
    }

    // SAFETY: unlink probe shm if terminal did not unlink it.
    unsafe {
        libc::shm_unlink(c_name.as_ptr());
    }

    let text = String::from_utf8_lossy(&response);
    if text.contains("i=4207;OK") {
        TransportMode::PosixShm
    } else {
        TransportMode::ZlibInline
    }
}

#[cfg(not(unix))]
pub fn probe_kitty_transport() -> TransportMode {
    TransportMode::ZlibInline
}
