// Low-level column / span drawing (r_draw.c).
//
// The draw functions take the column / flat bytes as slice
// parameters (the C dc_source / ds_source globals); the
// colormap is the Render.dc_colormap / ds_colormap offset
// into Video.colormap. Destination index is y*320 + x.
// Low-detail variants are not implemented (detailshift is
// always 0; the port has no detail setting).
//
// Contract (fixed so the other renderer modules can call it):
// - `draw_column(render, video, source)`: draw the column
//   described by render.dc_x/dc_yl/dc_yh/dc_iscale/
//   dc_texturemid/dc_texheight, sampling `source` (a 128-byte
//   texture column, or a sprite patch column), through
//   render.dc_colormap. The texture-mid / iscale math and the
//   fractional error correction (frac += fracstep on the
//   *last* row only, when yl <= yh) follow R_DrawColumn
//   exactly; the sprite-column variant (which uses
//   dc_texturemid - FixedDiv(...) and no texheight wrap) is
//   a separate function, `draw_sprite_column`, because the
//   C code has two different column loops (R_DrawColumn vs
//   the sprite path in R_DrawMaskedColumn / R_DrawPSprite).
// - `draw_fuzz_column(render, video)`: the spectre fuzz
//   column (R_DrawFuzzColumn), using render.fuzzoffset /
//   fuzzpos and the framebuffer itself as the source.
// - `draw_translated_column(render, video, source)`: the
//   player-colour translated column (R_DrawTranslatedColumn),
//   using render.translations[render.dc_translation].
// - `draw_span(render, video, source)`: draw the flat span
//   described by render.ds_y/ds_x1/ds_x2/ds_xfrac/ds_yfrac/
//   ds_xstep/ds_ystep, sampling the 64x64 flat `source`,
//   through render.ds_colormap.
// - `init_buffer(render)`: fill render.fuzzoffset from the
//   C FUZZOFF table (the C R_InitBuffer also sets ylookup /
//   columnofs, which the guest does not keep).
// - `init_translation_tables(render)`: fill
//   render.translations from the three hardcoded C tables
//   in r_draw.c (player colour translations).
// - `fill_back_screen(render, video, wad, rdata)`: draw the
//   full 320x200 backscreen (flat + patches) into
//   video.frame. Called once on entering a level; the level
//   render only touches rows 0..167, so the backscreen
//   (rows 168..199, the status-bar area) stays in place.
// - `draw_view_border(render, video)`: a no-op in the guest:
//   the view is full width (320) and R_FillBackScreen has
//   already drawn the whole screen into video.frame, so
//   there is no border to copy per frame.
//
// Notes on the C source (r_draw.c / r_things.c), for the
// next workers — read these before calling the functions,
// because the task brief's shorthand differs from the
// upstream code in three places:
// - Upstream R_DrawColumn has no `dc_texheight` global and
//   no `frac %= texheight` step: it indexes the column with
//   `(frac >> FRACBITS) & 127`, which is the wrap for a
//   128-high texture, and it adds fracstep after *every*
//   row (the do/while loop runs yh-yl+1 times), not only
//   on the last row. This guest generalises the mask: when
//   `dc_texheight` is set, it is the texture height in
//   *fixed point* (the same units as Texture.textureheight,
//   i.e. height << FRACBITS, so r_segs can assign
//   `dc_texheight = textureheight[tex]` directly) and the
//   index is `(frac rem_euclid dc_texheight) >> FRACBITS`;
//   when it is 0 (unset) the vanilla `& 127` mask is used.
//   For a 128-high texture both give byte-identical
//   indices, including for negative frac. Tall textures
//   (> 128) therefore draw correctly instead of wrapping
//   at 128 as vanilla does.
// - Upstream has no FixedDiv in the sprite column path
//   either: R_DrawMaskedColumn adjusts dc_texturemid per
//   post with `basetexturemid - (topdelta << FRACBITS)` and
//   then calls the *same* R_DrawColumn loop. The guest
//   splits the loops because the sprite source is a patch
//   column, not a 128-byte texture column: `draw_sprite_column`
//   indexes `frac >> FRACBITS` directly, with no mask and
//   no texheight wrap, and skips rows whose index falls
//   outside the supplied slice. The per-post texturemid
//   adjustment is the caller's job, in
//   r_things::draw_masked_column, exactly as in C; this
//   function takes dc_texturemid as already adjusted.
// - R_FillBackScreen in C returns immediately when the
//   view is full width, and only tiles rows 0..167 of the
//   flat into a separate background buffer. The guest does
//   not take that early return (its header contract is to
//   draw the full 320x200 backscreen into video.frame, so
//   the status-bar rows 168..199 keep the flat underneath
//   the status bar). The flat is FLOOR7_2 for DOOM and
//   GRNROCK for DOOM II, as in C; the guest picks
//   whichever of the two lumps the WAD actually holds.
//   The border patches are drawn at the C coordinates
//   with viewwindowx = viewwindowy = 0 (full-width view);
//   v_video::draw_patch clips, so the off-screen ones
//   (top / left / right bezels and most corners) draw
//   nothing, and only the bottom bezel strip at
//   y = viewheight is visible.
// - R_DrawFuzzColumn computes frac / fracstep in C but
//   never uses them for indexing (the source pixel comes
//   from the framebuffer at dest +/- 320); this guest
//   does not compute them. The fuzz colormap is colormap
//   table 6 (offset 6*256 into Video.colormap).
// - R_DrawTranslatedColumn in C also indexes the source
//   with `frac >> FRACBITS` directly (no & 127 mask);
//   this guest matches that, with out-of-range rows
//   skipped. dc_translation is an index 0..2 into
//   render.translations (clamped); the C pointer form is
//   translationtables - 256 + offset, which selects one
//   of the same three tables.
// - All draw functions clip to the 320x200 frame instead
//   of the C RANGECHECK error: a column or span partly
//   off screen draws its on-screen part and never
//   panics. A missing or short colormap leaves the
//   affected pixels unwritten instead of reading past
//   the colormap lump.

