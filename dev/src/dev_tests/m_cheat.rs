    use super::*;
    use crate::dev_tests::common::read_test_wad;
    use crate::dev_tests::common::test_wad_from_bytes;

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    fn type_cheat(doom: &mut Doom, text: &str) {
        let mut i: usize = 0;
        while i < text.len() {
            doom.cheat_responder(text.as_bytes()[i]);
            i = i + 1;
        }
    }

    #[test]
    fn cheat_seq_matches_and_resets() {
        let mut c = CheatSeq::new(b"iddqd", 0);
        assert!(!c.check_cheat(b'i'));
        assert!(!c.check_cheat(b'd'));
        assert!(!c.check_cheat(b'x')); // wrong key resets
        assert!(!c.check_cheat(b'i'));
        assert!(!c.check_cheat(b'd'));
        assert!(!c.check_cheat(b'd'));
        assert!(!c.check_cheat(b'q'));
        assert!(c.check_cheat(b'd'));
        // Parameters are read after the sequence.
        let mut m = CheatSeq::new(b"idmus", 2);
        for &b in b"idmus11" {
            let _ = m.check_cheat(b);
        }
        assert_eq!(m.parameter_buf, [b'1', b'1']);
    }

    #[test]
    fn idmus_changes_music() {
        // Gap 8: idmus + 2 digits changes the music
        // (S_ChangeMusic, looping) when the selection is
        // valid; an invalid selection only sets the
        // message. This WAD is registered v1.9, so the
        // v1.9 bug applies: the commercial formula is
        // used (version < ExeUltimate), and idmus12 asks
        // for DOOM II track 12 (Theda2) — whose lump is
        // not in this WAD, so typing it aborts with
        // vanilla's W_GetNumForName I_Error (see
        // crate::doom::i_error). That path cannot be
        // exercised in-process — cargo test --release
        // builds with panic=abort, so it would abort the
        // whole test binary — so the test pins the
        // decision instead: the lump lookup for the DOOM
        // II track is None, while a Doom 1 track resolves.
        // With the version set to Ultimate, the Doom 1
        // formula applies and idmus12 is E1M2, which does
        // exist.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        assert!(doom.sound.music_id == MusicId::E1M1);
        // v1.9 path: valid selection, missing lump.
        assert_eq!(doom.music_lump("theda2"), None);
        assert_eq!(doom.music_lump("e1m1"), doom.wad.find_str("D_E1M1"));
        assert!(doom.sound.music_has_song);
        // Ultimate path: the Doom 1 formula, E1M2.
        doom.identity.version = GameVersion::EXEULTIMATE;
        type_cheat(&mut doom, "idmus12");
        assert!(doom.sound.music_id == MusicId::E1M2);
        assert!(doom.sound.music_has_song);
        assert_eq!(
            doom.game.players[0].message_len,
            "Music Change".len()
        );
        // idmus99 is out of range for Doom 1 (num 80 >
        // 31): the music stays and the message is the
        // impossible-selection one.
        type_cheat(&mut doom, "idmus99");
        assert!(doom.sound.music_id == MusicId::E1M2);
        assert_eq!(
            doom.game.players[0].message_len,
            "IMPOSSIBLE SELECTION".len()
        );
    }

    #[test]
    fn iddqd_toggles_god_mode() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        assert_eq!(doom.game.players[0].cheats & CF_GODMODE, 0);
        type_cheat(&mut doom, "iddqd");
        assert_ne!(doom.game.players[0].cheats & CF_GODMODE, 0);
        assert_eq!(doom.game.players[0].health, 100);
        type_cheat(&mut doom, "iddqd");
        assert_eq!(doom.game.players[0].cheats & CF_GODMODE, 0);
    }

    // Type text through the full responder chain (g_responder),
    // as process_events does: key and character are the same
    // lowercase byte for letter keys.
    fn type_via_responder(doom: &mut Doom, text: &str) {
        let mut i: usize = 0;
        while i < text.len() {
            let c = text.as_bytes()[i];
            let _ = doom.g_responder(c, c);
            i = i + 1;
        }
    }

    #[test]
    fn cheats_work_in_single_demo() {
        // Vanilla's ST_Responder has no demoplayback guard
        // (st_stuff.c): cheats are blocked during
        // non-singledemo demos only by G_Responder's
        // menu-popup branch (g_game.c), which the port
        // mirrors. In singledemo (-playdemo) that branch
        // is skipped and cheats work, as in vanilla — so
        // the blanket demo_playback guard in
        // cheat_responder was stricter than vanilla and
        // is removed. Typing iddqd through the responder
        // during singledemo playback toggles god mode.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.game.demo_playback = true;
        doom.game.single_demo = true;
        assert_eq!(doom.game.players[0].cheats & CF_GODMODE, 0);
        type_via_responder(&mut doom, "iddqd");
        assert_ne!(doom.game.players[0].cheats & CF_GODMODE, 0);
        assert_eq!(doom.game.players[0].health, 100);
    }

    #[test]
    fn cheats_blocked_in_attract_demo() {
        // The other half: during a non-singledemo demo
        // (attract loop), any key pops up the menu first
        // (g_game.c menu-popup branch), so the cheat
        // responder never sees the keystrokes and god
        // mode stays off.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.game.demo_playback = true;
        doom.game.single_demo = false;
        type_via_responder(&mut doom, "iddqd");
        assert_eq!(doom.game.players[0].cheats & CF_GODMODE, 0);
        assert!(doom.menu.active);
    }

    #[test]
    fn idkfa_gives_everything() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        type_cheat(&mut doom, "idkfa");
        let p = &doom.game.players[0];
        assert!(p.weaponowned.iter().all(|&w| w));
        assert!(p.cards.iter().all(|&c| c));
        assert_eq!(p.armorpoints, 200);
        assert_eq!(p.armortype, 2);
        let mut i: usize = 0;
        while i < 4 {
            assert_eq!(p.ammo[i], p.maxammo[i]);
            i = i + 1;
        }
    }

    #[test]
    fn idfa_gives_ammo_but_no_keys() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        type_cheat(&mut doom, "idfa");
        let p = &doom.game.players[0];
        assert!(p.weaponowned.iter().all(|&w| w));
        assert!(p.cards.iter().all(|&c| !c));
    }

    #[test]
    fn idclip_toggles_noclip_and_iddt_cycles_map() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        // idspispopd is the Doom 1 noclip cheat.
        type_cheat(&mut doom, "idspispopd");
        assert_ne!(doom.game.players[0].cheats & CF_NOCLIP, 0);
        type_cheat(&mut doom, "idspispopd");
        assert_eq!(doom.game.players[0].cheats & CF_NOCLIP, 0);
        // iddt cycles the automap cheat level (map up).
        doom.am_responder(input::KEY_TAB);
        assert_eq!(doom.am.cheating, 0);
        type_cheat(&mut doom, "iddt");
        assert_eq!(doom.am.cheating, 1);
        type_cheat(&mut doom, "iddt");
        assert_eq!(doom.am.cheating, 2);
        type_cheat(&mut doom, "iddt");
        assert_eq!(doom.am.cheating, 0);
    }

    #[test]
    fn idclev_warps_to_e1m2() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        assert_eq!(doom.game.map, 1);
        type_cheat(&mut doom, "idclev12");
        assert_eq!(doom.game.d_episode, 1);
        assert_eq!(doom.game.d_map, 2);
        assert_eq!(doom.game.action, crate::g_game::GameAction::NEWGAME);
    }
