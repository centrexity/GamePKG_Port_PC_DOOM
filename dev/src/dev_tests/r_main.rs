    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::p_setup::setup_level;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    #[test]
    fn init_light_tables_fills_zlight_and_scalelight() {
        let mut doom = load_doom();
        init_light_tables(&mut doom.render, &doom.video);
        // zlight: startmap for light row 0 is (15*2)*32/16
        // = 60; j = 0 gives scale = FixedDiv(160*FRACUNIT,
        // 1<<20) >> 12 = 655360 >> 12 = 160, so level
        // 60 - 160/2 = -20 clamps to 0 -> offset 0 (the
        // closest distance is full bright at every light
        // level). Far away the level stays 60 and clamps
        // to 31 -> offset 31*256.
        assert_eq!(doom.render.zlight[0][0], 0);
        // Row 15 (brightest): startmap 0, level clamps to 0.
        assert_eq!(doom.render.zlight[15][0], 0);
        assert_eq!(doom.render.zlight[0][127], 31 * 256);
        // Far distance is darker (larger offset) than near.
        assert!(doom.render.zlight[0][127] > doom.render.zlight[0][0]);
        // scalelight: row 0, j = 0 -> level 60 clamps to
        // 31; row 8 (startmap 28) falls from 28 at j = 0
        // to 28 - 47/2 = 5 at j = 47.
        assert_eq!(doom.render.scalelight[0][0], 31 * 256);
        assert_eq!(doom.render.scalelight[8][0], 28 * 256);
        assert_eq!(doom.render.scalelight[8][47], 5 * 256);
        assert_eq!(doom.render.scalelight[15][0], 0);
        // scalelightfixed starts at the full-bright table.
        assert_eq!(doom.render.scalelightfixed[0], 0);
        assert_eq!(doom.render.scalelightfixed[47], 0);
    }

    #[test]
    fn execute_set_view_size_sets_320x168_view() {
        let mut render = Render::new();
        execute_set_view_size(&mut render, 10, 0);
        assert_eq!(render.scaledviewwidth, 320);
        assert_eq!(render.viewwidth, 320);
        assert_eq!(render.viewheight, 168);
        assert_eq!(render.centerx, 160);
        assert_eq!(render.centery, 84);
        assert_eq!(render.centerxfrac, 160 << FRACBITS);
        assert_eq!(render.centeryfrac, 84 << FRACBITS);
        assert_eq!(render.projection, 160 << FRACBITS);
        assert_eq!(render.detailshift, 0);
        assert_eq!(render.pspritescale, FRACUNIT);
        assert_eq!(render.pspriteiscale, FRACUNIT);
        assert_eq!(render.viewwindowx, 0);
        assert_eq!(render.viewwindowy, 0);
        assert_eq!(render.screenheightarray[0], 168);
        assert_eq!(render.screenheightarray[319], 168);
        // The view tables are filled: clipangle is the
        // xtoviewangle of column 0, and the mapping is
        // symmetric (column 160 maps to angle 0).
        assert_eq!(render.clipangle, render.xtoviewangle[0]);
        assert_eq!(render.xtoviewangle[160], 0);
        assert!(render.clipangle > 0);
        // yslope / distscale are positive (finite).
        assert!(render.yslope[0] > 0);
        assert!(render.yslope[167] > 0);
        assert!(render.distscale[0] > 0);
        assert!(render.distscale[160] > 0);
    }

    #[test]
    fn init_render_sets_up_the_whole_renderer() {
        let mut doom = load_doom();
        init_render(&mut doom);
        assert_eq!(doom.render.viewwidth, 320);
        assert_eq!(doom.render.viewheight, 168);
        assert_eq!(doom.render.centery, 84);
        assert_eq!(doom.render.skytexturemid, 100 * FRACUNIT);
        assert_eq!(doom.render.fuzzoffset[0], 320);
        // Translation tables: green ramp maps to gray.
        assert_eq!(doom.render.translations[0][0x70], 0x60);
        assert_eq!(doom.render.translations[2][0x7f], 0x2f);
        // Textures and sprites are loaded.
        assert!(doom.rdata.textures.len() > 0);
        assert_eq!(doom.rdata.numsprites, 138);
        // Light tables are filled.
        assert_eq!(doom.render.zlight[0][0], 0);
        assert_eq!(doom.render.zlight[0][127], 31 * 256);
        assert_eq!(doom.render.scalelight[0][0], 31 * 256);
    }

    #[test]
    fn setup_frame_reads_the_console_player() {
        let mut doom = load_doom();
        init_render(&mut doom);
        setup_level(&mut doom, 1, 1, 1, Skill::MEDIUM);
        // The spawned player's view height, as play sets it.
        let mo = doom.game.players[0].mo.expect("player spawned");
        doom.game.players[0].viewz = doom.level.mobjs[mo].z + 41 * FRACUNIT;
        doom.game.display_player = 0;
        setup_frame(&mut doom);
        assert_eq!(doom.render.viewplayer, 0);
        assert_eq!(doom.render.viewx, doom.level.mobjs[mo].x);
        assert_eq!(doom.render.viewy, doom.level.mobjs[mo].y);
        assert_eq!(doom.render.viewz, doom.level.mobjs[mo].z + 41 * FRACUNIT);
        assert_eq!(doom.render.viewangle, doom.level.mobjs[mo].angle);
        assert_eq!(doom.render.viewsin, fine_sine(doom.render.viewangle));
        assert_eq!(doom.render.viewcos, fine_cosine(doom.render.viewangle));
        // No fixed colormap without invulnerability.
        assert!(doom.render.fixedcolormap.is_none());
        // Invulnerability sets the fixed colormap (offset
        // 1*256) and fills scalelightfixed with it.
        doom.game.players[0].fixedcolormap = 1;
        setup_frame(&mut doom);
        assert_eq!(doom.render.fixedcolormap, Some(256));
        assert_eq!(doom.render.scalelightfixed[0], 256);
        assert_eq!(doom.render.scalelightfixed[47], 256);
    }

    #[test]
    fn render_player_view_e1m1_is_nonblack_and_deterministic() {
        let mut doom = load_doom();
        init_render(&mut doom);
        setup_level(&mut doom, 1, 1, 1, Skill::MEDIUM);
        let mo = doom.game.players[0].mo.expect("player spawned");
        doom.game.players[0].viewz = doom.level.mobjs[mo].z + 41 * FRACUNIT;
        doom.game.display_player = 0;
        // Sky must be set for the ceiling to draw (the
        // level-load path sets it; do it here as it does).
        let sky: [u8; 8] = [b'F', b'_', b'S', b'K', b'Y', b'1', 0, 0];
        doom.render.skyflatnum =
            crate::r_data::flat_num_for_name(&doom.rdata, &doom.wad, &sky);
        doom.render.skytexture =
            crate::r_data::texture_num_for_name(&doom.rdata, &{
                let mut n = [0u8; 8];
                n[0] = b'S';
                n[1] = b'K';
                n[2] = b'Y';
                n[3] = b'1';
                n
            });
        let mut frames: Vec<Vec<u8>> = Vec::new();
        let mut pass = 0;
        while pass < 2 {
            doom.video.clear(0);
            render_player_view(&mut doom);
            frames.push(doom.video.frame.clone());
            pass = pass + 1;
        }
        assert_eq!(frames[0], frames[1]);
        // The frame is not black: walls, floor and ceiling
        // all draw in the start room.
        let mut nonzero = 0usize;
        let mut i: usize = 0;
        while i < 64000 {
            if frames[0][i] != 0 {
                nonzero = nonzero + 1;
            }
            i = i + 1;
        }
        assert!(nonzero > 10000, "E1M1 frame is mostly black: {}", nonzero);
        // The view rows (0..167) draw; the status-bar rows
        // stay clear (the renderer never touches them).
        let mut view_drawn = false;
        let mut y: usize = 0;
        while y < 168 {
            if frames[0][y * 320 + 160] != 0 {
                view_drawn = true;
            }
            y = y + 1;
        }
        assert!(view_drawn);
        let mut sbar_clear = true;
        let mut y: usize = 168;
        while y < 200 {
            let mut x: usize = 0;
            while x < 320 {
                if frames[0][y * 320 + x] != 0 {
                    sbar_clear = false;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(sbar_clear);
    }
