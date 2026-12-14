// Sprites and masked drawing (r_things.c).
//
// Contract (fixed so the other renderer modules can call it):
// - `init_sprites(doom)`: R_InitSprites — build
//   rdata.sprites (per-sprite animation frames) and the
//   spritewidth / spriteoffset / spritetopoffset tables from
//   the WAD. Called once at startup.
// - `clear_sprites(render)`: reset the vissprite list
//   (R_ClearSprites).
// - `add_sprites(doom, sec)`: R_AddSprites — project every
//   thing in sector `sec` (R_ProjectSprite).
// - `add_psprites(doom)`: R_AddPSprites — project the
//   player's weapon sprite.
// - `project_sprite(doom, mobj)`: R_ProjectSprite — project
//   mobj index `mobj` (an index into Level.mobjs) into a
//   vissprite, if it is on screen. Returns the vissprite
//   index, or None.
// - `sort_vis_sprites(render)`: R_SortVisSprites — link the
//   vissprites into the sorted (back-to-front) list headed
//   by render.sorted_head.
// - `draw_masked(doom)`: R_DrawMasked — draw the sorted
//   vissprites (back to front) and the player sprites
//   (R_DrawPlayerSprites, when viewangleoffset == 0, which
//   is always in single player).
// - `draw_player_sprites(doom)`: R_DrawPlayerSprites —
//   draw the weapon sprite via r_draw::draw_column.
// - `draw_masked_column(render, video, column, mode)`:
//   R_DrawMaskedColumn — draw one masked (window /
//   midtexture) column. `mode` selects the column drawer:
//   MASKED_NORMAL (r_draw::draw_sprite_column),
//   MASKED_FUZZ (the shadow / spectre column) or
//   MASKED_TRANSLATED (the player-colour column). It is
//   called from r_segs (masked midtextures, normal mode)
//   and from draw_vis_sprite here.
//
// Notes on the C source (r_things.c), for the next workers:
// - The shadow (MF_SHADOW) colormap is NULL in C. The
//   guest has no null colormap offset, so a vissprite
//   whose colormap is SHADOW_COLORMAP (usize::MAX) is a
//   shadow sprite and is drawn with the fuzz column.
//   Every other colormap is a real offset into
//   Video.colormap (0 = full bright, table 0).
// - The sprite lump stored in SpriteFrame / VisSprite is
//   the RELATIVE lump (lump - firstspritelump), as in C;
//   the WAD lump is patch + firstspritelump. The
//   spritewidth / spriteoffset / spritetopoffset tables
//   (filled by r_data::init_data) are indexed by the same
//   relative lump.
// - R_SortVisSprites in C is a selection sort that pulls
//   the smallest scale out of an unsorted ring first; the
//   guest uses an insertion sort into the sorted list,
//   which yields the same order (ascending scale, i.e.
//   back to front) with the same stability for equal
//   scales. There is no dummy head sprite: an empty list
//   is sorted_head == -1.
// - Upstream declares R_AddPSprites in r_things.h but
//   never defines it (this upstream copy has no such
//   function body anywhere); psprites are drawn directly
//   by R_DrawPlayerSprites, not added to the vissprite
//   list. The guest's add_psprites therefore does the
//   one piece of per-frame psprite setup that exists in
//   C — selecting the sprite light row from the view
//   player's sector — and draw_player_sprites does the
//   drawing. Do not add psprites to the vissprite list:
//   they must be drawn last, on top, unclipped by walls.
// - R_DrawMasked also renders remaining masked mid
//   textures (R_RenderMaskedSegRange, r_segs.c), wired in
//   by the Phase 4 integration worker: draw_sprite's seg
//   loop draws a masked seg in front of a sprite before
//   skipping it, and draw_masked sweeps the drawsegs back
//   to front after the sprites (columns already drawn are
//   SHRT_MAX-marked and skipped).
// - R_PointOnSegSide (r_main.c) is reimplemented here
//   as point_on_seg_side, from the seg's vertexes; it is
//   only used by the sprite/wall clipping test.
// - Light rows: add_sprites sets spritelights_light from
//   the sector lightlevel (LIGHTSEGSHIFT 4, clamped
//   0..15); project_sprite then picks the colormap from
//   spritelight_colormap(scale >> LIGHTSCALESHIFT), or
//   full bright when the frame has FF_FULLBRIGHT.

use crate::doom::Doom;
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::info::{PowerType, StateNum, NUMPSPRITES, NUMSPRITES, SPRNAMES, STATES};
use crate::p_mapdata::Level;
use crate::p_mobj::{MF_SHADOW, MF_TRANSLATION, MF_TRANSSHIFT};
use crate::p_pspr::{FF_FRAMEMASK, FF_FULLBRIGHT};
use crate::r_defs::{
    SpriteDef, SpriteFrame, VisSprite, LIGHTSCALESHIFT, MAXLIGHTSCALE, MAXVISSPRITES, SIL_BOTTOM,
    SIL_TOP,
};
use crate::r_draw::{draw_fuzz_column, draw_sprite_column, draw_translated_column};
use crate::r_main::Render;
use crate::r_segs::render_masked_seg_range;
use crate::tables::{slope_div, Angle, ANG45, ANG90, TANTOANGLE};
use crate::video::Video;
use crate::wad::Wad;

// Masked-column drawer modes for draw_masked_column.
pub const MASKED_NORMAL: u8 = 0;
pub const MASKED_FUZZ: u8 = 1;
pub const MASKED_TRANSLATED: u8 = 2;

// The colormap value for a shadow (MF_SHADOW) sprite:
// C stores a NULL colormap, which the guest represents
// with this sentinel (see the header note).
pub const SHADOW_COLORMAP: usize = usize::MAX;

// r_things.c: MINZ (a thing closer than this is behind
// the view plane) and the psprite base Y centre.
const MINZ: Fixed = 4 * FRACUNIT;
const BASEYCENTER: Fixed = 100 * FRACUNIT;
// r_main.h: lightlevel -> light row shift.
const LIGHTSEGSHIFT: i32 = 4;
// r_things.c: sprtemp holds at most 29 frames ('A'..).
const MAXSPRITEFRAMES: i32 = 29;

