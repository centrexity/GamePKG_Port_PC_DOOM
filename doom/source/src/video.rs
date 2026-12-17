// Scalable paletted framebuffer (v_video.c, i_video.c).
//
// The engine draws 8-bit palette indices into `frame` at 1x..4x internal
// resolution (320x200 up to 1280x800). `to_rgba_slice` converts the paletted
// framebuffer through PLAYPAL and optional GAMMATABLE[gamma] to RGBA8 using
// GamePKG's compile-time SIMD helpers.

use crate::tables::GAMMATABLE;
use crate::wad::Wad;

pub const SCREEN_W: usize = 320;
pub const SCREEN_H: usize = 200;
pub const SCREEN_SIZE: usize = SCREEN_W * SCREEN_H;
pub const MAX_SCALE: usize = 4;
pub const MAX_INTERNAL_W: usize = SCREEN_W * MAX_SCALE;
pub const MAX_INTERNAL_H: usize = SCREEN_H * MAX_SCALE;

// One palette: 256 entries of 3 bytes (R, G, B).
pub const PALETTE_BYTES: usize = 256 * 3;

pub struct Video {
    pub frame: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub scale: usize,
    pub gamma: u8,
    pub palette: [u8; 256 * 3],
    // The whole PLAYPAL lump (14 palettes of 768 bytes),
    // kept so set_palette can switch palettes (status-bar
    // damage / bonus / radiation shifts). Empty when the
    // lump was missing or short.
    pub playpal: Vec<u8>,
    pub colormap: Vec<u8>,
}

pub(crate) fn lump_data<'a>(wad: &'a Wad, name: &str) -> Option<&'a [u8]> {
    let mut want = [0u8; 8];
    let bytes = name.as_bytes();
    let mut i: usize = 0;
    while i < bytes.len() && i < 8 {
        want[i] = bytes[i];
        i = i + 1;
    }
    let mut l: usize = 0;
    while l < wad.lumps.len() {
        if wad.lumps[l].name == want {
            let pos = wad.lumps[l].position as usize;
            let size = wad.lumps[l].size as usize;
            if pos > wad.data.len() || size > wad.data.len() - pos {
                return None;
            }
            return Some(&wad.data[pos..pos + size]);
        }
        l = l + 1;
    }
    None
}

impl Video {
    pub fn new() -> Video {
        let mut frame: Vec<u8> = Vec::new();
        frame.resize(SCREEN_SIZE, 0u8);
        Video {
            frame: frame,
            width: SCREEN_W,
            height: SCREEN_H,
            scale: 1,
            gamma: 0,
            palette: [0u8; 256 * 3],
            playpal: Vec::new(),
            colormap: Vec::new(),
        }
    }

    pub fn resize(&mut self, scale: usize) {
        let s = if scale < 1 {
            1
        } else if scale > MAX_SCALE {
            MAX_SCALE
        } else {
            scale
        };
        let w = SCREEN_W * s;
        let h = SCREEN_H * s;
        let total = w * h;
        self.scale = s;
        self.width = w;
        self.height = h;
        self.frame.clear();
        self.frame.resize(total, 0u8);
    }

    pub fn set_gamma(&mut self, gamma: u8) {
        self.gamma = if gamma > 4 { 4 } else { gamma };
    }

    // Write one virtual 320x200 pixel, expanding to a scale x scale block when
    // scale > 1. At scale == 1 this is a single byte write identical to vanilla.
    pub fn put_virtual_pixel(&mut self, vx: i32, vy: i32, color: u8) {
        if vx < 0 || vx >= (SCREEN_W as i32) || vy < 0 || vy >= (SCREEN_H as i32) {
            return;
        }
        let s = self.scale;
        if s == 1 {
            let idx = (vy as usize) * SCREEN_W + (vx as usize);
            if idx < self.frame.len() {
                self.frame[idx] = color;
            }
            return;
        }
        let bx = (vx as usize) * s;
        let by = (vy as usize) * s;
        let stride = self.width;
        let mut dy: usize = 0;
        while dy < s {
            let row = (by + dy) * stride + bx;
            let mut dx: usize = 0;
            while dx < s {
                if row + dx < self.frame.len() {
                    self.frame[row + dx] = color;
                }
                dx = dx + 1;
            }
            dy = dy + 1;
        }
    }

