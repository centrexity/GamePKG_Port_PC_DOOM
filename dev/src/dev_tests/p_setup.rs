    use super::*;
    use crate::doom::Doom;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    #[test]
    fn e1m1_load_counts() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        setup_level(&mut doom, 1, 1, 1, Skill::MEDIUM);
        // Exact counts from the registered DOOM.WAD E1M1
        // lumps (verified against the lump directory, in
        // order: THINGS 1380, LINEDEFS 6650, SIDEDEFS
        // 19440, VERTEXES 1868, SEGS 8784, SSECTORS 948,
        // NODES 6608, SECTORS 2210, REJECT 904).
        assert_eq!(doom.level.vertexes.len(), 467);
        assert_eq!(doom.level.lines.len(), 475);
        assert_eq!(doom.level.sides.len(), 648);
        assert_eq!(doom.level.sectors.len(), 85);
        assert_eq!(doom.level.subsectors.len(), 237);
        assert_eq!(doom.level.segs.len(), 732);
        assert_eq!(doom.level.nodes.len(), 236);
        // REJECT is 904 bytes; the (85*85+7)/8 = 904
        // minimum is exactly met, so no padding is added.
        assert_eq!(doom.level.reject.len(), 904);
        // Blockmap: header says the map spans blocks;
        // every block has a line list.
        assert!(doom.level.blockmap.width > 0);
        assert!(doom.level.blockmap.height > 0);
        assert_eq!(
            doom.level.blockmap.lines.len(),
            (doom.level.blockmap.width * doom.level.blockmap.height) as usize
        );
        assert_eq!(
            doom.level.blockmap.links.len(),
            doom.level.blockmap.lines.len()
        );
        // Every subsector resolved a sector; every sector
        // got lines from group_lines.
        let mut i: usize = 0;
        while i < doom.level.subsectors.len() {
            assert!(doom.level.subsectors[i].sector < doom.level.sectors.len());
            i = i + 1;
        }
        let mut s: usize = 0;
        while s < doom.level.sectors.len() {
            assert!(!doom.level.sectors[s].lines.is_empty());
            s = s + 1;
        }
        assert_eq!(doom.level.leveltime, 0);
        assert!(doom.level.totalkills > 0);
        assert!(doom.level.totalitems > 0);
        // Exact totals at Medium skill (skill filter +
        // MOBJINFO COUNTKILL / COUNTITEM flags).
        assert_eq!(doom.level.totalkills, 6);
        assert_eq!(doom.level.totalitems, 37);
    }

    #[test]
    fn e1m1_player_start() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        setup_level(&mut doom, 1, 1, 1, Skill::MEDIUM);
        // E1M1 player 1 start thing: (1056, -3616), angle 90.
        let mo = match doom.game.players[0].mo {
            Some(m) => m,
            None => panic!("player 1 mobj not spawned"),
        };
        assert_eq!(doom.level.mobjs[mo].x, 1056 << FRACBITS);
        assert_eq!(doom.level.mobjs[mo].y, -3616 << FRACBITS);
        assert_eq!(doom.level.mobjs[mo].angle, ANG45 * 2);
        assert!(doom.level.mobjs[mo].mobj_type == MobjType::PLAYER);
        assert_eq!(doom.game.players[0].health, 100);
        assert_eq!(doom.game.players[0].viewheight, VIEWHEIGHT);
        assert!(doom.game.players[0].state == PlayerState::LIVE);
    }

    #[test]
    fn missing_map_leaves_empty_level() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        setup_level(&mut doom, 5, 1, 1, Skill::MEDIUM);
        // The test WAD is registered Doom (episodes 1-3
        // only); E5M1 does not exist, so the level stays
        // empty instead of failing.
        assert_eq!(doom.level.vertexes.len(), 0);
        assert_eq!(doom.level.lines.len(), 0);
        assert_eq!(doom.level.mobjs.len(), 0);
    }

    #[test]
    fn lump_readers_are_little_endian() {
        let data: [u8; 4] = [0x34, 0x12, 0x80, 0xff];
        assert_eq!(lump_i16(&data, 0), 0x1234);
        assert_eq!(lump_i16(&data, 2), -128);
        assert_eq!(lump_u16(&data, 2), 0xff80);
        assert_eq!(lump_i16(&data, 3), 0);
        assert_eq!(lump_u16(&data, 99), 0);
    }
