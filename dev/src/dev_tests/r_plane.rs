    use super::*;
    use crate::doom::Doom;
    use crate::fixed::FRACBITS;
    use crate::r_data::init_data;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    // A render state with a usable plane mapper: unit
    // slopes/scales so distance == planeheight and the
    // span math is easy to follow.
    fn plane_render() -> Render {
        let mut render = Render::new();
        render.viewwidth = 320;
        render.viewheight = 168;
        render.viewx = 0;
        render.viewy = 0;
        render.viewz = 0;
        render.viewangle = 0;
        render.centerx = 160;
        render.centery = 84;
        render.centerxfrac = 160 << FRACBITS;
        render.centeryfrac = 84 << FRACBITS;
        render.projection = 160 << FRACBITS;
        // Not the sky flat: picnum 0 planes are regular
        // flats in the plane tests (skyflatnum is set
        // explicitly where a sky plane is wanted).
        render.skyflatnum = -1;
        let mut y: usize = 0;
        while y < 200 {
            render.yslope[y] = 1 << FRACBITS;
            y = y + 1;
        }
        let mut x: usize = 0;
        while x < 320 {
            render.distscale[x] = 1 << FRACBITS;
            x = x + 1;
        }
        render
    }

    #[test]
    fn clear_planes_resets_clips_and_cache() {
        let mut render = plane_render();
        render.floorclip[0] = 0;
        render.ceilingclip[0] = 5;
        render.num_visplanes = 2;
        render.cachedheight[10] = 123;
        render.lastopening = 7;
        clear_planes(&mut render);
        assert_eq!(render.num_visplanes, 0);
        assert_eq!(render.floorclip[0], 168);
        assert_eq!(render.ceilingclip[0], -1);
        assert_eq!(render.floorclip[319], 168);
        assert_eq!(render.ceilingclip[319], -1);
        assert_eq!(render.cachedheight[10], 0);
        assert_eq!(render.lastopening, 0);
        assert!(render.floorplane.is_none());
        assert!(render.ceilingplane.is_none());
        // basexscale from angle -90deg: cos(-90) is ~0, so
        // basexscale is ~0 and baseyscale is ~FRACUNIT
        // (centre 160). The exact table values are checked
        // by the mapping test below, not here.
        assert_eq!(render.basexscale, 0);
    }

    #[test]
    fn find_plane_creates_and_reuses() {
        let mut render = plane_render();
        render.skyflatnum = 99;
        clear_planes(&mut render);
        let a = find_plane(&mut render, 64 << FRACBITS, 5, 160);
        assert_eq!(render.num_visplanes, 1);
        assert_eq!(render.visplanes[a].minx, 320);
        assert_eq!(render.visplanes[a].maxx, -1);
        assert_eq!(render.visplanes[a].top[0], crate::r_defs::VISPLANE_EMPTY);
        assert_eq!(render.visplanes[a].top[319], crate::r_defs::VISPLANE_EMPTY);
        // Same key reuses the plane.
        let b = find_plane(&mut render, 64 << FRACBITS, 5, 160);
        assert_eq!(a, b);
        assert_eq!(render.num_visplanes, 1);
        // A different lightlevel is a different plane.
        let c = find_plane(&mut render, 64 << FRACBITS, 5, 144);
        assert_ne!(c, a);
        assert_eq!(render.num_visplanes, 2);
        // A different height is a different plane.
        let d = find_plane(&mut render, 0, 5, 160);
        assert_ne!(d, a);
        assert_eq!(render.num_visplanes, 3);
    }

    #[test]
    fn find_plane_maps_all_skies_together() {
        let mut render = plane_render();
        render.skyflatnum = 7;
        clear_planes(&mut render);
        let a = find_plane(&mut render, 100 << FRACBITS, 7, 200);
        assert_eq!(render.visplanes[a].height, 0);
        assert_eq!(render.visplanes[a].lightlevel, 0);
        // A different height / lightlevel with the same
        // sky picnum finds the same plane.
        let b = find_plane(&mut render, 0, 7, 0);
        assert_eq!(a, b);
        assert_eq!(render.num_visplanes, 1);
    }

    #[test]
    fn check_plane_extends_then_splits() {
        let mut render = plane_render();
        clear_planes(&mut render);
        let p = find_plane(&mut render, 0, 3, 160);
        // No covered columns: extending works.
        let q = check_plane(&mut render, p, 10, 20);
        assert_eq!(q, p);
        assert_eq!(render.visplanes[p].minx, 10);
        assert_eq!(render.visplanes[p].maxx, 20);
        // Extending further on the right still works.
        let q2 = check_plane(&mut render, p, 21, 30);
        assert_eq!(q2, p);
        assert_eq!(render.visplanes[p].maxx, 30);
        // Cover a column, then an overlapping range splits
        // off a new plane.
        render.visplanes[p].top[15] = 100;
        let r = check_plane(&mut render, p, 12, 18);
        assert_ne!(r, p);
        assert_eq!(render.num_visplanes, 2);
        assert_eq!(render.visplanes[r].minx, 12);
        assert_eq!(render.visplanes[r].maxx, 18);
        assert_eq!(render.visplanes[r].height, 0);
        assert_eq!(render.visplanes[r].picnum, 3);
        assert_eq!(render.visplanes[r].lightlevel, 160);
        assert_eq!(render.visplanes[r].top[15], crate::r_defs::VISPLANE_EMPTY);
        // The original plane is unchanged by the split.
        assert_eq!(render.visplanes[p].minx, 10);
        assert_eq!(render.visplanes[p].maxx, 30);
        // Bad index / empty range return the given plane.
        assert_eq!(check_plane(&mut render, 99, 0, 5), 99);
        assert_eq!(check_plane(&mut render, p, 5, 4), p);
    }

    #[test]
    fn draw_planes_draws_flat_and_is_deterministic() {
        let mut doom = load_doom();
        init_data(&mut doom);
        *doom.render = plane_render();
        // Real call order: clear first (sets the base
        // scales), then find the plane.
        clear_planes(&mut doom.render);
        // FLOOR7_2 is a real flat (flat 0 is the F1_START
        // marker lump, size 0, so picnum 0 would draw
        // nothing — use the resolved number).
        let floor72: [u8; 8] = [b'F', b'L', b'O', b'O', b'R', b'7', b'_', b'2'];
        let flatnum = crate::r_data::flat_num_for_name(&doom.rdata, &doom.wad, &floor72);
        assert!(flatnum >= 0);
        let p = find_plane(&mut doom.render, 64 << FRACBITS, flatnum, 160);
        doom.render.visplanes[p].minx = 0;
        doom.render.visplanes[p].maxx = 10;
        let mut x: usize = 0;
        while x <= 10 {
            doom.render.visplanes[p].top[x] = 100;
            doom.render.visplanes[p].bottom[x] = 110;
            x = x + 1;
        }
        // Two runs on fresh videos must be byte-identical.
        let mut frames: Vec<Vec<u8>> = Vec::new();
        let mut pass = 0;
        while pass < 2 {
            let mut video = Video::new();
            video.load_colormap(&doom.wad);
            // draw_planes takes &mut Doom, so run it
            // against a scratch Doom sharing the same
            // render state via a fresh video swap: the
            // video is restored after each pass.
            let saved = doom.video.frame.clone();
            doom.video = video;
            draw_planes(&mut doom);
            frames.push(doom.video.frame.clone());
            doom.video.frame = saved;
            pass = pass + 1;
        }
        assert_eq!(frames[0], frames[1]);
        // The span rows were drawn.
        let mut drawn = false;
        let mut y: usize = 100;
        while y <= 110 {
            let mut x: usize = 0;
            while x <= 10 {
                if frames[0][y * 320 + x] != 0 {
                    drawn = true;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(drawn);
        // Rows outside the span stay blank.
        assert_eq!(frames[0][99 * 320 + 5], 0);
        assert_eq!(frames[0][111 * 320 + 5], 0);
        assert_eq!(frames[0][105 * 320 + 11], 0);
        // planeheight / light row were set as C sets them.
        assert_eq!(doom.render.planeheight, 64 << FRACBITS);
        assert_eq!(doom.render.planezlight_light, 10);
    }

    #[test]
    fn draw_planes_skips_empty_and_unresolved() {
        let mut doom = load_doom();
        init_data(&mut doom);
        *doom.render = plane_render();
        // Empty plane (minx > maxx) draws nothing.
        let p = find_plane(&mut doom.render, 64 << FRACBITS, 0, 160);
        assert!(doom.render.visplanes[p].minx > doom.render.visplanes[p].maxx);
        let mut video = Video::new();
        video.load_colormap(&doom.wad);
        let saved = doom.video.frame;
        doom.video = video;
        draw_planes(&mut doom);
        assert_eq!(doom.video.frame, saved);
        // Unresolvable flat number draws nothing.
        let q = find_plane(&mut doom.render, 64 << FRACBITS, 9999, 160);
        doom.render.visplanes[q].minx = 0;
        doom.render.visplanes[q].maxx = 5;
        draw_planes(&mut doom);
        assert_eq!(doom.video.frame, saved);
        doom.video.frame = saved;
    }
