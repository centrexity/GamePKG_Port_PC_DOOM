// Low-level column / span drawing (r_draw.c).
//
// Supports 1x..4x internal resolution (320x200 up to 1280x800) with
// bit-exact vanilla math at 1x and SIMD-accelerated texel stepping in
// draw_column and draw_span via GamePKG's compile-time SIMD helpers.

use crate::fixed::FRACBITS;
use crate::r_data::flat_num_for_name;
use crate::r_defs::RData;
use crate::r_main::Render;
use crate::video::Video;
use crate::wad::Wad;

// FUZZSIGN table (r_draw.c): 50 entries, +1 or -1 screen row.
const FUZZSIGN: [i32; 50] = [
    1, -1, 1, -1, 1, 1, -1, 1, 1, -1, 1, 1, 1, -1, 1, 1, 1, -1, -1, -1, -1, 1, -1, -1, 1, 1, 1, 1,
    -1, 1, -1, 1, 1, -1, -1, 1, 1, -1, -1, -1, -1, 1, 1, 1, 1, -1, 1, 1, -1, 1,
];

fn colormap_at(video: &Video, offset: usize, index: u8) -> Option<u8> {
    match video.colormap.get(offset + (index as usize)) {
        Some(v) => Some(*v),
        None => None,
    }
}

fn wall_index(render: &Render, frac: i32) -> usize {
    if render.dc_texheight > 0 {
        let wrapped = frac.rem_euclid(render.dc_texheight);
        (wrapped >> FRACBITS) as usize
    } else {
        ((frac >> FRACBITS) & 127) as usize
    }
}

