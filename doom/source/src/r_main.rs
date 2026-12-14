// Rendering main loop and setup (r_main.c).
//
// The per-frame render state lives in `Render`, owned by `Doom`
// (doom.rs). It mirrors the C render globals (r_main.c, r_bsp.c,
// r_segs.c, r_plane.c, r_things.c, r_draw.c, r_sky.c) as fields;
// the C pointer globals become indices or Option<usize> offsets
// (None = null):
// - zlight / scalelight / scalelightfixed hold OFFSETS into
//   Video.colormap (the C code holds lighttable_t* pointers
//   into the colormap lump).
// - dc_source / ds_source (the column / flat bytes being drawn)
//   are NOT fields: they are slice parameters to the draw
//   functions, because they borrow from RData/Wad while Render
//   is borrowed mutably.
// - walllights / spritelights (lighttable_t** rows) are the
//   current light row (walllights_light / spritelights_light,
//   0..LIGHTLEVELS-1); when fixedcolormap is Some, every entry
//   of the row is that colormap (scalelightfixed).
// - vsprsortedhead (the sorted vissprite list head) is the
//   `sorted_head` index (-1 = empty); each VisSprite carries
//   prev/next indices.
// - ylookup / columnofs / viewimage are not kept: the draw
//   functions compute the destination index (y*320 + x)
//   directly.
// - Profiling counters (framecount, sscount, linecount,
//   loopcount, dccount, dscount) are not kept. validcount is
//   Level.validcount (shared with the sim, as in C).
// - Low-detail variants (R_DrawColumnLow etc.) are not
//   implemented: detailshift is always 0 (the port has no
//   detail setting; vanilla defaults to high detail).
//
// The view is the vanilla default: setblocks 10, detail 0,
// so scaledviewwidth 320, viewheight 168, centery 84,
// centerx 160, projection 160<<16. Rows 168..199 are the
// status-bar area (Phase 5 draws STBAR there); the renderer
// only draws rows 0..167.

use crate::doom::Doom;
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::r_bsp::{clear_clip_segs, clear_draw_segs, render_bsp_node};
use crate::r_data::init_data;
use crate::r_defs::{
    ClipSeg, DISTMAP, DrawSeg, FIELDOFVIEW, LIGHTSCALESHIFT, LIGHTZSHIFT, NUMCOLORMAPS,
    VisPlane, VisSprite, MAXDRAWSEGS, MAXLIGHTSCALE, MAXLIGHTZ, MAXOPENINGS, MAXSEGS,
    MAXVISPLANES, MAXVISSPRITES,
};
use crate::r_draw::{init_buffer, init_translation_tables};
use crate::r_plane::{clear_planes, draw_planes};
use crate::r_sky::init_sky_map;
use crate::r_things::{clear_sprites, draw_masked, init_sprites};
use crate::tables::{
    fine_cosine, fine_sine, Angle, ANG90, ANGLETOFINESHIFT, FINEANGLES, FINECOSINE, FINEMASK,
    FINETANGENT,
};
use crate::video::Video;

