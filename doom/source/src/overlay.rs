// Backtick stats overlay (package path only).
//
// Adapted from the TM2 overlay (~/workspace/gamepkg-ports/
// twisted-metal-2/source/src/overlay.rs): the same 3x5 pixel
// font rendered as solid draw_rect calls on the host's 640x480
// tick canvas, after the game's draw_image, so it sits on top.
// There is no host text API in GamePKG 0.1.38 (tick2d.rs offers
// draw_clear / draw_rect / draw_circle / draw_image / draw_clip
// only). One font pixel is a 2x2 canvas rect; a character cell
// is 8 wide, lines are 12 apart. Worst case is 3 lines x 22
// chars x ~9 lit pixels, about 600 rects, well under the host's
// 4096-draw cap.
//
// Lines shown (DOOM's numbers, same units as TM2):
//   "<ms>.<tenths>MS <fps>FPS" frame time from
//                              gamepkg::frame_time_us() and
//                              fps = 1e6 / frame us
//   "TIC <tic>"                35 Hz game tic counter
//   "F <frame> <s>X <w>X<h>"   loop frame, render scale, window px
// When the overlay is off, present() queues no extra draws at
// all, so the framebuffer and the framehash are untouched.

pub struct OverlayStats {
    pub frame_ms_tenths: u32,
    pub fps: u32,
    pub tic: u32,
    pub frame: u64,
    pub scale: u32,
    pub win_w: u32,
    pub win_h: u32,
}

const PANEL_X: f32 = 8.0;
const PANEL_Y: f32 = 8.0;
const PANEL_W: f32 = 184.0;
const PANEL_H: f32 = 44.0;
const TEXT_X: f32 = 12.0;
const TEXT_Y: f32 = 12.0;
const CHAR_W: f32 = 8.0;
const LINE_H: f32 = 12.0;
const PIXEL: f32 = 2.0;

const PANEL_RGBA: u32 = 0x000000ff;
const TEXT_RGBA: u32 = 0x00ff00ff;

// 3x5 glyphs, one byte per row, low 3 bits left to right.
// Only the characters the three overlay lines use.
fn glyph_rows(ch: u8) -> [u8; 5] {
    match ch {
        b'0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        b'1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        b'2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        b'3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        b'4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        b'5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        b'6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        b'7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        b'8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        b'9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        b'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        b'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        b'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        b'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        b'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        b'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        b'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        b'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        b'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        b'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        b'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        b'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        b'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        b'N' => [0b101, 0b111, 0b101, 0b101, 0b101],
        b'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        b'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        b'Q' => [0b010, 0b101, 0b101, 0b010, 0b001],
        b'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        b'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        b'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        b'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        b'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        b'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        b'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        b'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        b'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        b'.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        b':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        b'/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        b'-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        b'%' => [0b101, 0b001, 0b010, 0b100, 0b101],
        _ => [0b000, 0b000, 0b000, 0b000, 0b000],
    }
}

// Append a decimal u64 to a stack buffer; returns the new length.
fn push_u64(buf: &mut [u8; 64], mut len: usize, mut value: u64) -> usize {
    let mut digits = [0u8; 20];
    let mut n: usize = 0;
    if value == 0 {
        digits[0] = b'0';
        n = 1;
    } else {
        while value > 0 {
            digits[n] = b'0' + (value % 10) as u8;
            value = value / 10;
            n = n + 1;
        }
    }
    while n > 0 {
        n = n - 1;
        if len < buf.len() {
            buf[len] = digits[n];
            len = len + 1;
        }
    }
    len
}

fn push_str(buf: &mut [u8; 64], mut len: usize, text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut i: usize = 0;
    while i < bytes.len() {
        if len < buf.len() {
            buf[len] = bytes[i];
            len = len + 1;
        }
        i = i + 1;
    }
    len
}

// Line 1: "<ms>.<tenths>MS <fps>FPS"
fn build_line1(stats: &OverlayStats, buf: &mut [u8; 64]) -> usize {
    let mut len: usize = 0;
    len = push_u64(buf, len, (stats.frame_ms_tenths / 10) as u64);
    len = push_str(buf, len, ".");
    len = push_u64(buf, len, (stats.frame_ms_tenths % 10) as u64);
    len = push_str(buf, len, "MS ");
    len = push_u64(buf, len, stats.fps as u64);
    len = push_str(buf, len, "FPS");
    len
}

// Line 2: "TIC <tic>"
fn build_line2(stats: &OverlayStats, buf: &mut [u8; 64]) -> usize {
    let mut len: usize = 0;
    len = push_str(buf, len, "TIC ");
    len = push_u64(buf, len, stats.tic as u64);
    len
}

// Line 3: "F <frame> <scale>X <win_w>X<win_h>"
fn build_line3(stats: &OverlayStats, buf: &mut [u8; 64]) -> usize {
    let mut len: usize = 0;
    len = push_str(buf, len, "F ");
    len = push_u64(buf, len, stats.frame);
    len = push_str(buf, len, " ");
    len = push_u64(buf, len, stats.scale as u64);
    len = push_str(buf, len, "X ");
    len = push_u64(buf, len, stats.win_w as u64);
    len = push_str(buf, len, "X");
    len = push_u64(buf, len, stats.win_h as u64);
    len
}

