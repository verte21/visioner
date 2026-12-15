use std::collections::BTreeMap;

use crate::protocol::TerminalGeometry;
use crate::shm_transport::{
    TransportMode, encode_delete_placement, encode_placement, encode_zlib_kitty_upload,
    write_posix_shm_and_encode_upload,
};

pub const TILE_SIZE: u32 = 64;
const TILE_ID_BASE: u32 = 10_000;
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
    tile_hashes: Vec<u64>,
    active_tile_ids: Vec<u32>,
    full_frame_toggle: bool,
    has_full_frame: bool,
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
            tile_hashes: Vec::new(),
            active_tile_ids: Vec::new(),
            full_frame_toggle: false,
            has_full_frame: false,
            shm_seq: 1,
            hud_layers: BTreeMap::new(),
            next_hud_id: HUD_ID_BASE,
        }
    }

    pub fn set_geometry(&mut self, geometry: TerminalGeometry) {
        self.geometry = geometry;
        self.tile_hashes.clear();
        self.active_tile_ids.clear();
        self.has_full_frame = false;
    }

    pub fn present_canvas(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
        out: &mut Vec<u8>,
    ) -> FramePresentStats {
        let start_len = out.len();
        let tiles_x = width.div_ceil(TILE_SIZE) as usize;
        let tiles_y = height.div_ceil(TILE_SIZE) as usize;
        let total_tiles = tiles_x * tiles_y;

        if self.width != width || self.height != height || self.tile_hashes.len() != total_tiles {
            self.width = width;
            self.height = height;
            self.tile_hashes = vec![0; total_tiles];
            self.active_tile_ids.clear();
            self.has_full_frame = false;
        }

        let mut dirty_indices = Vec::new();
        let mut next_hashes = vec![0u64; total_tiles];

        for ty in 0..tiles_y {
            for tx in 0..tiles_x {
                let idx = ty * tiles_x + tx;
                let h = hash_tile(rgba, width, height, tx as u32 * TILE_SIZE, ty as u32 * TILE_SIZE);
                next_hashes[idx] = h;
                if !self.has_full_frame || h != self.tile_hashes[idx] {
                    dirty_indices.push((idx, tx as u32, ty as u32));
                }
            }
        }

        if dirty_indices.is_empty() {
            return FramePresentStats {
                strategy: CanvasFrameStrategy::Unchanged,
                z1_bytes: 0,
                z2_bytes: 0,
            };
        }

        let tile_threshold = (total_tiles * 15 / 100).max(8);
        let strategy = if !self.has_full_frame || dirty_indices.len() > tile_threshold {
            for &tile_id in &self.active_tile_ids {
                encode_delete_placement(out, tile_id, 1);
            }
            self.active_tile_ids.clear();

            self.full_frame_toggle = !self.full_frame_toggle;
            let active_id = if self.full_frame_toggle {
                FULL_FRAME_PING_ID
            } else {
                FULL_FRAME_PONG_ID
            };
            let stale_id = if self.full_frame_toggle {
                FULL_FRAME_PONG_ID
            } else {
                FULL_FRAME_PING_ID
            };
            self.upload_buffer(out, active_id, width, height, rgba);
            encode_placement(out, active_id, 1, 1, 1, 0, 0, 1);
            if self.has_full_frame {
                encode_delete_placement(out, stale_id, 1);
            }
            self.has_full_frame = true;
            self.tile_hashes = next_hashes;

            CanvasFrameStrategy::FullFrameCoalesced {
                dirty_tiles: dirty_indices.len(),
                total_tiles,
            }
        } else {
            let mut tile_buf = Vec::with_capacity((TILE_SIZE * TILE_SIZE * 4) as usize);
            for &(idx, tx, ty) in &dirty_indices {
                let px_x = tx * TILE_SIZE;
                let px_y = ty * TILE_SIZE;
                let tw = TILE_SIZE.min(width - px_x);
                let th = TILE_SIZE.min(height - px_y);
                extract_tile(rgba, width, px_x, px_y, tw, th, &mut tile_buf);

                let img_id = TILE_ID_BASE + idx as u32;
                self.upload_buffer(out, img_id, tw, th, &tile_buf);
                let (row, col, sub_x, sub_y) = self.geometry.px_to_cell_and_offset(px_x, px_y);
                encode_placement(out, img_id, 1, row, col, sub_x, sub_y, 1);
                if !self.active_tile_ids.contains(&img_id) {
                    self.active_tile_ids.push(img_id);
                }
                self.tile_hashes[idx] = next_hashes[idx];
            }
            CanvasFrameStrategy::DirtyTiles {
                count: dirty_indices.len(),
            }
        };

        FramePresentStats {
            strategy,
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
        encode_zlib_kitty_upload(out, image_id, width, height, rgba);
    }
}

fn extract_tile(
    rgba: &[u8],
    frame_w: u32,
    px_x: u32,
    px_y: u32,
    tw: u32,
    th: u32,
    dst: &mut Vec<u8>,
) {
    dst.clear();
    let stride = frame_w as usize * 4;
    let row_bytes = tw as usize * 4;
    for y in 0..th as usize {
        let start = (px_y as usize + y) * stride + px_x as usize * 4;
        if start + row_bytes <= rgba.len() {
            dst.extend_from_slice(&rgba[start..start + row_bytes]);
        }
    }
}

fn hash_tile(rgba: &[u8], frame_w: u32, frame_h: u32, px_x: u32, px_y: u32) -> u64 {
    let tw = TILE_SIZE.min(frame_w.saturating_sub(px_x)) as usize;
    let th = TILE_SIZE.min(frame_h.saturating_sub(px_y)) as usize;
    let stride = frame_w as usize * 4;
    let row_bytes = tw * 4;
    let mut hash = 0xcbf29ce484222325u64;
    for y in 0..th {
        let start = (px_y as usize + y) * stride + px_x as usize * 4;
        if start + row_bytes <= rgba.len() {
            for &b in &rgba[start..start + row_bytes] {
                hash ^= b as u64;
                hash = hash.wrapping_mul(0x100000001b3);
            }
        }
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
