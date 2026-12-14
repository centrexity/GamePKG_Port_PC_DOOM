// BSP traversal and wall clipping (r_bsp.c).
//
// Contract (fixed so the other renderer modules can call it):
// - `render_bsp_node(doom, bspnum)`: traverse the BSP tree
//   from node `bspnum`, adding segs (R_AddLine) and sprites
//   (R_AddSprites) and recursing. Mirrors R_RenderBSPNode
//   exactly, including the viewangle check for the split
//   plane, the bbox check (R_CheckBBox), and the subsector
//   path (R_AddLine for each seg, then R_AddSprites for the
//   subsector's sector). `bspnum` is an i32 like the C int:
//   -1 renders subsector 0, a value with NF_SUBSECTOR set
//   renders that subsector, anything else is a node index.
//   The root call passes (nodes.len() - 1) as i32.
// - `clear_clip_segs(render)` / `clear_draw_segs(render)`:
//   reset the clip-seg and drawseg lists (R_ClearClipSegs /
//   R_ClearDrawSegs).
// - `point_to_angle2(x1, y1, x2, y2) -> Angle`: the canonical
//   PURE copy of R_PointToAngle2 (the C version sets
//   viewx/viewy as a side effect; the guest's sim copies are
//   pure, and the verified sim must not move, so the
//   canonical copy is pure). It delegates to point_to_angle
//   with (x1, y1) as the viewpoint, exactly as the C
//   R_PointToAngle2 does. The p_* duplicates
//   (p_mobj/p_enemy/p_pspr/p_inter) and p_user's
//   point_to_angle are reconciled onto this module by the
//   integration worker.
// - `point_to_angle(viewx, viewy, x, y) -> Angle`: the
//   canonical R_PointToAngle (from the viewpoint
//   (viewx, viewy) to (x, y)). The viewpoint is passed in
//   — this is the form p_user's copy already uses
//   (x1/y1 is the viewpoint there), so the integration
//   worker can replace it directly. Callers that render
//   pass render.viewx / render.viewy.
// - `add_line(doom, line)`: R_AddLine — clip seg `line`
//   (an index into Level.segs) against the view frustum
//   and the solidsegs, then store it via
//   r_segs::store_wall_range.
// - `clip_wall_segment(doom, first, last, solid)`:
//   R_ClipWallSegment — store a wall range, handling the
//   solid (opaque) case and the masked (window) case.
//   NOTE: the skeleton header said `clip_wall_segment
//   (render, first, last, solid)`, but that signature is
//   unworkable — storing a wall range needs the level, the
//   render data, the WAD and the video, so the function
//   takes &mut Doom, like add_line and render_bsp_node.
//   The `solid` flag selects R_ClipSolidWallSegment
//   (true: the range is recorded in the clip list) versus
//   R_ClipPassWallSegment (false: windows, not recorded).
//
// Notes on the C source (r_bsp.c / r_main.c), for the next
// workers:
// - R_ClipSolidWallSegment inserts a fully-visible range
//   into the clip list (shifting later ranges right) and
//   merges ranges it overlaps, removing the absorbed ones
//   ("crunch"). When the clip list is full (MAXSEGS) the
//   wall is still drawn but not recorded — C would write
//   past the array there, the guest must not.
// - R_CheckBBox uses the checkcoord table over the node
//   bbox in BOX order [BOXTOP, BOXBOTTOM, BOXLEFT,
//   BOXRIGHT] (the same order p_setup stores it in).
//   boxpos 5 (the viewer inside the box) is always
//   visible. A bbox whose clipped screen span is empty,
//   or is fully inside one clip range, is culled.
// - R_AddLine's empty-line rejection (identical floor /
//   ceiling pics and light on both sides, no midtexture)
//   uses the guest sentinel: midtexture_num < 0 means no
//   midtexture (texture 0 is a real texture in the guest,
//   unlike the C 0-means-none convention).
// - Seg front/back sectors are seg-relative (see
//   r_segs::seg_sectors): a seg with side 1 has the line's
//   back sector in front. R_AddLine's closed-door and
//   window tests use those, not Line.frontsector /
//   backsector (which are side-0-relative).

use crate::doom::Doom;
use crate::fixed::Fixed;
use crate::p_mapdata::{Node, NF_SUBSECTOR};
use crate::r_defs::{ClipSeg, MAXSEGS};
use crate::r_main::Render;
use crate::r_plane::find_plane;
use crate::r_segs::{seg_sectors, store_wall_range};
use crate::r_things::add_sprites;
use crate::tables::{slope_div, Angle, ANG90, ANG180, ANG270, ANGLETOFINESHIFT, TANTOANGLE};

