    use super::*;
    use crate::tables::ANG45;
    use crate::p_mapdata::{Level, Sector, Subsector};
    use crate::p_mobj::{Mobj, MF_SHOOTABLE, MF_SOLID};
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // A minimal open level: one sector, one subsector, a 1x1
    // empty blockmap. Enough for the direction / sight logic,
    // which only needs open space.
    fn open_level() -> Level {
        let mut level = Level::new();
        level.sectors.push(Sector {
            floorheight: 0,
            ceilingheight: 128 * FRACUNIT,
            floorpic: [0u8; 8],
            ceilingpic: [0u8; 8],
            floorpic_num: -1,
            ceilingpic_num: -1,
            lightlevel: 160,
            special: 0,
            tag: 0,
            soundtraversed: 0,
            soundtarget: None,
            blockbox: [0; 4],
            validcount: 0,
            thinglist: Vec::new(),
            specialdata: None,
            lines: Vec::new(),
        });
        level.subsectors.push(Subsector {
            sector: 0,
            firstseg: 0,
            numsegs: 0,
        });
        level.blockmap.orgx = 0;
        level.blockmap.orgy = 0;
        level.blockmap.width = 1;
        level.blockmap.height = 1;
        level.blockmap.lines = vec![Vec::new()];
        level.blockmap.links = vec![Vec::new()];
        level
    }

    fn add_mobj(level: &mut Level, mtype: MobjType, x: i32, y: i32) -> usize {
        let mut m = Mobj::new();
        m.mobj_type = mtype;
        m.x = x;
        m.y = y;
        m.z = 0;
        m.health = info_of_type(mtype).spawnhealth;
        m.radius = info_of_type(mtype).radius;
        m.height = info_of_type(mtype).height;
        m.flags = info_of_type(mtype).flags;
        m.subsector = 0;
        level.mobjs.push(m);
        level.mobjs.len() - 1
    }

    #[test]
    fn point_to_angle2_octants() {
        // East / north / west / south, plus the diagonal.
        // The -1s are verbatim from R_PointToAngle in r_main.c:
        // octant 1 returns ANG90-1-tantoangle[...], octant 3
        // ANG180-1-tantoangle[...], so due north is ANG90-1
        // (not ANG90) and due west is ANG180-1 (not ANG180),
        // since tantoangle[0] is 0. The NE diagonal is octant 1
        // with tantoangle[2048] = ANG45, so ANG90-1-ANG45
        // = ANG45-1. East and south have no -1 (octants 0, 7).
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, FRACUNIT, 0), 0);
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, 0, FRACUNIT), ANG90 - 1);
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, -FRACUNIT, 0), ANG180 - 1);
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, 0, -FRACUNIT), ANG270);
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, FRACUNIT, FRACUNIT), ANG45 - 1);
        // Same point: angle 0.
        assert_eq!(crate::r_bsp::point_to_angle2(5, 5, 5, 5), 0);
    }

    #[test]
    fn fall_clears_solid() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let idx = add_mobj(&mut doom.level, MobjType::TROOP, 0, 0);
        doom.level.mobjs[idx].flags |= MF_SOLID;
        a_fall(&mut doom, idx);
        assert_eq!(
            doom.level.mobjs[idx].flags & MF_SOLID,
            0,
            "a_fall must clear MF_SOLID"
        );
    }

    #[test]
    fn move_with_no_direction_fails() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let idx = add_mobj(&mut doom.level, MobjType::TROOP, 0, 0);
        doom.level.mobjs[idx].movedir = DI_NODIR;
        assert!(!p_move(&mut doom, idx));
    }

    #[test]
    fn melee_range_without_target_is_false() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let idx = add_mobj(&mut doom.level, MobjType::TROOP, 0, 0);
        assert!(!check_melee_range(&mut doom, idx));
        assert!(!check_missile_range(&mut doom, idx));
    }

    #[test]
    fn face_target_with_no_target_is_a_noop() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let idx = add_mobj(&mut doom.level, MobjType::TROOP, 0, 0);
        doom.level.mobjs[idx].angle = 12345;
        a_face_target(&mut doom, idx);
        assert_eq!(doom.level.mobjs[idx].angle, 12345);
    }

    #[test]
    fn new_chase_dir_picks_valid_direction() {
        // Monster west of its target: the direct route is east.
        // Needs p_map::try_move (parallel module).
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let target = add_mobj(&mut doom.level, MobjType::PLAYER, 64 * FRACUNIT, 0);
        doom.level.mobjs[target].flags |= MF_SHOOTABLE;
        let idx = add_mobj(&mut doom.level, MobjType::TROOP, 0, 0);
        doom.level.mobjs[idx].target = Some(target);
        doom.level.mobjs[idx].movedir = DI_NODIR;
        new_chase_dir(&mut doom, idx);
        assert_eq!(
            doom.level.mobjs[idx].movedir, DI_EAST,
            "chase dir must be east towards the target"
        );
    }

    #[test]
    fn look_wakes_monster_when_player_visible() {
        // Needs p_sight::check_sight, p_mobj::set_mobj_state
        // and the GamePlayer mo/health fields (parallel
        // modules).
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        // NOTE: the player must be out of melee range and the
        // monster's movecount non-zero, or the see state's
        // own action (A_Chase, run immediately by
        // set_mobj_state) leaves the see state again at once:
        // in melee range it switches to the melee state, and
        // with movecount 0 the missile check is a random
        // P_Random roll. At 200 FRACUNIT with movecount 5 the
        // monster stays in its see state, which is what this
        // test asserts. (A_Look itself sets the seestate, per
        // upstream; the chase action is what moves it on.)
        let player = add_mobj(&mut doom.level, MobjType::PLAYER, 200 * FRACUNIT, 0);
        doom.level.mobjs[player].flags |= MF_SHOOTABLE;
        doom.game.player_in_game[0] = true;
        doom.game.players[0].mo = Some(player);
        doom.game.players[0].health = 100;
        let idx = add_mobj(&mut doom.level, MobjType::TROOP, 0, 0);
        doom.level.mobjs[idx].angle = 0; // facing the player
        doom.level.mobjs[idx].movecount = 5;
        a_look(&mut doom, idx);
        assert_eq!(
            doom.level.mobjs[idx].target,
            Some(player),
            "a_look must target the visible player"
        );
        // StateNum has no Debug (guest rule: no derives), so
        // compare with == instead of assert_eq!.
        assert!(
            doom.level.mobjs[idx].state == info_of_type(MobjType::TROOP).seestate,
            "a_look must switch the monster to its see state"
        );
    }

    #[test]
    fn noise_alert_floods_home_sector() {
        // Needs p_maputl::line_opening (parallel module) only
        // via the recursive flood; with no lines the flood
        // just marks the emitter's sector.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let player = add_mobj(&mut doom.level, MobjType::PLAYER, 0, 0);
        let emitter = add_mobj(&mut doom.level, MobjType::TROOP, 0, 0);
        noise_alert(&mut doom, player, emitter);
        assert_eq!(doom.level.sectors[0].soundtarget, Some(player));
        assert_eq!(doom.level.sectors[0].soundtraversed, 1);
    }
