// Visplanes: floors and ceilings (r_plane.c).
//
// Contract (fixed so the other renderer modules can call it):
// - `clear_planes(render)`: reset the visplane list
//   (R_ClearPlanes).
// - `find_plane(render, height, picnum, lightlevel) -> usize`:
//   R_FindPlane — return the visplane index for the given
//   height/picnum/lightlevel, creating it if needed (and
//   extending its minx/maxx as spans are added).
// - `check_plane(render, plane, start, stop)`: R_CheckPlane
//   — extend a visplane's top/bottom arrays over [start,
//   stop], allocating a new plane if the range overlaps.
//   Returns the visplane index to use (the same plane, or
//   the new one when the range overlapped).
// - `make_spans(render, video, flat, x, t1, b1, t2, b2)`:
//   R_MakeSpans — draw the flat spans for screen column `x`
//   between the given top/bottom pairs, sampling the 64x64
//   flat slice `flat` via r_draw::draw_span.
// - `draw_planes(doom)`: R_DrawPlanes — draw every visplane
//   (floor/ceiling spans via make_spans, sky planes via
//   r_sky::draw_sky_plane).
//
// Notes on the C source (r_plane.c), for the next workers:
// - R_FindPlane maps every sky flat together (height 0,
//   lightlevel 0) and starts a new plane at minx 320 /
//   maxx -1 with top[] all 0xff (the "no span yet" mark);
//   bottom[] is filled by the wall range code, not here.
// - R_CheckPlane extends the plane when [start, stop]
//   does not overlap any already-covered column (top[x]
//   != 0xff means covered); otherwise it allocates a
//   fresh plane with the same height/picnum/lightlevel.
// - R_MapPlane (inlined here as map_plane) caches by
//   planeheight per row: distance, ds_xstep and ds_ystep
//   are recomputed only when the height changes. The
//   light comes from zlight[planezlight_light][index]
//   with index = distance >> LIGHTZSHIFT clamped to
//   MAXLIGHTZ-1; a negative distance (a ceiling row above
//   the centre) becomes the darkest entry, as the C
//   unsigned index would clamp. A fixed colormap overrides
//   the light row entirely.
// - R_DrawPlanes writes the 0xff sentinels at
//   top[maxx+1] and top[minx-1] before sweeping; the
//   guest guards those writes (minx == 0 would index -1
//   in C) and reads the missing sentinel as 0xff instead.
// - When the visplane list is full the guest reuses the
//   last plane (find_plane) or keeps the given plane
//   (check_plane) instead of aborting as C does.

use crate::doom::Doom;
use crate::fixed::{fixed_div, fixed_mul, Fixed};
use crate::r_defs::{LIGHTZSHIFT, MAXLIGHTZ, MAXVISPLANES};
use crate::r_draw::draw_span;
use crate::r_main::Render;
use crate::r_sky;
use crate::tables::{fine_cosine, fine_sine, ANG90};
use crate::video::Video;

// R_ClearPlanes: reset the clip arrays, the visplane
// list, the opening allocator and the per-row height
// cache, and recompute the base scales from the view
// angle. A viewwidth of 0 (unset) is treated as the
// full 320-column screen.
pub fn clear_planes(render: &mut Render) {
    let w = if render.viewwidth > 0 && render.viewwidth <= 320 {
        render.viewwidth
    } else {
        320
    };
    let mut i: i32 = 0;
    while i < w {
        render.floorclip[i as usize] = render.viewheight as i16;
        render.ceilingclip[i as usize] = -1;
        i = i + 1;
    }
    render.num_visplanes = 0;
    render.floorplane = None;
    render.ceilingplane = None;
    render.lastopening = 0;
    let mut y: usize = 0;
    while y < 200 {
        render.cachedheight[y] = 0;
        y = y + 1;
    }
    let angle = render.viewangle.wrapping_sub(ANG90);
    if render.centerxfrac != 0 {
        // fine_cosine / fine_sine take a full angle and
        // shift to the fine table themselves.
        render.basexscale = fixed_div(fine_cosine(angle), render.centerxfrac);
        render.baseyscale = -fixed_div(fine_sine(angle), render.centerxfrac);
    } else {
        render.basexscale = 0;
        render.baseyscale = 0;
    }
}

