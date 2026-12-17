// Patch drawing (v_video.c: V_DrawPatch, V_DrawPatchFlipped,
// V_DrawBlock), reimplemented with clipping instead of the
// vanilla RANGECHECK error: pixels outside the 320x200 frame are
// skipped, and a malformed or short patch draws nothing at all
// and never panics or reads out of bounds.
//
// Patch format: header (width u16 LE, height u16 LE, leftoffset
// i16 LE, topoffset i16 LE, columnofs[width] u32 LE); each column
// is a run of posts (topdelta u8, length u8, pad u8, `length`
// pixel bytes, pad u8), terminated by a 0xFF topdelta. The draw
// origin is the patch origin: the top-left corner lands at
// (x - leftoffset, y - topoffset), as in V_DrawPatch.

use crate::video::{Video, SCREEN_H, SCREEN_W};

fn read_u16(patch: &[u8], off: usize) -> Option<u16> {
    if off + 2 > patch.len() {
        return None;
    }
    Some((patch[off] as u16) | ((patch[off + 1] as u16) << 8))
}

fn read_i16(patch: &[u8], off: usize) -> Option<i16> {
    match read_u16(patch, off) {
        Some(v) => Some(v as i16),
        None => None,
    }
}

fn read_u32(patch: &[u8], off: usize) -> Option<u32> {
    if off + 4 > patch.len() {
        return None;
    }
    Some(
        (patch[off] as u32)
            | ((patch[off + 1] as u32) << 8)
            | ((patch[off + 2] as u32) << 16)
            | ((patch[off + 3] as u32) << 24),
    )
}

struct PatchInfo {
    width: usize,
    left: i32,
    top: i32,
}

fn parse_header(patch: &[u8]) -> Option<PatchInfo> {
    if patch.len() < 8 {
        return None;
    }
    let width = match read_u16(patch, 0) {
        Some(v) => v as usize,
        None => return None,
    };
    let height = match read_u16(patch, 2) {
        Some(v) => v as usize,
        None => return None,
    };
    if width == 0 || height == 0 {
        return None;
    }
    // The columnofs table must fit inside the patch.
    if patch.len() < 8 + 4 * width {
        return None;
    }
    let left = match read_i16(patch, 4) {
        Some(v) => v as i32,
        None => return None,
    };
    let top = match read_i16(patch, 6) {
        Some(v) => v as i32,
        None => return None,
    };
    Some(PatchInfo {
        width: width,
        left: left,
        top: top,
    })
}

fn column_offset(patch: &[u8], col: usize) -> Option<usize> {
    let off = match read_u32(patch, 8 + 4 * col) {
        Some(v) => v as usize,
        None => return None,
    };
    if off >= patch.len() {
        return None;
    }
    Some(off)
}

// Validate every column's post chain fits inside the patch.
// Runs before any pixel is written, so a malformed patch draws
// nothing at all. Each post is 4 + length bytes; the walk only
// moves forward, so it always terminates.
fn patch_valid(patch: &[u8], info: &PatchInfo) -> bool {
    let mut col: usize = 0;
    while col < info.width {
        let mut pos = match column_offset(patch, col) {
            Some(p) => p,
            None => return false,
        };
        loop {
            // The terminator is a single 0xFF byte, so only one
            // byte is needed to read topdelta; length needs two.
            if pos + 1 > patch.len() {
                return false;
            }
            let topdelta = patch[pos];
            if topdelta == 0xff {
                break;
            }
            if pos + 2 > patch.len() {
                return false;
            }
            let length = patch[pos + 1] as usize;
            if pos + 4 + length > patch.len() {
                return false;
            }
            pos = pos + 4 + length;
        }
        col = col + 1;
    }
    true
}

