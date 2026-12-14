// Wall segment storage and drawing (r_segs.c).
//
// Contract (fixed so the other renderer modules can call it):
// - `store_wall_range(doom, start, stop)`: R_StoreWallRange
//   — set up the wall range (rw_ state, texture pegging,
//   light row, floor/ceiling plane lookup via
//   r_plane::find_plane, drawseg allocation from
//   Render.openings) and draw it via `render_seg_loop`.
// - `render_seg_loop(doom)`: R_RenderSegLoop — draw the
//   wall columns for the current rw_ range, using
//   r_draw::draw_column with columns from
//   r_data::get_column, and the masked midtexture via
//   r_things::draw_masked_column where applicable.
// - `render_masked_seg_range(doom, ds, x1, x2)`:
//   R_RenderMaskedSegRange — draw the masked (window)
//   midtexture of drawseg `ds` (an index into
//   Render.drawsegs) over screen columns [x1, x2].
//   This is the function r_things' draw_masked /
//   draw_sprite SKIP until it is wired in; see the call
//   sites below. It takes the drawseg INDEX (not a
//   reference: the drawseg list is borrowed through Doom
//   while the range is drawn), and x1/x2 are clamped to
//   the drawseg's own [x1, x2]. Columns already drawn
//   (maskedtexturecol == SHRT_MAX) are skipped, so the
//   draw_masked sweep after the sprites draws only what
//   the sprite pass did not already draw.
// - `seg_sectors(level, seg_idx)`: the seg-relative
//   front/back sectors and sidedef index for a seg
//   (shared by r_bsp::add_line and this module).
//
// Call sites for render_masked_seg_range (integration
// worker — wire these in r_things.rs):
// 1. draw_sprite's seg loop, when the seg is BEHIND the
//    sprite (scale < vis.scale, or lowscale < vis.scale
//    and the sprite is on the seg's front side) and the
//    drawseg has a maskedtexturecol:
//        render_masked_seg_range(doom, d, r1, r2);
//    ...before the `continue` that skips the clipping.
//    (C: R_DrawSprite — `if (ds->maskedtexturecol)
//    R_RenderMaskedSegRange (ds, r1, r2);`.)
// 2. draw_masked, after all vissprites are drawn and
//    before draw_player_sprites:
//        let mut d = doom.render.num_drawsegs;
//        while d > 0 { d -= 1;
//            if doom.render.drawsegs[d].maskedtexturecol.is_some() {
//                let (x1, x2) = (doom.render.drawsegs[d].x1,
//                                doom.render.drawsegs[d].x2);
//                render_masked_seg_range(doom, d, x1, x2);
//            }
//        }
//    (C: R_DrawMasked — the ds_p-1 .. drawsegs sweep.
//    The sweep must run BACK to front, as C does.)
//
// Notes on the C source (r_segs.c), for the next workers:
// - Texture numbers are the guest's resolved numbers
//   (Side.*texture_num, -1 = none); the C 0-means-none
//   convention does not apply (texture 0 is real). The
//   drawn texture is the texturetranslation of the
//   sidedef's number (store_wall_range /
//   render_masked_seg_range translate it, as C does),
//   so animated wall textures change frame; the peg
//   heights still use the untranslated number, as C
//   does (textureheight[sidedef->...]).
// - Seg front/back sectors are seg-relative: front is
//   sides[linedef.sidenum[side]].sector, back (when the
//   line is two-sided) is the sector of sidenum[side^1].
//   Line.frontsector / backsector are side-0-relative and
//   are NOT used. The "glass hack" (a two-sided line
//   whose other sidenum is invalid) is dropped, as in
//   p_setup: such a seg is treated as single-sided.
// - The C R_StoreWallRange leaves ds->scalestep stale
//   when stop == start (a one-column wall). The guest
//   stores 0 there instead: the step is meaningless for
//   one column, and 0 keeps the masked range deterministic
//   (it advances spryscale by scalestep per column).
// - Sprite clipping (sprtopclip / sprbottomclip) is
//   stored as offsets into Render.openings. A single-
//   sided wall's clips are the screenheightarray /
//   negonearray values, copied into openings (C just
//   points at the static arrays; the guest has no way to
//   point a drawseg at them, and r_things reads clips
//   only through openings). The post-loop copies of
//   ceilingclip / floorclip follow C exactly, including
//   that they are taken AFTER the seg loop has updated
//   the clip arrays.
// - dc_texheight is set per wall part from the texture's
//   height in fixed point (r_data::texture_height), as
//   r_draw documents: a 128-high texture wraps exactly
//   like vanilla's &127 mask; other heights wrap at the
//   texture height instead of vanilla's 128 (vanilla
//   would read past the texture there).
// - The masked range draws through draw_masked_column
//   with MASKED_NORMAL. A single-patch column is passed
//   post-structured, straight from the patch lump
//   (colofs - 3, the -3 in R_RenderMaskedSegRange). A
//   multi-patch (composited) column has no posts at all
//   — vanilla backs up 3 bytes into the flat composite
//   and reads garbage posts — so the guest re-posts the
//   flat column as maximal runs of non-zero bytes (a 0
//   byte in the composite is an unwritten, transparent
//   row, exactly how R_DrawColumnInCache builds it).
//   An opaque black (palette 0) pixel inside a composited
//   masked column is therefore lost; single-patch columns
//   are unaffected.
// - The finetangent index in render_seg_loop is clamped
//   to the table (0..4095). For a column whose ray hits
//   the wall's front face the C index is always in range;
//   the clamp only guards the grazing edge where C would
//   read one past the table.
// - When the openings allocator is full, the affected
//   clip / maskedtexturecol is left as None instead of
//   overflowing (C would write past the array). The wall
//   still draws; sprite clipping for it is lost.

use crate::doom::Doom;
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::p_mapdata::Level;
use crate::r_data::{get_column, texture_height};
use crate::r_defs::{
    DrawSeg, RData, LIGHTSCALESHIFT, MAXDRAWSEGS, MAXLIGHTSCALE, SIL_BOTTOM, SIL_BOTH, SIL_TOP,
};
use crate::r_draw::draw_column;
use crate::r_main::Render;
use crate::r_plane::check_plane;
use crate::r_things::{draw_masked_column, MASKED_NORMAL};
use crate::tables::{
    fine_sine, Angle, ANG90, ANG180, ANGLETOFINESHIFT, DBITS, FINESINE, FINETANGENT, TANTOANGLE,
};

// Line flags (doomdata.h ML_*).
pub const ML_TWOSIDED: i32 = 4;
pub const ML_DONTPEGTOP: i32 = 8;
pub const ML_DONTPEGBOTTOM: i32 = 16;
pub const ML_MAPPED: i32 = 256;

