// i_endoom.c — the ENDOOM text-mode end screen, shown on
// quit.
//
// The ENDOOM lump is 4000 bytes: 80x25 cells of (char,
// attribute). Vanilla writes it to the text-mode screen;
// the guest rasterises it into the 320x200 framebuffer as
// 4x8 cells (80*4=320, 25*8=200). Printable ASCII is drawn
// from the HU font (STCFN), subsampled 2x horizontally to
// fit the 4-pixel cell; the two CP437 glyphs the lump
// actually uses are drawn geometrically (0xC4 ─, 0xDF ▀).
// Colours come from the VGA 16-colour palette, mapped to
// the nearest PLAYPAL palette-0 entry at draw time.
// The registered DOOM.WAD's ENDOOM uses only fg {0,4,7,11,
// 14,15} and bg {0,1,4}, no blink.

use crate::doom::Doom;
use crate::hu_stuff;

pub const ENDOOM_COLS: usize = 80;
pub const ENDOOM_ROWS: usize = 25;
pub const ENDOOM_CELL_W: i32 = 4;
pub const ENDOOM_CELL_H: i32 = 8;

// The VGA text-mode palette (i_endoom.c colours).
pub const VGA_COLORS: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (0, 0, 170),
    (0, 170, 0),
    (0, 170, 170),
    (170, 0, 0),
    (170, 0, 170),
    (170, 85, 0),
    (170, 170, 170),
    (85, 85, 85),
    (85, 85, 255),
    (85, 255, 85),
    (85, 255, 255),
    (255, 85, 85),
    (255, 85, 255),
    (255, 255, 85),
    (255, 255, 255),
];