fn draw_patch_inner(video: &mut Video, x: i32, y: i32, patch: &[u8], flipped: bool) {
    let info = match parse_header(patch) {
        Some(i) => i,
        None => return,
    };
    if !patch_valid(patch, &info) {
        return;
    }
    let ox = x.wrapping_sub(info.left);
    let oy = y.wrapping_sub(info.top);
    let s = video.scale;
    let stride = video.width;
    let flen = video.frame.len();
    let mut col: usize = 0;
    while col < info.width {
        let dx = ox.wrapping_add(col as i32);
        if dx >= 0 && dx < SCREEN_W as i32 {
            // Flipped draws screen column `col` from patch column
            // `width - 1 - col` (V_DrawPatchFlipped).
            let src_col = if flipped { info.width - 1 - col } else { col };
            let mut pos = match column_offset(patch, src_col) {
                Some(p) => p,
                None => {
                    col = col + 1;
                    continue;
                }
            };
            let bx = (dx as usize) * s;
            loop {
                let topdelta = patch[pos];
                if topdelta == 0xff {
                    break;
                }
                let length = patch[pos + 1] as usize;
                let y_start = oy.wrapping_add(topdelta as i32);
                let mut k: usize = 0;
                if y_start < 0 {
                    let skip = (-y_start) as usize;
                    if skip >= length {
                        pos = pos + 4 + length;
                        continue;
                    }
                    k = skip;
                }
                let mut k_end = length;
                let y_end = y_start.wrapping_add(length as i32);
                if y_end > SCREEN_H as i32 {
                    let over = (y_end - (SCREEN_H as i32)) as usize;
                    if over >= k_end {
                        pos = pos + 4 + length;
                        continue;
                    }
                    k_end = k_end - over;
                }
                if k < k_end {
                    let dy0 = (y_start + (k as i32)) as usize;
                    if s == 1 {
                        let mut dst = dy0 * stride + bx;
                        while k < k_end {
                            if dst < flen {
                                video.frame[dst] = patch[pos + 3 + k];
                            }
                            dst = dst + stride;
                            k = k + 1;
                        }
                    } else if s == 2 {
                        let row_step = stride * 2;
                        let mut dst = dy0 * row_step + bx;
                        while k < k_end {
                            let px = patch[pos + 3 + k];
                            if dst + stride + 1 < flen {
                                video.frame[dst] = px;
                                video.frame[dst + 1] = px;
                                video.frame[dst + stride] = px;
                                video.frame[dst + stride + 1] = px;
                            }
                            dst = dst + row_step;
                            k = k + 1;
                        }
                    } else if s == 4 {
                        let row_step = stride * 4;
                        let mut dst = dy0 * row_step + bx;
                        while k < k_end {
                            let px = patch[pos + 3 + k];
                            let quad = [px, px, px, px];
                            if dst + stride * 3 + 4 <= flen {
                                video.frame[dst..dst + 4].copy_from_slice(&quad);
                                video.frame[dst + stride..dst + stride + 4].copy_from_slice(&quad);
                                video.frame[dst + stride * 2..dst + stride * 2 + 4]
                                    .copy_from_slice(&quad);
                                video.frame[dst + stride * 3..dst + stride * 3 + 4]
                                    .copy_from_slice(&quad);
                            }
                            dst = dst + row_step;
                            k = k + 1;
                        }
                    } else {
                        let row_step = stride * s;
                        let mut dst = dy0 * row_step + bx;
                        while k < k_end {
                            let px = patch[pos + 3 + k];
                            let mut sy: usize = 0;
                            while sy < s {
                                let r = dst + sy * stride;
                                if r + s <= flen {
                                    video.frame[r..r + s].fill(px);
                                }
                                sy = sy + 1;
                            }
                            dst = dst + row_step;
                            k = k + 1;
                        }
                    }
                }
                pos = pos + 4 + length;
            }
        }
        col = col + 1;
    }
}

pub fn draw_patch(video: &mut Video, x: i32, y: i32, patch: &[u8]) {
    draw_patch_inner(video, x, y, patch, false);
}

// Patch width / height from the header (v_video.c reads
// SHORT(patch->width) / SHORT(patch->height)). None when the
// patch is too short for a header. Used by the menu and HUD
// text-width code, which need glyph sizes without drawing.
pub fn patch_width(patch: &[u8]) -> Option<usize> {
    match read_u16(patch, 0) {
        Some(v) => Some(v as usize),
        None => None,
    }
}

pub fn patch_height(patch: &[u8]) -> Option<usize> {
    match read_u16(patch, 2) {
        Some(v) => Some(v as usize),
        None => None,
    }
}

