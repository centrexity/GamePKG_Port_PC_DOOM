// Backtick stats overlay rendered into a compact RGBA8 image drawn
// on top of the game frame via `gamepkg::present`.
//
// Lines shown:
//   "<ms>.<tenths>MS <fps>FPS"
//   "TIC <tic> F <frame>"
//   "INT <iw>X<ih> <scale>X"
//   "WIN <win_w>X<win_h>"

pub struct OverlayStats {
    pub frame_ms_tenths: u32,
    pub fps: u32,
    pub tic: u32,
    pub frame: u64,
    pub scale: u32,
    pub internal_w: u32,
    pub internal_h: u32,
    pub win_w: u32,
    pub win_h: u32,
}

pub const OVERLAY_W: usize = 208;
pub const OVERLAY_H: usize = 60;
pub const OVERLAY_BYTES: usize = OVERLAY_W * OVERLAY_H * 4;

const TEXT_X: usize = 6;
const TEXT_Y: usize = 6;
const CHAR_W: usize = 8;
const LINE_H: usize = 13;
const PIXEL: usize = 2;

// 3x5 glyphs, one byte per row, low 3 bits left to right.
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

pub fn push_u64(buf: &mut [u8; 64], mut len: usize, mut value: u64) -> usize {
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

pub fn push_str(buf: &mut [u8; 64], mut len: usize, text: &str) -> usize {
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
pub fn build_line1(stats: &OverlayStats, buf: &mut [u8; 64]) -> usize {
    let mut len: usize = 0;
    len = push_u64(buf, len, (stats.frame_ms_tenths / 10) as u64);
    len = push_str(buf, len, ".");
    len = push_u64(buf, len, (stats.frame_ms_tenths % 10) as u64);
    len = push_str(buf, len, "MS ");
    len = push_u64(buf, len, stats.fps as u64);
    len = push_str(buf, len, "FPS");
    len
}

// Line 2: "TIC <tic> F <frame>"
pub fn build_line2(stats: &OverlayStats, buf: &mut [u8; 64]) -> usize {
    let mut len: usize = 0;
    len = push_str(buf, len, "TIC ");
    len = push_u64(buf, len, stats.tic as u64);
    len = push_str(buf, len, " F ");
    len = push_u64(buf, len, stats.frame);
    len
}

// Line 3: "INT <iw>X<ih> <scale>X"
pub fn build_line3(stats: &OverlayStats, buf: &mut [u8; 64]) -> usize {
    let mut len: usize = 0;
    len = push_str(buf, len, "INT ");
    len = push_u64(buf, len, stats.internal_w as u64);
    len = push_str(buf, len, "X");
    len = push_u64(buf, len, stats.internal_h as u64);
    len = push_str(buf, len, " ");
    len = push_u64(buf, len, stats.scale as u64);
    len = push_str(buf, len, "X");
    len
}

// Line 4: "WIN <win_w>X<win_h>"
pub fn build_line4(stats: &OverlayStats, buf: &mut [u8; 64]) -> usize {
    let mut len: usize = 0;
    len = push_str(buf, len, "WIN ");
    len = push_u64(buf, len, stats.win_w as u64);
    len = push_str(buf, len, "X");
    len = push_u64(buf, len, stats.win_h as u64);
    len
}

fn fill_pixel(rgba: &mut [u8], x: usize, y: usize, r: u8, g: u8, b: u8, a: u8) {
    if x >= OVERLAY_W || y >= OVERLAY_H {
        return;
    }
    let off = (y * OVERLAY_W + x) * 4;
    if off + 3 < rgba.len() {
        rgba[off] = r;
        rgba[off + 1] = g;
        rgba[off + 2] = b;
        rgba[off + 3] = a;
    }
}

fn draw_text_rgba(rgba: &mut [u8], x: usize, y: usize, text: &[u8]) {
    let mut i: usize = 0;
    while i < text.len() {
        let rows = glyph_rows(text[i]);
        let cx = x + i * CHAR_W;
        let mut r: usize = 0;
        while r < 5 {
            let mut c: usize = 0;
            while c < 3 {
                if rows[r] & (0b100 >> c) != 0 {
                    let px = cx + c * PIXEL;
                    let py = y + r * PIXEL;
                    let mut dy: usize = 0;
                    while dy < PIXEL {
                        let mut dx: usize = 0;
                        while dx < PIXEL {
                            fill_pixel(rgba, px + dx, py + dy, 0, 255, 80, 255);
                            dx = dx + 1;
                        }
                        dy = dy + 1;
                    }
                }
                c = c + 1;
            }
            r = r + 1;
        }
        i = i + 1;
    }
}

// Render the stats overlay into an OVERLAY_W x OVERLAY_H RGBA8 buffer.
pub fn render_overlay_rgba(stats: &OverlayStats, rgba: &mut [u8]) {
    if rgba.len() < OVERLAY_BYTES {
        return;
    }
    // Semi-transparent dark backdrop with 1px green border.
    let mut y: usize = 0;
    while y < OVERLAY_H {
        let mut x: usize = 0;
        while x < OVERLAY_W {
            let border = x == 0 || y == 0 || x + 1 == OVERLAY_W || y + 1 == OVERLAY_H;
            if border {
                fill_pixel(rgba, x, y, 0, 160, 48, 220);
            } else {
                fill_pixel(rgba, x, y, 8, 12, 8, 210);
            }
            x = x + 1;
        }
        y = y + 1;
    }
    let mut line = [0u8; 64];
    let len = build_line1(stats, &mut line);
    draw_text_rgba(rgba, TEXT_X, TEXT_Y, &line[..len]);
    let mut line = [0u8; 64];
    let len = build_line2(stats, &mut line);
    draw_text_rgba(rgba, TEXT_X, TEXT_Y + LINE_H, &line[..len]);
    let mut line = [0u8; 64];
    let len = build_line3(stats, &mut line);
    draw_text_rgba(rgba, TEXT_X, TEXT_Y + 2 * LINE_H, &line[..len]);
    let mut line = [0u8; 64];
    let len = build_line4(stats, &mut line);
    draw_text_rgba(rgba, TEXT_X, TEXT_Y + 3 * LINE_H, &line[..len]);
}
