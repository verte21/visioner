pub mod protocol;
pub mod shm_transport;
pub mod tile_differ;

pub use protocol::{
    TerminalCapabilities, TerminalGeometry, TerminalSessionGuard, has_complete_da1_reply,
    probe_kitty_transport, probe_terminal_capabilities, set_any_motion_mouse_tracking,
};
pub use shm_transport::{
    TransportMode, encode_cell_placement, encode_delete_all, encode_delete_image,
    encode_full_viewport_placement, encode_sync_end, encode_sync_start,
};
pub use tile_differ::{
    AdaptiveKittyPresenter, CanvasFrameStrategy, FramePresentStats, TILE_SIZE,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn test_geometry() -> TerminalGeometry {
        TerminalGeometry {
            cols: 64,
            rows: 32,
            raw_width_px: 512,
            raw_height_px: 512,
            logical_width: 512.0,
            logical_height: 512.0,
            render_width_px: 512,
            render_height_px: 512,
            render_scale: 1.0,
            render_cell_w_px: 8,
            render_cell_h_px: 16,
        }
    }

    #[test]
    fn mouse_to_logical_maps_sgr_pixels_and_cells() {
        let geom = TerminalGeometry {
            cols: 125,
            rows: 90,
            raw_width_px: 1125,
            raw_height_px: 1530,
            logical_width: 1125.0,
            logical_height: 1530.0,
            render_width_px: 2250,
            render_height_px: 3060,
            render_scale: 2.0,
            render_cell_w_px: 18,
            render_cell_h_px: 34,
        };
        let (x, y) = geom.mouse_to_logical(562, 765, true);
        assert!((x - 562.0).abs() < 1.0);
        assert!((y - 765.0).abs() < 1.0);
        let (cx, cy) = geom.mouse_to_logical(62, 45, false);
        assert!(cx > 500.0 && cx < 620.0);
        assert!(cy > 700.0 && cy < 820.0);
    }

    #[test]
    fn atomic_ping_pong_swaps_ids_within_synchronized_update_and_skips_identical_frames() {
        let mut presenter = AdaptiveKittyPresenter::new(TransportMode::ZlibInline, test_geometry());
        let mut frame = vec![0u8; 512 * 512 * 4];
        let mut out = Vec::new();

        let first = presenter.present_canvas(512, 512, &frame, &mut out);
        assert!(matches!(first.strategy, CanvasFrameStrategy::FullFrameCoalesced { .. }));
        let first_str = String::from_utf8_lossy(&out);
        assert!(first_str.starts_with("\x1b[?2026h"));
        assert!(first_str.ends_with("\x1b[?2026l"));
        assert!(first_str.contains("i=9001,p=1,x=0,y=0,w=512,h=512,c=64,r=32,C=1,q=2"));

        out.clear();
        let unchanged = presenter.present_canvas(512, 512, &frame, &mut out);
        assert_eq!(unchanged.strategy, CanvasFrameStrategy::Unchanged);
        assert_eq!(unchanged.z1_bytes, 0);
        assert!(out.is_empty());

        for y in 100..112 {
            for x in 100..112 {
                let idx = (y * 512 + x) * 4;
                frame[idx] = 255;
                frame[idx + 3] = 255;
            }
        }
        let second = presenter.present_canvas(512, 512, &frame, &mut out);
        assert!(matches!(second.strategy, CanvasFrameStrategy::FullFrameCoalesced { .. }));
        assert!(second.z1_bytes > 0);
        let second_str = String::from_utf8_lossy(&out);
        assert!(second_str.starts_with("\x1b[?2026h"));
        assert!(second_str.ends_with("\x1b[?2026l"));
        let place_pos = second_str
            .find("a=p,i=9002,p=1,x=0,y=0,w=512,h=512,c=64,r=32,C=1,q=2")
            .expect("second frame places pong texture 9002");
        let delete_pos = second_str
            .find("a=d,d=I,i=9001,q=2")
            .expect("second frame frees ping texture 9001 after placement");
        assert!(delete_pos > place_pos);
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

    #[test]
    fn zlib_inline_rgba_compression_shrinks_megabyte_canvas_over_20x() {
        let geom = TerminalGeometry {
            cols: 71,
            rows: 54,
            raw_width_px: 1024,
            raw_height_px: 1024,
            logical_width: 512.0,
            logical_height: 512.0,
            render_width_px: 1024,
            render_height_px: 1024,
            render_scale: 2.0,
            render_cell_w_px: 14,
            render_cell_h_px: 18,
        };
        let mut presenter = AdaptiveKittyPresenter::new(TransportMode::ZlibInline, geom);
        let mut frame = vec![0u8; 1024 * 1024 * 4];
        for px in frame.chunks_exact_mut(4) {
            px[0] = 2;
            px[1] = 3;
            px[2] = 5;
            px[3] = 255;
        }
        let mut out = Vec::new();
        let stats = presenter.present_canvas(1024, 1024, &frame, &mut out);
        assert!(
            stats.z1_bytes > 0 && stats.z1_bytes < 100 * 1024,
            "expected 4 MB RGBA canvas to compress under 100 KB via LZ77 zlib, got {} bytes",
            stats.z1_bytes
        );
    }

    #[test]
    fn da1_detector_distinguishes_complete_da1_from_decrpm_replies() {
        assert!(!has_complete_da1_reply(b"\x1b[?1016;1$y"));
        assert!(!has_complete_da1_reply(b"\x1b[?1016;1$yc"));
        assert!(has_complete_da1_reply(
            b"\x1b_Gi=4207;OK\x1b\\\x1b[?1016;1$y\x1b[?62;22;52c"
        ));
    }
}
