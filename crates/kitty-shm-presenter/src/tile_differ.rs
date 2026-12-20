use std::collections::BTreeMap;

use crate::protocol::TerminalGeometry;
use crate::shm_transport::{
    TransportMode, encode_delete_image, encode_delete_placement, encode_full_viewport_placement,
    encode_placement, encode_sync_end, encode_sync_start, encode_zlib_kitty_upload_with_scratch,
    write_posix_shm_and_encode_upload,
};

pub const TILE_SIZE: u32 = 64;
const FULL_FRAME_PING_ID: u32 = 9_001;
const FULL_FRAME_PONG_ID: u32 = 9_002;
const HUD_ID_BASE: u32 = 50_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasFrameStrategy {
    Unchanged,
    DirtyTiles { count: usize },
    FullFrameCoalesced { dirty_tiles: usize, total_tiles: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramePresentStats {
    pub strategy: CanvasFrameStrategy,
    pub z1_bytes: usize,
    pub z2_bytes: usize,
}

struct HudLayerState {
    image_id: u32,
    content_hash: u64,
    last_px: (u32, u32),
    last_size: (u32, u32),
}

pub struct AdaptiveKittyPresenter {
    transport: TransportMode,
    geometry: TerminalGeometry,
    width: u32,
    height: u32,
    last_frame_hash: Option<u64>,
    active_image_id: Option<u32>,
    zlib_scratch: Vec<u8>,
    b64_scratch: String,
    shm_seq: u64,
    hud_layers: BTreeMap<String, HudLayerState>,
    next_hud_id: u32,
}

impl AdaptiveKittyPresenter {
    pub fn new(transport: TransportMode, geometry: TerminalGeometry) -> Self {
        Self {
            transport,
            geometry,
            width: 0,
            height: 0,
            last_frame_hash: None,
            active_image_id: None,
            zlib_scratch: Vec::with_capacity(256 * 1024),
            b64_scratch: String::with_capacity(384 * 1024),
            shm_seq: 1,
            hud_layers: BTreeMap::new(),
            next_hud_id: HUD_ID_BASE,
        }
    }

    pub fn set_geometry(&mut self, geometry: TerminalGeometry) {
        self.geometry = geometry;
        self.width = 0;
        self.height = 0;
        self.last_frame_hash = None;
        self.active_image_id = None;
    }

    pub fn present_canvas(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
        out: &mut Vec<u8>,
    ) -> FramePresentStats {
        let start_len = out.len();
        if width == 0 || height == 0 || rgba.is_empty() {
            return FramePresentStats {
                strategy: CanvasFrameStrategy::Unchanged,
                z1_bytes: 0,
                z2_bytes: 0,
            };
        }

        let frame_hash = fast_hash64(rgba);
        if self.width == width
            && self.height == height
            && self.active_image_id.is_some()
            && self.last_frame_hash == Some(frame_hash)
        {
            return FramePresentStats {
                strategy: CanvasFrameStrategy::Unchanged,
                z1_bytes: 0,
                z2_bytes: 0,
            };
        }

        self.width = width;
        self.height = height;
        self.last_frame_hash = Some(frame_hash);

        let cols = self.geometry.cols.max(1);
        let rows = self.geometry.rows.max(1);
        let next_id = match self.active_image_id {
            Some(FULL_FRAME_PING_ID) => FULL_FRAME_PONG_ID,
            _ => FULL_FRAME_PING_ID,
        };
        let prev_id = self.active_image_id;

        encode_sync_start(out);
        self.upload_buffer(out, next_id, width, height, rgba);
        encode_full_viewport_placement(out, next_id, 1, width, height, cols, rows);
        if let Some(old_id) = prev_id {
            if old_id != next_id {
                encode_delete_image(out, old_id);
            }
        }
        encode_sync_end(out);

        self.active_image_id = Some(next_id);

        FramePresentStats {
            strategy: CanvasFrameStrategy::FullFrameCoalesced {
                dirty_tiles: 1,
                total_tiles: 1,
            },
            z1_bytes: out.len() - start_len,
            z2_bytes: 0,
        }
    }

    pub fn present_hud_layer(
        &mut self,
        key: &str,
        px_x: u32,
        px_y: u32,
        width: u32,
        height: u32,
        rgba: &[u8],
        out: &mut Vec<u8>,
    ) -> FramePresentStats {
        let start_len = out.len();
        let hash = fnv64(rgba);
        let (row, col, sub_x, sub_y) = self.geometry.px_to_cell_and_offset(px_x, px_y);

        if let Some(existing) = self.hud_layers.get_mut(key) {
            if existing.content_hash == hash && existing.last_size == (width, height) {
                if existing.last_px != (px_x, px_y) {
                    encode_placement(out, existing.image_id, 1, row, col, sub_x, sub_y, 2);
                    existing.last_px = (px_x, px_y);
                }
                return FramePresentStats {
                    strategy: CanvasFrameStrategy::Unchanged,
                    z1_bytes: 0,
                    z2_bytes: out.len() - start_len,
                };
            }
            let image_id = existing.image_id;
            existing.content_hash = hash;
            existing.last_px = (px_x, px_y);
            existing.last_size = (width, height);
            self.upload_buffer(out, image_id, width, height, rgba);
            encode_placement(out, image_id, 1, row, col, sub_x, sub_y, 2);
        } else {
            let image_id = self.next_hud_id;
            self.next_hud_id += 1;
            self.upload_buffer(out, image_id, width, height, rgba);
            encode_placement(out, image_id, 1, row, col, sub_x, sub_y, 2);
            self.hud_layers.insert(
                key.to_string(),
                HudLayerState {
                    image_id,
                    content_hash: hash,
                    last_px: (px_x, px_y),
                    last_size: (width, height),
                },
            );
        }

        FramePresentStats {
            strategy: CanvasFrameStrategy::Unchanged,
            z1_bytes: 0,
            z2_bytes: out.len() - start_len,
        }
    }

    pub fn hide_hud_layer(&mut self, key: &str, out: &mut Vec<u8>) {
        if let Some(existing) = self.hud_layers.remove(key) {
            encode_delete_placement(out, existing.image_id, 1);
        }
    }

    fn upload_buffer(&mut self, out: &mut Vec<u8>, image_id: u32, width: u32, height: u32, rgba: &[u8]) {
        if self.transport == TransportMode::PosixShm {
            self.shm_seq += 1;
            if write_posix_shm_and_encode_upload(out, image_id, width, height, rgba, self.shm_seq) {
                return;
            }
        }
        encode_zlib_kitty_upload_with_scratch(
            out,
            image_id,
            width,
            height,
            rgba,
            &mut self.zlib_scratch,
            &mut self.b64_scratch,
        );
    }
}

impl Drop for AdaptiveKittyPresenter {
    fn drop(&mut self) {
        #[cfg(unix)]
        if self.transport == TransportMode::PosixShm && self.shm_seq > 1 {
            use std::ffi::CString;
            let pid = std::process::id();
            let start = self.shm_seq.saturating_sub(3).max(1);
            for seq in start..=self.shm_seq {
                if let Ok(c_name) = CString::new(format!("/visioner-{pid}-{seq}")) {
                    unsafe {
                        libc::shm_unlink(c_name.as_ptr());
                    }
                }
            }
        }
    }
}

fn fast_hash64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64 ^ (bytes.len() as u64);
    let chunks = bytes.chunks_exact(8);
    let rem = chunks.remainder();
    for chunk in chunks {
        let word = u64::from_ne_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        hash ^= word;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    for &b in rem {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
