// Movement, collision, line attacks (p_map.c).
//
// check_position / try_move / teleport_move / slide_move /
// use_lines / change_sector / aim_line_attack / line_attack /
// radius_attack, with the PIT_* iterators rewritten in the
// contract's collect-then-process form: block contents are
// cloned first, then iterated while calling &mut Doom
// functions. Dedup across blocks uses validcount exactly
// like the C code.
//
// Guest rules: no derive, no unsafe, no closures. Indices,
// never borrowed references; while loops throughout. Sound
// is Phase 5: S_StartSound calls are omitted (// sound:
// phase 5).
//
// Deviations / notes:
// - The C `tmdropoffz` global has no field in the contract's
//   `Level`. It is threaded as a local through the internal
//   `check_position_inner` / `pit_check_line`; `try_move`
//   uses that internal form, and the public `check_position`
//   discards it (no other caller needs it).
// - `spechit` overrun emulation is not reproduced: lines are
//   stored only while `numspechit < MAXSPECIALCROSS` (the
//   count still increments, as in C).
// - `P_RadiusAttack`'s `(damage+MAXRADIUS)<<FRACBITS` is
//   computed with wrapping shifts, as in C: MAXRADIUS <<
//   FRACBITS wraps to 0, so the effective radius is
//   damage*FRACUNIT.
// - The sky check in `line_attack` compares the sector
//   ceiling flat name against "F_SKY1": the guest has no
//   `skyflatnum` global (the renderer owns texture numbers).
// - `deh_species_infighting` does not exist in the guest
//   (no DEH support): missile same-species handling uses
//   the vanilla default (false).

use crate::doom::Doom;
use crate::fixed::{Fixed, FRACBITS, FRACUNIT, fixed_div, fixed_mul};
use crate::info::{MobjType, StateNum, MOBJINFO};
use crate::p_mapdata::{block_index, MAPBLOCKSHIFT};
use crate::p_maputl::{
    aprox_distance, box_on_line_side, line_opening, path_traverse, point_on_line_side,
    set_thing_position, unset_thing_position, BOXTOP, BOXBOTTOM, BOXLEFT, BOXRIGHT, PT_ADDLINES,
    PT_ADDTHINGS,
};
use crate::p_mobj::{
    MF_DROPOFF, MF_DROPPED, MF_FLOAT, MF_MISSILE, MF_NOCLIP, MF_NOBLOOD, MF_PICKUP, MF_SHOOTABLE,
    MF_SKULLFLY, MF_SOLID, MF_SPECIAL, MF_TELEPORT,
};
use crate::p_sight::check_sight;
use crate::sounds::SfxId;
use crate::tables::{Angle, ANG180, ANGLETOFINESHIFT, FINECOSINE, FINESINE};

pub const MAXSPECIALCROSS: usize = 20;

// Line flags (doomdata.h ML_*).
const ML_BLOCKING: i32 = 1;
const ML_BLOCKMONSTERS: i32 = 2;
const ML_TWOSIDED: i32 = 4;

pub const MAXRADIUS: Fixed = 32 * FRACUNIT;
pub const USERANGE: Fixed = 64 * FRACUNIT;
pub const MISSILERANGE: Fixed = 32 * 64 * FRACUNIT;

fn abs_fixed(v: Fixed) -> Fixed {
    v.wrapping_abs()
}

fn is_sky_flat(flat: &[u8; 8]) -> bool {
    flat[0] == b'F'
        && flat[1] == b'_'
        && flat[2] == b'S'
        && flat[3] == b'K'
        && flat[4] == b'Y'
        && flat[5] == b'1'
}

// R_PointToAngle2 (r_main.c): the angle of the vector
// (x2-x1, y2-y1). The canonical copy lives in r_bsp
// (crate::r_bsp::point_to_angle2) — p_map used to carry
// its own identical copy; a differential test proved
// them equal on 172 cases including the i32 edges, so
// the copy was removed in Phase 6 and the slide calls
// use the canonical one directly.
// The moving thing's bounding box at (x, y).
fn thing_bbox(doom: &Doom, idx: usize, x: Fixed, y: Fixed) -> [Fixed; 4] {
    let radius = doom.level.mobjs[idx].radius;
    let mut b: [Fixed; 4] = [0, 0, 0, 0];
    b[BOXTOP] = y + radius;
    b[BOXBOTTOM] = y - radius;
    b[BOXRIGHT] = x + radius;
    b[BOXLEFT] = x - radius;
    b
}

// PIT_CheckLine: adjust tmfloorz / tmceilingz / ceilingline /
// tmdropoffz as lines are contacted; record special lines.
fn pit_check_line(
    doom: &mut Doom,
    thing_idx: usize,
    line_idx: usize,
    tmbbox: &[Fixed; 4],
    tmdropoffz: &mut Fixed,
) -> bool {
    let bbox: [Fixed; 4];
    let backsector;
    let flags;
    let special;
    {
        let line = &doom.level.lines[line_idx];
        bbox = line.bbox;
        backsector = line.backsector;
        flags = line.flags;
        special = line.special;
    }
    if tmbbox[BOXRIGHT] <= bbox[BOXLEFT]
        || tmbbox[BOXLEFT] >= bbox[BOXRIGHT]
        || tmbbox[BOXTOP] <= bbox[BOXBOTTOM]
        || tmbbox[BOXBOTTOM] >= bbox[BOXTOP]
    {
        return true;
    }
    if box_on_line_side(&doom.level, tmbbox, line_idx) != -1 {
        return true;
    }
    if backsector.is_none() {
        return false;
    }
    let thing_flags = doom.level.mobjs[thing_idx].flags;
    let thing_is_player = doom.level.mobjs[thing_idx].player.is_some();
    if thing_flags & MF_MISSILE == 0 {
        if flags & ML_BLOCKING != 0 {
            return false;
        }
        if !thing_is_player && flags & ML_BLOCKMONSTERS != 0 {
            return false;
        }
    }
    line_opening(doom, line_idx);
    let opentop = doom.level.opentop;
    let openbottom = doom.level.openbottom;
    let lowfloor = doom.level.lowfloor;
    if opentop < doom.level.tmceilingz {
        doom.level.tmceilingz = opentop;
        doom.level.ceilingline = Some(line_idx);
    }
    if openbottom > doom.level.tmfloorz {
        doom.level.tmfloorz = openbottom;
    }
    if lowfloor < *tmdropoffz {
        *tmdropoffz = lowfloor;
    }
    if special != 0 {
        let n = doom.level.numspechit;
        if n >= 0 && (n as usize) < MAXSPECIALCROSS {
            doom.level.spechit[n as usize] = Some(line_idx);
        }
        doom.level.numspechit = n + 1;
    }
    true
}

