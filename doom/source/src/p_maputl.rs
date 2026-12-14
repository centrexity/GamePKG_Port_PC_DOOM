// Movement / collision utilities (p_maputl.c).
//
// Divlines, intercepts, line-side tests, line openings, thing
// position links, and the collect-form P_PathTraverse.
//
// Guest rules: no derive, no unsafe, no closures. Indices, never
// borrowed references; while loops throughout.
//
// Deviations from the Phase 3 contract (forced by the guest
// types, see the report):
// - `point_on_line_side`, `box_on_line_side` and `make_divline`
//   take `level: &Level` (plus a line index) instead of
//   `line: &Line`: the guest `Line` stores vertex *indices*,
//   so the vertex coordinates the C code reads through
//   `line->v1` are only reachable through the level. The
//   contract signatures as written cannot be implemented
//   against `p_mapdata::Line`.
// - `path_traverse` collects *all* intercepts (no
//   PT_EARLYOUT truncation, no intercept cap): the C +61
//   overrun emulation is not reproduced, exactly as the
//   contract specifies. Callers break on the first rejected
//   intercept (frac > FRACUNIT intercepts are ignored by
//   every caller, matching the C traverser's maxfrac stop).

use crate::doom::Doom;
use crate::fixed::{Fixed, FRACBITS, FRACUNIT, fixed_div, fixed_mul};
use crate::p_mapdata::{
    Level, SlopeType, block_index, point_in_subsector, MAPBLOCKSHIFT, MAPBLOCKSIZE, MAPBTOFRAC,
};

pub struct Divline {
    pub x: Fixed,
    pub y: Fixed,
    pub dx: Fixed,
    pub dy: Fixed,
}

impl Clone for Divline {
    fn clone(&self) -> Divline {
        *self
    }
}

impl Copy for Divline {}

pub struct Intercept {
    pub frac: Fixed,
    pub is_line: bool,
    pub thing: Option<usize>,
    pub line: Option<usize>,
}

impl Clone for Intercept {
    fn clone(&self) -> Intercept {
        *self
    }
}

impl Copy for Intercept {}

pub const PT_ADDLINES: i32 = 1;
pub const PT_ADDTHINGS: i32 = 2;
pub const PT_EARLYOUT: i32 = 4;

// Bounding-box slots (m_bbox.h): BOXTOP 0, BOXBOTTOM 1,
// BOXLEFT 2, BOXRIGHT 3.
pub const BOXTOP: usize = 0;
pub const BOXBOTTOM: usize = 1;
pub const BOXLEFT: usize = 2;
pub const BOXRIGHT: usize = 3;

fn abs_fixed(v: Fixed) -> Fixed {
    v.wrapping_abs()
}

// P_AproxDistance: an estimation of distance (not exact).
pub fn aprox_distance(dx: Fixed, dy: Fixed) -> Fixed {
    let dx = abs_fixed(dx);
    let dy = abs_fixed(dy);
    if dx < dy {
        dx + dy - (dx >> 1)
    } else {
        dx + dy - (dy >> 1)
    }
}

// P_PointOnLineSide: returns 0 (front) or 1 (back).
pub fn point_on_line_side(level: &Level, x: Fixed, y: Fixed, line_idx: usize) -> i32 {
    let line = &level.lines[line_idx];
    let v1x = level.vertexes[line.v1].x;
    let v1y = level.vertexes[line.v1].y;
    let dx = line.dx;
    let dy = line.dy;
    if dx == 0 {
        if x <= v1x {
            if dy > 0 {
                return 1;
            }
            return 0;
        }
        if dy < 0 {
            return 1;
        }
        return 0;
    }
    if dy == 0 {
        if y <= v1y {
            if dx < 0 {
                return 1;
            }
            return 0;
        }
        if dx > 0 {
            return 1;
        }
        return 0;
    }
    let ddx = x - v1x;
    let ddy = y - v1y;
    let left = fixed_mul(dy >> FRACBITS, ddx);
    let right = fixed_mul(ddy, dx >> FRACBITS);
    if right < left {
        0
    } else {
        1
    }
}

