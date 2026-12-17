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
use crate::fixed::{fixed_div, fixed_mul, FRACBITS, FRACUNIT};
use crate::r_bsp::{clear_clip_segs, clear_draw_segs, render_bsp_node};
use crate::r_data::init_data;
use crate::r_defs::{
    ClipSeg, DISTMAP, DrawSeg, FIELDOFVIEW, LIGHTSCALESHIFT, LIGHTZSHIFT, NUMCOLORMAPS,
    VisPlane, VisSprite, MAXDRAWSEGS, MAXLIGHTSCALE, MAXLIGHTZ, MAXOPENINGS, MAXSEGS,
    MAXVISPLANES, MAXVISSPRITES, MAX_INTERNAL_H, MAX_INTERNAL_W,
};
use crate::r_draw::{init_buffer, init_translation_tables};
use crate::r_plane::{clear_planes, draw_planes};
use crate::r_sky::init_sky_map;
use crate::r_things::{clear_sprites, draw_masked, init_sprites};
use crate::tables::{
    fine_cosine, fine_sine, ANG90, ANGLETOFINESHIFT, FINEANGLES, FINECOSINE, FINEMASK,
    FINETANGENT,
};
use crate::video::Video;

pub struct Render {
    // POV (r_main.c).
    pub viewx: i32,
    pub viewy: i32,
    pub viewz: i32,
    pub viewangle: u32,
    pub viewplayer: usize,
    pub viewsin: i32,
    pub viewcos: i32,
    pub viewangleoffset: u32,
    // View size (r_main.c / r_draw.c).
    pub scale: i32,
    pub screen_w: i32,
    pub screen_h: i32,
    pub viewwidth: i32,
    pub viewheight: i32,
    pub viewwindowx: i32,
    pub viewwindowy: i32,
    pub scaledviewwidth: i32,
    pub centerx: i32,
    pub centery: i32,
    pub centerxfrac: i32,
    pub centeryfrac: i32,
    pub projection: i32,
    pub detailshift: i32,
    pub clipangle: u32,
    pub viewangletox: [i32; 4096], // FINEANGLES/2
    pub xtoviewangle: [u32; MAX_INTERNAL_W + 1], // MAX_INTERNAL_W+1
    pub extralight: i32,
    // fixedcolormap: Some(offset) while the player has a fixed
    // colormap (invulnerability); None otherwise.
    pub fixedcolormap: Option<usize>,
    pub walllights_light: i32,
    pub spritelights_light: i32,
    pub scalelight: [[usize; MAXLIGHTSCALE]; 16],
    pub scalelightfixed: [usize; MAXLIGHTSCALE],
    pub zlight: [[usize; MAXLIGHTZ]; 16],
    pub yslope: [i32; MAX_INTERNAL_H],
    pub distscale: [i32; MAX_INTERNAL_W],
    // Visplanes (r_plane.c).
    pub visplanes: Vec<VisPlane>,
    pub num_visplanes: usize,
    pub floorplane: Option<usize>,
    pub ceilingplane: Option<usize>,
    pub openings: Vec<i16>,
    pub lastopening: usize,
    pub floorclip: [i16; MAX_INTERNAL_W],
    pub ceilingclip: [i16; MAX_INTERNAL_W],
    pub spanstart: [i32; MAX_INTERNAL_H],
    pub spanstop: [i32; MAX_INTERNAL_H],
    pub planeheight: i32,
    pub basexscale: i32,
    pub baseyscale: i32,
    pub cachedheight: [i32; MAX_INTERNAL_H],
    pub cacheddistance: [i32; MAX_INTERNAL_H],
    pub cachedxstep: [i32; MAX_INTERNAL_H],
    pub cachedystep: [i32; MAX_INTERNAL_H],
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
    pub rw_normalangle: u32,
    pub rw_angle1: i32,
    pub rw_x: i32,
    pub rw_stopx: i32,
    pub rw_centerangle: u32,
    pub rw_offset: i32,
    pub rw_distance: i32,
    pub rw_scale: i32,
    pub rw_scalestep: i32,
    pub rw_midtexturemid: i32,
    pub rw_toptexturemid: i32,
    pub rw_bottomtexturemid: i32,
    pub worldtop: i32,
    pub worldbottom: i32,
    pub worldhigh: i32,
    pub worldlow: i32,
    pub pixhigh: i32,
    pub pixlow: i32,
    pub pixhighstep: i32,
    pub pixlowstep: i32,
    pub topfrac: i32,
    pub topstep: i32,
    pub bottomfrac: i32,
    pub bottomstep: i32,
    // Things (r_things.c).
    pub pspritescale: i32,
    pub pspriteiscale: i32,
    pub negonearray: [i16; MAX_INTERNAL_W],
    pub screenheightarray: [i32; MAX_INTERNAL_W],
    pub vissprites: [VisSprite; MAXVISSPRITES],
    pub num_vissprites: usize,
    pub sorted_head: i32, // index of first sorted vissprite, -1 = none
    pub spryscale: i32,
    pub sprtopscreen: i32,
    pub clipbot: [i16; MAX_INTERNAL_W],
    pub cliptop: [i16; MAX_INTERNAL_W],
    pub mfloorclip: [i16; MAX_INTERNAL_W],
    pub mceilingclip: [i16; MAX_INTERNAL_W],
    // Draw column / span params (r_draw.c). dc_source /
    // ds_source are slice parameters to the draw functions,
    // not fields (see the header comment).
    pub dc_colormap: usize,
    pub dc_x: i32,
    pub dc_yl: i32,
    pub dc_yh: i32,
    pub dc_iscale: i32,
    pub dc_texturemid: i32,
    pub dc_texheight: i32,
    pub ds_y: i32,
    pub ds_x1: i32,
    pub ds_x2: i32,
    pub ds_colormap: usize,
    pub ds_xfrac: i32,
    pub ds_yfrac: i32,
    pub ds_xstep: i32,
    pub ds_ystep: i32,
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
    pub skytexturemid: i32,
    // View-size setting (R_SetViewSize args; the guest applies
    // them immediately, no deferred flag).
    pub setblocks: i32,
    pub setdetail: i32,
}