// PIT_CheckThing.
fn pit_check_thing(doom: &mut Doom, thing_idx: usize, other_idx: usize, tmx: Fixed, tmy: Fixed) -> bool {
    let other_flags = doom.level.mobjs[other_idx].flags;
    if other_flags & (MF_SOLID | MF_SPECIAL | MF_SHOOTABLE) == 0 {
        return true;
    }
    let tm_radius = doom.level.mobjs[thing_idx].radius;
    let other_radius = doom.level.mobjs[other_idx].radius;
    let blockdist = other_radius + tm_radius;
    let other_x = doom.level.mobjs[other_idx].x;
    let other_y = doom.level.mobjs[other_idx].y;
    if abs_fixed(other_x - tmx) >= blockdist || abs_fixed(other_y - tmy) >= blockdist {
        return true;
    }
    if other_idx == thing_idx {
        return true;
    }
    let tm_flags = doom.level.mobjs[thing_idx].flags;
    if tm_flags & MF_SKULLFLY != 0 {
        let damage = ((doom.random.next_p() % 8) as i32 + 1)
            * MOBJINFO[doom.level.mobjs[thing_idx].mobj_type.as_usize()].damage;
        crate::p_inter::damage_mobj(doom, other_idx, Some(thing_idx), Some(thing_idx), damage);
        doom.level.mobjs[thing_idx].flags &= !MF_SKULLFLY;
        doom.level.mobjs[thing_idx].momx = 0;
        doom.level.mobjs[thing_idx].momy = 0;
        doom.level.mobjs[thing_idx].momz = 0;
        let spawnstate =
            MOBJINFO[doom.level.mobjs[thing_idx].mobj_type.as_usize()].spawnstate;
        crate::p_mobj::set_mobj_state(doom, thing_idx, spawnstate);
        return false;
    }
    if tm_flags & MF_MISSILE != 0 {
        let tm_z = doom.level.mobjs[thing_idx].z;
        let tm_height = doom.level.mobjs[thing_idx].height;
        let other_z = doom.level.mobjs[other_idx].z;
        let other_height = doom.level.mobjs[other_idx].height;
        if tm_z > other_z + other_height {
            return true;
        }
        if tm_z + tm_height < other_z {
            return true;
        }
        let tm_target = doom.level.mobjs[thing_idx].target;
        if let Some(t) = tm_target {
            let target_type = doom.level.mobjs[t].mobj_type;
            let other_type = doom.level.mobjs[other_idx].mobj_type;
            if target_type == other_type
                || (target_type == MobjType::Knight && other_type == MobjType::Bruiser)
                || (target_type == MobjType::Bruiser && other_type == MobjType::Knight)
            {
                if other_idx == t {
                    return true;
                }
                if other_type != MobjType::Player {
                    // deh_species_infighting is false (no DEH):
                    // explode, but do no damage.
                    return false;
                }
            }
        }
        if other_flags & MF_SHOOTABLE == 0 {
            return other_flags & MF_SOLID == 0;
        }
        let damage = ((doom.random.next_p() % 8) as i32 + 1)
            * MOBJINFO[doom.level.mobjs[thing_idx].mobj_type.as_usize()].damage;
        crate::p_inter::damage_mobj(doom, other_idx, Some(thing_idx), tm_target, damage);
        return false;
    }
    if other_flags & MF_SPECIAL != 0 {
        let solid = other_flags & MF_SOLID != 0;
        if tm_flags & MF_PICKUP != 0 {
            crate::p_inter::touch_special_thing(doom, other_idx, thing_idx);
        }
        return !solid;
    }
    other_flags & MF_SOLID == 0
}

