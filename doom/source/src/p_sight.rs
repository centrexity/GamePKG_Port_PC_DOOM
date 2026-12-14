// Line of sight (p_sight.c).
//
// check_sight: reject-matrix fast path, then the BSP
// traversal P_CrossBSPNode / P_CrossSubsector, exactly as
// the upstream p_sight.c does it.
//
// The upstream sight check walks the BSP with
// P_DivlineSide — the coarse, whole-unit side test
// (>>FRACBITS) — and P_InterceptVector2 for the frac.
// An earlier version of this file used path_traverse
// (P_PathTraverse), which decides "crossed" with
// P_PointOnDivlineSide — a finer (>>8) side test. The
// two disagree on a line whose endpoint lies within a
// map unit of the sight line: P_DivlineSide's truncation
// can put the endpoint on the opposite side, so vanilla
// treats the line as crossed and (for a one-sided line)
// blocks sight, while P_PointOnDivlineSide says both
// endpoints are on the same side and the line is never
// examined. That is exactly the t970 demo divergence:
// the shotgun guy at (-17290944, 84399808) sees the
// player in the path_traverse check but not in vanilla,
// because vanilla's traversal hits one-sided line 73
// (its lower endpoint sits 0.37 map units above the
// sight line) and returns false, while the
// path_traverse version never reports line 73 as an
// intercept. The BSP traversal below reproduces
// vanilla's answer, including the coarse side test and
// its quirks (P_DivlineSide compares x to node->y in
// the horizontal case — reproduced as written).
//
// Guest rules: no derive, no unsafe, no closures.
// Indices, never borrowed references; while loops
// throughout, plus the recursive cross_bsp_node (the
// renderer already recurses the BSP the same way).

use crate::doom::Doom;
use crate::fixed::{Fixed, FRACBITS, fixed_div};
use crate::p_mapdata::NF_SUBSECTOR;
use crate::p_maputl::{Divline, intercept_vector};

// ML_TWOSIDED (p_local.h): a line with a back side.
const ML_TWOSIDED: i32 = 4;

// P_DivlineSide (p_sight.c): which side of the divline
// the point (x, y) is on. Returns 0 (front), 1 (back),
// or 2 (on the line). The side test is the coarse
// whole-unit form: the operands are shifted by FRACBITS
// before the multiply, so a point within a map unit of
// the line can land on either side. Reproduced exactly,
// including the horizontal case comparing x to node->y.
fn divline_side(x: Fixed, y: Fixed, dl: &Divline) -> i32 {
    if dl.dx == 0 {
        if x == dl.x {
            return 2;
        }
        if x <= dl.x {
            return if dl.dy > 0 { 1 } else { 0 };
        }
        return if dl.dy < 0 { 1 } else { 0 };
    }
    if dl.dy == 0 {
        if x == dl.y {
            return 2;
        }
        if y <= dl.y {
            return if dl.dx < 0 { 1 } else { 0 };
        }
        return if dl.dx > 0 { 1 } else { 0 };
    }
    let dx = x.wrapping_sub(dl.x);
    let dy = y.wrapping_sub(dl.y);
    let left = (dl.dy >> FRACBITS).wrapping_mul(dx >> FRACBITS);
    let right = (dy >> FRACBITS).wrapping_mul(dl.dx >> FRACBITS);
    if right < left {
        return 0;
    }
    if left == right {
        return 2;
    }
    1
}

// The mutable state of one sight traversal (the globals
// of p_sight.c, carried explicitly).
struct SightWalk {
    strace: Divline,
    t2x: Fixed,
    t2y: Fixed,
    sightzstart: Fixed,
    topslope: Fixed,
    bottomslope: Fixed,
}

