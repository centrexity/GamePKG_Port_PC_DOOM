    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::fixed::FRACUNIT;
    use crate::info::MobjType;
    use crate::p_mapdata::{Level, Line, Sector, Side, SlopeType};
    use crate::p_mobj::Mobj;
    use crate::p_setup::setup_level;
    use crate::p_tick::Thinker;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    fn new_sector(floorheight: i32, ceilingheight: i32, special: i32, tag: i32) -> Sector {
        Sector {
            floorheight: floorheight,
            ceilingheight: ceilingheight,
            floorpic: [0u8; 8],
            ceilingpic: [0u8; 8],
            floorpic_num: -1,
            ceilingpic_num: -1,
            lightlevel: 160,
            special: special,
            tag: tag,
            soundtraversed: 0,
            soundtarget: None,
            blockbox: [0; 4],
            validcount: 0,
            thinglist: Vec::new(),
            specialdata: None,
            lines: Vec::new(),
        }
    }

    fn new_side(sector: usize) -> Side {
        Side {
            textureoffset: 0,
            rowoffset: 0,
            toptexture: [0u8; 8],
            bottomtexture: [0u8; 8],
            midtexture: [0u8; 8],
            toptexture_num: -1,
            bottomtexture_num: -1,
            midtexture_num: -1,
            sector: sector,
        }
    }

    fn new_line(special: i32, tag: i32, frontsector: usize, backsector: Option<usize>) -> Line {
        Line {
            v1: 0,
            v2: 0,
            dx: 0,
            dy: 0,
            flags: ML_TWOSIDED,
            special: special,
            tag: tag,
            sidenum: [0, 1],
            bbox: [0; 4],
            slopetype: SlopeType::HORIZONTAL,
            frontsector: frontsector,
            backsector: backsector,
            validcount: 0,
        }
    }

    // One door sector (0, closed: ceiling at floor level) beside
    // a room sector (1, 128 units high), joined by a two-sided
    // manual door line (special 1), plus a player mobj.
    fn door_doom() -> Option<Doom> {
        let mut doom = real_doom()?;
        let mut level = Level::new();
        let mut sec0 = new_sector(0, 0, 0, 0);
        sec0.lines.push(0);
        let mut sec1 = new_sector(0, 128 * FRACUNIT, 0, 0);
        sec1.lines.push(0);
        level.sectors.push(sec0);
        level.sectors.push(sec1);
        level.sides.push(new_side(1));
        level.sides.push(new_side(0));
        level.lines.push(new_line(1, 0, 1, Some(0)));
        let mut player = Mobj::new();
        player.mobj_type = MobjType::PLAYER;
        player.player = Some(0);
        player.floorz = 0;
        player.ceilingz = 128 * FRACUNIT;
        player.height = 56 * FRACUNIT;
        player.radius = 16 * FRACUNIT;
        level.mobjs.push(player);
        doom.level = level;
        Some(doom)
    }

    // Run one tic of the door thinker, mimicking the P_Ticker
    // protocol (take out, call, restore unless finished).
    // Returns false when the thinker is gone.
    fn step_door(doom: &mut Doom) -> bool {
        let th = match doom.level.sectors[0].specialdata {
            Some(t) => t,
            None => return false,
        };
        let thinker = std::mem::replace(&mut doom.level.thinkers[th], Thinker::DEAD);
        match thinker {
            Thinker::Door(d) => {
                if let Some(d2) = think_door(doom, d) {
                    doom.level.thinkers[th] = Thinker::Door(d2);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    #[test]
    fn door_opens_waits_and_closes() {
        let mut doom = match door_doom() {
            Some(d) => d,
            None => return,
        };
        use_special_line(&mut doom, 0, 0, 0);
        assert_eq!(doom.level.thinkers.len(), 1);
        assert_eq!(doom.level.sectors[0].specialdata, Some(0));
        // Top height is the lowest surrounding ceiling minus 4.
        assert_eq!(doom.level.sectors[0].ceilingheight, 0);
        let mut tics: i32 = 0;
        while doom.level.sectors[0].specialdata.is_some() && tics < 400 {
            step_door(&mut doom);
            tics += 1;
            if tics == 10 {
                // 2 units/tic for 10 tics.
                assert_eq!(doom.level.sectors[0].ceilingheight, 20 * FRACUNIT);
            }
            if tics == 63 {
                assert_eq!(doom.level.sectors[0].ceilingheight, 124 * FRACUNIT);
            }
        }
        assert!(tics < 400);
        // Back to closed, thinker gone, link cleared.
        assert_eq!(doom.level.sectors[0].ceilingheight, 0);
        assert_eq!(doom.level.sectors[0].specialdata, None);
    }

    #[test]
    fn change_switch_texture_swaps_and_back() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mut level = Level::new();
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 0, 0));
        let mut side = new_side(0);
        side.midtexture = *b"SW1BRCOM";
        level.sides.push(side);
        let mut line = new_line(7, 0, 0, None);
        line.sidenum = [0, -1];
        level.lines.push(line);
        doom.level = level;

        // Button (use_again): swaps, does not clear the special.
        change_switch_texture(&mut doom, 0, true);
        assert_eq!(doom.level.sides[0].midtexture, *b"SW2BRCOM");
        assert_eq!(doom.level.lines[0].special, 7);
        // Swapping again swaps back (the pair is symmetric).
        change_switch_texture(&mut doom, 0, true);
        assert_eq!(doom.level.sides[0].midtexture, *b"SW1BRCOM");
        // Switch (not use_again): swaps and clears the special.
        change_switch_texture(&mut doom, 0, false);
        assert_eq!(doom.level.sides[0].midtexture, *b"SW2BRCOM");
        assert_eq!(doom.level.lines[0].special, 0);
        // A non-switch texture is untouched.
        doom.level.sides[0].midtexture = *b"DOOR3\0\0\0";
        change_switch_texture(&mut doom, 0, true);
        assert_eq!(doom.level.sides[0].midtexture, *b"DOOR3\0\0\0");
    }

    #[test]
    fn button_reverts_after_35_tics() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mut level = Level::new();
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 0, 0));
        let mut side = new_side(0);
        side.midtexture = *b"SW1BRCOM";
        level.sides.push(side);
        let mut line = new_line(7, 0, 0, None);
        line.sidenum = [0, -1];
        level.lines.push(line);
        doom.level = level;

        // Press the button: swaps, starts a 35-tic timer,
        // and stores the original texture.
        change_switch_texture(&mut doom, 0, true);
        assert_eq!(doom.level.sides[0].midtexture, *b"SW2BRCOM");
        assert_eq!(doom.level.buttons[0].btimer, BUTTONTIME);
        assert_eq!(doom.level.buttons[0].btexture, *b"SW1BRCOM");
        // 34 tics: still swapped.
        let mut t = 0;
        while t < BUTTONTIME - 1 {
            update_specials(&mut doom);
            t = t + 1;
        }
        assert_eq!(doom.level.sides[0].midtexture, *b"SW2BRCOM");
        assert_eq!(doom.level.buttons[0].btimer, 1);
        // The 35th tic restores the original texture and
        // clears the slot.
        update_specials(&mut doom);
        assert_eq!(doom.level.sides[0].midtexture, *b"SW1BRCOM");
        assert_eq!(doom.level.buttons[0].btimer, 0);
    }

    #[test]
    fn button_press_while_live_does_not_restart() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mut level = Level::new();
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 0, 0));
        let mut side = new_side(0);
        side.midtexture = *b"SW1BRCOM";
        level.sides.push(side);
        let mut line = new_line(7, 0, 0, None);
        line.sidenum = [0, -1];
        level.lines.push(line);
        doom.level = level;

        change_switch_texture(&mut doom, 0, true);
        // A second press swaps the texture back (the pair
        // is symmetric) but does not add a second button
        // and does not restart the first timer
        // (P_StartButton returns early for a live line).
        change_switch_texture(&mut doom, 0, true);
        let mut live = 0;
        let mut i = 0;
        while i < MAXBUTTONS {
            if doom.level.buttons[i].btimer != 0 {
                live = live + 1;
            }
            i = i + 1;
        }
        assert_eq!(live, 1);
        assert_eq!(doom.level.buttons[0].btimer, BUTTONTIME);
        assert_eq!(doom.level.buttons[0].btexture, *b"SW1BRCOM");
    }

    #[test]
    fn free_button_slot_none_when_full() {
        // The full-list decision behind P_StartButton's
        // I_Error (p_switch.c: no button slots left).
        // Sixteen distinct lines fill all 16 slots; the
        // 17th press would abort (crate::doom::i_error),
        // which cannot be exercised in-process — cargo
        // test --release builds with panic=abort, so a
        // test that pressed a 17th button would abort the
        // whole test binary. The decision itself is pinned
        // here instead.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mut level = Level::new();
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 0, 0));
        let mut side = new_side(0);
        side.midtexture = *b"SW1BRCOM";
        level.sides.push(side);
        let mut l = 0;
        while l < MAXBUTTONS {
            let mut line = new_line(7, 0, 0, None);
            line.sidenum = [0, -1];
            level.lines.push(line);
            l = l + 1;
        }
        doom.level = level;

        assert_eq!(free_button_slot(&doom), Some(0));
        let mut l = 0;
        while l < MAXBUTTONS {
            start_button(&mut doom, l, 0, *b"SW1BRCOM");
            l = l + 1;
        }
        assert_eq!(free_button_slot(&doom), None);
        // Freeing one slot makes it the next free slot.
        doom.level.buttons[3].btimer = 0;
        assert_eq!(free_button_slot(&doom), Some(3));
    }

    #[test]
    fn raise_to_texture_e2m2_special_30() {
        // Gap 7: E2M2's only special-30 line (1495, tag 9)
        // raises sectors 154-156 from floor 24 to
        // 24 + 72 = 96 — the shortest bottom texture on
        // their two-sided lines is COMPTALL, 72 tall
        // (computed from the WAD's TEXTURE1, two-sided
        // lines only, as the C code requires). DEMO2
        // never reaches the line (its player x peaks at
        // 1677; the line is at x 2048-2240, y 4224), so
        // the arm is exercised here on the real map
        // instead of via a demo.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        setup_level(&mut doom, 2, 2, 1, Skill::MEDIUM);
        assert_eq!(doom.level.lines[1495].special, 30);
        assert_eq!(doom.level.lines[1495].tag, 9);
        let mut s = 154usize;
        while s <= 156 {
            assert_eq!(doom.level.sectors[s].floorheight, 24 * FRACUNIT);
            s = s + 1;
        }
        let player = match doom.game.players[0].mo {
            Some(m) => m,
            None => return,
        };
        // Walk the line: it is a once-only trigger, so
        // the special clears and one RaiseToTexture floor
        // thinker per tagged sector is created.
        cross_special_line(&mut doom, 1495, 0, player);
        assert_eq!(doom.level.lines[1495].special, 0);
        let mut raised = 0;
        let mut i = 0;
        while i < doom.level.thinkers.len() {
            if let Thinker::Floor(f) = &doom.level.thinkers[i] {
                if f.kind == FloorType::RAISETOTEXTURE {
                    assert_eq!(f.floordestheight, 96 * FRACUNIT);
                    assert_eq!(f.direction, 1);
                    assert!(f.sector == 154 || f.sector == 155 || f.sector == 156);
                    raised = raised + 1;
                }
            }
            i = i + 1;
        }
        assert_eq!(raised, 3);
    }

    #[test]
    fn spawn_specials_lights_and_secret() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mut level = Level::new();
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 8, 0));
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 9, 0));
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 17, 0));
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 4, 0));
        doom.level = level;
        spawn_specials(&mut doom);
        assert_eq!(doom.level.totalsecret, 1);
        // Glow + fire flicker clear their sector special; the
        // secret sector keeps special 9; the strobe/death-slime
        // sector keeps special 4.
        assert_eq!(doom.level.sectors[0].special, 0);
        assert_eq!(doom.level.sectors[1].special, 9);
        assert_eq!(doom.level.sectors[2].special, 0);
        assert_eq!(doom.level.sectors[3].special, 4);
        let mut glow = 0;
        let mut flicker = 0;
        let mut strobe = 0;
        let mut i: usize = 0;
        while i < doom.level.thinkers.len() {
            match doom.level.thinkers[i] {
                Thinker::Glow(_) => glow += 1,
                Thinker::FireFlicker(_) => flicker += 1,
                Thinker::Strobe(_) => strobe += 1,
                _ => {}
            }
            i = i + 1;
        }
        assert_eq!((glow, flicker, strobe), (1, 1, 1));
    }

    #[test]
    fn update_specials_scrolls_line_48() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mut level = Level::new();
        level.sectors.push(new_sector(0, 128 * FRACUNIT, 0, 0));
        level.sides.push(new_side(0));
        let mut line = new_line(48, 0, 0, None);
        line.sidenum = [0, -1];
        level.lines.push(line);
        doom.level = level;
        update_specials(&mut doom);
        update_specials(&mut doom);
        assert_eq!(doom.level.sides[0].textureoffset, 2 * FRACUNIT);
    }

    fn name8(s: &str) -> [u8; 8] {
        let mut out = [0u8; 8];
        let bytes = s.as_bytes();
        let mut i: usize = 0;
        while i < 8 && i < bytes.len() {
            out[i] = bytes[i];
            i = i + 1;
        }
        out
    }

    #[test]
    fn update_specials_animates_flats_and_textures() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // P_InitPicAnims at startup built the anim list
        // from the WAD. The DOOM 1 flat cycles are all
        // present (NUKAGE 3, FWATER 4, LAVA 4, BLOOD 3
        // frames, speed 8); the DOOM II-only cycles
        // (RROCK, SLIME, SWATER) are skipped. A missing
        // cycle is a failure, not a skip: the WAD is
        // present in this test, so `None` here means the
        // table was built wrong.
        let flat_cycles: [(&str, i32); 4] = [
            ("NUKAGE1", 3),
            ("FWATER1", 4),
            ("LAVA1", 4),
            ("BLOOD1", 3),
        ];
        let mut ci: usize = 0;
        while ci < flat_cycles.len() {
            let (first, numpics) = flat_cycles[ci];
            let n = crate::r_data::flat_num_for_name(&doom.rdata, &doom.wad, &name8(first));
            assert!(n >= 0);
            let mut found = false;
            let mut ai: usize = 0;
            while ai < doom.rdata.anims.len() {
                let a = doom.rdata.anims[ai];
                if !a.istexture && n >= a.basepic && n < a.basepic + a.numpics {
                    assert_eq!(a.numpics, numpics);
                    assert_eq!(a.speed, 8);
                    found = true;
                }
                ai = ai + 1;
            }
            assert!(found, "missing flat cycle for {}", first);
            ci = ci + 1;
        }
        // The NUKAGE cycle, for the step checks below.
        let nuk = crate::r_data::flat_num_for_name(
            &doom.rdata,
            &doom.wad,
            &name8("NUKAGE1"),
        );
        assert!(nuk >= 0);
        let mut flat_anim: Option<Anim> = None;
        let mut ai: usize = 0;
        while ai < doom.rdata.anims.len() {
            let a = doom.rdata.anims[ai];
            if !a.istexture && nuk >= a.basepic && nuk < a.basepic + a.numpics {
                flat_anim = Some(a);
            }
            ai = ai + 1;
        }
        let anim = match flat_anim {
            Some(a) => a,
            None => panic!("missing NUKAGE flat cycle"),
        };
        assert_eq!(anim.numpics, 3);
        assert_eq!(anim.speed, 8);
        // The C step, pic = basepic + ((leveltime/speed
        // + i) % numpics), applied exactly at leveltime
        // 0, 8 and 16 (one frame per 8 tics).
        let mut lt: i32 = 0;
        while lt <= 16 {
            doom.level.leveltime = lt;
            update_specials(&mut doom);
            let mut i = anim.basepic;
            while i < anim.basepic + anim.numpics {
                let want = anim.basepic + ((lt / anim.speed + i) % anim.numpics);
                assert_eq!(doom.rdata.flattranslation[i as usize], want);
                i = i + 1;
            }
            lt = lt + 8;
        }
        // And a texture cycle: BLODGR4 -> BLODGR1, 4
        // frames, speed 8, advancing the same way.
        let blod = crate::r_data::texture_num_for_name(&doom.rdata, &name8("BLODGR1"));
        assert!(blod >= 0);
        let mut tex_anim: Option<Anim> = None;
        let mut ai: usize = 0;
        while ai < doom.rdata.anims.len() {
            let a = doom.rdata.anims[ai];
            if a.istexture && blod >= a.basepic && blod < a.basepic + a.numpics {
                tex_anim = Some(a);
            }
            ai = ai + 1;
        }
        let tanim = match tex_anim {
            Some(a) => a,
            None => panic!("missing BLODGR texture cycle"),
        };
        assert_eq!(tanim.numpics, 4);
        assert_eq!(tanim.speed, 8);
        doom.level.leveltime = 8;
        update_specials(&mut doom);
        let mut i = tanim.basepic;
        while i < tanim.basepic + tanim.numpics {
            let want = tanim.basepic + ((8 / tanim.speed + i) % tanim.numpics);
            assert_eq!(doom.rdata.texturetranslation[i as usize], want);
            i = i + 1;
        }
    }