// P_PointOnDivlineSide: returns 0 (front) or 1 (back).
pub fn point_on_divline_side(x: Fixed, y: Fixed, dl: &Divline) -> i32 {
    if dl.dx == 0 {
        if x <= dl.x {
            if dl.dy > 0 {
                return 1;
            }
            return 0;
        }
        if dl.dy < 0 {
            return 1;
        }
        return 0;
    }
    if dl.dy == 0 {
        if y <= dl.y {
            if dl.dx < 0 {
                return 1;
            }
            return 0;
        }
        if dl.dx > 0 {
            return 1;
        }
        return 0;
    }
    let dx = x - dl.x;
    let dy = y - dl.y;
    // Try to quickly decide by looking at sign bits.
    if ((dl.dy ^ dl.dx ^ dx ^ dy) as u32) & 0x80000000 != 0 {
        if ((dl.dy ^ dx) as u32) & 0x80000000 != 0 {
            return 1;
        }
        return 0;
    }
    let left = fixed_mul(dl.dy >> 8, dx >> 8);
    let right = fixed_mul(dy >> 8, dl.dx >> 8);
    if right < left {
        0
    } else {
        1
    }
}

// P_MakeDivline.
pub fn make_divline(level: &Level, line_idx: usize) -> Divline {
    let line = &level.lines[line_idx];
    Divline {
        x: level.vertexes[line.v1].x,
        y: level.vertexes[line.v1].y,
        dx: line.dx,
        dy: line.dy,
    }
}

// P_InterceptVector: the fractional intercept point along the
// first divline (v2 is the trace, v1 the crossed line).
pub fn intercept_vector(v2: &Divline, v1: &Divline) -> Fixed {
    let den = fixed_mul(v1.dy >> 8, v2.dx) - fixed_mul(v1.dx >> 8, v2.dy);
    if den == 0 {
        return 0;
    }
    let num = fixed_mul((v1.x - v2.x) >> 8, v1.dy) + fixed_mul((v2.y - v1.y) >> 8, v1.dx);
    fixed_div(num, den)
}

// P_BoxOnLineSide: considers the line infinite. Returns side
// 0 or 1, -1 if the box crosses the line.
pub fn box_on_line_side(level: &Level, tmbox: &[Fixed; 4], line_idx: usize) -> i32 {
    let line = &level.lines[line_idx];
    let v1x = level.vertexes[line.v1].x;
    let v1y = level.vertexes[line.v1].y;
    let mut p1: i32 = 0;
    let mut p2: i32 = 0;
    match line.slopetype {
        SlopeType::Horizontal => {
            if tmbox[BOXTOP] > v1y {
                p1 = 1;
            }
            if tmbox[BOXBOTTOM] > v1y {
                p2 = 1;
            }
            if line.dx < 0 {
                p1 ^= 1;
                p2 ^= 1;
            }
        }
        SlopeType::Vertical => {
            if tmbox[BOXRIGHT] < v1x {
                p1 = 1;
            }
            if tmbox[BOXLEFT] < v1x {
                p2 = 1;
            }
            if line.dy < 0 {
                p1 ^= 1;
                p2 ^= 1;
            }
        }
        SlopeType::Positive => {
            p1 = point_on_line_side(level, tmbox[BOXLEFT], tmbox[BOXTOP], line_idx);
            p2 = point_on_line_side(level, tmbox[BOXRIGHT], tmbox[BOXBOTTOM], line_idx);
        }
        SlopeType::Negative => {
            p1 = point_on_line_side(level, tmbox[BOXRIGHT], tmbox[BOXTOP], line_idx);
            p2 = point_on_line_side(level, tmbox[BOXLEFT], tmbox[BOXBOTTOM], line_idx);
        }
    }
    if p1 == p2 {
        p1
    } else {
        -1
    }
}

// P_LineOpening: sets opentop / openbottom / openrange /
// lowfloor for a two-sided line. A one-sided line sets
// openrange 0 and leaves the other three untouched, as in C.
pub fn line_opening(doom: &mut Doom, line_idx: usize) {
    let frontsector;
    let backsector;
    let one_sided;
    {
        let line = &doom.level.lines[line_idx];
        frontsector = line.frontsector;
        backsector = line.backsector;
        one_sided = line.sidenum[1] == -1;
    }
    if one_sided {
        doom.level.openrange = 0;
        return;
    }
    let back = match backsector {
        Some(b) => b,
        None => {
            doom.level.openrange = 0;
            return;
        }
    };
    let front_floor = doom.level.sectors[frontsector].floorheight;
    let front_ceil = doom.level.sectors[frontsector].ceilingheight;
    let back_floor = doom.level.sectors[back].floorheight;
    let back_ceil = doom.level.sectors[back].ceilingheight;
    if front_ceil < back_ceil {
        doom.level.opentop = front_ceil;
    } else {
        doom.level.opentop = back_ceil;
    }
    if front_floor > back_floor {
        doom.level.openbottom = front_floor;
        doom.level.lowfloor = back_floor;
    } else {
        doom.level.openbottom = back_floor;
        doom.level.lowfloor = front_floor;
    }
    doom.level.openrange = doom.level.opentop - doom.level.openbottom;
}