fn read_u16(data: &[u8], off: usize) -> u16 {
    if off + 2 > data.len() {
        return 0;
    }
    (data[off] as u16) | ((data[off + 1] as u16) << 8)
}

fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    if off + 4 > data.len() {
        return None;
    }
    Some(
        (data[off] as u32)
            | ((data[off + 1] as u32) << 8)
            | ((data[off + 2] as u32) << 16)
            | ((data[off + 3] as u32) << 24),
    )
}

// R_PointToAngle (r_main.c): the angle from the current
// view position (viewx, viewy) to (x, y), via the octant
// table lookup on the slope. Pure: the view position is
// passed in, never read from globals.
fn point_to_angle(viewx: Fixed, viewy: Fixed, x: Fixed, y: Fixed) -> Angle {
    let mut x = x.wrapping_sub(viewx);
    let mut y = y.wrapping_sub(viewy);
    if x == 0 && y == 0 {
        return 0;
    }
    if x >= 0 {
        if y >= 0 {
            if x > y {
                TANTOANGLE[slope_div(y as u32, x as u32) as usize]
            } else {
                ANG90
                    .wrapping_sub(1)
                    .wrapping_sub(TANTOANGLE[slope_div(x as u32, y as u32) as usize])
            }
        } else {
            y = y.wrapping_neg();
            if x > y {
                0u32.wrapping_sub(TANTOANGLE[slope_div(y as u32, x as u32) as usize])
            } else {
                ANG90
                    .wrapping_mul(3)
                    .wrapping_add(TANTOANGLE[slope_div(x as u32, y as u32) as usize])
            }
        }
    } else {
        x = x.wrapping_neg();
        if y >= 0 {
            if x > y {
                ANG90
                    .wrapping_mul(2)
                    .wrapping_sub(1)
                    .wrapping_sub(TANTOANGLE[slope_div(y as u32, x as u32) as usize])
            } else {
                ANG90.wrapping_add(TANTOANGLE[slope_div(x as u32, y as u32) as usize])
            }
        } else {
            y = y.wrapping_neg();
            if x > y {
                ANG90
                    .wrapping_mul(2)
                    .wrapping_add(TANTOANGLE[slope_div(y as u32, x as u32) as usize])
            } else {
                ANG90
                    .wrapping_mul(3)
                    .wrapping_sub(1)
                    .wrapping_sub(TANTOANGLE[slope_div(x as u32, y as u32) as usize])
            }
        }
    }
}

// R_PointOnSegSide (r_main.c): 0 when (x, y) is on the
// front side of seg `seg_idx`, 1 on the back side. The
// seg's endpoints come from the level vertexes.
fn point_on_seg_side(level: &Level, seg_idx: usize, x: Fixed, y: Fixed) -> i32 {
    if seg_idx >= level.segs.len() {
        return 0;
    }
    let seg = &level.segs[seg_idx];
    if seg.v1 >= level.vertexes.len() || seg.v2 >= level.vertexes.len() {
        return 0;
    }
    let lx = level.vertexes[seg.v1].x;
    let ly = level.vertexes[seg.v1].y;
    let ldx = level.vertexes[seg.v2].x - lx;
    let ldy = level.vertexes[seg.v2].y - ly;
    if ldx == 0 {
        if x <= lx {
            if ldy > 0 {
                return 1;
            }
            return 0;
        }
        if ldy < 0 {
            return 1;
        }
        return 0;
    }
    if ldy == 0 {
        if y <= ly {
            if ldx < 0 {
                return 1;
            }
            return 0;
        }
        if ldx > 0 {
            return 1;
        }
        return 0;
    }
    let dx = x - lx;
    let dy = y - ly;
    if ((ldy ^ ldx ^ dx ^ dy) as u32 & 0x8000_0000) != 0 {
        if ((ldy ^ dx) as u32 & 0x8000_0000) != 0 {
            return 1;
        }
        return 0;
    }
    let left = fixed_mul(ldy >> FRACBITS, dx);
    let right = fixed_mul(dy, ldx >> FRACBITS);
    if right < left {
        0
    } else {
        1
    }
}

// ---- sprite definitions (R_InitSprites / R_InitSpriteDefs) ----

// One R_InstallSpriteLump step: record lump `lump_idx`
// (relative to firstspritelump) for `frame` / `rotation`
// (rotation 0 = all rotations). Inconsistent lumps — a
// rot=0 lump on a frame that already has rotations, a
// rotation on a frame that already has a rot=0 lump, or
// a second lump for the same rotation — are skipped
// instead of aborting as C does.
fn install_sprite_lump(
    rotate: &mut [i32; 29],
    lump: &mut [[i32; 8]; 29],
    flip: &mut [[bool; 8]; 29],
    maxframe: &mut i32,
    lump_idx: i32,
    frame: i32,
    rotation: i32,
    flipped: bool,
) {
    if frame < 0 || frame >= MAXSPRITEFRAMES || rotation < 0 || rotation > 8 {
        return;
    }
    if frame > *maxframe {
        *maxframe = frame;
    }
    let f = frame as usize;
    if rotation == 0 {
        if rotate[f] != -1 {
            return;
        }
        rotate[f] = 0;
        let mut r: usize = 0;
        while r < 8 {
            lump[f][r] = lump_idx;
            flip[f][r] = flipped;
            r = r + 1;
        }
        return;
    }
    if rotate[f] == 0 {
        return;
    }
    rotate[f] = 1;
    let r = (rotation - 1) as usize;
    if lump[f][r] != -1 {
        return;
    }
    lump[f][r] = lump_idx;
    flip[f][r] = flipped;
}

// The first four bytes of a lump name match a sprite
// name (both uppercase in the WAD directory).
fn lump_name_matches(lump: [u8; 8], name: &str) -> bool {
    let b = name.as_bytes();
    if b.len() < 4 {
        return false;
    }
    lump[0] == b[0] && lump[1] == b[1] && lump[2] == b[2] && lump[3] == b[3]
}

