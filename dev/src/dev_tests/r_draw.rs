    use super::*;
    use crate::r_data::init_data;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};
    use crate::doom::Doom;

    // A video with an identity colormap: table 0 is the
    // identity, table 6 (fuzz) is identity too, so the
    // draw functions' output equals the source bytes and
    // the tests check the sampling math, not the palette.
    fn identity_video() -> Video {
        let mut video = Video::new();
        let mut i: usize = 0;
        while i < 8704 {
            video.colormap.push((i % 256) as u8);
            i = i + 1;
        }
        video
    }

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    #[test]
    fn column_draws_scaled_source_rows() {
        let mut render = Render::new();
        let mut video = identity_video();
        // A 128-byte column whose byte i is i itself.
        let mut source = [0u8; 128];
        let mut i: usize = 0;
        while i < 128 {
            source[i] = i as u8;
            i = i + 1;
        }
        render.centery = 84;
        render.dc_x = 10;
        render.dc_yl = 80;
        render.dc_yh = 84;
        render.dc_iscale = 1 << FRACBITS; // 1:1 scale
        render.dc_texturemid = 0;
        render.dc_texheight = 0; // vanilla &127 path
        render.dc_colormap = 0;
        draw_column(&mut render, &mut video, &source);
        // frac at y=80 is (80-84)*FRACUNIT = -4<<16, so the
        // &127 index is 124, then 125..127, 0 (wraps).
        assert_eq!(video.frame[80 * 320 + 10], 124);
        assert_eq!(video.frame[81 * 320 + 10], 125);
        assert_eq!(video.frame[82 * 320 + 10], 126);
        assert_eq!(video.frame[83 * 320 + 10], 127);
        assert_eq!(video.frame[84 * 320 + 10], 0);
        // Nothing written outside the column range.
        assert_eq!(video.frame[79 * 320 + 10], 0);
        assert_eq!(video.frame[85 * 320 + 10], 0);
        assert_eq!(video.frame[80 * 320 + 11], 0);
    }

    #[test]
    fn column_texheight_wrap_matches_mask_at_128() {
        let mut source = [0u8; 128];
        let mut i: usize = 0;
        while i < 128 {
            source[i] = i as u8;
            i = i + 1;
        }
        // Same setup twice: once with the vanilla mask
        // (dc_texheight 0), once with dc_texheight set to
        // 128 in fixed point. The outputs must be identical.
        let mut first = [0u8; 64000];
        let mut second = [0u8; 64000];
        let mut pass = 0;
        while pass < 2 {
            let mut render = Render::new();
            let mut video = identity_video();
            render.centery = 84;
            render.dc_x = 5;
            render.dc_yl = 70;
            render.dc_yh = 100;
            render.dc_iscale = (3 << FRACBITS) / 2; // 1.5x
            render.dc_texturemid = 20 << FRACBITS;
            render.dc_texheight = if pass == 0 { 0 } else { 128 << FRACBITS };
            render.dc_colormap = 0;
            draw_column(&mut render, &mut video, &source);
            let mut k: usize = 0;
            while k < 64000 {
                if pass == 0 {
                    first[k] = video.frame[k];
                } else {
                    second[k] = video.frame[k];
                }
                k = k + 1;
            }
            pass = pass + 1;
        }
        assert_eq!(first, second);
    }

    #[test]
    fn column_zero_length_draws_nothing() {
        let mut render = Render::new();
        let mut video = identity_video();
        let source = [7u8; 128];
        render.centery = 84;
        render.dc_x = 10;
        render.dc_yl = 50;
        render.dc_yh = 49; // yl > yh
        render.dc_iscale = 1 << FRACBITS;
        render.dc_texturemid = 0;
        draw_column(&mut render, &mut video, &source);
        assert_eq!(video.frame[50 * 320 + 10], 0);
    }

    #[test]
    fn sprite_column_has_no_wrap() {
        let mut render = Render::new();
        let mut video = identity_video();
        // A short patch column (16 bytes): indices past
        // the end must be skipped, never wrapped to 0.
        let mut source = [0u8; 16];
        let mut i: usize = 0;
        while i < 16 {
            source[i] = (100 + i) as u8;
            i = i + 1;
        }
        render.centery = 84;
        render.dc_x = 20;
        render.dc_yl = 84;
        render.dc_yh = 84 + 20;
        render.dc_iscale = 1 << FRACBITS;
        render.dc_texturemid = 0;
        render.dc_colormap = 0;
        draw_sprite_column(&mut render, &mut video, &source);
        // Rows 84..99 index 0..15; rows 100..104 are out
        // of range and stay 0.
        assert_eq!(video.frame[84 * 320 + 20], 100);
        assert_eq!(video.frame[99 * 320 + 20], 115);
        assert_eq!(video.frame[100 * 320 + 20], 0);
        assert_eq!(video.frame[104 * 320 + 20], 0);
        // The same range through draw_column would wrap
        // at 128 and still write (different function).
        let mut video2 = identity_video();
        render.dc_yl = 84;
        render.dc_yh = 84;
        draw_column(&mut render, &mut video2, &source);
        assert_eq!(video2.frame[84 * 320 + 20], 100);
    }

    #[test]
    fn fuzz_column_uses_neighbour_and_table() {
        let mut render = Render::new();
        let mut video = identity_video();
        init_buffer(&mut render);
        // fuzzoffset[0] is +320 (the row below).
        assert_eq!(render.fuzzoffset[0], 320);
        assert_eq!(render.fuzzoffset[1], -320);
        // Fill the frame with a known pattern: pixel value
        // equals its row number.
        let mut i: usize = 0;
        while i < 64000 {
            video.frame[i] = (i / 320) as u8;
            i = i + 1;
        }
        render.viewheight = 168;
        render.centery = 84;
        render.dc_x = 30;
        render.dc_yl = 50;
        render.dc_yh = 50;
        render.dc_iscale = 1 << FRACBITS;
        render.dc_texturemid = 0;
        render.fuzzpos = 0;
        draw_fuzz_column(&mut render, &mut video);
        // fuzzpos 0 reads the row below (row 51), through
        // colormap table 6 (identity here), and advances.
        assert_eq!(video.frame[50 * 320 + 30], 51);
        assert_eq!(render.fuzzpos, 1);
        // yl == 0 is clamped to 1, yh == viewheight-1 to
        // viewheight-2 (the mutation is the C behaviour).
        render.dc_yl = 0;
        render.dc_yh = 167;
        draw_fuzz_column(&mut render, &mut video);
        assert_eq!(render.dc_yl, 1);
        assert_eq!(render.dc_yh, 166);
    }

    #[test]
    fn translated_column_remaps_green_ramp() {
        let mut render = Render::new();
        let mut video = identity_video();
        init_translation_tables(&mut render);
        let mut source = [0u8; 128];
        source[0] = 0x70; // green ramp start
        source[1] = 0x7f; // green ramp end
        source[2] = 0x10; // untouched colour
        render.centery = 84;
        render.dc_x = 40;
        render.dc_yl = 84;
        render.dc_yh = 86;
        render.dc_iscale = 1 << FRACBITS;
        render.dc_texturemid = 0;
        render.dc_colormap = 0;
        render.dc_translation = 0; // green -> gray
        draw_translated_column(&mut render, &mut video, &source);
        assert_eq!(video.frame[84 * 320 + 40], 0x60);
        assert_eq!(video.frame[85 * 320 + 40], 0x6f);
        assert_eq!(video.frame[86 * 320 + 40], 0x10);
        // Table 2 (green -> red).
        let mut video2 = identity_video();
        render.dc_translation = 2;
        draw_translated_column(&mut render, &mut video2, &source);
        assert_eq!(video2.frame[84 * 320 + 40], 0x20);
        assert_eq!(video2.frame[85 * 320 + 40], 0x2f);
    }

    #[test]
    fn translation_tables_match_c() {
        let mut render = Render::new();
        init_translation_tables(&mut render);
        assert_eq!(render.translations[0][0x70], 0x60);
        assert_eq!(render.translations[0][0x7f], 0x6f);
        assert_eq!(render.translations[1][0x70], 0x40);
        assert_eq!(render.translations[1][0x7f], 0x4f);
        assert_eq!(render.translations[2][0x70], 0x20);
        assert_eq!(render.translations[2][0x7f], 0x2f);
        // Outside the green ramp every table is identity.
        assert_eq!(render.translations[0][0], 0);
        assert_eq!(render.translations[1][0x6f], 0x6f);
        assert_eq!(render.translations[2][0x80], 0x80);
        assert_eq!(render.translations[0][255], 255);
    }

    #[test]
    fn span_samples_64x64_flat() {
        let mut render = Render::new();
        let mut video = identity_video();
        // A 64x64 flat whose byte at (x, y) is y*64+x
        // low byte; use a pattern that distinguishes x
        // and y: value = (x + 64*y) % 256 is ambiguous,
        // so use value = x*4 + y (unique mod 256 for the
        // small range this test walks).
        let mut flat = [0u8; 4096];
        let mut fy: usize = 0;
        while fy < 64 {
            let mut fx: usize = 0;
            while fx < 64 {
                flat[fy * 64 + fx] = ((fx * 4 + fy) % 256) as u8;
                fx = fx + 1;
            }
            fy = fy + 1;
        }
        render.ds_y = 100;
        render.ds_x1 = 10;
        render.ds_x2 = 13;
        render.ds_colormap = 0;
        // Start at flat (0, 0), step +1 in x per screen
        // pixel, 0 in y.
        render.ds_xfrac = 0;
        render.ds_yfrac = 0;
        render.ds_xstep = 1 << FRACBITS;
        render.ds_ystep = 0;
        draw_span(&mut render, &mut video, &flat);
        assert_eq!(video.frame[100 * 320 + 10], flat[0]);
        assert_eq!(video.frame[100 * 320 + 11], flat[1]);
        assert_eq!(video.frame[100 * 320 + 12], flat[2]);
        assert_eq!(video.frame[100 * 320 + 13], flat[3]);
        assert_eq!(video.frame[100 * 320 + 14], 0);
        // A span with x2 < x1 draws nothing.
        render.ds_x1 = 20;
        render.ds_x2 = 19;
        draw_span(&mut render, &mut video, &flat);
        assert_eq!(video.frame[100 * 320 + 20], 0);
    }

    #[test]
    fn span_y_step_moves_down_flat_rows() {
        let mut render = Render::new();
        let mut video = identity_video();
        let mut flat = [0u8; 4096];
        let mut i: usize = 0;
        while i < 4096 {
            flat[i] = (i % 256) as u8;
            i = i + 1;
        }
        render.ds_y = 60;
        render.ds_x1 = 0;
        render.ds_x2 = 1;
        render.ds_colormap = 0;
        render.ds_xfrac = 0;
        render.ds_yfrac = 0;
        render.ds_xstep = 0;
        render.ds_ystep = 1 << FRACBITS; // +1 flat row / px
        draw_span(&mut render, &mut video, &flat);
        assert_eq!(video.frame[60 * 320 + 0], flat[0]);
        assert_eq!(video.frame[60 * 320 + 1], flat[64]);
    }

    #[test]
    fn init_buffer_fills_fuzzoff() {
        let mut render = Render::new();
        init_buffer(&mut render);
        assert_eq!(render.fuzzoffset.len(), 50);
        let mut i: usize = 0;
        while i < 50 {
            assert!(render.fuzzoffset[i] == 320 || render.fuzzoffset[i] == -320);
            i = i + 1;
        }
        assert_eq!(render.fuzzoffset[0], 320);
        assert_eq!(render.fuzzoffset[49], 320);
    }

    #[test]
    fn fill_back_screen_tiles_flat_and_keeps_rows() {
        let mut doom = load_doom();
        init_data(&mut doom);
        let mut render = Render::new();
        render.viewheight = 168;
        render.scaledviewwidth = 320;
        let mut video = Video::new();
        video.load_colormap(&doom.wad);
        fill_back_screen(&mut render, &mut video, &doom.wad, &doom.rdata);
        // The whole frame is tiled with FLOOR7_2: spot-check
        // the flat bytes at several rows/columns, including
        // the status-bar rows the level render never touches.
        let flat_idx = flat_num_for_name(&doom.rdata, &doom.wad, &[b'F', b'L', b'O', b'O', b'R', b'7', b'_', b'2']);
        assert!(flat_idx >= 0);
        let flat = doom.wad.lump_data((doom.rdata.firstflat + flat_idx) as usize);
        assert_eq!(flat.len(), 4096);
        assert_eq!(video.frame[0], flat[0]);
        assert_eq!(video.frame[63], flat[63]);
        assert_eq!(video.frame[64], flat[0]);
        assert_eq!(video.frame[64 * 320 + 5], flat[5]);
        assert_eq!(video.frame[199 * 320 + 319], flat[((199 & 63) << 6) + (319 & 63)]);
        // The frame is not all one value (the flat varies).
        let mut varied = false;
        let mut i: usize = 1;
        while i < 64000 {
            if video.frame[i] != video.frame[0] {
                varied = true;
            }
            i = i + 1;
        }
        assert!(varied);
        // draw_view_border is a no-op: the frame is
        // unchanged by it.
        let before = video.frame.clone();
        draw_view_border(&mut render, &mut video);
        assert_eq!(video.frame, before);
    }

    #[test]
    fn low_detail_column_and_span_double_pixels_across_full_width() {
        let mut render = Render::new();
        render.scale = 1;
        render.screen_w = 320;
        render.screen_h = 200;
        render.viewwindowx = 0;
        render.viewwindowy = 0;
        render.viewwidth = 160;
        render.scaledviewwidth = 320;
        render.viewheight = 168;
        render.centery = 84;
        render.detailshift = 1;
        let mut video = Video::new();
        video.colormap.resize(256, 0);
        for i in 0..256 {
            video.colormap[i] = i as u8;
        }
        let col = [77u8; 128];
        render.dc_x = 159; // rightmost low-detail column -> physical x=318 and x=319
        render.dc_yl = 10;
        render.dc_yh = 12;
        render.dc_iscale = 1 << 16;
        render.dc_texturemid = 0;
        render.dc_colormap = 0;
        draw_column(&mut render, &mut video, &col);
        assert_eq!(video.frame[10 * 320 + 318], 77);
        assert_eq!(video.frame[10 * 320 + 319], 77);
        assert_eq!(video.frame[12 * 320 + 318], 77);
        assert_eq!(video.frame[12 * 320 + 319], 77);

        let flat = [99u8; 4096];
        render.ds_y = 20;
        render.ds_x1 = 158;
        render.ds_x2 = 159;
        render.ds_xfrac = 0;
        render.ds_yfrac = 0;
        render.ds_xstep = 0;
        render.ds_ystep = 0;
        render.ds_colormap = 0;
        draw_span(&mut render, &mut video, &flat);
        assert_eq!(video.frame[20 * 320 + 316], 99);
        assert_eq!(video.frame[20 * 320 + 317], 99);
        assert_eq!(video.frame[20 * 320 + 318], 99);
        assert_eq!(video.frame[20 * 320 + 319], 99);
    }
