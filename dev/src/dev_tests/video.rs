use crate::wad::WadLump;
    use super::*;

    #[test]
    fn load_palette_from_real_wad() {
        let bytes = match crate::dev_tests::common::read_test_wad() {
            Some(b) => b,
            None => return,
        };
        let wad = crate::dev_tests::common::test_wad_from_bytes(bytes);
        // PLAYPAL is 10752 bytes = 14 palettes of 768.
        let playpal = match lump_data(&wad, "PLAYPAL") {
            Some(d) => d,
            None => panic!("PLAYPAL lump missing"),
        };
        assert_eq!(playpal.len(), 10752);
        let mut video = Video::new();
        assert!(video.load_palette(&wad));
        // Palette 0 is the first 768 bytes: spot-check index 0,
        // a mid index and index 255 against the lump bytes.
        assert_eq!(video.palette[0], playpal[0]);
        assert_eq!(video.palette[1], playpal[1]);
        assert_eq!(video.palette[2], playpal[2]);
        assert_eq!(video.palette[3 * 128], playpal[3 * 128]);
        assert_eq!(video.palette[3 * 128 + 1], playpal[3 * 128 + 1]);
        assert_eq!(video.palette[3 * 128 + 2], playpal[3 * 128 + 2]);
        assert_eq!(video.palette[3 * 255], playpal[3 * 255]);
        assert_eq!(video.palette[3 * 255 + 1], playpal[3 * 255 + 1]);
        assert_eq!(video.palette[3 * 255 + 2], playpal[3 * 255 + 2]);
        // Palette 0 is not all black: index 0 is black, others vary.
        assert_eq!(video.palette[0], 0);
        assert_eq!(video.palette[1], 0);
        assert_eq!(video.palette[2], 0);
        let mut nonzero = false;
        let mut i: usize = 3;
        while i < PALETTE_BYTES {
            if video.palette[i] != 0 {
                nonzero = true;
            }
            i = i + 1;
        }
        assert!(nonzero);
    }

    #[test]
    fn load_colormap_from_real_wad() {
        let bytes = match crate::dev_tests::common::read_test_wad() {
            Some(b) => b,
            None => return,
        };
        let wad = crate::dev_tests::common::test_wad_from_bytes(bytes);
        let lump = match lump_data(&wad, "COLORMAP") {
            Some(d) => d,
            None => panic!("COLORMAP lump missing"),
        };
        assert_eq!(lump.len(), 8704);
        let mut video = Video::new();
        assert!(video.load_colormap(&wad));
        assert_eq!(video.colormap.len(), 8704);
        assert_eq!(video.colormap[0], lump[0]);
        assert_eq!(video.colormap[255], lump[255]);
        assert_eq!(video.colormap[8703], lump[8703]);
    }

    #[test]
    fn load_palette_missing_or_short_returns_false() {
        // Empty WAD: no lumps at all.
        let empty = Wad {
            data: Vec::new(),
            lumps: Vec::new(),
        };
        let mut video = Video::new();
        assert!(!video.load_palette(&empty));
        assert!(!video.load_colormap(&empty));
        assert_eq!(video.palette[0], 0);
        assert!(video.colormap.is_empty());
        // PLAYPAL present but short (100 bytes, not 768).
        let mut name = [0u8; 8];
        name[0] = b'P';
        name[1] = b'L';
        name[2] = b'A';
        name[3] = b'Y';
        name[4] = b'P';
        name[5] = b'A';
        name[6] = b'L';
        let mut data: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < 100 {
            data.push(7);
            i = i + 1;
        }
        let mut lumps: Vec<WadLump> = Vec::new();
        lumps.push(WadLump {
            name: name,
            position: 0,
            size: 100,
        });
        let short = Wad {
            data: data,
            lumps: lumps,
        };
        assert!(!video.load_palette(&short));
        assert_eq!(video.palette[0], 0);
    }

    #[test]
    fn to_rgba_maps_known_indices() {
        let mut video = Video::new();
        video.palette[0] = 10;
        video.palette[1] = 20;
        video.palette[2] = 30;
        video.palette[3] = 40;
        video.palette[4] = 50;
        video.palette[5] = 60;
        video.palette[3 * 255] = 70;
        video.palette[3 * 255 + 1] = 80;
        video.palette[3 * 255 + 2] = 90;
        video.frame[0] = 0;
        video.frame[1] = 1;
        video.frame[2] = 255;
        let mut out = [0u8; SCREEN_SIZE * 4];
        video.to_rgba(&mut out);
        assert_eq!(out[0], 10);
        assert_eq!(out[1], 20);
        assert_eq!(out[2], 30);
        assert_eq!(out[3], 255);
        assert_eq!(out[4], 40);
        assert_eq!(out[5], 50);
        assert_eq!(out[6], 60);
        assert_eq!(out[7], 255);
        assert_eq!(out[8], 70);
        assert_eq!(out[9], 80);
        assert_eq!(out[10], 90);
        assert_eq!(out[11], 255);
    }

    #[test]
    fn clear_fills_frame() {
        let mut video = Video::new();
        video.clear(0xab);
        let mut i: usize = 0;
        while i < SCREEN_SIZE {
            assert_eq!(video.frame[i], 0xab);
            i = i + 1;
        }
        video.clear(0);
        let mut i: usize = 0;
        while i < SCREEN_SIZE {
            assert_eq!(video.frame[i], 0);
            i = i + 1;
        }
    }