// R_InitSprites: fill negonearray (and screenheightarray
// when the view height is already set — the C code sets
// it in R_ExecuteSetViewSize, which runs before the
// first frame; init_sprites mirrors it when it can) and
// build rdata.sprites from the SPRNAMES list (info.c
// sprnames) by scanning the sprite lumps. A sprite with
// no lumps gets numframes 0; a frame with no lumps keeps
// lump -1 entries, which project_sprite treats as
// invisible.
pub fn init_sprites(doom: &mut Doom) {
    let vh = doom.render.viewheight;
    let mut i: usize = 0;
    while i < 320 {
        doom.render.negonearray[i] = -1;
        if vh > 0 {
            doom.render.screenheightarray[i] = vh;
        }
        i = i + 1;
    }
    let first = doom.rdata.firstspritelump;
    let last = doom.rdata.lastspritelump;
    let mut defs: Vec<SpriteDef> = Vec::new();
    let mut s: usize = 0;
    while s < NUMSPRITES {
        let name = SPRNAMES[s];
        let mut rotate: [i32; 29] = [-1; 29];
        let mut lump: [[i32; 8]; 29] = [[-1; 8]; 29];
        let mut flip: [[bool; 8]; 29] = [[false; 8]; 29];
        let mut maxframe: i32 = -1;
        let mut l = first;
        while l <= last {
            if l >= 0 {
                if let Some(wl) = doom.wad.lumps.get(l as usize) {
                    let n = wl.name;
                    if lump_name_matches(n, name) {
                        let frame = (n[4] as i32) - ('A' as i32);
                        let rotation = (n[5] as i32) - ('0' as i32);
                        install_sprite_lump(
                            &mut rotate,
                            &mut lump,
                            &mut flip,
                            &mut maxframe,
                            l - first,
                            frame,
                            rotation,
                            false,
                        );
                        if n[6] != 0 {
                            let frame2 = (n[6] as i32) - ('A' as i32);
                            let rot2 = (n[7] as i32) - ('0' as i32);
                            install_sprite_lump(
                                &mut rotate,
                                &mut lump,
                                &mut flip,
                                &mut maxframe,
                                l - first,
                                frame2,
                                rot2,
                                true,
                            );
                        }
                    }
                }
            }
            l = l + 1;
        }
        let mut def = SpriteDef::new();
        if maxframe >= 0 {
            let numframes = maxframe + 1;
            def.numframes = numframes;
            let mut f: i32 = 0;
            while f < numframes {
                let mut sf = SpriteFrame::new();
                if rotate[f as usize] == 1 {
                    sf.rotate = true;
                }
                let mut r: usize = 0;
                while r < 8 {
                    sf.lump[r] = lump[f as usize][r];
                    sf.flip[r] = flip[f as usize][r];
                    r = r + 1;
                }
                def.frames.push(sf);
                f = f + 1;
            }
        }
        defs.push(def);
        s = s + 1;
    }
    doom.rdata.numsprites = NUMSPRITES as i32;
    doom.rdata.sprites = defs;
}

// ---- per-frame sprite handling ----

// R_ClearSprites: empty the vissprite list and the
// sorted list.
pub fn clear_sprites(render: &mut Render) {
    render.num_vissprites = 0;
    render.sorted_head = -1;
}

// R_ProjectSprite: project mobj index `mobj` into a
// vissprite, or return None when it is behind the view
// plane, too far off to the side, off screen, has no
// sprite lump, or the vissprite list is full.
pub fn project_sprite(doom: &mut Doom, mobj: usize) -> Option<usize> {
    if mobj >= doom.level.mobjs.len() {
        return None;
    }
    let thing_x = doom.level.mobjs[mobj].x;
    let thing_y = doom.level.mobjs[mobj].y;
    let thing_z = doom.level.mobjs[mobj].z;
    let thing_angle = doom.level.mobjs[mobj].angle;
    let thing_sprite = doom.level.mobjs[mobj].sprite;
    let thing_frame = doom.level.mobjs[mobj].frame;
    let thing_flags = doom.level.mobjs[mobj].flags;
    let viewx = doom.render.viewx;
    let viewy = doom.render.viewy;

    // Transform the origin point.
    let tr_x = thing_x.wrapping_sub(viewx);
    let tr_y = thing_y.wrapping_sub(viewy);
    let gxt = fixed_mul(tr_x, doom.render.viewcos);
    let gyt = fixed_mul(tr_y, doom.render.viewsin).wrapping_neg();
    let tz = gxt.wrapping_sub(gyt);
    if tz < MINZ {
        return None;
    }
    let xscale = fixed_div(doom.render.projection, tz);
    let gxt2 = fixed_mul(tr_x, doom.render.viewsin).wrapping_neg();
    let gyt2 = fixed_mul(tr_y, doom.render.viewcos);
    let tx0 = gyt2.wrapping_add(gxt2).wrapping_neg();
    // Too far off the side? (i64 so a huge tz cannot
    // overflow the shift as the C fixed_t shift could.)
    if (tx0 as i64).abs() > ((tz as i64) << 2) {
        return None;
    }

    // Decide which patch to use for the sprite relative
    // to the player.
    let spr_idx = thing_sprite as usize;
    if spr_idx >= doom.rdata.sprites.len() {
        return None;
    }
    let sprdef = &doom.rdata.sprites[spr_idx];
    let frame_idx = (thing_frame & FF_FRAMEMASK) as usize;
    if frame_idx >= sprdef.frames.len() {
        return None;
    }
    let sprframe = sprdef.frames[frame_idx];
    let lump: i32;
    let flip: bool;
    if sprframe.rotate {
        let ang = point_to_angle(viewx, viewy, thing_x, thing_y);
        let rot = (ang
            .wrapping_sub(thing_angle)
            .wrapping_add((ANG45 / 2).wrapping_mul(9)))
            >> 29;
        lump = sprframe.lump[rot as usize];
        flip = sprframe.flip[rot as usize];
    } else {
        lump = sprframe.lump[0];
        flip = sprframe.flip[0];
    }
    if lump < 0 {
        return None;
    }
    let lump = lump as usize;
    if lump >= doom.rdata.spritewidth.len() {
        return None;
    }

    // Calculate the edges of the shape.
    let render = &mut doom.render;
    let rdata = &doom.rdata;
    let mut tx = tx0.wrapping_sub(rdata.spriteoffset[lump]);
    let x1 = (render.centerxfrac.wrapping_add(fixed_mul(tx, xscale))) >> FRACBITS;
    if x1 > render.viewwidth {
        return None;
    }
    tx = tx.wrapping_add(rdata.spritewidth[lump]);
    let x2 = ((render.centerxfrac.wrapping_add(fixed_mul(tx, xscale))) >> FRACBITS) - 1;
    if x2 < 0 {
        return None;
    }
    if render.num_vissprites >= MAXVISSPRITES {
        return None;
    }
    let idx = render.num_vissprites;
    render.num_vissprites = render.num_vissprites + 1;

    let iscale = fixed_div(FRACUNIT, xscale);
    let mut vis = VisSprite::new();
    vis.mobjflags = thing_flags;
    vis.scale = xscale.wrapping_shl(render.detailshift as u32);
    vis.gx = thing_x;
    vis.gy = thing_y;
    vis.gz = thing_z;
    vis.gzt = thing_z.wrapping_add(rdata.spritetopoffset[lump]);
    vis.texturemid = vis.gzt.wrapping_sub(render.viewz);
    vis.x1 = if x1 < 0 { 0 } else { x1 };
    vis.x2 = if x2 >= render.viewwidth {
        render.viewwidth - 1
    } else {
        x2
    };
    if flip {
        vis.startfrac = rdata.spritewidth[lump] - 1;
        vis.xiscale = iscale.wrapping_neg();
    } else {
        vis.startfrac = 0;
        vis.xiscale = iscale;
    }
    if vis.x1 > x1 {
        vis.startfrac = vis
            .startfrac
            .wrapping_add(vis.xiscale.wrapping_mul(vis.x1 - x1));
    }
    vis.patch = lump as i32;

    // Get the light level.
    if (thing_flags & MF_SHADOW) != 0 {
        vis.colormap = SHADOW_COLORMAP;
    } else if let Some(ofs) = render.fixedcolormap {
        vis.colormap = ofs;
    } else if (thing_frame & FF_FULLBRIGHT) != 0 {
        vis.colormap = 0;
    } else {
        let shift = if LIGHTSCALESHIFT > render.detailshift {
            (LIGHTSCALESHIFT - render.detailshift) as u32
        } else {
            0
        };
        let mut index = xscale >> shift;
        if index >= MAXLIGHTSCALE as i32 {
            index = MAXLIGHTSCALE as i32 - 1;
        }
        if index < 0 {
            index = 0;
        }
        vis.colormap = render.spritelight_colormap(index as usize);
    }
    render.vissprites[idx] = vis;
    Some(idx)
}