// R_ClearClipSegs: the clip list is the two sentinels —
// (-0x7fffffff, -1) and (viewwidth, 0x7fffffff) — and
// nothing else.
pub fn clear_clip_segs(render: &mut Render) {
    let viewwidth = if render.viewwidth > 0 && render.viewwidth <= 320 {
        render.viewwidth
    } else {
        320
    };
    render.solidsegs[0] = ClipSeg {
        first: -0x7fffffff,
        last: -1,
    };
    render.solidsegs[1] = ClipSeg {
        first: viewwidth,
        last: 0x7fffffff,
    };
    render.num_solidsegs = 2;
}

// R_ClearDrawSegs: empty the drawseg list.
pub fn clear_draw_segs(render: &mut Render) {
    render.num_drawsegs = 0;
}

// R_PointToAngle (r_main.c): the angle from the viewpoint
// (viewx, viewy) to (x, y), via the octant table lookup
// on the slope. Pure: the view position is passed in,
// never read from globals. The subtraction wraps, as the
// C fixed_t subtraction does in practice.
pub fn point_to_angle(viewx: Fixed, viewy: Fixed, x: Fixed, y: Fixed) -> Angle {
    let mut x = x.wrapping_sub(viewx);
    let mut y = y.wrapping_sub(viewy);
    if x == 0 && y == 0 {
        return 0;
    }
    if x >= 0 {
        if y >= 0 {
            if x > y {
                // Octant 0.
                TANTOANGLE[slope_div(y as u32, x as u32) as usize]
            } else {
                // Octant 1.
                ANG90
                    .wrapping_sub(1)
                    .wrapping_sub(TANTOANGLE[slope_div(x as u32, y as u32) as usize])
            }
        } else {
            y = y.wrapping_neg();
            if x > y {
                // Octant 8.
                0u32.wrapping_sub(TANTOANGLE[slope_div(y as u32, x as u32) as usize])
            } else {
                // Octant 7.
                ANG270.wrapping_add(TANTOANGLE[slope_div(x as u32, y as u32) as usize])
            }
        }
    } else {
        x = x.wrapping_neg();
        if y >= 0 {
            if x > y {
                // Octant 3.
                ANG180
                    .wrapping_sub(1)
                    .wrapping_sub(TANTOANGLE[slope_div(y as u32, x as u32) as usize])
            } else {
                // Octant 2.
                ANG90.wrapping_add(TANTOANGLE[slope_div(x as u32, y as u32) as usize])
            }
        } else {
            y = y.wrapping_neg();
            if x > y {
                // Octant 4.
                ANG180.wrapping_add(TANTOANGLE[slope_div(y as u32, x as u32) as usize])
            } else {
                // Octant 5.
                ANG270
                    .wrapping_sub(1)
                    .wrapping_sub(TANTOANGLE[slope_div(x as u32, y as u32) as usize])
            }
        }
    }
}

// R_PointToAngle2 (r_main.c): the angle from (x1, y1) to
// (x2, y2). The C version sets viewx = x1, viewy = y1
// and then calls R_PointToAngle; the guest copy is pure
// and just passes (x1, y1) as the viewpoint.
pub fn point_to_angle2(x1: Fixed, y1: Fixed, x2: Fixed, y2: Fixed) -> Angle {
    point_to_angle(x1, y1, x2, y2)
}

// R_PointOnSide (r_main.c): 0 when (x, y) is on the
// front side of the node's partition line, 1 on the back
// side. Same code as p_mapdata's node-side test (which
// shares the cross-product sign convention).
fn point_on_side(x: Fixed, y: Fixed, node: &Node) -> usize {
    if node.dx == 0 {
        if x <= node.x {
            if node.dy > 0 {
                return 1;
            }
            return 0;
        }
        if node.dy < 0 {
            return 1;
        }
        return 0;
    }
    if node.dy == 0 {
        if y <= node.y {
            if node.dx < 0 {
                return 1;
            }
            return 0;
        }
        if node.dx > 0 {
            return 1;
        }
        return 0;
    }
    let dx = x.wrapping_sub(node.x);
    let dy = y.wrapping_sub(node.y);
    if ((node.dy ^ node.dx ^ dx ^ dy) as u32 & 0x8000_0000) != 0 {
        if ((node.dy ^ dx) as u32 & 0x8000_0000) != 0 {
            return 1;
        }
        return 0;
    }
    let left = crate::fixed::fixed_mul(node.dy >> crate::fixed::FRACBITS, dx);
    let right = crate::fixed::fixed_mul(dy, node.dx >> crate::fixed::FRACBITS);
    if right < left {
        0
    } else {
        1
    }
}