// P_CrossSubsector (p_sight.c): check every line of the
// subsector the sight trace passes through. Returns false
// as soon as a line blocks sight.
fn cross_subsector(doom: &mut Doom, num: usize, walk: &mut SightWalk) -> bool {
    if num >= doom.level.subsectors.len() {
        return true;
    }
    let (firstseg, numsegs) = {
        let sub = &doom.level.subsectors[num];
        (sub.firstseg, sub.numsegs)
    };
    let mut count = numsegs;
    let mut seg_idx = firstseg;
    while count > 0 {
        if seg_idx >= doom.level.segs.len() {
            return true;
        }
        let linedef = doom.level.segs[seg_idx].linedef;
        if linedef >= doom.level.lines.len() {
            seg_idx += 1;
            count -= 1;
            continue;
        }
        // Already checked the other side?
        if doom.level.lines[linedef].validcount == doom.level.validcount {
            seg_idx += 1;
            count -= 1;
            continue;
        }
        doom.level.lines[linedef].validcount = doom.level.validcount;
        // The line's endpoints and divline.
        let (v1x, v1y, v2x, v2y, ldx, ldy, backsector, flags, frontsector) = {
            let line = &doom.level.lines[linedef];
            (
                doom.level.vertexes[line.v1].x,
                doom.level.vertexes[line.v1].y,
                doom.level.vertexes[line.v2].x,
                doom.level.vertexes[line.v2].y,
                line.dx,
                line.dy,
                line.backsector,
                line.flags,
                line.frontsector,
            )
        };
        let s1 = divline_side(v1x, v1y, &walk.strace);
        let s2 = divline_side(v2x, v2y, &walk.strace);
        // Line isn't crossed?
        if s1 == s2 {
            seg_idx += 1;
            count -= 1;
            continue;
        }
        let divl = Divline {
            x: v1x,
            y: v1y,
            dx: ldx,
            dy: ldy,
        };
        let s1 = divline_side(walk.strace.x, walk.strace.y, &divl);
        let s2 = divline_side(walk.t2x, walk.t2y, &divl);
        // Line isn't crossed?
        if s1 == s2 {
            seg_idx += 1;
            count -= 1;
            continue;
        }
        // Backsector may be NULL for a one-sided line.
        let backsector = match backsector {
            Some(b) => b,
            None => return false,
        };
        // Stop because it is not two sided anyway.
        if flags & ML_TWOSIDED == 0 {
            return false;
        }
        // The front and back sectors of this line (the
        // seg's front/back are the same pair, in one order
        // or the other; the opening is symmetric in them).
        let front_floor = doom.level.sectors[frontsector].floorheight;
        let front_ceil = doom.level.sectors[frontsector].ceilingheight;
        let back_floor = doom.level.sectors[backsector].floorheight;
        let back_ceil = doom.level.sectors[backsector].ceilingheight;
        // No wall to block sight with?
        if front_floor == back_floor && front_ceil == back_ceil {
            seg_idx += 1;
            count -= 1;
            continue;
        }
        // Possible occluder, because of ceiling / floor
        // height differences.
        let opentop = if front_ceil < back_ceil {
            front_ceil
        } else {
            back_ceil
        };
        let openbottom = if front_floor > back_floor {
            front_floor
        } else {
            back_floor
        };
        // Quick test for totally closed doors.
        if openbottom >= opentop {
            return false;
        }
        let frac = intercept_vector(&walk.strace, &divl);
        if front_floor != back_floor {
            let slope = fixed_div(openbottom - walk.sightzstart, frac);
            if slope > walk.bottomslope {
                walk.bottomslope = slope;
            }
        }
        if front_ceil != back_ceil {
            let slope = fixed_div(opentop - walk.sightzstart, frac);
            if slope < walk.topslope {
                walk.topslope = slope;
            }
        }
        if walk.topslope <= walk.bottomslope {
            return false;
        }
        seg_idx += 1;
        count -= 1;
    }
    // Passed the subsector ok.
    true
}

