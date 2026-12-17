    use super::*;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    // A Doom without the title started (the -playdemo path):
    // a demo deferred before the first tic is not clobbered
    // by the attract advance.
    fn real_doom_no_title() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // Build a Doom directly from a Wad (Doom::from_wad is the
    // testable half of Doom::new; see doom.rs).
    fn demo_header(doom: &Doom, name: &str) -> [u8; 13] {
        let idx = doom.wad.find_str(name).expect("demo lump");
        let data = doom.wad.lump_data(idx);
        let mut h: [u8; 13] = [0u8; 13];
        let mut i: usize = 0;
        while i < 13 {
            h[i] = data[i];
            i = i + 1;
        }
        h
    }

    #[test]
    fn demo_headers_match_the_wad() {
        let doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // DEMO1: v1.9, skill hard (3), E1M5, single player.
        let h1 = demo_header(&doom, "DEMO1");
        assert_eq!(h1[0], 109);
        assert_eq!(h1[1], 3);
        assert_eq!(h1[2], 1);
        assert_eq!(h1[3], 5);
        assert_eq!(h1[4], 0);
        assert_eq!(h1[8], 0);
        assert_eq!([h1[9], h1[10], h1[11], h1[12]], [1, 0, 0, 0]);
        // DEMO2: E2M2. DEMO3: E3M5.
        let h2 = demo_header(&doom, "DEMO2");
        assert_eq!((h2[2], h2[3]), (2, 2));
        let h3 = demo_header(&doom, "DEMO3");
        assert_eq!((h3[2], h3[3]), (3, 5));
    }

    #[test]
    fn build_ticcmd_moves_and_turns() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Forward only.
        doom.keys.set(input::KEY_UPARROW, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.forwardmove, 0x19);
        assert_eq!(cmd.sidemove, 0);
        assert_eq!(cmd.angleturn, 0);
        assert_eq!(cmd.buttons, 0);
        // Run (shift) doubles the move.
        doom.keys.set(input::KEY_RSHIFT, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.forwardmove, 0x32);
        doom.keys.set(input::KEY_RSHIFT, false);
        // Turning: left adds angleturn (slow turn first:
        // ANGLETURN[2] = 320 while turnheld < 6).
        doom.keys.set(input::KEY_UPARROW, false);
        doom.keys.set(input::KEY_LEFTARROW, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.angleturn, 320);
        // Strafe + left moves sideways instead of turning.
        doom.keys.set(input::KEY_RALT, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.sidemove, -0x18);
        assert_eq!(cmd.angleturn, 0);
        doom.keys.set(input::KEY_RALT, false);
        // Fire / use buttons.
        doom.keys.set(input::KEY_LEFTARROW, false);
        doom.keys.set(input::KEY_FIRE, true);
        doom.keys.set(input::KEY_USE, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.buttons & BT_ATTACK, BT_ATTACK);
        assert_eq!(cmd.buttons & BT_USE, BT_USE);
        // Weapon key '3' selects weapon 2 (0-based).
        doom.keys.set(input::KEY_FIRE, false);
        doom.keys.set(input::KEY_USE, false);
        doom.keys.set(b'3', true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.buttons & BT_CHANGE, BT_CHANGE);
        assert_eq!((cmd.buttons >> BT_WEAPONSHIFT) & 7, 2);
    }

    #[test]
    fn turn_accelerates_after_slow_turn_tics() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.keys.set(input::KEY_LEFTARROW, true);
        // Tics 1..5: slow turn (320). Tic 6: full turn (640).
        let mut i: i32 = 0;
        while i < 5 {
            let cmd = doom.build_ticcmd();
            assert_eq!(cmd.angleturn, 320);
            i = i + 1;
        }
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.angleturn, 640);
        // The counter only resets when no turn key is held:
        // switching directly from left to right stays fast.
        doom.keys.set(input::KEY_LEFTARROW, false);
        doom.keys.set(input::KEY_RIGHTARROW, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.angleturn, -640);
        // Release both keys for one tic: the counter resets,
        // so the next turn is slow again.
        doom.keys.set(input::KEY_RIGHTARROW, false);
        let _ = doom.build_ticcmd();
        doom.keys.set(input::KEY_RIGHTARROW, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.angleturn, -320);
    }

    #[test]
    fn demo1_plays_and_ends_at_the_marker() {
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_play_demo("demo1");
        // First tick: the demo starts (E1M5, skill hard).
        doom.tick();
        assert!(doom.game.demo_playback);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 5);
        assert!(doom.game.skill == Skill::HARD);
        assert!(doom.game.state == GameState::LEVEL);
        // DEMO1 is 1710 tics; run past the end. The demo must
        // end exactly at the marker and advance the attract
        // sequence. This run has no title, so demosequence
        // starts at -1 and the next step is TITLEPIC (0).
        let mut n: u32 = 0;
        while n < 1800 {
            doom.tick();
            n = n + 1;
        }
        assert!(!doom.game.demo_playback);
        assert_eq!(doom.game.demosequence, 0);
        assert!(doom.game.state == GameState::DEMOSCREEN);
        assert_eq!(doom.game.pagename, [b'T', b'I', b'T', b'L', b'E', b'P', b'I', b'C']);
        assert_eq!(doom.game.demo_tics, 1710);
    }

    #[test]
    fn demo_playback_is_deterministic() {
        let run = |mut doom: Doom, n: u32| -> (u32, u32, u32) {
            doom.defer_play_demo("demo1");
            let mut i: u32 = 0;
            while i < n {
                doom.tick();
                i = i + 1;
            }
            (doom.game.demo_hash, doom.game.demo_tics, doom.sim_hash())
        };
        let a = match real_doom_no_title() {
            Some(d) => run(d, 1800),
            None => return,
        };
        let b = match real_doom_no_title() {
            Some(d) => run(d, 1800),
            None => return,
        };
        assert_eq!(a, b);
        assert_eq!(a.1, 1710);
        // demo_hash hashes only the demo ticcmd bytes, so it
        // must not move when the sim lands (Phase 2 baseline).
        assert_eq!(a.0, 0x050fe17d);
        // sim_hash is the sim baseline: it pins the live sim
        // state at the end of DEMO1. The sight fix (BSP
        // P_CheckSight, t970) moved it from 0x95979807:
        // the demo now follows vanilla's P_Random stream
        // for the full 1710 tics, so the demo player dies
        // at tic 626, reborns at 629, and dies again
        // before the end (health 0, armor 35, 18 kills).
        assert_eq!(a.2, 0x49585b58);
    }

    // The --play script from doom-dev, driven through Doom
    // directly. Same segments, same idle/settle tic pattern
    // as main.rs. Pins the sim-remediation scripted-play
    // end state.
    #[test]
    fn scripted_play_e1m1() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                _ => None,
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        let script = "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,RIGHT:29,UP:30,USE:2,UP:50,FIRE:60,UP:30,FIRE:60,FIRE:90";
        let mut si: usize = 0;
        while si < script.len() {
            // Split one "KEYS:COUNT" segment.
            let mut comma: usize = si;
            while comma < script.len() && script.as_bytes()[comma] != b',' {
                comma = comma + 1;
            }
            let seg = &script[si..comma];
            let mut colon: usize = 0;
            while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                colon = colon + 1;
            }
            let keys = &seg[..colon];
            let mut count: u32 = 0;
            let mut ci: usize = colon + 1;
            while ci < seg.len() {
                count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                ci = ci + 1;
            }
            // Hold the keys for `count` tics.
            let mut ki: usize = 0;
            while ki < keys.len() {
                let mut plus: usize = ki;
                while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                    plus = plus + 1;
                }
                if let Some(k) = play_keys(&keys[ki..plus]) {
                    doom.keys.set(k, true);
                }
                ki = plus + 1;
            }
            let mut t: u32 = 0;
            while t < count {
                doom.tick();
                t = t + 1;
            }
            // Release and give the key-up one idle tic.
            let mut ki: usize = 0;
            while ki < keys.len() {
                let mut plus: usize = ki;
                while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                    plus = plus + 1;
                }
                if let Some(k) = play_keys(&keys[ki..plus]) {
                    doom.keys.set(k, false);
                }
                ki = plus + 1;
            }
            doom.tick();
            si = comma + 1;
        }
        let mut t: u32 = 0;
        while t < 5 {
            doom.tick();
            t = t + 1;
        }
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        // Measured end state (sight fix, BSP P_CheckSight):
        // the player moved from (1056,-3616) to
        // (1973,-2573), picked up the armor bonus, opened
        // the courtyard door, fired 11 shots, killed one
        // trooper, and took more damage than the old
        // diverged sim (86 hp; the 1 armor point absorbed
        // part of it). Monsters now see the player as
        // vanilla does, so the combat plays out
        // differently from the pre-fix 95 hp end state.
        assert_eq!(doom.level.leveltime, 742);
        assert_eq!(x, 1973);
        assert_eq!(y, -2573);
        assert_eq!(p.health, 86);
        assert_eq!(p.armorpoints, 0);
        assert_eq!(p.ammo[0], 39);
        assert_eq!(p.killcount, 1);
        assert_eq!(doom.level.totalkills, 6);
        assert_eq!(p.itemcount, 1);
        assert_eq!(doom.level.totalitems, 37);
        assert_eq!(doom.sim_hash(), 0xd99ace1c);
    }

    // E1M1 exit -> intermission -> E1M2, driven by the
    // --play script from doom-dev (drive26). Pins the live
    // level completion: a real walk to the exit switch
    // (linedef 330, special 11), USEd from the exit room,
    // the intermission tallying the level totals, then
    // FIRE taps accelerating StatCount -> ShowNextLoc ->
    // NoState -> WorldDone and the player running north
    // in E1M2. No cheats.
    #[test]
    fn e1m1_exit_to_e1m2() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                doom.tick();
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        // Part 1: the walk to the exit switch and USE it.
        // Ends in the exit room facing west; the final
        // USE triggers the exit.
        run_script(
            &mut doom,
            "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,UP:10,RIGHT:28,UP+RUN:30,USE:2,UP+RUN:40,RIGHT:28,UP+RUN:7,LEFT:28,UP+RUN:60,UP+RUN:6,RIGHT:28,UP+RUN:6,LEFT:28,UP+RUN:15,RIGHT:28,STRAFE_R+UP+RUN:25,UP+RUN:40,UP+RUN:30,LEFT:28,UP+RUN:15,RIGHT:28,UP+RUN:35,USE:2,UP+RUN:45,FIRE:80,UP+RUN:25,USE:2,UP+RUN:35,RIGHT:28,UP:4,USE:2,UP:8,USE:2",
        );
        assert!(doom.game.state == GameState::INTERMISSION);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 1);
        assert_eq!(doom.level.leveltime, 1187);
        let p = &doom.game.players[doom.game.console_player];
        assert_eq!(p.health, 40);
        assert_eq!(p.killcount, 1);
        assert_eq!(doom.level.totalkills, 6);
        assert_eq!(p.itemcount, 2);
        assert_eq!(doom.level.totalitems, 37);
        // Part 2: FIRE taps accelerate the intermission
        // (the UP key alone does not: only ATTACK/USE
        // edges set acceleratestage), then the player runs
        // north in E1M2.
        run_script(
            &mut doom,
            "FIRE:2,UP:30,FIRE:2,UP:30,FIRE:2,UP:30,UP+RUN:40",
        );
        let mut t: u32 = 0;
        while t < 5 {
            doom.tick();
            t = t + 1;
        }
        assert!(doom.game.state == GameState::LEVEL);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 2);
        assert_eq!(doom.level.leveltime, 69);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -32);
        assert_eq!(y, 521);
        assert_eq!(p.health, 40);
        assert_eq!(p.armorpoints, 0);
        assert_eq!(p.ammo[0], 44);
        assert_eq!(p.ammo[1], 8);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 41);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 42);
        assert_eq!(doom.sim_hash(), 0x4fb79c79);
    }


    #[test]
    fn e1m2_exit_to_e1m3() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                // Weapon selects are raw ASCII bytes (the guest
                // reads them as BT_CHANGE); the drive records
                // them as "3:1". Without these the replay would
                // fight the whole level with the pistol.
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                doom.tick();
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        // Part 1: the E1M1 exit (same script as
        // e1m1_exit_to_e1m2). Ends in the intermission.
        run_script(
            &mut doom,
            "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,UP:10,RIGHT:28,UP+RUN:30,USE:2,UP+RUN:40,RIGHT:28,UP+RUN:7,LEFT:28,UP+RUN:60,UP+RUN:6,RIGHT:28,UP+RUN:6,LEFT:28,UP+RUN:15,RIGHT:28,STRAFE_R+UP+RUN:25,UP+RUN:40,UP+RUN:30,LEFT:28,UP+RUN:15,RIGHT:28,UP+RUN:35,USE:2,UP+RUN:45,FIRE:80,UP+RUN:25,USE:2,UP+RUN:35,RIGHT:28,UP:4,USE:2,UP:8,USE:2",
        );
        assert!(doom.game.state == GameState::INTERMISSION);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 1);
        assert_eq!(doom.level.leveltime, 1187);
        let p = &doom.game.players[doom.game.console_player];
        assert_eq!(p.health, 40);
        assert_eq!(p.killcount, 1);
        assert_eq!(doom.level.totalkills, 6);
        assert_eq!(p.itemcount, 2);
        assert_eq!(doom.level.totalitems, 37);
        // Part 2: FIRE taps only (no UP keys) accelerate the
        // intermission, so the drive starts in E1M2 at the
        // spawn, not walked north by a trailing UP segment.
        run_script(&mut doom, "FIRE:2,FIRE:2,FIRE:2,FIRE:2,FIRE:2,FIRE:2");
        assert!(doom.game.state == GameState::LEVEL);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 2);
        assert_eq!(doom.level.leveltime, 1);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -32);
        assert_eq!(y, -240);
        assert_eq!(p.health, 40);
        assert_eq!(p.armorpoints, 0);
        assert_eq!(p.ammo[0], 44);
        assert_eq!(p.ammo[1], 8);
        assert_eq!(doom.sim_hash(), 0xb0121a3e);
        // Part 3: the recorded E1M2 drive (v2) — soulsphere
        // detour first (green armor + medikit, the tag-5 switch,
        // then around the south end of the x=1568/1584 walls to
        // the soulsphere at (1920,352): 40 -> 148), then the
        // shotgun, the red key, the red door, the west staircase,
        // the tag-11 lift, the tag-12 switch, the north staircase,
        // the exit lifts, and the exit switch. Ends in the
        // intermission at 99 health / 45 armor (was 33 / 29).
        run_script(&mut doom, "3:1,USE:2,:30,:30,RIGHT:13,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:12,FIRE:12,LEFT:9,FIRE:12,FIRE:12,LEFT:11,UP+RUN:8,UP+RUN:5,UP+RUN:3,USE:2,:30,:30,RIGHT:26,FIRE:12,FIRE:12,RIGHT:30,RIGHT:18,UP+RUN:4,UP+RUN:3,RIGHT:13,RIGHT:19,UP+RUN:3,UP+RUN:3,LEFT:9,LEFT:15,UP+RUN:2,UP+RUN:2,USE:2,:30,RIGHT:11,UP+RUN:2,UP+RUN:2,RIGHT:11,UP+RUN:4,RIGHT:9,RIGHT:14,UP+RUN:7,UP+RUN:4,RIGHT:30,RIGHT:20,UP+RUN:7,UP+RUN:3,RIGHT:30,RIGHT:13,UP+RUN:10,UP+RUN:5,LEFT:12,USE:2,:30,:30,LEFT:30,LEFT:16,UP+RUN:12,UP+RUN:8,USE:2,:30,:30,UP+RUN:2,USE:2,:30,:30,LEFT:14,UP+RUN:5,UP+RUN:3,RIGHT:30,RIGHT:19,UP+RUN:12,UP+RUN:12,UP+RUN:12,RIGHT:7,UP+RUN:12,RIGHT:8,RIGHT:30,RIGHT:15,UP+RUN:12,UP+RUN:9,LEFT:27,LEFT:26,UP+RUN:9,RIGHT:7,RIGHT:12,RIGHT:14,UP+RUN:2,LEFT:14,UP+RUN:9,UP+RUN:4,USE:2,:30,:40,RIGHT:8,UP+RUN:7,LEFT:9,LEFT:8,UP+RUN:5,UP+RUN:3,UP+RUN:5,RIGHT:11,RIGHT:30,RIGHT:13,UP+RUN:4,UP+RUN:2,USE:2,:30,:40,LEFT:30,UP+RUN:4,UP+RUN:3,RIGHT:8,UP+RUN:4,UP+RUN:4,USE:2,:30,UP+RUN:4,RIGHT:7,USE:2,:30,:40,UP+RUN:4,UP+RUN:4,USE:2,:30,LEFT:12,UP+RUN:4,UP+RUN:3,USE:2,:30,:40,LEFT:30,LEFT:26,UP+RUN:5,UP+RUN:3,RIGHT:9,USE:2,:30,:40,RIGHT:30,UP+RUN:2,LEFT:24,LEFT:10,UP+RUN:3,UP+RUN:2,RIGHT:11,USE:2,:30,:40,LEFT:26,UP+RUN:5,UP+RUN:3,LEFT:10,RIGHT:14,UP+RUN:6,RIGHT:9,RIGHT:10,LEFT:23,UP+RUN:9,UP+RUN:6,LEFT:8,LEFT:11,LEFT:9,UP+RUN:2,RIGHT:18,RIGHT:30,RIGHT:11,UP+RUN:12,UP+RUN:6,USE:2,:30,:30,LEFT:30,LEFT:16,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:4,USE:2,:30,:30,RIGHT:11,UP+RUN:2,LEFT:8,UP+RUN:4,UP+RUN:2,RIGHT:9,RIGHT:7,UP+RUN:2,UP+RUN:7,UP+RUN:2,LEFT:9,UP+RUN:6,UP+RUN:3,UP+RUN:5,UP+RUN:5,UP+RUN:4,LEFT:18,LEFT:16,UP+RUN:7,UP+RUN:4,UP+RUN:5,UP+RUN:5,UP+RUN:4,UP+RUN:5,UP+RUN:3,UP+RUN:4,LEFT:27,LEFT:7,UP+RUN:12,LEFT:13,RIGHT:16,FIRE:12,UP+RUN:12,UP+RUN:12,RIGHT:30,RIGHT:24,UP+RUN:12,UP+RUN:12,FIRE:12,LEFT:18,LEFT:13,UP+RUN:2,UP+RUN:6,UP+RUN:3,UP+RUN:5,UP+RUN:5,UP+RUN:5,UP+RUN:4,UP+RUN:4,USE:2,:30,:30,RIGHT:26,UP+RUN:4,UP+RUN:3,USE:2,:30,:30,LEFT:30,LEFT:14,UP+RUN:3,RIGHT:15,RIGHT:8,UP+RUN:3,UP+RUN:2,LEFT:30,LEFT:20,UP+RUN:7,UP+RUN:4,RIGHT:11,LEFT:7,FIRE:12,LEFT:12,LEFT:10,FIRE:12,LEFT:24,UP+RUN:12,UP+RUN:12,UP+RUN:12,RIGHT:30,RIGHT:23,UP+RUN:10,UP+RUN:5,LEFT:25,UP+RUN:12,UP+RUN:12,UP+RUN:12,LEFT:9,UP+RUN:7,LEFT:16,LEFT:30,UP+RUN:5,UP+RUN:3,UP+RUN:12,LEFT:7,UP+RUN:12,UP+RUN:12,UP+RUN:9,LEFT:28,UP+RUN:12,LEFT:8,UP+RUN:12,UP+RUN:11,USE:2,:30,:30,LEFT:30,LEFT:18,UP+RUN:12,UP+RUN:9,USE:2,:30,:30,RIGHT:30,RIGHT:15,UP+RUN:3,RIGHT:8,FIRE:12,LEFT:21,UP+RUN:4,UP+RUN:2,RIGHT:25,UP+RUN:12,RIGHT:12,RIGHT:19,RIGHT:11,UP+RUN:3,UP+RUN:2,LEFT:30,LEFT:15,UP+RUN:5,UP+RUN:3,UP+RUN:6,UP+RUN:2,UP+RUN:5,UP+RUN:5,UP+RUN:4,UP+RUN:4,USE:2,:30,:30,USE:2,:30,:30,RIGHT:18,UP+RUN:2,LEFT:10,UP+RUN:4,UP+RUN:2,LEFT:11,UP+RUN:9,LEFT:9,RIGHT:17,UP+RUN:12,UP+RUN:12,UP+RUN:12,FIRE:12,UP+RUN:8,LEFT:10,RIGHT:10,UP+RUN:12,UP+RUN:12,LEFT:30,LEFT:26,FIRE:12,RIGHT:22,UP+RUN:3,UP+RUN:2,RIGHT:14,UP+RUN:12,UP+RUN:12,USE:2,:30,:30,FIRE:12,RIGHT:30,UP+RUN:12,RIGHT:7,UP+RUN:5,RIGHT:8,USE:2,:30,:30,LEFT:17,UP+RUN:2,UP+RUN:5,LEFT:7,UP+RUN:12,UP+RUN:12,UP+RUN:12,RIGHT:9,FIRE:12,LEFT:8,FIRE:12,FIRE:12,UP+RUN:12,UP+RUN:12,RIGHT:9,RIGHT:16,RIGHT:19,UP+RUN:3,UP+RUN:2,LEFT:30,LEFT:18,UP+RUN:6,UP+RUN:3,RIGHT:9,RIGHT:11,FIRE:12,UP+RUN:5,RIGHT:8,FIRE:12,RIGHT:9,UP+RUN:4,UP+RUN:3,RIGHT:11,FIRE:12,UP+RUN:3,UP+RUN:5,UP+RUN:2,LEFT:8,UP+RUN:3,UP+RUN:5,UP+RUN:5,UP+RUN:3,RIGHT:9,RIGHT:22,RIGHT:8,UP+RUN:6,UP+RUN:4,LEFT:27,UP+RUN:12,UP+RUN:12,LEFT:7,UP+RUN:8,LEFT:12,LEFT:30,LEFT:12,UP+RUN:5,UP+RUN:3,USE:2,:30,:40,RIGHT:30,RIGHT:23,UP+RUN:12,UP+RUN:8,LEFT:9,LEFT:30,LEFT:10,UP+RUN:3,USE:2,:30,:40,RIGHT:30,RIGHT:18,FIRE:12,UP+RUN:5,UP+RUN:3,USE:2,:30,:40,LEFT:11,FIRE:12,RIGHT:13,FIRE:12,FIRE:12,LEFT:12,FIRE:12,UP+RUN:6,UP+RUN:4,RIGHT:9,RIGHT:30,RIGHT:19,UP+RUN:12,UP+RUN:6,LEFT:29,LEFT:12,UP+RUN:10,RIGHT:7,UP+RUN:6,RIGHT:9,LEFT:30,UP+RUN:12,UP+RUN:12,LEFT:22,RIGHT:29,USE:2,:30,:30,USE:2,:30,:30,LEFT:30,UP+RUN:10,UP+RUN:5,USE:2,:30,:30,RIGHT:21,UP+RUN:3,UP+RUN:2,RIGHT:13,UP+RUN:9,RIGHT:7,UP+RUN:5,RIGHT:11,RIGHT:14,UP+RUN:11,UP+RUN:5,UP+RUN:12,LEFT:8,UP+RUN:3,RIGHT:10,UP+RUN:6,UP+RUN:4,RIGHT:8,RIGHT:8,RIGHT:11,RIGHT:11,UP+RUN:2,LEFT:22,LEFT:8,UP+RUN:4,UP+RUN:3,UP+RUN:6,LEFT:8,LEFT:15,LEFT:17,UP+RUN:5,UP+RUN:3,RIGHT:16,RIGHT:13,UP+RUN:4,UP+RUN:3,UP+RUN:6,UP+RUN:2,USE:2,:30,:30,LEFT:9,UP+RUN:10,UP+RUN:4,USE:2,:30,:30,RIGHT:19,LEFT:9,FIRE:12,FIRE:12,LEFT:7,RIGHT:10,RIGHT:7,FIRE:12,UP+RUN:2,LEFT:8,LEFT:21,RIGHT:8,FIRE:12,RIGHT:24,LEFT:8,FIRE:12,LEFT:24,RIGHT:19,RIGHT:8,FIRE:12,LEFT:24,UP+RUN:10,UP+RUN:6,LEFT:12,LEFT:12,UP+RUN:4,UP+RUN:3,USE:2,:30,:40,RIGHT:30,RIGHT:16,UP+RUN:12,UP+RUN:9,RIGHT:17,RIGHT:15,UP+RUN:2,USE:2,:30,:40,LEFT:30,LEFT:18,UP+RUN:2,RIGHT:10,UP+RUN:4,UP+RUN:4,USE:2,:30,UP+RUN:4,UP+RUN:4,STRAFE_L+UP+RUN:15,RIGHT:27,UP+RUN:8,UP+RUN:6,LEFT:12,LEFT:9,UP+RUN:6,UP+RUN:4,LEFT:10,LEFT:8,UP+RUN:4,UP+RUN:3,RIGHT:9,USE:2,:30");
        assert!(doom.game.state == GameState::INTERMISSION);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 2);
        assert_eq!(doom.level.leveltime, 8205);
        let p = &doom.game.players[doom.game.console_player];
        assert_eq!(p.health, 99);
        assert_eq!(p.armorpoints, 45);
        assert_eq!(p.ammo[0], 129);
        assert_eq!(p.ammo[1], 14);
        assert_eq!(p.killcount, 21);
        assert_eq!(doom.level.totalkills, 41);
        assert_eq!(p.itemcount, 3);
        assert_eq!(doom.level.totalitems, 42);
        assert_eq!(p.secretcount, 2);
        assert_eq!(doom.level.totalsecret, 6);
        // Part 4: FIRE taps accelerate the intermission into
        // E1M3, then the final wait from the drive.
        run_script(&mut doom, "FIRE:2,FIRE:2,FIRE:2,FIRE:2,FIRE:2,FIRE:2");
        assert!(doom.game.state == GameState::LEVEL);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 3);
        assert_eq!(doom.level.leveltime, 1);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -1472);
        assert_eq!(y, -3344);
        assert_eq!(p.health, 99);
        assert_eq!(p.armorpoints, 45);
        assert_eq!(p.ammo[0], 129);
        assert_eq!(p.ammo[1], 14);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 74);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 95);
        assert_eq!(doom.sim_hash(), 0x41372013);
        run_script(&mut doom, ":40");
        assert_eq!(doom.level.leveltime, 42);
        assert_eq!(doom.sim_hash(), 0x7b658eb7);
    }

    // E1M1 -> E1M5 full recorded playthrough (drive v115):
    // E1M3 completed by the per-tic combat mode (room-clear
    // at the yellow-key fight, combat-go route, blue key,
    // stairs, exit switch) and E1M4 likewise (chaingun, blue
    // key with tag-1 door re-triggers, yellow key, platform
    // switch, exit). Raw segments "!KEYS:COUNT" are exactly
    // COUNT tics with no trailing idle tic (combat controller
    // output); ordinary segments keep the idle tic. No cheats.
    #[test]
    fn e1m3_e1m4_exit_to_e1m5() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        run_script(&mut doom, include_str!("../../playthrough/playthrough_e1m1_e1m5.txt"));
        assert!(doom.game.state == GameState::LEVEL);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 5);
        assert_eq!(doom.level.leveltime, 42);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -224);
        assert_eq!(y, -624);
        assert_eq!(p.health, 24);
        assert_eq!(p.armorpoints, 93);
        assert_eq!(p.ammo[0], 239);
        assert_eq!(p.ammo[1], 43);
        assert_eq!(p.ammo[2], 20);
        assert_eq!(p.ammo[3], 1);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 91);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 29);
        assert_eq!(doom.sim_hash(), 0x81437bab);
    }

    // E1M1 -> E1M6 full recorded playthrough (drive v174):
    // E1M5 completed live, no cheats. The west-pit crossing
    // was beaten by triggering the closet doors (ld 191/192)
    // and clearing the funnel from a chokepoint anchor, then
    // the far-west secret detour (radsuit, chainsaw,
    // soulsphere) before the push-go (Z) nukage crossing to
    // switch ld 189; east stairs, sector-99 medikit detour,
    // sector-100 north strip, blue key, blue door, sector
    // 106 medikits, exit switch ld 409. E1M5 exit leveltime
    // 19664, kills 91/91. Raw segments "!KEYS:COUNT" are
    // exactly COUNT tics with no trailing idle tic.
    #[test]
    fn e1m5_exit_to_e1m6() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        run_script(&mut doom, include_str!("../../playthrough/playthrough_e1m1_e1m6.txt"));
        assert!(doom.game.state == GameState::LEVEL);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 6);
        assert_eq!(doom.level.leveltime, 62);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, 32);
        assert_eq!(y, -1376);
        assert_eq!(p.health, 44);
        assert_eq!(p.armorpoints, 52);
        assert_eq!(p.ammo[0], 153);
        assert_eq!(p.ammo[1], 84);
        assert_eq!(p.ammo[2], 20);
        assert_eq!(p.ammo[3], 3);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 118);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 99);
        assert_eq!(doom.sim_hash(), 0xfc553ed1);
    }


    // E1M1 -> E1M7 full recorded playthrough (drive w26):
    // E1M6 completed live, no cheats: red key first (blue
    // key is behind the red door), megaarmor via the nukage
    // and the south return loop, blue door east, switch
    // ld 438 in sector 221 (opens tag-4 door 242), yellow
    // key, rocket launcher sector 190, lift + yellow door,
    // switch ld 822 sector 51, sector-20 trigger/retreat
    // cycles, switch ld 599, spectre pit, exit switch
    // ld 627. E1M6 kills 113/118, exit leveltime 26657.
    // Raw segments "!KEYS:COUNT" are exactly COUNT tics
    // with no trailing idle tic.
    #[test]
    fn e1m6_exit_to_e1m7() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        run_script(&mut doom, include_str!("../../playthrough/playthrough_e1m1_e1m7.txt"));
        assert!(doom.game.state == GameState::LEVEL);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 7);
        assert_eq!(doom.level.leveltime, 62);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, 96);
        assert_eq!(y, 528);
        assert_eq!(p.health, 61);
        assert_eq!(p.armorpoints, 16);
        assert_eq!(p.ammo[0], 89);
        assert_eq!(p.ammo[1], 99);
        assert_eq!(p.ammo[2], 60);
        assert_eq!(p.ammo[3], 19);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 84);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 84);
        assert_eq!(doom.sim_hash(), 0x0c4c6960);
    }


    // E1M1 -> E1M8 full recorded playthrough (drive x25):
    // E1M7 completed live, no cheats: yellow key first
    // (lift sector 23, east strip sector 27), yellow door
    // 39 south, sector-116 trigger/retreat vs the plat
    // shotguys, red key via lift sector 70, medikit sector
    // 12, blue key through the red door (grabbed from below
    // the platform), blue door, south route 85/86/144/87
    // to switch ld 762 (opens door 104), exit switch
    // ld 810. E1M7 kills 78/84, exit leveltime 22665.
    // Raw segments "!KEYS:COUNT" are exactly COUNT tics
    // with no trailing idle tic.
    #[test]
    fn e1m7_exit_to_e1m8() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        run_script(&mut doom, include_str!("../../playthrough/playthrough_e1m1_e1m8.txt"));
        assert!(doom.game.state == GameState::LEVEL);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 8);
        assert_eq!(doom.level.leveltime, 62);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -128);
        assert_eq!(y, -224);
        assert_eq!(p.health, 77);
        assert_eq!(p.armorpoints, 64);
        assert_eq!(p.ammo[0], 72);
        assert_eq!(p.ammo[1], 100);
        assert_eq!(p.ammo[2], 60);
        assert_eq!(p.ammo[3], 19);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 27);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 3);
        assert_eq!(doom.sim_hash(), 0xe27f9bbe);
    }


    // E1M1 -> FINALE full recorded playthrough (drive y13):
    // E1M8 completed live, no cheats: switch ld 141,
    // demon-pit room-clear, soulsphere sector 24, sector
    // 32 medikit/green armor, corridor lift, baron doors
    // triggered then corridor-mouth funnel with boss
    // range-keeping and rockets (both barons dead,
    // untouched at 124HP), arena rocketbox/medikit, pit
    // switch ld 233 spec 7 builds the stairs, teleporter
    // pad to the spec-11 end pit. E1M8 kills 16/27,
    // finale leveltime 5793. Raw segments "!KEYS:COUNT"
    // are exactly COUNT tics with no trailing idle tic.
    #[test]
    fn e1m8_finale_episode_complete() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        run_script(&mut doom, include_str!("../../playthrough/playthrough_e1m1_finale.txt"));
        assert!(doom.game.state == GameState::FINALE);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 8);
        assert_eq!(doom.level.leveltime, 5793);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, 606);
        assert_eq!(y, 6491);
        assert_eq!(p.health, 6);
        assert_eq!(p.armorpoints, 45);
        assert_eq!(p.ammo[0], 56);
        assert_eq!(p.ammo[1], 100);
        assert_eq!(p.ammo[2], 60);
        assert_eq!(p.ammo[3], 7);
        assert_eq!(p.killcount, 16);
        assert_eq!(doom.level.totalkills, 27);
        assert_eq!(p.itemcount, 1);
        assert_eq!(doom.level.totalitems, 3);
        assert_eq!(doom.sim_hash(), 0xb80002c7);
    }

    #[test]
    fn attract_sequence_cycles_title_demo_credit() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Tick 1: the title screen (demosequence 0, TITLEPIC).
        doom.tick();
        assert_eq!(doom.game.demosequence, 0);
        assert!(doom.game.state == GameState::DEMOSCREEN);
        assert_eq!(doom.game.pagename, [b'T', b'I', b'T', b'L', b'E', b'P', b'I', b'C']);
        // The title page counts 170 down to -1 (171 tics: the
        // advance flag is consumed on the next tick), then
        // demo1 starts.
        let mut n: u32 = 0;
        while n < 171 {
            doom.tick();
            n = n + 1;
        }
        assert!(doom.game.demo_playback);
        assert_eq!(doom.game.demosequence, 1);
        // Past the demo (1710 tics) + the 200-tic CREDIT page
        // (201 tics by the same count), demo2 starts
        // (demosequence 3).
        let mut n: u32 = 0;
        while n < 1710 + 201 + 1 {
            doom.tick();
            n = n + 1;
        }
        assert!(doom.game.demo_playback);
        assert_eq!(doom.game.demosequence, 3);
        assert_eq!(doom.game.map, 2);
        assert_eq!(doom.game.episode, 2);
    }

    #[test]
    fn pause_toggles_through_the_special_button() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // A real new game (not a demo): at the title any key
        // opens the menu instead of pausing. Tick once so the
        // title is running, then defer the new game.
        doom.tick();
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        assert!(!doom.game.paused);
        doom.keys.set(input::KEY_PAUSE, true);
        doom.tick();
        assert!(doom.game.paused);
        // The key is still held, but send_pause only fires on
        // the key-down edge: the next tick stays paused.
        doom.tick();
        assert!(doom.game.paused);
        // Release and press again: unpause.
        doom.keys.set(input::KEY_PAUSE, false);
        doom.tick();
        doom.keys.set(input::KEY_PAUSE, true);
        doom.tick();
        assert!(!doom.game.paused);
    }
