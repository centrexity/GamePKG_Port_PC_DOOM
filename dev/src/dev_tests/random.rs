    use super::*;

    #[test]
    fn first_values_match_table() {
        // M_Random increments first: the first call returns
        // RNDTABLE[1], not RNDTABLE[0].
        let mut r = Random::new();
        assert_eq!(r.next_rnd(), RNDTABLE[1]);
        assert_eq!(r.next_rnd(), RNDTABLE[2]);
        assert_eq!(r.next_rnd(), RNDTABLE[3]);
        assert_eq!(r.next_rnd(), 222);
        assert_eq!(r.next_rnd(), 241);
        assert_eq!(r.next_rnd(), 149);
    }

    #[test]
    fn wraps_after_256() {
        // 256 calls consume RNDTABLE[1..=255] then RNDTABLE[0];
        // the next call wraps back to RNDTABLE[1].
        let mut r = Random::new();
        let mut i = 0;
        while i < 256 {
            let expect = RNDTABLE[(i + 1) & 255];
            assert_eq!(r.next_rnd(), expect);
            i = i + 1;
        }
        assert_eq!(r.next_rnd(), RNDTABLE[1]);
        assert_eq!(r.next_rnd(), RNDTABLE[2]);
    }

    #[test]
    fn p_random_uses_own_index() {
        let mut r = Random::new();
        assert_eq!(r.next_p(), RNDTABLE[1]);
        assert_eq!(r.next_p(), RNDTABLE[2]);
        // M_Random's index is untouched by P_Random.
        assert_eq!(r.next_rnd(), RNDTABLE[1]);
    }

    #[test]
    fn clear_resets_both() {
        let mut r = Random::new();
        let _ = r.next_rnd();
        let _ = r.next_p();
        r.clear();
        assert_eq!(r.next_rnd(), RNDTABLE[1]);
        assert_eq!(r.next_p(), RNDTABLE[1]);
    }

    #[test]
    fn table_has_256_entries() {
        assert_eq!(RNDTABLE.len(), 256);
        assert_eq!(RNDTABLE[255], 249);
    }