use crate::fixed::{Fixed, FRACBITS};
use crate::r_data::flat_num_for_name;
use crate::r_defs::RData;
use crate::r_main::Render;
use crate::v_video;
use crate::video::{Video, SCREEN_H, SCREEN_W};
use crate::wad::Wad;

// FUZZOFF table (r_draw.c): 50 entries, each +320 or
// -320 (one framebuffer row down / up in the same
// column). Copied as data.
const FUZZOFF: [i32; 50] = [
    320, -320, 320, -320, 320, 320, -320, 320, 320, -320, 320, 320, 320, -320, 320, 320, 320, -320,
    -320, -320, -320, 320, -320, -320, 320, 320, 320, 320, -320, 320, -320, 320, 320, -320, -320,
    320, 320, -320, -320, -320, -320, 320, 320, 320, 320, -320, 320, 320, -320, 320,
];

// The colormap entry for a source index, or None when the
// colormap offset runs past the loaded COLORMAP lump.
fn colormap_at(video: &Video, offset: usize, index: u8) -> Option<u8> {
    match video.colormap.get(offset + (index as usize)) {
        Some(v) => Some(*v),
        None => None,
    }
}

// The texture-column index for a wall column (see the
// header note): texheight wrap in fixed-point units when
// dc_texheight is set, otherwise the vanilla & 127 mask.
fn wall_index(render: &Render, frac: Fixed) -> usize {
    if render.dc_texheight > 0 {
        let wrapped = frac.rem_euclid(render.dc_texheight);
        (wrapped >> FRACBITS) as usize
    } else {
        ((frac >> FRACBITS) & 127) as usize
    }
}

