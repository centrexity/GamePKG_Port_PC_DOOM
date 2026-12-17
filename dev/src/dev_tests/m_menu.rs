    use super::*;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    // Press a key for one tic (down, tick, up) and return the
    // menu state after. An idle tick runs after the release
    // so the key-up reaches prev_keys: without it the next
    // press of the same key has no down edge (the host pump
    // runs every tick, so the guest always sees the release).
    fn press(doom: &mut Doom, key: u8) {
        doom.keys.set(key, true);
        doom.tick();
        doom.keys.set(key, false);
        doom.tick();
    }

    #[test]
    fn menu_init_defaults_for_registered() {
        let doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        assert!(!doom.menu.active);
        assert!(doom.menu.current == MenuId::MAIN);
        assert_eq!(doom.menu.main_items, 6);
        assert_eq!(doom.menu.epi_items, 3);
        assert_eq!(doom.menu.screenblocks, 10);
        assert_eq!(doom.menu.screen_size, 7);
        assert_eq!(doom.menu.mouse_sensitivity, 5);
        assert_eq!(doom.menu.sfx_volume, 8);
        assert_eq!(doom.menu.music_volume, 8);
        assert!(doom.menu.show_messages);
        assert_eq!(doom.menu.quick_save_slot, -1);
        assert_eq!(doom.menu.last_on[MenuId::NEWGAME as usize], 2);
    }

    #[test]
    fn escape_opens_and_closes_the_menu() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.tick();
        assert!(!doom.menu.active);
        press(&mut doom, input::KEY_ESCAPE);
        assert!(doom.menu.active);
        assert!(doom.menu.current == MenuId::MAIN);
        assert_eq!(doom.menu.item_on, 0);
        // Escape again closes it.
        press(&mut doom, input::KEY_ESCAPE);
        assert!(!doom.menu.active);
    }

    #[test]
    fn any_key_at_the_title_opens_the_menu() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.tick();
        assert!(!doom.menu.active);
        // Down is not the activate key: M_Responder returns
        // false, G_Responder opens the menu.
        press(&mut doom, input::KEY_DOWNARROW);
        assert!(doom.menu.active);
    }

    #[test]
    fn menu_navigation_skips_empty_items() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        // Main menu: 6 items. Down twice lands on Load Game.
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 1);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 2);
        // Up wraps to the last item.
        press(&mut doom, input::KEY_UPARROW);
        assert_eq!(doom.menu.item_on, 1);
        press(&mut doom, input::KEY_UPARROW);
        assert_eq!(doom.menu.item_on, 0);
        press(&mut doom, input::KEY_UPARROW);
        assert_eq!(doom.menu.item_on, 5);
        // Options menu: items 4 and 6 are empty (-1) and are
        // skipped by down/up. The 'o' shortcut moves the skull
        // to Options (item 1); ENTER opens it.
        press(&mut doom, b'o');
        assert_eq!(doom.menu.item_on, 1);
        assert!(doom.menu.current == MenuId::MAIN);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::OPTIONS);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 1);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 2);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 3);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 5);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 7);
    }

    #[test]
    fn shortcut_keys_jump_to_items() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        // 'q' jumps to Quit DOOM (item 5). A shortcut only
        // moves the skull; it does not activate the item.
        press(&mut doom, b'q');
        assert_eq!(doom.menu.item_on, 5);
        assert!(!doom.menu.message_to_print);
        // 'n' jumps back to New Game (item 0).
        press(&mut doom, b'n');
        assert_eq!(doom.menu.item_on, 0);
    }

    #[test]
    fn new_game_path_reaches_the_skill_menu() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::EPISODE);
        // Episode 1 (item 0) -> skill menu.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::NEWGAME);
        assert_eq!(doom.menu.item_on, 2);
        // Hurt Me (item 2) starts E1M1 on medium.
        press(&mut doom, input::KEY_ENTER);
        assert!(!doom.menu.active);
        assert!(doom.game.state == GameState::LEVEL);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 1);
        assert!(doom.game.skill == Skill::MEDIUM);
        assert!(doom.game.usergame);
    }

    #[test]
    fn nightmare_asks_for_confirmation() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, input::KEY_ENTER);
        press(&mut doom, input::KEY_ENTER);
        // Nightmare is item 4.
        press(&mut doom, input::KEY_DOWNARROW);
        press(&mut doom, input::KEY_DOWNARROW);
        assert_eq!(doom.menu.item_on, 4);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.message_to_print);
        assert!(doom.menu.message_needs_input);
        // 'n' aborts: the message clears and the menu
        // closes, no new game.
        press(&mut doom, b'n');
        assert!(!doom.menu.message_to_print);
        assert!(!doom.menu.active);
        assert!(doom.game.state == GameState::DEMOSCREEN);
        // Re-navigate to the skill menu (the menu remembers
        // lastOn: the skill menu opens on Nightmare, item 4).
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, input::KEY_ENTER);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::NEWGAME);
        assert_eq!(doom.menu.item_on, 4);
        // 'y' confirms: nightmare E1M1.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.message_to_print);
        press(&mut doom, b'y');
        assert!(!doom.menu.message_to_print);
        assert!(doom.game.skill == Skill::NIGHTMARE);
        assert!(doom.game.state == GameState::LEVEL);
    }

    #[test]
    fn quit_asks_and_confirms() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        // Quit DOOM is the last main item.
        press(&mut doom, b'q');
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.message_to_print);
        assert!(doom.menu.message_needs_input);
        // 'n' aborts: the message clears and the menu closes.
        press(&mut doom, b'n');
        assert!(!doom.menu.message_to_print);
        assert!(!doom.menu.quit_requested);
        assert!(!doom.menu.active);
        // Re-open: lastOn is Quit (item 5), so ENTER opens
        // the quit message again, and 'y' confirms.
        press(&mut doom, input::KEY_ESCAPE);
        assert_eq!(doom.menu.item_on, 5);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.message_to_print);
        press(&mut doom, b'y');
        assert!(doom.menu.quit_requested);
    }

    #[test]
    fn options_sliders_change_values() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, b'o');
        assert_eq!(doom.menu.item_on, 1);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::OPTIONS);
        // Messages toggle (item 1): showMessages off.
        press(&mut doom, input::KEY_DOWNARROW);
        press(&mut doom, input::KEY_ENTER);
        assert!(!doom.menu.show_messages);
        // Detail toggle (item 2).
        press(&mut doom, input::KEY_DOWNARROW);
        press(&mut doom, input::KEY_ENTER);
        assert_eq!(doom.menu.detail_level, 1);
        // Screen size slider (item 3): right grows it.
        press(&mut doom, input::KEY_DOWNARROW);
        let size = doom.menu.screen_size;
        press(&mut doom, input::KEY_RIGHTARROW);
        assert_eq!(doom.menu.screen_size, size + 1);
        press(&mut doom, input::KEY_LEFTARROW);
        assert_eq!(doom.menu.screen_size, size);
        // F5 toggles detail from outside the menu.
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, input::KEY_F5);
        assert_eq!(doom.menu.detail_level, 0);
        // '=' / '-' resize from outside the menu.
        press(&mut doom, input::KEY_EQUALS);
        assert_eq!(doom.menu.screen_size, size + 1);
        press(&mut doom, input::KEY_MINUS);
        assert_eq!(doom.menu.screen_size, size);
    }

    #[test]
    fn f_keys_work_with_the_menu_closed() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.tick();
        // F8 toggles messages.
        press(&mut doom, input::KEY_F8);
        assert!(!doom.menu.show_messages);
        press(&mut doom, input::KEY_F8);
        assert!(doom.menu.show_messages);
        // F1 opens the Read This screen.
        press(&mut doom, input::KEY_F1);
        assert!(doom.menu.active);
        assert!(doom.menu.current == MenuId::READTHIS1);
        // Forward goes to Read This 2.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::READTHIS2);
        // Forward returns to the main menu.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::MAIN);
    }

    #[test]
    fn read_this_draws_the_help_screen() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        press(&mut doom, input::KEY_ESCAPE);
        press(&mut doom, b'r');
        assert_eq!(doom.menu.item_on, 4);
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.current == MenuId::READTHIS1);
        // One tick draws it (the drawer runs in display()).
        doom.tick();
        assert!(doom.menu.in_help_screens);
        assert_eq!(doom.menu.read1_x, 280);
        assert_eq!(doom.menu.read1_y, 185);
    }

    #[test]
    fn save_menu_string_input() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Start a game so saving is allowed. Tick once so
        // the title is running, then defer the new game.
        doom.tick();
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::LEVEL);
        // Open the save menu (F2).
        press(&mut doom, input::KEY_F2);
        assert!(doom.menu.current == MenuId::SAVE);
        // Slot 1 is "empty slot"; Enter starts string input.
        press(&mut doom, input::KEY_ENTER);
        assert!(doom.menu.save_string_enter);
        assert_eq!(doom.menu.savegame_lens[0], 0);
        // Type a name: letters arrive lowercase, are stored
        // uppercase (the vanilla keyboard mapping).
        press(&mut doom, b't');
        press(&mut doom, b'e');
        press(&mut doom, b's');
        press(&mut doom, b't');
        assert_eq!(&doom.menu.savegame_strings[0][..4], b"TEST");
        // Backspace removes the last char.
        press(&mut doom, input::KEY_BACKSPACE);
        assert_eq!(&doom.menu.savegame_strings[0][..3], b"TES");
        // Escape restores the old string ("empty slot").
        press(&mut doom, input::KEY_ESCAPE);
        assert!(!doom.menu.save_string_enter);
        assert_eq!(&doom.menu.savegame_strings[0][..doom.menu.savegame_lens[0]], b"empty slot");
    }

    #[test]
    fn menu_draws_without_panicking() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Draw every menu and the help screens once.
        let menus = [
            MenuId::MAIN,
            MenuId::EPISODE,
            MenuId::NEWGAME,
            MenuId::OPTIONS,
            MenuId::READTHIS1,
            MenuId::READTHIS2,
            MenuId::SOUND,
            MenuId::LOAD,
            MenuId::SAVE,
        ];
        let mut i: usize = 0;
        while i < menus.len() {
            doom.menu.active = true;
            doom.menu.current = menus[i];
            doom.menu.item_on = 0;
            doom.tick();
            i = i + 1;
        }
        // And a message.
        doom.start_message(ENDGAME.as_bytes(), Some(MessageRoutine::ENDGAMERESPONSE), true);
        doom.tick();
        assert!(doom.menu.message_to_print);
    }