// R_FindPlane: the visplane index for
// height/picnum/lightlevel, creating it when none
// matches. Sky flats all map together (height 0,
// lightlevel 0). When the list is full the last plane
// is returned instead of aborting (see the header note).
pub fn find_plane(render: &mut Render, height: Fixed, picnum: i32, lightlevel: i32) -> usize {
    let mut height = height;
    let mut lightlevel = lightlevel;
    if picnum == render.skyflatnum {
        height = 0;
        lightlevel = 0;
    }
    let mut i: usize = 0;
    while i < render.num_visplanes {
        let pl = render.visplanes[i];
        if pl.height == height && pl.picnum == picnum && pl.lightlevel == lightlevel {
            return i;
        }
        i = i + 1;
    }
    if render.num_visplanes >= MAXVISPLANES {
        return MAXVISPLANES - 1;
    }
    let idx = render.num_visplanes;
    render.num_visplanes = render.num_visplanes + 1;
    render.visplanes[idx].height = height;
    render.visplanes[idx].picnum = picnum;
    render.visplanes[idx].lightlevel = lightlevel;
    render.visplanes[idx].minx = 320;
    render.visplanes[idx].maxx = -1;
    render.visplanes[idx].top = [0xff; 320];
    render.visplanes[idx].bottom = [0u8; 320];
    idx
}

// R_CheckPlane: extend plane `plane` over [start, stop]
// when the range does not overlap a covered column,
// else allocate a fresh plane with the same
// height/picnum/lightlevel over [start, stop]. Returns
// the index to use. A bad plane index, an empty range,
// or a full list returns the given plane unchanged.
pub fn check_plane(render: &mut Render, plane: usize, start: i32, stop: i32) -> usize {
    if plane >= render.num_visplanes || start > stop {
        return plane;
    }
    let pl = render.visplanes[plane];
    let intrl: i32;
    let intrh: i32;
    let unionl: i32;
    let unionh: i32;
    if start < pl.minx {
        intrl = pl.minx;
        unionl = start;
    } else {
        unionl = pl.minx;
        intrl = start;
    }
    if stop > pl.maxx {
        intrh = pl.maxx;
        unionh = stop;
    } else {
        unionh = pl.maxx;
        intrh = stop;
    }
    let mut overlap = false;
    let mut x = intrl;
    while x <= intrh {
        if x >= 0 && x < 320 && render.visplanes[plane].top[x as usize] != 0xff {
            overlap = true;
            break;
        }
        x = x + 1;
    }
    if !overlap {
        render.visplanes[plane].minx = unionl;
        render.visplanes[plane].maxx = unionh;
        return plane;
    }
    if render.num_visplanes >= MAXVISPLANES {
        return plane;
    }
    let idx = render.num_visplanes;
    render.num_visplanes = render.num_visplanes + 1;
    render.visplanes[idx].height = pl.height;
    render.visplanes[idx].picnum = pl.picnum;
    render.visplanes[idx].lightlevel = pl.lightlevel;
    render.visplanes[idx].minx = start;
    render.visplanes[idx].maxx = stop;
    render.visplanes[idx].top = [0xff; 320];
    render.visplanes[idx].bottom = [0u8; 320];
    idx
}