// P_UnsetThingPosition: unlink a thing from its sector
// thinglist and its blockmap links.
pub fn unset_thing_position(doom: &mut Doom, idx: usize) {
    let flags = doom.level.mobjs[idx].flags;
    let x = doom.level.mobjs[idx].x;
    let y = doom.level.mobjs[idx].y;
    let subsector = doom.level.mobjs[idx].subsector;
    if flags & crate::p_mobj::MF_NOSECTOR == 0 {
        if subsector < doom.level.subsectors.len() {
            let sector = doom.level.subsectors[subsector].sector;
            if sector < doom.level.sectors.len() {
                let list = &mut doom.level.sectors[sector].thinglist;
                let mut i: usize = 0;
                while i < list.len() {
                    if list[i] == idx {
                        list.remove(i);
                        break;
                    }
                    i = i + 1;
                }
            }
        }
    }
    if flags & crate::p_mobj::MF_NOBLOCKMAP == 0 {
        let blockx = (x - doom.level.blockmap.orgx) >> MAPBLOCKSHIFT;
        let blocky = (y - doom.level.blockmap.orgy) >> MAPBLOCKSHIFT;
        if let Some(bi) = block_index(&doom.level, blockx, blocky) {
            if bi < doom.level.blockmap.links.len() {
                let list = &mut doom.level.blockmap.links[bi];
                let mut i: usize = 0;
                while i < list.len() {
                    if list[i] == idx {
                        list.remove(i);
                        break;
                    }
                    i = i + 1;
                }
            }
        }
    }
}

// P_SetThingPosition: link a thing into its subsector's
// sector thinglist and its blockmap links; sets
// mobj.subsector. (The C snext/sprev/bnext/bprev chains are
// replaced by Sector.thinglist and Blockmap.links.)
pub fn set_thing_position(doom: &mut Doom, idx: usize) {
    let x = doom.level.mobjs[idx].x;
    let y = doom.level.mobjs[idx].y;
    let flags = doom.level.mobjs[idx].flags;
    let ss = point_in_subsector(&doom.level, x, y);
    doom.level.mobjs[idx].subsector = ss;
    if flags & crate::p_mobj::MF_NOSECTOR == 0 {
        if ss < doom.level.subsectors.len() {
            let sector = doom.level.subsectors[ss].sector;
            if sector < doom.level.sectors.len() {
                doom.level.sectors[sector].thinglist.insert(0, idx);
            }
        }
    }
    if flags & crate::p_mobj::MF_NOBLOCKMAP == 0 {
        let blockx = (x - doom.level.blockmap.orgx) >> MAPBLOCKSHIFT;
        let blocky = (y - doom.level.blockmap.orgy) >> MAPBLOCKSHIFT;
        if let Some(bi) = block_index(&doom.level, blockx, blocky) {
            if bi < doom.level.blockmap.links.len() {
                doom.level.blockmap.links[bi].insert(0, idx);
            }
        }
    }
}

// PIT_AddLineIntercepts (read-only over the level): add an
// intercept for a line the trace crosses.
fn add_line_intercept(
    level: &Level,
    trace: &Divline,
    line_idx: usize,
    intercepts: &mut Vec<Intercept>,
) {
    let line = &level.lines[line_idx];
    let v1x = level.vertexes[line.v1].x;
    let v1y = level.vertexes[line.v1].y;
    let v2x = level.vertexes[line.v2].x;
    let v2y = level.vertexes[line.v2].y;
    let s1;
    let s2;
    if trace.dx > FRACUNIT * 16
        || trace.dy > FRACUNIT * 16
        || trace.dx < -FRACUNIT * 16
        || trace.dy < -FRACUNIT * 16
    {
        s1 = point_on_divline_side(v1x, v1y, trace);
        s2 = point_on_divline_side(v2x, v2y, trace);
    } else {
        s1 = point_on_line_side(level, trace.x, trace.y, line_idx);
        s2 = point_on_line_side(level, trace.x + trace.dx, trace.y + trace.dy, line_idx);
    }
    if s1 == s2 {
        return;
    }
    let dl = make_divline(level, line_idx);
    let frac = intercept_vector(trace, &dl);
    if frac < 0 {
        return;
    }
    intercepts.push(Intercept {
        frac: frac,
        is_line: true,
        thing: None,
        line: Some(line_idx),
    });
}

