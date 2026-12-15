pub mod protocol;
pub mod shm_transport;
pub mod tile_differ;

pub use protocol::{TerminalGeometry, TerminalSessionGuard, probe_kitty_transport};
pub use shm_transport::{TransportMode, encode_delete_all};
pub use tile_differ::{
    AdaptiveKittyPresenter, CanvasFrameStrategy, FramePresentStats, TILE_SIZE,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn test_geometry() -> TerminalGeometry {
        TerminalGeometry {
            cols: 80,
            rows: 32,
            width_px: 512,
            height_px: 512,
            cell_width_px: 8,
            cell_height_px: 16,
        }
    }

    #[test]
    fn stationary_packet_motion_dirties_only_intersected_tiles() {
        let mut presenter = AdaptiveKittyPresenter::new(TransportMode::ZlibInline, test_geometry());
        let mut frame = vec![0u8; 512 * 512 * 4];
        let mut out = Vec::new();

        let first = presenter.present_canvas(512, 512, &frame, &mut out);
        assert!(matches!(first.strategy, CanvasFrameStrategy::FullFrameCoalesced { .. }));

        out.clear();
        for y in 100..112 {
            for x in 100..112 {
                let idx = (y * 512 + x) * 4;
                frame[idx] = 255;
                frame[idx + 3] = 255;
            }
        }
        let second = presenter.present_canvas(512, 512, &frame, &mut out);
        assert_eq!(second.strategy, CanvasFrameStrategy::DirtyTiles { count: 1 });
        assert!(second.z1_bytes > 0);
    }

    #[test]
    fn full_screen_zoom_coalesces_to_single_full_frame() {
        let mut presenter = AdaptiveKittyPresenter::new(TransportMode::ZlibInline, test_geometry());
        let mut frame = vec![0u8; 512 * 512 * 4];
        let mut out = Vec::new();
        let _ = presenter.present_canvas(512, 512, &frame, &mut out);

        out.clear();
        frame.fill(42);
        let zoomed = presenter.present_canvas(512, 512, &frame, &mut out);
        assert!(matches!(zoomed.strategy, CanvasFrameStrategy::FullFrameCoalesced { .. }));
    }

    #[test]
    fn hud_translation_emits_zero_z1_bytes_and_short_placement_move() {
        let mut presenter = AdaptiveKittyPresenter::new(TransportMode::ZlibInline, test_geometry());
        let hud = vec![128u8; 64 * 32 * 4];
        let mut out = Vec::new();
        let _ = presenter.present_hud_layer("scrubber", 40, 400, 64, 32, &hud, &mut out);

        out.clear();
        let moved = presenter.present_hud_layer("scrubber", 40, 412, 64, 32, &hud, &mut out);
        assert_eq!(moved.z1_bytes, 0);
        assert!(moved.z2_bytes > 0 && moved.z2_bytes < 96);
    }
}