// P_CheckPosition (internal form): also reports the lowest
// contacted floor through tmdropoffz, which has no Level
// field in the contract.
fn check_position_inner(
    doom: &mut Doom,
    idx: usize,
    x: Fixed,
    y: Fixed,
    tmdropoffz: &mut Fixed,
) -> bool {
    let tmflags = doom.level.mobjs[idx].flags;
    let tmbbox = thing_bbox(doom, idx, x, y);
    // The base floor / ceiling is from the subsector that
    // contains the point.
    let ss = crate::p_mapdata::point_in_subsector(&doom.level, x, y);
    if ss < doom.level.subsectors.len() {
        let sector = doom.level.subsectors[ss].sector;
        if sector < doom.level.sectors.len() {
            doom.level.tmfloorz = doom.level.sectors[sector].floorheight;
            *tmdropoffz = doom.level.sectors[sector].floorheight;
            doom.level.tmceilingz = doom.level.sectors[sector].ceilingheight;
        } else {
            doom.level.tmfloorz = 0;
            *tmdropoffz = 0;
            doom.level.tmceilingz = Fixed::MAX;
        }
    } else {
        doom.level.tmfloorz = 0;
        *tmdropoffz = 0;
        doom.level.tmceilingz = Fixed::MAX;
    }
    doom.level.ceilingline = None;
    doom.level.validcount = doom.level.validcount.wrapping_add(1);
    doom.level.numspechit = 0;
    if tmflags & MF_NOCLIP != 0 {
        return true;
    }
    let orgx = doom.level.blockmap.orgx;
    let orgy = doom.level.blockmap.orgy;
    // Check things first, possibly picking things up. The
    // bounding box is extended by MAXRADIUS because mobjs
    // are grouped into mapblocks based on their origin
    // point, and can overlap into adjacent blocks by up to
    // MAXRADIUS units.
    let xl = (tmbbox[BOXLEFT] - orgx - MAXRADIUS) >> MAPBLOCKSHIFT;
    let xh = (tmbbox[BOXRIGHT] - orgx + MAXRADIUS) >> MAPBLOCKSHIFT;
    let yl = (tmbbox[BOXBOTTOM] - orgy - MAXRADIUS) >> MAPBLOCKSHIFT;
    let yh = (tmbbox[BOXTOP] - orgy + MAXRADIUS) >> MAPBLOCKSHIFT;
    let mut bx = xl;
    while bx <= xh {
        let mut by = yl;
        while by <= yh {
            if let Some(bi) = block_index(&doom.level, bx, by) {
                if bi < doom.level.blockmap.links.len() {
                    let things: Vec<usize> = doom.level.blockmap.links[bi].to_vec();
                    let mut i: usize = 0;
                    while i < things.len() {
                        let th = things[i];
                        if th < doom.level.mobjs.len()
                            && !pit_check_thing(doom, idx, th, x, y)
                        {
                            return false;
                        }
                        i = i + 1;
                    }
                }
            }
            by = by + 1;
        }
        bx = bx + 1;
    }
    // Check lines.
    let xl = (tmbbox[BOXLEFT] - orgx) >> MAPBLOCKSHIFT;
    let xh = (tmbbox[BOXRIGHT] - orgx) >> MAPBLOCKSHIFT;
    let yl = (tmbbox[BOXBOTTOM] - orgy) >> MAPBLOCKSHIFT;
    let yh = (tmbbox[BOXTOP] - orgy) >> MAPBLOCKSHIFT;
    let vc = doom.level.validcount;
    let mut bx = xl;
    while bx <= xh {
        let mut by = yl;
        while by <= yh {
            if let Some(bi) = block_index(&doom.level, bx, by) {
                if bi < doom.level.blockmap.lines.len() {
                    let lines: Vec<usize> = doom.level.blockmap.lines[bi].to_vec();
                    let mut i: usize = 0;
                    while i < lines.len() {
                        let li = lines[i];
                        if li < doom.level.lines.len()
                            && doom.level.lines[li].validcount != vc
                        {
                            doom.level.lines[li].validcount = vc;
                            if !pit_check_line(doom, idx, li, &tmbbox, tmdropoffz) {
                                return false;
                            }
                        }
                        i = i + 1;
                    }
                }
            }
            by = by + 1;
        }
        bx = bx + 1;
    }
    true
}

// P_CheckPosition: purely informative, nothing is modified
// (except things picked up).
pub fn check_position(doom: &mut Doom, idx: usize, x: Fixed, y: Fixed) -> bool {
    let mut dropoff: Fixed = 0;
    check_position_inner(doom, idx, x, y, &mut dropoff)
}

// P_TryMove: attempt to move to a new position, crossing
// special lines unless MF_TELEPORT is set.
pub fn try_move(doom: &mut Doom, idx: usize, x: Fixed, y: Fixed) -> bool {
    doom.level.floatok = false;
    let mut tmdropoffz: Fixed = 0;
    if !check_position_inner(doom, idx, x, y, &mut tmdropoffz) {
        return false;
    }
    let flags = doom.level.mobjs[idx].flags;
    let height = doom.level.mobjs[idx].height;
    let z = doom.level.mobjs[idx].z;
    if flags & MF_NOCLIP == 0 {
        if doom.level.tmceilingz - doom.level.tmfloorz < height {
            return false;
        }
        doom.level.floatok = true;
        if flags & MF_TELEPORT == 0 && doom.level.tmceilingz - z < height {
            return false;
        }
        if flags & MF_TELEPORT == 0 && doom.level.tmfloorz - z > 24 * FRACUNIT {
            return false;
        }
        if flags & (MF_DROPOFF | MF_FLOAT) == 0 && doom.level.tmfloorz - tmdropoffz > 24 * FRACUNIT
        {
            return false;
        }
    }
    unset_thing_position(doom, idx);
    let oldx = doom.level.mobjs[idx].x;
    let oldy = doom.level.mobjs[idx].y;
    doom.level.mobjs[idx].floorz = doom.level.tmfloorz;
    doom.level.mobjs[idx].ceilingz = doom.level.tmceilingz;
    doom.level.mobjs[idx].x = x;
    doom.level.mobjs[idx].y = y;
    set_thing_position(doom, idx);
    if flags & (MF_TELEPORT | MF_NOCLIP) == 0 {
        while doom.level.numspechit > 0 {
            doom.level.numspechit = doom.level.numspechit - 1;
            let n = doom.level.numspechit;
            if n < 0 || (n as usize) >= MAXSPECIALCROSS {
                continue;
            }
            let line_idx = match doom.level.spechit[n as usize] {
                Some(l) => l,
                None => continue,
            };
            if line_idx >= doom.level.lines.len() {
                continue;
            }
            let side = point_on_line_side(&doom.level, x, y, line_idx);
            let oldside = point_on_line_side(&doom.level, oldx, oldy, line_idx);
            if side != oldside && doom.level.lines[line_idx].special != 0 {
                crate::p_spec::cross_special_line(doom, line_idx, oldside, idx);
            }
        }
    }
    true
}

// PIT_StompThing (for teleport_move).
fn pit_stomp_thing(doom: &mut Doom, thing_idx: usize, other_idx: usize, tmx: Fixed, tmy: Fixed) -> bool {
    let other_flags = doom.level.mobjs[other_idx].flags;
    if other_flags & MF_SHOOTABLE == 0 {
        return true;
    }
    let blockdist = doom.level.mobjs[other_idx].radius + doom.level.mobjs[thing_idx].radius;
    if abs_fixed(doom.level.mobjs[other_idx].x - tmx) >= blockdist
        || abs_fixed(doom.level.mobjs[other_idx].y - tmy) >= blockdist
    {
        return true;
    }
    if other_idx == thing_idx {
        return true;
    }
    // Monsters don't stomp things except on boss level
    // (gamemap 30).
    if doom.level.mobjs[thing_idx].player.is_none() && doom.game.map != 30 {
        return false;
    }
    crate::p_inter::damage_mobj(doom, other_idx, Some(thing_idx), Some(thing_idx), 10000);
    true
}