// R_AddSprites: project every thing in sector `sec`.
// A sector already added this frame (validcount) is
// skipped, and the sprite light row is set from the
// sector lightlevel first.
pub fn add_sprites(doom: &mut Doom, sec: usize) {
    if sec >= doom.level.sectors.len() {
        return;
    }
    if doom.level.sectors[sec].validcount == doom.level.validcount {
        return;
    }
    doom.level.sectors[sec].validcount = doom.level.validcount;
    let mut lightnum = (doom.level.sectors[sec].lightlevel >> LIGHTSEGSHIFT) + doom.render.extralight;
    if lightnum < 0 {
        lightnum = 0;
    }
    if lightnum >= 16 {
        lightnum = 15;
    }
    doom.render.spritelights_light = lightnum;
    let n = doom.level.sectors[sec].thinglist.len();
    let mut k: usize = 0;
    while k < n {
        let m = doom.level.sectors[sec].thinglist[k];
        project_sprite(doom, m);
        k = k + 1;
    }
}

// The sprite light row for the view player's sector
// (the light setup inside R_DrawPlayerSprites). A
// missing player mobj / subsector / sector leaves the
// row at 0.
fn psprite_light_row(doom: &mut Doom) {
    let mut lightnum = 0;
    let vp = doom.render.viewplayer;
    if vp < doom.game.players.len() {
        if let Some(mo) = doom.game.players[vp].mo {
            if mo < doom.level.mobjs.len() {
                let sub = doom.level.mobjs[mo].subsector;
                if sub < doom.level.subsectors.len() {
                    let sec = doom.level.subsectors[sub].sector;
                    if sec < doom.level.sectors.len() {
                        lightnum = (doom.level.sectors[sec].lightlevel >> LIGHTSEGSHIFT)
                            + doom.render.extralight;
                    }
                }
            }
        }
    }
    if lightnum < 0 {
        lightnum = 0;
    }
    if lightnum >= 16 {
        lightnum = 15;
    }
    doom.render.spritelights_light = lightnum;
}

// R_AddPSprites: see the header note — upstream only
// declares this function and never defines it. The
// guest performs the per-frame psprite light setup
// here; the drawing itself is draw_player_sprites,
// called from draw_masked.
pub fn add_psprites(doom: &mut Doom) {
    psprite_light_row(doom);
}

// R_SortVisSprites: insertion sort of the vissprites
// into the sorted list headed by render.sorted_head,
// ascending scale (back to front). Equal scales keep
// their original order. An empty list leaves the head
// at -1.
pub fn sort_vis_sprites(render: &mut Render) {
    render.sorted_head = -1;
    let count = render.num_vissprites;
    let mut i: usize = 0;
    while i < count {
        render.vissprites[i].prev = -1;
        render.vissprites[i].next = -1;
        let scale = render.vissprites[i].scale;
        let mut prev: i32 = -1;
        let mut cur = render.sorted_head;
        while cur != -1 {
            if render.vissprites[cur as usize].scale > scale {
                break;
            }
            prev = cur;
            cur = render.vissprites[cur as usize].next;
        }
        render.vissprites[i].prev = prev;
        render.vissprites[i].next = cur;
        if prev == -1 {
            render.sorted_head = i as i32;
        } else {
            render.vissprites[prev as usize].next = i as i32;
        }
        if cur != -1 {
            render.vissprites[cur as usize].prev = i as i32;
        }
        i = i + 1;
    }
}