// Remove clip ranges [from, to] (inclusive) from the
// list, shifting later ranges left.
fn remove_clip_ranges(render: &mut Render, from: usize, to: usize) {
    if from > to || to >= render.num_solidsegs {
        return;
    }
    let count = to - from + 1;
    let mut i = to + 1;
    while i < render.num_solidsegs {
        render.solidsegs[i - count] = render.solidsegs[i];
        i = i + 1;
    }
    render.num_solidsegs = render.num_solidsegs - count;
}

// R_ClipSolidWallSegment: store the visible fragments of
// [first, last] and record the range in the clip list,
// merging it with any ranges it overlaps. The list always
// ends in the (viewwidth, +inf) sentinel, which bounds
// every scan below.
fn clip_solid_wall_segment(doom: &mut Doom, first: i32, last: i32) {
    let n = doom.render.num_solidsegs;
    if n == 0 {
        return;
    }
    // Find the first range that touches the range
    // (adjacent pixels are touching).
    let mut start: usize = 0;
    while start < n && doom.render.solidsegs[start].last < first - 1 {
        start = start + 1;
    }
    if start >= n {
        return;
    }
    if first < doom.render.solidsegs[start].first {
        if last < doom.render.solidsegs[start].first - 1 {
            // Post is entirely visible (above start), so
            // insert a new clippost.
            store_wall_range(doom, first, last);
            let n2 = doom.render.num_solidsegs;
            if n2 < MAXSEGS {
                let mut k = n2;
                while k > start {
                    doom.render.solidsegs[k] = doom.render.solidsegs[k - 1];
                    k = k - 1;
                }
                doom.render.solidsegs[start] = ClipSeg { first, last };
                doom.render.num_solidsegs = n2 + 1;
            }
            // List full: the wall was drawn but cannot be
            // recorded (see the header note).
            return;
        }
        // There is a fragment above *start.
        let end = doom.render.solidsegs[start].first - 1;
        store_wall_range(doom, first, end);
        // Now adjust the clip size.
        doom.render.solidsegs[start].first = first;
    }
    // Bottom contained in start?
    if last <= doom.render.solidsegs[start].last {
        return;
    }
    let mut next = start;
    loop {
        if next + 1 >= doom.render.num_solidsegs {
            break;
        }
        if last < doom.render.solidsegs[next + 1].first - 1 {
            break;
        }
        // There is a fragment between two posts.
        let frag_first = doom.render.solidsegs[next].last + 1;
        let frag_last = doom.render.solidsegs[next + 1].first - 1;
        store_wall_range(doom, frag_first, frag_last);
        next = next + 1;
        if last <= doom.render.solidsegs[next].last {
            // Bottom is contained in next. Adjust the
            // clip size.
            let merged = doom.render.solidsegs[next].last;
            doom.render.solidsegs[start].last = merged;
            // Remove start+1 to next from the clip list,
            // because start now covers their area.
            remove_clip_ranges(&mut doom.render, start + 1, next);
            return;
        }
    }
    // There is a fragment after *next.
    let frag_first = doom.render.solidsegs[next].last + 1;
    store_wall_range(doom, frag_first, last);
    // Adjust the clip size.
    doom.render.solidsegs[start].last = last;
    // Remove start+1 to next from the clip list,
    // because start now covers their area.
    if next != start {
        remove_clip_ranges(&mut doom.render, start + 1, next);
    }
}

// R_ClipPassWallSegment: store the visible fragments of
// [first, last] without recording anything in the clip
// list (windows: LineDefs with upper and lower texture).
fn clip_pass_wall_segment(doom: &mut Doom, first: i32, last: i32) {
    let n = doom.render.num_solidsegs;
    if n == 0 {
        return;
    }
    // Find the first range that touches the range
    // (adjacent pixels are touching).
    let mut start: usize = 0;
    while start < n && doom.render.solidsegs[start].last < first - 1 {
        start = start + 1;
    }
    if start >= n {
        return;
    }
    if first < doom.render.solidsegs[start].first {
        if last < doom.render.solidsegs[start].first - 1 {
            // Post is entirely visible (above start).
            store_wall_range(doom, first, last);
            return;
        }
        // There is a fragment above *start.
        let end = doom.render.solidsegs[start].first - 1;
        store_wall_range(doom, first, end);
    }
    // Bottom contained in start?
    if last <= doom.render.solidsegs[start].last {
        return;
    }
    while start + 1 < doom.render.num_solidsegs
        && last >= doom.render.solidsegs[start + 1].first - 1
    {
        // There is a fragment between two posts.
        let frag_first = doom.render.solidsegs[start].last + 1;
        let frag_last = doom.render.solidsegs[start + 1].first - 1;
        store_wall_range(doom, frag_first, frag_last);
        start = start + 1;
        if last <= doom.render.solidsegs[start].last {
            return;
        }
    }
    // There is a fragment after *next.
    let frag_first = doom.render.solidsegs[start].last + 1;
    store_wall_range(doom, frag_first, last);
}