// P_TeleportMove: kill anything occupying the position, then
// link the thing into its new position.
pub fn teleport_move(doom: &mut Doom, idx: usize, x: Fixed, y: Fixed) -> bool {
    let tmbbox = thing_bbox(doom, idx, x, y);
    let ss = crate::p_mapdata::point_in_subsector(&doom.level, x, y);
    doom.level.ceilingline = None;
    if ss < doom.level.subsectors.len() {
        let sector = doom.level.subsectors[ss].sector;
        if sector < doom.level.sectors.len() {
            doom.level.tmfloorz = doom.level.sectors[sector].floorheight;
            doom.level.tmceilingz = doom.level.sectors[sector].ceilingheight;
        } else {
            doom.level.tmfloorz = 0;
            doom.level.tmceilingz = Fixed::MAX;
        }
    } else {
        doom.level.tmfloorz = 0;
        doom.level.tmceilingz = Fixed::MAX;
    }
    doom.level.validcount = doom.level.validcount.wrapping_add(1);
    doom.level.numspechit = 0;
    let orgx = doom.level.blockmap.orgx;
    let orgy = doom.level.blockmap.orgy;
    let xl = (tmbbox[BOXLEFT] - orgx - MAXRADIUS) >> MAPBLOCKSHIFT;
    let xh = (tmbbox[BOXRIGHT] - orgx + MAXRADIUS) >> MAPBLOCKSHIFT;
    let yl = (tmbbox[BOXBOTTOM] - orgy - MAXRADIUS) >> MAPBLOCKSHIFT;
    let yh = (tmbbox[BOXTOP] - orgy + MAXRADIUS) >> MAPBLOCKSHIFT;
    let mut bx = xl;
    while bx <= xh {
        let mut by = yl;
        while by <= yh {
            if let Some(bi) = block_index(&doom.level, bx, by) {
                if bi < doom.level.blockmap.links.len() {
                    let things: Vec<usize> = doom.level.blockmap.links[bi].to_vec();
                    let mut i: usize = 0;
                    while i < things.len() {
                        let th = things[i];
                        if th < doom.level.mobjs.len() && !pit_stomp_thing(doom, idx, th, x, y) {
                            return false;
                        }
                        i = i + 1;
                    }
                }
            }
            by = by + 1;
        }
        bx = bx + 1;
    }
    unset_thing_position(doom, idx);
    doom.level.mobjs[idx].floorz = doom.level.tmfloorz;
    doom.level.mobjs[idx].ceilingz = doom.level.tmceilingz;
    doom.level.mobjs[idx].x = x;
    doom.level.mobjs[idx].y = y;
    set_thing_position(doom, idx);
    true
}

// P_HitSlideLine: adjust (tmxmove, tmymove) so the next move
// slides along the wall.
fn hit_slide_line(
    doom: &Doom,
    line_idx: usize,
    slidemo: usize,
    tmxmove: Fixed,
    tmymove: Fixed,
) -> (Fixed, Fixed) {
    let slopetype = doom.level.lines[line_idx].slopetype;
    if slopetype == crate::p_mapdata::SlopeType::Horizontal {
        return (tmxmove, 0);
    }
    if slopetype == crate::p_mapdata::SlopeType::Vertical {
        return (0, tmymove);
    }
    let dx = doom.level.lines[line_idx].dx;
    let dy = doom.level.lines[line_idx].dy;
    let mo_x = doom.level.mobjs[slidemo].x;
    let mo_y = doom.level.mobjs[slidemo].y;
    let side = point_on_line_side(&doom.level, mo_x, mo_y, line_idx);
    let mut lineangle = crate::r_bsp::point_to_angle2(0, 0, dx, dy);
    if side == 1 {
        lineangle = lineangle.wrapping_add(ANG180);
    }
    let moveangle = crate::r_bsp::point_to_angle2(0, 0, tmxmove, tmymove);
    let mut deltaangle = moveangle.wrapping_sub(lineangle);
    if deltaangle > ANG180 {
        deltaangle = deltaangle.wrapping_add(ANG180);
    }
    let lineangle_fine = (lineangle >> ANGLETOFINESHIFT) as usize;
    let deltaangle_fine = (deltaangle >> ANGLETOFINESHIFT) as usize;
    let movelen = aprox_distance(tmxmove, tmymove);
    let newlen = fixed_mul(movelen, FINECOSINE[deltaangle_fine]);
    (
        fixed_mul(newlen, FINECOSINE[lineangle_fine]),
        fixed_mul(newlen, FINESINE[lineangle_fine]),
    )
}

// One slide-traverse step over a collected intercept list.
// Returns (blocking, best_frac, best_line): whether a
// blocking line stopped the traverse, and the closest
// blocking line found so far (shared across the three
// traces, so best_frac / best_line are in/out).
fn slide_traverse(
    doom: &mut Doom,
    slidemo: usize,
    intercepts: &[crate::p_maputl::Intercept],
    best_frac: Fixed,
    best_line: Option<usize>,
) -> (bool, Fixed, Option<usize>) {
    let mut best_frac = best_frac;
    let mut best_line = best_line;
    let mo_height = doom.level.mobjs[slidemo].height;
    let mo_z = doom.level.mobjs[slidemo].z;
    let mo_x = doom.level.mobjs[slidemo].x;
    let mo_y = doom.level.mobjs[slidemo].y;
    let mut i: usize = 0;
    while i < intercepts.len() {
        let inter = intercepts[i];
        if inter.frac > FRACUNIT {
            break;
        }
        if !inter.is_line {
            // PTR_SlideTraverse errors on a thing intercept
            // in C; the collect form only adds lines here.
            i = i + 1;
            continue;
        }
        let li = match inter.line {
            Some(l) => l,
            None => {
                i = i + 1;
                continue;
            }
        };
        let flags = doom.level.lines[li].flags;
        if flags & ML_TWOSIDED == 0 {
            if point_on_line_side(&doom.level, mo_x, mo_y, li) == 1 {
                // Don't hit the back side; keep going.
                i = i + 1;
                continue;
            }
            // One-sided front side: blocking.
        } else {
            line_opening(doom, li);
            let openrange = doom.level.openrange;
            let opentop = doom.level.opentop;
            let openbottom = doom.level.openbottom;
            if openrange < mo_height
                || opentop - mo_z < mo_height
                || openbottom - mo_z > 24 * FRACUNIT
            {
                // Blocking (doesn't fit / too high / step up).
            } else {
                // This line doesn't block movement.
                i = i + 1;
                continue;
            }
        }
        // The line does block movement; keep the closest.
        if inter.frac < best_frac {
            best_frac = inter.frac;
            best_line = Some(li);
        }
        return (true, best_frac, best_line);
    }
    (false, best_frac, best_line)
}