pub struct Render {
    // POV (r_main.c).
    pub viewx: Fixed,
    pub viewy: Fixed,
    pub viewz: Fixed,
    pub viewangle: Angle,
    pub viewplayer: usize,
    pub viewsin: Fixed,
    pub viewcos: Fixed,
    pub viewangleoffset: Angle,
    // View size (r_main.c / r_draw.c).
    pub viewwidth: i32,
    pub viewheight: i32,
    pub viewwindowx: i32,
    pub viewwindowy: i32,
    pub scaledviewwidth: i32,
    pub centerx: i32,
    pub centery: i32,
    pub centerxfrac: Fixed,
    pub centeryfrac: Fixed,
    pub projection: Fixed,
    pub detailshift: i32,
    pub clipangle: Angle,
    pub viewangletox: [i32; 4096], // FINEANGLES/2
    pub xtoviewangle: [Angle; 321], // SCREENWIDTH+1
    pub extralight: i32,
    // fixedcolormap: Some(offset) while the player has a fixed
    // colormap (invulnerability); None otherwise.
    pub fixedcolormap: Option<usize>,
    pub walllights_light: i32,
    pub spritelights_light: i32,
    pub scalelight: [[usize; MAXLIGHTSCALE]; 16],
    pub scalelightfixed: [usize; MAXLIGHTSCALE],
    pub zlight: [[usize; MAXLIGHTZ]; 16],
    pub yslope: [Fixed; 200],
    pub distscale: [Fixed; 320],
    // Visplanes (r_plane.c).
    pub visplanes: [VisPlane; MAXVISPLANES],
    pub num_visplanes: usize,
    pub floorplane: Option<usize>,
    pub ceilingplane: Option<usize>,
    pub openings: [i16; MAXOPENINGS],
    pub lastopening: usize,
    pub floorclip: [i16; 320],
    pub ceilingclip: [i16; 320],
    pub spanstart: [i32; 200],
    pub spanstop: [i32; 200],
    pub planeheight: Fixed,
    pub basexscale: Fixed,
    pub baseyscale: Fixed,
    pub cachedheight: [Fixed; 200],
    pub cacheddistance: [Fixed; 200],
    pub cachedxstep: [Fixed; 200],
    pub cachedystep: [Fixed; 200],
    pub planezlight_light: i32,
    // Drawsegs / clip segs (r_bsp.c).
    pub drawsegs: [DrawSeg; MAXDRAWSEGS],
    pub num_drawsegs: usize,
    pub solidsegs: [ClipSeg; MAXSEGS],
    pub num_solidsegs: usize,
    pub curline: Option<usize>, // seg index being stored
    // Wall range state (r_segs.c).
    pub segtextured: bool,
    pub markfloor: bool,
    pub markceiling: bool,
    pub maskedtexture: bool,
    pub toptexture: i32,
    pub bottomtexture: i32,
    pub midtexture: i32,
    pub rw_normalangle: Angle,
    pub rw_angle1: i32,
    pub rw_x: i32,
    pub rw_stopx: i32,
    pub rw_centerangle: Angle,
    pub rw_offset: Fixed,
    pub rw_distance: Fixed,
    pub rw_scale: Fixed,
    pub rw_scalestep: Fixed,
    pub rw_midtexturemid: Fixed,
    pub rw_toptexturemid: Fixed,
    pub rw_bottomtexturemid: Fixed,
    pub worldtop: i32,
    pub worldbottom: i32,
    pub worldhigh: i32,
    pub worldlow: i32,
    pub pixhigh: Fixed,
    pub pixlow: Fixed,
    pub pixhighstep: Fixed,
    pub pixlowstep: Fixed,
    pub topfrac: Fixed,
    pub topstep: Fixed,
    pub bottomfrac: Fixed,
    pub bottomstep: Fixed,
    // Things (r_things.c).
    pub pspritescale: Fixed,
    pub pspriteiscale: Fixed,
    pub negonearray: [i16; 320],
    pub screenheightarray: [i32; 320],
    pub vissprites: [VisSprite; MAXVISSPRITES],
    pub num_vissprites: usize,
    pub sorted_head: i32, // index of first sorted vissprite, -1 = none
    pub spryscale: Fixed,
    pub sprtopscreen: Fixed,
    pub clipbot: [i16; 320],
    pub cliptop: [i16; 320],
    pub mfloorclip: [i16; 320],
    pub mceilingclip: [i16; 320],
    // Draw column / span params (r_draw.c). dc_source /
    // ds_source are slice parameters to the draw functions,
    // not fields (see the header comment).
    pub dc_colormap: usize,
    pub dc_x: i32,
    pub dc_yl: i32,
    pub dc_yh: i32,
    pub dc_iscale: Fixed,
    pub dc_texturemid: Fixed,
    pub dc_texheight: i32,
    pub ds_y: i32,
    pub ds_x1: i32,
    pub ds_x2: i32,
    pub ds_colormap: usize,
    pub ds_xfrac: Fixed,
    pub ds_yfrac: Fixed,
    pub ds_xstep: Fixed,
    pub ds_ystep: Fixed,
    pub translations: [[u8; 256]; 3],
    // Index (0..3) into translations for the translated
    // column drawer (the C dc_translation pointer).
    pub dc_translation: usize,
    pub fuzzoffset: [i32; 50],
    pub fuzzpos: usize,
    // Sky (r_sky.c). skyflatnum / skytexture are set at level
    // load (episode-dependent); skytexturemid is 100*FRACUNIT.
    pub skyflatnum: i32,
    pub skytexture: i32,
    pub skytexturemid: Fixed,
    // View-size setting (R_SetViewSize args; the guest applies
    // them immediately, no deferred flag).
    pub setblocks: i32,
    pub setdetail: i32,
}