// R_DrawMaskedColumn: draw one masked column (a post
// run of a sprite patch, or a masked midtexture
// column). dc_texturemid is adjusted per post
// (basetexturemid - topdelta<<FRACBITS) and restored
// afterwards; the column drawer is chosen by `mode`.
pub fn draw_masked_column(render: &mut Render, video: &mut Video, column: &[u8], mode: u8) {
    let basetexturemid = render.dc_texturemid;
    let mut pos: usize = 0;
    loop {
        if pos >= column.len() {
            break;
        }
        let topdelta = column[pos];
        if topdelta == 0xff {
            break;
        }
        if pos + 1 >= column.len() {
            break;
        }
        let length = column[pos + 1] as i32;
        let topscreen = render
            .sprtopscreen
            .wrapping_add(render.spryscale.wrapping_mul(topdelta as i32));
        let bottomscreen = topscreen.wrapping_add(render.spryscale.wrapping_mul(length));
        render.dc_yl = (topscreen + FRACUNIT - 1) >> FRACBITS;
        render.dc_yh = (bottomscreen - 1) >> FRACBITS;
        let x = render.dc_x;
        if x >= 0 && x < 320 {
            if render.dc_yh >= render.mfloorclip[x as usize] as i32 {
                render.dc_yh = render.mfloorclip[x as usize] as i32 - 1;
            }
            if render.dc_yl <= render.mceilingclip[x as usize] as i32 {
                render.dc_yl = render.mceilingclip[x as usize] as i32 + 1;
            }
        }
        if render.dc_yl <= render.dc_yh {
            render.dc_texturemid = basetexturemid - ((topdelta as i32) << FRACBITS);
            let start = pos + 3;
            if start < column.len() {
                let end = if start + (length as usize) < column.len() {
                    start + (length as usize)
                } else {
                    column.len()
                };
                let source = &column[start..end];
                if mode == MASKED_FUZZ {
                    draw_fuzz_column(render, video);
                } else if mode == MASKED_TRANSLATED {
                    draw_translated_column(render, video, source);
                } else {
                    draw_sprite_column(render, video, source);
                }
            }
        }
        pos = pos + 4 + (length as usize);
    }
    render.dc_texturemid = basetexturemid;
}

// R_DrawVisSprite: draw vissprite `vis` (patch lump =
// vis.patch + firstspritelump) column by column through
// draw_masked_column. The column drawer follows the
// colormap: shadow -> fuzz, MF_TRANSLATION -> the
// player-colour translated column, else the plain
// sprite column.
fn draw_vis_sprite(
    render: &mut Render,
    video: &mut Video,
    wad: &Wad,
    rdata: &crate::r_defs::RData,
    vis: &VisSprite,
) {
    if vis.patch < 0 {
        return;
    }
    let lump = vis.patch + rdata.firstspritelump;
    if lump < 0 {
        return;
    }
    let patch = wad.data(lump as usize);
    if patch.len() < 8 {
        return;
    }
    let width = read_u16(patch, 0) as i32;
    if width <= 0 {
        return;
    }
    let shadow = vis.colormap == SHADOW_COLORMAP;
    render.dc_colormap = if shadow { 0 } else { vis.colormap };
    let translated = (vis.mobjflags & MF_TRANSLATION) != 0;
    if translated {
        let t = ((vis.mobjflags & MF_TRANSLATION) >> MF_TRANSSHIFT) - 1;
        render.dc_translation = if t < 0 {
            0
        } else if t > 2 {
            2
        } else {
            t as usize
        };
    }
    render.dc_iscale = vis.xiscale.wrapping_abs();
    render.dc_texturemid = vis.texturemid;
    let mut frac = vis.startfrac;
    render.spryscale = vis.scale;
    render.sprtopscreen = render
        .centeryfrac
        .wrapping_sub(fixed_mul(render.dc_texturemid, render.spryscale));
    let mode = if shadow {
        MASKED_FUZZ
    } else if translated {
        MASKED_TRANSLATED
    } else {
        MASKED_NORMAL
    };
    let mut x = vis.x1;
    while x <= vis.x2 {
        render.dc_x = x;
        let texturecolumn = frac >> FRACBITS;
        if texturecolumn >= 0 && texturecolumn < width {
            let entry = 8 + 4 * (texturecolumn as usize);
            if let Some(cofs) = read_u32(patch, entry) {
                let cofs = cofs as usize;
                if cofs < patch.len() {
                    draw_masked_column(render, video, &patch[cofs..], mode);
                }
            }
        }
        frac = frac.wrapping_add(vis.xiscale);
        x = x + 1;
    }
}

