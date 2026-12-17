    use super::*;
    use crate::wad::Wad;

    fn test_wad_bytes() -> Vec<u8> {
        // A minimal valid WAD: header + one empty lump.
        let mut b: Vec<u8> = Vec::new();
        b.extend_from_slice(b"IWAD");
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&12u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(b"TEST\0\0\0\0");
        b
    }

    fn two_systems() -> (SoundSystem, SoundSystem) {
        let mut a = SoundSystem::new();
        let mut b = SoundSystem::new();
        let mut data: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < 11025 {
            data.push((i % 256) as u8);
            i = i + 1;
        }
        a.inject_sfx(SfxId::PISTOL, data.clone());
        b.inject_sfx(SfxId::PISTOL, data);
        (a, b)
    }

    #[test]
    fn sfx_mix_is_deterministic() {
        let wad = Wad::open(test_wad_bytes()).expect("wad");
        let (mut a, mut b) = two_systems();
        a.start_sound_at(&wad, 0, None, 1, None, None, None, SfxId::PISTOL);
        b.start_sound_at(&wad, 0, None, 1, None, None, None, SfxId::PISTOL);
        let mut oa = [0i16; 2742];
        let mut ob = [0i16; 2742];
        a.render_tic(1371, &mut oa);
        b.render_tic(1371, &mut ob);
        assert_eq!(oa, ob);
        assert!(a.peak > 0);
        assert_eq!(a.started[SfxId::PISTOL.as_usize()], 1);
    }

    #[test]
    fn channel_steal_lowest_priority() {
        // Vanilla priority numbers: LOWER is more
        // important (telept 32 outranks posact 120).
        // S_GetChannel steals the first channel whose
        // sound's priority number is >= the new sound's.
        let wad = Wad::open(test_wad_bytes()).expect("wad");
        let mut sys = SoundSystem::new();
        let mut data: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < 5000 {
            data.push(200);
            i = i + 1;
        }
        sys.inject_sfx(SfxId::TELEPT, data.clone());
        sys.inject_sfx(SfxId::POSACT, data.clone());
        // Fill all 8 channels with low-importance posact.
        let mut c: usize = 0;
        while c < 8 {
            sys.start_sound_at(&wad, 0, None, 1, Some(c + 100), None, None, SfxId::POSACT);
            c = c + 1;
        }
        assert_eq!(sys.started[SfxId::POSACT.as_usize()], 8);
        // A high-importance telept steals one.
        sys.start_sound_at(&wad, 0, None, 1, Some(200), None, None, SfxId::TELEPT);
        assert_eq!(sys.started[SfxId::TELEPT.as_usize()], 1);
        let mut telept_channels = 0;
        let mut c: usize = 0;
        while c < 8 {
            if sys.channels[c].active && sys.channels[c].sfx == SfxId::TELEPT {
                telept_channels = telept_channels + 1;
            }
            c = c + 1;
        }
        assert_eq!(telept_channels, 1);
        // The other way round: all channels playing
        // high-importance telept cannot be stolen by a
        // low-importance posact.
        let mut sys2 = SoundSystem::new();
        sys2.inject_sfx(SfxId::TELEPT, data.clone());
        sys2.inject_sfx(SfxId::POSACT, data);
        let mut c: usize = 0;
        while c < 8 {
            sys2.start_sound_at(&wad, 0, None, 1, Some(c + 100), None, None, SfxId::TELEPT);
            c = c + 1;
        }
        sys2.start_sound_at(&wad, 0, None, 1, Some(200), None, None, SfxId::POSACT);
        assert_eq!(sys2.started[SfxId::POSACT.as_usize()], 0);
    }

    #[test]
    fn volume_scales_output() {
        let wad = Wad::open(test_wad_bytes()).expect("wad");
        let (mut loud, mut quiet) = two_systems();
        loud.set_sfx_volume(120);
        quiet.set_sfx_volume(8);
        loud.start_sound_at(&wad, 0, None, 1, None, None, None, SfxId::PISTOL);
        quiet.start_sound_at(&wad, 0, None, 1, None, None, None, SfxId::PISTOL);
        let mut ol = [0i16; 2742];
        let mut oq = [0i16; 2742];
        loud.render_tic(1371, &mut ol);
        quiet.render_tic(1371, &mut oq);
        assert!(loud.peak > quiet.peak * 4);
        assert!(quiet.peak > 0);
        let mut silent = SoundSystem::new();
        silent.set_sfx_volume(0);
        let mut data: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < 11025 {
            data.push(200);
            i = i + 1;
        }
        silent.inject_sfx(SfxId::PISTOL, data);
        silent.start_sound_at(&wad, 0, None, 1, None, None, None, SfxId::PISTOL);
        let mut os = [0i16; 2742];
        silent.render_tic(1371, &mut os);
        assert_eq!(silent.peak, 0);
    }

    #[test]
    fn adjust_params_close_far() {
        let mut vol = 0;
        let mut sep = 0;
        // At the listener: full volume. The separation is
        // 129, not 128: the source angle equals the listener
        // angle, so the C quirk (angle + (0xffffffff -
        // listener_angle)) applies and finesine[8191] is
        // slightly negative (s_sound.c S_AdjustSoundParams).
        assert!(SoundSystem::adjust_sound_params(
            0, 0, 0, 0, 0, 1, 64, &mut vol, &mut sep
        ));
        assert_eq!(vol, 64);
        assert_eq!(sep, 129);
        // Beyond clipping distance on a normal map: silent.
        assert!(!SoundSystem::adjust_sound_params(
            0,
            0,
            0,
            2000 * FRACUNIT,
            0,
            1,
            64,
            &mut vol,
            &mut sep
        ));
        // Mid-range: attenuated but audible, panned.
        assert!(SoundSystem::adjust_sound_params(
            0,
            0,
            0,
            600 * FRACUNIT,
            0,
            1,
            64,
            &mut vol,
            &mut sep
        ));
        assert!(vol > 0 && vol < 64);
    }

    #[test]
    fn sector_sound_is_audible_at_the_sector() {
        // The sector centre must be in map coordinates:
        // the stored blockbox is in block units and would
        // put the origin near (0, 0), silencing the sound
        // by distance (regression test for the Phase 5
        // sector-centre fix).
        use crate::d_iwad::Skill;
        use crate::g_game::GameState;
        use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => return,
        };
        let wad = test_wad_from_bytes(bytes);
        let mut doom = match crate::doom::Doom::from_wad(wad) {
            Ok(d) => d,
            Err(_) => return,
        };
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        let cp = doom.game.console_player;
        let mo = match doom.game.players[cp].mo {
            Some(m) => m,
            None => panic!("no player mobj"),
        };
        let sec = doom.level.subsectors[doom.level.mobjs[mo].subsector].sector;
        doom.s_start_sound_sector(sec, SfxId::DOROPN);
        assert_eq!(doom.sound.started[SfxId::DOROPN.as_usize()], 1);
    }

    #[test]
    fn ds_lump_parsing() {
        // Synthetic DS lump: format 3, rate 11025, 4 samples.
        let mut lump: Vec<u8> = Vec::new();
        lump.extend_from_slice(&[3u8, 0, 0x11, 0x2b, 4, 0, 0, 0, 128, 200, 60, 128]);
        // Build a WAD containing it as DSPISTOL.
        let mut wad_bytes: Vec<u8> = Vec::new();
        wad_bytes.extend_from_slice(b"IWAD");
        wad_bytes.extend_from_slice(&1u32.to_le_bytes());
        let dir_off = 12 + lump.len() as u32;
        wad_bytes.extend_from_slice(&dir_off.to_le_bytes());
        wad_bytes.extend_from_slice(&lump);
        wad_bytes.extend_from_slice(&12u32.to_le_bytes());
        wad_bytes.extend_from_slice(&(lump.len() as u32).to_le_bytes());
        wad_bytes.extend_from_slice(b"DSPISTOL");
        let wad = Wad::open(wad_bytes).expect("wad");
        let mut sys = SoundSystem::new();
        assert!(sys.load_sfx(&wad, SfxId::PISTOL));
        assert_eq!(sys.cache[SfxId::PISTOL.as_usize()].as_ref().unwrap().len(), 4);
        assert_eq!(sys.cache_rate[SfxId::PISTOL.as_usize()], 11025);
        // Linked chgun shares the pistol lump.
        assert!(sys.load_sfx(&wad, SfxId::CHGUN));
        assert_eq!(sys.cache[SfxId::CHGUN.as_usize()].as_ref().unwrap().len(), 4);
    }