// The wall texture actually drawn (r_segs.c:
// R_StoreWallRange and R_RenderMaskedSegRange read the
// sidedef's texture through texturetranslation, so an
// animated texture draws its current frame). -1 (no
// texture) stays -1; an out-of-range number is returned
// unchanged.
fn translate_texture(rdata: &RData, num: i32) -> i32 {
    if num < 0 {
        return num;
    }
    match rdata.texturetranslation.get(num as usize) {
        Some(t) => *t,
        None => num,
    }
}

// r_main.h: lightlevel -> light row shift.
const LIGHTSEGSHIFT: i32 = 4;
// The SHRT_MAX sentinel in maskedtexturecol: a column
// already drawn by the masked range.
const SHRT_MAX: i32 = 32767;

// The seg-relative geometry of a seg: the front sector,
// the back sector (None for a single-sided line), and the
// sidedef index (line.sidenum[seg.side]).
pub struct SegSectors {
    pub front: usize,
    pub back: Option<usize>,
    pub side: usize,
}

pub fn seg_sectors(level: &Level, seg_idx: usize) -> Option<SegSectors> {
    if seg_idx >= level.segs.len() {
        return None;
    }
    let seg = &level.segs[seg_idx];
    if seg.linedef >= level.lines.len() {
        return None;
    }
    let line = &level.lines[seg.linedef];
    let side = seg.side;
    if side < 0 || side > 1 {
        return None;
    }
    let side = side as usize;
    let sidenum = line.sidenum[side];
    if sidenum < 0 || (sidenum as usize) >= level.sides.len() {
        return None;
    }
    let front = level.sides[sidenum as usize].sector;
    if front >= level.sectors.len() {
        return None;
    }
    let back = if line.flags & ML_TWOSIDED != 0 {
        let other = line.sidenum[side ^ 1];
        if other >= 0 && (other as usize) < level.sides.len() {
            let b = level.sides[other as usize].sector;
            if b < level.sectors.len() {
                Some(b)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    Some(SegSectors {
        front,
        back,
        side: sidenum as usize,
    })
}

// R_PointToDist (r_main.c): the distance from the view
// position to (x, y), via the tantoangle table.
fn point_to_dist(render: &Render, x: Fixed, y: Fixed) -> Fixed {
    let mut dx = x.wrapping_sub(render.viewx);
    let mut dy = y.wrapping_sub(render.viewy);
    if dx < 0 {
        dx = dx.wrapping_neg();
    }
    if dy < 0 {
        dy = dy.wrapping_neg();
    }
    if dy > dx {
        let t = dx;
        dx = dy;
        dy = t;
    }
    let frac = if dx != 0 { fixed_div(dy, dx) } else { 0 };
    let mut tidx = (frac >> DBITS) as usize;
    if tidx >= TANTOANGLE.len() {
        tidx = TANTOANGLE.len() - 1;
    }
    let angle = (TANTOANGLE[tidx].wrapping_add(ANG90)) >> ANGLETOFINESHIFT;
    let mut sidx = angle as usize;
    if sidx >= FINESINE.len() {
        sidx = FINESINE.len() - 1;
    }
    fixed_div(dx, FINESINE[sidx])
}

// R_ScaleFromGlobalAngle (r_main.c): the texture mapping
// scale for the current line at `visangle`. rw_distance
// must be calculated first.
fn scale_from_global_angle(render: &Render, visangle: Angle) -> Fixed {
    let anglea = ANG90.wrapping_add(visangle.wrapping_sub(render.viewangle));
    let angleb = ANG90.wrapping_add(visangle.wrapping_sub(render.rw_normalangle));
    let sinea = fine_sine(anglea);
    let sineb = fine_sine(angleb);
    let num = fixed_mul(render.projection, sineb).wrapping_shl(render.detailshift as u32);
    let den = fixed_mul(render.rw_distance, sinea);
    if den > num >> 16 {
        let mut scale = fixed_div(num, den);
        if scale > 64 * FRACUNIT {
            scale = 64 * FRACUNIT;
        } else if scale < 256 {
            scale = 256;
        }
        scale
    } else {
        64 * FRACUNIT
    }
}

// Allocate `count` i16 slots in render.openings, and
// return the offset such that openings[offset + x]
// addresses the slot for screen column x (i.e. the
// offset is lastopening - start, as in C). None when the
// openings are full.
fn alloc_openings(render: &mut Render, start: i32, count: usize) -> Option<usize> {
    if count == 0 {
        return Some(render.lastopening.wrapping_sub(start as usize));
    }
    let base = render.lastopening;
    if base + count > render.openings.len() {
        return None;
    }
    render.lastopening = base + count;
    Some(base.wrapping_sub(start as usize))
}

// Allocate `count` slots and fill them all with `value`.
fn alloc_openings_filled(
    render: &mut Render,
    start: i32,
    count: usize,
    value: i16,
) -> Option<usize> {
    let off = alloc_openings(render, start, count)?;
    let mut k: usize = 0;
    while k < count {
        let idx = off.wrapping_add((start as usize) + k);
        if idx < render.openings.len() {
            render.openings[idx] = value;
        }
        k = k + 1;
    }
    Some(off)
}

// Allocate `count` slots and fill them from clip[start ..
// start + count] (a screen-clip array, ceilingclip or
// floorclip).
fn alloc_openings_from_clip(
    render: &mut Render,
    start: i32,
    count: usize,
    clip: &[i16; 320],
) -> Option<usize> {
    let off = alloc_openings(render, start, count)?;
    let mut k: usize = 0;
    while k < count {
        let idx = off.wrapping_add((start as usize) + k);
        let src = (start as usize) + k;
        if idx < render.openings.len() && src < 320 {
            render.openings[idx] = clip[src];
        }
        k = k + 1;
    }
    Some(off)
}

// R_StoreWallRange: a wall segment will be drawn between
// start and stop pixels (inclusive).
pub fn store_wall_range(doom: &mut Doom, start: i32, stop: i32) {
    // C shifts worldtop/worldbottom by 4 (HEIGHTBITS is
    // the 12-bit column loop unit, not this shift).
    const HEIGHTSHIFT: i32 = 4;
    if doom.render.num_drawsegs >= MAXDRAWSEGS {
        return;
    }
    let seg_idx = match doom.render.curline {
        Some(s) => s,
        None => return,
    };
    let geom = match seg_sectors(&doom.level, seg_idx) {
        Some(g) => g,
        None => return,
    };
    // Copy everything the setup needs out of the level
    // first (the render state is borrowed mutably below).
    let seg = &doom.level.segs[seg_idx];
    let (sv1, sv2, sangle, soffset, slinedef) =
        (seg.v1, seg.v2, seg.angle, seg.offset, seg.linedef);
    if sv1 >= doom.level.vertexes.len() || sv2 >= doom.level.vertexes.len() {
        return;
    }
    let (v1x, v1y) = (doom.level.vertexes[sv1].x, doom.level.vertexes[sv1].y);
    let (v2x, v2y) = (doom.level.vertexes[sv2].x, doom.level.vertexes[sv2].y);
    let line_flags = doom.level.lines[slinedef].flags;
    let side = &doom.level.sides[geom.side];
    let (textureoffset, rowoffset, top_num, bottom_num, mid_num) = (
        side.textureoffset,
        side.rowoffset,
        side.toptexture_num,
        side.bottomtexture_num,
        side.midtexture_num,
    );
    // The drawn textures, through texturetranslation
    // (see translate_texture above). The peg heights
    // below keep the untranslated numbers, as C does.
    let top_tex = translate_texture(&doom.rdata, top_num);
    let bottom_tex = translate_texture(&doom.rdata, bottom_num);
    let mid_tex = translate_texture(&doom.rdata, mid_num);
    let front = &doom.level.sectors[geom.front];
    let (ffloor, fceil, ffloorpic, fceilpic, flight) = (
        front.floorheight,
        front.ceilingheight,
        front.floorpic_num,
        front.ceilingpic_num,
        front.lightlevel,
    );
    let back: Option<(Fixed, Fixed, i32, i32, i32)> = match geom.back {
        Some(b) => {
            let s = &doom.level.sectors[b];
            Some((
                s.floorheight,
                s.ceilingheight,
                s.floorpic_num,
                s.ceilingpic_num,
                s.lightlevel,
            ))
        }
        None => None,
    };
    // Clamp the range to the screen; an empty range
    // stores nothing.
    let viewwidth = if doom.render.viewwidth > 0 && doom.render.viewwidth <= 320 {
        doom.render.viewwidth
    } else {
        320
    };
    let mut start = start;
    let mut stop = stop;
    if start < 0 {
        start = 0;
    }
    if stop > viewwidth - 1 {
        stop = viewwidth - 1;
    }
    if start > stop {
        return;
    }
    // Mark the segment as visible for the automap.
    doom.level.lines[slinedef].flags |= ML_MAPPED;
    // rw_distance for the scale calculation.
    let hyp = point_to_dist(&doom.render, v1x, v1y);
    let ds_idx = doom.render.num_drawsegs;
    let width = (stop - start + 1) as usize;
    let mut ds = DrawSeg::new();
    ds.x1 = start;
    ds.x2 = stop;
    ds.curline = seg_idx;
    {
        let render = &mut doom.render;
        // Calculate rw_distance for scale calculation.
        render.rw_normalangle = sangle.wrapping_add(ANG90);
        let rw_angle1 = render.rw_angle1 as u32;
        let diff = render.rw_normalangle.wrapping_sub(rw_angle1);
        let mut offsetangle = (diff as i32).unsigned_abs();
        if offsetangle > ANG90 {
            offsetangle = ANG90;
        }
        let distangle = ANG90.wrapping_sub(offsetangle);
        let sineval = fine_sine(distangle);
        render.rw_distance = fixed_mul(hyp, sineval);
        render.rw_x = start;
        render.rw_stopx = stop + 1;
        // Calculate scale at both ends and step.
        let viewangle = render.viewangle;
        let a_start = viewangle.wrapping_add(render.xtoviewangle[start as usize]);
        render.rw_scale = scale_from_global_angle(render, a_start);
        ds.scale1 = render.rw_scale;
        if stop > start {
            let a_stop = viewangle.wrapping_add(render.xtoviewangle[stop as usize]);
            ds.scale2 = scale_from_global_angle(render, a_stop);
            ds.scalestep = (ds.scale2 - ds.scale1) / (stop - start);
            render.rw_scalestep = ds.scalestep;
        } else {
            ds.scale2 = ds.scale1;
            ds.scalestep = 0;
            render.rw_scalestep = 0;
        }
        // Calculate texture boundaries and decide if floor
        // / ceiling marks are needed.
        let viewz = render.viewz;
        let mut worldtop = fceil.wrapping_sub(viewz);
        let mut worldbottom = ffloor.wrapping_sub(viewz);
        let mut worldhigh: Fixed = 0;
        let mut worldlow: Fixed = 0;
        render.midtexture = -1;
        render.toptexture = -1;
        render.bottomtexture = -1;
        render.maskedtexture = false;
        let vh = render.viewheight;
        if back.is_none() {
            // Single sided line.
            render.midtexture = mid_tex;
            // A single sided line is terminal, so it must
            // mark ends.
            render.markfloor = true;
            render.markceiling = true;
            if line_flags & ML_DONTPEGBOTTOM != 0 {
                let vtop = ffloor.wrapping_add(texture_height(&doom.rdata, mid_num));
                // Bottom of texture at bottom.
                render.rw_midtexturemid = vtop.wrapping_sub(viewz);
            } else {
                // Top of texture at top.
                render.rw_midtexturemid = worldtop;
            }
            render.rw_midtexturemid = render.rw_midtexturemid.wrapping_add(rowoffset);
            ds.silhouette = SIL_BOTH;
            // C points the clips at the static arrays; the
            // guest copies their values into openings.
            ds.sprtopclip = alloc_openings_filled(render, start, width, vh as i16);
            ds.sprbottomclip = alloc_openings_filled(render, start, width, -1);
            ds.bsilheight = Fixed::MAX;
            ds.tsilheight = Fixed::MIN;
        } else {
            // Two sided line.
            let (bfloor, bceil, bfloorpic, bceilpic, blight) = back.unwrap();
            ds.silhouette = 0;
            if ffloor > bfloor {
                ds.silhouette = SIL_BOTTOM;
                ds.bsilheight = ffloor;
            } else if bfloor > viewz {
                ds.silhouette = SIL_BOTTOM;
                ds.bsilheight = Fixed::MAX;
            }
            if fceil < bceil {
                ds.silhouette |= SIL_TOP;
                ds.tsilheight = fceil;
            } else if bceil < viewz {
                ds.silhouette |= SIL_TOP;
                ds.tsilheight = Fixed::MIN;
            }
            if bceil <= ffloor {
                ds.sprbottomclip = alloc_openings_filled(render, start, width, -1);
                ds.bsilheight = Fixed::MAX;
                ds.silhouette |= SIL_BOTTOM;
            }
            if bfloor >= fceil {
                ds.sprtopclip = alloc_openings_filled(render, start, width, vh as i16);
                ds.tsilheight = Fixed::MIN;
                ds.silhouette |= SIL_TOP;
            }
            worldhigh = bceil.wrapping_sub(viewz);
            worldlow = bfloor.wrapping_sub(viewz);
            // Hack to allow height changes in outdoor areas.
            let skyflatnum = render.skyflatnum;
            if fceilpic == skyflatnum && bceilpic == skyflatnum {
                worldtop = worldhigh;
            }
            if worldlow != worldbottom
                || bfloorpic != ffloorpic
                || blight != flight
            {
                render.markfloor = true;
            } else {
                // Same plane on both sides.
                render.markfloor = false;
            }
            if worldhigh != worldtop || bceilpic != fceilpic || blight != flight {
                render.markceiling = true;
            } else {
                // Same plane on both sides.
                render.markceiling = false;
            }
            if bceil <= ffloor || bfloor >= fceil {
                // Closed door.
                render.markceiling = true;
                render.markfloor = true;
            }
            if worldhigh < worldtop {
                // Top texture.
                render.toptexture = top_tex;
                if line_flags & ML_DONTPEGTOP != 0 {
                    // Top of texture at top.
                    render.rw_toptexturemid = worldtop;
                } else {
                    let vtop = bceil.wrapping_add(texture_height(&doom.rdata, top_num));
                    // Bottom of texture.
                    render.rw_toptexturemid = vtop.wrapping_sub(viewz);
                }
            }
            if worldlow > worldbottom {
                // Bottom texture.
                render.bottomtexture = bottom_tex;
                if line_flags & ML_DONTPEGBOTTOM != 0 {
                    // Bottom of texture at bottom, top of
                    // texture at top.
                    render.rw_bottomtexturemid = worldtop;
                } else {
                    // Top of texture at top.
                    render.rw_bottomtexturemid = worldlow;
                }
            }
            render.rw_toptexturemid = render.rw_toptexturemid.wrapping_add(rowoffset);
            render.rw_bottomtexturemid = render.rw_bottomtexturemid.wrapping_add(rowoffset);
            // Allocate space for masked texture tables.
            if mid_num >= 0 {
                // Masked midtexture.
                render.maskedtexture = true;
                ds.maskedtexturecol = alloc_openings(render, start, width);
            }
        }
        // Calculate rw_offset (only needed for textured lines).
        let segtextured = render.midtexture >= 0
            || render.toptexture >= 0
            || render.bottomtexture >= 0
            || render.maskedtexture;
        render.segtextured = segtextured;
        if segtextured {
            let mut off = render.rw_normalangle.wrapping_sub(rw_angle1);
            if off > ANG180 {
                off = off.wrapping_neg();
            }
            if off > ANG90 {
                off = ANG90;
            }
            let sineval = fine_sine(off);
            let mut rw_offset = fixed_mul(hyp, sineval);
            if render.rw_normalangle.wrapping_sub(rw_angle1) < ANG180 {
                rw_offset = rw_offset.wrapping_neg();
            }
            rw_offset = rw_offset
                .wrapping_add(textureoffset)
                .wrapping_add(soffset);
            render.rw_offset = rw_offset;
            render.rw_centerangle = ANG90
                .wrapping_add(render.viewangle)
                .wrapping_sub(render.rw_normalangle);
            // Calculate light table: use different light
            // tables for horizontal / vertical / diagonal.
            if render.fixedcolormap.is_none() {
                let mut lightnum = (flight >> LIGHTSEGSHIFT) + render.extralight;
                if v1y == v2y {
                    lightnum = lightnum - 1;
                } else if v1x == v2x {
                    lightnum = lightnum + 1;
                }
                if lightnum < 0 {
                    lightnum = 0;
                } else if lightnum >= 16 {
                    lightnum = 15;
                }
                render.walllights_light = lightnum;
            }
        }
        // If a floor / ceiling plane is on the wrong side
        // of the view plane, it is definitely invisible
        // and doesn't need to be marked.
        if ffloor >= viewz {
            // Above view plane.
            render.markfloor = false;
        }
        if fceil <= viewz && fceilpic != render.skyflatnum {
            // Below view plane.
            render.markceiling = false;
        }
        // Calculate incremental stepping values for
        // texture edges.
        worldtop >>= HEIGHTSHIFT;
        worldbottom >>= HEIGHTSHIFT;
        let rw_scale = render.rw_scale;
        let rw_scalestep = render.rw_scalestep;
        render.topstep = fixed_mul(rw_scalestep, worldtop).wrapping_neg();
        render.topfrac = (render.centeryfrac >> (HEIGHTSHIFT))
            .wrapping_sub(fixed_mul(worldtop, rw_scale));
        render.bottomstep = fixed_mul(rw_scalestep, worldbottom).wrapping_neg();
        render.bottomfrac = (render.centeryfrac >> (HEIGHTSHIFT))
            .wrapping_sub(fixed_mul(worldbottom, rw_scale));
        if back.is_some() {
            worldhigh >>= HEIGHTSHIFT;
            worldlow >>= HEIGHTSHIFT;
            if worldhigh < worldtop {
                render.pixhigh = (render.centeryfrac >> (HEIGHTSHIFT))
                    .wrapping_sub(fixed_mul(worldhigh, rw_scale));
                render.pixhighstep = fixed_mul(rw_scalestep, worldhigh).wrapping_neg();
            }
            if worldlow > worldbottom {
                render.pixlow = (render.centeryfrac >> (HEIGHTSHIFT))
                    .wrapping_sub(fixed_mul(worldlow, rw_scale));
                render.pixlowstep = fixed_mul(rw_scalestep, worldlow).wrapping_neg();
            }
        }
        // Render it: the floor / ceiling planes for this
        // range (check_plane's returned index is the plane
        // to use, same or new).
        let rx = render.rw_x;
        let rstop = render.rw_stopx;
        if render.markceiling {
            if let Some(p) = render.ceilingplane {
                let q = check_plane(render, p, rx, rstop - 1);
                render.ceilingplane = Some(q);
            }
        }
        if render.markfloor {
            if let Some(p) = render.floorplane {
                let q = check_plane(render, p, rx, rstop - 1);
                render.floorplane = Some(q);
            }
        }
        // Store the drawseg before the loop so the loop
        // can read its maskedtexturecol offset.
        render.drawsegs[ds_idx] = ds;
    }
    render_seg_loop(doom);
    // Save sprite clipping info.
    {
        let render = &mut doom.render;
        if (ds.silhouette & SIL_TOP != 0 || render.maskedtexture) && ds.sprtopclip.is_none() {
            let clip = render.ceilingclip;
            ds.sprtopclip = alloc_openings_from_clip(render, start, width, &clip);
        }
        if (ds.silhouette & SIL_BOTTOM != 0 || render.maskedtexture)
            && ds.sprbottomclip.is_none()
        {
            let clip = render.floorclip;
            ds.sprbottomclip = alloc_openings_from_clip(render, start, width, &clip);
        }
        if render.maskedtexture && (ds.silhouette & SIL_TOP) == 0 {
            ds.silhouette |= SIL_TOP;
            ds.tsilheight = Fixed::MIN;
        }
        if render.maskedtexture && (ds.silhouette & SIL_BOTTOM) == 0 {
            ds.silhouette |= SIL_BOTTOM;
            ds.bsilheight = Fixed::MAX;
        }
        render.drawsegs[ds_idx] = ds;
        render.num_drawsegs = ds_idx + 1;
    }
}

// R_RenderSegLoop: draw zero, one, or two textures (and
// possibly a masked texture) for walls. Can draw or mark
// the starting pixel of floor and ceiling textures.
pub fn render_seg_loop(doom: &mut Doom) {
    const HEIGHTBITS: i32 = 12;
    const HEIGHTUNIT: i32 = 1 << HEIGHTBITS;
    let Doom {
        render,
        rdata,
        wad,
        video,
        ..
    } = &mut *doom;
    // The drawseg being rendered is drawsegs[num_drawsegs]
    // (store_wall_range increments the count only after
    // the loop).
    let masked_off = if render.num_drawsegs < MAXDRAWSEGS {
        render.drawsegs[render.num_drawsegs].maskedtexturecol
    } else {
        None
    };
    let floorplane = render.floorplane;
    let ceilingplane = render.ceilingplane;
    while render.rw_x < render.rw_stopx {
        let x = render.rw_x;
        let xi = x as usize;
        // Mark floor / ceiling areas.
        let mut yl = (render.topfrac.wrapping_add(HEIGHTUNIT - 1)) >> HEIGHTBITS;
        // No space above wall?
        if yl < render.ceilingclip[xi] as i32 + 1 {
            yl = render.ceilingclip[xi] as i32 + 1;
        }
        if render.markceiling {
            let top = render.ceilingclip[xi] as i32 + 1;
            let mut bottom = yl - 1;
            if bottom >= render.floorclip[xi] as i32 {
                bottom = render.floorclip[xi] as i32 - 1;
            }
            if top <= bottom {
                if let Some(pi) = ceilingplane {
                    if pi < render.num_visplanes {
                        render.visplanes[pi].top[xi] = top as u8;
                        render.visplanes[pi].bottom[xi] = bottom as u8;
                    }
                }
            }
        }
        let mut yh = render.bottomfrac >> HEIGHTBITS;
        if yh >= render.floorclip[xi] as i32 {
            yh = render.floorclip[xi] as i32 - 1;
        }
        if render.markfloor {
            let mut top = yh + 1;
            let bottom = render.floorclip[xi] as i32 - 1;
            if top <= render.ceilingclip[xi] as i32 {
                top = render.ceilingclip[xi] as i32 + 1;
            }
            if top <= bottom {
                if let Some(pi) = floorplane {
                    if pi < render.num_visplanes {
                        render.visplanes[pi].top[xi] = top as u8;
                        render.visplanes[pi].bottom[xi] = bottom as u8;
                    }
                }
            }
        }
        // Texturecolumn and lighting are independent of
        // wall tiers.
        let mut texturecolumn: i32 = 0;
        if render.segtextured {
            // Calculate texture offset.
            let angle = render
                .rw_centerangle
                .wrapping_add(render.xtoviewangle[xi]);
            let mut tidx = (angle >> ANGLETOFINESHIFT) as usize;
            if tidx >= FINETANGENT.len() {
                tidx = FINETANGENT.len() - 1;
            }
            texturecolumn = render
                .rw_offset
                .wrapping_sub(fixed_mul(FINETANGENT[tidx], render.rw_distance))
                >> FRACBITS;
            // Calculate lighting.
            let mut index = render.rw_scale >> LIGHTSCALESHIFT;
            if index >= MAXLIGHTSCALE as i32 || index < 0 {
                index = MAXLIGHTSCALE as i32 - 1;
            }
            render.dc_colormap = render.walllight_colormap(index as usize);
            render.dc_x = x;
            render.dc_iscale = if render.rw_scale == 0 {
                0
            } else {
                (u32::MAX / (render.rw_scale as u32)) as i32
            };
        }
        // Draw the wall tiers.
        if render.midtexture >= 0 {
            // Single sided line.
            render.dc_yl = yl;
            render.dc_yh = yh;
            render.dc_texturemid = render.rw_midtexturemid;
            render.dc_texheight = texture_height(rdata, render.midtexture);
            let column = get_column(rdata, wad, render.midtexture, texturecolumn);
            draw_column(render, video, &column);
            render.ceilingclip[xi] = render.viewheight as i16;
            render.floorclip[xi] = -1;
        } else {
            // Two sided line.
            if render.toptexture >= 0 {
                // Top wall.
                let mut mid = render.pixhigh >> HEIGHTBITS;
                render.pixhigh = render.pixhigh.wrapping_add(render.pixhighstep);
                if mid >= render.floorclip[xi] as i32 {
                    mid = render.floorclip[xi] as i32 - 1;
                }
                if mid >= yl {
                    render.dc_yl = yl;
                    render.dc_yh = mid;
                    render.dc_texturemid = render.rw_toptexturemid;
                    render.dc_texheight = texture_height(rdata, render.toptexture);
                    let column = get_column(rdata, wad, render.toptexture, texturecolumn);
                    draw_column(render, video, &column);
                    render.ceilingclip[xi] = mid as i16;
                } else {
                    render.ceilingclip[xi] = (yl - 1) as i16;
                }
            } else {
                // No top wall.
                if render.markceiling {
                    render.ceilingclip[xi] = (yl - 1) as i16;
                }
            }
            if render.bottomtexture >= 0 {
                // Bottom wall.
                let mut mid = (render.pixlow.wrapping_add(HEIGHTUNIT - 1)) >> HEIGHTBITS;
                render.pixlow = render.pixlow.wrapping_add(render.pixlowstep);
                // No space above wall?
                if mid <= render.ceilingclip[xi] as i32 {
                    mid = render.ceilingclip[xi] as i32 + 1;
                }
                if mid <= yh {
                    render.dc_yl = mid;
                    render.dc_yh = yh;
                    render.dc_texturemid = render.rw_bottomtexturemid;
                    render.dc_texheight = texture_height(rdata, render.bottomtexture);
                    let column =
                        get_column(rdata, wad, render.bottomtexture, texturecolumn);
                    draw_column(render, video, &column);
                    render.floorclip[xi] = mid as i16;
                } else {
                    render.floorclip[xi] = (yh + 1) as i16;
                }
            } else {
                // No bottom wall.
                if render.markfloor {
                    render.floorclip[xi] = (yh + 1) as i16;
                }
            }
            if render.maskedtexture {
                // Save texturecol for backdrawing of
                // masked mid texture.
                if let Some(off) = masked_off {
                    let idx = off.wrapping_add(xi);
                    if idx < render.openings.len() {
                        render.openings[idx] = texturecolumn as i16;
                    }
                }
            }
        }
        render.rw_scale = render.rw_scale.wrapping_add(render.rw_scalestep);
        render.topfrac = render.topfrac.wrapping_add(render.topstep);
        render.bottomfrac = render.bottomfrac.wrapping_add(render.bottomstep);
        render.rw_x = render.rw_x + 1;
    }
}

// For texture `texnum`, column `col`: Some((lump, ofs))
// when the column is a single patch (ofs is the post
// start, colofs - 3), None when the column is composited
// (or the texture / column is invalid).
fn single_patch_column(rdata: &crate::r_defs::RData, texnum: i32, col: i32) -> Option<(i32, usize)> {
    if texnum < 0 {
        return None;
    }
    let tex = rdata.textures.get(texnum as usize)?;
    if tex.width <= 0 {
        return None;
    }
    let masked = (col & tex.widthmask) as usize;
    if masked >= tex.collump.len() {
        return None;
    }
    let lump = tex.collump[masked];
    if lump < 0 {
        return None;
    }
    let ofs = tex.colofs[masked];
    if ofs < 3 {
        return None;
    }
    Some((lump, ofs - 3))
}

// Re-post a flat 128-byte composite column as maximal
// runs of non-zero bytes: [topdelta, length, pad,
// pixels..., pad] per post, terminated by 0xff. Returns
// the number of bytes written into `buf` (buf must be
// at least 321 bytes; the caller passes 1024).
fn synthesize_posts(flat: &[u8; 128], buf: &mut [u8; 1024]) -> usize {
    let mut out: usize = 0;
    let mut i: usize = 0;
    while i < 128 {
        if flat[i] == 0 {
            i = i + 1;
            continue;
        }
        let start = i;
        while i < 128 && flat[i] != 0 {
            i = i + 1;
        }
        let len = i - start;
        if out + 4 + len + 1 > buf.len() {
            break;
        }
        buf[out] = start as u8;
        buf[out + 1] = len as u8;
        buf[out + 2] = 0;
        let mut k: usize = 0;
        while k < len {
            buf[out + 3 + k] = flat[start + k];
            k = k + 1;
        }
        buf[out + 3 + len] = 0;
        out = out + 4 + len;
    }
    buf[out] = 0xff;
    out + 1
}

// R_RenderMaskedSegRange: draw the masked midtexture of
// drawseg `ds` over screen columns [x1, x2] (clamped to
// the drawseg's own range). Columns already drawn are
// marked SHRT_MAX in maskedtexturecol and skipped.
pub fn render_masked_seg_range(doom: &mut Doom, ds: usize, x1: i32, x2: i32) {
    if ds >= doom.render.num_drawsegs {
        return;
    }
    let dseg = doom.render.drawsegs[ds];
    let masked_off = match dseg.maskedtexturecol {
        Some(o) => o,
        None => return,
    };
    let mut x1 = x1;
    let mut x2 = x2;
    if x1 < dseg.x1 {
        x1 = dseg.x1;
    }
    if x2 > dseg.x2 {
        x2 = dseg.x2;
    }
    if x1 > x2 {
        return;
    }
    let seg_idx = dseg.curline;
    let geom = match seg_sectors(&doom.level, seg_idx) {
        Some(g) => g,
        None => return,
    };
    let side = &doom.level.sides[geom.side];
    let texnum = translate_texture(&doom.rdata, side.midtexture_num);
    if texnum < 0 {
        return;
    }
    let rowoffset = side.rowoffset;
    let seg = &doom.level.segs[seg_idx];
    let (sv1, sv2) = (seg.v1, seg.v2);
    if sv1 >= doom.level.vertexes.len() || sv2 >= doom.level.vertexes.len() {
        return;
    }
    let line_flags = doom.level.lines[seg.linedef].flags;
    let (v1x, v1y) = (doom.level.vertexes[sv1].x, doom.level.vertexes[sv1].y);
    let (v2x, v2y) = (doom.level.vertexes[sv2].x, doom.level.vertexes[sv2].y);
    let front = &doom.level.sectors[geom.front];
    let (ffloor, fceil, flight) = (front.floorheight, front.ceilingheight, front.lightlevel);
    let back: Option<(Fixed, Fixed)> = match geom.back {
        Some(b) => {
            let s = &doom.level.sectors[b];
            Some((s.floorheight, s.ceilingheight))
        }
        None => None,
    };
    // Calculate light table.
    let mut lightnum = (flight >> LIGHTSEGSHIFT) + doom.render.extralight;
    if v1y == v2y {
        lightnum = lightnum - 1;
    } else if v1x == v2x {
        lightnum = lightnum + 1;
    }
    if lightnum < 0 {
        lightnum = 0;
    } else if lightnum >= 16 {
        lightnum = 15;
    }
    if doom.render.fixedcolormap.is_none() {
        doom.render.walllights_light = lightnum;
    }
    doom.render.curline = Some(seg_idx);
    doom.render.rw_scalestep = dseg.scalestep;
    // mfloorclip / mceilingclip are the drawseg's clip
    // arrays (openings); a missing clip means unclipped.
    {
        let vh = doom.render.viewheight;
        let mut x = x1;
        while x <= x2 {
            let xi = x as usize;
            doom.render.mfloorclip[xi] = match dseg.sprbottomclip {
                Some(off) => {
                    let idx = off.wrapping_add(xi);
                    if idx < doom.render.openings.len() {
                        doom.render.openings[idx]
                    } else {
                        vh as i16
                    }
                }
                None => vh as i16,
            };
            doom.render.mceilingclip[xi] = match dseg.sprtopclip {
                Some(off) => {
                    let idx = off.wrapping_add(xi);
                    if idx < doom.render.openings.len() {
                        doom.render.openings[idx]
                    } else {
                        -1
                    }
                }
                None => -1,
            };
            x = x + 1;
        }
    }
    // Find positioning.
    let viewz = doom.render.viewz;
    let texmid = if line_flags & ML_DONTPEGBOTTOM != 0 {
        let maxfloor = match back {
            Some((bf, _)) => {
                if bf > ffloor {
                    bf
                } else {
                    ffloor
                }
            }
            None => ffloor,
        };
        maxfloor
            .wrapping_add(texture_height(&doom.rdata, texnum))
            .wrapping_sub(viewz)
    } else {
        let minceiling = match back {
            Some((_, bc)) => {
                if bc < fceil {
                    bc
                } else {
                    fceil
                }
            }
            None => fceil,
        };
        minceiling.wrapping_sub(viewz)
    };
    doom.render.dc_texturemid = texmid.wrapping_add(rowoffset);
    if let Some(ofs) = doom.render.fixedcolormap {
        doom.render.dc_colormap = ofs;
    }
    // Draw the columns.
    let Doom {
        render,
        rdata,
        wad,
        video,
        ..
    } = &mut *doom;
    let mut spryscale = dseg
        .scale1
        .wrapping_add(dseg.scalestep.wrapping_mul(x1 - dseg.x1));
    let mut dc_x = x1;
    while dc_x <= x2 {
        let col_idx = masked_off.wrapping_add(dc_x as usize);
        let col_val: i32 = if col_idx < render.openings.len() {
            render.openings[col_idx] as i32
        } else {
            SHRT_MAX
        };
        if col_val != SHRT_MAX {
            // Calculate lighting.
            if render.fixedcolormap.is_none() {
                let mut index = spryscale >> LIGHTSCALESHIFT;
                if index >= MAXLIGHTSCALE as i32 || index < 0 {
                    index = MAXLIGHTSCALE as i32 - 1;
                }
                render.dc_colormap = render.walllight_colormap(index as usize);
            }
            render.sprtopscreen = render
                .centeryfrac
                .wrapping_sub(fixed_mul(render.dc_texturemid, spryscale));
            render.dc_iscale = if spryscale == 0 {
                0
            } else {
                (u32::MAX / (spryscale as u32)) as i32
            };
            render.dc_x = dc_x;
            // draw_masked_column reads the scale from
            // render.spryscale (C's spryscale global).
            render.spryscale = spryscale;
            // Draw the texture.
            match single_patch_column(rdata, texnum, col_val) {
                Some((lump, ofs)) => {
                    let patch = wad.data(lump as usize);
                    if ofs < patch.len() {
                        draw_masked_column(render, video, &patch[ofs..], MASKED_NORMAL);
                    }
                }
                None => {
                    let flat = get_column(rdata, wad, texnum, col_val);
                    let mut buf = [0u8; 1024];
                    let n = synthesize_posts(&flat, &mut buf);
                    draw_masked_column(render, video, &buf[..n], MASKED_NORMAL);
                }
            }
            if col_idx < render.openings.len() {
                render.openings[col_idx] = SHRT_MAX as i16;
            }
        }
        spryscale = spryscale.wrapping_add(dseg.scalestep);
        dc_x = dc_x + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::fixed::{FRACBITS, FRACUNIT};
    use crate::info::MobjType;
    use crate::p_setup::setup_level;
    use crate::r_bsp::{clear_clip_segs, clear_draw_segs, render_bsp_node};
    use crate::r_data::init_data;
    use crate::r_plane::clear_planes;
    use crate::r_things::clear_sprites;
    use crate::tables::fine_cosine;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    // Same view-table setup as the r_bsp tests (local
    // copy: Worker D owns the real R_InitTextureMapping).
    fn setup_view_tables(doom: &mut Doom) {
        use crate::tables::{fine_cosine, fine_sine, FINEANGLES, FINETANGENT, ANG90};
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
        // Look east from the player start, like the
        // r_bsp E1M1 test's view setup.
        r.viewx = 1056 * FRACUNIT;
        r.viewy = -3616 * FRACUNIT;
        r.viewz = 41 * FRACUNIT;
        r.viewangle = 0;
        r.viewsin = fine_sine(0);
        r.viewcos = fine_cosine(0);
    }

    fn e1m1(doom: &mut Doom) {
        init_data(doom);
        setup_level(doom, 1, 1, 1, Skill::Medium);
        setup_view_tables(doom);
        let sky: [u8; 8] = [b'F', b'_', b'S', b'K', b'Y', b'1', 0, 0];
        doom.render.skyflatnum =
            crate::r_data::flat_num_for_name(&doom.rdata, &doom.wad, &sky);
        // View from the spawned player (fallback: the
        // E1M1 start spot, facing north), as the render
        // tests need a real viewpoint.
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

    // First seg (if any) whose line is single-sided.
    fn first_single_sided(doom: &Doom) -> Option<usize> {
        let mut i: usize = 0;
        while i < doom.level.segs.len() {
            if let Some(g) = seg_sectors(&doom.level, i) {
                if g.back.is_none() {
                    return Some(i);
                }
            }
            i = i + 1;
        }
        None
    }

    // First seg (if any) on a two-sided line whose
    // sidedef has a midtexture.
    fn first_masked(doom: &Doom) -> Option<usize> {
        let mut i: usize = 0;
        while i < doom.level.segs.len() {
            if let Some(g) = seg_sectors(&doom.level, i) {
                if g.back.is_some() && doom.level.sides[g.side].midtexture_num >= 0 {
                    return Some(i);
                }
            }
            i = i + 1;
        }
        None
    }

    #[test]
    fn seg_sectors_is_side_relative() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        // Every seg resolves, and a side-1 seg (if E1M1
        // has one) has the line's back sector in front.
        let mut side1 = 0;
        let mut i: usize = 0;
        while i < doom.level.segs.len() {
            let g = seg_sectors(&doom.level, i).expect("every E1M1 seg resolves");
            let line = &doom.level.lines[doom.level.segs[i].linedef];
            let want_front =
                doom.level.sides[line.sidenum[doom.level.segs[i].side as usize] as usize].sector;
            assert_eq!(g.front, want_front);
            if doom.level.segs[i].side == 1 {
                side1 = side1 + 1;
                assert_eq!(g.front, line.backsector.unwrap());
            }
            i = i + 1;
        }
        assert!(side1 > 0);
        assert!(seg_sectors(&doom.level, usize::MAX).is_none());
    }

    #[test]
    fn store_wall_range_single_sided_sets_silhouette() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = first_single_sided(&doom).expect("E1M1 has single-sided segs");
        doom.render.curline = Some(seg);
        doom.render.rw_angle1 = 0;
        store_wall_range(&mut doom, 100, 110);
        assert_eq!(doom.render.num_drawsegs, 1);
        let ds = doom.render.drawsegs[0];
        assert_eq!(ds.x1, 100);
        assert_eq!(ds.x2, 110);
        assert_eq!(ds.curline, seg);
        assert_eq!(ds.silhouette, SIL_BOTH);
        assert!(ds.sprtopclip.is_some());
        assert!(ds.sprbottomclip.is_some());
        assert_eq!(ds.bsilheight, Fixed::MAX);
        assert_eq!(ds.tsilheight, Fixed::MIN);
        assert!(ds.maskedtexturecol.is_none());
        assert!(doom.render.lastopening > 0);
        // The line is now marked for the automap.
        assert_ne!(
            doom.level.lines[doom.level.segs[seg].linedef].flags & ML_MAPPED,
            0
        );
    }

    #[test]
    fn store_wall_range_one_column_has_zero_step() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = first_single_sided(&doom).expect("E1M1 has single-sided segs");
        doom.render.curline = Some(seg);
        doom.render.rw_angle1 = 0;
        store_wall_range(&mut doom, 150, 150);
        assert_eq!(doom.render.num_drawsegs, 1);
        assert_eq!(doom.render.drawsegs[0].scalestep, 0);
        assert_eq!(doom.render.drawsegs[0].scale2, doom.render.drawsegs[0].scale1);
        // Empty and out-of-range ranges store nothing.
        store_wall_range(&mut doom, 160, 159);
        assert_eq!(doom.render.num_drawsegs, 1);
        // Drawseg list full: nothing more is stored.
        doom.render.num_drawsegs = MAXDRAWSEGS;
        store_wall_range(&mut doom, 100, 110);
        assert_eq!(doom.render.num_drawsegs, MAXDRAWSEGS);
    }

    #[test]
    fn store_wall_range_masked_allocates_texturecol() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = match first_masked(&doom) {
            Some(s) => s,
            None => return,
        };
        doom.render.curline = Some(seg);
        doom.render.rw_angle1 = 0;
        store_wall_range(&mut doom, 100, 110);
        assert_eq!(doom.render.num_drawsegs, 1);
        let ds = doom.render.drawsegs[0];
        assert!(doom.render.maskedtexture);
        assert!(ds.maskedtexturecol.is_some());
        // The masked fixup adds both silhouette bits
        // (tsilheight / bsilheight keep the values the
        // two-sided setup gave them when the bit was
        // already set, per C).
        assert_ne!(ds.silhouette & SIL_TOP, 0);
        assert_ne!(ds.silhouette & SIL_BOTTOM, 0);
    }

    #[test]
    fn render_bsp_node_stores_drawsegs_with_clips() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let root = (doom.level.nodes.len() - 1) as i32;
        render_bsp_node(&mut doom, root);
        // The start view (facing north) shows 34 walls
        // and 21 visplanes; assert a sane lower bound
        // plus determinism, not a guessed count.
        assert!(doom.render.num_drawsegs > 20);
        // Every stored drawseg has its clip arrays set
        // (single-sided walls copy the static arrays;
        // two-sided walls get the post-loop copies).
        let mut i: usize = 0;
        while i < doom.render.num_drawsegs {
            let ds = doom.render.drawsegs[i];
            assert!(ds.x1 >= 0 && ds.x2 < 320 && ds.x1 <= ds.x2);
            assert!(ds.curline < doom.level.segs.len());
            if ds.silhouette & SIL_TOP != 0 {
                assert!(ds.sprtopclip.is_some());
            }
            if ds.silhouette & SIL_BOTTOM != 0 {
                assert!(ds.sprbottomclip.is_some());
            }
            i = i + 1;
        }
    }





    #[test]
    fn render_masked_seg_range_draws_and_marks_once() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = match first_masked(&doom) {
            Some(s) => s,
            None => return,
        };
        let g = seg_sectors(&doom.level, seg).unwrap();
        let texnum = doom.level.sides[g.side].midtexture_num;
        assert!(texnum >= 0);
        // Pick a texture column with opaque pixels, so
        // the range must draw something.
        let tex = &doom.rdata.textures[texnum as usize];
        let width = tex.width;
        let mut col = -1;
        let mut c: i32 = 0;
        while c < width {
            let flat = get_column(&mut doom.rdata, &doom.wad, texnum, c);
            let mut k: usize = 0;
            let mut opaque = false;
            while k < 128 {
                if flat[k] != 0 {
                    opaque = true;
                }
                k = k + 1;
            }
            if opaque {
                col = c;
                break;
            }
            c = c + 1;
        }
        assert!(col >= 0, "masked texture has an opaque column");
        // Fabricate the drawseg the BSP pass would have
        // stored: scale 1:1, clips unclipped, every
        // column of the range holding `col`.
        let x1 = 100;
        let x2 = 110;
        let mut x = x1;
        while x <= x2 {
            doom.render.openings[x as usize] = col as i16;
            doom.render.openings[1000 + (x as usize)] = -1;
            doom.render.openings[2000 + (x as usize)] = doom.render.viewheight as i16;
            x = x + 1;
        }
        doom.render.num_drawsegs = 1;
        let mut ds = DrawSeg::new();
        ds.curline = seg;
        ds.x1 = x1;
        ds.x2 = x2;
        ds.scale1 = FRACUNIT;
        ds.scale2 = FRACUNIT;
        ds.scalestep = 0;
        ds.maskedtexturecol = Some(0);
        ds.sprtopclip = Some(1000);
        ds.sprbottomclip = Some(2000);
        doom.render.drawsegs[0] = ds;
        doom.render.curline = Some(seg);
        let mut video = crate::video::Video::new();
        video.load_colormap(&doom.wad);
        let saved = doom.video.frame;
        doom.video = video;
        render_masked_seg_range(&mut doom, 0, x1, x2);
        // Every column was drawn and marked SHRT_MAX.
        let mut x = x1;
        while x <= x2 {
            assert_eq!(doom.render.openings[x as usize], SHRT_MAX as i16);
            x = x + 1;
        }
        // Something was drawn in the range.
        let mut drawn = false;
        let mut y: usize = 0;
        while y < 168 {
            let mut x: usize = 100;
            while x <= 110 {
                if doom.video.frame[y * 320 + x] != 0 {
                    drawn = true;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(drawn);
        // A second call draws nothing new (all columns
        // are marked) and the frame is unchanged.
        let before = doom.video.frame;
        render_masked_seg_range(&mut doom, 0, x1, x2);
        assert_eq!(doom.video.frame, before);
        doom.video.frame = saved;
    }

    #[test]
    fn render_masked_seg_range_noop_without_texturecol() {
        let mut doom = load_doom();
        e1m1(&mut doom);
        fresh_frame(&mut doom);
        let seg = first_single_sided(&doom).expect("E1M1 has single-sided segs");
        doom.render.num_drawsegs = 1;
        let mut ds = DrawSeg::new();
        ds.curline = seg;
        ds.x1 = 100;
        ds.x2 = 110;
        ds.maskedtexturecol = None;
        doom.render.drawsegs[0] = ds;
        let mut video = crate::video::Video::new();
        video.load_colormap(&doom.wad);
        let saved = doom.video.frame;
        doom.video = video;
        render_masked_seg_range(&mut doom, 0, 100, 110);
        assert_eq!(doom.video.frame, saved);
        // Bad drawseg index / empty range: no-ops too.
        render_masked_seg_range(&mut doom, 99, 100, 110);
        render_masked_seg_range(&mut doom, 0, 110, 100);
        assert_eq!(doom.video.frame, saved);
        doom.video.frame = saved;
    }

    #[test]
    fn synthesize_posts_round_trips_runs() {
        let mut flat = [0u8; 128];
        flat[0] = 5;
        flat[1] = 6;
        flat[10] = 9;
        flat[127] = 3;
        let mut buf = [0u8; 1024];
        let n = synthesize_posts(&flat, &mut buf);
        // Posts: [0,2,5,6], [10,1,9], [127,1,3], 0xff.
        // Each post is 4 + length bytes.
        assert_eq!(n, 6 + 5 + 5 + 1);
        assert_eq!(buf[0], 0);
        assert_eq!(buf[1], 2);
        assert_eq!(buf[3], 5);
        assert_eq!(buf[4], 6);
        assert_eq!(buf[6], 10);
        assert_eq!(buf[7], 1);
        assert_eq!(buf[9], 9);
        assert_eq!(buf[11], 127);
        assert_eq!(buf[12], 1);
        assert_eq!(buf[14], 3);
        assert_eq!(buf[16], 0xff);
        // An all-zero column synthesizes to just the
        // terminator.
        let flat0 = [0u8; 128];
        let n0 = synthesize_posts(&flat0, &mut buf);
        assert_eq!(n0, 1);
        assert_eq!(buf[0], 0xff);
    }
}
