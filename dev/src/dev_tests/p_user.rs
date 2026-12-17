    use super::*;
    use crate::g_game::GamePlayer;
    use crate::p_mapdata::{Level, Sector, Subsector};
    use crate::p_mobj::Mobj;
    use crate::tables::ANG270;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // A Doom with a hand-built minimal level: one flat
    // sector, one subsector, one player mobj standing on
    // the floor. p_setup is a parallel module; until it
    // lands this is the level the movement tests use.
    fn minimal_doom() -> Option<Doom> {
        let mut doom = real_doom()?;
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
        let mut mo = Mobj::new();
        mo.x = 0;
        mo.y = 0;
        mo.z = 0;
        mo.floorz = 0;
        mo.ceilingz = 128 * FRACUNIT;
        mo.angle = 0;
        mo.state = StateNum::PLAY;
        mo.health = 100;
        doom.level = level;
        doom.level.mobjs.push(mo);
        doom.game.players[0].mo = Some(0);
        Some(doom)
    }

    #[test]
    fn gameplayer_new_defaults() {
        let p = GamePlayer::new();
        assert_eq!(p.mo, None);
        assert_eq!(p.viewz, 0);
        assert_eq!(p.viewheight, VIEWHEIGHT);
        assert_eq!(p.deltaviewheight, 0);
        assert_eq!(p.bob, 0);
        assert_eq!(p.health, 100);
        assert_eq!(p.armorpoints, 0);
        assert_eq!(p.armortype, 0);
        assert_eq!(p.powers, [0; 6]);
        assert_eq!(p.cards, [false; 6]);
        assert!(!p.backpack);
        assert_eq!(p.frags, [0; 4]);
        assert!(p.readyweapon == WeaponType::PISTOL);
        assert!(p.pendingweapon == WeaponType::NOCHANGE);
        assert!(p.weaponowned[WeaponType::FIST.as_usize()]);
        assert!(p.weaponowned[WeaponType::PISTOL.as_usize()]);
        assert!(!p.weaponowned[WeaponType::SHOTGUN.as_usize()]);
        assert_eq!(p.ammo, [50, 0, 0, 0]);
        assert_eq!(p.maxammo, crate::p_inter::MAXAMMO);
        assert!(!p.attackdown);
        assert!(!p.usedown);
        assert_eq!(p.cheats, 0);
        assert_eq!(p.refire, 0);
        assert_eq!(p.killcount, 0);
        assert_eq!(p.itemcount, 0);
        assert_eq!(p.secretcount, 0);
        assert_eq!(p.damagecount, 0);
        assert_eq!(p.bonuscount, 0);
        assert_eq!(p.attacker, None);
        assert_eq!(p.extralight, 0);
        assert_eq!(p.fixedcolormap, 0);
        assert_eq!(p.colormap, 0);
        assert!(p.psprites[0].state == StateNum::NULL);
        assert!(!p.didsecret);
    }

    #[test]
    fn calc_height_viewz_math() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mut mo = Mobj::new();
        mo.z = 0;
        mo.floorz = 0;
        mo.ceilingz = 128 * FRACUNIT;
        mo.momx = 0;
        mo.momy = 0;
        doom.level.mobjs.push(mo);
        doom.game.players[0].mo = Some(0);
        doom.game.players[0].viewheight = VIEWHEIGHT;
        doom.game.players[0].state = PlayerState::LIVE;
        doom.level.leveltime = 0;
        // Standing still: bob 0, finesine[0] 0, so viewz is
        // exactly z + viewheight.
        calc_height(&mut doom, 0);
        assert_eq!(doom.game.players[0].bob, 0);
        assert_eq!(doom.game.players[0].viewz, VIEWHEIGHT);
        // Running east at 1.0 frac/s: bob is (1^2 + 0)/4.
        // The swing is fixed_mul(bob/2, FINESINE[0]); the
        // table's FINESINE[0] is 25, not 0, so viewz picks
        // up a 3-frac bob (fixed_mul(8192, 25) = 3).
        doom.level.mobjs[0].momx = FRACUNIT;
        calc_height(&mut doom, 0);
        assert_eq!(doom.game.players[0].bob, FRACUNIT / 4);
        assert_eq!(
            doom.game.players[0].viewz,
            VIEWHEIGHT + fixed_mul(FRACUNIT / 8, FINESINE[0])
        );
        // Bob clamps at MAXBOB.
        doom.level.mobjs[0].momx = 64 * FRACUNIT;
        calc_height(&mut doom, 0);
        assert_eq!(doom.game.players[0].bob, MAXBOB);
    }

    #[test]
    fn move_player_moves_forward() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        doom.game.players[0].cmd.forwardmove = 0x19;
        doom.game.players[0].cmd.angleturn = 0;
        move_player(&mut doom, 0);
        // Facing east (angle 0): thrust along +x.
        // forwardmove 0x19 * 2048 = 51200; the tables give
        // cos(0) = 65535/65536 and sin(0) = 25/65536, so
        // the thrust is 51199 along x and 19 along y.
        assert_eq!(
            doom.level.mobjs[0].momx,
            fixed_mul(0x19 * 2048, fine_cosine(0))
        );
        assert_eq!(
            doom.level.mobjs[0].momy,
            fixed_mul(0x19 * 2048, fine_sine(0))
        );
        // Moving from S_PLAY switches to the run state.
        assert!(doom.level.mobjs[0].state == StateNum::PLAYRUN1);
    }

    #[test]
    fn move_player_turns_and_strafes() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        doom.game.players[0].cmd.angleturn = 640;
        move_player(&mut doom, 0);
        assert_eq!(doom.level.mobjs[0].angle, (640i32 << 16) as u32);
        // Strafe right (sidemove +) thrusts along angle-90,
        // i.e. south when facing east: momy goes negative
        // (and momx is the table's near-zero cos(270)).
        doom.level.mobjs[0].angle = 0;
        doom.game.players[0].cmd.angleturn = 0;
        doom.game.players[0].cmd.sidemove = 0x18;
        move_player(&mut doom, 0);
        assert_eq!(
            doom.level.mobjs[0].momx,
            fixed_mul(0x18 * 2048, fine_cosine(ANG270))
        );
        assert_eq!(
            doom.level.mobjs[0].momy,
            fixed_mul(0x18 * 2048, fine_sine(ANG270))
        );
        assert!(doom.level.mobjs[0].momy < 0);
    }

    #[test]
    fn move_player_blocked_when_airborne() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        // z above floorz: onground is false, no thrust.
        doom.level.mobjs[0].z = 16 * FRACUNIT;
        doom.game.players[0].cmd.forwardmove = 0x19;
        move_player(&mut doom, 0);
        assert_eq!(doom.level.mobjs[0].momx, 0);
        assert_eq!(doom.level.mobjs[0].momy, 0);
    }

    #[test]
    fn death_think_falls_and_reborns_on_use() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        doom.game.players[0].state = PlayerState::DEAD;
        doom.game.players[0].viewheight = VIEWHEIGHT;
        doom.game.players[0].damagecount = 5;
        doom.game.players[0].cmd.buttons = BT_USE;
        death_think(&mut doom, 0);
        // Viewheight falls one FRACUNIT per tic toward 6.
        assert_eq!(doom.game.players[0].viewheight, VIEWHEIGHT - FRACUNIT);
        // No attacker: damagecount fades by one.
        assert_eq!(doom.game.players[0].damagecount, 4);
        // Use button while dead queues the reborn.
        assert!(doom.game.players[0].state == PlayerState::REBORN);
    }

    #[test]
    fn player_think_weapon_change_and_use_edge() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        // Weapon 2 (shotgun) not owned: no pending change.
        doom.game.players[0].cmd.buttons = BT_CHANGE | (2u8 << BT_WEAPONSHIFT);
        player_think(&mut doom, 0);
        assert!(doom.game.players[0].pendingweapon == WeaponType::NOCHANGE);
        // Own it: the change is queued.
        doom.game.players[0].weaponowned[WeaponType::SHOTGUN.as_usize()] = true;
        player_think(&mut doom, 0);
        assert!(doom.game.players[0].pendingweapon == WeaponType::SHOTGUN);
        // Use edge: first tic triggers usedown, second tic
        // with the button still held does not re-trigger.
        doom.game.players[0].cmd.buttons = BT_USE;
        player_think(&mut doom, 0);
        assert!(doom.game.players[0].usedown);
        player_think(&mut doom, 0);
        assert!(doom.game.players[0].usedown);
        // Release: usedown clears.
        doom.game.players[0].cmd.buttons = 0;
        player_think(&mut doom, 0);
        assert!(!doom.game.players[0].usedown);
    }

    #[test]
    fn player_in_special_sector_secret() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level.sectors[0].special = 9;
        player_in_special_sector(&mut doom, 0);
        assert_eq!(doom.game.players[0].secretcount, 1);
        assert_eq!(doom.level.sectors[0].special, 0);
        // Vanilla sets no HUD message for a secret sector
        // (Phase 6 removed the added one): the message
        // slot stays empty.
        assert_eq!(doom.game.players[0].message_len, 0);
    }
