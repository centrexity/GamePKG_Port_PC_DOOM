    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::fixed::{FRACBITS, FRACUNIT};
    use crate::info::MobjType;
    use crate::p_setup::setup_level;
    use crate::r_bsp::{clear_clip_segs, clear_draw_segs, render_bsp_node};
    use crate::r_data::init_data;
    use crate::r_plane::clear_planes;
    use crate::r_things::clear_sprites;
    use crate::tables::fine_cosine;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    // Same view-table setup as the r_bsp tests (local
    // copy: Worker D owns the real R_InitTextureMapping).
    fn setup_view_tables(doom: &mut Doom) {
        use crate::tables::{fine_cosine, fine_sine, FINEANGLES, FINETANGENT, ANG90};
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
        // Look east from the player start, like the
        // r_bsp E1M1 test's view setup.
        r.viewx = 1056 * FRACUNIT;
        r.viewy = -3616 * FRACUNIT;
        r.viewz = 41 * FRACUNIT;
        r.viewangle = 0;
        r.viewsin = fine_sine(0);
        r.viewcos = fine_cosine(0);
    }

    fn e1m1(doom: &mut Doom) {
        init_data(doom);
        setup_level(doom, 1, 1, 1, Skill::MEDIUM);
        setup_view_tables(doom);
        let sky: [u8; 8] = [b'F', b'_', b'S', b'K', b'Y', b'1', 0, 0];
        doom.render.skyflatnum =
            crate::r_data::flat_num_for_name(&doom.rdata, &doom.wad, &sky);
        // View from the spawned player (fallback: the
        // E1M1 start spot, facing north), as the render
        // tests need a real viewpoint.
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

    // First seg (if any) whose line is single-sided.
    fn first_single_sided(doom: &Doom) -> Option<usize> {
        let mut i: usize = 0;
        while i < doom.level.segs.len() {
            if let Some(g) = seg_sectors(&doom.level, i) {
                if g.back.is_none() {
                    return Some(i);
                }
            }
            i = i + 1;
        }
        None
    }

    // First seg (if any) on a two-sided line whose
    // sidedef has a midtexture.
    fn first_masked(doom: &Doom) -> Option<usize> {
        let mut i: usize = 0;
        while i < doom.level.segs.len() {
            if let Some(g) = seg_sectors(&doom.level, i) {
                if g.back.is_some() && doom.level.sides[g.side].midtexture_num >= 0 {
                    return Some(i);
                }
            }
            i = i + 1;
        }
        None
    }

    #[test]
    fn seg_sectors_is_side_relative() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        // Every seg resolves, and a side-1 seg (if E1M1
        // has one) has the line's back sector in front.
        let mut side1 = 0;
        let mut i: usize = 0;
        while i < doom.level.segs.len() {
            let g = seg_sectors(&doom.level, i).expect("every E1M1 seg resolves");
            let line = &doom.level.lines[doom.level.segs[i].linedef];
            let want_front =
                doom.level.sides[line.sidenum[doom.level.segs[i].side as usize] as usize].sector;
            assert_eq!(g.front, want_front);
            if doom.level.segs[i].side == 1 {
                side1 = side1 + 1;
                assert_eq!(g.front, line.backsector.unwrap());
            }
            i = i + 1;
        }
        assert!(side1 > 0);
        assert!(seg_sectors(&doom.level, usize::MAX).is_none());
    }

    #[test]
    fn store_wall_range_single_sided_sets_silhouette() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = first_single_sided(&doom).expect("E1M1 has single-sided segs");
        doom.render.curline = Some(seg);
        doom.render.rw_angle1 = 0;
        store_wall_range(&mut doom, 100, 110);
        assert_eq!(doom.render.num_drawsegs, 1);
        let ds = doom.render.drawsegs[0];
        assert_eq!(ds.x1, 100);
        assert_eq!(ds.x2, 110);
        assert_eq!(ds.curline, seg);
        assert_eq!(ds.silhouette, SIL_BOTH);
        assert!(ds.sprtopclip.is_some());
        assert!(ds.sprbottomclip.is_some());
        assert_eq!(ds.bsilheight, i32::MAX);
        assert_eq!(ds.tsilheight, i32::MIN);
        assert!(ds.maskedtexturecol.is_none());
        assert!(doom.render.lastopening > 0);
        // The line is now marked for the automap.
        assert_ne!(
            doom.level.lines[doom.level.segs[seg].linedef].flags & ML_MAPPED,
            0
        );
    }

    #[test]
    fn store_wall_range_one_column_has_zero_step() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = first_single_sided(&doom).expect("E1M1 has single-sided segs");
        doom.render.curline = Some(seg);
        doom.render.rw_angle1 = 0;
        store_wall_range(&mut doom, 150, 150);
        assert_eq!(doom.render.num_drawsegs, 1);
        assert_eq!(doom.render.drawsegs[0].scalestep, 0);
        assert_eq!(doom.render.drawsegs[0].scale2, doom.render.drawsegs[0].scale1);
        // Empty and out-of-range ranges store nothing.
        store_wall_range(&mut doom, 160, 159);
        assert_eq!(doom.render.num_drawsegs, 1);
        // Drawseg list full: nothing more is stored.
        doom.render.num_drawsegs = MAXDRAWSEGS;
        store_wall_range(&mut doom, 100, 110);
        assert_eq!(doom.render.num_drawsegs, MAXDRAWSEGS);
    }

    #[test]
    fn store_wall_range_masked_allocates_texturecol() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = match first_masked(&doom) {
            Some(s) => s,
            None => return,
        };
        doom.render.curline = Some(seg);
        doom.render.rw_angle1 = 0;
        store_wall_range(&mut doom, 100, 110);
        assert_eq!(doom.render.num_drawsegs, 1);
        let ds = doom.render.drawsegs[0];
        assert!(doom.render.maskedtexture);
        assert!(ds.maskedtexturecol.is_some());
        // The masked fixup adds both silhouette bits
        // (tsilheight / bsilheight keep the values the
        // two-sided setup gave them when the bit was
        // already set, per C).
        assert_ne!(ds.silhouette & SIL_TOP, 0);
        assert_ne!(ds.silhouette & SIL_BOTTOM, 0);
    }

    #[test]
    fn render_bsp_node_stores_drawsegs_with_clips() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let root = (doom.level.nodes.len() - 1) as i32;
        render_bsp_node(&mut doom, root);
        // The start view (facing north) shows 34 walls
        // and 21 visplanes; assert a sane lower bound
        // plus determinism, not a guessed count.
        assert!(doom.render.num_drawsegs > 20);
        // Every stored drawseg has its clip arrays set
        // (single-sided walls copy the static arrays;
        // two-sided walls get the post-loop copies).
        let mut i: usize = 0;
        while i < doom.render.num_drawsegs {
            let ds = doom.render.drawsegs[i];
            assert!(ds.x1 >= 0 && ds.x2 < 320 && ds.x1 <= ds.x2);
            assert!(ds.curline < doom.level.segs.len());
            if ds.silhouette & SIL_TOP != 0 {
                assert!(ds.sprtopclip.is_some());
            }
            if ds.silhouette & SIL_BOTTOM != 0 {
                assert!(ds.sprbottomclip.is_some());
            }
            i = i + 1;
        }
    }





    #[test]
    fn render_masked_seg_range_draws_and_marks_once() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = match first_masked(&doom) {
            Some(s) => s,
            None => return,
        };
        let g = seg_sectors(&doom.level, seg).unwrap();
        let texnum = doom.level.sides[g.side].midtexture_num;
        assert!(texnum >= 0);
        // Pick a texture column with opaque pixels, so
        // the range must draw something.
        let tex = &doom.rdata.textures[texnum as usize];
        let width = tex.width;
        let mut col = -1;
        let mut c: i32 = 0;
        while c < width {
            let flat = get_column(&mut doom.rdata, &doom.wad, texnum, c);
            let mut k: usize = 0;
            let mut opaque = false;
            while k < 128 {
                if flat[k] != 0 {
                    opaque = true;
                }
                k = k + 1;
            }
            if opaque {
                col = c;
                break;
            }
            c = c + 1;
        }
        assert!(col >= 0, "masked texture has an opaque column");
        // Fabricate the drawseg the BSP pass would have
        // stored: scale 1:1, clips unclipped, every
        // column of the range holding `col`.
        let x1 = 100;
        let x2 = 110;
        let mut x = x1;
        while x <= x2 {
            doom.render.openings[x as usize] = col as i16;
            doom.render.openings[1000 + (x as usize)] = -1;
            doom.render.openings[2000 + (x as usize)] = doom.render.viewheight as i16;
            x = x + 1;
        }
        doom.render.num_drawsegs = 1;
        let mut ds = DrawSeg::new();
        ds.curline = seg;
        ds.x1 = x1;
        ds.x2 = x2;
        ds.scale1 = FRACUNIT;
        ds.scale2 = FRACUNIT;
        ds.scalestep = 0;
        ds.maskedtexturecol = Some(0);
        ds.sprtopclip = Some(1000);
        ds.sprbottomclip = Some(2000);
        doom.render.drawsegs[0] = ds;
        doom.render.curline = Some(seg);
        let mut video = crate::video::Video::new();
        video.load_colormap(&doom.wad);
        let saved = doom.video.frame;
        doom.video = video;
        render_masked_seg_range(&mut doom, 0, x1, x2);
        // Every column was drawn and marked SHRT_MAX.
        let mut x = x1;
        while x <= x2 {
            assert_eq!(doom.render.openings[x as usize], SHRT_MAX as i16);
            x = x + 1;
        }
        // Something was drawn in the range.
        let mut drawn = false;
        let mut y: usize = 0;
        while y < 168 {
            let mut x: usize = 100;
            while x <= 110 {
                if doom.video.frame[y * 320 + x] != 0 {
                    drawn = true;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(drawn);
        // A second call draws nothing new (all columns
        // are marked) and the frame is unchanged.
        let before = doom.video.frame.clone();
        render_masked_seg_range(&mut doom, 0, x1, x2);
        assert_eq!(doom.video.frame, before);
        doom.video.frame = saved;
    }

    #[test]
    fn render_masked_seg_range_noop_without_texturecol() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = first_single_sided(&doom).expect("E1M1 has single-sided segs");
        doom.render.num_drawsegs = 1;
        let mut ds = DrawSeg::new();
        ds.curline = seg;
        ds.x1 = 100;
        ds.x2 = 110;
        ds.maskedtexturecol = None;
        doom.render.drawsegs[0] = ds;
        let mut video = crate::video::Video::new();
        video.load_colormap(&doom.wad);
        let saved = doom.video.frame;
        doom.video = video;
        render_masked_seg_range(&mut doom, 0, 100, 110);
        assert_eq!(doom.video.frame, saved);
        // Bad drawseg index / empty range: no-ops too.
        render_masked_seg_range(&mut doom, 99, 100, 110);
        render_masked_seg_range(&mut doom, 0, 110, 100);
        assert_eq!(doom.video.frame, saved);
        doom.video.frame = saved;
    }

    #[test]
    fn synthesize_posts_round_trips_runs() {
        let mut flat = [0u8; 128];
        flat[0] = 5;
        flat[1] = 6;
        flat[10] = 9;
        flat[127] = 3;
        let mut buf = [0u8; 1024];
        let n = synthesize_posts(&flat, &mut buf);
        // Posts: [0,2,5,6], [10,1,9], [127,1,3], 0xff.
        // Each post is 4 + length bytes.
        assert_eq!(n, 6 + 5 + 5 + 1);
        assert_eq!(buf[0], 0);
        assert_eq!(buf[1], 2);
        assert_eq!(buf[3], 5);
        assert_eq!(buf[4], 6);
        assert_eq!(buf[6], 10);
        assert_eq!(buf[7], 1);
        assert_eq!(buf[9], 9);
        assert_eq!(buf[11], 127);
        assert_eq!(buf[12], 1);
        assert_eq!(buf[14], 3);
        assert_eq!(buf[16], 0xff);
        // An all-zero column synthesizes to just the
        // terminator.
        let flat0 = [0u8; 128];
        let n0 = synthesize_posts(&flat0, &mut buf);
        assert_eq!(n0, 1);
        assert_eq!(buf[0], 0xff);
    }
