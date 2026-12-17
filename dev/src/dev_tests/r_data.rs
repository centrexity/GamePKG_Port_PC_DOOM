    use super::*;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    fn name8(s: &str) -> [u8; 8] {
        let mut n = [0u8; 8];
        let b = s.as_bytes();
        let mut i: usize = 0;
        while i < 8 && i < b.len() {
            n[i] = b[i];
            i = i + 1;
        }
        n
    }

    #[test]
    fn init_data_ranges_and_counts() {
        let mut doom = load_doom();
        init_data(&mut doom);
        let r = &doom.rdata;
        // Directory markers in the registered DOOM.WAD.
        assert_eq!(r.firstflat, 2082);
        assert_eq!(r.lastflat, 2192);
        assert_eq!(r.numflats, 111);
        assert_eq!(r.firstpatch, 1724);
        assert_eq!(r.lastpatch, 2079);
        assert_eq!(r.numpatches, 356);
        assert_eq!(r.firstspritelump, 958);
        assert_eq!(r.lastspritelump, 1721);
        assert_eq!(r.numspritelumps, 764);
        // TEXTURE1 (125) + TEXTURE2 (161).
        assert_eq!(r.textures.len(), 286);
        assert_eq!(r.flattranslation.len(), 111);
        assert_eq!(r.texturetranslation.len(), 286);
        assert_eq!(r.spritewidth.len(), 764);
        // Identity translations.
        assert_eq!(r.flattranslation[0], 0);
        assert_eq!(r.flattranslation[110], 110);
        assert_eq!(r.texturetranslation[285], 285);
    }

    #[test]
    fn texture_lookup_and_heights() {
        let mut doom = load_doom();
        init_data(&mut doom);
        let r = &doom.rdata;
        // BIGDOOR1 is texture 1, 128x96 in the WAD.
        let big = texture_num_for_name(r, &name8("BIGDOOR1"));
        assert_eq!(big, 1);
        assert_eq!(r.textures[1].width, 128);
        assert_eq!(r.textures[1].height, 96);
        assert_eq!(texture_height(r, 1), 96 << FRACBITS);
        // AASTINKY is texture 0, 24x72, two patches.
        assert_eq!(texture_num_for_name(r, &name8("AASTINKY")), 0);
        assert_eq!(r.textures[0].width, 24);
        assert_eq!(r.textures[0].height, 72);
        assert_eq!(texture_height(r, 0), 72 << FRACBITS);
        // Case-insensitive, like strncasecmp in C.
        assert_eq!(texture_num_for_name(r, &name8("bigdoor1")), 1);
        // Missing texture, NoTexture marker, bad index.
        assert_eq!(texture_num_for_name(r, &name8("NOPE1234")), -1);
        assert_eq!(texture_num_for_name(r, &name8("-")), -1);
        assert_eq!(texture_height(r, -1), 0);
        assert_eq!(texture_height(r, 286), 0);
        assert_eq!(texture_height(r, 9999), 0);
    }

    #[test]
    fn flat_and_patch_lookup() {
        let mut doom = load_doom();
        init_data(&mut doom);
        // FLOOR7_2 is the first flat after the F1_START marker.
        let f = flat_num_for_name(&doom.rdata, &doom.wad, &name8("FLOOR7_2"));
        assert!(f >= 0);
        assert_eq!(doom.wad.lumps[(doom.rdata.firstflat + f) as usize].name, name8("FLOOR7_2"));
        assert_eq!(flat_num_for_name(&doom.rdata, &doom.wad, &name8("NOPE1234")), -1);
        // A patch inside the P range: WALL00_3 is the first
        // PNAMES entry. (BRDR_T is a real lump, but it lives
        // outside P_START..P_END, so it is not a patch by
        // this lookup — the range restriction is deliberate.)
        let p = patch_num_for_name(&doom.rdata, &doom.wad, &name8("WALL00_3"));
        assert!(p >= 0);
        assert_eq!(doom.wad.lumps[p as usize].name, name8("WALL00_3"));
        assert_eq!(patch_num_for_name(&doom.rdata, &doom.wad, &name8("BRDR_T")), -1);
        assert_eq!(patch_num_for_name(&doom.rdata, &doom.wad, &name8("NOPE1234")), -1);
        // A flat name is not a patch and vice versa.
        assert_eq!(patch_num_for_name(&doom.rdata, &doom.wad, &name8("FLOOR7_2")), -1);
        assert_eq!(flat_num_for_name(&doom.rdata, &doom.wad, &name8("BRDR_T")), -1);
    }

    #[test]
    fn sprite_lump_headers() {
        let mut doom = load_doom();
        init_data(&mut doom);
        let r = &doom.rdata;
        // First sprite lump is CHGGA0: 114 wide, leftoffset
        // -104, topoffset -117 (from the patch header).
        assert_eq!(r.spritewidth[0], 114 << FRACBITS);
        assert_eq!(r.spriteoffset[0], -104 << FRACBITS);
        assert_eq!(r.spritetopoffset[0], -117 << FRACBITS);
    }

    #[test]
    fn get_column_single_and_composite() {
        let mut doom = load_doom();
        init_data(&mut doom);
        // BIGDOOR1 (texture 1) is multi-patch: every column
        // is composited. Column 0 must be non-trivial and the
        // result must be stable across calls (cached).
        let c0 = get_column(&mut doom.rdata, &doom.wad, 1, 0);
        let c0b = get_column(&mut doom.rdata, &doom.wad, 1, 0);
        assert_eq!(c0, c0b);
        let mut nonzero = false;
        let mut i: usize = 0;
        while i < 128 {
            if c0[i] != 0 {
                nonzero = true;
            }
            i = i + 1;
        }
        assert!(nonzero);
        // Column index wraps by the widthmask (128 -> 0).
        let cwrap = get_column(&mut doom.rdata, &doom.wad, 1, 128);
        assert_eq!(cwrap, c0);
        // The composite cache is populated after a
        // multi-patch lookup.
        assert!(doom.rdata.textures[1].composite.is_some());
        // AASTINKY (texture 0, 24 wide, 72 high) is also
        // multi-patch; its columns are 72 bytes of data.
        let a0 = get_column(&mut doom.rdata, &doom.wad, 0, 0);
        let mut anonz = false;
        let mut i: usize = 0;
        while i < 72 {
            if a0[i] != 0 {
                anonz = true;
            }
            i = i + 1;
        }
        assert!(anonz);
        // Invalid texture / negative column mask still
        // returns a zero column instead of panicking.
        assert_eq!(get_column(&mut doom.rdata, &doom.wad, -1, 0), [0u8; 128]);
        assert_eq!(get_column(&mut doom.rdata, &doom.wad, 286, 0), [0u8; 128]);
    }

    #[test]
    fn get_column_single_patch_matches_patch_lump() {
        let mut doom = load_doom();
        init_data(&mut doom);
        // Find a single-patch texture and check its column
        // against the raw patch lump bytes at colofs.
        let mut t: usize = 0;
        let mut found = false;
        while t < doom.rdata.textures.len() {
            if doom.rdata.textures[t].patches.len() == 1
                && doom.rdata.textures[t].collump[0] >= 0
            {
                found = true;
                break;
            }
            t = t + 1;
        }
        assert!(found);
        let tex = &doom.rdata.textures[t];
        let lump = tex.collump[0];
        let ofs = tex.colofs[0];
        assert!(lump >= 0);
        let data = doom.wad.lump_data(lump as usize);
        let col = get_column(&mut doom.rdata, &doom.wad, t as i32, 0);
        let mut k: usize = 0;
        while k < 128 {
            let want = if ofs + k < data.len() { data[ofs + k] } else { 0 };
            assert_eq!(col[k], want);
            k = k + 1;
        }
        // Single-patch textures do not build a composite.
        assert!(doom.rdata.textures[t].composite.is_none());
    }