// R_ClipWallSegment: the solid (opaque) vs masked
// (window) dispatch. The range is clamped to the screen;
// an empty range stores nothing.
pub fn clip_wall_segment(doom: &mut Doom, first: i32, last: i32, solid: bool) {
    let viewwidth = if doom.render.viewwidth > 0 && doom.render.viewwidth <= 320 {
        doom.render.viewwidth
    } else {
        320
    };
    let mut first = first;
    let mut last = last;
    if first < 0 {
        first = 0;
    }
    if last > viewwidth - 1 {
        last = viewwidth - 1;
    }
    if first > last {
        return;
    }
    if solid {
        clip_solid_wall_segment(doom, first, last);
    } else {
        clip_pass_wall_segment(doom, first, last);
    }
}

// R_AddLine: clip seg `line` against the view frustum
// and the solidsegs, then store the visible pieces.
pub fn add_line(doom: &mut Doom, line: usize) {
    if line >= doom.level.segs.len() {
        return;
    }
    doom.render.curline = Some(line);
    let seg = &doom.level.segs[line];
    let (v1, v2) = (seg.v1, seg.v2);
    if v1 >= doom.level.vertexes.len() || v2 >= doom.level.vertexes.len() {
        return;
    }
    let (x1v, y1v) = (doom.level.vertexes[v1].x, doom.level.vertexes[v1].y);
    let (x2v, y2v) = (doom.level.vertexes[v2].x, doom.level.vertexes[v2].y);
    let viewx = doom.render.viewx;
    let viewy = doom.render.viewy;
    let angle1 = point_to_angle(viewx, viewy, x1v, y1v);
    let angle2 = point_to_angle(viewx, viewy, x2v, y2v);
    // Clip to view edges. Back side (backface culling)?
    let span = angle1.wrapping_sub(angle2);
    if span >= ANG180 {
        return;
    }
    // Global angle needed by segcalc.
    doom.render.rw_angle1 = angle1 as i32;
    let viewangle = doom.render.viewangle;
    let clipangle = doom.render.clipangle;
    let mut a1 = angle1.wrapping_sub(viewangle);
    let mut a2 = angle2.wrapping_sub(viewangle);
    let mut tspan = a1.wrapping_add(clipangle);
    if tspan > clipangle.wrapping_mul(2) {
        tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
        // Totally off the left edge?
        if tspan >= span {
            return;
        }
        a1 = clipangle;
    }
    tspan = clipangle.wrapping_sub(a2);
    if tspan > clipangle.wrapping_mul(2) {
        tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
        // Totally off the left edge?
        if tspan >= span {
            return;
        }
        a2 = clipangle.wrapping_neg();
    }
    // The seg is in the view range, but not necessarily
    // visible.
    let idx1 = ((a1.wrapping_add(ANG90)) >> ANGLETOFINESHIFT) as usize;
    let idx2 = ((a2.wrapping_add(ANG90)) >> ANGLETOFINESHIFT) as usize;
    let idx1 = if idx1 >= 4096 { 4095 } else { idx1 };
    let idx2 = if idx2 >= 4096 { 4095 } else { idx2 };
    let x1 = doom.render.viewangletox[idx1];
    let x2 = doom.render.viewangletox[idx2];
    // Does not cross a pixel?
    if x1 == x2 {
        return;
    }
    // Seg-relative front/back sectors and sidedef.
    let geom = match seg_sectors(&doom.level, line) {
        Some(g) => g,
        None => return,
    };
    let front = &doom.level.sectors[geom.front];
    let (ffloor, fceil) = (front.floorheight, front.ceilingheight);
    let midtexture_num = doom.level.sides[geom.side].midtexture_num;
    match geom.back {
        None => {
            // Single sided line.
            clip_wall_segment(doom, x1, x2 - 1, true);
            return;
        }
        Some(b) => {
            let back = &doom.level.sectors[b];
            let (bfloor, bceil) = (back.floorheight, back.ceilingheight);
            // Closed door.
            if bceil <= ffloor || bfloor >= fceil {
                clip_wall_segment(doom, x1, x2 - 1, true);
                return;
            }
            // Window.
            if bceil != fceil || bfloor != ffloor {
                clip_wall_segment(doom, x1, x2 - 1, false);
                return;
            }
            // Reject empty lines used for triggers and
            // special events: identical floor and ceiling
            // on both sides, identical light levels on
            // both sides, and no middle texture.
            if back.ceilingpic_num == front.ceilingpic_num
                && back.floorpic_num == front.floorpic_num
                && back.lightlevel == front.lightlevel
                && midtexture_num < 0
            {
                return;
            }
            clip_wall_segment(doom, x1, x2 - 1, false);
        }
    }
}

