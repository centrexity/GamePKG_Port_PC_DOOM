    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::fixed::{fixed_div, fixed_mul, FRACBITS, FRACUNIT};
    use crate::info::MobjType;
    use crate::p_mapdata::point_in_subsector;
    use crate::p_setup::setup_level;
    use crate::r_data::{flat_num_for_name, init_data};
    use crate::r_plane::clear_planes;
    use crate::r_things::clear_sprites;
    use crate::tables::{fine_cosine, fine_sine, FINEANGLES, FINETANGENT, ANG45, ANG270};
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    // R_InitTextureMapping (r_main.c), for the tests: fill
    // viewangletox / xtoviewangle / clipangle for a
    // 320-wide view. (Worker D owns the real one; this is
    // the same transcription, kept local to the tests.)
    fn setup_view_tables(doom: &mut Doom) {
        let r = &mut doom.render;
        r.viewwidth = 320;
        r.viewheight = 168;
        r.centerx = 160;
        r.centery = 84;
        r.centerxfrac = 160 << FRACBITS;
        r.centeryfrac = 84 << FRACBITS;
        r.projection = 160 << FRACBITS;
        r.detailshift = 0;
        r.extralight = 0;
        r.viewangleoffset = 0;
        let focallength = fixed_div(
            r.centerxfrac,
            FINETANGENT[FINEANGLES / 4 + (crate::r_defs::FIELDOFVIEW / 2) as usize],
        );
        let mut i: usize = 0;
        while i < FINEANGLES / 2 {
            let t = if FINETANGENT[i] > 2 * FRACUNIT {
                -1
            } else if FINETANGENT[i] < -2 * FRACUNIT {
                321
            } else {
                let mut t = fixed_mul(FINETANGENT[i], focallength);
                t = (r.centerxfrac - t + FRACUNIT - 1) >> FRACBITS;
                if t < -1 {
                    -1
                } else if t > 321 {
                    321
                } else {
                    t
                }
            };
            r.viewangletox[i] = t;
            i = i + 1;
        }
        let mut x: i32 = 0;
        while x <= 320 {
            let mut i: usize = 0;
            while r.viewangletox[i] > x {
                i = i + 1;
            }
            r.xtoviewangle[x as usize] =
                ((i as u32) << ANGLETOFINESHIFT).wrapping_sub(ANG90);
            x = x + 1;
        }
        let mut i: usize = 0;
        while i < FINEANGLES / 2 {
            if r.viewangletox[i] == -1 {
                r.viewangletox[i] = 0;
            } else if r.viewangletox[i] == 321 {
                r.viewangletox[i] = 320;
            }
            i = i + 1;
        }
        r.clipangle = r.xtoviewangle[0];
    }

    // E1M1 loaded, view at the player start (angle from
    // the spawned player mobj), sky flat resolved.
    fn e1m1_view(doom: &mut Doom) {
        init_data(doom);
        setup_level(doom, 1, 1, 1, Skill::MEDIUM);
        setup_view_tables(doom);
        let sky: [u8; 8] = [b'F', b'_', b'S', b'K', b'Y', b'1', 0, 0];
        doom.render.skyflatnum = flat_num_for_name(&doom.rdata, &doom.wad, &sky);
        assert!(doom.render.skyflatnum >= 0);
        let mut px = 1056 * FRACUNIT;
        let mut py = -3616 * FRACUNIT;
        let mut pa = ANG90;
        let mut pz = 0;
        let mut i: usize = 0;
        while i < doom.level.mobjs.len() {
            if doom.level.mobjs[i].mobj_type == MobjType::PLAYER {
                px = doom.level.mobjs[i].x;
                py = doom.level.mobjs[i].y;
                pa = doom.level.mobjs[i].angle;
                pz = doom.level.mobjs[i].z;
            }
            i = i + 1;
        }
        doom.render.viewx = px;
        doom.render.viewy = py;
        doom.render.viewz = pz + 41 * FRACUNIT;
        doom.render.viewangle = pa;
        doom.render.viewsin = fine_sine(pa);
        doom.render.viewcos = fine_cosine(pa);
    }

    fn fresh_frame(doom: &mut Doom) {
        clear_planes(&mut doom.render);
        clear_clip_segs(&mut doom.render);
        clear_draw_segs(&mut doom.render);
        clear_sprites(&mut doom.render);
        doom.level.validcount = doom.level.validcount + 1;
    }

    #[test]
    fn point_to_angle2_cardinals_and_octants() {
        // Same expectations as the p_enemy / p_mobj copies.
        assert_eq!(point_to_angle2(0, 0, FRACUNIT, 0), 0);
        assert_eq!(point_to_angle2(0, 0, 0, FRACUNIT), ANG90 - 1);
        assert_eq!(point_to_angle2(0, 0, -FRACUNIT, 0), ANG180 - 1);
        assert_eq!(point_to_angle2(0, 0, 0, -FRACUNIT), ANG270);
        assert_eq!(point_to_angle2(0, 0, FRACUNIT, FRACUNIT), ANG45 - 1);
        assert_eq!(point_to_angle2(5, 5, 5, 5), 0);
        // The pure copy does not move any view position:
        // it takes the viewpoint as arguments, so two
        // calls with different viewpoints differ.
        assert_eq!(point_to_angle2(5 * FRACUNIT, 0, 6 * FRACUNIT, 0), 0);
        assert_eq!(
            point_to_angle2(5 * FRACUNIT, 0, 5 * FRACUNIT, FRACUNIT),
            ANG90 - 1
        );
    }

    #[test]
    fn point_to_angle_matches_angle2_from_viewpoint() {
        let cases: [(i32, i32, i32, i32); 6] = [
            (0, 0, FRACUNIT, 0),
            (0, 0, 0, FRACUNIT),
            (0, 0, -FRACUNIT, -FRACUNIT),
            (100 * FRACUNIT, -50 * FRACUNIT, 0, 0),
            (-30 * FRACUNIT, 20 * FRACUNIT, 40 * FRACUNIT, -10 * FRACUNIT),
            (7, 7, 7, 7),
        ];
        let mut i: usize = 0;
        while i < cases.len() {
            let (vx, vy, x, y) = cases[i];
            assert_eq!(point_to_angle(vx, vy, x, y), point_to_angle2(vx, vy, x, y));
            i = i + 1;
        }
    }

    #[test]
    fn clear_clip_and_draw_segs() {
        let mut render = Render::new();
        render.viewwidth = 320;
        clear_clip_segs(&mut render);
        assert_eq!(render.num_solidsegs, 2);
        assert_eq!(render.solidsegs[0].first, -0x7fffffff);
        assert_eq!(render.solidsegs[0].last, -1);
        assert_eq!(render.solidsegs[1].first, 320);
        assert_eq!(render.solidsegs[1].last, 0x7fffffff);
        render.num_drawsegs = 5;
        clear_draw_segs(&mut render);
        assert_eq!(render.num_drawsegs, 0);
        // Unset viewwidth falls back to the full screen.
        let mut render2 = Render::new();
        clear_clip_segs(&mut render2);
        assert_eq!(render2.solidsegs[1].first, 320);
    }

    #[test]
    fn clip_wall_segment_solid_records_and_merges() {
        let mut doom = load_doom();
        e1m1_view(&mut doom);
        fresh_frame(&mut doom);
        // Any real seg works as the stored wall: seg 0.
        doom.render.curline = Some(0);
        clip_wall_segment(&mut doom, 10, 50, true);
        assert_eq!(doom.render.num_drawsegs, 1);
        assert_eq!(doom.render.num_solidsegs, 3);
        // solidsegs[0] is the leading sentinel
        // (-0x7fffffff, -1); the range lands at [1].
        assert_eq!(doom.render.solidsegs[1].first, 10);
        assert_eq!(doom.render.solidsegs[1].last, 50);
        // Overlapping solid range: only [51, 80] is drawn,
        // and the ranges merge to [10, 80].
        clip_wall_segment(&mut doom, 40, 80, true);
        assert_eq!(doom.render.num_drawsegs, 2);
        assert_eq!(doom.render.num_solidsegs, 3);
        assert_eq!(doom.render.solidsegs[1].first, 10);
        assert_eq!(doom.render.solidsegs[1].last, 80);
        // Fully covered: nothing more is stored.
        clip_wall_segment(&mut doom, 20, 30, true);
        assert_eq!(doom.render.num_drawsegs, 2);
        assert_eq!(doom.render.num_solidsegs, 3);
        // A disjoint solid range inserts a second post.
        clip_wall_segment(&mut doom, 200, 220, true);
        assert_eq!(doom.render.num_drawsegs, 3);
        assert_eq!(doom.render.num_solidsegs, 4);
        assert_eq!(doom.render.solidsegs[2].first, 200);
        assert_eq!(doom.render.solidsegs[2].last, 220);
        // A range bridging both posts merges them into one.
        clip_wall_segment(&mut doom, 70, 210, true);
        assert_eq!(doom.render.num_drawsegs, 4);
        assert_eq!(doom.render.num_solidsegs, 3);
        assert_eq!(doom.render.solidsegs[1].first, 10);
        assert_eq!(doom.render.solidsegs[1].last, 220);
        // Empty range: no-op.
        clip_wall_segment(&mut doom, 50, 40, true);
        assert_eq!(doom.render.num_drawsegs, 4);
    }

    #[test]
    fn clip_wall_segment_pass_does_not_record() {
        let mut doom = load_doom();
        e1m1_view(&mut doom);
        fresh_frame(&mut doom);
        doom.render.curline = Some(0);
        clip_wall_segment(&mut doom, 100, 120, false);
        assert_eq!(doom.render.num_drawsegs, 1);
        assert_eq!(doom.render.num_solidsegs, 2);
        // A second pass over the same columns draws again:
        // pass walls never occlude.
        clip_wall_segment(&mut doom, 110, 130, false);
        assert_eq!(doom.render.num_drawsegs, 2);
        assert_eq!(doom.render.num_solidsegs, 2);
        // But a solid wall behind it is still clipped by
        // the solid list, not by the pass wall.
        clip_wall_segment(&mut doom, 100, 130, true);
        assert_eq!(doom.render.num_drawsegs, 3);
        assert_eq!(doom.render.solidsegs[1].first, 100);
        assert_eq!(doom.render.solidsegs[1].last, 130);
    }





    #[test]
    fn render_bsp_node_visits_player_subsector() {
        let mut doom = load_doom();
        e1m1_view(&mut doom);
        fresh_frame(&mut doom);
        let ss = point_in_subsector(&doom.level, doom.render.viewx, doom.render.viewy);
        render_bsp_node(&mut doom, (NF_SUBSECTOR | (ss as u16)) as i32);
        // The player's own subsector has no wall in the
        // start frustum (its 5 segs are behind or outside
        // it, correctly culled), but its floor plane is
        // still found before the seg walk.
        assert!(doom.render.num_visplanes > 0);
        // -1 renders subsector 0 without panicking.
        fresh_frame(&mut doom);
        render_bsp_node(&mut doom, -1);
    }

    #[test]
    fn render_bsp_node_e1m1_draws_and_is_deterministic() {
        let mut doom = load_doom();
        e1m1_view(&mut doom);
        let root = (doom.level.nodes.len() - 1) as i32;
        assert!(root >= 0);
        let mut frames: Vec<Vec<u8>> = Vec::new();
        let mut counts: [usize; 2] = [0; 2];
        let mut pass = 0;
        while pass < 2 {
            fresh_frame(&mut doom);
            let mut video = crate::video::Video::new();
            video.load_colormap(&doom.wad);
            let saved = doom.video.frame.clone();
            doom.video = video;
            render_bsp_node(&mut doom, root);
            counts[pass] = doom.render.num_drawsegs;
            frames.push(doom.video.frame.clone());
            doom.video.frame = saved;
            pass = pass + 1;
        }
        assert_eq!(counts[0], counts[1]);
        assert!(counts[0] > 20);
        assert_eq!(frames[0], frames[1]);
        // Something was actually drawn (walls, not black).
        let mut drawn = false;
        let mut i: usize = 0;
        while i < 64000 {
            if frames[0][i] != 0 {
                drawn = true;
            }
            i = i + 1;
        }
        assert!(drawn);
    }
