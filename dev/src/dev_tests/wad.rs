    use super::*;

    const TEST_WAD: &str = "/home/hatch/workspace/gamepkg-ports-staging/doom/DOOM.WAD";

    fn load_test_wad() -> Wad {
        let bytes = crate::dev_tests::common::read_test_wad().expect("test WAD missing");
        Wad::open(bytes).expect("test WAD should open")
    }

    #[test]
    fn opens_real_wad_with_2194_lumps() {
        let wad = load_test_wad();
        assert_eq!(wad.lump_count(), 2194);
        assert_eq!(wad.wad_len(), 11159840);
    }

    #[test]
    fn known_lumps_found_with_wad_sizes() {
        let wad = load_test_wad();
        let title = wad.find_str("TITLEPIC").expect("TITLEPIC");
        assert_eq!(wad.get_lump(title).unwrap().size, 68168);
        assert_eq!(wad.lump_data(title).len(), 68168);
        let pal = wad.find_str("PLAYPAL").expect("PLAYPAL");
        assert_eq!(wad.get_lump(pal).unwrap().size, 10752);
        let cmap = wad.find_str("COLORMAP").expect("COLORMAP");
        assert_eq!(wad.get_lump(cmap).unwrap().size, 8704);
        // E1M1 is a zero-size marker lump: found, but empty.
        let e1m1 = wad.find_str("E1M1").expect("E1M1");
        assert_eq!(wad.get_lump(e1m1).unwrap().size, 0);
        assert_eq!(wad.lump_data(e1m1).len(), 0);
    }

    #[test]
    fn find_exact_8_byte_name() {
        let wad = load_test_wad();
        let name: [u8; 8] = [b'P', b'L', b'A', b'Y', b'P', b'A', b'L', 0];
        assert_eq!(wad.find(&name), wad.find_str("PLAYPAL"));
    }

    #[test]
    fn missing_name_returns_none() {
        let wad = load_test_wad();
        assert!(wad.find_str("NOPE1234").is_none());
        assert!(wad.find_str("NOTHERE").is_none());
        assert!(wad.get_lump(2194).is_none());
        assert_eq!(wad.lump_data(2194).len(), 0);
    }

    #[test]
    fn truncated_and_bad_magic_rejected() {
        // Too small for a header.
        let r = Wad::open(vec![0u8; 11]);
        assert!(matches_error(&r, 0));
        // Bad magic.
        let mut bad = vec![0u8; 12];
        bad[0] = b'X';
        bad[1] = b'W';
        bad[2] = b'A';
        bad[3] = b'D';
        let r = Wad::open(bad);
        assert!(matches_error(&r, 1));
        // Directory past end of file.
        let mut bad_dir = vec![0u8; 12];
        bad_dir[0] = b'I';
        bad_dir[1] = b'W';
        bad_dir[2] = b'A';
        bad_dir[3] = b'D';
        bad_dir[4] = 1;
        bad_dir[8] = 100;
        let r = Wad::open(bad_dir);
        assert!(matches_error(&r, 2));
        // Lump out of range.
        let mut bad_lump = vec![0u8; 12 + 16];
        bad_lump[0] = b'I';
        bad_lump[1] = b'W';
        bad_lump[2] = b'A';
        bad_lump[3] = b'D';
        bad_lump[4] = 1;
        bad_lump[8] = 12;
        bad_lump[12] = 100;
        bad_lump[16] = 100;
        let r = Wad::open(bad_lump);
        assert!(matches_error(&r, 3));
    }

    // WadError has no Debug (no derives in the guest), so tests
    // classify errors by code: 0 TooSmall, 1 BadMagic,
    // 2 BadDirectory, 3 BadLump, 4 UnknownIwad.
    fn matches_error(r: &Result<Wad, WadError>, code: u32) -> bool {
        match r {
            Ok(_) => false,
            Err(e) => match e {
                WadError::TOOSMALL => code == 0,
                WadError::BADMAGIC => code == 1,
                WadError::BADDIRECTORY => code == 2,
                WadError::BADLUMP => code == 3,
                WadError::UNKNOWNIWAD => code == 4,
            },
        }
    }