// R_DrawSprite: draw vissprite `spr` with wall
// clipping. The drawsegs are scanned back to front;
// the first seg in front of the sprite clips it (the
// silhouette bits pick the top / bottom clip arrays
// from the drawseg's openings). Columns no seg clips
// get the full view height. A masked midtexture on a
// seg in front of the sprite is drawn first, via
// r_segs::render_masked_seg_range.
fn draw_sprite(doom: &mut Doom, spr: usize) {
    if spr >= doom.render.num_vissprites {
        return;
    }
    let vis = doom.render.vissprites[spr];
    let mut x = vis.x1;
    while x <= vis.x2 {
        if x >= 0 && x < 320 {
            doom.render.clipbot[x as usize] = -2;
            doom.render.cliptop[x as usize] = -2;
        }
        x = x + 1;
    }
    let mut d = doom.render.num_drawsegs;
    while d > 0 {
        d = d - 1;
        let ds = doom.render.drawsegs[d];
        if ds.x1 > vis.x2 || ds.x2 < vis.x1 || (ds.silhouette == 0 && ds.maskedtexturecol.is_none())
        {
            continue;
        }
        let r1 = if ds.x1 < vis.x1 { vis.x1 } else { ds.x1 };
        let r2 = if ds.x2 > vis.x2 { vis.x2 } else { ds.x2 };
        let lowscale: Fixed;
        let scale: Fixed;
        if ds.scale1 > ds.scale2 {
            lowscale = ds.scale2;
            scale = ds.scale1;
        } else {
            lowscale = ds.scale1;
            scale = ds.scale2;
        }
        if scale < vis.scale
            || (lowscale < vis.scale
                && point_on_seg_side(&doom.level, ds.curline, vis.gx, vis.gy) == 0)
        {
            // The seg is in front of the sprite: draw its
            // masked midtexture first (R_RenderMaskedSegRange,
            // r_segs), then skip the clipping below.
            if ds.maskedtexturecol.is_some() {
                render_masked_seg_range(doom, d, r1, r2);
            }
            continue;
        }
        let mut silhouette = ds.silhouette;
        if vis.gz >= ds.bsilheight {
            silhouette &= !SIL_BOTTOM;
        }
        if vis.gzt <= ds.tsilheight {
            silhouette &= !SIL_TOP;
        }
        if silhouette == 1 {
            let mut x = r1;
            while x <= r2 {
                if x >= 0 && x < 320 && doom.render.clipbot[x as usize] == -2 {
                    if let Some(off) = ds.sprbottomclip {
                        let idx = off + (x as usize);
                        if idx < doom.render.openings.len() {
                            doom.render.clipbot[x as usize] = doom.render.openings[idx];
                        }
                    }
                }
                x = x + 1;
            }
        } else if silhouette == 2 {
            let mut x = r1;
            while x <= r2 {
                if x >= 0 && x < 320 && doom.render.cliptop[x as usize] == -2 {
                    if let Some(off) = ds.sprtopclip {
                        let idx = off + (x as usize);
                        if idx < doom.render.openings.len() {
                            doom.render.cliptop[x as usize] = doom.render.openings[idx];
                        }
                    }
                }
                x = x + 1;
            }
        } else if silhouette == 3 {
            let mut x = r1;
            while x <= r2 {
                if x >= 0 && x < 320 {
                    if doom.render.clipbot[x as usize] == -2 {
                        if let Some(off) = ds.sprbottomclip {
                            let idx = off + (x as usize);
                            if idx < doom.render.openings.len() {
                                doom.render.clipbot[x as usize] = doom.render.openings[idx];
                            }
                        }
                    }
                    if doom.render.cliptop[x as usize] == -2 {
                        if let Some(off) = ds.sprtopclip {
                            let idx = off + (x as usize);
                            if idx < doom.render.openings.len() {
                                doom.render.cliptop[x as usize] = doom.render.openings[idx];
                            }
                        }
                    }
                }
                x = x + 1;
            }
        }
    }
    let mut x = vis.x1;
    while x <= vis.x2 {
        if x >= 0 && x < 320 {
            if doom.render.clipbot[x as usize] == -2 {
                doom.render.clipbot[x as usize] = doom.render.viewheight as i16;
            }
            if doom.render.cliptop[x as usize] == -2 {
                doom.render.cliptop[x as usize] = -1;
            }
        }
        x = x + 1;
    }
    let mut i: usize = 0;
    while i < 320 {
        doom.render.mfloorclip[i] = doom.render.clipbot[i];
        doom.render.mceilingclip[i] = doom.render.cliptop[i];
        i = i + 1;
    }
    draw_vis_sprite(&mut doom.render, &mut doom.video, &doom.wad, &doom.rdata, &vis);
}

// R_DrawMasked: sort the vissprites and draw them back
// to front, then the remaining masked midtextures (back to
// front — columns already drawn in draw_sprite are
// SHRT_MAX-marked and skipped), then the player sprites
// when the view is not offset (always in single player).
pub fn draw_masked(doom: &mut Doom) {
    sort_vis_sprites(&mut doom.render);
    let mut order: Vec<i32> = Vec::new();
    let mut cur = doom.render.sorted_head;
    while cur != -1 {
        order.push(cur);
        cur = doom.render.vissprites[cur as usize].next;
    }
    let mut i: usize = 0;
    while i < order.len() {
        draw_sprite(doom, order[i] as usize);
        i = i + 1;
    }
    let mut d = doom.render.num_drawsegs;
    while d > 0 {
        d = d - 1;
        if doom.render.drawsegs[d].maskedtexturecol.is_some() {
            let (x1, x2) = (doom.render.drawsegs[d].x1, doom.render.drawsegs[d].x2);
            render_masked_seg_range(doom, d, x1, x2);
        }
    }
    if doom.render.viewangleoffset == 0 {
        draw_player_sprites(doom);
    }
}

// R_DrawPSprite: project one weapon psprite into a
// local vissprite and draw it (never into the
// vissprite list — psprites draw last, on top).
fn draw_psprite(doom: &mut Doom, psp_idx: usize) {
    let vp = doom.render.viewplayer;
    if vp >= doom.game.players.len() || psp_idx >= NUMPSPRITES {
        return;
    }
    let psp = doom.game.players[vp].psprites[psp_idx];
    if psp.state == StateNum::Null {
        return;
    }
    let st = STATES[psp.state as usize];
    let spr_idx = st.sprite as usize;
    if spr_idx >= doom.rdata.sprites.len() {
        return;
    }
    let sprdef = &doom.rdata.sprites[spr_idx];
    let frame_idx = (st.frame & FF_FRAMEMASK) as usize;
    if frame_idx >= sprdef.frames.len() {
        return;
    }
    let sprframe = sprdef.frames[frame_idx];
    let lump = sprframe.lump[0];
    let flip = sprframe.flip[0];
    if lump < 0 {
        return;
    }
    let lump = lump as usize;
    if lump >= doom.rdata.spritewidth.len() {
        return;
    }
    let mut tx = psp.sx - 160 * FRACUNIT;
    tx = tx.wrapping_sub(doom.rdata.spriteoffset[lump]);
    let x1 = (doom.render.centerxfrac.wrapping_add(fixed_mul(tx, doom.render.pspritescale)))
        >> FRACBITS;
    if x1 > doom.render.viewwidth {
        return;
    }
    tx = tx.wrapping_add(doom.rdata.spritewidth[lump]);
    let x2 = ((doom.render.centerxfrac.wrapping_add(fixed_mul(tx, doom.render.pspritescale)))
        >> FRACBITS)
        - 1;
    if x2 < 0 {
        return;
    }
    let mut vis = VisSprite::new();
    vis.mobjflags = 0;
    vis.texturemid = (BASEYCENTER + FRACUNIT / 2)
        .wrapping_sub(psp.sy.wrapping_sub(doom.rdata.spritetopoffset[lump]));
    vis.x1 = if x1 < 0 { 0 } else { x1 };
    vis.x2 = if x2 >= doom.render.viewwidth {
        doom.render.viewwidth - 1
    } else {
        x2
    };
    vis.scale = doom
        .render
        .pspritescale
        .wrapping_shl(doom.render.detailshift as u32);
    if flip {
        vis.xiscale = doom.render.pspriteiscale.wrapping_neg();
        vis.startfrac = doom.rdata.spritewidth[lump] - 1;
    } else {
        vis.xiscale = doom.render.pspriteiscale;
        vis.startfrac = 0;
    }
    if vis.x1 > x1 {
        vis.startfrac = vis
            .startfrac
            .wrapping_add(vis.xiscale.wrapping_mul(vis.x1 - x1));
    }
    vis.patch = lump as i32;
    let invis = doom.game.players[vp].powers[PowerType::Invisibility.as_usize()];
    vis.colormap = if invis > 4 * 32 || (invis & 8) != 0 {
        SHADOW_COLORMAP
    } else if let Some(ofs) = doom.render.fixedcolormap {
        ofs
    } else if (st.frame & FF_FULLBRIGHT) != 0 {
        0
    } else {
        doom.render.spritelight_colormap(MAXLIGHTSCALE - 1)
    };
    draw_vis_sprite(&mut doom.render, &mut doom.video, &doom.wad, &doom.rdata, &vis);
}