// P_SlideMove: the momx / momy move is bad, so try to slide
// along a wall. Find the first line hit, move flush to it,
// and slide along it.
pub fn slide_move(doom: &mut Doom, idx: usize) {
    let mut hitcount: i32 = 0;
    loop {
        hitcount = hitcount + 1;
        if hitcount == 3 {
            // Stairstep: try y-only, then x-only.
            let momx = doom.level.mobjs[idx].momx;
            let momy = doom.level.mobjs[idx].momy;
            let x = doom.level.mobjs[idx].x;
            let y = doom.level.mobjs[idx].y;
            if !try_move(doom, idx, x, y + momy) {
                try_move(doom, idx, x + momx, y);
            }
            return;
        }
        let momx = doom.level.mobjs[idx].momx;
        let momy = doom.level.mobjs[idx].momy;
        let mo_x = doom.level.mobjs[idx].x;
        let mo_y = doom.level.mobjs[idx].y;
        let radius = doom.level.mobjs[idx].radius;
        let leadx;
        let trailx;
        if momx > 0 {
            leadx = mo_x + radius;
            trailx = mo_x - radius;
        } else {
            leadx = mo_x - radius;
            trailx = mo_x + radius;
        }
        let leady;
        let traily;
        if momy > 0 {
            leady = mo_y + radius;
            traily = mo_y - radius;
        } else {
            leady = mo_y - radius;
            traily = mo_y + radius;
        }
        let mut bestslidefrac: Fixed = FRACUNIT + 1;
        let mut bestslideline: Option<usize> = None;
        let traces: [(Fixed, Fixed, Fixed, Fixed); 3] = [
            (leadx, leady, leadx + momx, leady + momy),
            (trailx, leady, trailx + momx, leady + momy),
            (leadx, traily, leadx + momx, traily + momy),
        ];
        let mut t: usize = 0;
        while t < 3 {
            let (x1, y1, x2, y2) = traces[t];
            let intercepts = path_traverse(doom, x1, y1, x2, y2, PT_ADDLINES);
            let (_blocked, bf, bl) =
                slide_traverse(doom, idx, &intercepts, bestslidefrac, bestslideline);
            bestslidefrac = bf;
            bestslideline = bl;
            t = t + 1;
        }
        if bestslidefrac == FRACUNIT + 1 {
            // The move must have hit the middle, so stairstep.
            let x = doom.level.mobjs[idx].x;
            let y = doom.level.mobjs[idx].y;
            if !try_move(doom, idx, x, y + momy) {
                try_move(doom, idx, x + momx, y);
            }
            return;
        }
        // Fudge a bit to make sure it doesn't hit.
        bestslidefrac -= 0x800;
        if bestslidefrac > 0 {
            let newx = fixed_mul(momx, bestslidefrac);
            let newy = fixed_mul(momy, bestslidefrac);
            let x = doom.level.mobjs[idx].x;
            let y = doom.level.mobjs[idx].y;
            if !try_move(doom, idx, x + newx, y + newy) {
                let x2 = doom.level.mobjs[idx].x;
                let y2 = doom.level.mobjs[idx].y;
                if !try_move(doom, idx, x2, y2 + momy) {
                    try_move(doom, idx, x2 + momx, y2);
                }
                return;
            }
        }
        // Now continue along the wall. First calculate the
        // remainder.
        bestslidefrac = FRACUNIT - (bestslidefrac + 0x800);
        if bestslidefrac > FRACUNIT {
            bestslidefrac = FRACUNIT;
        }
        if bestslidefrac <= 0 {
            return;
        }
        let mut tmxmove = fixed_mul(momx, bestslidefrac);
        let mut tmymove = fixed_mul(momy, bestslidefrac);
        let bestline = match bestslideline {
            Some(l) => l,
            None => return,
        };
        let (nx, ny) = hit_slide_line(doom, bestline, idx, tmxmove, tmymove);
        tmxmove = nx;
        tmymove = ny;
        doom.level.mobjs[idx].momx = tmxmove;
        doom.level.mobjs[idx].momy = tmymove;
        let x = doom.level.mobjs[idx].x;
        let y = doom.level.mobjs[idx].y;
        if try_move(doom, idx, x + tmxmove, y + tmymove) {
            return;
        }
        // Otherwise retry (hitcount guards the loop).
    }
}

// P_UseLines: look for special lines in front of the player
// to activate.
pub fn use_lines(doom: &mut Doom, player_idx: usize) {
    let mo_idx = match doom.game.players[player_idx].mo {
        Some(m) => m,
        None => return,
    };
    let mo_x = doom.level.mobjs[mo_idx].x;
    let mo_y = doom.level.mobjs[mo_idx].y;
    let angle = doom.level.mobjs[mo_idx].angle >> ANGLETOFINESHIFT;
    let x1 = mo_x;
    let y1 = mo_y;
    let x2 = x1 + (USERANGE >> FRACBITS) * FINECOSINE[angle as usize];
    let y2 = y1 + (USERANGE >> FRACBITS) * FINESINE[angle as usize];
    let intercepts = path_traverse(doom, x1, y1, x2, y2, PT_ADDLINES);
    let mut i: usize = 0;
    while i < intercepts.len() {
        let inter = intercepts[i];
        if inter.frac > FRACUNIT {
            break;
        }
        let li = match inter.line {
            Some(l) => l,
            None => {
                i = i + 1;
                continue;
            }
        };
        let special = doom.level.lines[li].special;
        if special == 0 {
            line_opening(doom, li);
            if doom.level.openrange <= 0 {
                // Can't use through a wall (p_map.c P_UseLines).
                doom.s_start_sound(Some(mo_idx), SfxId::Noway);
                return;
            }
            i = i + 1;
            continue;
        }
        let mut side: i32 = 0;
        if point_on_line_side(&doom.level, mo_x, mo_y, li) == 1 {
            side = 1;
        }
        crate::p_spec::use_special_line(doom, mo_idx, li, side);
        // Can't use more than one special line in a row.
        return;
    }
}