    pub fn load_palette(&mut self, wad: &Wad) -> bool {
        match lump_data(wad, "PLAYPAL") {
            Some(data) if data.len() >= PALETTE_BYTES => {
                let mut i: usize = 0;
                while i < PALETTE_BYTES {
                    self.palette[i] = data[i];
                    i = i + 1;
                }
                self.playpal.clear();
                let mut j: usize = 0;
                while j < data.len() {
                    self.playpal.push(data[j]);
                    j = j + 1;
                }
                true
            }
            _ => false,
        }
    }

    pub fn set_palette(&mut self, index: i32) {
        if index < 0 || index >= 14 {
            return;
        }
        let base = (index as usize) * PALETTE_BYTES;
        if self.playpal.len() < base + PALETTE_BYTES {
            return;
        }
        let mut i: usize = 0;
        while i < PALETTE_BYTES {
            self.palette[i] = self.playpal[base + i];
            i = i + 1;
        }
    }

    pub fn load_colormap(&mut self, wad: &Wad) -> bool {
        match lump_data(wad, "COLORMAP") {
            Some(data) => {
                self.colormap.clear();
                let mut i: usize = 0;
                while i < data.len() {
                    self.colormap.push(data[i]);
                    i = i + 1;
                }
                true
            }
            None => false,
        }
    }

    pub fn clear(&mut self, color: u8) {
        self.frame.fill(color);
    }

    pub fn to_rgba(&self, out: &mut [u8; SCREEN_SIZE * 4]) {
        self.to_rgba_slice(out);
    }