// R_DrawColumn: draw one wall column. The loop is the C
// do/while: it runs yh-yl+1 times (yl <= yh), frac
// advances by fracstep after every row including the
// last, and the destination is y*320+x.
pub fn draw_column(render: &mut Render, video: &mut Video, source: &[u8]) {
    let count = render.dc_yh - render.dc_yl;
    if count < 0 {
        return;
    }
    let fracstep = render.dc_iscale;
    let mut frac = render
        .dc_texturemid
        .wrapping_add((render.dc_yl.wrapping_sub(render.centery)).wrapping_mul(fracstep));
    let x = render.dc_x;
    let colormap = render.dc_colormap;
    let mut y = render.dc_yl;
    while y <= render.dc_yh {
        if x >= 0 && x < (SCREEN_W as i32) && y >= 0 && y < (SCREEN_H as i32) {
            let idx = wall_index(render, frac);
            if idx < source.len() {
                let src = source[idx];
                match colormap_at(video, colormap, src) {
                    Some(c) => {
                        video.frame[(y as usize) * SCREEN_W + (x as usize)] = c;
                    }
                    None => {}
                }
            }
        }
        frac = frac.wrapping_add(fracstep);
        y = y + 1;
    }
}

// The sprite column loop (R_DrawMaskedColumn's per-post
// call into R_DrawColumn, split out as its own function
// because the source is a patch column, not a 128-byte
// texture column): same frac start as draw_column, but
// the index is frac >> FRACBITS directly — no mask, no
// texheight wrap — and rows indexing outside the slice
// are skipped. dc_texturemid must already carry the
// per-post adjustment (see the header note).
pub fn draw_sprite_column(render: &mut Render, video: &mut Video, source: &[u8]) {
    let count = render.dc_yh - render.dc_yl;
    if count < 0 {
        return;
    }
    let fracstep = render.dc_iscale;
    let mut frac = render
        .dc_texturemid
        .wrapping_add((render.dc_yl.wrapping_sub(render.centery)).wrapping_mul(fracstep));
    let x = render.dc_x;
    let colormap = render.dc_colormap;
    let mut y = render.dc_yl;
    while y <= render.dc_yh {
        if x >= 0 && x < (SCREEN_W as i32) && y >= 0 && y < (SCREEN_H as i32) {
            let idx = frac >> FRACBITS;
            if idx >= 0 && (idx as usize) < source.len() {
                let src = source[idx as usize];
                match colormap_at(video, colormap, src) {
                    Some(c) => {
                        video.frame[(y as usize) * SCREEN_W + (x as usize)] = c;
                    }
                    None => {}
                }
            }
        }
        frac = frac.wrapping_add(fracstep);
        y = y + 1;
    }
}