impl Render {
    pub fn new() -> Render {
        Render {
            viewx: 0,
            viewy: 0,
            viewz: 0,
            viewangle: 0,
            viewplayer: 0,
            viewsin: 0,
            viewcos: 0,
            viewangleoffset: 0,
            viewwidth: 0,
            viewheight: 0,
            viewwindowx: 0,
            viewwindowy: 0,
            scaledviewwidth: 0,
            centerx: 0,
            centery: 0,
            centerxfrac: 0,
            centeryfrac: 0,
            projection: 0,
            detailshift: 0,
            clipangle: 0,
            viewangletox: [0i32; 4096],
            xtoviewangle: [0u32; 321],
            extralight: 0,
            fixedcolormap: None,
            walllights_light: 0,
            spritelights_light: 0,
            scalelight: [[0usize; MAXLIGHTSCALE]; 16],
            scalelightfixed: [0usize; MAXLIGHTSCALE],
            zlight: [[0usize; MAXLIGHTZ]; 16],
            yslope: [0; 200],
            distscale: [0; 320],
            visplanes: [VisPlane::new(); MAXVISPLANES],
            num_visplanes: 0,
            floorplane: None,
            ceilingplane: None,
            openings: [0i16; MAXOPENINGS],
            lastopening: 0,
            floorclip: [0i16; 320],
            ceilingclip: [0i16; 320],
            spanstart: [0i32; 200],
            spanstop: [0i32; 200],
            planeheight: 0,
            basexscale: 0,
            baseyscale: 0,
            cachedheight: [0; 200],
            cacheddistance: [0; 200],
            cachedxstep: [0; 200],
            cachedystep: [0; 200],
            planezlight_light: 0,
            drawsegs: [DrawSeg::new(); MAXDRAWSEGS],
            num_drawsegs: 0,
            solidsegs: [ClipSeg::new(); MAXSEGS],
            num_solidsegs: 0,
            curline: None,
            segtextured: false,
            markfloor: false,
            markceiling: false,
            maskedtexture: false,
            toptexture: 0,
            bottomtexture: 0,
            midtexture: 0,
            rw_normalangle: 0,
            rw_angle1: 0,
            rw_x: 0,
            rw_stopx: 0,
            rw_centerangle: 0,
            rw_offset: 0,
            rw_distance: 0,
            rw_scale: 0,
            rw_scalestep: 0,
            rw_midtexturemid: 0,
            rw_toptexturemid: 0,
            rw_bottomtexturemid: 0,
            worldtop: 0,
            worldbottom: 0,
            worldhigh: 0,
            worldlow: 0,
            pixhigh: 0,
            pixlow: 0,
            pixhighstep: 0,
            pixlowstep: 0,
            topfrac: 0,
            topstep: 0,
            bottomfrac: 0,
            bottomstep: 0,
            pspritescale: 0,
            pspriteiscale: 0,
            negonearray: [-1i16; 320],
            screenheightarray: [0i32; 320],
            vissprites: [VisSprite::new(); MAXVISSPRITES],
            num_vissprites: 0,
            sorted_head: -1,
            spryscale: 0,
            sprtopscreen: 0,
            clipbot: [0i16; 320],
            cliptop: [0i16; 320],
            mfloorclip: [0i16; 320],
            mceilingclip: [0i16; 320],
            dc_colormap: 0,
            dc_x: 0,
            dc_yl: 0,
            dc_yh: 0,
            dc_iscale: 0,
            dc_texturemid: 0,
            dc_texheight: 0,
            ds_y: 0,
            ds_x1: 0,
            ds_x2: 0,
            ds_colormap: 0,
            ds_xfrac: 0,
            ds_yfrac: 0,
            ds_xstep: 0,
            ds_ystep: 0,
            translations: [[0u8; 256]; 3],
            dc_translation: 0,
            fuzzoffset: [0i32; 50],
            fuzzpos: 0,
            skyflatnum: 0,
            skytexture: 0,
            skytexturemid: 0,
            setblocks: 10,
            setdetail: 0,
        }
    }

