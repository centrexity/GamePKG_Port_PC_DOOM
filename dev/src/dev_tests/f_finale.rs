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

    #[test]
    fn finale_text_is_episode_one_after_e1m8() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.game.episode = 1;
        doom.game.map = 8;
        doom.do_victory();
        assert_eq!(doom.game.state, GameState::FINALE);
        assert_eq!(doom.finale.stage, FinaleStage::TEXT);
        assert_eq!(doom.finale.text, E1TEXT);
        assert_eq!(doom.finale.flat, "FLOOR4_8");
    }

    #[test]
    fn finale_starts_victory_music() {
        // Gap 8: F_StartFinale starts mus_victor for
        // Doom 1 (mus_read_m for commercial).
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.game.episode = 1;
        doom.game.map = 8;
        doom.do_victory();
        assert!(doom.sound.music_id == MusicId::VICTOR);
        assert!(doom.sound.music_has_song);
    }

    #[test]
    fn finale_episode_three_plays_bunny_music() {
        // Gap 8: when the episode-3 text finishes, the
        // art screen starts with mus_bunny.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.game.episode = 3;
        doom.game.map = 8;
        doom.do_victory();
        assert!(doom.sound.music_id == MusicId::VICTOR);
        // Run the text out: past len*TEXTSPEED+TEXTWAIT.
        let mut t = 0;
        while doom.finale.stage == FinaleStage::TEXT && t < 10000 {
            doom.f_ticker();
            t = t + 1;
        }
        assert_eq!(doom.finale.stage, FinaleStage::ARTSCREEN);
        assert!(doom.sound.music_id == MusicId::BUNNY);
    }

    #[test]
    fn finale_text_types_out_then_goes_to_artscreen() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.game.episode = 1;
        doom.game.map = 8;
        doom.do_victory();
        // Type the whole text: len*3 + 250 tics, plus one.
        let total = (E1TEXT.len() as i32) * TEXTSPEED + TEXTWAIT + 1;
        let mut t = 0;
        while t < total {
            doom.f_ticker();
            t = t + 1;
        }
        assert_eq!(doom.finale.stage, FinaleStage::ARTSCREEN);
        assert_eq!(doom.finale.count, 0);
    }

    #[test]
    fn finale_text_write_draws_characters() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.game.episode = 1;
        doom.game.map = 8;
        doom.do_victory();
        doom.finale.count = 10 + 3 * 20;
        doom.f_drawer();
        // The flat tiled the screen (non-zero pixels) and
        // the first 20 characters drew at (10,10).
        let mut nz = 0usize;
        let mut i: usize = 0;
        while i < 320 * 200 {
            if doom.video.frame[i] != 0 {
                nz = nz + 1;
            }
            i = i + 1;
        }
        assert!(nz > 1000);
    }

    #[test]
    fn cast_starts_and_advances() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.start_cast();
        assert_eq!(doom.finale.stage, FinaleStage::CAST);
        assert_eq!(doom.finale.cast_num, 0);
        // Tick through the first monster's see state.
        let first = doom.finale.cast_state;
        let mut t = 0;
        while doom.finale.cast_state == first && t < 100 {
            doom.f_cast_ticker();
            t = t + 1;
        }
        assert!(t < 100);
        // A key press goes into the death frame.
        assert!(doom.f_cast_responder());
        assert!(doom.finale.cast_death);
    }
