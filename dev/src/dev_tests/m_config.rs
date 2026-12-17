    use super::*;

    #[test]
    fn defaults_match_vanilla_bindings() {
        let c = Config::defaults();
        assert_eq!(c.key_up, input::KEY_UPARROW);
        assert_eq!(c.key_down, input::KEY_DOWNARROW);
        assert_eq!(c.key_left, input::KEY_LEFTARROW);
        assert_eq!(c.key_right, input::KEY_RIGHTARROW);
        assert_eq!(c.key_strafe_left, input::KEY_STRAFE_L);
        assert_eq!(c.key_strafe_right, input::KEY_STRAFE_R);
        assert_eq!(c.key_fire, input::KEY_FIRE);
        assert_eq!(c.key_use, input::KEY_USE);
        assert_eq!(c.key_strafe, input::KEY_RALT);
        assert_eq!(c.key_speed, input::KEY_RSHIFT);
        assert_eq!(c.key_map, input::KEY_TAB);
        assert_eq!(c.mouse_sensitivity, 5);
        assert_eq!(c.sfx_volume, 8);
        assert_eq!(c.music_volume, 8);
        assert_eq!(c.screenblocks, 10);
        assert!(c.show_messages);
        assert_eq!(c.detail_level, 0);
        assert_eq!(c.usegamma, 0);
    }

    #[test]
    fn config_round_trip() {
        let mut c = Config::defaults();
        c.set_binding(BindingId::FIRE, b'f');
        c.set_binding(BindingId::MAP, b'm');
        c.mouse_sensitivity = 9;
        c.sfx_volume = 15;
        c.music_volume = 0;
        c.screenblocks = 11;
        c.show_messages = false;
        c.detail_level = 1;
        c.usegamma = 3;
        let rec = encode_config(&c);
        assert_eq!(rec.len(), 64);
        let back = decode_config(&rec).expect("round trip");
        assert_eq!(back.key_fire, b'f');
        assert_eq!(back.key_map, b'm');
        assert_eq!(back.mouse_sensitivity, 9);
        assert_eq!(back.sfx_volume, 15);
        assert_eq!(back.music_volume, 0);
        assert_eq!(back.screenblocks, 11);
        assert!(!back.show_messages);
        assert_eq!(back.detail_level, 1);
        assert_eq!(back.usegamma, 3);
        // Every binding survives.
        let mut i: usize = 0;
        while i < NUM_BINDINGS {
            let id = binding_from_index(i).expect("binding");
            assert_eq!(back.binding(id), c.binding(id));
            i = i + 1;
        }
    }

    #[test]
    fn decode_rejects_bad_magic_version_range() {
        let mut rec = encode_config(&Config::defaults());
        rec[0] = b'X';
        assert!(decode_config(&rec).is_none());
        let mut rec = encode_config(&Config::defaults());
        rec[8] = 9;
        assert!(decode_config(&rec).is_none());
        let mut rec = encode_config(&Config::defaults());
        put_i32(&mut rec, 36, 16);
        assert!(decode_config(&rec).is_none());
        let mut rec = encode_config(&Config::defaults());
        put_i32(&mut rec, 44, 12);
        assert!(decode_config(&rec).is_none());
        assert!(decode_config(&[0u8; 10]).is_none());
    }

    #[test]
    fn binding_labels_cover_all_bindings() {
        assert_eq!(BINDING_LABELS.len(), NUM_BINDINGS);
        let mut i: usize = 0;
        while i < NUM_BINDINGS {
            assert!(binding_from_index(i).is_some());
            assert!(!BINDING_LABELS[i].is_empty());
            i = i + 1;
        }
        assert!(binding_from_index(NUM_BINDINGS).is_none());
    }