fn draw_text(x: f32, y: f32, text: &[u8]) {
    let mut i: usize = 0;
    while i < text.len() {
        let rows = glyph_rows(text[i]);
        let cx = x + (i as f32) * CHAR_W;
        let mut r: usize = 0;
        while r < 5 {
            let mut c: usize = 0;
            while c < 3 {
                if rows[r] & (0b100 >> c) != 0 {
                    let _ = crate::gamepkg::draw_rect(
                        cx + (c as f32) * PIXEL,
                        y + (r as f32) * PIXEL,
                        PIXEL,
                        PIXEL,
                        TEXT_RGBA,
                    );
                }
                c = c + 1;
            }
            r = r + 1;
        }
        i = i + 1;
    }
}

pub fn draw_overlay(stats: &OverlayStats) {
    let _ = crate::gamepkg::draw_rect(PANEL_X, PANEL_Y, PANEL_W, PANEL_H, PANEL_RGBA);
    let mut line = [0u8; 64];
    let len = build_line1(stats, &mut line);
    draw_text(TEXT_X, TEXT_Y, &line[..len]);
    let mut line = [0u8; 64];
    let len = build_line2(stats, &mut line);
    draw_text(TEXT_X, TEXT_Y + LINE_H, &line[..len]);
    let mut line = [0u8; 64];
    let len = build_line3(stats, &mut line);
    draw_text(TEXT_X, TEXT_Y + 2.0 * LINE_H, &line[..len]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_stats() -> OverlayStats {
        OverlayStats {
            frame_ms_tenths: 123,
            fps: 60,
            tic: 42,
            frame: 7,
            scale: 2,
            win_w: 640,
            win_h: 480,
        }
    }

    #[test]
    fn line_builders_produce_expected_bytes() {
        let stats = sample_stats();
        let mut buf = [0u8; 64];
        let len = build_line1(&stats, &mut buf);
        assert_eq!(&buf[..len], b"12.3MS 60FPS");
        let mut buf = [0u8; 64];
        let len = build_line2(&stats, &mut buf);
        assert_eq!(&buf[..len], b"TIC 42");
        let mut buf = [0u8; 64];
        let len = build_line3(&stats, &mut buf);
        assert_eq!(&buf[..len], b"F 7 2X 640X480");
    }

    #[test]
    fn line_builders_handle_zero_values() {
        let stats = OverlayStats {
            frame_ms_tenths: 0,
            fps: 0,
            tic: 0,
            frame: 0,
            scale: 2,
            win_w: 640,
            win_h: 480,
        };
        let mut buf = [0u8; 64];
        let len = build_line1(&stats, &mut buf);
        assert_eq!(&buf[..len], b"0.0MS 0FPS");
        let mut buf = [0u8; 64];
        let len = build_line2(&stats, &mut buf);
        assert_eq!(&buf[..len], b"TIC 0");
        let mut buf = [0u8; 64];
        let len = build_line3(&stats, &mut buf);
        assert_eq!(&buf[..len], b"F 0 2X 640X480");
    }

    #[test]
    fn push_helpers_append_in_order() {
        let mut buf = [0u8; 64];
        let mut len: usize = 0;
        len = push_str(&mut buf, len, "AB");
        len = push_u64(&mut buf, len, 123);
        len = push_str(&mut buf, len, "C");
        assert_eq!(&buf[..len], b"AB123C");
        let mut buf = [0u8; 64];
        let len = push_u64(&mut buf, 0, 0);
        assert_eq!(&buf[..len], b"0");
    }

    #[test]
    fn draw_overlay_does_not_panic() {
        // The dev shim's draw_rect is a stub returning true; the
        // check here is that building the lines and issuing the
        // rects runs to completion.
        draw_overlay(&sample_stats());
        let big = OverlayStats {
            frame_ms_tenths: 9999,
            fps: 9999,
            tic: u32::MAX,
            frame: u64::MAX,
            scale: 4,
            win_w: 1920,
            win_h: 1080,
        };
        draw_overlay(&big);
    }

    #[test]
    fn glyph_rows_cover_overlay_characters() {
        // Every character the three lines can emit must have a
        // non-blank glyph (space is blank by design).
        let chars: [u8; 24] = [
            b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'M', b'S', b'F',
            b'P', b'T', b'I', b'C', b'X', b'.', b'/', b'-', b'%', b':', b'A',
        ];
        let mut i: usize = 0;
        while i < chars.len() {
            let rows = glyph_rows(chars[i]);
            let mut lit = false;
            let mut r: usize = 0;
            while r < 5 {
                if rows[r] != 0 {
                    lit = true;
                }
                r = r + 1;
            }
            assert!(lit);
            i = i + 1;
        }
    }
}
