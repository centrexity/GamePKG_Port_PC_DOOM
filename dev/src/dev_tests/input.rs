    use super::*;

    #[test]
    fn doom_key_values_match_doomkeys_h() {
        assert_eq!(KEY_RIGHTARROW, 0xae);
        assert_eq!(KEY_LEFTARROW, 0xac);
        assert_eq!(KEY_UPARROW, 0xad);
        assert_eq!(KEY_DOWNARROW, 0xaf);
        assert_eq!(KEY_STRAFE_L, 0xa0);
        assert_eq!(KEY_STRAFE_R, 0xa1);
        assert_eq!(KEY_USE, 0xa2);
        assert_eq!(KEY_FIRE, 0xa3);
        assert_eq!(KEY_ESCAPE, 27);
        assert_eq!(KEY_ENTER, 13);
        assert_eq!(KEY_TAB, 9);
        assert_eq!(KEY_F1, 0x80 + 0x3b);
        assert_eq!(KEY_F10, 0x80 + 0x44);
        assert_eq!(KEY_F11, 0x80 + 0x57);
        assert_eq!(KEY_F12, 0x80 + 0x58);
        assert_eq!(KEY_BACKSPACE, 0x7f);
        assert_eq!(KEY_PAUSE, 0xff);
        assert_eq!(KEY_RSHIFT, 0x80 + 0x36);
        assert_eq!(KEY_RCTRL, 0x80 + 0x1d);
        assert_eq!(KEY_RALT, 0x80 + 0x38);
        assert_eq!(KEY_LALT, KEY_RALT);
        assert_eq!(KEY_HOME, 0x80 + 0x47);
        assert_eq!(KEY_END, 0x80 + 0x4f);
        assert_eq!(KEY_PGUP, 0x80 + 0x49);
        assert_eq!(KEY_PGDN, 0x80 + 0x51);
        assert_eq!(KEY_INS, 0x80 + 0x52);
        assert_eq!(KEY_DEL, 0x80 + 0x53);
        assert_eq!(KEY_SPACE, 0x20);
        assert_eq!(KEY_COMMA, 0x2c);
        assert_eq!(KEY_PERIOD, 0x2e);
        assert_eq!(KEYP_0, 0);
        assert_eq!(KEYP_1, KEY_END);
        assert_eq!(KEYP_2, KEY_DOWNARROW);
        assert_eq!(KEYP_3, KEY_PGDN);
        assert_eq!(KEYP_4, KEY_LEFTARROW);
        assert_eq!(KEYP_5, b'5');
        assert_eq!(KEYP_6, KEY_RIGHTARROW);
        assert_eq!(KEYP_7, KEY_HOME);
        assert_eq!(KEYP_8, KEY_UPARROW);
        assert_eq!(KEYP_9, KEY_PGUP);
        assert_eq!(KEYP_DIVIDE, b'/');
        assert_eq!(KEYP_PLUS, b'+');
        assert_eq!(KEYP_MINUS, b'-');
        assert_eq!(KEYP_MULTIPLY, b'*');
        assert_eq!(KEYP_PERIOD, 0);
        assert_eq!(KEYP_EQUALS, KEY_EQUALS);
        assert_eq!(KEYP_ENTER, KEY_ENTER);
    }

    #[test]
    fn hid_to_doom_key_maps_known_keys() {
        assert_eq!(hid_to_doom_key(0x50), Some(KEY_LEFTARROW));
        assert_eq!(hid_to_doom_key(0x4f), Some(KEY_RIGHTARROW));
        assert_eq!(hid_to_doom_key(0x52), Some(KEY_UPARROW));
        assert_eq!(hid_to_doom_key(0x51), Some(KEY_DOWNARROW));
        assert_eq!(hid_to_doom_key(0x28), Some(KEY_ENTER));
        assert_eq!(hid_to_doom_key(0x29), Some(KEY_ESCAPE));
        assert_eq!(hid_to_doom_key(0x2b), Some(KEY_TAB));
        // The action keys follow vanilla's i_input table:
        // Space is USE, Ctrl is FIRE, Alt is RALT (strafe),
        // ',' is STRAFE_L and '.' is STRAFE_R.
        assert_eq!(hid_to_doom_key(0x2c), Some(KEY_USE));
        assert_eq!(hid_to_doom_key(0x2a), Some(KEY_BACKSPACE));
        assert_eq!(hid_to_doom_key(0xe0), Some(KEY_FIRE));
        assert_eq!(hid_to_doom_key(0xe1), Some(KEY_SHIFT));
        assert_eq!(hid_to_doom_key(0xe2), Some(KEY_RALT));
        assert_eq!(hid_to_doom_key(0x36), Some(KEY_STRAFE_L));
        assert_eq!(hid_to_doom_key(0x37), Some(KEY_STRAFE_R));
        assert_eq!(hid_to_doom_key(0x3a), Some(KEY_F1));
        assert_eq!(hid_to_doom_key(0x3d), Some(KEY_F4));
        assert_eq!(hid_to_doom_key(0x45), Some(KEY_F12));
    }

    #[test]
    fn hid_to_doom_key_secondary_keeps_plain_codes() {
        // The menu still sees a space for "press a key"
        // messages, ','/'.' can still be typed into a save
        // name, and Ctrl still sets KEY_CTRL.
        assert_eq!(hid_to_doom_key_secondary(0x2c), Some(KEY_SPACE));
        assert_eq!(hid_to_doom_key_secondary(0xe0), Some(KEY_CTRL));
        assert_eq!(hid_to_doom_key_secondary(0x36), Some(KEY_COMMA));
        assert_eq!(hid_to_doom_key_secondary(0x37), Some(KEY_PERIOD));
        assert_eq!(hid_to_doom_key_secondary(0x52), None);
        assert_eq!(hid_to_doom_key_secondary(0xe2), None);
    }

    #[test]
    fn apply_key_event_sets_action_and_plain_codes() {
        let mut keys = DoomKeys::new();
        apply_key_event(&mut keys, KEY_PRESS, 0x2c);
        assert!(keys.is_down(KEY_USE));
        assert!(keys.is_down(KEY_SPACE));
        apply_key_event(&mut keys, KEY_RELEASE, 0x2c);
        assert!(!keys.is_down(KEY_USE));
        assert!(!keys.is_down(KEY_SPACE));
        apply_key_event(&mut keys, KEY_PRESS, 0xe0);
        assert!(keys.is_down(KEY_FIRE));
        assert!(keys.is_down(KEY_CTRL));
        apply_key_event(&mut keys, KEY_PRESS, 0x36);
        assert!(keys.is_down(KEY_STRAFE_L));
        assert!(keys.is_down(KEY_COMMA));
    }

    #[test]
    fn hid_to_doom_key_maps_letters_digits_and_punctuation() {
        // Letters map to lowercase ASCII (the event stream
        // carries lowercase; the menu confirm/abort keys are
        // lowercase 'y'/'n').
        assert_eq!(hid_to_doom_key(0x04), Some(b'a'));
        assert_eq!(hid_to_doom_key(0x1d), Some(b'z'));
        assert_eq!(hid_to_doom_key(0x10), Some(b'm'));
        // 'y'/'n' are the menu confirm/abort keys.
        assert_eq!(hid_to_doom_key(0x1c), Some(b'y'));
        assert_eq!(hid_to_doom_key(0x11), Some(b'n'));
        // 'q' quits a demo recording.
        assert_eq!(hid_to_doom_key(0x14), Some(b'q'));
        // Digits map to their ASCII ('1' is HID 0x1e, '0' is 0x27).
        assert_eq!(hid_to_doom_key(0x1e), Some(b'1'));
        assert_eq!(hid_to_doom_key(0x22), Some(b'5'));
        assert_eq!(hid_to_doom_key(0x27), Some(b'0'));
        // '-' and '=' are the screen-size keys.
        assert_eq!(hid_to_doom_key(0x2d), Some(KEY_MINUS));
        assert_eq!(hid_to_doom_key(0x2e), Some(KEY_EQUALS));
        // Pause pauses the game.
        assert_eq!(hid_to_doom_key(0x48), Some(KEY_PAUSE));
    }

    #[test]
    fn hid_to_doom_key_returns_none_for_unmapped() {
        assert_eq!(hid_to_doom_key(0x00), None);
        assert_eq!(hid_to_doom_key(0x35), None);
        assert_eq!(hid_to_doom_key(0xe3), None);
        assert_eq!(hid_to_doom_key(0x46), None);
        assert_eq!(hid_to_doom_key(0x100), None);
        // Backquote, Caps Lock, Right GUI: unmapped in DOOM.
        assert_eq!(hid_to_doom_key(0x39), None);
        assert_eq!(hid_to_doom_key(0xe7), None);
        // Right Ctrl / Shift / Alt map to DOOM's action/modifier keys.
        assert_eq!(hid_to_doom_key(0xe4), Some(KEY_FIRE));
        assert_eq!(hid_to_doom_key(0xe5), Some(KEY_SHIFT));
        assert_eq!(hid_to_doom_key(0xe6), Some(KEY_RALT));
    }

    #[test]
    fn apply_key_event_down_then_up_toggles() {
        let mut keys = DoomKeys::new();
        apply_key_event(&mut keys, KEY_PRESS, 0x52);
        assert!(keys.is_down(KEY_UPARROW));
        apply_key_event(&mut keys, KEY_RELEASE, 0x52);
        assert!(!keys.is_down(KEY_UPARROW));
        // Other kinds are ignored, even for a mapped code.
        apply_key_event(&mut keys, 7, 0x52);
        assert!(!keys.is_down(KEY_UPARROW));
        apply_key_event(&mut keys, 1, 0x52);
        assert!(!keys.is_down(KEY_UPARROW));
        // Unmapped codes are ignored.
        apply_key_event(&mut keys, KEY_PRESS, 0x35);
        assert!(!keys.is_down(b'a'));
    }

    #[test]
    fn apply_pad_word_maps_buttons_to_doom_keys() {
        let mut keys = DoomKeys::new();
        // Held bits sit 8 higher than press bits: UP held is
        // 1<<10, A held is 1<<20, B held 1<<12, Y held 1<<13,
        // X held 1<<21, L held 1<<22, R held 1<<23.
        let word: u32 =
            (1 << 10) | (1 << 20) | (1 << 12) | (1 << 13) | (1 << 21) | (1 << 22) | (1 << 23);
        apply_pad_word(&mut keys, word);
        assert!(keys.is_down(KEY_UPARROW));
        assert!(keys.is_down(KEY_FIRE));
        assert!(keys.is_down(KEY_USE));
        assert!(keys.is_down(KEY_RSHIFT));
        assert!(keys.is_down(KEY_TAB));
        assert!(keys.is_down(KEY_STRAFE_L));
        assert!(keys.is_down(KEY_STRAFE_R));
        assert!(!keys.is_down(KEY_DOWNARROW));
        assert!(!keys.is_down(KEY_ENTER));
        assert!(!keys.is_down(KEY_ESCAPE));
        // A zero word clears every pad-mapped key.
        apply_pad_word(&mut keys, 0);
        assert!(!keys.is_down(KEY_UPARROW));
        assert!(!keys.is_down(KEY_FIRE));
        assert!(!keys.is_down(KEY_USE));
        assert!(!keys.is_down(KEY_RSHIFT));
        assert!(!keys.is_down(KEY_TAB));
        assert!(!keys.is_down(KEY_STRAFE_L));
        assert!(!keys.is_down(KEY_STRAFE_R));
        // START / SELECT pressed bits are one-tick keys:
        // START confirms (Enter), SELECT opens the menu (Escape).
        apply_pad_word(&mut keys, PAD_START);
        assert!(keys.is_down(KEY_ENTER));
        apply_pad_word(&mut keys, 0);
        assert!(!keys.is_down(KEY_ENTER));
        apply_pad_word(&mut keys, PAD_SELECT);
        assert!(keys.is_down(KEY_ESCAPE));
        apply_pad_word(&mut keys, 0);
        assert!(!keys.is_down(KEY_ESCAPE));
        // Held START alone (1<<14) does not press Enter: only
        // the press bit counts.
        apply_pad_word(&mut keys, 1 << 14);
        assert!(!keys.is_down(KEY_ENTER));
        // Directions from the press bits alone are not held.
        apply_pad_word(&mut keys, PAD_UP);
        assert!(!keys.is_down(KEY_UPARROW));
    }

    fn test_pad() -> crate::gamepkg::Gamepad {
        crate::gamepkg::Gamepad {
            device: 1,
            timestamp_ns: 0,
            buttons: 0,
            left_x: 0,
            left_y: 0,
            right_x: 0,
            right_y: 0,
            left_trigger: 0,
            right_trigger: 0,
        }
    }

    #[test]
    fn apply_gamepad_maps_buttons_and_sticks() {
        let mut keys = DoomKeys::new();
        let mut pad = test_pad();
        // Face buttons: A fire, B use, Y run, L/R strafe.
        pad.buttons = (1 << 12) | (1 << 13) | (1 << 14) | (1 << 8) | (1 << 9);
        apply_gamepad(&mut keys, &pad);
        assert!(keys.is_down(KEY_FIRE));
        assert!(keys.is_down(KEY_USE));
        assert!(keys.is_down(KEY_RSHIFT));
        assert!(keys.is_down(KEY_STRAFE_L));
        assert!(keys.is_down(KEY_STRAFE_R));
        // D-pad + START / SELECT + X.
        pad.buttons = 1 | 4 | (1 << 4) | (1 << 5) | (1 << 15);
        apply_gamepad(&mut keys, &pad);
        assert!(keys.is_down(KEY_UPARROW));
        assert!(keys.is_down(KEY_LEFTARROW));
        assert!(keys.is_down(KEY_ENTER));
        assert!(keys.is_down(KEY_ESCAPE));
        assert!(keys.is_down(KEY_TAB));
        assert!(!keys.is_down(KEY_FIRE));
        // Left stick past the dead zone moves; right stick turns.
        pad.buttons = 0;
        pad.left_y = 20000;
        pad.left_x = -20000;
        pad.right_x = 20000;
        apply_gamepad(&mut keys, &pad);
        assert!(keys.is_down(KEY_UPARROW));
        assert!(keys.is_down(KEY_LEFTARROW));
        assert!(keys.is_down(KEY_RIGHTARROW));
        // Inside the dead zone: no direction.
        pad.left_y = 10000;
        pad.left_x = -10000;
        pad.right_x = 10000;
        apply_gamepad(&mut keys, &pad);
        assert!(!keys.is_down(KEY_UPARROW));
        assert!(!keys.is_down(KEY_LEFTARROW));
        assert!(!keys.is_down(KEY_RIGHTARROW));
        // Triggers: right fires, left runs.
        pad.right_trigger = 20000;
        pad.left_trigger = 20000;
        apply_gamepad(&mut keys, &pad);
        assert!(keys.is_down(KEY_FIRE));
        assert!(keys.is_down(KEY_RSHIFT));
        pad.right_trigger = 0;
        pad.left_trigger = 0;
        apply_gamepad(&mut keys, &pad);
        assert!(!keys.is_down(KEY_FIRE));
        assert!(!keys.is_down(KEY_RSHIFT));
    }

    #[test]
    fn apply_gamepad_ignores_disconnected_device() {
        let mut keys = DoomKeys::new();
        keys.set(KEY_FIRE, true);
        let mut pad = test_pad();
        pad.device = 0;
        pad.buttons = 1 << 12;
        apply_gamepad(&mut keys, &pad);
        // Untouched: no keys set or cleared.
        assert!(keys.is_down(KEY_FIRE));
        assert!(!keys.is_down(KEY_USE));
    }
