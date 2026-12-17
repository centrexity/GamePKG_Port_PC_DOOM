    use super::*;
    use crate::d_iwad::Skill;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn e1m1_played() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        // Play a bit: move, open the courtyard door, fire.
        let script = "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,RIGHT:29,UP:30,USE:2,UP:50,FIRE:60,UP:30,FIRE:60,FIRE:90";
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
                let k = match &keys[ki..plus] {
                    "UP" => Some(crate::input::KEY_UPARROW),
                    "DOWN" => Some(crate::input::KEY_DOWNARROW),
                    "LEFT" => Some(crate::input::KEY_LEFTARROW),
                    "RIGHT" => Some(crate::input::KEY_RIGHTARROW),
                    "FIRE" => Some(crate::input::KEY_FIRE),
                    "USE" => Some(crate::input::KEY_USE),
                    _ => None,
                };
                if let Some(k) = k {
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
                let k = match &keys[ki..plus] {
                    "UP" => Some(crate::input::KEY_UPARROW),
                    "DOWN" => Some(crate::input::KEY_DOWNARROW),
                    "LEFT" => Some(crate::input::KEY_LEFTARROW),
                    "RIGHT" => Some(crate::input::KEY_RIGHTARROW),
                    "FIRE" => Some(crate::input::KEY_FIRE),
                    "USE" => Some(crate::input::KEY_USE),
                    _ => None,
                };
                if let Some(k) = k {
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
        Some(doom)
    }

    #[test]
    fn save_load_round_trip_restores_sim_hash() {
        let mut doom = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        let before = doom.sim_hash();
        let leveltime = doom.level.leveltime;
        let thinkers = doom.level.thinkers.len();
        let mobjs = doom.level.mobjs.len();
        let rnd = doom.random.index;
        let prnd = doom.random.p_index;
        let flat0 = doom.rdata.flattranslation[0];
        let name: [u8; 24] = *b"E1M1 TEST SAVE\0\0\0\0\0\0\0\0\0\0";
        let payload = encode_save(&doom, &name);
        // Measure the payload (reported in the Phase 5B
        // notes): it must fit six times over in 1 MiB.
        println!(
            "save payload E1M1 played: {} bytes (6 slots = {}, limit {})",
            payload.len(),
            payload.len() * 6,
            BLOB_LIMIT
        );
        assert!(payload.len() * 6 + BLOB_HEADER_LEN + CONFIG_RECORD_LEN < BLOB_LIMIT);
        let saved = decode_save(&payload).expect("payload decodes");
        assert_eq!(saved.leveltime, leveltime);
        assert_eq!(saved.skill, Skill::MEDIUM);
        assert_eq!((saved.episode, saved.map), (1, 1));
        assert!(apply_saved(&mut doom, saved));
        assert_eq!(doom.sim_hash(), before);
        assert_eq!(doom.level.leveltime, leveltime);
        assert_eq!(doom.level.thinkers.len(), thinkers);
        assert_eq!(doom.level.mobjs.len(), mobjs);
        assert_eq!(doom.random.index, rnd);
        assert_eq!(doom.random.p_index, prnd);
        assert_eq!(doom.rdata.flattranslation[0], flat0);
        // And the restored state keeps playing identically:
        // 35 idle tics after the load match 35 idle tics
        // after the save point in a fresh copy.
        let mut doom2 = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        let payload2 = encode_save(&doom2, &name);
        let saved2 = decode_save(&payload2).expect("payload2 decodes");
        assert!(apply_saved(&mut doom2, saved2));
        let mut i: u32 = 0;
        while i < 35 {
            doom.tick();
            doom2.tick();
            i = i + 1;
        }
        assert_eq!(doom.sim_hash(), doom2.sim_hash());
    }

    #[test]
    fn blob_layout_round_trip_and_limits() {
        let doom = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        let name: [u8; 24] = *b"SLOT0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        let payload = encode_save(&doom, &name);
        let mut slots: [Option<SlotData>; MAX_SLOTS] = [None, None, None, None, None, None];
        slots[0] = Some(SlotData {
            name: name,
            name_len: 5,
            payload: payload.clone(),
        });
        slots[5] = Some(SlotData {
            name: name,
            name_len: 5,
            payload: payload.clone(),
        });
        let cfg = Config::defaults();
        let blob = build_blob(&slots, &cfg).expect("blob fits");
        assert!(blob.len() < BLOB_LIMIT);
        let index = parse_blob(&blob).expect("blob parses");
        assert!(index.config.is_some());
        assert_eq!(index.slots[0], Some((BLOB_HEADER_LEN + CONFIG_RECORD_LEN, payload.len())));
        assert!(index.slots[1].is_none());
        assert!(index.slots[5].is_some());
        assert_eq!(index.name_lens[0], 5);
        // Corrupt one payload byte: the checksum must
        // reject the slot.
        let mut bad = blob.clone();
        let off = BLOB_HEADER_LEN + CONFIG_RECORD_LEN;
        bad[off] = bad[off].wrapping_add(1);
        let index = parse_blob(&bad).expect("blob still parses");
        assert!(index.slots[0].is_none());
        assert!(index.slots[5].is_some());
        // Six full slots fit.
        let mut all: [Option<SlotData>; MAX_SLOTS] = [None, None, None, None, None, None];
        let mut s: usize = 0;
        while s < MAX_SLOTS {
            all[s] = Some(SlotData {
                name: name,
                name_len: 5,
                payload: payload.clone(),
            });
            s = s + 1;
        }
        let blob = build_blob(&all, &cfg).expect("six slots fit in 1 MiB");
        println!(
            "blob with 6 E1M1 saves + config: {} bytes of {}",
            blob.len(),
            BLOB_LIMIT
        );
        assert!(blob.len() < BLOB_LIMIT);
        // A payload that alone exceeds the limit is refused.
        let mut huge: [Option<SlotData>; MAX_SLOTS] = [None, None, None, None, None, None];
        huge[0] = Some(SlotData {
            name: name,
            name_len: 5,
            payload: vec![0u8; BLOB_LIMIT],
        });
        assert!(build_blob(&huge, &cfg).is_none());
    }

    #[test]
    fn decode_rejects_corrupt_payloads() {
        let doom = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        let name: [u8; 24] = *b"X\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        let payload = encode_save(&doom, &name);
        assert!(decode_save(&payload).is_some());
        // Bad magic.
        let mut bad = payload.clone();
        bad[0] = b'Z';
        assert!(decode_save(&bad).is_none());
        // Truncated.
        assert!(decode_save(&payload[..payload.len() / 2]).is_none());
        // Bad EOF.
        let mut bad = payload.clone();
        let n = bad.len();
        bad[n - 1] = 0;
        assert!(decode_save(&bad).is_none());
        // Empty.
        assert!(decode_save(&[]).is_none());
    }

    #[test]
    fn save_game_and_load_game_via_blob_cache() {
        let mut doom = match e1m1_played() {
            Some(d) => d,
            None => return,
        };
        // Name the slot as the menu would.
        let nm = b"TESTSAVE";
        let mut i: usize = 0;
        while i < nm.len() {
            doom.menu.savegame_strings[0][i] = nm[i];
            i = i + 1;
        }
        doom.menu.savegame_lens[0] = nm.len();
        let before = doom.sim_hash();
        assert!(doom.save_game(0));
        // Play on: 70 more tics of firing.
        doom.keys.set(crate::input::KEY_FIRE, true);
        let mut t: u32 = 0;
        while t < 70 {
            doom.tick();
            t = t + 1;
        }
        doom.keys.set(crate::input::KEY_FIRE, false);
        assert_ne!(doom.sim_hash(), before);
        assert!(doom.load_game(0));
        assert_eq!(doom.sim_hash(), before);
        assert!(!doom.load_game(1));
        assert!(!doom.load_game(6));
    }