    // The wall-light colormap offset for scale index `index`
    // (r_segs.c: dc_colormap = walllights[index]). When a
    // fixed colormap is active every entry is that colormap
    // (scalelightfixed).
    pub fn walllight_colormap(&self, index: usize) -> usize {
        match self.fixedcolormap {
            Some(ofs) => ofs,
            None => {
                let light = self.walllights_light;
                let row = if light < 0 {
                    0
                } else if light as usize >= 16 {
                    15
                } else {
                    light as usize
                };
                let col = if index >= MAXLIGHTSCALE {
                    MAXLIGHTSCALE - 1
                } else {
                    index
                };
                self.scalelight[row][col]
            }
        }
    }

    // The sprite-light colormap offset for scale index `index`
    // (r_things.c: vis->colormap = spritelights[index]).
    pub fn spritelight_colormap(&self, index: usize) -> usize {
        match self.fixedcolormap {
            Some(ofs) => ofs,
            None => {
                let light = self.spritelights_light;
                let row = if light < 0 {
                    0
                } else if light as usize >= 16 {
                    15
                } else {
                    light as usize
                };
                let col = if index >= MAXLIGHTSCALE {
                    MAXLIGHTSCALE - 1
                } else {
                    index
                };
                self.scalelight[row][col]
            }
        }
    }
}

// ---- view / render entry points (r_main.c) ----
// Implemented by the Phase 4 r_main worker (see PLAN.md).
// Contract (fixed so the display path can call it):
// - `render_player_view(doom)`: R_RenderPlayerView —
//   SetupFrame, ClearClipSegs, ClearDrawSegs, ClearPlanes,
//   ClearSprites, RenderBSPNode, DrawPlanes, DrawMasked.
// - `setup_frame(doom)`: R_SetupFrame — set the view
//   position/angle from the console player, the light
//   tables, the fixed colormap, and the viewangletox /
//   xtoviewangle tables.
// - `execute_set_view_size(render, blocks, detail)`:
//   R_ExecuteSetViewSize — set the view size (the port uses
//   blocks 10, detail 0: 320x168, centery 84).
// - `init_render(doom)`: R_Init — init_data, init_sprites,
//   init_light_tables, init_sky_map,
//   init_translation_tables, init_buffer,
//   execute_set_view_size(10, 0).
// - `init_light_tables(render, video)`: R_InitLightTables —
//   fill scalelight / scalelightfixed / zlight (offsets into
//   Video.colormap) from the light tables.

// ---- view / render entry points (r_main.c) ----

// R_InitTextureMapping: fill viewangletox / xtoviewangle /
// clipangle for the current view size (see the r_bsp tests'
// local copy — this is the real one). viewwidth must already
// be set; the fencepost entries (-1 / viewwidth+1) are taken
// out afterwards, as in C.
fn init_texture_mapping(render: &mut Render) {
    let viewwidth = if render.viewwidth > 0 && render.viewwidth <= 320 {
        render.viewwidth
    } else {
        320
    };
    let focallength = fixed_div(
        render.centerxfrac,
        FINETANGENT[FINEANGLES / 4 + (FIELDOFVIEW / 2) as usize],
    );
    let mut i: usize = 0;
    while i < FINEANGLES / 2 {
        let t = if FINETANGENT[i] > 2 * FRACUNIT {
            -1
        } else if FINETANGENT[i] < -2 * FRACUNIT {
            viewwidth + 1
        } else {
            let mut t = fixed_mul(FINETANGENT[i], focallength);
            t = (render.centerxfrac - t + FRACUNIT - 1) >> FRACBITS;
            if t < -1 {
                -1
            } else if t > viewwidth + 1 {
                viewwidth + 1
            } else {
                t
            }
        };
        render.viewangletox[i] = t;
        i = i + 1;
    }
    let mut x: i32 = 0;
    while x <= viewwidth {
        let mut i: usize = 0;
        while render.viewangletox[i] > x {
            i = i + 1;
        }
        render.xtoviewangle[x as usize] =
            ((i as u32) << ANGLETOFINESHIFT).wrapping_sub(ANG90);
        x = x + 1;
    }
    // Take out the fencepost cases from viewangletox.
    let mut i: usize = 0;
    while i < FINEANGLES / 2 {
        if render.viewangletox[i] == -1 {
            render.viewangletox[i] = 0;
        } else if render.viewangletox[i] == viewwidth + 1 {
            render.viewangletox[i] = viewwidth;
        }
        i = i + 1;
    }
    render.clipangle = render.xtoviewangle[0];
}