fn read_u16(patch: &[u8], off: usize) -> Option<u16> {
    if off + 2 > patch.len() {
        return None;
    }
    Some((patch[off] as u16) | ((patch[off + 1] as u16) << 8))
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

fn read_i16(patch: &[u8], off: usize) -> Option<i16> {
    read_u16(patch, off).map(|v| v as i16)
}

impl Doom {
    // The nearest PLAYPAL palette-0 entry to an RGB
    // colour (squared distance). Falls back to the loaded
    // palette when the lump was never kept.
    fn endoom_nearest(&self, r: u8, g: u8, b: u8) -> u8 {
        let pal: &[u8] = if self.video.playpal.len() >= 768 {
            &self.video.playpal[0..768]
        } else {
            &self.video.palette
        };
        let mut best: usize = 0;
        let mut best_d: i32 = i32::MAX;
        let mut i: usize = 0;
        while i < 256 {
            let dr = pal[i * 3] as i32 - r as i32;
            let dg = pal[i * 3 + 1] as i32 - g as i32;
            let db = pal[i * 3 + 2] as i32 - b as i32;
            let d = dr * dr + dg * dg + db * db;
            if d < best_d {
                best_d = d;
                best = i;
            }
            i = i + 1;
        }
        best as u8
    }

    // Draw one HU glyph into a 4x8 cell at (cell_x,
    // cell_y), in colour `fg`: the glyph's source columns
    // are subsampled 2x (columns 0,2,4,6...), so a 7-9px
    // glyph fits the 4px cell. Only non-zero patch pixels
    // are drawn (the cell background was filled first).
    fn endoom_draw_glyph(&mut self, ch: u8, cell_x: i32, cell_y: i32, fg: u8) {
        let up = if ch >= b'a' && ch <= b'z' { ch - 32 } else { ch };
        let patch = match hu_stuff::font_patch(&self.wad, up) {
            Some(p) => p,
            None => return,
        };
        let width = match read_u16(patch, 0) {
            Some(w) => w as usize,
            None => return,
        };
        let lo = match read_i16(patch, 4) {
            Some(v) => v as i32,
            None => 0,
        };
        let to = match read_i16(patch, 6) {
            Some(v) => v as i32,
            None => 0,
        };
        if patch.len() < 8 + 4 * width {
            return;
        }
        let mut src_col: usize = 0;
        while src_col < width {
            let dst_x = cell_x + (src_col as i32 - lo) / 2;
            if dst_x >= cell_x && dst_x < cell_x + ENDOOM_CELL_W {
                let off = match read_u32(patch, 8 + 4 * src_col) {
                    Some(o) => o as usize,
                    None => {
                        src_col = src_col + 2;
                        continue;
                    }
                };
                if off < patch.len() {
                    let mut pos = off;
                    loop {
                        if pos >= patch.len() {
                            break;
                        }
                        let topdelta = patch[pos];
                        if topdelta == 0xff {
                            break;
                        }
                        if pos + 2 >= patch.len() {
                            break;
                        }
                        let length = patch[pos + 1] as usize;
                        let mut k: usize = 0;
                        while k < length {
                            if pos + 3 + k >= patch.len() {
                                break;
                            }
                            if patch[pos + 3 + k] != 0 {
                                let dy = cell_y - to + topdelta as i32 + k as i32;
                                if dy >= 0 && dy < 200 && dst_x >= 0 && dst_x < 320 {
                                    self.video.frame
                                        [(dy as usize) * 320 + (dst_x as usize)] = fg;
                                }
                            }
                            k = k + 1;
                        }
                        pos = pos + 4 + length;
                    }
                }
            }
            src_col = src_col + 2;
        }
    }

    // I_Endoom: render the ENDOOM lump into the
    // framebuffer. Idempotent (endoom_shown guards the
    // call sites, and a missing/short lump draws nothing).
    pub fn endoom_drawer(&mut self) {
        self.endoom_shown = true;
        let idx = match self.wad.find_str("ENDOOM") {
            Some(i) => i,
            None => return,
        };
        let lump = self.wad.data(idx);
        if lump.len() < 4000 {
            return;
        }
        // Copy the 4000-byte lump out of the WAD first: the
        // glyph drawer below borrows self mutably.
        let lump: Vec<u8> = lump[0..4000].to_vec();
        // Map the VGA colours to PLAYPAL indices once.
        let mut vga_idx = [0u8; 16];
        let mut c: usize = 0;
        while c < 16 {
            let (r, g, b) = VGA_COLORS[c];
            vga_idx[c] = self.endoom_nearest(r, g, b);
            c = c + 1;
        }
        let mut row: usize = 0;
        while row < ENDOOM_ROWS {
            let mut col: usize = 0;
            while col < ENDOOM_COLS {
                let base = (row * ENDOOM_COLS + col) * 2;
                let ch = lump[base];
                let at = lump[base + 1];
                let fg = vga_idx[(at & 0x0f) as usize];
                let bg = vga_idx[((at >> 4) & 0x07) as usize];
                let cell_x = (col as i32) * ENDOOM_CELL_W;
                let cell_y = (row as i32) * ENDOOM_CELL_H;
                // Fill the cell with the background colour.
                let mut yy: i32 = 0;
                while yy < ENDOOM_CELL_H {
                    let mut xx: i32 = 0;
                    while xx < ENDOOM_CELL_W {
                        self.video.frame
                            [((cell_y + yy) as usize) * 320 + ((cell_x + xx) as usize)] = bg;
                        xx = xx + 1;
                    }
                    yy = yy + 1;
                }
                match ch {
                    0x20 => (),
                    // ─ : a horizontal rule through the
                    // middle of the cell.
                    0xc4 => {
                        let mut xx: i32 = 0;
                        while xx < ENDOOM_CELL_W {
                            self.video.frame[((cell_y + 3) as usize) * 320
                                + ((cell_x + xx) as usize)] = fg;
                            xx = xx + 1;
                        }
                    }
                    // ▀ : the upper half block.
                    0xdf => {
                        let mut yy: i32 = 0;
                        while yy < 4 {
                            let mut xx: i32 = 0;
                            while xx < ENDOOM_CELL_W {
                                self.video.frame[((cell_y + yy) as usize) * 320
                                    + ((cell_x + xx) as usize)] = fg;
                                xx = xx + 1;
                            }
                            yy = yy + 1;
                        }
                    }
                    // ▄ : the lower half block (not in this
                    // lump, handled for completeness).
                    0xdc => {
                        let mut yy: i32 = 4;
                        while yy < 8 {
                            let mut xx: i32 = 0;
                            while xx < ENDOOM_CELL_W {
                                self.video.frame[((cell_y + yy) as usize) * 320
                                    + ((cell_x + xx) as usize)] = fg;
                                xx = xx + 1;
                            }
                            yy = yy + 1;
                        }
                    }
                    // █ : the full block.
                    0xdb => {
                        let mut yy: i32 = 0;
                        while yy < 8 {
                            let mut xx: i32 = 0;
                            while xx < ENDOOM_CELL_W {
                                self.video.frame[((cell_y + yy) as usize) * 320
                                    + ((cell_x + xx) as usize)] = fg;
                                xx = xx + 1;
                            }
                            yy = yy + 1;
                        }
                    }
                    // │ : a vertical rule.
                    0xb3 => {
                        let mut yy: i32 = 0;
                        while yy < 8 {
                            self.video.frame[((cell_y + yy) as usize) * 320
                                + ((cell_x + 1) as usize)] = fg;
                            yy = yy + 1;
                        }
                    }
                    _ => {
                        if ch >= 0x21 && ch < 0x7f {
                            self.endoom_draw_glyph(ch, cell_x, cell_y, fg);
                        }
                    }
                }
                col = col + 1;
            }
            row = row + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::read_test_wad;
    use crate::video::test_wad_from_bytes;

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    #[test]
    fn endoom_renders_text_and_border() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.endoom_drawer();
        assert!(doom.endoom_shown);
        // The screen is no longer blank: the border rows
        // and the text drew pixels.
        let mut nz = 0usize;
        let mut i: usize = 0;
        while i < 320 * 200 {
            if doom.video.frame[i] != 0 {
                nz = nz + 1;
            }
            i = i + 1;
        }
        assert!(nz > 5000);
        // The top border (row 0) is a run of ▀ cells: the
        // upper half is the black foreground, the lower
        // half the red background — so check row 5, in the
        // lower half, for the red background across the
        // middle of the screen.
        let mut border = 0usize;
        let mut x: usize = 40;
        while x < 280 {
            if doom.video.frame[5 * 320 + x] != 0 {
                border = border + 1;
            }
            x = x + 1;
        }
        assert!(border > 100);
        // The "DOOM, a hellish 3-D game" line (row 1) drew
        // foreground pixels.
        let mut text = 0usize;
        let mut y: usize = 8;
        while y < 16 {
            let mut xx: usize = 0;
            while xx < 320 {
                if doom.video.frame[y * 320 + xx] != 0 {
                    text = text + 1;
                }
                xx = xx + 1;
            }
            y = y + 1;
        }
        assert!(text > 50);
    }

    #[test]
    fn vga_colours_map_to_distinct_palette_entries() {
        let doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Black maps to palette 0; white maps elsewhere.
        assert_eq!(doom.endoom_nearest(0, 0, 0), 0);
        assert_ne!(doom.endoom_nearest(255, 255, 255), 0);
        assert_ne!(
            doom.endoom_nearest(170, 0, 0),
            doom.endoom_nearest(0, 170, 0)
        );
    }
}
