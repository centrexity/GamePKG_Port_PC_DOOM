    use super::*;
    use crate::doom::Doom;
    use crate::p_mobj::Mobj;
    use crate::tables::ANG270;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // Hand-build a live player: a player mobj in the level
    // plus the GamePlayer fields the weapon code reads.
    fn make_player(doom: &mut Doom) -> usize {
        let mut mo = Mobj::new();
        mo.mobj_type = MobjType::PLAYER;
        mo.player = Some(0);
        mo.health = 100;
        mo.state = StateNum::PLAY;
        doom.level.mobjs.push(mo);
        let idx = doom.level.mobjs.len() - 1;
        doom.game.players[0].mo = Some(idx);
        doom.game.players[0].health = 100;
        doom.game.players[0].readyweapon = WeaponType::PISTOL;
        doom.game.players[0].pendingweapon = WeaponType::NOCHANGE;
        doom.game.players[0].weaponowned[WeaponType::FIST as usize] = true;
        doom.game.players[0].weaponowned[WeaponType::PISTOL as usize] = true;
        doom.game.players[0].ammo[AmmoType::CLIP as usize] = 50;
        idx
    }

    #[test]
    fn psprite_new_is_inactive() {
        let psp = Psprite::new();
        assert!(psp.state == StateNum::NULL);
        assert_eq!(psp.tics, 0);
        assert_eq!(psp.sx, 0);
        assert_eq!(psp.sy, 0);
    }

    #[test]
    fn point_to_angle2_cardinal_directions() {
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, FRACUNIT, 0), 0);
        assert_eq!(
            crate::r_bsp::point_to_angle2(0, 0, 0, FRACUNIT),
            ANG90.wrapping_sub(1)
        );
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, -FRACUNIT, 0), ANG180.wrapping_sub(1));
        assert_eq!(
            crate::r_bsp::point_to_angle2(0, 0, 0, -FRACUNIT),
            ANG270.wrapping_add(0)
        );
        assert_eq!(crate::r_bsp::point_to_angle2(5 * FRACUNIT, 5 * FRACUNIT, 5 * FRACUNIT, 5 * FRACUNIT), 0);
    }

    #[test]
    fn setup_psprites_raises_pistol_to_ready() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let _ = make_player(&mut doom);
        setup_psprites(&mut doom, 0);
        // The pistol starts at the bottom (upstate) and
        // raises one step per tic until it reaches the
        // ready state; the flash stays inactive throughout.
        let mut n: i32 = 0;
        while n < 40
            && !(doom.game.players[0].psprites[PS_WEAPON].state == StateNum::PISTOL)
        {
            move_psprites(&mut doom, 0);
            n = n + 1;
        }
        assert!(doom.game.players[0].psprites[PS_WEAPON].state == StateNum::PISTOL);
        assert!(doom.game.players[0].psprites[PS_FLASH].state == StateNum::NULL);
        assert_eq!(doom.game.players[0].psprites[PS_WEAPON].sy, WEAPONTOP);
    }

    #[test]
    fn set_psprite_null_deactivates() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let _ = make_player(&mut doom);
        set_psprite(&mut doom, 0, PS_WEAPON, StateNum::PISTOL);
        assert!(doom.game.players[0].psprites[PS_WEAPON].state == StateNum::PISTOL);
        set_psprite(&mut doom, 0, PS_WEAPON, StateNum::NULL);
        assert!(doom.game.players[0].psprites[PS_WEAPON].state == StateNum::NULL);
    }

    #[test]
    fn fire_pistol_consumes_one_clip_and_sets_flash() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mo_idx = make_player(&mut doom);
        set_psprite(&mut doom, 0, PS_WEAPON, StateNum::PISTOL);
        assert_eq!(doom.game.players[0].ammo[AmmoType::CLIP as usize], 50);
        a_fire_pistol(&mut doom, mo_idx);
        assert_eq!(doom.game.players[0].ammo[AmmoType::CLIP as usize], 49);
        assert!(doom.game.players[0].psprites[PS_FLASH].state == StateNum::PISTOLFLASH);
        assert!(doom.level.mobjs[mo_idx].state == StateNum::PLAYATK2);
    }

    #[test]
    fn calc_swing_matches_vanilla_formula() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let _ = make_player(&mut doom);
        // P_CalcSwing (p_pspr.c): swing = bob; angle =
        // (117*leveltime)&8191; swingx = FixedMul(swing,
        // finesine[angle]); swingy = -FixedMul(swingx,
        // finesine[(117*leveltime+4096)&8191]). Check
        // several (bob, leveltime) pairs against the
        // formula computed independently here.
        let bobs: [i32; 3] = [0, FRACUNIT, 8 * FRACUNIT];
        let times: [i32; 4] = [0, 1, 35, 100];
        let mut bi: usize = 0;
        while bi < bobs.len() {
            let mut ti: usize = 0;
            while ti < times.len() {
                doom.game.players[0].bob = bobs[bi];
                doom.level.leveltime = times[ti];
                calc_swing(&mut doom, 0);
                let rate = 117i32;
                let a1 = ((rate.wrapping_mul(times[ti])) & 8191) as usize;
                let want_x = fixed_mul(bobs[bi], FINESINE[a1]);
                let a2 = ((rate.wrapping_mul(times[ti]).wrapping_add(4096)) & 8191) as usize;
                let want_y = fixed_mul(want_x, FINESINE[a2]).wrapping_neg();
                assert_eq!(doom.game.players[0].swingx, want_x);
                assert_eq!(doom.game.players[0].swingy, want_y);
                ti = ti + 1;
            }
            bi = bi + 1;
        }
        // And the rate really is 117, not the 128 of
        // A_WeaponReady: at leveltime 35 the swing angle
        // is 117*35 = 4095, where finesine is near zero
        // (just short of 180 degrees), while 128*35 =
        // 4480 is past 180 degrees with a large negative
        // sine — so the two formulas give different
        // swingx values.
        doom.game.players[0].bob = 8 * FRACUNIT;
        doom.level.leveltime = 35;
        calc_swing(&mut doom, 0);
        let wrong = fixed_mul(8 * FRACUNIT, FINESINE[(128 * 35) & 8191]);
        assert_ne!(doom.game.players[0].swingx, wrong);
    }