// R_DrawColumn: draw one wall column. Uses GamePKG 8-wide SIMD stepping on
// standard 128-tall textures (and sky) for bit-exact output at higher speed.
pub fn draw_column(render: &mut Render, video: &mut Video, source: &[u8]) {
    let count = render.dc_yh - render.dc_yl;
    if count < 0 {
        return;
    }
    let stride = video.width;
    let sw = video.width as i32;
    let sh = video.height as i32;
    let low = render.detailshift != 0;
    let x = if low {
        (render.dc_x << 1).wrapping_add(render.viewwindowx)
    } else {
        render.dc_x.wrapping_add(render.viewwindowx)
    };
    if x < 0 || x >= sw {
        return;
    }
    let fracstep = render.dc_iscale;
    let mut frac = render
        .dc_texturemid
        .wrapping_add((render.dc_yl.wrapping_sub(render.centery)).wrapping_mul(fracstep));
    let colormap = render.dc_colormap;
    let mut y = render.dc_yl;
    let yh = render.dc_yh;

    // Fast SIMD path for standard 128-pixel-tall columns when fully on-screen
    // and colormap + source fit cleanly (high-detail mode).
    let standard_128 = !low
        && (render.dc_texheight == 0 || render.dc_texheight == (128 << FRACBITS))
        && source.len() >= 128;
    let y0 = y.wrapping_add(render.viewwindowy);
    let y1 = yh.wrapping_add(render.viewwindowy);
    if standard_128 && y0 >= 0 && y1 < sh && colormap + 256 <= video.colormap.len() {
        let cmap = &video.colormap[colormap..colormap + 256];
        let src = &source[..128];
        let step_u = fracstep as u32;
        let mut sy = y0 as usize;
        let sy_end = (y1 as usize) + 1;
        let sx = x as usize;
        let frame = &mut video.frame[..sy_end * stride];
        let mut dest = sy * stride + sx;
        let mut f_rem = frac as u32;
        if sy + 8 <= sy_end {
            let mut fvec = [
                f_rem,
                f_rem.wrapping_add(step_u),
                f_rem.wrapping_add(step_u.wrapping_mul(2)),
                f_rem.wrapping_add(step_u.wrapping_mul(3)),
                f_rem.wrapping_add(step_u.wrapping_mul(4)),
                f_rem.wrapping_add(step_u.wrapping_mul(5)),
                f_rem.wrapping_add(step_u.wrapping_mul(6)),
                f_rem.wrapping_add(step_u.wrapping_mul(7)),
            ];
            let step8 = [step_u.wrapping_mul(8); 8];
            while sy + 8 <= sy_end {
                let shifted = crate::gamepkg::simd_u32x8_shr(fvec, 16);
                frame[dest] = cmap[src[(shifted[0] & 127) as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[src[(shifted[1] & 127) as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[src[(shifted[2] & 127) as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[src[(shifted[3] & 127) as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[src[(shifted[4] & 127) as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[src[(shifted[5] & 127) as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[src[(shifted[6] & 127) as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[src[(shifted[7] & 127) as usize] as usize];
                dest = dest + stride;
                fvec = crate::gamepkg::simd_u32x8_add(fvec, step8);
                sy = sy + 8;
            }
            f_rem = fvec[0];
        }
        while sy < sy_end {
            frame[dest] = cmap[src[((f_rem >> 16) & 127) as usize] as usize];
            dest = dest + stride;
            f_rem = f_rem.wrapping_add(step_u);
            sy = sy + 1;
        }
        return;
    }

    while y <= yh {
        let sy = y.wrapping_add(render.viewwindowy);
        if sy >= 0 && sy < sh {
            let idx = wall_index(render, frac);
            if idx < source.len() {
                let src = source[idx];
                match colormap_at(video, colormap, src) {
                    Some(c) => {
                        let dst = (sy as usize) * stride + (x as usize);
                        video.frame[dst] = c;
                        if low && x + 1 < sw {
                            video.frame[dst + 1] = c;
                        }
                    }
                    None => {}
                }
            }
        }
        frac = frac.wrapping_add(fracstep);
        y = y + 1;
    }
}

pub fn draw_sprite_column(render: &mut Render, video: &mut Video, source: &[u8]) {
    let count = render.dc_yh - render.dc_yl;
    if count < 0 {
        return;
    }
    let stride = video.width;
    let sw = video.width as i32;
    let sh = video.height as i32;
    let low = render.detailshift != 0;
    let x = if low {
        (render.dc_x << 1).wrapping_add(render.viewwindowx)
    } else {
        render.dc_x.wrapping_add(render.viewwindowx)
    };
    if x < 0 || x >= sw {
        return;
    }
    let fracstep = render.dc_iscale;
    let mut frac = render
        .dc_texturemid
        .wrapping_add((render.dc_yl.wrapping_sub(render.centery)).wrapping_mul(fracstep));
    let colormap = render.dc_colormap;
    let y0 = render.dc_yl.wrapping_add(render.viewwindowy);
    let y1 = render.dc_yh.wrapping_add(render.viewwindowy);
    if !low && y0 >= 0 && y1 < sh && colormap + 256 <= video.colormap.len() && !source.is_empty() {
        let cmap = &video.colormap[colormap..colormap + 256];
        let mut sy = y0 as usize;
        let sy_end = (y1 as usize) + 1;
        let sx = x as usize;
        let frame = &mut video.frame[..sy_end * stride];
        let mut dest = sy * stride + sx;
        let slen = source.len();
        let last_frac = (frac as i64) + (count as i64) * (fracstep as i64);
        if sy + 8 <= sy_end
            && frac >= 0
            && fracstep >= 0
            && last_frac >= 0
            && ((last_frac >> FRACBITS) as usize) < slen
        {
            let step_u = fracstep as u32;
            let f0 = frac as u32;
            let mut fvec = [
                f0,
                f0.wrapping_add(step_u),
                f0.wrapping_add(step_u.wrapping_mul(2)),
                f0.wrapping_add(step_u.wrapping_mul(3)),
                f0.wrapping_add(step_u.wrapping_mul(4)),
                f0.wrapping_add(step_u.wrapping_mul(5)),
                f0.wrapping_add(step_u.wrapping_mul(6)),
                f0.wrapping_add(step_u.wrapping_mul(7)),
            ];
            let step8 = [step_u.wrapping_mul(8); 8];
            while sy + 8 <= sy_end {
                let shifted = crate::gamepkg::simd_u32x8_shr(fvec, 16);
                frame[dest] = cmap[source[shifted[0] as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[source[shifted[1] as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[source[shifted[2] as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[source[shifted[3] as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[source[shifted[4] as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[source[shifted[5] as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[source[shifted[6] as usize] as usize];
                dest = dest + stride;
                frame[dest] = cmap[source[shifted[7] as usize] as usize];
                dest = dest + stride;
                fvec = crate::gamepkg::simd_u32x8_add(fvec, step8);
                sy = sy + 8;
            }
            let mut f_rem = fvec[0];
            while sy < sy_end {
                frame[dest] = cmap[source[(f_rem >> 16) as usize] as usize];
                dest = dest + stride;
                f_rem = f_rem.wrapping_add(step_u);
                sy = sy + 1;
            }
            return;
        }
        while sy < sy_end {
            let idx = frac >> FRACBITS;
            if idx >= 0 && (idx as usize) < slen {
                frame[dest] = cmap[source[idx as usize] as usize];
            }
            dest = dest + stride;
            frac = frac.wrapping_add(fracstep);
            sy = sy + 1;
        }
        return;
    }
    let mut y = render.dc_yl;
    while y <= render.dc_yh {
        let sy = y.wrapping_add(render.viewwindowy);
        if sy >= 0 && sy < sh {
            let idx = frac >> FRACBITS;
            if idx >= 0 && (idx as usize) < source.len() {
                let src = source[idx as usize];
                match colormap_at(video, colormap, src) {
                    Some(c) => {
                        let dst = (sy as usize) * stride + (x as usize);
                        video.frame[dst] = c;
                        if low && x + 1 < sw {
                            video.frame[dst + 1] = c;
                        }
                    }
                    None => {}
                }
            }
        }
        frac = frac.wrapping_add(fracstep);
        y = y + 1;
    }
}

pub fn draw_fuzz_column(render: &mut Render, video: &mut Video) {
    if render.dc_yl == 0 {
        render.dc_yl = 1;
    }
    let stride = video.width;
    let sw = video.width as i32;
    let sh = video.height as i32;
    let viewheight = if render.viewheight > 0 {
        render.viewheight
    } else {
        sh
    };
    if render.dc_yh == viewheight - 1 {
        render.dc_yh = viewheight - 2;
    }
    let count = render.dc_yh - render.dc_yl;
    if count < 0 {
        return;
    }
    let low = render.detailshift != 0;
    let x = if low {
        (render.dc_x << 1).wrapping_add(render.viewwindowx)
    } else {
        render.dc_x.wrapping_add(render.viewwindowx)
    };
    if x < 0 || x >= sw {
        return;
    }
    let mut y = render.dc_yl;
    while y <= render.dc_yh {
        let sy = y.wrapping_add(render.viewwindowy);
        if sy >= 0 && sy < sh {
            let dest = (sy as usize) * stride + (x as usize);
            let off = render.fuzzoffset[render.fuzzpos];
            let src = (dest as i32) + off;
            if src >= 0 && (src as usize) < video.frame.len() {
                let pixel = video.frame[src as usize];
                match colormap_at(video, 6 * 256, pixel) {
                    Some(c) => {
                        video.frame[dest] = c;
                        if low && x + 1 < sw {
                            video.frame[dest + 1] = c;
                        }
                    }
                    None => {}
                }
            }
            render.fuzzpos = render.fuzzpos + 1;
            if render.fuzzpos >= 50 {
                render.fuzzpos = 0;
            }
        }
        y = y + 1;
    }
}

pub fn draw_translated_column(render: &mut Render, video: &mut Video, source: &[u8]) {
    let count = render.dc_yh - render.dc_yl;
    if count < 0 {
        return;
    }
    let stride = video.width;
    let sw = video.width as i32;
    let sh = video.height as i32;
    let low = render.detailshift != 0;
    let x = if low {
        (render.dc_x << 1).wrapping_add(render.viewwindowx)
    } else {
        render.dc_x.wrapping_add(render.viewwindowx)
    };
    if x < 0 || x >= sw {
        return;
    }
    let fracstep = render.dc_iscale;
    let mut frac = render
        .dc_texturemid
        .wrapping_add((render.dc_yl.wrapping_sub(render.centery)).wrapping_mul(fracstep));
    let colormap = render.dc_colormap;
    let table = if render.dc_translation > 2 {
        2
    } else {
        render.dc_translation
    };
    let mut y = render.dc_yl;
    while y <= render.dc_yh {
        let sy = y.wrapping_add(render.viewwindowy);
        if sy >= 0 && sy < sh {
            let idx = frac >> FRACBITS;
            if idx >= 0 && (idx as usize) < source.len() {
                let translated = render.translations[table][source[idx as usize] as usize];
                match colormap_at(video, colormap, translated) {
                    Some(c) => {
                        let dst = (sy as usize) * stride + (x as usize);
                        video.frame[dst] = c;
                        if low && x + 1 < sw {
                            video.frame[dst + 1] = c;
                        }
                    }
                    None => {}
                }
            }
        }
        frac = frac.wrapping_add(fracstep);
        y = y + 1;
    }
}

// R_DrawSpan: draw one 64x64 flat span. Uses GamePKG 8-wide SIMD for texel
// coordinate stepping and spot index calculation with bit-exact output.
pub fn draw_span(render: &mut Render, video: &mut Video, source: &[u8]) {
    if render.ds_x2 < render.ds_x1 {
        return;
    }
    let stride = video.width;
    let sw = video.width as i32;
    let sh = video.height as i32;
    let sy = render.ds_y.wrapping_add(render.viewwindowy);
    if sy < 0 || sy >= sh {
        return;
    }
    let position: u32 = (((render.ds_xfrac as u32) << 10) & 0xffff0000)
        | (((render.ds_yfrac as u32) >> 6) & 0x0000ffff);
    let step: u32 = (((render.ds_xstep as u32) << 10) & 0xffff0000)
        | (((render.ds_ystep as u32) >> 6) & 0x0000ffff);
    let mut pos = position;
    let colormap = render.ds_colormap;

    let low = render.detailshift != 0;
    let sx1 = render.ds_x1.wrapping_add(render.viewwindowx);
    let sx2 = render.ds_x2.wrapping_add(render.viewwindowx);
    if !low && sx1 >= 0 && sx2 < sw && source.len() >= 4096 && colormap + 256 <= video.colormap.len() {
        let cmap = &video.colormap[colormap..colormap + 256];
        let src = &source[..4096];
        let row_base = (sy as usize) * stride;
        let mut sx = sx1 as usize;
        let sx_end = (sx2 as usize) + 1;
        let row = &mut video.frame[row_base..row_base + sx_end];
        if sx + 8 <= sx_end {
            let mut pvec = [
                pos,
                pos.wrapping_add(step),
                pos.wrapping_add(step.wrapping_mul(2)),
                pos.wrapping_add(step.wrapping_mul(3)),
                pos.wrapping_add(step.wrapping_mul(4)),
                pos.wrapping_add(step.wrapping_mul(5)),
                pos.wrapping_add(step.wrapping_mul(6)),
                pos.wrapping_add(step.wrapping_mul(7)),
            ];
            let step8 = [step.wrapping_mul(8); 8];
            while sx + 8 <= sx_end {
                let yshift = crate::gamepkg::simd_u32x8_shr(pvec, 4);
                let xshift = crate::gamepkg::simd_u32x8_shr(pvec, 26);
                let dst = &mut row[sx..sx + 8];
                dst[0] = cmap[src[((yshift[0] & 0x0fc0) | xshift[0]) as usize] as usize];
                dst[1] = cmap[src[((yshift[1] & 0x0fc0) | xshift[1]) as usize] as usize];
                dst[2] = cmap[src[((yshift[2] & 0x0fc0) | xshift[2]) as usize] as usize];
                dst[3] = cmap[src[((yshift[3] & 0x0fc0) | xshift[3]) as usize] as usize];
                dst[4] = cmap[src[((yshift[4] & 0x0fc0) | xshift[4]) as usize] as usize];
                dst[5] = cmap[src[((yshift[5] & 0x0fc0) | xshift[5]) as usize] as usize];
                dst[6] = cmap[src[((yshift[6] & 0x0fc0) | xshift[6]) as usize] as usize];
                dst[7] = cmap[src[((yshift[7] & 0x0fc0) | xshift[7]) as usize] as usize];
                pvec = crate::gamepkg::simd_u32x8_add(pvec, step8);
                sx = sx + 8;
            }
            pos = pvec[0];
        }
        while sx < sx_end {
            let ytemp = (pos >> 4) & 0x0fc0;
            let xtemp = pos >> 26;
            row[sx] = cmap[src[(xtemp | ytemp) as usize] as usize];
            pos = pos.wrapping_add(step);
            sx = sx + 1;
        }
        return;
    }

    let mut x = render.ds_x1;
    while x <= render.ds_x2 {
        let sx = if low {
            (x << 1).wrapping_add(render.viewwindowx)
        } else {
            x.wrapping_add(render.viewwindowx)
        };
        if sx >= 0 && sx < sw {
            let ytemp = (pos >> 4) & 0x0fc0;
            let xtemp = pos >> 26;
            let spot = (xtemp | ytemp) as usize;
            if spot < source.len() {
                let src = source[spot];
                match colormap_at(video, colormap, src) {
                    Some(c) => {
                        let dst = (sy as usize) * stride + (sx as usize);
                        video.frame[dst] = c;
                        if low && sx + 1 < sw {
                            video.frame[dst + 1] = c;
                        }
                    }
                    None => {}
                }
            }
        }
        pos = pos.wrapping_add(step);
        x = x + 1;
    }
}

pub fn init_buffer(render: &mut Render) {
    let sw = if render.screen_w > 0 {
        render.screen_w
    } else {
        320
    };
    let mut i: usize = 0;
    while i < 50 {
        render.fuzzoffset[i] = FUZZSIGN[i] * sw;
        i = i + 1;
    }
}

pub fn init_translation_tables(render: &mut Render) {
    let mut i: usize = 0;
    while i < 256 {
        if i >= 0x70 && i <= 0x7f {
            render.translations[0][i] = 0x60 + ((i & 0xf) as u8);
            render.translations[1][i] = 0x40 + ((i & 0xf) as u8);
            render.translations[2][i] = 0x20 + ((i & 0xf) as u8);
        } else {
            render.translations[0][i] = i as u8;
            render.translations[1][i] = i as u8;
            render.translations[2][i] = i as u8;
        }
        i = i + 1;
    }
}

pub fn fill_back_screen(render: &mut Render, video: &mut Video, wad: &Wad, rdata: &RData) {
    let floor72: [u8; 8] = [b'F', b'L', b'O', b'O', b'R', b'7', b'_', b'2'];
    let grnrock: [u8; 8] = [b'G', b'R', b'N', b'R', b'O', b'C', b'K', 0];
    let flat_num = flat_num_for_name(rdata, wad, &floor72);
    let flat_num = if flat_num >= 0 {
        flat_num
    } else {
        flat_num_for_name(rdata, wad, &grnrock)
    };
    let s = if video.scale >= 1 { video.scale } else { 1 };
    if flat_num >= 0 {
        let lump = (rdata.firstflat + flat_num) as usize;
        let flat = wad.lump_data(lump);
        if flat.len() >= 4096 {
            let vw = video.width / s;
            let vh = video.height / s;
            let stride = video.width;
            let mut vy: usize = 0;
            while vy < vh {
                let frow = (vy & 63) << 6;
                let dst0 = (vy * s) * stride;
                if s == 1 {
                    let mut x: usize = 0;
                    while x + 64 <= stride {
                        video.frame[dst0 + x..dst0 + x + 64]
                            .copy_from_slice(&flat[frow..frow + 64]);
                        x = x + 64;
                    }
                    while x < stride {
                        video.frame[dst0 + x] = flat[frow + (x & 63)];
                        x = x + 1;
                    }
                } else {
                    let mut vx: usize = 0;
                    while vx < vw {
                        let px = flat[frow + (vx & 63)];
                        let bx = dst0 + vx * s;
                        let mut k: usize = 0;
                        while k < s {
                            video.frame[bx + k] = px;
                            k = k + 1;
                        }
                        vx = vx + 1;
                    }
                    let mut dy: usize = 1;
                    while dy < s {
                        let drow = dst0 + dy * stride;
                        video.frame.copy_within(dst0..dst0 + stride, drow);
                        dy = dy + 1;
                    }
                }
                vy = vy + 1;
            }
        }
    }
    let si = s as i32;
    let vx = render.viewwindowx / si;
    let vy = render.viewwindowy / si;
    let viewwidth = if render.scaledviewwidth > 0 {
        render.scaledviewwidth / si
    } else {
        320
    };
    let viewheight = if render.viewheight > 0 {
        render.viewheight / si
    } else {
        168
    };
    // Top and bottom bezels (8-pixel patches, step 8) in virtual 320x200 coordinates.
    let brdr_t = wad.find_str("BRDR_T");
    let brdr_b = wad.find_str("BRDR_B");
    let brdr_l = wad.find_str("BRDR_L");
    let brdr_r = wad.find_str("BRDR_R");
    let mut x: i32 = 0;
    while x < viewwidth {
        if let Some(idx) = brdr_t {
            crate::v_video::draw_patch(video, vx + x, vy - 8, wad.lump_data(idx));
        }
        if let Some(idx) = brdr_b {
            crate::v_video::draw_patch(video, vx + x, vy + viewheight, wad.lump_data(idx));
        }
        x = x + 8;
    }
    // Left and right bezels.
    let mut y: i32 = 0;
    while y < viewheight {
        if let Some(idx) = brdr_l {
            crate::v_video::draw_patch(video, vx - 8, vy + y, wad.lump_data(idx));
        }
        if let Some(idx) = brdr_r {
            crate::v_video::draw_patch(video, vx + viewwidth, vy + y, wad.lump_data(idx));
        }
        y = y + 8;
    }
    // Corners.
    if let Some(idx) = wad.find_str("BRDR_TL") {
        crate::v_video::draw_patch(video, vx - 8, vy - 8, wad.lump_data(idx));
    }
    if let Some(idx) = wad.find_str("BRDR_TR") {
        crate::v_video::draw_patch(video, vx + viewwidth, vy - 8, wad.lump_data(idx));
    }
    if let Some(idx) = wad.find_str("BRDR_BL") {
        crate::v_video::draw_patch(video, vx - 8, vy + viewheight, wad.lump_data(idx));
    }
    if let Some(idx) = wad.find_str("BRDR_BR") {
        crate::v_video::draw_patch(video, vx + viewwidth, vy + viewheight, wad.lump_data(idx));
    }
}

pub fn redraw_view_border(render: &mut Render, video: &mut Video, wad: &Wad, rdata: &RData) {
    if render.scaledviewwidth >= render.screen_w {
        return;
    }
    fill_back_screen(render, video, wad, rdata);
}

pub fn draw_view_border(render: &mut Render, video: &mut Video) {
    let _ = render;
    let _ = video;
}
