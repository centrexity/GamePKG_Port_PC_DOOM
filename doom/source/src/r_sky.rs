// Sky (r_sky.c).
//
// Contract (fixed so the other renderer modules can call it):
// - `init_sky_map(render)`: R_InitSkyMap â€” set
//   render.skytexturemid = 100*FRACUNIT.
// - `draw_sky_plane(render, video, wad, rdata, plane)`:
//   R_DrawSkyPlane â€” draw the sky visplane `plane` (index
//   into render.visplanes) using the sky texture column
//   (r_data::get_column on render.skytexture) at full
//   brightness. Called from r_plane::draw_planes when a
//   visplane's picnum == render.skyflatnum.
//
// Notes on the C source (r_sky.c / r_plane.c), for the next
// workers:
// - Upstream r_sky.c only defines R_InitSkyMap; the sky
//   drawing itself is inline in R_DrawPlanes (r_plane.c):
//   dc_iscale = pspriteiscale, dc_colormap = colormaps
//   (full bright, table 0 â€” offset 0 into Video.colormap),
//   dc_texturemid = skytexturemid, and per column the
//   angle (viewangle + xtoviewangle[x]) >> ANGLETOSKYSHIFT
//   selects the sky texture column, drawn with the plain
//   column drawer (whose &127 wrap this guest selects by
//   leaving dc_texheight at 0).
// - get_column masks the column by the sky texture's
//   widthmask, so the 0..1023 angle range wraps over the
//   256-wide SKY1 texture exactly as in C.

use crate::fixed::FRACUNIT;
use crate::r_data::get_column_slice;
use crate::r_defs::{RData, ANGLETOSKYSHIFT, MAX_INTERNAL_W, VISPLANE_EMPTY};
use crate::r_draw::draw_column;
use crate::r_main::Render;
use crate::video::Video;
use crate::wad::Wad;

// R_InitSkyMap: the sky texture is centred 100 units
// below the view (in fixed point).
pub fn init_sky_map(render: &mut Render) {
    render.skytexturemid = 100 * FRACUNIT;
}

// R_DrawSkyPlane (the sky branch of R_DrawPlanes): draw
// visplane `plane` (index into render.visplanes) as sky.
// Out-of-range plane indices, empty planes, and columns
// outside the screen are skipped, never panicking.
pub fn draw_sky_plane(
    render: &mut Render,
    video: &mut Video,
    wad: &Wad,
    rdata: &mut RData,
    plane: usize,
) {
    if plane >= render.num_visplanes {
        return;
    }
    let minx = render.visplanes[plane].minx;
    let maxx = render.visplanes[plane].maxx;
    if minx > maxx {
        return;
    }
    let max_w = if render.screen_w > 0 && render.screen_w <= (MAX_INTERNAL_W as i32) {
        render.screen_w
    } else {
        320
    };
    // Full bright, psprite scale, sky texture midpoint;
    // dc_texheight 0 selects the vanilla &127 column wrap.
    render.dc_iscale = render.pspriteiscale;
    render.dc_colormap = 0;
    render.dc_texturemid = render.skytexturemid;
    render.dc_texheight = 0;
    let mut x = minx;
    while x <= maxx {
        if x >= 0 && x < max_w {
            let yl_u16 = render.visplanes[plane].top[x as usize];
            let yh_u16 = render.visplanes[plane].bottom[x as usize];
            if yl_u16 != VISPLANE_EMPTY {
                let yl = yl_u16 as i32;
                let yh = yh_u16 as i32;
                if yl <= yh {
                    let angle =
                        (render.viewangle.wrapping_add(render.xtoviewangle[x as usize]))
                            >> ANGLETOSKYSHIFT;
                    render.dc_x = x;
                    render.dc_yl = yl;
                    render.dc_yh = yh;
                    let column = get_column_slice(rdata, wad, render.skytexture, angle as i32);
                    draw_column(render, video, column);
                }
            }
        }
        x = x + 1;
    }
}