// PIT_AddThingIntercepts (read-only over the level).
fn add_thing_intercept(
    level: &Level,
    trace: &Divline,
    thing_idx: usize,
    intercepts: &mut Vec<Intercept>,
) {
    let thing = &level.mobjs[thing_idx];
    let tx = thing.x;
    let ty = thing.y;
    let radius = thing.radius;
    let tracepositive = (trace.dx ^ trace.dy) > 0;
    let x1;
    let y1;
    let x2;
    let y2;
    if tracepositive {
        x1 = tx - radius;
        y1 = ty + radius;
        x2 = tx + radius;
        y2 = ty - radius;
    } else {
        x1 = tx - radius;
        y1 = ty - radius;
        x2 = tx + radius;
        y2 = ty + radius;
    }
    let s1 = point_on_divline_side(x1, y1, trace);
    let s2 = point_on_divline_side(x2, y2, trace);
    if s1 == s2 {
        return;
    }
    let dl = Divline {
        x: x1,
        y: y1,
        dx: x2 - x1,
        dy: y2 - y1,
    };
    let frac = intercept_vector(trace, &dl);
    if frac < 0 {
        return;
    }
    intercepts.push(Intercept {
        frac: frac,
        is_line: false,
        thing: Some(thing_idx),
        line: None,
    });
}