// R_DrawFuzzColumn: the spectre / invisibility column.
// Borders are adjusted first (yl 0 -> 1, yh ==
// viewheight-1 -> viewheight-2), then each row copies
// the framebuffer pixel one row above or below (fuzzoffset
// table, advancing fuzzpos, wrapping at 50) through
// colormap table 6.
pub fn draw_fuzz_column(render: &mut Render, video: &mut Video) {
    if render.dc_yl == 0 {
        render.dc_yl = 1;
    }
    let viewheight = if render.viewheight > 0 {
        render.viewheight
    } else {
        SCREEN_H as i32
    };
    if render.dc_yh == viewheight - 1 {
        render.dc_yh = viewheight - 2;
    }
    let count = render.dc_yh - render.dc_yl;
    if count < 0 {
        return;
    }
    let x = render.dc_x;
    let mut y = render.dc_yl;
    while y <= render.dc_yh {
        if x >= 0 && x < (SCREEN_W as i32) && y >= 0 && y < (SCREEN_H as i32) {
            let dest = (y as usize) * SCREEN_W + (x as usize);
            let off = render.fuzzoffset[render.fuzzpos];
            let src = (dest as i32) + off;
            if src >= 0 && (src as usize) < video.frame.len() {
                let pixel = video.frame[src as usize];
                match colormap_at(video, 6 * 256, pixel) {
                    Some(c) => {
                        video.frame[dest] = c;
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

// R_DrawTranslatedColumn: the player-colour column. The
// source index is frac >> FRACBITS directly (no mask, as
// in C); the source byte is remapped through
// translations[dc_translation] before the colormap.
pub fn draw_translated_column(render: &mut Render, video: &mut Video, source: &[u8]) {
    let count = render.dc_yh - render.dc_yl;
    if count < 0 {
        return;
    }
    let fracstep = render.dc_iscale;
    let mut frac = render
        .dc_texturemid
        .wrapping_add((render.dc_yl.wrapping_sub(render.centery)).wrapping_mul(fracstep));
    let x = render.dc_x;
    let colormap = render.dc_colormap;
    let table = if render.dc_translation > 2 {
        2
    } else {
        render.dc_translation
    };
    let mut y = render.dc_yl;
    while y <= render.dc_yh {
        if x >= 0 && x < (SCREEN_W as i32) && y >= 0 && y < (SCREEN_H as i32) {
            let idx = frac >> FRACBITS;
            if idx >= 0 && (idx as usize) < source.len() {
                let translated = render.translations[table][source[idx as usize] as usize];
                match colormap_at(video, colormap, translated) {
                    Some(c) => {
                        video.frame[(y as usize) * SCREEN_W + (x as usize)] = c;
                    }
                    None => {}
                }
            }
        }
        frac = frac.wrapping_add(fracstep);
        y = y + 1;
    }
}

// R_DrawSpan: draw one 64x64 flat span. position / step
// pack x in the top 16 bits and y in the bottom 16 bits
// (top 6 bits of each 16-bit part are the integer part,
// bottom 10 the fraction), exactly as in C; the spot is
// ((position >> 4) & 0x0fc0) | (position >> 26).
pub fn draw_span(render: &mut Render, video: &mut Video, source: &[u8]) {
    if render.ds_x2 < render.ds_x1 {
        return;
    }
    let position: u32 = (((render.ds_xfrac as u32) << 10) & 0xffff0000)
        | (((render.ds_yfrac as u32) >> 6) & 0x0000ffff);
    let step: u32 = (((render.ds_xstep as u32) << 10) & 0xffff0000)
        | (((render.ds_ystep as u32) >> 6) & 0x0000ffff);
    let mut pos = position;
    let colormap = render.ds_colormap;
    let y = render.ds_y;
    let mut x = render.ds_x1;
    while x <= render.ds_x2 {
        if x >= 0 && x < (SCREEN_W as i32) && y >= 0 && y < (SCREEN_H as i32) {
            let ytemp = (pos >> 4) & 0x0fc0;
            let xtemp = pos >> 26;
            let spot = (xtemp | ytemp) as usize;
            if spot < source.len() {
                let src = source[spot];
                match colormap_at(video, colormap, src) {
                    Some(c) => {
                        video.frame[(y as usize) * SCREEN_W + (x as usize)] = c;
                    }
                    None => {}
                }
            }
        }
        pos = pos.wrapping_add(step);
        x = x + 1;
    }
}

// R_InitBuffer (the part the guest keeps): fill
// fuzzoffset from the FUZZOFF table. ylookup /
// columnofs are not kept by the guest (the draw
// functions compute y*320+x directly).
pub fn init_buffer(render: &mut Render) {
    let mut i: usize = 0;
    while i < 50 {
        render.fuzzoffset[i] = FUZZOFF[i];
        i = i + 1;
    }
}

// R_InitTranslationTables: the three hardcoded tables.
// The green ramp 0x70..0x7f maps to gray (0x60+),
// brown (0x40+) and red (0x20+); every other colour
// maps to itself in all three tables.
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

// R_FillBackScreen (guest form — see the header note):
// tile the backscreen flat over the whole 320x200 frame,
// then draw the border patches at the C coordinates with
// a full-width view (viewwindowx = viewwindowy = 0).
// A missing flat or patch lump is skipped, leaving
// whatever was in the frame.
pub fn fill_back_screen(render: &mut Render, video: &mut Video, wad: &Wad, rdata: &RData) {
    let floor72: [u8; 8] = [b'F', b'L', b'O', b'O', b'R', b'7', b'_', b'2'];
    let grnrock: [u8; 8] = [b'G', b'R', b'N', b'R', b'O', b'C', b'K', 0];
    let flat_num = flat_num_for_name(rdata, wad, &floor72);
    let flat_num = if flat_num >= 0 {
        flat_num
    } else {
        flat_num_for_name(rdata, wad, &grnrock)
    };
    if flat_num >= 0 {
        let lump = (rdata.firstflat + flat_num) as usize;
        let flat = wad.data(lump);
        if flat.len() >= 4096 {
            let mut y: usize = 0;
            while y < SCREEN_H {
                let row = (y & 63) << 6;
                let mut x: usize = 0;
                while x < SCREEN_W {
                    video.frame[y * SCREEN_W + x] = flat[row + (x & 63)];
                    x = x + 1;
                }
                y = y + 1;
            }
        }
    }
    let viewwidth = if render.scaledviewwidth > 0 {
        render.scaledviewwidth
    } else {
        SCREEN_W as i32
    };
    let viewheight = if render.viewheight > 0 {
        render.viewheight
    } else {
        168
    };
    // Top and bottom bezels (8-pixel patches, step 8).
    let mut x: i32 = 0;
    while x < viewwidth {
        if let Some(idx) = wad.find_str("BRDR_T") {
            v_video::draw_patch(video, x, -8, wad.data(idx));
        }
        if let Some(idx) = wad.find_str("BRDR_B") {
            v_video::draw_patch(video, x, viewheight, wad.data(idx));
        }
        x = x + 8;
    }
    // Left and right bezels.
    let mut y: i32 = 0;
    while y < viewheight {
        if let Some(idx) = wad.find_str("BRDR_L") {
            v_video::draw_patch(video, -8, y, wad.data(idx));
        }
        if let Some(idx) = wad.find_str("BRDR_R") {
            v_video::draw_patch(video, viewwidth, y, wad.data(idx));
        }
        y = y + 8;
    }
    // Corners.
    if let Some(idx) = wad.find_str("BRDR_TL") {
        v_video::draw_patch(video, -8, -8, wad.data(idx));
    }
    if let Some(idx) = wad.find_str("BRDR_TR") {
        v_video::draw_patch(video, viewwidth, -8, wad.data(idx));
    }
    if let Some(idx) = wad.find_str("BRDR_BL") {
        v_video::draw_patch(video, -8, viewheight, wad.data(idx));
    }
    if let Some(idx) = wad.find_str("BRDR_BR") {
        v_video::draw_patch(video, viewwidth, viewheight, wad.data(idx));
    }
}

// R_DrawViewBorder: a no-op in the guest (see the header
// comment). The parameters are kept so the signature
// matches the other draw entry points.
pub fn draw_view_border(render: &mut Render, video: &mut Video) {
    let _ = render;
    let _ = video;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::r_data::init_data;
    use crate::video::{read_test_wad, test_wad_from_bytes};
    use crate::doom::Doom;

    // A video with an identity colormap: table 0 is the
    // identity, table 6 (fuzz) is identity too, so the
    // draw functions' output equals the source bytes and
    // the tests check the sampling math, not the palette.
    fn identity_video() -> Video {
        let mut video = Video::new();
        let mut i: usize = 0;
        while i < 8704 {
            video.colormap.push((i % 256) as u8);
            i = i + 1;
        }
        video
    }

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    #[test]
    fn column_draws_scaled_source_rows() {
        let mut render = Render::new();
        let mut video = identity_video();
        // A 128-byte column whose byte i is i itself.
        let mut source = [0u8; 128];
        let mut i: usize = 0;
        while i < 128 {
            source[i] = i as u8;
            i = i + 1;
        }
        render.centery = 84;
        render.dc_x = 10;
        render.dc_yl = 80;
        render.dc_yh = 84;
        render.dc_iscale = 1 << FRACBITS; // 1:1 scale
        render.dc_texturemid = 0;
        render.dc_texheight = 0; // vanilla &127 path
        render.dc_colormap = 0;
        draw_column(&mut render, &mut video, &source);
        // frac at y=80 is (80-84)*FRACUNIT = -4<<16, so the
        // &127 index is 124, then 125..127, 0 (wraps).
        assert_eq!(video.frame[80 * 320 + 10], 124);
        assert_eq!(video.frame[81 * 320 + 10], 125);
        assert_eq!(video.frame[82 * 320 + 10], 126);
        assert_eq!(video.frame[83 * 320 + 10], 127);
        assert_eq!(video.frame[84 * 320 + 10], 0);
        // Nothing written outside the column range.
        assert_eq!(video.frame[79 * 320 + 10], 0);
        assert_eq!(video.frame[85 * 320 + 10], 0);
        assert_eq!(video.frame[80 * 320 + 11], 0);
    }

    #[test]
    fn column_texheight_wrap_matches_mask_at_128() {
        let mut source = [0u8; 128];
        let mut i: usize = 0;
        while i < 128 {
            source[i] = i as u8;
            i = i + 1;
        }
        // Same setup twice: once with the vanilla mask
        // (dc_texheight 0), once with dc_texheight set to
        // 128 in fixed point. The outputs must be identical.
        let mut first = [0u8; 64000];
        let mut second = [0u8; 64000];
        let mut pass = 0;
        while pass < 2 {
            let mut render = Render::new();
            let mut video = identity_video();
            render.centery = 84;
            render.dc_x = 5;
            render.dc_yl = 70;
            render.dc_yh = 100;
            render.dc_iscale = (3 << FRACBITS) / 2; // 1.5x
            render.dc_texturemid = 20 << FRACBITS;
            render.dc_texheight = if pass == 0 { 0 } else { 128 << FRACBITS };
            render.dc_colormap = 0;
            draw_column(&mut render, &mut video, &source);
            let mut k: usize = 0;
            while k < 64000 {
                if pass == 0 {
                    first[k] = video.frame[k];
                } else {
                    second[k] = video.frame[k];
                }
                k = k + 1;
            }
            pass = pass + 1;
        }
        assert_eq!(first, second);
    }

    #[test]
    fn column_zero_length_draws_nothing() {
        let mut render = Render::new();
        let mut video = identity_video();
        let source = [7u8; 128];
        render.centery = 84;
        render.dc_x = 10;
        render.dc_yl = 50;
        render.dc_yh = 49; // yl > yh
        render.dc_iscale = 1 << FRACBITS;
        render.dc_texturemid = 0;
        draw_column(&mut render, &mut video, &source);
        assert_eq!(video.frame[50 * 320 + 10], 0);
    }

    #[test]
    fn sprite_column_has_no_wrap() {
        let mut render = Render::new();
        let mut video = identity_video();
        // A short patch column (16 bytes): indices past
        // the end must be skipped, never wrapped to 0.
        let mut source = [0u8; 16];
        let mut i: usize = 0;
        while i < 16 {
            source[i] = (100 + i) as u8;
            i = i + 1;
        }
        render.centery = 84;
        render.dc_x = 20;
        render.dc_yl = 84;
        render.dc_yh = 84 + 20;
        render.dc_iscale = 1 << FRACBITS;
        render.dc_texturemid = 0;
        render.dc_colormap = 0;
        draw_sprite_column(&mut render, &mut video, &source);
        // Rows 84..99 index 0..15; rows 100..104 are out
        // of range and stay 0.
        assert_eq!(video.frame[84 * 320 + 20], 100);
        assert_eq!(video.frame[99 * 320 + 20], 115);
        assert_eq!(video.frame[100 * 320 + 20], 0);
        assert_eq!(video.frame[104 * 320 + 20], 0);
        // The same range through draw_column would wrap
        // at 128 and still write (different function).
        let mut video2 = identity_video();
        render.dc_yl = 84;
        render.dc_yh = 84;
        draw_column(&mut render, &mut video2, &source);
        assert_eq!(video2.frame[84 * 320 + 20], 100);
    }

    #[test]
    fn fuzz_column_uses_neighbour_and_table() {
        let mut render = Render::new();
        let mut video = identity_video();
        init_buffer(&mut render);
        // fuzzoffset[0] is +320 (the row below).
        assert_eq!(render.fuzzoffset[0], 320);
        assert_eq!(render.fuzzoffset[1], -320);
        // Fill the frame with a known pattern: pixel value
        // equals its row number.
        let mut i: usize = 0;
        while i < 64000 {
            video.frame[i] = (i / 320) as u8;
            i = i + 1;
        }
        render.viewheight = 168;
        render.centery = 84;
        render.dc_x = 30;
        render.dc_yl = 50;
        render.dc_yh = 50;
        render.dc_iscale = 1 << FRACBITS;
        render.dc_texturemid = 0;
        render.fuzzpos = 0;
        draw_fuzz_column(&mut render, &mut video);
        // fuzzpos 0 reads the row below (row 51), through
        // colormap table 6 (identity here), and advances.
        assert_eq!(video.frame[50 * 320 + 30], 51);
        assert_eq!(render.fuzzpos, 1);
        // yl == 0 is clamped to 1, yh == viewheight-1 to
        // viewheight-2 (the mutation is the C behaviour).
        render.dc_yl = 0;
        render.dc_yh = 167;
        draw_fuzz_column(&mut render, &mut video);
        assert_eq!(render.dc_yl, 1);
        assert_eq!(render.dc_yh, 166);
    }

    #[test]
    fn translated_column_remaps_green_ramp() {
        let mut render = Render::new();
        let mut video = identity_video();
        init_translation_tables(&mut render);
        let mut source = [0u8; 128];
        source[0] = 0x70; // green ramp start
        source[1] = 0x7f; // green ramp end
        source[2] = 0x10; // untouched colour
        render.centery = 84;
        render.dc_x = 40;
        render.dc_yl = 84;
        render.dc_yh = 86;
        render.dc_iscale = 1 << FRACBITS;
        render.dc_texturemid = 0;
        render.dc_colormap = 0;
        render.dc_translation = 0; // green -> gray
        draw_translated_column(&mut render, &mut video, &source);
        assert_eq!(video.frame[84 * 320 + 40], 0x60);
        assert_eq!(video.frame[85 * 320 + 40], 0x6f);
        assert_eq!(video.frame[86 * 320 + 40], 0x10);
        // Table 2 (green -> red).
        let mut video2 = identity_video();
        render.dc_translation = 2;
        draw_translated_column(&mut render, &mut video2, &source);
        assert_eq!(video2.frame[84 * 320 + 40], 0x20);
        assert_eq!(video2.frame[85 * 320 + 40], 0x2f);
    }

    #[test]
    fn translation_tables_match_c() {
        let mut render = Render::new();
        init_translation_tables(&mut render);
        assert_eq!(render.translations[0][0x70], 0x60);
        assert_eq!(render.translations[0][0x7f], 0x6f);
        assert_eq!(render.translations[1][0x70], 0x40);
        assert_eq!(render.translations[1][0x7f], 0x4f);
        assert_eq!(render.translations[2][0x70], 0x20);
        assert_eq!(render.translations[2][0x7f], 0x2f);
        // Outside the green ramp every table is identity.
        assert_eq!(render.translations[0][0], 0);
        assert_eq!(render.translations[1][0x6f], 0x6f);
        assert_eq!(render.translations[2][0x80], 0x80);
        assert_eq!(render.translations[0][255], 255);
    }

    #[test]
    fn span_samples_64x64_flat() {
        let mut render = Render::new();
        let mut video = identity_video();
        // A 64x64 flat whose byte at (x, y) is y*64+x
        // low byte; use a pattern that distinguishes x
        // and y: value = (x + 64*y) % 256 is ambiguous,
        // so use value = x*4 + y (unique mod 256 for the
        // small range this test walks).
        let mut flat = [0u8; 4096];
        let mut fy: usize = 0;
        while fy < 64 {
            let mut fx: usize = 0;
            while fx < 64 {
                flat[fy * 64 + fx] = ((fx * 4 + fy) % 256) as u8;
                fx = fx + 1;
            }
            fy = fy + 1;
        }
        render.ds_y = 100;
        render.ds_x1 = 10;
        render.ds_x2 = 13;
        render.ds_colormap = 0;
        // Start at flat (0, 0), step +1 in x per screen
        // pixel, 0 in y.
        render.ds_xfrac = 0;
        render.ds_yfrac = 0;
        render.ds_xstep = 1 << FRACBITS;
        render.ds_ystep = 0;
        draw_span(&mut render, &mut video, &flat);
        assert_eq!(video.frame[100 * 320 + 10], flat[0]);
        assert_eq!(video.frame[100 * 320 + 11], flat[1]);
        assert_eq!(video.frame[100 * 320 + 12], flat[2]);
        assert_eq!(video.frame[100 * 320 + 13], flat[3]);
        assert_eq!(video.frame[100 * 320 + 14], 0);
        // A span with x2 < x1 draws nothing.
        render.ds_x1 = 20;
        render.ds_x2 = 19;
        draw_span(&mut render, &mut video, &flat);
        assert_eq!(video.frame[100 * 320 + 20], 0);
    }

    #[test]
    fn span_y_step_moves_down_flat_rows() {
        let mut render = Render::new();
        let mut video = identity_video();
        let mut flat = [0u8; 4096];
        let mut i: usize = 0;
        while i < 4096 {
            flat[i] = (i % 256) as u8;
            i = i + 1;
        }
        render.ds_y = 60;
        render.ds_x1 = 0;
        render.ds_x2 = 1;
        render.ds_colormap = 0;
        render.ds_xfrac = 0;
        render.ds_yfrac = 0;
        render.ds_xstep = 0;
        render.ds_ystep = 1 << FRACBITS; // +1 flat row / px
        draw_span(&mut render, &mut video, &flat);
        assert_eq!(video.frame[60 * 320 + 0], flat[0]);
        assert_eq!(video.frame[60 * 320 + 1], flat[64]);
    }

    #[test]
    fn init_buffer_fills_fuzzoff() {
        let mut render = Render::new();
        init_buffer(&mut render);
        assert_eq!(render.fuzzoffset.len(), 50);
        let mut i: usize = 0;
        while i < 50 {
            assert!(render.fuzzoffset[i] == 320 || render.fuzzoffset[i] == -320);
            i = i + 1;
        }
        assert_eq!(render.fuzzoffset[0], 320);
        assert_eq!(render.fuzzoffset[49], 320);
    }

    #[test]
    fn fill_back_screen_tiles_flat_and_keeps_rows() {
        let mut doom = load_doom();
        init_data(&mut doom);
        let mut render = Render::new();
        render.viewheight = 168;
        render.scaledviewwidth = 320;
        let mut video = Video::new();
        video.load_colormap(&doom.wad);
        fill_back_screen(&mut render, &mut video, &doom.wad, &doom.rdata);
        // The whole frame is tiled with FLOOR7_2: spot-check
        // the flat bytes at several rows/columns, including
        // the status-bar rows the level render never touches.
        let flat_idx = flat_num_for_name(&doom.rdata, &doom.wad, &[b'F', b'L', b'O', b'O', b'R', b'7', b'_', b'2']);
        assert!(flat_idx >= 0);
        let flat = doom.wad.data((doom.rdata.firstflat + flat_idx) as usize);
        assert_eq!(flat.len(), 4096);
        assert_eq!(video.frame[0], flat[0]);
        assert_eq!(video.frame[63], flat[63]);
        assert_eq!(video.frame[64], flat[0]);
        assert_eq!(video.frame[64 * 320 + 5], flat[5]);
        assert_eq!(video.frame[199 * 320 + 319], flat[((199 & 63) << 6) + (319 & 63)]);
        // The frame is not all one value (the flat varies).
        let mut varied = false;
        let mut i: usize = 1;
        while i < 64000 {
            if video.frame[i] != video.frame[0] {
                varied = true;
            }
            i = i + 1;
        }
        assert!(varied);
        // draw_view_border is a no-op: the frame is
        // unchanged by it.
        let before = video.frame;
        draw_view_border(&mut render, &mut video);
        assert_eq!(video.frame, before);
    }
}