    // Build the 256-entry packed RGBA8 LUT for the current palette and gamma
    // level using GamePKG's 8-wide SIMD helpers (AVX2/SSE2/NEON/generic), then
    // stream 8 pixels (32 bytes) per iteration into `out` with zero inner
    // bounds checks.
    pub fn to_rgba_slice(&self, out: &mut [u8]) {
        let count = self.width * self.height;
        if out.len() < count * 4 || self.frame.len() < count {
            return;
        }
        let mut lut_rgba = [0u32; 256];
        let g = if self.gamma > 4 { 4usize } else { self.gamma as usize };
        let alpha_v = [0xff00_0000u32; 8];
        let mut p: usize = 0;
        if g == 0 {
            while p < 256 {
                let r_v = [
                    self.palette[p * 3] as u32,
                    self.palette[(p + 1) * 3] as u32,
                    self.palette[(p + 2) * 3] as u32,
                    self.palette[(p + 3) * 3] as u32,
                    self.palette[(p + 4) * 3] as u32,
                    self.palette[(p + 5) * 3] as u32,
                    self.palette[(p + 6) * 3] as u32,
                    self.palette[(p + 7) * 3] as u32,
                ];
                let g_v = [
                    self.palette[p * 3 + 1] as u32,
                    self.palette[(p + 1) * 3 + 1] as u32,
                    self.palette[(p + 2) * 3 + 1] as u32,
                    self.palette[(p + 3) * 3 + 1] as u32,
                    self.palette[(p + 4) * 3 + 1] as u32,
                    self.palette[(p + 5) * 3 + 1] as u32,
                    self.palette[(p + 6) * 3 + 1] as u32,
                    self.palette[(p + 7) * 3 + 1] as u32,
                ];
                let b_v = [
                    self.palette[p * 3 + 2] as u32,
                    self.palette[(p + 1) * 3 + 2] as u32,
                    self.palette[(p + 2) * 3 + 2] as u32,
                    self.palette[(p + 3) * 3 + 2] as u32,
                    self.palette[(p + 4) * 3 + 2] as u32,
                    self.palette[(p + 5) * 3 + 2] as u32,
                    self.palette[(p + 6) * 3 + 2] as u32,
                    self.palette[(p + 7) * 3 + 2] as u32,
                ];
                let g_sh = crate::gamepkg::simd_u32x8_shl(g_v, 8);
                let b_sh = crate::gamepkg::simd_u32x8_shl(b_v, 16);
                let rg = crate::gamepkg::simd_u32x8_add(r_v, g_sh);
                let ba = crate::gamepkg::simd_u32x8_add(b_sh, alpha_v);
                let packed = crate::gamepkg::simd_u32x8_add(rg, ba);
                lut_rgba[p..p + 8].copy_from_slice(&packed);
                p = p + 8;
            }
        } else {
            let gt = &GAMMATABLE[g];
            while p < 256 {
                let r_v = [
                    gt[self.palette[p * 3] as usize] as u32,
                    gt[self.palette[(p + 1) * 3] as usize] as u32,
                    gt[self.palette[(p + 2) * 3] as usize] as u32,
                    gt[self.palette[(p + 3) * 3] as usize] as u32,
                    gt[self.palette[(p + 4) * 3] as usize] as u32,
                    gt[self.palette[(p + 5) * 3] as usize] as u32,
                    gt[self.palette[(p + 6) * 3] as usize] as u32,
                    gt[self.palette[(p + 7) * 3] as usize] as u32,
                ];
                let g_v = [
                    gt[self.palette[p * 3 + 1] as usize] as u32,
                    gt[self.palette[(p + 1) * 3 + 1] as usize] as u32,
                    gt[self.palette[(p + 2) * 3 + 1] as usize] as u32,
                    gt[self.palette[(p + 3) * 3 + 1] as usize] as u32,
                    gt[self.palette[(p + 4) * 3 + 1] as usize] as u32,
                    gt[self.palette[(p + 5) * 3 + 1] as usize] as u32,
                    gt[self.palette[(p + 6) * 3 + 1] as usize] as u32,
                    gt[self.palette[(p + 7) * 3 + 1] as usize] as u32,
                ];
                let b_v = [
                    gt[self.palette[p * 3 + 2] as usize] as u32,
                    gt[self.palette[(p + 1) * 3 + 2] as usize] as u32,
                    gt[self.palette[(p + 2) * 3 + 2] as usize] as u32,
                    gt[self.palette[(p + 3) * 3 + 2] as usize] as u32,
                    gt[self.palette[(p + 4) * 3 + 2] as usize] as u32,
                    gt[self.palette[(p + 5) * 3 + 2] as usize] as u32,
                    gt[self.palette[(p + 6) * 3 + 2] as usize] as u32,
                    gt[self.palette[(p + 7) * 3 + 2] as usize] as u32,
                ];
                let g_sh = crate::gamepkg::simd_u32x8_shl(g_v, 8);
                let b_sh = crate::gamepkg::simd_u32x8_shl(b_v, 16);
                let rg = crate::gamepkg::simd_u32x8_add(r_v, g_sh);
                let ba = crate::gamepkg::simd_u32x8_add(b_sh, alpha_v);
                let packed = crate::gamepkg::simd_u32x8_add(rg, ba);
                lut_rgba[p..p + 8].copy_from_slice(&packed);
                p = p + 8;
            }
        }
        let frame = &self.frame[..count];
        let out_slice = &mut out[..count * 4];
        let mut i: usize = 0;
        while i + 8 <= count {
            let s = &frame[i..i + 8];
            let d = &mut out_slice[i * 4..i * 4 + 32];
            d[0..4].copy_from_slice(&u32::to_le_bytes(lut_rgba[s[0] as usize]));
            d[4..8].copy_from_slice(&u32::to_le_bytes(lut_rgba[s[1] as usize]));
            d[8..12].copy_from_slice(&u32::to_le_bytes(lut_rgba[s[2] as usize]));
            d[12..16].copy_from_slice(&u32::to_le_bytes(lut_rgba[s[3] as usize]));
            d[16..20].copy_from_slice(&u32::to_le_bytes(lut_rgba[s[4] as usize]));
            d[20..24].copy_from_slice(&u32::to_le_bytes(lut_rgba[s[5] as usize]));
            d[24..28].copy_from_slice(&u32::to_le_bytes(lut_rgba[s[6] as usize]));
            d[28..32].copy_from_slice(&u32::to_le_bytes(lut_rgba[s[7] as usize]));
            i = i + 8;
        }
        while i < count {
            let dst = i * 4;
            out_slice[dst..dst + 4].copy_from_slice(&u32::to_le_bytes(lut_rgba[frame[i] as usize]));
            i = i + 1;
        }
    }
}