// P_PathTraverse (collect form): trace a line from (x1, y1)
// to (x2, y2) through the blockmap, collecting every line /
// thing intercept, and return them SORTED by frac ascending.
// PT_EARLYOUT does not change the result — the caller breaks
// on the first intercept it rejects. No intercept cap: a Vec
// replaces the C fixed array (the C +61 overrun emulation is
// not reproduced).
pub fn path_traverse(
    doom: &mut Doom,
    x1: Fixed,
    y1: Fixed,
    x2: Fixed,
    y2: Fixed,
    flags: i32,
) -> Vec<Intercept> {
    let mut x1 = x1;
    let mut y1 = y1;
    let mut x2 = x2;
    let mut y2 = y2;
    let mut intercepts: Vec<Intercept> = Vec::new();
    doom.level.validcount = doom.level.validcount.wrapping_add(1);
    let vc = doom.level.validcount;
    let orgx = doom.level.blockmap.orgx;
    let orgy = doom.level.blockmap.orgy;
    if ((x1 - orgx) & (MAPBLOCKSIZE - 1)) == 0 {
        x1 += FRACUNIT;
    }
    if ((y1 - orgy) & (MAPBLOCKSIZE - 1)) == 0 {
        y1 += FRACUNIT;
    }
    let trace = Divline {
        x: x1,
        y: y1,
        dx: x2 - x1,
        dy: y2 - y1,
    };
    x1 -= orgx;
    y1 -= orgy;
    let xt1 = x1 >> MAPBLOCKSHIFT;
    let yt1 = y1 >> MAPBLOCKSHIFT;
    x2 -= orgx;
    y2 -= orgy;
    let xt2 = x2 >> MAPBLOCKSHIFT;
    let yt2 = y2 >> MAPBLOCKSHIFT;
    let mapxstep;
    let mapystep;
    let xstep;
    let ystep;
    let mut xintercept;
    let mut yintercept;
    if xt2 > xt1 {
        mapxstep = 1;
        let partial = FRACUNIT - ((x1 >> MAPBTOFRAC) & (FRACUNIT - 1));
        ystep = fixed_div(y2 - y1, abs_fixed(x2 - x1));
        yintercept = (y1 >> MAPBTOFRAC) + fixed_mul(partial, ystep);
    } else if xt2 < xt1 {
        mapxstep = -1;
        let partial = (x1 >> MAPBTOFRAC) & (FRACUNIT - 1);
        ystep = fixed_div(y2 - y1, abs_fixed(x2 - x1));
        yintercept = (y1 >> MAPBTOFRAC) + fixed_mul(partial, ystep);
    } else {
        mapxstep = 0;
        ystep = 256 * FRACUNIT;
        yintercept = (y1 >> MAPBTOFRAC) + fixed_mul(FRACUNIT, ystep);
    }
    if yt2 > yt1 {
        mapystep = 1;
        let partial = FRACUNIT - ((y1 >> MAPBTOFRAC) & (FRACUNIT - 1));
        xstep = fixed_div(x2 - x1, abs_fixed(y2 - y1));
        xintercept = (x1 >> MAPBTOFRAC) + fixed_mul(partial, xstep);
    } else if yt2 < yt1 {
        mapystep = -1;
        let partial = (y1 >> MAPBTOFRAC) & (FRACUNIT - 1);
        xstep = fixed_div(x2 - x1, abs_fixed(y2 - y1));
        xintercept = (x1 >> MAPBTOFRAC) + fixed_mul(partial, xstep);
    } else {
        mapystep = 0;
        xstep = 256 * FRACUNIT;
        xintercept = (x1 >> MAPBTOFRAC) + fixed_mul(FRACUNIT, xstep);
    }
    let mut mapx = xt1;
    let mut mapy = yt1;
    let mut count: i32 = 0;
    while count < 64 {
        if flags & PT_ADDLINES != 0 {
            if let Some(bi) = block_index(&doom.level, mapx, mapy) {
                if bi < doom.level.blockmap.lines.len() {
                    // Clone first: the list is short, and the
                    // caller-side processing mutates Doom.
                    let lines: Vec<usize> = doom.level.blockmap.lines[bi].to_vec();
                    let mut i: usize = 0;
                    while i < lines.len() {
                        let li = lines[i];
                        if li < doom.level.lines.len()
                            && doom.level.lines[li].validcount != vc
                        {
                            doom.level.lines[li].validcount = vc;
                            add_line_intercept(&doom.level, &trace, li, &mut intercepts);
                        }
                        i = i + 1;
                    }
                }
            }
        }
        if flags & PT_ADDTHINGS != 0 {
            if let Some(bi) = block_index(&doom.level, mapx, mapy) {
                if bi < doom.level.blockmap.links.len() {
                    let things: Vec<usize> = doom.level.blockmap.links[bi].to_vec();
                    let mut i: usize = 0;
                    while i < things.len() {
                        let th = things[i];
                        if th < doom.level.mobjs.len() {
                            add_thing_intercept(&doom.level, &trace, th, &mut intercepts);
                        }
                        i = i + 1;
                    }
                }
            }
        }
        if mapx == xt2 && mapy == yt2 {
            break;
        }
        if (yintercept >> FRACBITS) == mapy {
            yintercept += ystep;
            mapx += mapxstep;
        } else if (xintercept >> FRACBITS) == mapx {
            xintercept += xstep;
            mapy += mapystep;
        }
        count = count + 1;
    }
    // Sort by frac ascending (insertion sort; no closures in
    // the guest path, so no sort_by).
    let mut i: usize = 1;
    while i < intercepts.len() {
        let cur = intercepts[i];
        let mut j = i;
        while j > 0 && intercepts[j - 1].frac > cur.frac {
            intercepts[j] = intercepts[j - 1];
            j = j - 1;
        }
        intercepts[j] = cur;
        i = i + 1;
    }
    intercepts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::p_mapdata::{Line, Sector, SlopeType, Subsector, Vertex};

    fn hand_line(level: &mut Level, x1: Fixed, y1: Fixed, x2: Fixed, y2: Fixed) -> usize {
        let v1 = level.vertexes.len();
        level.vertexes.push(Vertex { x: x1, y: y1 });
        let v2 = level.vertexes.len();
        level.vertexes.push(Vertex { x: x2, y: y2 });
        let dx = x2 - x1;
        let dy = y2 - y1;
        let slopetype = if dy == 0 {
            SlopeType::Horizontal
        } else if dx == 0 {
            SlopeType::Vertical
        } else if (dx > 0) == (dy > 0) {
            SlopeType::Positive
        } else {
            SlopeType::Negative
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
        let below: [Fixed; 4] = [-2 * FRACUNIT, -FRACUNIT, 0, 5 * FRACUNIT];
        assert_eq!(box_on_line_side(&level, &below, li), 0);
        let above: [Fixed; 4] = [2 * FRACUNIT, FRACUNIT, 0, 5 * FRACUNIT];
        assert_eq!(box_on_line_side(&level, &above, li), 1);
        // Box straddling y=0: -1.
        let cross: [Fixed; 4] = [FRACUNIT, -FRACUNIT, 0, 5 * FRACUNIT];
        assert_eq!(box_on_line_side(&level, &cross, li), -1);
    }

    #[test]
    fn line_opening_hand_built() {
        // Two sectors; front floor 0 / ceiling 128, back
        // floor 8 / ceiling 64: opening 8..64, lowfloor 0.
        let mut doom = crate::doom::Doom::from_wad(
            crate::video::test_wad_from_bytes(match crate::video::read_test_wad() {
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
}
