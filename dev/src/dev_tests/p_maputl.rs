    use super::*;
    use crate::p_mapdata::{Line, Sector, SlopeType, Subsector, Vertex};

    fn hand_line(level: &mut Level, x1: i32, y1: i32, x2: i32, y2: i32) -> usize {
        let v1 = level.vertexes.len();
        level.vertexes.push(Vertex { x: x1, y: y1 });
        let v2 = level.vertexes.len();
        level.vertexes.push(Vertex { x: x2, y: y2 });
        let dx = x2 - x1;
        let dy = y2 - y1;
        let slopetype = if dy == 0 {
            SlopeType::HORIZONTAL
        } else if dx == 0 {
            SlopeType::VERTICAL
        } else if (dx > 0) == (dy > 0) {
            SlopeType::POSITIVE
        } else {
            SlopeType::NEGATIVE
        };
        level.lines.push(Line {
            v1: v1,
            v2: v2,
            dx: dx,
            dy: dy,
            flags: 0,
            special: 0,
            tag: 0,
            sidenum: [-1, -1],
            bbox: [0, 0, 0, 0],
            slopetype: slopetype,
            frontsector: 0,
            backsector: None,
            validcount: 0,
        });
        level.lines.len() - 1
    }

    #[test]
    fn aprox_distance_matches_c() {
        // dx=3, dy=4 (fixed): 3+4-(3>>1) = 5.5 units.
        assert_eq!(
            aprox_distance(3 * FRACUNIT, 4 * FRACUNIT),
            11 * FRACUNIT / 2
        );
        assert_eq!(aprox_distance(0, 0), 0);
        assert_eq!(
            aprox_distance(-3 * FRACUNIT, 4 * FRACUNIT),
            aprox_distance(3 * FRACUNIT, 4 * FRACUNIT)
        );
        // dx > dy: dx+dy-(dy>>1).
        assert_eq!(
            aprox_distance(4 * FRACUNIT, 3 * FRACUNIT),
            11 * FRACUNIT / 2
        );
    }

    #[test]
    fn intercept_vector_crossing() {
        // Trace along +x through the origin; a vertical line
        // at x = 2 units: frac = 1/2.
        let trace = Divline {
            x: 0,
            y: 0,
            dx: 4 * FRACUNIT,
            dy: 0,
        };
        let wall = Divline {
            x: 2 * FRACUNIT,
            y: -FRACUNIT,
            dx: 0,
            dy: 2 * FRACUNIT,
        };
        assert_eq!(intercept_vector(&trace, &wall), FRACUNIT / 2);
        // Parallel lines: den == 0 -> 0.
        let parallel = Divline {
            x: 0,
            y: FRACUNIT,
            dx: 4 * FRACUNIT,
            dy: 0,
        };
        assert_eq!(intercept_vector(&trace, &parallel), 0);
    }

    #[test]
    fn point_on_line_side_hand_built() {
        let mut level = Level::new();
        // Horizontal line y=0, from x=0 to x=10 (dx>0).
        let li = hand_line(&mut level, 0, 0, 10 * FRACUNIT, 0);
        // C: dy==0, y<=v1y -> dx<0? no -> 0; y>v1y -> dx>0 -> 1.
        assert_eq!(point_on_line_side(&level, 5 * FRACUNIT, -FRACUNIT, li), 0);
        assert_eq!(point_on_line_side(&level, 5 * FRACUNIT, FRACUNIT, li), 1);
        // Vertical line x=0, from y=0 to y=10 (dy>0).
        let li2 = hand_line(&mut level, 0, 0, 0, 10 * FRACUNIT);
        assert_eq!(point_on_line_side(&level, -FRACUNIT, 5 * FRACUNIT, li2), 1);
        assert_eq!(point_on_line_side(&level, FRACUNIT, 5 * FRACUNIT, li2), 0);
        // Diagonal line y=x (positive slope): point (0, 1) is
        // on the back side (right >= left -> 1), (1, 0) front.
        let li3 = hand_line(&mut level, 0, 0, 10 * FRACUNIT, 10 * FRACUNIT);
        assert_eq!(point_on_line_side(&level, 0, FRACUNIT, li3), 1);
        assert_eq!(point_on_line_side(&level, FRACUNIT, 0, li3), 0);
    }

    #[test]
    fn point_on_divline_side_matches_c() {
        let dl = Divline {
            x: 0,
            y: 0,
            dx: 10 * FRACUNIT,
            dy: 0,
        };
        assert_eq!(point_on_divline_side(5 * FRACUNIT, -FRACUNIT, &dl), 0);
        assert_eq!(point_on_divline_side(5 * FRACUNIT, FRACUNIT, &dl), 1);
        let dl2 = Divline {
            x: 0,
            y: 0,
            dx: 0,
            dy: 10 * FRACUNIT,
        };
        assert_eq!(point_on_divline_side(-FRACUNIT, 5 * FRACUNIT, &dl2), 1);
        assert_eq!(point_on_divline_side(FRACUNIT, 5 * FRACUNIT, &dl2), 0);
    }

    #[test]
    fn box_on_line_side_hand_built() {
        let mut level = Level::new();
        let li = hand_line(&mut level, 0, 0, 10 * FRACUNIT, 0);
        // Box entirely below y=0: side 0. Entirely above: 1.
        let below: [i32; 4] = [-2 * FRACUNIT, -FRACUNIT, 0, 5 * FRACUNIT];
        assert_eq!(box_on_line_side(&level, &below, li), 0);
        let above: [i32; 4] = [2 * FRACUNIT, FRACUNIT, 0, 5 * FRACUNIT];
        assert_eq!(box_on_line_side(&level, &above, li), 1);
        // Box straddling y=0: -1.
        let cross: [i32; 4] = [FRACUNIT, -FRACUNIT, 0, 5 * FRACUNIT];
        assert_eq!(box_on_line_side(&level, &cross, li), -1);
    }

    #[test]
    fn line_opening_hand_built() {
        // Two sectors; front floor 0 / ceiling 128, back
        // floor 8 / ceiling 64: opening 8..64, lowfloor 0.
        let mut doom = crate::doom::Doom::from_wad(
            crate::dev_tests::common::test_wad_from_bytes(match crate::dev_tests::common::read_test_wad() {
                Some(b) => b,
                None => return,
            }),
        )
        .ok();
        let doom = match doom.as_mut() {
            Some(d) => d,
            None => return,
        };
        doom.level.sectors.push(Sector {
            floorheight: 0,
            ceilingheight: 128 * FRACUNIT,
            floorpic: [0u8; 8],
            ceilingpic: [0u8; 8],
            floorpic_num: -1,
            ceilingpic_num: -1,
            lightlevel: 0,
            special: 0,
            tag: 0,
            soundtraversed: 0,
            soundtarget: None,
            blockbox: [0, 0, 0, 0],
            validcount: 0,
            thinglist: Vec::new(),
            specialdata: None,
            lines: Vec::new(),
        });
        doom.level.sectors.push(Sector {
            floorheight: 8 * FRACUNIT,
            ceilingheight: 64 * FRACUNIT,
            floorpic: [0u8; 8],
            ceilingpic: [0u8; 8],
            floorpic_num: -1,
            ceilingpic_num: -1,
            lightlevel: 0,
            special: 0,
            tag: 0,
            soundtraversed: 0,
            soundtarget: None,
            blockbox: [0, 0, 0, 0],
            validcount: 0,
            thinglist: Vec::new(),
            specialdata: None,
            lines: Vec::new(),
        });
        doom.level.subsectors.push(Subsector {
            sector: 0,
            firstseg: 0,
            numsegs: 0,
        });
        let li = hand_line(&mut doom.level, 0, 0, 10 * FRACUNIT, 0);
        doom.level.lines[li].sidenum = [0, 1];
        doom.level.lines[li].frontsector = 0;
        doom.level.lines[li].backsector = Some(1);
        line_opening(doom, li);
        assert_eq!(doom.level.opentop, 64 * FRACUNIT);
        assert_eq!(doom.level.openbottom, 8 * FRACUNIT);
        assert_eq!(doom.level.openrange, 56 * FRACUNIT);
        assert_eq!(doom.level.lowfloor, 0);
        // One-sided: openrange 0.
        doom.level.lines[li].sidenum = [0, -1];
        doom.level.lines[li].backsector = None;
        line_opening(doom, li);
        assert_eq!(doom.level.openrange, 0);
    }
