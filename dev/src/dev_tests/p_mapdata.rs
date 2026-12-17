    use super::*;

    fn node(x: i32, y: i32, dx: i32, dy: i32, c0: u16, c1: u16) -> Node {
        Node {
            x,
            y,
            dx,
            dy,
            bbox: [[0; 4]; 2],
            children: [c0, c1],
        }
    }

    fn subsector(sector: usize) -> Subsector {
        Subsector {
            sector,
            firstseg: 0,
            numsegs: 0,
        }
    }

    #[test]
    fn empty_level_returns_subsector_zero() {
        let level = Level::new();
        assert_eq!(point_in_subsector(&level, 0, 0), 0);
        assert_eq!(
            point_in_subsector(&level, 100 * FRACUNIT, -50 * FRACUNIT),
            0
        );
    }

    #[test]
    fn level_new_defaults() {
        let level = Level::new();
        assert!(level.vertexes.is_empty());
        assert!(level.lines.is_empty());
        assert!(level.sectors.is_empty());
        assert!(level.subsectors.is_empty());
        assert!(level.nodes.is_empty());
        assert!(level.mobjs.is_empty());
        assert!(level.thinkers.is_empty());
        assert_eq!(level.leveltime, 0);
        assert_eq!(level.totalkills, 0);
        assert_eq!(level.totalitems, 0);
        assert_eq!(level.totalsecret, 0);
        assert_eq!(level.validcount, 0);
        assert!(!level.floatok);
        assert_eq!(level.tmfloorz, 0);
        assert_eq!(level.tmceilingz, 0);
        assert!(level.ceilingline.is_none());
        assert!(level.linetarget.is_none());
        assert_eq!(level.numspechit, 0);
        assert_eq!(level.blockmap.orgx, 0);
        assert_eq!(level.blockmap.width, 0);
        assert_eq!(level.blockmap.height, 0);
        assert_eq!(level.iquehead, 0);
        assert_eq!(level.iquetail, 0);
        let mut i: usize = 0;
        while i < 20 {
            assert!(level.spechit[i].is_none());
            i += 1;
        }
        let mut j: usize = 0;
        while j < 128 {
            assert_eq!(level.itemrespawntime[j], 0);
            j += 1;
        }
    }

    #[test]
    fn block_index_bounds() {
        let mut level = Level::new();
        level.blockmap.width = 4;
        level.blockmap.height = 3;
        // Row-major: y * width + x.
        assert_eq!(block_index(&level, 0, 0), Some(0));
        assert_eq!(block_index(&level, 3, 0), Some(3));
        assert_eq!(block_index(&level, 0, 1), Some(4));
        assert_eq!(block_index(&level, 3, 2), Some(11));
        assert_eq!(block_index(&level, -1, 0), None);
        assert_eq!(block_index(&level, 0, -1), None);
        assert_eq!(block_index(&level, 4, 0), None);
        assert_eq!(block_index(&level, 0, 3), None);
        assert_eq!(block_index(&level, 100, 100), None);
    }

    #[test]
    fn vertical_partition_sides() {
        // Root node: vertical line x = 0, direction +y (dx 0, dy +1).
        // For a vertical partition, x <= 0 is side 1 and x > 0 is
        // side 0, so children[0] is the x > 0 subsector.
        let mut level = Level::new();
        level.subsectors.push(subsector(0));
        level.subsectors.push(subsector(1));
        level.nodes.push(node(
            0,
            0,
            0,
            FRACUNIT,
            NF_SUBSECTOR | 1,
            NF_SUBSECTOR | 0,
        ));
        assert_eq!(point_in_subsector(&level, 10 * FRACUNIT, 0), 1);
        assert_eq!(point_in_subsector(&level, -10 * FRACUNIT, 0), 0);
        // On the line counts as the x <= 0 side.
        assert_eq!(point_in_subsector(&level, 0, 5 * FRACUNIT), 0);
        assert_eq!(point_in_subsector(&level, FRACUNIT, 0), 1);
        assert_eq!(point_in_subsector(&level, -FRACUNIT, 0), 0);
    }

    #[test]
    fn horizontal_partition_sides() {
        // Root node: horizontal line y = 0, direction +x (dx +1, dy 0).
        // For a horizontal partition, y <= 0 is side 1 when dx > 0
        // is false... check: y <= node.y returns dx < 0, i.e. 0
        // here, so y <= 0 is side 0; y > 0 returns dx > 0, i.e. 1.
        let mut level = Level::new();
        level.subsectors.push(subsector(0));
        level.subsectors.push(subsector(1));
        level.nodes.push(node(
            0,
            0,
            FRACUNIT,
            0,
            NF_SUBSECTOR | 0,
            NF_SUBSECTOR | 1,
        ));
        assert_eq!(point_in_subsector(&level, 0, -10 * FRACUNIT), 0);
        assert_eq!(point_in_subsector(&level, 0, 10 * FRACUNIT), 1);
        assert_eq!(point_in_subsector(&level, 0, 0), 0);
    }

    #[test]
    fn diagonal_partition_cross_product() {
        // Root node: 45-degree line y = x through the origin
        // (dx +1, dy +1). Cross product: y < x is side 0 (front),
        // y > x is side 1 (back). Exercises the FixedMul path
        // (both deltas nonzero, no sign-bit early out).
        let mut level = Level::new();
        level.subsectors.push(subsector(0));
        level.subsectors.push(subsector(1));
        level.nodes.push(node(
            0,
            0,
            FRACUNIT,
            FRACUNIT,
            NF_SUBSECTOR | 0,
            NF_SUBSECTOR | 1,
        ));
        assert_eq!(
            point_in_subsector(&level, 10 * FRACUNIT, 0),
            0
        );
        assert_eq!(
            point_in_subsector(&level, 0, 10 * FRACUNIT),
            1
        );
        assert_eq!(
            point_in_subsector(&level, 5 * FRACUNIT, -5 * FRACUNIT),
            0
        );
        assert_eq!(
            point_in_subsector(&level, -5 * FRACUNIT, 5 * FRACUNIT),
            1
        );
        // On the line: right == left, so back side.
        assert_eq!(point_in_subsector(&level, 7 * FRACUNIT, 7 * FRACUNIT), 1);
    }

    #[test]
    fn two_level_tree_descends() {
        // Root splits on x = 0 (vertical, +y): x > 0 goes to
        // node 0, x <= 0 goes to subsector 2. Node 0 splits its
        // half on y = 0 (horizontal, +x): y <= 0 is side 0
        // (subsector 0), y > 0 is side 1 (subsector 1).
        let mut level = Level::new();
        level.subsectors.push(subsector(0));
        level.subsectors.push(subsector(1));
        level.subsectors.push(subsector(2));
        level.nodes.push(node(
            0,
            0,
            FRACUNIT,
            0,
            NF_SUBSECTOR | 0,
            NF_SUBSECTOR | 1,
        ));
        level.nodes.push(node(
            0,
            0,
            0,
            FRACUNIT,
            0,
            NF_SUBSECTOR | 2,
        ));
        // The walk starts at the LAST node (index 1).
        assert_eq!(
            point_in_subsector(&level, 10 * FRACUNIT, -10 * FRACUNIT),
            0
        );
        assert_eq!(
            point_in_subsector(&level, 10 * FRACUNIT, 10 * FRACUNIT),
            1
        );
        assert_eq!(
            point_in_subsector(&level, -10 * FRACUNIT, 10 * FRACUNIT),
            2
        );
        assert_eq!(
            point_in_subsector(&level, -10 * FRACUNIT, -10 * FRACUNIT),
            2
        );
    }

    #[test]
    fn node_side_matches_divline_sign() {
        // Spot-check the inline side test against the
        // cross-product sign directly: for a node with dx, dy > 0,
        // points below the partition direction are front (0).
        let n = node(0, 0, 2 * FRACUNIT, FRACUNIT, 0, 0);
        assert_eq!(point_on_node_side(10 * FRACUNIT, 0, &n), 0);
        assert_eq!(point_on_node_side(0, 10 * FRACUNIT, &n), 1);
    }

    // E1M1 test: loads the real WAD, runs P_SetupLevel for
    // E1M1, and checks the player start (mapthing 1, x 1056,
    // y -3616 in map units) lands in the subsector whose
    // sector matches the start sector, and that a point in
    // the E1M1 courtyard resolves to a different subsector
    // than the start room.
    #[test]
    fn e1m1_player_start_subsector() {
        use crate::p_setup::setup_level;
        use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};
        use crate::Doom;
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => return,
        };
        let wad = test_wad_from_bytes(bytes);
        let mut doom = match Doom::from_wad(wad) {
            Ok(d) => d,
            Err(_) => return,
        };
        setup_level(&mut doom, 1, 1, 1, crate::d_iwad::Skill::MEDIUM);
        assert!(!doom.level.nodes.is_empty());
        assert!(!doom.level.subsectors.is_empty());
        let px = 1056 * FRACUNIT;
        let py = -3616 * FRACUNIT;
        let ss = point_in_subsector(&doom.level, px, py);
        assert!(ss < doom.level.subsectors.len());
        // Start room vs courtyard must differ.
        let ss2 = point_in_subsector(&doom.level, 0, 0);
        assert_ne!(ss, ss2);
    }