// The scalelight table for the current view size (the
// scalelight loop of R_ExecuteSetViewSize): level =
// startmap - j*SCREENWIDTH/(viewwidth<<detailshift)/DISTMAP,
// clamped to 0..NUMCOLORMAPS-1, as an offset into
// Video.colormap (level*256). init_light_tables and
// execute_set_view_size both fill it (C fills it in
// ExecuteSetViewSize; the guest also fills it at init so the
// table is valid before the first frame).
fn fill_scalelight(render: &mut Render) {
    let viewwidth = if render.viewwidth > 0 {
        render.viewwidth
    } else {
        320
    };
    let detailshift = render.detailshift;
    let mut i: usize = 0;
    while i < 16 {
        let startmap = ((16 - 1 - i as i32) * 2) * NUMCOLORMAPS as i32 / 16;
        let mut j: usize = 0;
        while j < MAXLIGHTSCALE {
            let mut level =
                startmap - (j as i32) * 320 / (viewwidth << detailshift) / DISTMAP;
            if level < 0 {
                level = 0;
            }
            if level >= NUMCOLORMAPS as i32 {
                level = NUMCOLORMAPS as i32 - 1;
            }
            render.scalelight[i][j] = (level as usize) * 256;
            j = j + 1;
        }
        i = i + 1;
    }
}

// R_InitLightTables: fill the zlight table (the only table
// this function fills in C — scalelight changes with view
// size, so C fills it in R_ExecuteSetViewSize; the guest
// fills it here too, plus scalelightfixed with the
// full-bright table 0, so all three tables are valid after
// init). zlight[i][j] = level*256 with level = startmap -
// scale/DISTMAP, scale = FixedDiv(SCREENWIDTH/2*FRACUNIT,
// (j+1)<<LIGHTZSHIFT) >> LIGHTSCALESHIFT, clamped to
// 0..NUMCOLORMAPS-1. The `video` parameter is the colormap
// these offsets index into; the offsets themselves depend
// only on the light levels, not on the loaded lump.
pub fn init_light_tables(render: &mut Render, video: &Video) {
    let _ = video;
    let mut i: usize = 0;
    while i < 16 {
        let startmap = ((16 - 1 - i as i32) * 2) * NUMCOLORMAPS as i32 / 16;
        let mut j: usize = 0;
        while j < MAXLIGHTZ {
            let mut scale = fixed_div(320 / 2 * FRACUNIT, ((j + 1) as i32) << LIGHTZSHIFT);
            scale >>= LIGHTSCALESHIFT;
            let mut level = startmap - scale / DISTMAP;
            if level < 0 {
                level = 0;
            }
            if level >= NUMCOLORMAPS as i32 {
                level = NUMCOLORMAPS as i32 - 1;
            }
            render.zlight[i][j] = (level as usize) * 256;
            j = j + 1;
        }
        i = i + 1;
    }
    fill_scalelight(render);
    // No fixed colormap is active at init: scalelightfixed
    // is the full-bright table (offset 0). R_SetupFrame
    // overwrites every entry with the fixed colormap when
    // one becomes active.
    let mut j: usize = 0;
    while j < MAXLIGHTSCALE {
        render.scalelightfixed[j] = 0;
        j = j + 1;
    }
}

