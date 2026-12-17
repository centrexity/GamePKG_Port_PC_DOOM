    use super::*;

    #[test]
    fn tag_values_match_z_zone_h() {
        assert_eq!(PU_STATIC, 1);
        assert_eq!(PU_SOUND, 2);
        assert_eq!(PU_MUSIC, 3);
        assert_eq!(PU_FREE, 4);
        assert_eq!(PU_LEVEL, 5);
        assert_eq!(PU_LEVSPEC, 6);
        assert_eq!(PU_PURGELEVEL, 7);
        assert_eq!(PU_CACHE, 8);
        assert_eq!(PU_NUM_TAGS, 9);
    }

    #[test]
    fn alloc_free_round_trip() {
        let mut z = Zone::new(1024);
        assert_eq!(z.z_capacity(), 1024);
        assert_eq!(z.used(), 0);
        let p = z.z_alloc(100, PU_STATIC).expect("alloc");
        assert_eq!(p.0, 0);
        assert!(z.used() >= 100);
        z.z_free(p);
        assert_eq!(z.used(), 0);
        // The whole zone is usable again after the free.
        let q = z.z_alloc(1024, PU_STATIC).expect("alloc after free");
        assert_eq!(q.0, 0);
        z.z_free(q);
        assert_eq!(z.used(), 0);
    }

    #[test]
    fn out_of_memory_returns_none() {
        let mut z = Zone::new(64);
        let p = z.z_alloc(64, PU_STATIC).expect("fits exactly");
        assert!(z.z_alloc(8, PU_STATIC).is_none());
        z.z_free(p);
        assert!(z.z_alloc(8, PU_STATIC).is_some());
    }

    #[test]
    fn free_tag_frees_only_that_tag() {
        let mut z = Zone::new(1024);
        let a = z.z_alloc(64, PU_LEVEL).expect("a");
        let b = z.z_alloc(64, PU_STATIC).expect("b");
        let c = z.z_alloc(64, PU_LEVEL).expect("c");
        z.free_tag(PU_LEVEL);
        // a and c are gone; b still holds its bytes.
        z.bytes_mut(b, 4)[0] = 0xaa;
        assert_eq!(z.z_bytes(b, 4)[0], 0xaa);
        assert_eq!(z.used(), 64);
        // Freed space is reusable.
        let d = z.z_alloc(64, PU_CACHE).expect("reuse freed level space");
        assert_eq!(d.0, a.0);
        z.z_free(b);
        z.z_free(c);
        z.z_free(d);
        assert_eq!(z.used(), 0);
    }

    #[test]
    fn free_tags_frees_inclusive_range() {
        let mut z = Zone::new(1024);
        let a = z.z_alloc(64, PU_LEVEL).expect("a");
        let b = z.z_alloc(64, PU_LEVSPEC).expect("b");
        let c = z.z_alloc(64, PU_STATIC).expect("c");
        z.free_tags(PU_LEVEL, PU_LEVSPEC);
        assert_eq!(z.used(), 64);
        z.z_free(a);
        z.z_free(b);
        z.z_free(c);
        assert_eq!(z.used(), 0);
    }

    #[test]
    fn bytes_written_through_bytes_mut_read_back() {
        let mut z = Zone::new(256);
        let p = z.z_alloc(16, PU_STATIC).expect("alloc");
        let w = z.bytes_mut(p, 16);
        let mut i: usize = 0;
        while i < 16 {
            w[i] = (i as u8) + 1;
            i = i + 1;
        }
        let r = z.z_bytes(p, 16);
        let mut j: usize = 0;
        while j < 16 {
            assert_eq!(r[j], (j as u8) + 1);
            j = j + 1;
        }
    }

    #[test]
    fn change_tag_moves_block_between_ranges() {
        let mut z = Zone::new(256);
        let p = z.z_alloc(64, PU_LEVEL).expect("alloc");
        z.change_tag(p, PU_STATIC);
        z.free_tag(PU_LEVEL);
        assert_eq!(z.used(), 64);
        z.free_tag(PU_STATIC);
        assert_eq!(z.used(), 0);
    }

    #[test]
    fn adjacent_frees_coalesce() {
        let mut z = Zone::new(256);
        let a = z.z_alloc(64, PU_STATIC).expect("a");
        let b = z.z_alloc(64, PU_STATIC).expect("b");
        z.z_free(a);
        z.z_free(b);
        // One 256-byte block again after coalescing.
        assert!(z.z_alloc(256, PU_STATIC).is_some());
    }
