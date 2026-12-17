    use super::*;
    use crate::dev_tests::common::read_test_wad;
    use crate::dev_tests::common::test_wad_from_bytes;

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    #[test]
    fn endoom_renders_text_and_border() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.endoom_drawer();
        assert!(doom.endoom_shown);
        // The screen is no longer blank: the border rows
        // and the text drew pixels.
        let mut nz = 0usize;
        let mut i: usize = 0;
        while i < 320 * 200 {
            if doom.video.frame[i] != 0 {
                nz = nz + 1;
            }
            i = i + 1;
        }
        assert!(nz > 5000);
        // The top border (row 0) is a run of ▀ cells: the
        // upper half is the black foreground, the lower
        // half the red background — so check row 5, in the
        // lower half, for the red background across the
        // middle of the screen.
        let mut border = 0usize;
        let mut x: usize = 40;
        while x < 280 {
            if doom.video.frame[5 * 320 + x] != 0 {
                border = border + 1;
            }
            x = x + 1;
        }
        assert!(border > 100);
        // The "DOOM, a hellish 3-D game" line (row 1) drew
        // foreground pixels.
        let mut text = 0usize;
        let mut y: usize = 8;
        while y < 16 {
            let mut xx: usize = 0;
            while xx < 320 {
                if doom.video.frame[y * 320 + xx] != 0 {
                    text = text + 1;
                }
                xx = xx + 1;
            }
            y = y + 1;
        }
        assert!(text > 50);
    }

    #[test]
    fn vga_colours_map_to_distinct_palette_entries() {
        let doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Black maps to palette 0; white maps elsewhere.
        assert_eq!(doom.endoom_nearest(0, 0, 0), 0);
        assert_ne!(doom.endoom_nearest(255, 255, 255), 0);
        assert_ne!(
            doom.endoom_nearest(170, 0, 0),
            doom.endoom_nearest(0, 170, 0)
        );
    }

    #[test]
    fn endoom_renders_high_res_vga_text_at_2x() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.set_render_scale(2);
        doom.video.set_palette(4);
        doom.endoom_drawer();
        assert!(doom.endoom_shown);
        // Native 640x400: 8x16 cells, palette reset to normal PLAYPAL-0.
        assert_eq!(doom.video.width, 640);
        assert_eq!(doom.video.height, 400);
        assert_eq!(doom.video.palette[0..3], doom.video.playpal[0..3]);
        // Verify row 1 ("DOOM, a hellish 3-D game by id Software.") has fine 1-pixel
        // detail (not horizontally doubled 2x virtual blocks).
        let mut odd_even_diffs = 0usize;
        for y in 16..32 {
            let row = y * 640;
            for x in (0..640).step_by(2) {
                if doom.video.frame[row + x] != doom.video.frame[row + x + 1] {
                    odd_even_diffs += 1;
                }
            }
        }
        assert!(
            odd_even_diffs > 200,
            "expected native 640x400 8x16 glyph detail, got only {odd_even_diffs} odd/even diffs"
        );
    }
