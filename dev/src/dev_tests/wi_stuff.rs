    use super::*;
    use crate::g_game::GameAction;
    use crate::dev_tests::common::read_test_wad;
    use crate::dev_tests::common::test_wad_from_bytes;

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    #[test]
    fn intermission_counts_reach_final_values() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        // Fake a finished level: 10 kills of 20, 5 items of
        // 10, 1 secret of 2, 70 seconds played.
        doom.level.totalkills = 20;
        doom.level.totalitems = 10;
        doom.level.totalsecret = 2;
        doom.level.leveltime = 70 * TICRATE;
        doom.game.players[0].killcount = 10;
        doom.game.players[0].itemcount = 5;
        doom.game.players[0].secretcount = 1;
        doom.do_completed();
        assert_eq!(doom.game.state, GameState::INTERMISSION);
        assert_eq!(doom.wi.state, WiState::STATCOUNT);
        // E1M1 par is 30s.
        assert_eq!(doom.wi.wbs.partime, 30 * TICRATE);
        assert_eq!(doom.wi.wbs.next, 1);
        // Tick until the counts finish (no accelerate).
        let mut t = 0;
        while doom.wi.sp_state != 10 && t < 2000 {
            doom.wi_ticker();
            t = t + 1;
        }
        assert_eq!(doom.wi.sp_state, 10);
        assert_eq!(doom.wi.cnt_kills, 50);
        assert_eq!(doom.wi.cnt_items, 50);
        assert_eq!(doom.wi.cnt_secret, 50);
        assert_eq!(doom.wi.cnt_time, 70);
        assert_eq!(doom.wi.cnt_par, 30);
    }

    #[test]
    fn intermission_sounds_and_music() {
        // Gap 8: the intermission music (mus_inter at
        // bcnt == 1), the count ticks (sfx_pistol), the
        // section-end barexps and the final sgcock.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.level.totalkills = 20;
        doom.level.totalitems = 10;
        doom.level.totalsecret = 2;
        doom.level.leveltime = 70 * TICRATE;
        doom.game.players[0].killcount = 10;
        doom.game.players[0].itemcount = 5;
        doom.game.players[0].secretcount = 1;
        doom.do_completed();
        assert_eq!(doom.game.state, GameState::INTERMISSION);
        // The first intermission tic starts mus_inter.
        doom.wi_ticker();
        assert!(doom.sound.music_id == MusicId::INTER);
        assert!(doom.sound.music_has_song);
        // Tick until the counts finish (no accelerate).
        let mut t = 0;
        while doom.wi.sp_state != 10 && t < 2000 {
            doom.wi_ticker();
            t = t + 1;
        }
        assert_eq!(doom.wi.sp_state, 10);
        // Count ticks and section-end barexps played.
        assert!(doom.sound.started[SfxId::PISTOL.as_usize()] > 0);
        assert!(doom.sound.started[SfxId::BAREXP.as_usize()] > 0);
        // Accelerate out of state 10: sgcock, then the
        // next-loc screen.
        doom.wi.acceleratestage = 1;
        doom.wi_ticker();
        assert!(doom.sound.started[SfxId::SGCOCK.as_usize()] > 0);
        assert_eq!(doom.wi.state, WiState::SHOWNEXTLOC);
    }

    #[test]
    fn intermission_accelerate_jumps_to_final() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.level.totalkills = 20;
        doom.level.totalitems = 10;
        doom.level.totalsecret = 2;
        doom.level.leveltime = 70 * TICRATE;
        doom.game.players[0].killcount = 10;
        doom.game.players[0].itemcount = 5;
        doom.game.players[0].secretcount = 1;
        doom.do_completed();
        // Hold attack: the first tic accelerates.
        doom.game.players[0].cmd.buttons = BT_ATTACK;
        doom.game.players[0].attackdown = false;
        doom.wi_ticker();
        assert_eq!(doom.wi.sp_state, 10);
        assert_eq!(doom.wi.cnt_kills, 50);
        assert_eq!(doom.wi.cnt_time, 70);
    }

    #[test]
    fn intermission_advances_to_next_level() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.do_completed();
        // Accelerate through StatCount, then through
        // ShowNextLoc (accelerate again at sp_state 10)
        // and NoState (10 tics).
        doom.game.players[0].cmd.buttons = BT_ATTACK;
        doom.game.players[0].attackdown = false;
        doom.wi_ticker();
        assert_eq!(doom.wi.state, WiState::STATCOUNT);
        assert_eq!(doom.wi.sp_state, 10);
        // Second accelerate moves to ShowNextLoc.
        doom.game.players[0].attackdown = false;
        doom.wi_ticker();
        assert_eq!(doom.wi.state, WiState::SHOWNEXTLOC);
        // Accelerate through ShowNextLoc to NoState.
        doom.game.players[0].attackdown = false;
        doom.wi_ticker();
        assert_eq!(doom.wi.state, WiState::NOSTATE);
        // 10 tics of NoState -> WorldDone -> E1M2 loads.
        let mut t = 0;
        while doom.game.state == GameState::INTERMISSION && t < 50 {
            doom.game.players[0].cmd.buttons = 0;
            doom.wi_ticker();
            // G_Ticker's action loop runs WorldDone.
            if doom.game.action == GameAction::WORLDDONE {
                doom.do_world_done();
            }
            t = t + 1;
        }
        assert_eq!(doom.game.state, GameState::LEVEL);
        assert_eq!(doom.game.map, 2);
    }

    #[test]
    fn intermission_patches_resolve() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.do_completed();
        assert!(doom.wi.background.is_some());
        assert!(doom.wi.lnames.iter().all(|p| p.is_some()));
        assert!(doom.wi.num.iter().all(|p| p.is_some()));
        assert!(doom.wi.kills.is_some());
        assert!(doom.wi.items.is_some());
        assert!(doom.wi.finished.is_some());
        assert!(doom.wi.entering.is_some());
        assert!(doom.wi.timepatch.is_some());
        assert!(doom.wi.par.is_some());
        assert!(!doom.wi.anims.is_empty());
    }
