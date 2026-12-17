    use super::*;
    use crate::p_mapdata::{Sector, Subsector};
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn test_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // A hand-built minimal level: one sector, one subsector,
    // empty blockmap. No p_setup needed. set_thing_position
    // resolves the subsector to 0, the only subsector here.
    fn minimal_level(doom: &mut Doom) {
        doom.level.sectors.push(Sector {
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
        doom.level.subsectors.push(Subsector {
            sector: 0,
            firstseg: 0,
            numsegs: 0,
        });
    }

    #[test]
    fn spawn_defaults_come_from_mobjinfo() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 64 * FRACUNIT, 64 * FRACUNIT, ONFLOORZ, MobjType::TROOP);
        let info = MOBJINFO[MobjType::TROOP as usize];
        let mo = &doom.level.mobjs[idx];
        assert!(mobj_alive(&doom, idx));
        assert_eq!(mo.health, info.spawnhealth);
        assert_eq!(mo.radius, info.radius);
        assert_eq!(mo.height, info.height);
        assert_eq!(mo.flags, info.flags);
        assert!(mo.state == info.spawnstate);
        assert_eq!(mo.tics, STATES[info.spawnstate as usize].tics);
        assert!(mo.sprite == STATES[info.spawnstate as usize].sprite);
        assert_eq!(mo.z, 0);
        assert_eq!(mo.floorz, 0);
        assert_eq!(mo.ceilingz, 128 * FRACUNIT);
        assert_eq!(mo.reactiontime, info.reactiontime);
        assert!(mo.thinker < doom.level.thinkers.len());
        match doom.level.thinkers[mo.thinker] {
            Thinker::Mobj(i) => assert_eq!(i, idx),
            _ => panic!("spawned mobj thinker is not Thinker::Mobj"),
        }
    }

    #[test]
    fn ceiling_spawn_sits_on_the_ceiling() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        // MT_TFOG's spawnstate is S_TFOG; the type itself does
        // not matter here, only the ONCEILINGZ handling.
        let idx = spawn_mobj(&mut doom, 0, 0, ONCEILINGZ, MobjType::TFOG);
        let mo = &doom.level.mobjs[idx];
        assert_eq!(mo.z, 128 * FRACUNIT - mo.height);
    }

    #[test]
    fn state_advances_through_the_thinker() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::PUFF);
        // S_PUFF1 (tics 4) -> S_PUFF2.
        assert!(set_mobj_state(&mut doom, idx, StateNum::PUFF1));
        assert!(doom.level.mobjs[idx].state == StateNum::PUFF1);
        doom.level.mobjs[idx].tics = 1;
        mobj_thinker(&mut doom, idx);
        assert!(doom.level.mobjs[idx].state == StateNum::PUFF2);
        assert_eq!(
            doom.level.mobjs[idx].tics,
            STATES[StateNum::PUFF2 as usize].tics
        );
    }

    #[test]
    fn null_state_removes_the_mobj() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::PUFF);
        assert!(!set_mobj_state(&mut doom, idx, StateNum::NULL));
        assert!(!mobj_alive(&doom, idx));
        assert!(doom.level.mobjs[idx].removed);
    }

    #[test]
    fn remove_mobj_tombstones_mobj_and_thinker() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::TROOP);
        let thinker = doom.level.mobjs[idx].thinker;
        remove_mobj(&mut doom, idx);
        assert!(!mobj_alive(&doom, idx));
        assert!(doom.level.mobjs[idx].removed);
        match doom.level.thinkers[thinker] {
            Thinker::DEAD => {}
            _ => panic!("removed mobj thinker is not Dead"),
        }
        // Double removal is a no-op (no second queue entry,
        // no panic).
        remove_mobj(&mut doom, idx);
        assert_eq!(doom.level.iquehead, doom.level.iquetail);
    }

    #[test]
    fn subst_null_mobj_returns_a_zeroed_dummy() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::TROOP);
        assert_eq!(subst_null_mobj(&mut doom, idx), idx);
        let dummy = subst_null_mobj(&mut doom, usize::MAX);
        assert_ne!(dummy, idx);
        assert_eq!(doom.level.mobjs[dummy].x, 0);
        assert_eq!(doom.level.mobjs[dummy].flags, 0);
    }

    #[test]
    fn puff_and_blood_spawn() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        spawn_puff(&mut doom, 0, 0, 32 * FRACUNIT);
        let puff = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[puff].mobj_type == MobjType::PUFF);
        assert_eq!(doom.level.mobjs[puff].momz, FRACUNIT);
        assert!(doom.level.mobjs[puff].tics >= 1);
        spawn_blood(&mut doom, 0, 0, 32 * FRACUNIT, 10);
        let blood = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[blood].mobj_type == MobjType::BLOOD);
        assert_eq!(doom.level.mobjs[blood].momz, FRACUNIT * 2);
        // Damage 10 (9..=12) selects S_BLOOD2.
        assert!(doom.level.mobjs[blood].state == StateNum::BLOOD2);
        spawn_blood(&mut doom, 0, 0, 32 * FRACUNIT, 5);
        let blood2 = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[blood2].state == StateNum::BLOOD3);
    }

    #[test]
    fn spawn_missile_aims_at_dest() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let source = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::POSSESSED);
        let dest = spawn_mobj(
            &mut doom,
            64 * FRACUNIT,
            0,
            ONFLOORZ,
            MobjType::TROOP,
        );
        let th = match spawn_missile(&mut doom, source, dest, MobjType::ROCKET) {
            Some(t) => t,
            None => panic!("spawn_missile returned None for live indices"),
        };
        assert_eq!(doom.level.mobjs[th].target, Some(source));
        assert_eq!(doom.level.mobjs[th].angle, 0);
        // Due east: momx is the full speed, momy is ~0 (the
        // fine sine table's first entry is 25, not 0).
        assert!(doom.level.mobjs[th].momx > 0);
        assert!(doom.level.mobjs[th].momx > doom.level.mobjs[th].momy);
        assert!(mobj_alive(&doom, th));
        // Invalid indices give None.
        assert_eq!(spawn_missile(&mut doom, usize::MAX, dest, MobjType::ROCKET), None);
        assert_eq!(spawn_missile(&mut doom, source, usize::MAX, MobjType::ROCKET), None);
    }

    #[test]
    fn explode_missile_enters_deathstate() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let source = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::POSSESSED);
        let dest = spawn_mobj(&mut doom, 64 * FRACUNIT, 0, ONFLOORZ, MobjType::TROOP);
        let th = spawn_missile(&mut doom, source, dest, MobjType::ROCKET).unwrap();
        assert!((doom.level.mobjs[th].flags & MF_MISSILE) != 0);
        explode_missile(&mut doom, th);
        assert!(
            doom.level.mobjs[th].state == MOBJINFO[MobjType::ROCKET as usize].deathstate
        );
        assert!((doom.level.mobjs[th].flags & MF_MISSILE) == 0);
        assert!(doom.level.mobjs[th].tics >= 1);
    }

    #[test]
    fn respawn_specials_needs_deathmatch_two() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        doom.game.deathmatch = 0;
        // Queue an item by spawning and removing a special.
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::CLIP);
        assert!((doom.level.mobjs[idx].flags & MF_SPECIAL) != 0);
        remove_mobj(&mut doom, idx);
        assert_ne!(doom.level.iquehead, doom.level.iquetail);
        respawn_specials(&mut doom);
        // Not deathmatch 2: the queue is untouched.
        assert_ne!(doom.level.iquehead, doom.level.iquetail);
    }
