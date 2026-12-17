    use super::*;

    // A minimal synthetic MUS: header (score start 14, no
    // instruments), one press-key event (channel 0, key 69,
    // velocity 100), one release, score end. Delays are
    // single zero bytes.
    fn tiny_mus() -> Vec<u8> {
        let mut d: Vec<u8> = Vec::new();
        d.push(b'M');
        d.push(b'U');
        d.push(b'S');
        d.push(0x1a);
        // scorelength 9 (the score bytes below), scorestart 14.
        d.push(9);
        d.push(0x00);
        d.push(14);
        d.push(0);
        d.push(0);
        d.push(0);
        d.push(0);
        d.push(0);
        d.push(0);
        d.push(0);
        // press key 69 (0x90: last-in-group + press + chan 0),
        // key with velocity bit, velocity 100.
        d.push(0x90);
        d.push(0xc5);
        d.push(100);
        // delay 140 ticks (0x81 0x0c: 1*128+12).
        d.push(0x81);
        d.push(0x0c);
        // release key 69 (0x80: last + release + chan 0).
        d.push(0x80);
        d.push(69);
        // delay 0, then score end (0xe0: last + scoreend).
        d.push(0x00);
        d.push(0xe0);
        d
    }

    #[test]
    fn mus_parse_tiny() {
        let data = tiny_mus();
        let parsed = parse_mus(&data).expect("parse");
        let (events, total) = parsed;
        assert_eq!(total, 140);
        // All-notes-off on first channel use, note on, note off.
        assert_eq!(events.len(), 3);
        match events[1].kind {
            MusEventKind::NoteOn { chan, key, vel } => {
                assert_eq!(chan, 0);
                assert_eq!(key, 69);
                assert_eq!(vel, 100);
            }
            _ => panic!("expected note on"),
        }
        assert_eq!(events[1].time, 0);
        assert_eq!(events[2].time, 140);
        match events[2].kind {
            MusEventKind::NoteOff { chan, key } => {
                assert_eq!(chan, 0);
                assert_eq!(key, 69);
            }
            _ => panic!("expected note off"),
        }
    }

    #[test]
    fn mus_parse_bad() {
        assert!(parse_mus(&[b'M', b'U', b'S', 0x1a]).is_none());
        assert!(parse_mus(&[0u8; 20]).is_none());
    }

    #[test]
    fn genmidi_parse_bad() {
        assert!(parse_genmidi(&[0u8; 100]).is_none());
        assert!(parse_genmidi(b"#OPL_II#").is_none());
    }

    #[test]
    fn music_render_deterministic() {
        // Synthetic GENMIDI: header + 175 zero instruments
        // (valid shape; all levels zero, so silence is
        // expected — this only pins parse + render stability).
        let mut lump: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < 8 {
            lump.push(GENMIDI_HEADER[i]);
            i = i + 1;
        }
        while lump.len() < GENMIDI_LUMP_LEN {
            lump.push(0);
        }
        let mut player = MusicPlayer::new();
        assert!(player.load_genmidi(&lump));
        let data = tiny_mus();
        assert!(player.start_song(&data, false));
        let mut a = [0.0f32; 512];
        let mut b = [0.0f32; 512];
        player.render_music(&mut a, 512);
        let mut player2 = MusicPlayer::new();
        assert!(player2.load_genmidi(&lump));
        assert!(player2.start_song(&data, false));
        player2.render_music(&mut b, 512);
        assert_eq!(a, b);
        assert!(player.notes_started >= 1);
    }

    #[test]
    fn key_off_preserves_opl_octave_block_bits() {
        let mut lump: Vec<u8> = Vec::new();
        lump.extend_from_slice(GENMIDI_HEADER);
        while lump.len() < GENMIDI_LUMP_LEN {
            lump.push(0);
        }
        let mut player = MusicPlayer::new();
        assert!(player.load_genmidi(&lump));
        let data = tiny_mus();
        assert!(player.start_song(&data, false));
        let mut buf = [0.0f32; 512];
        // Render past note-on at tick 0.
        player.render_music(&mut buf, 512);
        assert!(player.alloc_num >= 1);
        let ch = player.voices[player.alloc_list[0]].opl_channel;
        let block_on = player.opl.channels[ch].block;
        assert!(block_on >= 3, "expected high octave block on ch {}, got {}", ch, block_on);
        // Advance just past note-off at tick 140 (48000 samples), before
        // song end at 48240 samples (512 + 93 * 512 = 48128).
        for _ in 0..93 {
            player.render_music(&mut buf, 512);
        }
        assert!(!player.opl.channels[ch].key_on);
        assert_eq!(
            player.opl.channels[ch].block, block_on,
            "key-off must preserve block bits during release tail"
        );
    }
