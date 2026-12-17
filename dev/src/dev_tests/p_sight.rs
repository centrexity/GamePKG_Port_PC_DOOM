    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::info::MobjType;
    use crate::p_setup::setup_level;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_level() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        setup_level(&mut doom, 1, 1, 1, Skill::MEDIUM);
        Some(doom)
    }

    fn player_mobj(doom: &Doom) -> Option<usize> {
        let mut i: usize = 0;
        while i < doom.level.mobjs.len() {
            if !doom.level.mobjs[i].removed
                && doom.level.mobjs[i].mobj_type == MobjType::PLAYER
            {
                return Some(i);
            }
            i = i + 1;
        }
        None
    }

    fn sector_of(doom: &Doom, idx: usize) -> usize {
        let ss = doom.level.mobjs[idx].subsector;
        doom.level.subsectors[ss].sector
    }

    #[test]
    fn sight_to_self_is_open() {
        let mut doom = match real_level() {
            Some(d) => d,
            None => return,
        };
        let player = match player_mobj(&doom) {
            Some(p) => p,
            None => return,
        };
        assert!(check_sight(&mut doom, player, player));
    }

    #[test]
    fn sight_same_sector_is_open() {
        let mut doom = match real_level() {
            Some(d) => d,
            None => return,
        };
        let player = match player_mobj(&doom) {
            Some(p) => p,
            None => return,
        };
        let psector = sector_of(&doom, player);
        // Another mobj in the player's own sector (a pickup
        // or decoration in the start room) must be visible.
        let mut i: usize = 0;
        let mut found = false;
        while i < doom.level.mobjs.len() {
            if i != player
                && !doom.level.mobjs[i].removed
                && sector_of(&doom, i) == psector
            {
                found = true;
                assert!(check_sight(&mut doom, player, i));
                break;
            }
            i = i + 1;
        }
        if !found {
            return;
        }
    }

    #[test]
    fn sight_reject_matrix_blocks() {
        let mut doom = match real_level() {
            Some(d) => d,
            None => return,
        };
        let player = match player_mobj(&doom) {
            Some(p) => p,
            None => return,
        };
        let psector = sector_of(&doom, player);
        let numsectors = doom.level.sectors.len();
        // Find a mobj in a sector the REJECT table says the
        // player's sector cannot see; check_sight must
        // refuse it on the fast path alone.
        let mut i: usize = 0;
        let mut found = false;
        while i < doom.level.mobjs.len() {
            if i != player && !doom.level.mobjs[i].removed {
                let s2 = sector_of(&doom, i);
                let pnum = psector * numsectors + s2;
                let bytenum = pnum >> 3;
                let bitnum = 1u8 << (pnum & 7);
                if bytenum < doom.level.reject.len()
                    && doom.level.reject[bytenum] & bitnum != 0
                {
                    found = true;
                    assert!(!check_sight(&mut doom, player, i));
                    break;
                }
            }
            i = i + 1;
        }
        if !found {
            return;
        }
    }