// R_ExecuteSetViewSize: set the view size for `blocks`
// (10) and `detail` (0) — 320x168, centery 84 — including
// the psprite scales, the plane slopes / distance scales,
// the view-window origin, and the scalelight table. The
// guest applies the size immediately (no deferred flag).
pub fn execute_set_view_size(render: &mut Render, blocks: i32, detail: i32) {
    render.setblocks = blocks;
    render.setdetail = detail;
    if blocks == 11 {
        render.scaledviewwidth = 320;
        render.viewheight = 200;
    } else {
        render.scaledviewwidth = blocks * 32;
        render.viewheight = (blocks * 168 / 10) & !7;
    }
    render.detailshift = detail;
    render.viewwidth = render.scaledviewwidth >> detail;
    render.centery = render.viewheight / 2;
    render.centerx = render.viewwidth / 2;
    render.centerxfrac = render.centerx << FRACBITS;
    render.centeryfrac = render.centery << FRACBITS;
    render.projection = render.centerxfrac;
    // R_InitBuffer: the view-window origin (the guest keeps
    // no ylookup / columnofs; init_buffer fills fuzzoffset).
    render.viewwindowx = (320 - render.scaledviewwidth) >> 1;
    if render.scaledviewwidth == 320 {
        render.viewwindowy = 0;
    } else {
        render.viewwindowy = (200 - 32 - render.viewheight) >> 1;
    }
    init_buffer(render);
    init_texture_mapping(render);
    // Psprite scales.
    render.pspritescale = (FRACUNIT as i64 * render.viewwidth as i64 / 320) as Fixed;
    render.pspriteiscale = if render.viewwidth != 0 {
        (FRACUNIT as i64 * 320 / render.viewwidth as i64) as Fixed
    } else {
        FRACUNIT
    };
    // Thing clipping.
    let mut i: usize = 0;
    while i < render.viewwidth as usize && i < 320 {
        render.screenheightarray[i] = render.viewheight;
        i = i + 1;
    }
    // Planes: yslope per row, distscale per column.
    let mut y: usize = 0;
    while y < render.viewheight as usize && y < 200 {
        let mut dy = (((y as i32) - render.viewheight / 2) << FRACBITS) + FRACUNIT / 2;
        if dy < 0 {
            dy = dy.wrapping_neg();
        }
        render.yslope[y] = fixed_div(
            (render.viewwidth << detail) / 2 * FRACUNIT,
            dy,
        );
        y = y + 1;
    }
    let mut x: usize = 0;
    while x < render.viewwidth as usize && x < 320 {
        let idx = ((render.xtoviewangle[x] >> ANGLETOFINESHIFT) as usize) & FINEMASK;
        let cosadj = FINECOSINE[idx];
        let cosadj = if cosadj < 0 {
            cosadj.wrapping_neg()
        } else {
            cosadj
        };
        render.distscale[x] = fixed_div(FRACUNIT, cosadj);
        x = x + 1;
    }
    fill_scalelight(render);
}

// R_Init: init_data, init_sprites, init_light_tables,
// init_sky_map, init_translation_tables, init_buffer,
// execute_set_view_size(10, 0). R_InitPointToAngle,
// R_InitTables and R_InitPlanes are no-ops in C and have
// no guest equivalent.
pub fn init_render(doom: &mut Doom) {
    init_data(doom);
    init_sprites(doom);
    init_light_tables(&mut doom.render, &doom.video);
    init_sky_map(&mut doom.render);
    init_translation_tables(&mut doom.render);
    init_buffer(&mut doom.render);
    execute_set_view_size(&mut doom.render, 10, 0);
}

// R_SetupFrame: set the view position/angle from the
// viewed player (displayplayer — the console player in
// single player; do_load_level sets display_player to
// console_player), the light tables, the fixed colormap,
// and bump the shared validcount. viewangleoffset is
// always 0 in the guest.
pub fn setup_frame(doom: &mut Doom) {
    let vp = doom.game.display_player;
    if vp >= doom.game.players.len() {
        return;
    }
    let mo = match doom.game.players[vp].mo {
        Some(m) => m,
        None => return,
    };
    if mo >= doom.level.mobjs.len() {
        return;
    }
    let (mx, my, mangle) = (
        doom.level.mobjs[mo].x,
        doom.level.mobjs[mo].y,
        doom.level.mobjs[mo].angle,
    );
    let (viewz, extralight, fixedcolormap) = (
        doom.game.players[vp].viewz,
        doom.game.players[vp].extralight,
        doom.game.players[vp].fixedcolormap,
    );
    doom.render.viewplayer = vp;
    doom.render.viewx = mx;
    doom.render.viewy = my;
    doom.render.viewangle = mangle.wrapping_add(doom.render.viewangleoffset);
    doom.render.extralight = extralight;
    doom.render.viewz = viewz;
    doom.render.viewsin = fine_sine(doom.render.viewangle);
    doom.render.viewcos = fine_cosine(doom.render.viewangle);
    if fixedcolormap != 0 {
        let ofs = (fixedcolormap as usize) * 256;
        doom.render.fixedcolormap = Some(ofs);
        let mut i: usize = 0;
        while i < MAXLIGHTSCALE {
            doom.render.scalelightfixed[i] = ofs;
            i = i + 1;
        }
    } else {
        doom.render.fixedcolormap = None;
    }
    doom.level.validcount = doom.level.validcount.wrapping_add(1);
}