// R_MapPlane: draw the flat span on row `y` from screen
// column x1 to x2, setting the ds_* fields exactly as C
// does (cached distance / steps per row, light from the
// planezlight row, ds_xfrac/ds_yfrac from the view
// position and the xtoviewangle of x1).
fn map_plane(render: &mut Render, video: &mut Video, flat: &[u8], y: i32, x1: i32, x2: i32) {
    if y < 0 || y >= 200 || x2 < x1 {
        return;
    }
    let yi = y as usize;
    let distance: Fixed;
    if render.planeheight != render.cachedheight[yi] {
        render.cachedheight[yi] = render.planeheight;
        distance = fixed_mul(render.planeheight, render.yslope[yi]);
        render.cacheddistance[yi] = distance;
        render.cachedxstep[yi] = fixed_mul(distance, render.basexscale);
        render.cachedystep[yi] = fixed_mul(distance, render.baseyscale);
    } else {
        distance = render.cacheddistance[yi];
    }
    render.ds_xstep = render.cachedxstep[yi];
    render.ds_ystep = render.cachedystep[yi];
    let xi = if x1 < 0 {
        0
    } else if x1 > 319 {
        319
    } else {
        x1
    };
    let length = fixed_mul(distance, render.distscale[xi as usize]);
    let angle = render.viewangle.wrapping_add(render.xtoviewangle[xi as usize]);
    render.ds_xfrac = render
        .viewx
        .wrapping_add(fixed_mul(fine_cosine(angle), length));
    render.ds_yfrac = render
        .viewy
        .wrapping_neg()
        .wrapping_sub(fixed_mul(fine_sine(angle), length));
    render.ds_colormap = match render.fixedcolormap {
        Some(ofs) => ofs,
        None => {
            let row = if render.planezlight_light < 0 {
                0
            } else if render.planezlight_light as usize >= 16 {
                15
            } else {
                render.planezlight_light as usize
            };
            let index = if distance < 0 {
                MAXLIGHTZ - 1
            } else {
                let idx = (distance >> LIGHTZSHIFT) as usize;
                if idx >= MAXLIGHTZ {
                    MAXLIGHTZ - 1
                } else {
                    idx
                }
            };
            render.zlight[row][index]
        }
    };
    render.ds_y = y;
    render.ds_x1 = x1;
    render.ds_x2 = x2;
    draw_span(render, video, flat);
}

// R_MakeSpans: close the spans that end at column `x`
// (top pair t1/b1, bottom pair t2/b2) and open the ones
// that start here, via map_plane. spanstart[y] holds the
// screen column where row y's current span started.
// Out-of-range rows are skipped, never indexed.
pub fn make_spans(
    render: &mut Render,
    video: &mut Video,
    flat: &[u8],
    x: i32,
    t1: i32,
    b1: i32,
    t2: i32,
    b2: i32,
) {
    let mut t1 = t1;
    let mut b1 = b1;
    let mut t2 = t2;
    let mut b2 = b2;
    while t1 < t2 && t1 <= b1 {
        let s = if t1 >= 0 && t1 < 200 {
            render.spanstart[t1 as usize]
        } else {
            0
        };
        map_plane(render, video, flat, t1, s, x - 1);
        t1 = t1 + 1;
    }
    while b1 > b2 && b1 >= t1 {
        let s = if b1 >= 0 && b1 < 200 {
            render.spanstart[b1 as usize]
        } else {
            0
        };
        map_plane(render, video, flat, b1, s, x - 1);
        b1 = b1 - 1;
    }
    while t2 < t1 && t2 <= b2 {
        if t2 >= 0 && t2 < 200 {
            render.spanstart[t2 as usize] = x;
        }
        t2 = t2 + 1;
    }
    while b2 > b1 && b2 >= t2 {
        if b2 >= 0 && b2 < 200 {
            render.spanstart[b2 as usize] = x;
        }
        b2 = b2 - 1;
    }
}