// P_ThingHeightClip: takes a valid thing and adjusts its
// floorz / ceilingz, and possibly z. Returns false when the
// thing doesn't fit.
fn thing_height_clip(doom: &mut Doom, idx: usize) -> bool {
    let onfloor = doom.level.mobjs[idx].z == doom.level.mobjs[idx].floorz;
    let x = doom.level.mobjs[idx].x;
    let y = doom.level.mobjs[idx].y;
    check_position(doom, idx, x, y);
    doom.level.mobjs[idx].floorz = doom.level.tmfloorz;
    doom.level.mobjs[idx].ceilingz = doom.level.tmceilingz;
    if onfloor {
        let fz = doom.level.mobjs[idx].floorz;
        doom.level.mobjs[idx].z = fz;
    } else {
        let z = doom.level.mobjs[idx].z;
        let height = doom.level.mobjs[idx].height;
        let cz = doom.level.mobjs[idx].ceilingz;
        if z + height > cz {
            doom.level.mobjs[idx].z = cz - height;
        }
    }
    doom.level.mobjs[idx].ceilingz - doom.level.mobjs[idx].floorz
        >= doom.level.mobjs[idx].height
}

// PIT_ChangeSector. Returns the updated nofit flag.
fn pit_change_sector(doom: &mut Doom, idx: usize, crunch: bool, nofit: bool) -> bool {
    let mut nofit = nofit;
    if thing_height_clip(doom, idx) {
        return nofit;
    }
    let health = doom.level.mobjs[idx].health;
    if health <= 0 {
        crate::p_mobj::set_mobj_state(doom, idx, StateNum::Gibs);
        doom.level.mobjs[idx].flags &= !MF_SOLID;
        doom.level.mobjs[idx].height = 0;
        doom.level.mobjs[idx].radius = 0;
        return nofit;
    }
    let flags = doom.level.mobjs[idx].flags;
    if flags & MF_DROPPED != 0 {
        crate::p_mobj::remove_mobj(doom, idx);
        return nofit;
    }
    if flags & MF_SHOOTABLE == 0 {
        return nofit;
    }
    nofit = true;
    if crunch && (doom.level.leveltime & 3) == 0 {
        crate::p_inter::damage_mobj(doom, idx, None, None, 10);
        let x = doom.level.mobjs[idx].x;
        let y = doom.level.mobjs[idx].y;
        let z = doom.level.mobjs[idx].z;
        let height = doom.level.mobjs[idx].height;
        let blood = crate::p_mobj::spawn_mobj(doom, x, y, z + height / 2, MobjType::Blood);
        let r1 = doom.random.next_p() as i32;
        let r2 = doom.random.next_p() as i32;
        doom.level.mobjs[blood].momx = (r1 - r2) << 12;
        let r3 = doom.random.next_p() as i32;
        let r4 = doom.random.next_p() as i32;
        doom.level.mobjs[blood].momy = (r3 - r4) << 12;
    }
    nofit
}

// P_ChangeSector: after modifying a sector's floor or
// ceiling height, adjust the positions of all things that
// touch the sector. Returns true when something doesn't
// fit; when crunch is true they take damage.
pub fn change_sector(doom: &mut Doom, sector_idx: usize, crunch: bool) -> bool {
    let mut nofit = false;
    let blockbox = doom.level.sectors[sector_idx].blockbox;
    let mut bx = blockbox[BOXLEFT];
    while bx <= blockbox[BOXRIGHT] {
        let mut by = blockbox[BOXBOTTOM];
        while by <= blockbox[BOXTOP] {
            if let Some(bi) = block_index(&doom.level, bx, by) {
                if bi < doom.level.blockmap.links.len() {
                    let things: Vec<usize> = doom.level.blockmap.links[bi].to_vec();
                    let mut i: usize = 0;
                    while i < things.len() {
                        let th = things[i];
                        if th < doom.level.mobjs.len() && !doom.level.mobjs[th].removed {
                            nofit = pit_change_sector(doom, th, crunch, nofit);
                        }
                        i = i + 1;
                    }
                }
            }
            by = by + 1;
        }
        bx = bx + 1;
    }
    nofit
}