// P_CrossBSPNode (p_sight.c): walk the BSP from the
// head node, crossing the subsectors the sight trace
// passes through. bspnum is a node index, or a subsector
// index with NF_SUBSECTOR set (-1 for a map with no
// nodes, meaning subsector 0).
fn cross_bsp_node(doom: &mut Doom, bspnum: i32, walk: &mut SightWalk) -> bool {
    if (bspnum & NF_SUBSECTOR as i32) != 0 {
        if bspnum == -1 {
            return cross_subsector(doom, 0, walk);
        }
        return cross_subsector(doom, (bspnum & !(NF_SUBSECTOR as i32)) as usize, walk);
    }
    // A node index: read its partition line and children.
    let node_idx = bspnum as usize;
    if node_idx >= doom.level.nodes.len() {
        return true;
    }
    let (nx, ny, ndx, ndy, c0, c1) = {
        let n = &doom.level.nodes[node_idx];
        (n.x, n.y, n.dx, n.dy, n.children[0], n.children[1])
    };
    let nodedl = Divline {
        x: nx,
        y: ny,
        dx: ndx,
        dy: ndy,
    };
    // Decide which side the start point is on.
    let mut side = divline_side(walk.strace.x, walk.strace.y, &nodedl);
    if side == 2 {
        side = 0; // an "on" should cross both sides
    }
    let side = side as usize;
    let child = if side == 0 { c0 } else { c1 };
    // Cross the starting side.
    if !cross_bsp_node(doom, child as i32, walk) {
        return false;
    }
    // The partition plane is crossed here.
    if side as i32 == divline_side(walk.t2x, walk.t2y, &nodedl) {
        // The line doesn't touch the other side.
        return true;
    }
    // Cross the ending side.
    let other = if side == 0 { c1 } else { c0 };
    cross_bsp_node(doom, other as i32, walk)
}

// P_CheckSight: true if a straight line between t1 and t2
// is unobstructed.
pub fn check_sight(doom: &mut Doom, t1: usize, t2: usize) -> bool {
    // Reject-matrix fast path: determine the subsector
    // entries in the REJECT table.
    let s1;
    let s2;
    {
        let ss1 = doom.level.mobjs[t1].subsector;
        let ss2 = doom.level.mobjs[t2].subsector;
        if ss1 >= doom.level.subsectors.len() || ss2 >= doom.level.subsectors.len() {
            return false;
        }
        s1 = doom.level.subsectors[ss1].sector;
        s2 = doom.level.subsectors[ss2].sector;
    }
    let numsectors = doom.level.sectors.len();
    if s1 >= numsectors || s2 >= numsectors {
        return false;
    }
    let pnum = s1 * numsectors + s2;
    let bytenum = pnum >> 3;
    let bitnum = 1u8 << (pnum & 7);
    if bytenum < doom.level.reject.len() && doom.level.reject[bytenum] & bitnum != 0 {
        // Can't possibly be connected.
        return false;
    }
    // An unobstructed LOS is possible. Look from the eyes
    // of t1 to any part of t2.
    let t1x = doom.level.mobjs[t1].x;
    let t1y = doom.level.mobjs[t1].y;
    let t1z = doom.level.mobjs[t1].z;
    let t1height = doom.level.mobjs[t1].height;
    let t2x = doom.level.mobjs[t2].x;
    let t2y = doom.level.mobjs[t2].y;
    let t2z = doom.level.mobjs[t2].z;
    let t2height = doom.level.mobjs[t2].height;
    let sightzstart = t1z + t1height - (t1height >> 2);
    let topslope: Fixed = (t2z + t2height) - sightzstart;
    let bottomslope: Fixed = t2z - sightzstart;
    // Fresh validcount for this traversal.
    doom.level.validcount = doom.level.validcount.wrapping_add(1);
    let mut walk = SightWalk {
        strace: Divline {
            x: t1x,
            y: t1y,
            dx: t2x.wrapping_sub(t1x),
            dy: t2y.wrapping_sub(t1y),
        },
        t2x,
        t2y,
        sightzstart,
        topslope,
        bottomslope,
    };
    // The head node is the last node output.
    let root = doom.level.nodes.len() as i32 - 1;
    cross_bsp_node(doom, root, &mut walk)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::info::MobjType;
    use crate::p_setup::setup_level;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn real_level() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        setup_level(&mut doom, 1, 1, 1, Skill::Medium);
        Some(doom)
    }

    fn player_mobj(doom: &Doom) -> Option<usize> {
        let mut i: usize = 0;
        while i < doom.level.mobjs.len() {
            if !doom.level.mobjs[i].removed
                && doom.level.mobjs[i].mobj_type == MobjType::Player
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
}