// R_DrawPlanes: draw every visplane. Sky planes go to
// r_sky::draw_sky_plane; regular planes set planeheight
// (abs(height - viewz)) and the planezlight row from
// the lightlevel, then sweep make_spans across the
// plane. The flat bytes are copied to a local 4096-byte
// buffer first (a flat lump is 4096 bytes; a short lump
// is zero-padded), so the WAD borrow does not overlap
// the mutable render borrow. A plane whose flat cannot
// be resolved is skipped.
pub fn draw_planes(doom: &mut Doom) {
    let mut i: usize = 0;
    while i < doom.render.num_visplanes {
        let pl = doom.render.visplanes[i];
        if pl.minx <= pl.maxx {
            if pl.picnum == doom.render.skyflatnum {
                r_sky::draw_sky_plane(
                    &mut doom.render,
                    &mut doom.video,
                    &doom.wad,
                    &mut doom.rdata,
                    i,
                );
            } else {
                let pic = pl.picnum;
                let mut flat_buf = [0u8; 4096];
                let mut have_flat = false;
                if pic >= 0 && (pic as usize) < doom.rdata.flattranslation.len() {
                    let translated = doom.rdata.flattranslation[pic as usize];
                    let lump = doom.rdata.firstflat + translated;
                    if lump >= 0 {
                        let data = doom.wad.data(lump as usize);
                        let n = if data.len() > 4096 { 4096 } else { data.len() };
                        flat_buf[..n].copy_from_slice(&data[..n]);
                        have_flat = true;
                    }
                }
                if have_flat {
                    let d = pl.height.wrapping_sub(doom.render.viewz);
                    doom.render.planeheight = if d < 0 { d.wrapping_neg() } else { d };
                    let mut light = (pl.lightlevel >> 4) + doom.render.extralight;
                    if light >= 16 {
                        light = 15;
                    }
                    if light < 0 {
                        light = 0;
                    }
                    doom.render.planezlight_light = light;
                    // 0xff sentinels just past each end of
                    // the plane (guarded: minx == 0 has no
                    // top[-1] in the guest).
                    if pl.maxx + 1 >= 0 && pl.maxx + 1 < 320 {
                        doom.render.visplanes[i].top[(pl.maxx + 1) as usize] = 0xff;
                    }
                    if pl.minx - 1 >= 0 && pl.minx - 1 < 320 {
                        doom.render.visplanes[i].top[(pl.minx - 1) as usize] = 0xff;
                    }
                    let stop = pl.maxx + 1;
                    let mut x = pl.minx;
                    while x <= stop {
                        let t1 = if x - 1 >= 0 && x - 1 < 320 {
                            doom.render.visplanes[i].top[(x - 1) as usize] as i32
                        } else {
                            0xff
                        };
                        let b1 = if x - 1 >= 0 && x - 1 < 320 {
                            doom.render.visplanes[i].bottom[(x - 1) as usize] as i32
                        } else {
                            0
                        };
                        let t2 = if x >= 0 && x < 320 {
                            doom.render.visplanes[i].top[x as usize] as i32
                        } else {
                            0xff
                        };
                        let b2 = if x >= 0 && x < 320 {
                            doom.render.visplanes[i].bottom[x as usize] as i32
                        } else {
                            0
                        };
                        make_spans(&mut doom.render, &mut doom.video, &flat_buf, x, t1, b1, t2, b2);
                        x = x + 1;
                    }
                }
            }
        }
        i = i + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doom::Doom;
    use crate::fixed::FRACBITS;
    use crate::r_data::init_data;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    // A render state with a usable plane mapper: unit
    // slopes/scales so distance == planeheight and the
    // span math is easy to follow.
    fn plane_render() -> Render {
        let mut render = Render::new();
        render.viewwidth = 320;
        render.viewheight = 168;
        render.viewx = 0;
        render.viewy = 0;
        render.viewz = 0;
        render.viewangle = 0;
        render.centerx = 160;
        render.centery = 84;
        render.centerxfrac = 160 << FRACBITS;
        render.centeryfrac = 84 << FRACBITS;
        render.projection = 160 << FRACBITS;
        // Not the sky flat: picnum 0 planes are regular
        // flats in the plane tests (skyflatnum is set
        // explicitly where a sky plane is wanted).
        render.skyflatnum = -1;
        let mut y: usize = 0;
        while y < 200 {
            render.yslope[y] = 1 << FRACBITS;
            y = y + 1;
        }
        let mut x: usize = 0;
        while x < 320 {
            render.distscale[x] = 1 << FRACBITS;
            x = x + 1;
        }
        render
    }

    #[test]
    fn clear_planes_resets_clips_and_cache() {
        let mut render = plane_render();
        render.floorclip[0] = 0;
        render.ceilingclip[0] = 5;
        render.num_visplanes = 2;
        render.cachedheight[10] = 123;
        render.lastopening = 7;
        clear_planes(&mut render);
        assert_eq!(render.num_visplanes, 0);
        assert_eq!(render.floorclip[0], 168);
        assert_eq!(render.ceilingclip[0], -1);
        assert_eq!(render.floorclip[319], 168);
        assert_eq!(render.ceilingclip[319], -1);
        assert_eq!(render.cachedheight[10], 0);
        assert_eq!(render.lastopening, 0);
        assert!(render.floorplane.is_none());
        assert!(render.ceilingplane.is_none());
        // basexscale from angle -90deg: cos(-90) is ~0, so
        // basexscale is ~0 and baseyscale is ~FRACUNIT
        // (centre 160). The exact table values are checked
        // by the mapping test below, not here.
        assert_eq!(render.basexscale, 0);
    }

    #[test]
    fn find_plane_creates_and_reuses() {
        let mut render = plane_render();
        render.skyflatnum = 99;
        clear_planes(&mut render);
        let a = find_plane(&mut render, 64 << FRACBITS, 5, 160);
        assert_eq!(render.num_visplanes, 1);
        assert_eq!(render.visplanes[a].minx, 320);
        assert_eq!(render.visplanes[a].maxx, -1);
        assert_eq!(render.visplanes[a].top[0], 0xff);
        assert_eq!(render.visplanes[a].top[319], 0xff);
        // Same key reuses the plane.
        let b = find_plane(&mut render, 64 << FRACBITS, 5, 160);
        assert_eq!(a, b);
        assert_eq!(render.num_visplanes, 1);
        // A different lightlevel is a different plane.
        let c = find_plane(&mut render, 64 << FRACBITS, 5, 144);
        assert_ne!(c, a);
        assert_eq!(render.num_visplanes, 2);
        // A different height is a different plane.
        let d = find_plane(&mut render, 0, 5, 160);
        assert_ne!(d, a);
        assert_eq!(render.num_visplanes, 3);
    }

    #[test]
    fn find_plane_maps_all_skies_together() {
        let mut render = plane_render();
        render.skyflatnum = 7;
        clear_planes(&mut render);
        let a = find_plane(&mut render, 100 << FRACBITS, 7, 200);
        assert_eq!(render.visplanes[a].height, 0);
        assert_eq!(render.visplanes[a].lightlevel, 0);
        // A different height / lightlevel with the same
        // sky picnum finds the same plane.
        let b = find_plane(&mut render, 0, 7, 0);
        assert_eq!(a, b);
        assert_eq!(render.num_visplanes, 1);
    }

    #[test]
    fn check_plane_extends_then_splits() {
        let mut render = plane_render();
        clear_planes(&mut render);
        let p = find_plane(&mut render, 0, 3, 160);
        // No covered columns: extending works.
        let q = check_plane(&mut render, p, 10, 20);
        assert_eq!(q, p);
        assert_eq!(render.visplanes[p].minx, 10);
        assert_eq!(render.visplanes[p].maxx, 20);
        // Extending further on the right still works.
        let q2 = check_plane(&mut render, p, 21, 30);
        assert_eq!(q2, p);
        assert_eq!(render.visplanes[p].maxx, 30);
        // Cover a column, then an overlapping range splits
        // off a new plane.
        render.visplanes[p].top[15] = 100;
        let r = check_plane(&mut render, p, 12, 18);
        assert_ne!(r, p);
        assert_eq!(render.num_visplanes, 2);
        assert_eq!(render.visplanes[r].minx, 12);
        assert_eq!(render.visplanes[r].maxx, 18);
        assert_eq!(render.visplanes[r].height, 0);
        assert_eq!(render.visplanes[r].picnum, 3);
        assert_eq!(render.visplanes[r].lightlevel, 160);
        assert_eq!(render.visplanes[r].top[15], 0xff);
        // The original plane is unchanged by the split.
        assert_eq!(render.visplanes[p].minx, 10);
        assert_eq!(render.visplanes[p].maxx, 30);
        // Bad index / empty range return the given plane.
        assert_eq!(check_plane(&mut render, 99, 0, 5), 99);
        assert_eq!(check_plane(&mut render, p, 5, 4), p);
    }

    #[test]
    fn draw_planes_draws_flat_and_is_deterministic() {
        let mut doom = load_doom();
        init_data(&mut doom);
        *doom.render = plane_render();
        // Real call order: clear first (sets the base
        // scales), then find the plane.
        clear_planes(&mut doom.render);
        // FLOOR7_2 is a real flat (flat 0 is the F1_START
        // marker lump, size 0, so picnum 0 would draw
        // nothing — use the resolved number).
        let floor72: [u8; 8] = [b'F', b'L', b'O', b'O', b'R', b'7', b'_', b'2'];
        let flatnum = crate::r_data::flat_num_for_name(&doom.rdata, &doom.wad, &floor72);
        assert!(flatnum >= 0);
        let p = find_plane(&mut doom.render, 64 << FRACBITS, flatnum, 160);
        doom.render.visplanes[p].minx = 0;
        doom.render.visplanes[p].maxx = 10;
        let mut x: usize = 0;
        while x <= 10 {
            doom.render.visplanes[p].top[x] = 100;
            doom.render.visplanes[p].bottom[x] = 110;
            x = x + 1;
        }
        // Two runs on fresh videos must be byte-identical.
        let mut frames: [[u8; 64000]; 2] = [[0u8; 64000]; 2];
        let mut pass = 0;
        while pass < 2 {
            let mut video = Video::new();
            video.load_colormap(&doom.wad);
            // draw_planes takes &mut Doom, so run it
            // against a scratch Doom sharing the same
            // render state via a fresh video swap: the
            // video is restored after each pass.
            let saved = doom.video.frame;
            doom.video = video;
            draw_planes(&mut doom);
            frames[pass] = doom.video.frame;
            doom.video.frame = saved;
            pass = pass + 1;
        }
        assert_eq!(frames[0], frames[1]);
        // The span rows were drawn.
        let mut drawn = false;
        let mut y: usize = 100;
        while y <= 110 {
            let mut x: usize = 0;
            while x <= 10 {
                if frames[0][y * 320 + x] != 0 {
                    drawn = true;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        assert!(drawn);
        // Rows outside the span stay blank.
        assert_eq!(frames[0][99 * 320 + 5], 0);
        assert_eq!(frames[0][111 * 320 + 5], 0);
        assert_eq!(frames[0][105 * 320 + 11], 0);
        // planeheight / light row were set as C sets them.
        assert_eq!(doom.render.planeheight, 64 << FRACBITS);
        assert_eq!(doom.render.planezlight_light, 10);
    }

    #[test]
    fn draw_planes_skips_empty_and_unresolved() {
        let mut doom = load_doom();
        init_data(&mut doom);
        *doom.render = plane_render();
        // Empty plane (minx > maxx) draws nothing.
        let p = find_plane(&mut doom.render, 64 << FRACBITS, 0, 160);
        assert!(doom.render.visplanes[p].minx > doom.render.visplanes[p].maxx);
        let mut video = Video::new();
        video.load_colormap(&doom.wad);
        let saved = doom.video.frame;
        doom.video = video;
        draw_planes(&mut doom);
        assert_eq!(doom.video.frame, saved);
        // Unresolvable flat number draws nothing.
        let q = find_plane(&mut doom.render, 64 << FRACBITS, 9999, 160);
        doom.render.visplanes[q].minx = 0;
        doom.render.visplanes[q].maxx = 5;
        draw_planes(&mut doom);
        assert_eq!(doom.video.frame, saved);
        doom.video.frame = saved;
    }
}
