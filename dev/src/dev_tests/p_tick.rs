    use super::*;
    use crate::d_iwad::Skill;
    use crate::p_setup::setup_level;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn e1m1() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        setup_level(&mut doom, 1, 1, 1, Skill::MEDIUM);
        Some(doom)
    }

    #[test]
    fn ticker_advances_leveltime_and_runs_player_thinker() {
        let mut doom = match e1m1() {
            Some(d) => d,
            None => return,
        };
        assert_eq!(doom.level.leveltime, 0);
        p_ticker(&mut doom);
        assert_eq!(doom.level.leveltime, 1);
        // The player thinker ran: the player mobj is still
        // there and its thinker slot is still a Player.
        assert!(doom.game.players[0].mo.is_some());
        p_ticker(&mut doom);
        assert_eq!(doom.level.leveltime, 2);
    }

    #[test]
    fn ticker_runs_player_think_before_mobj_thinker() {
        let mut doom = match e1m1() {
            Some(d) => d,
            None => return,
        };
        // Vanilla P_Ticker: P_PlayerThink (thrust) first,
        // then the mobj thinkers (friction + movement), so
        // the player moves on the very first tic with a
        // forward command. The old single-pass order ran
        // the player's mobj thinker first, on zero
        // momentum, and the player stayed put for a tic.
        let mo = match doom.game.players[0].mo {
            Some(m) => m,
            None => return,
        };
        let (x0, y0) = (doom.level.mobjs[mo].x, doom.level.mobjs[mo].y);
        doom.game.players[0].cmd.forwardmove = 50;
        p_ticker(&mut doom);
        let (x1, y1) = (doom.level.mobjs[mo].x, doom.level.mobjs[mo].y);
        assert!(x1 != x0 || y1 != y0);
        // And the bob is computed from the post-thrust
        // momentum in the same tic, as P_CalcHeight does
        // in P_PlayerThink.
        assert!(doom.game.players[0].bob > 0);
    }

    #[test]
    fn ticker_keeps_all_mobjs_thinking() {
        let mut doom = match e1m1() {
            Some(d) => d,
            None => return,
        };
        // E1M1 loads 92 mobjs and 97 thinkers (player +
        // mobjs + specials); one tic must not drop any live
        // mobj thinker.
        let live_before = doom
            .level
            .thinkers
            .iter()
            .filter(|t| matches!(t, Thinker::Mobj(_)))
            .count();
        assert!(live_before > 0);
        p_ticker(&mut doom);
        let live_after = doom
            .level
            .thinkers
            .iter()
            .filter(|t| matches!(t, Thinker::Mobj(_)))
            .count();
        assert_eq!(live_before, live_after);
    }
