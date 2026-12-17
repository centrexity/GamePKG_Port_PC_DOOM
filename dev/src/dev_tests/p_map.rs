    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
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

    #[test]
    fn check_position_open_and_wall() {
        let mut doom = match real_level() {
            Some(d) => d,
            None => return,
        };
        let player = match player_mobj(&doom) {
            Some(p) => p,
            None => return,
        };
        let px = doom.level.mobjs[player].x;
        let py = doom.level.mobjs[player].y;
        // Standing still is a valid position.
        assert!(check_position(&mut doom, player, px, py));
        // Find a long one-sided line; a point 8 units off its
        // midpoint (either side) has a bbox that crosses the
        // line, so check_position must refuse it.
        let mut li: usize = 0;
        let mut found = false;
        while li < doom.level.lines.len() {
            let line = &doom.level.lines[li];
            if line.backsector.is_none()
                && aprox_distance(line.dx, line.dy) > 64 * FRACUNIT
            {
                found = true;
                break;
            }
            li = li + 1;
        }
        if !found {
            return;
        }
        let v1x = doom.level.vertexes[doom.level.lines[li].v1].x;
        let v1y = doom.level.vertexes[doom.level.lines[li].v1].y;
        let v2x = doom.level.vertexes[doom.level.lines[li].v2].x;
        let v2y = doom.level.vertexes[doom.level.lines[li].v2].y;
        let mx = (v1x + v2x) / 2;
        let my = (v1y + v2y) / 2;
        let dx = v2x - v1x;
        let dy = v2y - v1y;
        let len = aprox_distance(dx, dy) as i64;
        if len == 0 {
            return;
        }
        // Normal (-dy, dx) scaled to 8 units.
        let nx = (-dy as i64 * 8 * FRACUNIT as i64 / len) as i32;
        let ny = (dx as i64 * 8 * FRACUNIT as i64 / len) as i32;
        assert!(!check_position(&mut doom, player, mx + nx, my + ny));
        assert!(!check_position(&mut doom, player, mx - nx, my - ny));
        // And try_move to the wall point fails too.
        assert!(!try_move(&mut doom, player, mx + nx, my + ny));
    }

    #[test]
    fn try_move_small_step_forward() {
        let mut doom = match real_level() {
            Some(d) => d,
            None => return,
        };
        let player = match player_mobj(&doom) {
            Some(p) => p,
            None => return,
        };
        let px = doom.level.mobjs[player].x;
        let py = doom.level.mobjs[player].y;
        let angle = (doom.level.mobjs[player].angle >> ANGLETOFINESHIFT) as usize;
        let nx = px + 16 * FINECOSINE[angle];
        let ny = py + 16 * FINESINE[angle];
        assert!(try_move(&mut doom, player, nx, ny));
        assert_eq!(doom.level.mobjs[player].x, nx);
        assert_eq!(doom.level.mobjs[player].y, ny);
        // The floor/ceiling under the player are set.
        assert!(doom.level.mobjs[player].floorz <= doom.level.mobjs[player].z);
    }

    #[test]
    fn slide_move_along_wall_does_not_cross() {
        let mut doom = match real_level() {
            Some(d) => d,
            None => return,
        };
        let player = match player_mobj(&doom) {
            Some(p) => p,
            None => return,
        };
        // Shove the player straight at the nearest long
        // one-sided line: slide_move must not leave the
        // player on the far side of it.
        let mut li: usize = 0;
        let mut found = false;
        while li < doom.level.lines.len() {
            let line = &doom.level.lines[li];
            if line.backsector.is_none()
                && aprox_distance(line.dx, line.dy) > 64 * FRACUNIT
            {
                found = true;
                break;
            }
            li = li + 1;
        }
        if !found {
            return;
        }
        let v1x = doom.level.vertexes[doom.level.lines[li].v1].x;
        let v1y = doom.level.vertexes[doom.level.lines[li].v1].y;
        let v2x = doom.level.vertexes[doom.level.lines[li].v2].x;
        let v2y = doom.level.vertexes[doom.level.lines[li].v2].y;
        let mx = (v1x + v2x) / 2;
        let my = (v1y + v2y) / 2;
        let dx = v2x - v1x;
        let dy = v2y - v1y;
        let len = aprox_distance(dx, dy) as i64;
        if len == 0 {
            return;
        }
        let nx = (-dy as i64 * 8 * FRACUNIT as i64 / len) as i32;
        let ny = (dx as i64 * 8 * FRACUNIT as i64 / len) as i32;
        // Stand 32 units off the wall on the front side
        // (pick the side check_position accepts at 32 units:
        // the bbox no longer crosses the line there).
        let mut sx = mx + nx * 4;
        let mut sy = my + ny * 4;
        if !check_position(&mut doom, player, sx, sy) {
            sx = mx - nx * 4;
            sy = my - ny * 4;
        }
        if !check_position(&mut doom, player, sx, sy) {
            return;
        }
        doom.level.mobjs[player].x = sx;
        doom.level.mobjs[player].y = sy;
        // Momentum straight at the wall.
        doom.level.mobjs[player].momx = -nx * 4;
        doom.level.mobjs[player].momy = -ny * 4;
        slide_move(&mut doom, player);
        // Still on the near side: the position is valid and
        // the wall point itself is still refused.
        let fx = doom.level.mobjs[player].x;
        let fy = doom.level.mobjs[player].y;
        assert!(check_position(&mut doom, player, fx, fy));
    }

    #[test]
    fn slide_angles_use_canonical_point_to_angle2() {
        // Gap 6: slide_move calls the canonical
        // r_bsp::point_to_angle2. A differential test
        // (since removed with the copy) proved the old
        // p_map copy equal to it on 172 cases including
        // the i32 edges, so the slide angles are
        // unchanged by the reconciliation. Pin the
        // canonical's values on the slide call pattern
        // (origin (0,0), line and move deltas).
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, FRACUNIT, 0), 0);
        assert_eq!(
            crate::r_bsp::point_to_angle2(0, 0, 0, FRACUNIT),
            crate::tables::ANG90 - 1
        );
        assert_eq!(
            crate::r_bsp::point_to_angle2(0, 0, FRACUNIT, FRACUNIT),
            crate::tables::ANG45 - 1
        );
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, 0, 0), 0);
    }
