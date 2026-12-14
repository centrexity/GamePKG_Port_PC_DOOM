// Sky (r_sky.c).
//
// Contract (fixed so the other renderer modules can call it):
// - `init_sky_map(render)`: R_InitSkyMap — set
//   render.skytexturemid = 100*FRACUNIT.
// - `draw_sky_plane(render, video, wad, rdata, plane)`:
//   R_DrawSkyPlane — draw the sky visplane `plane` (index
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
//   (full bright, table 0 — offset 0 into Video.colormap),
//   dc_texturemid = skytexturemid, and per column the
//   angle (viewangle + xtoviewangle[x]) >> ANGLETOSKYSHIFT
//   selects the sky texture column, drawn with the plain
//   column drawer (whose &127 wrap this guest selects by
//   leaving dc_texheight at 0).
// - get_column masks the column by the sky texture's
//   widthmask, so the 0..1023 angle range wraps over the
//   256-wide SKY1 texture exactly as in C.

use crate::fixed::FRACUNIT;
use crate::r_data::get_column;
use crate::r_defs::{RData, ANGLETOSKYSHIFT};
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
    let pl = render.visplanes[plane];
    if pl.minx > pl.maxx {
        return;
    }
    // Full bright, psprite scale, sky texture midpoint;
    // dc_texheight 0 selects the vanilla &127 column wrap.
    render.dc_iscale = render.pspriteiscale;
    render.dc_colormap = 0;
    render.dc_texturemid = render.skytexturemid;
    render.dc_texheight = 0;
    let mut x = pl.minx;
    while x <= pl.maxx {
        if x >= 0 && x < 320 {
            let yl = pl.top[x as usize] as i32;
            let yh = pl.bottom[x as usize] as i32;
            if yl <= yh {
                let angle =
                    (render.viewangle.wrapping_add(render.xtoviewangle[x as usize]))
                        >> ANGLETOSKYSHIFT;
                render.dc_x = x;
                render.dc_yl = yl;
                render.dc_yh = yh;
                let column = get_column(rdata, wad, render.skytexture, angle as i32);
                draw_column(render, video, &column);
            }
        }
        x = x + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doom::Doom;
    use crate::fixed::FRACBITS;
    use crate::r_data::{init_data, texture_num_for_name};
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    fn name8(s: &str) -> [u8; 8] {
        let mut n = [0u8; 8];
        let b = s.as_bytes();
        let mut i: usize = 0;
        while i < 8 && i < b.len() {
            n[i] = b[i];
            i = i + 1;
        }
        n
    }

    #[test]
    fn init_sky_map_sets_texturemid() {
        let mut render = Render::new();
        render.skytexturemid = 0;
        init_sky_map(&mut render);
        assert_eq!(render.skytexturemid, 100 * FRACUNIT);
    }

    #[test]
    fn draw_sky_plane_writes_and_is_deterministic() {
        let mut doom = load_doom();
        init_data(&mut doom);
        doom.render.skytexture = texture_num_for_name(&doom.rdata, &name8("SKY1"));
        assert!(doom.render.skytexture >= 0);
        init_sky_map(&mut doom.render);
        doom.render.pspriteiscale = FRACUNIT;
        doom.render.viewangle = 0;
        doom.render.centery = 84;
        doom.render.centeryfrac = 84 << FRACBITS;
        // One sky plane covering columns 100..110, rows 50..60.
        doom.render.num_visplanes = 1;
        doom.render.visplanes[0].minx = 100;
        doom.render.visplanes[0].maxx = 110;
        let mut x: usize = 100;
        while x <= 110 {
            doom.render.visplanes[0].top[x] = 50;
            doom.render.visplanes[0].bottom[x] = 60;
            x = x + 1;
        }
        // Two runs on fresh videos must be byte-identical.
        let mut frames: [[u8; 64000]; 2] = [[0u8; 64000]; 2];
        let mut pass = 0;
        while pass < 2 {
            let mut video = Video::new();
            video.load_colormap(&doom.wad);
            draw_sky_plane(
                &mut doom.render,
                &mut video,
                &doom.wad,
                &mut doom.rdata,
                0,
            );
            frames[pass] = video.frame;
            pass = pass + 1;
        }
        assert_eq!(frames[0], frames[1]);
        // Something was actually drawn in the plane's rows.
        let mut drawn = false;
        let mut y: usize = 50;
        while y <= 60 {
            let mut x: usize = 100;
            while x <= 110 {
                if frames[0][y * 320 + x] != 0 {
                    drawn = true;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(drawn);
        // Nothing was drawn outside the plane's columns.
        assert_eq!(frames[0][55 * 320 + 99], 0);
        assert_eq!(frames[0][55 * 320 + 111], 0);
        assert_eq!(frames[0][49 * 320 + 105], 0);
        assert_eq!(frames[0][61 * 320 + 105], 0);
    }

    #[test]
    fn draw_sky_plane_skips_bad_planes() {
        let mut doom = load_doom();
        init_data(&mut doom);
        doom.render.skytexture = texture_num_for_name(&doom.rdata, &name8("SKY1"));
        init_sky_map(&mut doom.render);
        doom.render.pspriteiscale = FRACUNIT;
        // No planes at all: index 0 is out of range.
        let mut video = Video::new();
        video.load_colormap(&doom.wad);
        let before = video.frame;
        draw_sky_plane(&mut doom.render, &mut video, &doom.wad, &mut doom.rdata, 0);
        assert_eq!(video.frame, before);
        // An empty plane (minx > maxx) draws nothing.
        doom.render.num_visplanes = 1;
        doom.render.visplanes[0].minx = 10;
        doom.render.visplanes[0].maxx = 9;
        draw_sky_plane(&mut doom.render, &mut video, &doom.wad, &mut doom.rdata, 0);
        assert_eq!(video.frame, before);
    }
}