impl Render {
    pub fn new() -> Render {
        let mut visplanes: Vec<VisPlane> = Vec::new();
        let mut vp_i: usize = 0;
        while vp_i < MAXVISPLANES {
            visplanes.push(VisPlane::new());
            vp_i = vp_i + 1;
        }
        let mut openings: Vec<i16> = Vec::new();
        openings.resize(MAXOPENINGS, 0i16);
        Render {
            viewx: 0,
            viewy: 0,
            viewz: 0,
            viewangle: 0,
            viewplayer: 0,
            viewsin: 0,
            viewcos: 0,
            viewangleoffset: 0,
            scale: 1,
            screen_w: 320,
            screen_h: 200,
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
            xtoviewangle: [0u32; MAX_INTERNAL_W + 1],
            extralight: 0,
            fixedcolormap: None,
            walllights_light: 0,
            spritelights_light: 0,
            scalelight: [[0usize; MAXLIGHTSCALE]; 16],
            scalelightfixed: [0usize; MAXLIGHTSCALE],
            zlight: [[0usize; MAXLIGHTZ]; 16],
            yslope: [0; MAX_INTERNAL_H],
            distscale: [0; MAX_INTERNAL_W],
            visplanes: visplanes,
            num_visplanes: 0,
            floorplane: None,
            ceilingplane: None,
            openings: openings,
            lastopening: 0,
            floorclip: [0i16; MAX_INTERNAL_W],
            ceilingclip: [0i16; MAX_INTERNAL_W],
            spanstart: [0i32; MAX_INTERNAL_H],
            spanstop: [0i32; MAX_INTERNAL_H],
            planeheight: 0,
            basexscale: 0,
            baseyscale: 0,
            cachedheight: [0; MAX_INTERNAL_H],
            cacheddistance: [0; MAX_INTERNAL_H],
            cachedxstep: [0; MAX_INTERNAL_H],
            cachedystep: [0; MAX_INTERNAL_H],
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
            negonearray: [-1i16; MAX_INTERNAL_W],
            screenheightarray: [0i32; MAX_INTERNAL_W],
            vissprites: [VisSprite::new(); MAXVISSPRITES],
            num_vissprites: 0,
            sorted_head: -1,
            spryscale: 0,
            sprtopscreen: 0,
            clipbot: [0i16; MAX_INTERNAL_W],
            cliptop: [0i16; MAX_INTERNAL_W],
            mfloorclip: [0i16; MAX_INTERNAL_W],
            mceilingclip: [0i16; MAX_INTERNAL_W],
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
// - `render_player_view(doom)`: R_RenderPlayerView â€”
//   SetupFrame, ClearClipSegs, ClearDrawSegs, ClearPlanes,
//   ClearSprites, RenderBSPNode, DrawPlanes, DrawMasked.
// - `setup_frame(doom)`: R_SetupFrame â€” set the view
//   position/angle from the console player, the light
//   tables, the fixed colormap, and the viewangletox /
//   xtoviewangle tables.
// - `execute_set_view_size(render, blocks, detail)`:
//   R_ExecuteSetViewSize â€” set the view size (the port uses
//   blocks 10, detail 0: 320x168, centery 84).
// - `init_render(doom)`: R_Init â€” init_data, init_sprites,
//   init_light_tables, init_sky_map,
//   init_translation_tables, init_buffer,
//   execute_set_view_size(10, 0).
// - `init_light_tables(render, video)`: R_InitLightTables â€”
//   fill scalelight / scalelightfixed / zlight (offsets into
//   Video.colormap) from the light tables.

// ---- view / render entry points (r_main.c) ----

// R_InitTextureMapping: fill viewangletox / xtoviewangle /
// clipangle for the current view size (see the r_bsp tests'
// local copy â€” this is the real one). viewwidth must already
// be set; the fencepost entries (-1 / viewwidth+1) are taken
// out afterwards, as in C.
fn init_texture_mapping(render: &mut Render) {
    let max_w = if render.screen_w > 0 && render.screen_w <= (MAX_INTERNAL_W as i32) {
        render.screen_w
    } else {
        320
    };
    let viewwidth = if render.viewwidth > 0 && render.viewwidth <= max_w {
        render.viewwidth
    } else {
        max_w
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
    let sw = if render.screen_w > 0 && render.screen_w <= (MAX_INTERNAL_W as i32) {
        render.screen_w
    } else {
        320
    };
    let viewwidth = if render.viewwidth > 0 {
        render.viewwidth
    } else {
        sw
    };
    let detailshift = render.detailshift;
    let mut i: usize = 0;
    while i < 16 {
        let startmap = ((16 - 1 - i as i32) * 2) * NUMCOLORMAPS as i32 / 16;
        let mut j: usize = 0;
        while j < MAXLIGHTSCALE {
            let mut level =
                startmap - (j as i32) * sw / (viewwidth << detailshift) / DISTMAP;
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
// this function fills in C â€” scalelight changes with view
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
// (10) and `detail` (0) â€” 320x168, centery 84 â€” including
// the psprite scales, the plane slopes / distance scales,
// the view-window origin, and the scalelight table. The
// guest applies the size immediately (no deferred flag).
pub fn execute_set_view_size(render: &mut Render, blocks: i32, detail: i32) {
    let s = if render.scale >= 1 && render.scale <= 4 {
        render.scale
    } else {
        1
    };
    let sw = 320 * s;
    let sh = 200 * s;
    render.screen_w = sw;
    render.screen_h = sh;
    render.setblocks = blocks;
    render.setdetail = detail;
    if blocks == 11 {
        render.scaledviewwidth = sw;
        render.viewheight = sh;
    } else {
        render.scaledviewwidth = blocks * 32 * s;
        render.viewheight = ((blocks * 168 / 10) & !7) * s;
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
    render.viewwindowx = (sw - render.scaledviewwidth) >> 1;
    if render.scaledviewwidth == sw {
        render.viewwindowy = 0;
    } else {
        render.viewwindowy = (sh - 32 * s - render.viewheight) >> 1;
    }
    init_buffer(render);
    init_texture_mapping(render);
    // Psprite scales.
    render.pspritescale = (FRACUNIT as i64 * render.viewwidth as i64 / 320) as i32;
    render.pspriteiscale = if render.viewwidth != 0 {
        (FRACUNIT as i64 * 320 / render.viewwidth as i64) as i32
    } else {
        FRACUNIT
    };
    // Thing clipping.
    let mut i: usize = 0;
    while i < render.viewwidth as usize && i < MAX_INTERNAL_W {
        render.screenheightarray[i] = render.viewheight;
        i = i + 1;
    }
    // Planes: yslope per row, distscale per column.
    let mut y: usize = 0;
    while y < render.viewheight as usize && y < MAX_INTERNAL_H {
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
    while x < render.viewwidth as usize && x < MAX_INTERNAL_W {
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
// viewed player (displayplayer â€” the console player in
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
