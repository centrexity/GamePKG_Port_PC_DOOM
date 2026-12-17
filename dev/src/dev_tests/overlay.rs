    use super::*;

    fn sample_stats() -> OverlayStats {
        OverlayStats {
            frame_ms_tenths: 123,
            fps: 60,
            tic: 42,
            frame: 7,
            scale: 2,
            internal_w: 640,
            internal_h: 400,
            win_w: 1280,
            win_h: 720,
        }
    }

    #[test]
    fn line_builders_produce_expected_bytes() {
        let stats = sample_stats();
        let mut buf = [0u8; 64];
        let len = build_line1(&stats, &mut buf);
        assert_eq!(&buf[..len], b"12.3MS 60FPS");
        let mut buf = [0u8; 64];
        let len = build_line2(&stats, &mut buf);
        assert_eq!(&buf[..len], b"TIC 42 F 7");
        let mut buf = [0u8; 64];
        let len = build_line3(&stats, &mut buf);
        assert_eq!(&buf[..len], b"INT 640X400 2X");
        let mut buf = [0u8; 64];
        let len = build_line4(&stats, &mut buf);
        assert_eq!(&buf[..len], b"WIN 1280X720");
    }

    #[test]
    fn render_overlay_draws_panel_and_text_pixels() {
        let mut rgba = vec![0u8; OVERLAY_BYTES];
        render_overlay_rgba(&sample_stats(), &mut rgba);
        // Border pixel at (0, 0) has green border color.
        assert_eq!(rgba[1], 160);
        // Some bright green text pixels exist inside the panel.
        let mut lit = 0usize;
        for chunk in rgba.chunks_exact(4) {
            if chunk[1] == 255 && chunk[3] == 255 {
                lit += 1;
            }
        }
        assert!(lit > 100);
    }