// R_RenderPlayerView: SetupFrame, ClearClipSegs,
// ClearDrawSegs, ClearPlanes, ClearSprites, RenderBSPNode
// (from the root node), DrawPlanes, DrawMasked.
pub fn render_player_view(doom: &mut Doom) {
    setup_frame(doom);
    clear_clip_segs(&mut doom.render);
    clear_draw_segs(&mut doom.render);
    clear_planes(&mut doom.render);
    clear_sprites(&mut doom.render);
    let root = if doom.level.nodes.is_empty() {
        -1
    } else {
        (doom.level.nodes.len() - 1) as i32
    };
    render_bsp_node(doom, root);
    draw_planes(doom);
    draw_masked(doom);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d_iwad::Skill;
    use crate::doom::Doom;
    use crate::p_setup::setup_level;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    #[test]
    fn init_light_tables_fills_zlight_and_scalelight() {
        let mut doom = load_doom();
        init_light_tables(&mut doom.render, &doom.video);
        // zlight: startmap for light row 0 is (15*2)*32/16
        // = 60; j = 0 gives scale = FixedDiv(160*FRACUNIT,
        // 1<<20) >> 12 = 655360 >> 12 = 160, so level
        // 60 - 160/2 = -20 clamps to 0 -> offset 0 (the
        // closest distance is full bright at every light
        // level). Far away the level stays 60 and clamps
        // to 31 -> offset 31*256.
        assert_eq!(doom.render.zlight[0][0], 0);
        // Row 15 (brightest): startmap 0, level clamps to 0.
        assert_eq!(doom.render.zlight[15][0], 0);
        assert_eq!(doom.render.zlight[0][127], 31 * 256);
        // Far distance is darker (larger offset) than near.
        assert!(doom.render.zlight[0][127] > doom.render.zlight[0][0]);
        // scalelight: row 0, j = 0 -> level 60 clamps to
        // 31; row 8 (startmap 28) falls from 28 at j = 0
        // to 28 - 47/2 = 5 at j = 47.
        assert_eq!(doom.render.scalelight[0][0], 31 * 256);
        assert_eq!(doom.render.scalelight[8][0], 28 * 256);
        assert_eq!(doom.render.scalelight[8][47], 5 * 256);
        assert_eq!(doom.render.scalelight[15][0], 0);
        // scalelightfixed starts at the full-bright table.
        assert_eq!(doom.render.scalelightfixed[0], 0);
        assert_eq!(doom.render.scalelightfixed[47], 0);
    }

    #[test]
    fn execute_set_view_size_sets_320x168_view() {
        let mut render = Render::new();
        execute_set_view_size(&mut render, 10, 0);
        assert_eq!(render.scaledviewwidth, 320);
        assert_eq!(render.viewwidth, 320);
        assert_eq!(render.viewheight, 168);
        assert_eq!(render.centerx, 160);
        assert_eq!(render.centery, 84);
        assert_eq!(render.centerxfrac, 160 << FRACBITS);
        assert_eq!(render.centeryfrac, 84 << FRACBITS);
        assert_eq!(render.projection, 160 << FRACBITS);
        assert_eq!(render.detailshift, 0);
        assert_eq!(render.pspritescale, FRACUNIT);
        assert_eq!(render.pspriteiscale, FRACUNIT);
        assert_eq!(render.viewwindowx, 0);
        assert_eq!(render.viewwindowy, 0);
        assert_eq!(render.screenheightarray[0], 168);
        assert_eq!(render.screenheightarray[319], 168);
        // The view tables are filled: clipangle is the
        // xtoviewangle of column 0, and the mapping is
        // symmetric (column 160 maps to angle 0).
        assert_eq!(render.clipangle, render.xtoviewangle[0]);
        assert_eq!(render.xtoviewangle[160], 0);
        assert!(render.clipangle > 0);
        // yslope / distscale are positive (finite).
        assert!(render.yslope[0] > 0);
        assert!(render.yslope[167] > 0);
        assert!(render.distscale[0] > 0);
        assert!(render.distscale[160] > 0);
    }

    #[test]
    fn init_render_sets_up_the_whole_renderer() {
        let mut doom = load_doom();
        init_render(&mut doom);
        assert_eq!(doom.render.viewwidth, 320);
        assert_eq!(doom.render.viewheight, 168);
        assert_eq!(doom.render.centery, 84);
        assert_eq!(doom.render.skytexturemid, 100 * FRACUNIT);
        assert_eq!(doom.render.fuzzoffset[0], 320);
        // Translation tables: green ramp maps to gray.
        assert_eq!(doom.render.translations[0][0x70], 0x60);
        assert_eq!(doom.render.translations[2][0x7f], 0x2f);
        // Textures and sprites are loaded.
        assert!(doom.rdata.textures.len() > 0);
        assert_eq!(doom.rdata.numsprites, 138);
        // Light tables are filled.
        assert_eq!(doom.render.zlight[0][0], 0);
        assert_eq!(doom.render.zlight[0][127], 31 * 256);
        assert_eq!(doom.render.scalelight[0][0], 31 * 256);
    }

    #[test]
    fn setup_frame_reads_the_console_player() {
        let mut doom = load_doom();
        init_render(&mut doom);
        setup_level(&mut doom, 1, 1, 1, Skill::Medium);
        // The spawned player's view height, as play sets it.
        let mo = doom.game.players[0].mo.expect("player spawned");
        doom.game.players[0].viewz = doom.level.mobjs[mo].z + 41 * FRACUNIT;
        doom.game.display_player = 0;
        setup_frame(&mut doom);
        assert_eq!(doom.render.viewplayer, 0);
        assert_eq!(doom.render.viewx, doom.level.mobjs[mo].x);
        assert_eq!(doom.render.viewy, doom.level.mobjs[mo].y);
        assert_eq!(doom.render.viewz, doom.level.mobjs[mo].z + 41 * FRACUNIT);
        assert_eq!(doom.render.viewangle, doom.level.mobjs[mo].angle);
        assert_eq!(doom.render.viewsin, fine_sine(doom.render.viewangle));
        assert_eq!(doom.render.viewcos, fine_cosine(doom.render.viewangle));
        // No fixed colormap without invulnerability.
        assert!(doom.render.fixedcolormap.is_none());
        // Invulnerability sets the fixed colormap (offset
        // 1*256) and fills scalelightfixed with it.
        doom.game.players[0].fixedcolormap = 1;
        setup_frame(&mut doom);
        assert_eq!(doom.render.fixedcolormap, Some(256));
        assert_eq!(doom.render.scalelightfixed[0], 256);
        assert_eq!(doom.render.scalelightfixed[47], 256);
    }

    #[test]
    fn render_player_view_e1m1_is_nonblack_and_deterministic() {
        let mut doom = load_doom();
        init_render(&mut doom);
        setup_level(&mut doom, 1, 1, 1, Skill::Medium);
        let mo = doom.game.players[0].mo.expect("player spawned");
        doom.game.players[0].viewz = doom.level.mobjs[mo].z + 41 * FRACUNIT;
        doom.game.display_player = 0;
        // Sky must be set for the ceiling to draw (the
        // level-load path sets it; do it here as it does).
        let sky: [u8; 8] = [b'F', b'_', b'S', b'K', b'Y', b'1', 0, 0];
        doom.render.skyflatnum =
            crate::r_data::flat_num_for_name(&doom.rdata, &doom.wad, &sky);
        doom.render.skytexture =
            crate::r_data::texture_num_for_name(&doom.rdata, &{
                let mut n = [0u8; 8];
                n[0] = b'S';
                n[1] = b'K';
                n[2] = b'Y';
                n[3] = b'1';
                n
            });
        let mut frames: [[u8; 64000]; 2] = [[0u8; 64000]; 2];
        let mut pass = 0;
        while pass < 2 {
            doom.video.clear(0);
            render_player_view(&mut doom);
            frames[pass] = doom.video.frame;
            pass = pass + 1;
        }
        assert_eq!(frames[0], frames[1]);
        // The frame is not black: walls, floor and ceiling
        // all draw in the start room.
        let mut nonzero = 0usize;
        let mut i: usize = 0;
        while i < 64000 {
            if frames[0][i] != 0 {
                nonzero = nonzero + 1;
            }
            i = i + 1;
        }
        assert!(nonzero > 10000, "E1M1 frame is mostly black: {}", nonzero);
        // The view rows (0..167) draw; the status-bar rows
        // stay clear (the renderer never touches them).
        let mut view_drawn = false;
        let mut y: usize = 0;
        while y < 168 {
            if frames[0][y * 320 + 160] != 0 {
                view_drawn = true;
            }
            y = y + 1;
        }
        assert!(view_drawn);
        let mut sbar_clear = true;
        let mut y: usize = 168;
        while y < 200 {
            let mut x: usize = 0;
            while x < 320 {
                if frames[0][y * 320 + x] != 0 {
                    sbar_clear = false;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(sbar_clear);
    }
}
