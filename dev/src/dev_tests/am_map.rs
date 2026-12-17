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
    fn automap_starts_and_draws_walls() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        // Render one frame first: the renderer marks the
        // lines it draws ML_MAPPED, which is what the
        // automap draws (vanilla marks them the same way).
        crate::r_main::render_player_view(&mut doom);
        assert!(!doom.game.automap_active);
        assert!(doom.am_responder(input::KEY_TAB));
        assert!(doom.game.automap_active);
        doom.am_drawer();
        // Walls drew non-zero pixels in the view rows.
        let mut nz = 0usize;
        let mut i: usize = 0;
        while i < 320 * 168 {
            if doom.video.frame[i] != 0 {
                nz = nz + 1;
            }
            i = i + 1;
        }
        assert!(nz > 100);
        // The status-bar rows are untouched by the map.
        let mut bar_nz = 0usize;
        let mut j: usize = 320 * 168;
        while j < 320 * 200 {
            if doom.video.frame[j] != 0 {
                bar_nz = bar_nz + 1;
            }
            j = j + 1;
        }
        assert_eq!(bar_nz, 0);
    }

    #[test]
    fn automap_follow_and_zoom_keys() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.am_responder(input::KEY_TAB);
        assert!(doom.am.followplayer);
        // 'f' toggles follow off.
        assert!(doom.am_responder(b'f'));
        assert!(!doom.am.followplayer);
        // '0' max-zooms, '0' again restores.
        let scale = doom.am.scale_mtof;
        assert!(doom.am_responder(b'0'));
        assert_eq!(doom.am.scale_mtof, doom.am.min_scale_mtof);
        assert!(doom.am_responder(b'0'));
        assert_eq!(doom.am.scale_mtof, scale);
        // 'g' toggles the grid, 'm' drops a mark, 'c'
        // clears it.
        assert!(doom.am_responder(b'g'));
        assert!(doom.am.grid);
        assert!(doom.am_responder(b'm'));
        assert_ne!(doom.am.markpoints[0].0, -1);
        assert!(doom.am_responder(b'c'));
        assert_eq!(doom.am.markpoints[0].0, -1);
        // Tab again stops the map.
        assert!(doom.am_responder(input::KEY_TAB));
        assert!(!doom.game.automap_active);
    }

    #[test]
    fn automap_clip_rejects_outside_lines() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::MEDIUM, 1, 1);
        doom.do_load_level();
        doom.am_responder(input::KEY_TAB);
        // A line far outside the window clips to None.
        let far = 100 * FRACUNIT;
        let clipped = Doom::am_clip_mline(&doom.am, far, far, far + 100, far + 100);
        assert!(clipped.is_none());
    }