// R_CheckBBox: true when some part of the bbox might be
// visible. `bbox` is in BOX order [BOXTOP, BOXBOTTOM,
// BOXLEFT, BOXRIGHT].
fn check_bbox(render: &Render, bbox: &[Fixed; 4]) -> bool {
    // checkcoord[boxpos]: the two bbox corners that define
    // the edges from the current viewpoint. Entries 3, 5
    // and 7 are never indexed (boxpos 5 returns early,
    // 3 and 7 are unreachable) and are zeroed.
    const CHECKCOORD: [[usize; 4]; 11] = [
        [3, 0, 2, 1],
        [3, 0, 2, 0],
        [3, 1, 2, 0],
        [0, 0, 0, 0],
        [2, 0, 2, 1],
        [0, 0, 0, 0],
        [3, 1, 3, 0],
        [0, 0, 0, 0],
        [2, 0, 3, 1],
        [2, 1, 3, 1],
        [2, 1, 3, 0],
    ];
    let boxx = if render.viewx <= bbox[2] {
        0
    } else if render.viewx < bbox[3] {
        1
    } else {
        2
    };
    let boxy = if render.viewy >= bbox[0] {
        0
    } else if render.viewy > bbox[1] {
        1
    } else {
        2
    };
    let boxpos = (boxy << 2) + boxx;
    if boxpos == 5 {
        return true;
    }
    if boxpos >= 11 {
        return true;
    }
    let cc = CHECKCOORD[boxpos];
    let x1 = bbox[cc[0]];
    let y1 = bbox[cc[1]];
    let x2 = bbox[cc[2]];
    let y2 = bbox[cc[3]];
    // Check the clip list for an open space.
    let mut angle1 = point_to_angle(render.viewx, render.viewy, x1, y1)
        .wrapping_sub(render.viewangle);
    let mut angle2 = point_to_angle(render.viewx, render.viewy, x2, y2)
        .wrapping_sub(render.viewangle);
    let span = angle1.wrapping_sub(angle2);
    // Sitting on a line?
    if span >= ANG180 {
        return true;
    }
    let clipangle = render.clipangle;
    let mut tspan = angle1.wrapping_add(clipangle);
    if tspan > clipangle.wrapping_mul(2) {
        tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
        // Totally off the left edge?
        if tspan >= span {
            return false;
        }
        angle1 = clipangle;
    }
    tspan = clipangle.wrapping_sub(angle2);
    if tspan > clipangle.wrapping_mul(2) {
        tspan = tspan.wrapping_sub(clipangle.wrapping_mul(2));
        // Totally off the left edge?
        if tspan >= span {
            return false;
        }
        angle2 = clipangle.wrapping_neg();
    }
    let idx1 = ((angle1.wrapping_add(ANG90)) >> ANGLETOFINESHIFT) as usize;
    let idx2 = ((angle2.wrapping_add(ANG90)) >> ANGLETOFINESHIFT) as usize;
    if idx1 >= 4096 || idx2 >= 4096 {
        return true;
    }
    let sx1 = render.viewangletox[idx1];
    let mut sx2 = render.viewangletox[idx2];
    // Does not cross a pixel.
    if sx1 == sx2 {
        return false;
    }
    sx2 = sx2 - 1;
    // Find the first clippost that touches the source post
    // (adjacent pixels are touching).
    let mut start: usize = 0;
    while start < render.num_solidsegs && render.solidsegs[start].last < sx2 {
        start = start + 1;
    }
    if start >= render.num_solidsegs {
        return true;
    }
    if sx1 >= render.solidsegs[start].first && sx2 <= render.solidsegs[start].last {
        // The clippost contains the new span.
        return false;
    }
    true
}

// R_Subsector: determine the floor/ceiling planes, add
// the sector's sprites, and add every seg.
fn subsector(doom: &mut Doom, num: usize) {
    if num >= doom.level.subsectors.len() {
        return;
    }
    let sub = &doom.level.subsectors[num];
    let (sector, firstseg, numsegs) = (sub.sector, sub.firstseg, sub.numsegs);
    if sector >= doom.level.sectors.len() {
        return;
    }
    let sec = &doom.level.sectors[sector];
    let (floorheight, ceilingheight, floorpic_num, ceilingpic_num, lightlevel) = (
        sec.floorheight,
        sec.ceilingheight,
        sec.floorpic_num,
        sec.ceilingpic_num,
        sec.lightlevel,
    );
    let viewz = doom.render.viewz;
    let skyflatnum = doom.render.skyflatnum;
    if floorheight < viewz {
        let p = find_plane(&mut doom.render, floorheight, floorpic_num, lightlevel);
        doom.render.floorplane = Some(p);
    } else {
        doom.render.floorplane = None;
    }
    if ceilingheight > viewz || ceilingpic_num == skyflatnum {
        let p = find_plane(&mut doom.render, ceilingheight, ceilingpic_num, lightlevel);
        doom.render.ceilingplane = Some(p);
    } else {
        doom.render.ceilingplane = None;
    }
    add_sprites(doom, sector);
    let mut i: usize = 0;
    while i < numsegs {
        let seg_idx = firstseg + i;
        if seg_idx < doom.level.segs.len() {
            add_line(doom, seg_idx);
        }
        i = i + 1;
    }
}