// R_DrawPlayerSprites: set the sprite light row from
// the player's sector, clip to the full screen, and
// draw every active psprite.
pub fn draw_player_sprites(doom: &mut Doom) {
    psprite_light_row(doom);
    let mut i: usize = 0;
    while i < 320 {
        doom.render.mfloorclip[i] = doom.render.screenheightarray[i] as i16;
        doom.render.mceilingclip[i] = doom.render.negonearray[i];
        i = i + 1;
    }
    let mut p: usize = 0;
    while p < NUMPSPRITES {
        draw_psprite(doom, p);
        p = p + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doom::Doom;
    use crate::info::MobjType;
    use crate::p_mapdata::{Sector, Subsector};
    use crate::p_mobj::{spawn_mobj, ONFLOORZ};
    use crate::r_data::init_data;
    use crate::tables::{fine_cosine, fine_sine};
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    // A hand-built minimal level: one sector, one
    // subsector. Mirrors the p_mobj test helper.
    fn minimal_level(doom: &mut Doom) {
        doom.level.sectors.push(Sector {
            floorheight: 0,
            ceilingheight: 128 * FRACUNIT,
            floorpic: [0u8; 8],
            ceilingpic: [0u8; 8],
            floorpic_num: -1,
            ceilingpic_num: -1,
            lightlevel: 160,
            special: 0,
            tag: 0,
            soundtraversed: 0,
            soundtarget: None,
            blockbox: [0; 4],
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
    }

    // A view looking east (+x) from the origin, 320x168.
    fn setup_view(doom: &mut Doom) {
        let r = &mut doom.render;
        r.viewx = 0;
        r.viewy = 0;
        r.viewz = 0;
        r.viewangle = 0;
        r.viewsin = fine_sine(0);
        r.viewcos = fine_cosine(0);
        r.viewwidth = 320;
        r.viewheight = 168;
        r.centerx = 160;
        r.centery = 84;
        r.centerxfrac = 160 << FRACBITS;
        r.centeryfrac = 84 << FRACBITS;
        r.projection = 160 << FRACBITS;
        r.detailshift = 0;
        r.viewangleoffset = 0;
    }

    fn init_all(doom: &mut Doom) {
        init_data(doom);
        setup_view(doom);
        init_sprites(doom);
    }

    #[test]
    fn init_sprites_builds_all_sprite_defs() {
        let mut doom = load_doom();
        init_data(&mut doom);
        init_sprites(&mut doom);
        assert_eq!(doom.rdata.numsprites, 138);
        assert_eq!(doom.rdata.sprites.len(), NUMSPRITES);
        // TROO (index 0) and PLAY (index 28) both have
        // frames, and their first frame has a real lump.
        assert!(doom.rdata.sprites[0].numframes > 0);
        assert!(doom.rdata.sprites[0].frames[0].lump[0] >= 0);
        assert!(doom.rdata.sprites[28].numframes > 0);
        assert!(doom.rdata.sprites[28].frames[0].lump[0] >= 0);
        // The first TROO lump is a TROO patch: its width
        // matches the spritewidth table entry.
        let lump = doom.rdata.sprites[0].frames[0].lump[0] as usize;
        let data = doom.wad.data((doom.rdata.firstspritelump + lump as i32) as usize);
        assert!(data.len() >= 8);
        let w = read_u16(data, 0) as i32;
        assert_eq!(doom.rdata.spritewidth[lump], w << FRACBITS);
        // negonearray is filled; screenheightarray follows
        // the view height when it is set.
        doom.render.viewheight = 168;
        init_sprites(&mut doom);
        assert_eq!(doom.render.negonearray[0], -1);
        assert_eq!(doom.render.negonearray[319], -1);
        assert_eq!(doom.render.screenheightarray[0], 168);
        assert_eq!(doom.render.screenheightarray[319], 168);
    }

    #[test]
    fn project_sprite_on_screen_and_off_screen() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        // A trooper 64 units east of the viewer, facing
        // the viewer, is on screen.
        let idx = spawn_mobj(&mut doom, 64 * FRACUNIT, 0, ONFLOORZ, MobjType::Troop);
        let vis = project_sprite(&mut doom, idx);
        assert!(vis.is_some());
        let v = vis.unwrap();
        let vs = doom.render.vissprites[v];
        assert_eq!(doom.render.num_vissprites, 1);
        assert!(vs.x1 >= 0 && vs.x2 < 320 && vs.x1 <= vs.x2);
        assert!(vs.scale > 0);
        assert!(vs.patch >= 0);
        // Behind the viewer: no vissprite.
        let behind = spawn_mobj(&mut doom, -64 * FRACUNIT, 0, ONFLOORZ, MobjType::Troop);
        assert_eq!(project_sprite(&mut doom, behind), None);
        // Far to the side: no vissprite.
        let side = spawn_mobj(&mut doom, 64 * FRACUNIT, 512 * FRACUNIT, ONFLOORZ, MobjType::Troop);
        assert_eq!(project_sprite(&mut doom, side), None);
        // A bad mobj index: no vissprite, no panic.
        assert_eq!(project_sprite(&mut doom, usize::MAX), None);
        assert_eq!(doom.render.num_vissprites, 1);
    }

    #[test]
    fn add_sprites_projects_sector_things_once() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        doom.level.validcount = 1;
        let _a = spawn_mobj(&mut doom, 64 * FRACUNIT, 0, ONFLOORZ, MobjType::Troop);
        let _b = spawn_mobj(&mut doom, 96 * FRACUNIT, 32 * FRACUNIT, ONFLOORZ, MobjType::Clip);
        assert_eq!(doom.level.sectors[0].thinglist.len(), 2);
        add_sprites(&mut doom, 0);
        assert_eq!(doom.render.num_vissprites, 2);
        // Sector light 160 -> row (160>>4) = 10.
        assert_eq!(doom.render.spritelights_light, 10);
        // A second call this frame adds nothing.
        add_sprites(&mut doom, 0);
        assert_eq!(doom.render.num_vissprites, 2);
        // A bad sector index is a no-op.
        add_sprites(&mut doom, 99);
        assert_eq!(doom.render.num_vissprites, 2);
        clear_sprites(&mut doom.render);
        assert_eq!(doom.render.num_vissprites, 0);
        assert_eq!(doom.render.sorted_head, -1);
    }

    #[test]
    fn sort_vis_sprites_orders_by_scale() {
        let mut render = Render::new();
        render.num_vissprites = 4;
        let scales: [Fixed; 4] = [
            3 * FRACUNIT,
            1 * FRACUNIT,
            2 * FRACUNIT,
            1 * FRACUNIT,
        ];
        let mut i: usize = 0;
        while i < 4 {
            render.vissprites[i].scale = scales[i];
            i = i + 1;
        }
        sort_vis_sprites(&mut render);
        // Ascending scale, stable for the two 1*FRACUNIT
        // entries (index 1 before index 3).
        let mut order: Vec<i32> = Vec::new();
        let mut cur = render.sorted_head;
        while cur != -1 {
            order.push(cur);
            cur = render.vissprites[cur as usize].next;
        }
        assert_eq!(order, [1, 3, 2, 0]);
        // The prev links walk back the same way.
        assert_eq!(render.vissprites[0].prev, 2);
        assert_eq!(render.vissprites[1].prev, -1);
        assert_eq!(render.vissprites[1].next, 3);
        assert_eq!(render.vissprites[0].next, -1);
        // Empty list sorts to an empty head.
        render.num_vissprites = 0;
        sort_vis_sprites(&mut render);
        assert_eq!(render.sorted_head, -1);
    }

    #[test]
    fn draw_masked_draws_projected_sprite() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        let _idx = spawn_mobj(&mut doom, 64 * FRACUNIT, 0, ONFLOORZ, MobjType::Troop);
        doom.level.validcount = 1;
        add_sprites(&mut doom, 0);
        assert_eq!(doom.render.num_vissprites, 1);
        // No weapon sprite: psprite states are Null.
        let mut video = Video::new();
        video.load_colormap(&doom.wad);
        let saved = doom.video.frame;
        doom.video = video;
        draw_masked(&mut doom);
        let mut drawn = false;
        let mut i: usize = 0;
        while i < 64000 {
            if doom.video.frame[i] != 0 {
                drawn = true;
            }
            i = i + 1;
        }
        assert!(drawn);
        doom.video.frame = saved;
    }

    #[test]
    fn draw_player_sprites_draws_weapon() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        // The console player, standing in the sector.
        let mo = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Player);
        doom.game.players[0].mo = Some(mo);
        doom.render.viewplayer = 0;
        doom.render.pspritescale = FRACUNIT;
        doom.render.pspriteiscale = FRACUNIT;
        // A raised fist (Punch1): PUNG sprite, frame 1.
        // sx/sy are the in-play values (A_WeaponReady:
        // sx = FRACUNIT + bob, sy = WEAPONTOP + bob, so
        // with no bob sx is 1*FRACUNIT, not 160*FRACUNIT
        // — the -160*FRACUNIT in R_DrawPSprite centres it).
        doom.game.players[0].psprites[0].state = StateNum::Punch1;
        doom.game.players[0].psprites[0].sx = FRACUNIT;
        doom.game.players[0].psprites[0].sy = 32 * FRACUNIT;
        // Two runs on fresh videos must be byte-identical.
        let mut frames: [[u8; 64000]; 2] = [[0u8; 64000]; 2];
        let mut pass = 0;
        while pass < 2 {
            let mut video = Video::new();
            video.load_colormap(&doom.wad);
            let saved = doom.video.frame;
            doom.video = video;
            draw_player_sprites(&mut doom);
            frames[pass] = doom.video.frame;
            doom.video.frame = saved;
            pass = pass + 1;
        }
        assert_eq!(frames[0], frames[1]);
        // The weapon is drawn in the lower centre of the
        // screen (PUNGB0 lands around x 68..147, rows
        // ~142..167 at WEAPONTOP).
        let mut drawn = false;
        let mut y: usize = 100;
        while y < 168 {
            let mut x: usize = 50;
            while x < 170 {
                if frames[0][y * 320 + x] != 0 {
                    drawn = true;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(drawn);
        // The light row came from the player's sector.
        assert_eq!(doom.render.spritelights_light, 10);
    }

    #[test]
    fn add_psprites_sets_light_row() {
        let mut doom = load_doom();
        init_all(&mut doom);
        minimal_level(&mut doom);
        let mo = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Player);
        doom.game.players[0].mo = Some(mo);
        doom.render.viewplayer = 0;
        doom.render.spritelights_light = 0;
        add_psprites(&mut doom);
        assert_eq!(doom.render.spritelights_light, 10);
        // No player mobj: the row falls back to 0.
        doom.game.players[0].mo = None;
        doom.render.spritelights_light = 7;
        add_psprites(&mut doom);
        assert_eq!(doom.render.spritelights_light, 0);
    }
}