// A patch's draw offsets (leftoffset, topoffset) from its
// header (i16 at bytes 4 and 6). (0, 0) when the header is
// short.
pub fn patch_offsets(patch: &[u8]) -> (i32, i32) {
    let lo = match read_i16(patch, 4) {
        Some(v) => v as i32,
        None => 0,
    };
    let to = match read_i16(patch, 6) {
        Some(v) => v as i32,
        None => 0,
    };
    (lo, to)
}

pub fn draw_patch_flipped(video: &mut Video, x: i32, y: i32, patch: &[u8]) {
    draw_patch_inner(video, x, y, patch, true);
}

// Draw one column of a patch (F_DrawPatchCol): patch
// column `src_col` at screen column `dst_x`, from the
// patch's top offset down. Used by the episode-3 bunny
// scroll, which takes each screen column from one of two
// full-screen patches.
pub fn draw_patch_col(video: &mut Video, patch: &[u8], src_col: usize, dst_x: i32) {
    let info = match parse_header(patch) {
        Some(i) => i,
        None => return,
    };
    if !patch_valid(patch, &info) {
        return;
    }
    if dst_x < 0 || dst_x >= SCREEN_W as i32 || src_col >= info.width {
        return;
    }
    let oy = 0i32.wrapping_sub(info.top);
    let mut pos = match column_offset(patch, src_col) {
        Some(p) => p,
        None => return,
    };
    loop {
        let topdelta = patch[pos];
        if topdelta == 0xff {
            break;
        }
        let length = patch[pos + 1] as usize;
        let mut k: usize = 0;
        while k < length {
            let dy = oy.wrapping_add(topdelta as i32).wrapping_add(k as i32);
            if dy >= 0 && dy < SCREEN_H as i32 {
                video.put_virtual_pixel(dst_x, dy, patch[pos + 3 + k]);
            }
            k = k + 1;
        }
        pos = pos + 4 + length;
    }
}

// Raw block copy (V_DrawBlock): `src` is `w` * `h` bytes,
// row-major with row length `w`. Clipped to the frame; a short
// `src` copies only the bytes that exist, never reading past it.
pub fn draw_block(video: &mut Video, x: i32, y: i32, w: usize, h: usize, src: &[u8]) {
    if w == 0 || h == 0 {
        return;
    }
    let mut src_x: usize = 0;
    let mut src_y: usize = 0;
    let mut dst_x = x;
    let mut dst_y = y;
    let mut cw = w;
    let mut ch = h;
    if dst_x < 0 {
        let cut = (-dst_x) as usize;
        if cut >= cw {
            return;
        }
        src_x = src_x + cut;
        cw = cw - cut;
        dst_x = 0;
    }
    if dst_y < 0 {
        let cut = (-dst_y) as usize;
        if cut >= ch {
            return;
        }
        src_y = src_y + cut;
        ch = ch - cut;
        dst_y = 0;
    }
    if dst_x >= SCREEN_W as i32 || dst_y >= SCREEN_H as i32 {
        return;
    }
    if dst_x as usize + cw > SCREEN_W {
        cw = SCREEN_W - dst_x as usize;
    }
    if dst_y as usize + ch > SCREEN_H {
        ch = SCREEN_H - dst_y as usize;
    }
    if cw == 0 || ch == 0 {
        return;
    }
    let mut r: usize = 0;
    if video.scale == 1 {
        while r < ch {
            let src_row = (src_y + r) * w + src_x;
            if src_row >= src.len() {
                break;
            }
            let avail = src.len() - src_row;
            let n = if cw < avail { cw } else { avail };
            let dst_row = (dst_y as usize + r) * SCREEN_W + dst_x as usize;
            video.frame[dst_row..dst_row + n]
                .copy_from_slice(&src[src_row..src_row + n]);
            r = r + 1;
        }
    } else {
        while r < ch {
            let src_row = (src_y + r) * w + src_x;
            if src_row >= src.len() {
                break;
            }
            let avail = src.len() - src_row;
            let n = if cw < avail { cw } else { avail };
            let mut c: usize = 0;
            while c < n {
                video.put_virtual_pixel(
                    dst_x + (c as i32),
                    dst_y + (r as i32),
                    src[src_row + c],
                );
                c = c + 1;
            }
            r = r + 1;
        }
    }
}