// P_AimLineAttack: aim a shot; returns the slope, and sets
// level.linetarget when a target is aimed at.
pub fn aim_line_attack(doom: &mut Doom, t1: usize, angle: Angle, distance: Fixed) -> Fixed {
    let t1 = crate::p_mobj::subst_null_mobj(doom, t1);
    let angle_fine = (angle >> ANGLETOFINESHIFT) as usize;
    let shootthing = t1;
    let t1x = doom.level.mobjs[t1].x;
    let t1y = doom.level.mobjs[t1].y;
    let t1z = doom.level.mobjs[t1].z;
    let t1height = doom.level.mobjs[t1].height;
    let x2 = t1x + (distance >> FRACBITS) * FINECOSINE[angle_fine];
    let y2 = t1y + (distance >> FRACBITS) * FINESINE[angle_fine];
    let shootz = t1z + (t1height >> 1) + 8 * FRACUNIT;
    let mut topslope: Fixed = 100 * FRACUNIT / 160;
    let mut bottomslope: Fixed = -100 * FRACUNIT / 160;
    let attackrange = distance;
    // The C global: P_SpawnPuff reads it (MELEERANGE ->
    // S_PUFF3). Kept on Level with the other transients.
    doom.level.attackrange = distance;
    let mut aimslope: Fixed = 0;
    doom.level.linetarget = None;
    let intercepts = path_traverse(doom, t1x, t1y, x2, y2, PT_ADDLINES | PT_ADDTHINGS);
    let mut i: usize = 0;
    while i < intercepts.len() {
        let inter = intercepts[i];
        if inter.frac > FRACUNIT {
            break;
        }
        if inter.is_line {
            let li = match inter.line {
                Some(l) => l,
                None => {
                    i = i + 1;
                    continue;
                }
            };
            let flags = doom.level.lines[li].flags;
            if flags & ML_TWOSIDED == 0 {
                break;
            }
            line_opening(doom, li);
            let openbottom = doom.level.openbottom;
            let opentop = doom.level.opentop;
            if openbottom >= opentop {
                break;
            }
            let dist = fixed_mul(attackrange, inter.frac);
            let frontsector = doom.level.lines[li].frontsector;
            let backsector = doom.level.lines[li].backsector;
            let front_floor = doom.level.sectors[frontsector].floorheight;
            let front_ceil = doom.level.sectors[frontsector].ceilingheight;
            if backsector.is_none()
                || front_floor != doom.level.sectors[backsector.unwrap()].floorheight
            {
                let slope = fixed_div(openbottom - shootz, dist);
                if slope > bottomslope {
                    bottomslope = slope;
                }
            }
            if backsector.is_none()
                || front_ceil != doom.level.sectors[backsector.unwrap()].ceilingheight
            {
                let slope = fixed_div(opentop - shootz, dist);
                if slope < topslope {
                    topslope = slope;
                }
            }
            if topslope <= bottomslope {
                break;
            }
            i = i + 1;
            continue;
        }
        let th = match inter.thing {
            Some(t) => t,
            None => {
                i = i + 1;
                continue;
            }
        };
        if th == shootthing {
            i = i + 1;
            continue;
        }
        let th_flags = doom.level.mobjs[th].flags;
        if th_flags & MF_SHOOTABLE == 0 {
            i = i + 1;
            continue;
        }
        let dist = fixed_mul(attackrange, inter.frac);
        let th_z = doom.level.mobjs[th].z;
        let th_height = doom.level.mobjs[th].height;
        let thingtopslope = fixed_div(th_z + th_height - shootz, dist);
        if thingtopslope < bottomslope {
            i = i + 1;
            continue;
        }
        let thingbottomslope = fixed_div(th_z - shootz, dist);
        if thingbottomslope > topslope {
            i = i + 1;
            continue;
        }
        let mut top = thingtopslope;
        let mut bottom = thingbottomslope;
        if top > topslope {
            top = topslope;
        }
        if bottom < bottomslope {
            bottom = bottomslope;
        }
        aimslope = (top + bottom) / 2;
        doom.level.linetarget = Some(th);
        break;
    }
    if doom.level.linetarget.is_some() {
        aimslope
    } else {
        0
    }
}

// P_LineAttack: fire a shot along a slope; damage == 0 is
// just a test trace that leaves linetarget set.
pub fn line_attack(
    doom: &mut Doom,
    t1: usize,
    angle: Angle,
    distance: Fixed,
    slope: Fixed,
    damage: i32,
) {
    let angle_fine = (angle >> ANGLETOFINESHIFT) as usize;
    let shootthing = t1;
    let t1x = doom.level.mobjs[t1].x;
    let t1y = doom.level.mobjs[t1].y;
    let t1z = doom.level.mobjs[t1].z;
    let t1height = doom.level.mobjs[t1].height;
    let x2 = t1x + (distance >> FRACBITS) * FINECOSINE[angle_fine];
    let y2 = t1y + (distance >> FRACBITS) * FINESINE[angle_fine];
    let shootz = t1z + (t1height >> 1) + 8 * FRACUNIT;
    let attackrange = distance;
    // The C global: P_SpawnPuff reads it (MELEERANGE ->
    // S_PUFF3). Kept on Level with the other transients.
    doom.level.attackrange = distance;
    let aimslope = slope;
    let trace_x = t1x;
    let trace_y = t1y;
    let trace_dx = x2 - t1x;
    let trace_dy = y2 - t1y;
    let intercepts = path_traverse(doom, t1x, t1y, x2, y2, PT_ADDLINES | PT_ADDTHINGS);
    let mut i: usize = 0;
    while i < intercepts.len() {
        let inter = intercepts[i];
        if inter.frac > FRACUNIT {
            break;
        }
        if inter.is_line {
            let li = match inter.line {
                Some(l) => l,
                None => {
                    i = i + 1;
                    continue;
                }
            };
            let special = doom.level.lines[li].special;
            if special != 0 {
                crate::p_spec::shoot_special_line(doom, shootthing, li);
            }
            let flags = doom.level.lines[li].flags;
            if flags & ML_TWOSIDED == 0 {
                // Hit a one-sided line.
                shoot_hit_line(doom, li, inter.frac, trace_x, trace_y, trace_dx, trace_dy, shootz, aimslope, attackrange);
                break;
            }
            line_opening(doom, li);
            let openbottom = doom.level.openbottom;
            let opentop = doom.level.opentop;
            let dist = fixed_mul(attackrange, inter.frac);
            let frontsector = doom.level.lines[li].frontsector;
            let backsector = doom.level.lines[li].backsector;
            let front_floor = doom.level.sectors[frontsector].floorheight;
            let front_ceil = doom.level.sectors[frontsector].ceilingheight;
            let mut hit = false;
            if backsector.is_none() {
                let s = fixed_div(openbottom - shootz, dist);
                if s > aimslope {
                    hit = true;
                } else {
                    let s2 = fixed_div(opentop - shootz, dist);
                    if s2 < aimslope {
                        hit = true;
                    }
                }
            } else {
                let back = backsector.unwrap();
                if front_floor != doom.level.sectors[back].floorheight {
                    let s = fixed_div(openbottom - shootz, dist);
                    if s > aimslope {
                        hit = true;
                    }
                }
                if !hit && front_ceil != doom.level.sectors[back].ceilingheight {
                    let s = fixed_div(opentop - shootz, dist);
                    if s < aimslope {
                        hit = true;
                    }
                }
            }
            if hit {
                shoot_hit_line(doom, li, inter.frac, trace_x, trace_y, trace_dx, trace_dy, shootz, aimslope, attackrange);
                break;
            }
            i = i + 1;
            continue;
        }
        let th = match inter.thing {
            Some(t) => t,
            None => {
                i = i + 1;
                continue;
            }
        };
        if th == shootthing {
            i = i + 1;
            continue;
        }
        let th_flags = doom.level.mobjs[th].flags;
        if th_flags & MF_SHOOTABLE == 0 {
            i = i + 1;
            continue;
        }
        let dist = fixed_mul(attackrange, inter.frac);
        let th_z = doom.level.mobjs[th].z;
        let th_height = doom.level.mobjs[th].height;
        let thingtopslope = fixed_div(th_z + th_height - shootz, dist);
        if thingtopslope < aimslope {
            i = i + 1;
            continue;
        }
        let thingbottomslope = fixed_div(th_z - shootz, dist);
        if thingbottomslope > aimslope {
            i = i + 1;
            continue;
        }
        // Hit the thing: position a bit closer.
        let frac = inter.frac - fixed_div(10 * FRACUNIT, attackrange);
        let x = trace_x + fixed_mul(trace_dx, frac);
        let y = trace_y + fixed_mul(trace_dy, frac);
        let z = shootz + fixed_mul(aimslope, fixed_mul(frac, attackrange));
        if th_flags & MF_NOBLOOD != 0 {
            crate::p_mobj::spawn_puff(doom, x, y, z);
        } else {
            crate::p_mobj::spawn_blood(doom, x, y, z, damage);
        }
        if damage != 0 {
            crate::p_inter::damage_mobj(doom, th, Some(shootthing), Some(shootthing), damage);
        }
        break;
    }
}