// R_RenderBSPNode: render all subsectors below `bspnum`,
// traversing the subtree recursively. Call with the BSP
// root (nodes.len() - 1).
pub fn render_bsp_node(doom: &mut Doom, bspnum: i32) {
    // Found a subsector?
    if bspnum == -1 {
        subsector(doom, 0);
        return;
    }
    if (bspnum as u32 & (NF_SUBSECTOR as u32)) != 0 {
        let num = ((bspnum as u16) & !NF_SUBSECTOR) as usize;
        subsector(doom, num);
        return;
    }
    if bspnum < 0 {
        return;
    }
    let idx = bspnum as usize;
    if idx >= doom.level.nodes.len() {
        return;
    }
    let node = &doom.level.nodes[idx];
    // Decide which side the view point is on.
    let side = point_on_side(doom.render.viewx, doom.render.viewy, node);
    let bbox = node.bbox;
    let children = node.children;
    // Recursively divide front space.
    render_bsp_node(doom, children[side] as i32);
    // Possibly divide back space.
    if check_bbox(&doom.render, &bbox[side ^ 1]) {
        render_bsp_node(doom, children[side ^ 1] as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::fixed::{fixed_div, fixed_mul, FRACBITS, FRACUNIT};
    use crate::info::MobjType;
    use crate::p_mapdata::point_in_subsector;
    use crate::p_setup::setup_level;
    use crate::r_data::{flat_num_for_name, init_data};
    use crate::r_plane::clear_planes;
    use crate::r_things::clear_sprites;
    use crate::tables::{fine_cosine, fine_sine, FINEANGLES, FINETANGENT, ANG45, ANG270};
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    // R_InitTextureMapping (r_main.c), for the tests: fill
    // viewangletox / xtoviewangle / clipangle for a
    // 320-wide view. (Worker D owns the real one; this is
    // the same transcription, kept local to the tests.)
    fn setup_view_tables(doom: &mut Doom) {
        let r = &mut doom.render;
        r.viewwidth = 320;
        r.viewheight = 168;
        r.centerx = 160;
        r.centery = 84;
        r.centerxfrac = 160 << FRACBITS;
        r.centeryfrac = 84 << FRACBITS;
        r.projection = 160 << FRACBITS;
        r.detailshift = 0;
        r.extralight = 0;
        r.viewangleoffset = 0;
        let focallength = fixed_div(
            r.centerxfrac,
            FINETANGENT[FINEANGLES / 4 + (crate::r_defs::FIELDOFVIEW / 2) as usize],
        );
        let mut i: usize = 0;
        while i < FINEANGLES / 2 {
            let t = if FINETANGENT[i] > 2 * FRACUNIT {
                -1
            } else if FINETANGENT[i] < -2 * FRACUNIT {
                321
            } else {
                let mut t = fixed_mul(FINETANGENT[i], focallength);
                t = (r.centerxfrac - t + FRACUNIT - 1) >> FRACBITS;
                if t < -1 {
                    -1
                } else if t > 321 {
                    321
                } else {
                    t
                }
            };
            r.viewangletox[i] = t;
            i = i + 1;
        }
        let mut x: i32 = 0;
        while x <= 320 {
            let mut i: usize = 0;
            while r.viewangletox[i] > x {
                i = i + 1;
            }
            r.xtoviewangle[x as usize] =
                ((i as u32) << ANGLETOFINESHIFT).wrapping_sub(ANG90);
            x = x + 1;
        }
        let mut i: usize = 0;
        while i < FINEANGLES / 2 {
            if r.viewangletox[i] == -1 {
                r.viewangletox[i] = 0;
            } else if r.viewangletox[i] == 321 {
                r.viewangletox[i] = 320;
            }
            i = i + 1;
        }
        r.clipangle = r.xtoviewangle[0];
    }

    // E1M1 loaded, view at the player start (angle from
    // the spawned player mobj), sky flat resolved.
    fn e1m1_view(doom: &mut Doom) {
        init_data(doom);
        setup_level(doom, 1, 1, 1, Skill::Medium);
        setup_view_tables(doom);
        let sky: [u8; 8] = [b'F', b'_', b'S', b'K', b'Y', b'1', 0, 0];
        doom.render.skyflatnum = flat_num_for_name(&doom.rdata, &doom.wad, &sky);
        assert!(doom.render.skyflatnum >= 0);
        let mut px = 1056 * FRACUNIT;
        let mut py = -3616 * FRACUNIT;
        let mut pa = ANG90;
        let mut pz = 0;
        let mut i: usize = 0;
        while i < doom.level.mobjs.len() {
            if doom.level.mobjs[i].mobj_type == MobjType::Player {
                px = doom.level.mobjs[i].x;
                py = doom.level.mobjs[i].y;
                pa = doom.level.mobjs[i].angle;
                pz = doom.level.mobjs[i].z;
            }
            i = i + 1;
        }
        doom.render.viewx = px;
        doom.render.viewy = py;
        doom.render.viewz = pz + 41 * FRACUNIT;
        doom.render.viewangle = pa;
        doom.render.viewsin = fine_sine(pa);
        doom.render.viewcos = fine_cosine(pa);
    }

    fn fresh_frame(doom: &mut Doom) {
        clear_planes(&mut doom.render);
        clear_clip_segs(&mut doom.render);
        clear_draw_segs(&mut doom.render);
        clear_sprites(&mut doom.render);
        doom.level.validcount = doom.level.validcount + 1;
    }

    #[test]
    fn point_to_angle2_cardinals_and_octants() {
        // Same expectations as the p_enemy / p_mobj copies.
        assert_eq!(point_to_angle2(0, 0, FRACUNIT, 0), 0);
        assert_eq!(point_to_angle2(0, 0, 0, FRACUNIT), ANG90 - 1);
        assert_eq!(point_to_angle2(0, 0, -FRACUNIT, 0), ANG180 - 1);
        assert_eq!(point_to_angle2(0, 0, 0, -FRACUNIT), ANG270);
        assert_eq!(point_to_angle2(0, 0, FRACUNIT, FRACUNIT), ANG45 - 1);
        assert_eq!(point_to_angle2(5, 5, 5, 5), 0);
        // The pure copy does not move any view position:
        // it takes the viewpoint as arguments, so two
        // calls with different viewpoints differ.
        assert_eq!(point_to_angle2(5 * FRACUNIT, 0, 6 * FRACUNIT, 0), 0);
        assert_eq!(
            point_to_angle2(5 * FRACUNIT, 0, 5 * FRACUNIT, FRACUNIT),
            ANG90 - 1
        );
    }

    #[test]
    fn point_to_angle_matches_angle2_from_viewpoint() {
        let cases: [(Fixed, Fixed, Fixed, Fixed); 6] = [
            (0, 0, FRACUNIT, 0),
            (0, 0, 0, FRACUNIT),
            (0, 0, -FRACUNIT, -FRACUNIT),
            (100 * FRACUNIT, -50 * FRACUNIT, 0, 0),
            (-30 * FRACUNIT, 20 * FRACUNIT, 40 * FRACUNIT, -10 * FRACUNIT),
            (7, 7, 7, 7),
        ];
        let mut i: usize = 0;
        while i < cases.len() {
            let (vx, vy, x, y) = cases[i];
            assert_eq!(point_to_angle(vx, vy, x, y), point_to_angle2(vx, vy, x, y));
            i = i + 1;
        }
    }

    #[test]
    fn clear_clip_and_draw_segs() {
        let mut render = Render::new();
        render.viewwidth = 320;
        clear_clip_segs(&mut render);
        assert_eq!(render.num_solidsegs, 2);
        assert_eq!(render.solidsegs[0].first, -0x7fffffff);
        assert_eq!(render.solidsegs[0].last, -1);
        assert_eq!(render.solidsegs[1].first, 320);
        assert_eq!(render.solidsegs[1].last, 0x7fffffff);
        render.num_drawsegs = 5;
        clear_draw_segs(&mut render);
        assert_eq!(render.num_drawsegs, 0);
        // Unset viewwidth falls back to the full screen.
        let mut render2 = Render::new();
        clear_clip_segs(&mut render2);
        assert_eq!(render2.solidsegs[1].first, 320);
    }

    #[test]
    fn clip_wall_segment_solid_records_and_merges() {
        let mut doom = load_doom();
        e1m1_view(&mut doom);
        fresh_frame(&mut doom);
        // Any real seg works as the stored wall: seg 0.
        doom.render.curline = Some(0);
        clip_wall_segment(&mut doom, 10, 50, true);
        assert_eq!(doom.render.num_drawsegs, 1);
        assert_eq!(doom.render.num_solidsegs, 3);
        // solidsegs[0] is the leading sentinel
        // (-0x7fffffff, -1); the range lands at [1].
        assert_eq!(doom.render.solidsegs[1].first, 10);
        assert_eq!(doom.render.solidsegs[1].last, 50);
        // Overlapping solid range: only [51, 80] is drawn,
        // and the ranges merge to [10, 80].
        clip_wall_segment(&mut doom, 40, 80, true);
        assert_eq!(doom.render.num_drawsegs, 2);
        assert_eq!(doom.render.num_solidsegs, 3);
        assert_eq!(doom.render.solidsegs[1].first, 10);
        assert_eq!(doom.render.solidsegs[1].last, 80);
        // Fully covered: nothing more is stored.
        clip_wall_segment(&mut doom, 20, 30, true);
        assert_eq!(doom.render.num_drawsegs, 2);
        assert_eq!(doom.render.num_solidsegs, 3);
        // A disjoint solid range inserts a second post.
        clip_wall_segment(&mut doom, 200, 220, true);
        assert_eq!(doom.render.num_drawsegs, 3);
        assert_eq!(doom.render.num_solidsegs, 4);
        assert_eq!(doom.render.solidsegs[2].first, 200);
        assert_eq!(doom.render.solidsegs[2].last, 220);
        // A range bridging both posts merges them into one.
        clip_wall_segment(&mut doom, 70, 210, true);
        assert_eq!(doom.render.num_drawsegs, 4);
        assert_eq!(doom.render.num_solidsegs, 3);
        assert_eq!(doom.render.solidsegs[1].first, 10);
        assert_eq!(doom.render.solidsegs[1].last, 220);
        // Empty range: no-op.
        clip_wall_segment(&mut doom, 50, 40, true);
        assert_eq!(doom.render.num_drawsegs, 4);
    }

    #[test]
    fn clip_wall_segment_pass_does_not_record() {
        let mut doom = load_doom();
        e1m1_view(&mut doom);
        fresh_frame(&mut doom);
        doom.render.curline = Some(0);
        clip_wall_segment(&mut doom, 100, 120, false);
        assert_eq!(doom.render.num_drawsegs, 1);
        assert_eq!(doom.render.num_solidsegs, 2);
        // A second pass over the same columns draws again:
        // pass walls never occlude.
        clip_wall_segment(&mut doom, 110, 130, false);
        assert_eq!(doom.render.num_drawsegs, 2);
        assert_eq!(doom.render.num_solidsegs, 2);
        // But a solid wall behind it is still clipped by
        // the solid list, not by the pass wall.
        clip_wall_segment(&mut doom, 100, 130, true);
        assert_eq!(doom.render.num_drawsegs, 3);
        assert_eq!(doom.render.solidsegs[1].first, 100);
        assert_eq!(doom.render.solidsegs[1].last, 130);
    }





    #[test]
    fn render_bsp_node_visits_player_subsector() {
        let mut doom = load_doom();
        e1m1_view(&mut doom);
        fresh_frame(&mut doom);
        let ss = point_in_subsector(&doom.level, doom.render.viewx, doom.render.viewy);
        render_bsp_node(&mut doom, (NF_SUBSECTOR | (ss as u16)) as i32);
        // The player's own subsector has no wall in the
        // start frustum (its 5 segs are behind or outside
        // it, correctly culled), but its floor plane is
        // still found before the seg walk.
        assert!(doom.render.num_visplanes > 0);
        // -1 renders subsector 0 without panicking.
        fresh_frame(&mut doom);
        render_bsp_node(&mut doom, -1);
    }

    #[test]
    fn render_bsp_node_e1m1_draws_and_is_deterministic() {
        let mut doom = load_doom();
        e1m1_view(&mut doom);
        let root = (doom.level.nodes.len() - 1) as i32;
        assert!(root >= 0);
        let mut frames: [[u8; 64000]; 2] = [[0u8; 64000]; 2];
        let mut counts: [usize; 2] = [0; 2];
        let mut pass = 0;
        while pass < 2 {
            fresh_frame(&mut doom);
            let mut video = crate::video::Video::new();
            video.load_colormap(&doom.wad);
            let saved = doom.video.frame;
            doom.video = video;
            render_bsp_node(&mut doom, root);
            counts[pass] = doom.render.num_drawsegs;
            frames[pass] = doom.video.frame;
            doom.video.frame = saved;
            pass = pass + 1;
        }
        assert_eq!(counts[0], counts[1]);
        assert!(counts[0] > 20);
        assert_eq!(frames[0], frames[1]);
        // Something was actually drawn (walls, not black).
        let mut drawn = false;
        let mut i: usize = 0;
        while i < 64000 {
            if frames[0][i] != 0 {
                drawn = true;
            }
            i = i + 1;
        }
        assert!(drawn);
    }
}
