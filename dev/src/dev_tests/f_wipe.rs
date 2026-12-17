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
    fn wipe_melt_finishes_and_shows_end_screen() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Start screen all 1s, end screen all 2s.
        doom.video.clear(1);
        doom.wipe_begin();
        doom.video.clear(2);
        // wipe_end_and_step runs the melt to completion in
        // the same call (the synchronous display design):
        // afterwards the wipe is inactive and the frame is
        // the end screen.
        doom.wipe_end_and_step();
        assert!(!doom.wipe.active);
        assert!(doom.video.frame.iter().all(|&p| p == 2));
        // The melt itself takes many steps: drive it by
        // hand (begin, set the end screen, step) and count.
        doom.video.clear(1);
        doom.wipe_begin();
        doom.wipe.end = vec![2u8; 320 * 200];
        let mut steps = 0;
        while steps < 500 {
            if doom.wipe_step() {
                break;
            }
            steps = steps + 1;
        }
        assert!(steps > 1 && steps < 500);
        assert!(doom.video.frame.iter().all(|&p| p == 2));
    }

    #[test]
    fn wipe_columns_start_non_positive() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.wipe_begin();
        assert!(doom.wipe.y.iter().all(|&y| y <= 0 && y >= -15));
    }

    #[test]
    fn wipe_begin_consumes_320_m_random_calls() {
        // C's wipe_initMelt fills y[] over the full 320
        // width (1 + 319 M_Random calls) though only the
        // first 160 columns are used by wipe_doMelt. The
        // guest must consume the same count or the
        // M_Random stream drifts from vanilla (the
        // status-bar face picks a random direction from
        // it every 17 tics — the E1M5 idle t24 face was
        // wrong with 160 calls and matches with 320).
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let before = doom.random.index;
        doom.wipe_begin();
        let consumed = (doom.random.index + 256 - before) % 256;
        assert_eq!(consumed, 320 % 256);
    }

    #[test]
    fn live_wipe_steps_incrementally_and_matches_end_screen() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.live_wipe = true;
        doom.video.clear(11);
        doom.wipe_begin();
        doom.video.clear(22);
        doom.wipe_end_begin();
        assert!(doom.wipe.active);
        // Immediately after wipe_end_begin the start screen is restored.
        assert!(doom.video.frame.iter().all(|&p| p == 11));
        let mut steps = 0;
        while doom.wipe.active && steps < 500 {
            if doom.wipe_step() {
                doom.wipe.active = false;
            }
            steps = steps + 1;
        }
        assert!(!doom.wipe.active);
        assert!(steps > 1 && steps < 500);
        assert!(doom.video.frame.iter().all(|&p| p == 22));
    }

    #[test]
    fn wipe_melt_slides_old_screen_downward() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Fill start screen with row index (y % 200) so we can verify downward shift.
        for y in 0..200 {
            for x in 0..320 {
                doom.video.frame[y * 320 + x] = (y as u8).wrapping_add(10);
            }
        }
        doom.wipe_begin();
        // Force column 0 to start at y=0 so its first step shifts by dy=1 (y2=1).
        doom.wipe.y[0] = 0;
        doom.wipe.end = vec![250u8; 320 * 200];
        let done = doom.wipe_step();
        assert!(!done);
        assert_eq!(doom.wipe.y[0], 1);
        // Row 0 of column 0 now shows the end screen (250).
        assert_eq!(doom.video.frame[0], 250);
        // Row 1 of column 0 now shows row 0 of the old start screen (10), slid down by 1.
        assert_eq!(doom.video.frame[320], 10);
        // Row 10 of column 0 shows row 9 of the old start screen (19).
        assert_eq!(doom.video.frame[10 * 320], 19);
    }