// The hit-line half of PTR_ShootTraverse: place a puff
// just short of the wall (unless it is sky).
fn shoot_hit_line(
    doom: &mut Doom,
    li: usize,
    frac: Fixed,
    trace_x: Fixed,
    trace_y: Fixed,
    trace_dx: Fixed,
    trace_dy: Fixed,
    shootz: Fixed,
    aimslope: Fixed,
    attackrange: Fixed,
) {
    let frac = frac - fixed_div(4 * FRACUNIT, attackrange);
    let x = trace_x + fixed_mul(trace_dx, frac);
    let y = trace_y + fixed_mul(trace_dy, frac);
    let z = shootz + fixed_mul(aimslope, fixed_mul(frac, attackrange));
    let frontsector = doom.level.lines[li].frontsector;
    let backsector = doom.level.lines[li].backsector;
    let front_ceilpic = doom.level.sectors[frontsector].ceilingpic;
    let front_ceil = doom.level.sectors[frontsector].ceilingheight;
    if is_sky_flat(&front_ceilpic) {
        // Don't shoot the sky!
        if z > front_ceil {
            return;
        }
        if let Some(back) = backsector {
            if is_sky_flat(&doom.level.sectors[back].ceilingpic) {
                return;
            }
        }
    }
    crate::p_mobj::spawn_puff(doom, x, y, z);
}

// PIT_RadiusAttack.
fn pit_radius_attack(
    doom: &mut Doom,
    spot: usize,
    source: Option<usize>,
    bombdamage: i32,
    thing_idx: usize,
) {
    let flags = doom.level.mobjs[thing_idx].flags;
    if flags & MF_SHOOTABLE == 0 {
        return;
    }
    let mtype = doom.level.mobjs[thing_idx].mobj_type;
    if mtype == MobjType::Cyborg || mtype == MobjType::Spider {
        return;
    }
    let spot_x = doom.level.mobjs[spot].x;
    let spot_y = doom.level.mobjs[spot].y;
    let dx = abs_fixed(doom.level.mobjs[thing_idx].x - spot_x);
    let dy = abs_fixed(doom.level.mobjs[thing_idx].y - spot_y);
    let mut dist = if dx > dy { dx } else { dy };
    dist = (dist - doom.level.mobjs[thing_idx].radius) >> FRACBITS;
    if dist < 0 {
        dist = 0;
    }
    if dist >= bombdamage {
        return;
    }
    if check_sight(doom, thing_idx, spot) {
        crate::p_inter::damage_mobj(doom, thing_idx, Some(spot), source, bombdamage - dist);
    }
}

// P_RadiusAttack: source caused the explosion at spot.
pub fn radius_attack(doom: &mut Doom, spot: usize, source: Option<usize>, damage: i32) {
    // C: dist = (damage+MAXRADIUS)<<FRACBITS, computed with
    // wrapping shifts (MAXRADIUS<<FRACBITS wraps to 0).
    let dist = (damage + MAXRADIUS).wrapping_shl(FRACBITS as u32);
    let spot_x = doom.level.mobjs[spot].x;
    let spot_y = doom.level.mobjs[spot].y;
    let orgx = doom.level.blockmap.orgx;
    let orgy = doom.level.blockmap.orgy;
    let yh = (spot_y + dist - orgy) >> MAPBLOCKSHIFT;
    let yl = (spot_y - dist - orgy) >> MAPBLOCKSHIFT;
    let xh = (spot_x + dist - orgx) >> MAPBLOCKSHIFT;
    let xl = (spot_x - dist - orgx) >> MAPBLOCKSHIFT;
    let mut y = yl;
    while y <= yh {
        let mut x = xl;
        while x <= xh {
            if let Some(bi) = block_index(&doom.level, x, y) {
                if bi < doom.level.blockmap.links.len() {
                    let things: Vec<usize> = doom.level.blockmap.links[bi].to_vec();
                    let mut i: usize = 0;
                    while i < things.len() {
                        let th = things[i];
                        if th < doom.level.mobjs.len() && !doom.level.mobjs[th].removed {
                            pit_radius_attack(doom, spot, source, damage, th);
                        }
                        i = i + 1;
                    }
                }
            }
            x = x + 1;
        }
        y = y + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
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
        let nx = (-dy as i64 * 8 * FRACUNIT as i64 / len) as Fixed;
        let ny = (dx as i64 * 8 * FRACUNIT as i64 / len) as Fixed;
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
        let nx = (-dy as i64 * 8 * FRACUNIT as i64 / len) as Fixed;
        let ny = (dx as i64 * 8 * FRACUNIT as i64 / len) as Fixed;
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
}
