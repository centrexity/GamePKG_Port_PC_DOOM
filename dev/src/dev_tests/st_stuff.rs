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
    fn status_bar_patches_resolve() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.st_start();
        assert!(doom.st.sbar.is_some());
        assert!(doom.st.tallnum.iter().all(|p| p.is_some()));
        assert!(doom.st.shortnum.iter().all(|p| p.is_some()));
        assert!(doom.st.tallpercent.is_some());
        assert!(doom.st.sttminus.is_some());
        assert!(doom.st.arms_grey.iter().all(|p| p.is_some()));
        assert!(doom.st.keys.iter().all(|p| p.is_some()));
        assert!(doom.st.faces.iter().all(|p| p.is_some()));
    }

    #[test]
    fn status_bar_draws_health_ammo_and_face() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.st_start();
        doom.st_drawer(false);
        // The bar background (STBAR) covers rows 168..199:
        // the backscreen flat must be gone there.
        let mut flat_pixels = 0usize;
        let mut y: usize = 168;
        while y < 200 {
            let mut x: usize = 0;
            while x < 320 {
                if doom.video.frame[y * 320 + x] == 0 {
                    flat_pixels = flat_pixels + 1;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        // STBAR is mostly non-zero; the flat is uniform.
        // (The exact count is WAD-dependent; require the
        // rows to be mostly drawn, not blank.)
        assert!(flat_pixels < 320 * 32 / 2);
        // The face patch (STFST00, 24x29 at 143,168) drew
        // non-zero pixels in its box.
        let mut face_pixels = 0usize;
        let mut yy: usize = 168;
        while yy < 197 {
            let mut xx: usize = 143;
            while xx < 167 {
                if doom.video.frame[yy * 320 + xx] != 0 {
                    face_pixels = face_pixels + 1;
                }
                xx = xx + 1;
            }
            yy = yy + 1;
        }
        assert!(face_pixels > 50);
    }

    #[test]
    fn face_pain_offset_follows_health() {
        // Vanilla ST_calcPainOffset: 8 * ((100-health)*5
        // / 101) — the pain level only moves every ~20
        // health, so 80 is still pain level 0.
        let mut st = StatusBar::new();
        assert_eq!(calc_pain_offset(&mut st, 100), 0);
        assert_eq!(calc_pain_offset(&mut st, 80), 0);
        assert_eq!(calc_pain_offset(&mut st, 60), 8);
        assert_eq!(calc_pain_offset(&mut st, 40), 16);
        assert_eq!(calc_pain_offset(&mut st, 20), 24);
        assert_eq!(calc_pain_offset(&mut st, 1), 32);
        assert_eq!(calc_pain_offset(&mut st, 0), 32);
        // Cached while health is unchanged.
        assert_eq!(calc_pain_offset(&mut st, 0), 32);
    }

    #[test]
    fn face_goes_dead_at_zero_health() {
        let mut st = StatusBar::new();
        let mut plyr = GamePlayer::new();
        plyr.health = 0;
        let mobjs: Vec<Mobj> = Vec::new();
        update_face_widget(&mut st, &plyr, &mobjs);
        assert_eq!(st.face_index, ST_DEADFACE);
        assert_eq!(st.priority, 9);
    }

    #[test]
    fn face_goes_god_with_godmode() {
        let mut st = StatusBar::new();
        let mut plyr = GamePlayer::new();
        plyr.cheats = crate::p_user::CF_GODMODE;
        let mobjs: Vec<Mobj> = Vec::new();
        update_face_widget(&mut st, &plyr, &mobjs);
        assert_eq!(st.face_index, ST_GODFACE);
    }
