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
            loop {
                let topdelta = patch[pos];
                if topdelta == 0xff {
                    break;
                }
                let length = patch[pos + 1] as usize;
                let mut k: usize = 0;
                while k < length {
                    let dy = oy
                        .wrapping_add(topdelta as i32)
                        .wrapping_add(k as i32);
                    if dy >= 0 && dy < SCREEN_H as i32 {
                        video.frame[dy as usize * SCREEN_W + dx as usize] =
                            patch[pos + 3 + k];
                    }
                    k = k + 1;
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
                video.frame[dy as usize * SCREEN_W + dst_x as usize] = patch[pos + 3 + k];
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{lump_data, test_wad_from_bytes, Video, SCREEN_SIZE};
    use crate::video::read_test_wad;

    // Independent column decode, written separately from the
    // implementation above (for loops, per-pixel bounds checks),
    // used to cross-check draw_patch / draw_patch_flipped.
    fn decode_patch(frame: &mut [u8; SCREEN_SIZE], x: i32, y: i32, patch: &[u8], flipped: bool) {
        if patch.len() < 8 {
            return;
        }
        let width = (patch[0] as usize) | ((patch[1] as usize) << 8);
        let _height = (patch[2] as usize) | ((patch[3] as usize) << 8);
        let left = (((patch[4] as u16) | ((patch[5] as u16) << 8)) as i16) as i32;
        let top = (((patch[6] as u16) | ((patch[7] as u16) << 8)) as i16) as i32;
        if width == 0 || patch.len() < 8 + 4 * width {
            return;
        }
        let ox = x - left;
        let oy = y - top;
        for col in 0..width {
            let dx = ox + col as i32;
            if dx < 0 || dx >= SCREEN_W as i32 {
                continue;
            }
            let src_col = if flipped { width - 1 - col } else { col };
            let off = (patch[8 + 4 * src_col] as usize)
                | ((patch[8 + 4 * src_col + 1] as usize) << 8)
                | ((patch[8 + 4 * src_col + 2] as usize) << 16)
                | ((patch[8 + 4 * src_col + 3] as usize) << 24);
            if off >= patch.len() {
                continue;
            }
            let mut pos = off;
            while pos + 1 <= patch.len() {
                let topdelta = patch[pos];
                if topdelta == 0xff {
                    break;
                }
                if pos + 2 > patch.len() {
                    break;
                }
                let length = patch[pos + 1] as usize;
                if pos + 4 + length > patch.len() {
                    break;
                }
                for k in 0..length {
                    let dy = oy + topdelta as i32 + k as i32;
                    if dy >= 0 && dy < SCREEN_H as i32 {
                        frame[dy as usize * SCREEN_W + dx as usize] = patch[pos + 3 + k];
                    }
                }
                pos = pos + 4 + length;
            }
        }
    }

    fn titlepic_patch() -> Option<Vec<u8>> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let lump = lump_data(&wad, "TITLEPIC")?;
        let mut patch: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < lump.len() {
            patch.push(lump[i]);
            i = i + 1;
        }
        Some(patch)
    }

    fn assert_frames_eq(a: &[u8; SCREEN_SIZE], b: &[u8; SCREEN_SIZE]) {
        let mut i: usize = 0;
        while i < SCREEN_SIZE {
            assert_eq!(a[i], b[i], "frames differ at index {} (x {}, y {})", i, i % SCREEN_W, i / SCREEN_W);
            i = i + 1;
        }
    }

    fn count_nonzero(frame: &[u8; SCREEN_SIZE]) -> usize {
        let mut n: usize = 0;
        let mut i: usize = 0;
        while i < SCREEN_SIZE {
            if frame[i] != 0 {
                n = n + 1;
            }
            i = i + 1;
        }
        n
    }

    // FNV-1a over the frame plus the frame counter, exactly as
    // doom-dev's --title hash in main.rs.
    fn title_framehash(frame: &[u8; SCREEN_SIZE], counter: u64) -> u32 {
        let mut h: u32 = 0x811c9dc5;
        let mut i: usize = 0;
        while i < frame.len() {
            h = (h ^ (frame[i] as u32)).wrapping_mul(0x01000193);
            i = i + 1;
        }
        let mut n = counter;
        let mut k: usize = 0;
        while k < 8 {
            h = (h ^ ((n & 0xff) as u32)).wrapping_mul(0x01000193);
            n = n >> 8;
            k = k + 1;
        }
        h
    }

    #[test]
    fn titlepic_matches_independent_decode() {
        let patch = match titlepic_patch() {
            Some(p) => p,
            None => return,
        };
        // TITLEPIC is a full 320x200 patch with zero offsets:
        // width 320 = 0x0140, height 200 = 0x00C8, little-endian.
        assert_eq!(patch[0], 0x40);
        assert_eq!(patch[1], 0x01);
        assert_eq!(patch[2], 200);
        assert_eq!(patch[3], 0);
        let mut video = Video::new();
        draw_patch(&mut video, 0, 0, &patch);
        assert!(count_nonzero(&video.frame) > 10000);
        let mut expect = [0u8; SCREEN_SIZE];
        decode_patch(&mut expect, 0, 0, &patch, false);
        assert_frames_eq(&video.frame, &expect);
        // The title framehash, as doom-dev --title prints it.
        println!(
            "title framehash: {:08x}",
            title_framehash(&video.frame, 0)
        );
    }

    #[test]
    fn titlepic_flipped_matches_independent_decode() {
        let patch = match titlepic_patch() {
            Some(p) => p,
            None => return,
        };
        let mut video = Video::new();
        draw_patch_flipped(&mut video, 0, 0, &patch);
        assert!(count_nonzero(&video.frame) > 10000);
        let mut expect = [0u8; SCREEN_SIZE];
        decode_patch(&mut expect, 0, 0, &patch, true);
        assert_frames_eq(&video.frame, &expect);
        // Flipped differs from unflipped (TITLEPIC is not symmetric).
        let mut plain = Video::new();
        draw_patch(&mut plain, 0, 0, &patch);
        assert_ne!(video.frame, plain.frame);
    }

    #[test]
    fn patch_partially_offscreen_clips() {
        let patch = match titlepic_patch() {
            Some(p) => p,
            None => return,
        };
        let positions: [(i32, i32); 5] = [
            (-10, -5),
            (300, 190),
            (-319, -199),
            (319, 199),
            (-160, -100),
        ];
        let mut i: usize = 0;
        while i < positions.len() {
            let (x, y) = positions[i];
            let mut video = Video::new();
            draw_patch(&mut video, x, y, &patch);
            let mut expect = [0u8; SCREEN_SIZE];
            decode_patch(&mut expect, x, y, &patch, false);
            assert_frames_eq(&video.frame, &expect);
            assert!(count_nonzero(&video.frame) > 0);
            let mut flipped = Video::new();
            draw_patch_flipped(&mut flipped, x, y, &patch);
            let mut expect_f = [0u8; SCREEN_SIZE];
            decode_patch(&mut expect_f, x, y, &patch, true);
            assert_frames_eq(&flipped.frame, &expect_f);
            i = i + 1;
        }
        // Fully off-screen draws nothing and does not panic.
        let offs: [(i32, i32); 4] = [(400, 300), (-400, -400), (320, 0), (0, 200)];
        let mut i: usize = 0;
        while i < offs.len() {
            let (x, y) = offs[i];
            let mut video = Video::new();
            draw_patch(&mut video, x, y, &patch);
            assert_eq!(count_nonzero(&video.frame), 0);
            draw_patch_flipped(&mut video, x, y, &patch);
            assert_eq!(count_nonzero(&video.frame), 0);
            i = i + 1;
        }
    }

    #[test]
    fn truncated_patch_draws_nothing() {
        let patch = match titlepic_patch() {
            Some(p) => p,
            None => return,
        };
        // Empty, header-only, and half-length truncations.
        let mut video = Video::new();
        draw_patch(&mut video, 0, 0, &[]);
        assert_eq!(count_nonzero(&video.frame), 0);
        draw_patch(&mut video, 0, 0, &patch[..8]);
        assert_eq!(count_nonzero(&video.frame), 0);
        let half = patch.len() / 2;
        draw_patch(&mut video, 0, 0, &patch[..half]);
        assert_eq!(count_nonzero(&video.frame), 0);
        draw_patch_flipped(&mut video, 0, 0, &patch[..half]);
        assert_eq!(count_nonzero(&video.frame), 0);
        // Zero header (width 0) draws nothing.
        let zeros = [0u8; 16];
        draw_patch(&mut video, 0, 0, &zeros);
        assert_eq!(count_nonzero(&video.frame), 0);
        // Corrupt first columnofs to point past the patch.
        let mut bad = patch.clone();
        bad[8] = 0xff;
        bad[9] = 0xff;
        bad[10] = 0xff;
        bad[11] = 0x7f;
        draw_patch(&mut video, 0, 0, &bad);
        assert_eq!(count_nonzero(&video.frame), 0);
    }

    // Hand-built 2x3 patch: width 2, height 3, leftoffset 1,
    // topoffset 2; col 0 has a post at topdelta 1 of [7, 8],
    // col 1 has a post at topdelta 0 of [9]. Col 0 occupies
    // bytes 16..22 (post + terminator), so col 1 starts at 23.
    fn small_patch() -> [u8; 29] {
        [
            2, 0, 3, 0, 1, 0, 2, 0, // header
            16, 0, 0, 0, // columnofs[0] = 16
            23, 0, 0, 0, // columnofs[1] = 23
            1, 2, 0, 7, 8, 0, 0xff, // col 0: post + terminator
            0, 1, 0, 9, 0, 0xff, // col 1: post + terminator
        ]
    }

    #[test]
    fn small_patch_draws_with_offsets() {
        let patch = small_patch();
        // Origin (10, 10), offsets (1, 2): top-left lands at (9, 8).
        // Col 0 (x 9): pixels 7, 8 at y 9, 10. Col 1 (x 10):
        // pixel 9 at y 8.
        let mut video = Video::new();
        draw_patch(&mut video, 10, 10, &patch);
        assert_eq!(video.frame[8 * SCREEN_W + 10], 9);
        assert_eq!(video.frame[9 * SCREEN_W + 9], 7);
        assert_eq!(video.frame[10 * SCREEN_W + 9], 8);
        assert_eq!(count_nonzero(&video.frame), 3);
        // Flipped: the columns swap.
        let mut flipped = Video::new();
        draw_patch_flipped(&mut flipped, 10, 10, &patch);
        assert_eq!(flipped.frame[8 * SCREEN_W + 9], 9);
        assert_eq!(flipped.frame[9 * SCREEN_W + 10], 7);
        assert_eq!(flipped.frame[10 * SCREEN_W + 10], 8);
        assert_eq!(count_nonzero(&flipped.frame), 3);
    }

    #[test]
    fn draw_block_clips_and_handles_short_src() {
        // 4x3 source, values 1..12 row-major.
        let src: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let mut video = Video::new();
        draw_block(&mut video, 2, 2, 4, 3, &src);
        assert_eq!(video.frame[2 * SCREEN_W + 2], 1);
        assert_eq!(video.frame[2 * SCREEN_W + 5], 4);
        assert_eq!(video.frame[4 * SCREEN_W + 5], 12);
        assert_eq!(count_nonzero(&video.frame), 12);
        // Partially off the top-left: only src rows 1..2, cols 1..3
        // land, at dest (0, 0).
        let mut clipped = Video::new();
        draw_block(&mut clipped, -1, -1, 4, 3, &src);
        assert_eq!(clipped.frame[0], 6);
        assert_eq!(clipped.frame[1], 7);
        assert_eq!(clipped.frame[2], 8);
        assert_eq!(clipped.frame[SCREEN_W], 10);
        assert_eq!(clipped.frame[SCREEN_W + 1], 11);
        assert_eq!(clipped.frame[SCREEN_W + 2], 12);
        assert_eq!(count_nonzero(&clipped.frame), 6);
        // Fully off-screen draws nothing.
        draw_block(&mut clipped, 400, 0, 4, 3, &src);
        assert_eq!(count_nonzero(&clipped.frame), 6);
        // Short source: only the bytes that exist are copied.
        let mut short = Video::new();
        draw_block(&mut short, 0, 0, 4, 3, &src[..5]);
        assert_eq!(short.frame[0], 1);
        assert_eq!(short.frame[3], 4);
        assert_eq!(short.frame[SCREEN_W], 5);
        assert_eq!(count_nonzero(&short.frame), 5);
        // Zero size draws nothing.
        draw_block(&mut short, 0, 0, 0, 3, &src);
        draw_block(&mut short, 0, 0, 4, 0, &src);
        assert_eq!(count_nonzero(&short.frame), 5);
    }
}
