// 320x200 paletted framebuffer (v_video.c, i_video.c).
//
// The engine draws 8-bit palette indices into `frame`; `to_rgba`
// converts them through PLAYPAL palette 0 for presentation.
// PLAYPAL holds 14 palettes of 768 bytes (256*3); only palette 0
// is loaded here. COLORMAP is the 256x34 light-level table the
// renderer indexes later; it is loaded whole.

use crate::wad::Wad;

#[cfg(test)]
use crate::wad::WadLump;

pub const SCREEN_W: usize = 320;
pub const SCREEN_H: usize = 200;
pub const SCREEN_SIZE: usize = SCREEN_W * SCREEN_H;

// One palette: 256 entries of 3 bytes (R, G, B).
pub const PALETTE_BYTES: usize = 256 * 3;

pub struct Video {
    pub frame: [u8; SCREEN_SIZE],
    pub palette: [u8; 256 * 3],
    // The whole PLAYPAL lump (14 palettes of 768 bytes),
    // kept so set_palette can switch palettes (status-bar
    // damage / bonus / radiation shifts). Empty when the
    // lump was missing or short.
    pub playpal: Vec<u8>,
    pub colormap: Vec<u8>,
}

// Find a lump's bytes by name, reading the WAD directory fields
// directly (the Wad struct's `data` / `lumps` are the source of
// truth; `find_str` / `data` are accessors over the same fields).
// Returns None when the lump is missing or its range runs past
// the end of the WAD image. Reading the fields directly keeps
// this usable against a hand-built Wad in tests while the
// sibling's Wad::open is still a stub.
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
        Video {
            frame: [0u8; SCREEN_SIZE],
            palette: [0u8; 256 * 3],
            playpal: Vec::new(),
            colormap: Vec::new(),
        }
    }

    // Read PLAYPAL palette 0 (the first 768 bytes of the lump)
    // into self.palette, and keep the whole lump in playpal
    // for set_palette. False when the lump is missing or
    // short; the palette is left untouched in that case.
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

    // I_SetPalette: select PLAYPAL palette `index` (0..13).
    // A no-op when the lump was never loaded or the index
    // is out of range.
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

    // Read the whole COLORMAP lump into self.colormap. False when
    // the lump is missing; the colormap is left untouched then.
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
        let mut i: usize = 0;
        while i < SCREEN_SIZE {
            self.frame[i] = color;
            i = i + 1;
        }
    }

    pub fn to_rgba(&self, out: &mut [u8; SCREEN_SIZE * 4]) {
        let mut i: usize = 0;
        while i < SCREEN_SIZE {
            let idx = self.frame[i] as usize;
            out[i * 4] = self.palette[idx * 3];
            out[i * 4 + 1] = self.palette[idx * 3 + 1];
            out[i * 4 + 2] = self.palette[idx * 3 + 2];
            out[i * 4 + 3] = 255;
            i = i + 1;
        }
    }
}

// ---- test-only WAD parsing -------------------------------------------
// Tests read the real WAD from disk (dev-only) and build a Wad
// from its directory, so they do not depend on Wad::open.

#[cfg(test)]
pub(crate) fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    (bytes[off] as u32)
        | ((bytes[off + 1] as u32) << 8)
        | ((bytes[off + 2] as u32) << 16)
        | ((bytes[off + 3] as u32) << 24)
}

#[cfg(test)]
pub(crate) const TEST_WAD_PATH: &str =
    "/home/hatch/workspace/gamepkg-ports-staging/doom/DOOM.WAD";

#[cfg(test)]
pub(crate) fn read_test_wad() -> Option<Vec<u8>> {
    std::fs::read(TEST_WAD_PATH).ok()
}

#[cfg(test)]
pub(crate) fn test_wad_from_bytes(bytes: Vec<u8>) -> Wad {
    let mut lumps: Vec<WadLump> = Vec::new();
    if bytes.len() >= 12 {
        let count = read_u32_le(&bytes, 4) as usize;
        let dir_off = read_u32_le(&bytes, 8) as usize;
        let mut i: usize = 0;
        while i < count {
            let e = dir_off + 16 * i;
            if e + 16 > bytes.len() {
                break;
            }
            let mut name = [0u8; 8];
            let mut k: usize = 0;
            while k < 8 {
                name[k] = bytes[e + 8 + k];
                k = k + 1;
            }
            lumps.push(WadLump {
                name: name,
                position: read_u32_le(&bytes, e),
                size: read_u32_le(&bytes, e + 4),
            });
            i = i + 1;
        }
    }
    Wad {
        data: bytes,
        lumps: lumps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_palette_from_real_wad() {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => return,
        };
        let wad = test_wad_from_bytes(bytes);
        // PLAYPAL is 10752 bytes = 14 palettes of 768.
        let playpal = match lump_data(&wad, "PLAYPAL") {
            Some(d) => d,
            None => panic!("PLAYPAL lump missing"),
        };
        assert_eq!(playpal.len(), 10752);
        let mut video = Video::new();
        assert!(video.load_palette(&wad));
        // Palette 0 is the first 768 bytes: spot-check index 0,
        // a mid index and index 255 against the lump bytes.
        assert_eq!(video.palette[0], playpal[0]);
        assert_eq!(video.palette[1], playpal[1]);
        assert_eq!(video.palette[2], playpal[2]);
        assert_eq!(video.palette[3 * 128], playpal[3 * 128]);
        assert_eq!(video.palette[3 * 128 + 1], playpal[3 * 128 + 1]);
        assert_eq!(video.palette[3 * 128 + 2], playpal[3 * 128 + 2]);
        assert_eq!(video.palette[3 * 255], playpal[3 * 255]);
        assert_eq!(video.palette[3 * 255 + 1], playpal[3 * 255 + 1]);
        assert_eq!(video.palette[3 * 255 + 2], playpal[3 * 255 + 2]);
        // Palette 0 is not all black: index 0 is black, others vary.
        assert_eq!(video.palette[0], 0);
        assert_eq!(video.palette[1], 0);
        assert_eq!(video.palette[2], 0);
        let mut nonzero = false;
        let mut i: usize = 3;
        while i < PALETTE_BYTES {
            if video.palette[i] != 0 {
                nonzero = true;
            }
            i = i + 1;
        }
        assert!(nonzero);
    }

    #[test]
    fn load_colormap_from_real_wad() {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => return,
        };
        let wad = test_wad_from_bytes(bytes);
        let lump = match lump_data(&wad, "COLORMAP") {
            Some(d) => d,
            None => panic!("COLORMAP lump missing"),
        };
        assert_eq!(lump.len(), 8704);
        let mut video = Video::new();
        assert!(video.load_colormap(&wad));
        assert_eq!(video.colormap.len(), 8704);
        assert_eq!(video.colormap[0], lump[0]);
        assert_eq!(video.colormap[255], lump[255]);
        assert_eq!(video.colormap[8703], lump[8703]);
    }

    #[test]
    fn load_palette_missing_or_short_returns_false() {
        // Empty WAD: no lumps at all.
        let empty = Wad {
            data: Vec::new(),
            lumps: Vec::new(),
        };
        let mut video = Video::new();
        assert!(!video.load_palette(&empty));
        assert!(!video.load_colormap(&empty));
        assert_eq!(video.palette[0], 0);
        assert!(video.colormap.is_empty());
        // PLAYPAL present but short (100 bytes, not 768).
        let mut name = [0u8; 8];
        name[0] = b'P';
        name[1] = b'L';
        name[2] = b'A';
        name[3] = b'Y';
        name[4] = b'P';
        name[5] = b'A';
        name[6] = b'L';
        let mut data: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < 100 {
            data.push(7);
            i = i + 1;
        }
        let mut lumps: Vec<WadLump> = Vec::new();
        lumps.push(WadLump {
            name: name,
            position: 0,
            size: 100,
        });
        let short = Wad {
            data: data,
            lumps: lumps,
        };
        assert!(!video.load_palette(&short));
        assert_eq!(video.palette[0], 0);
    }

    #[test]
    fn to_rgba_maps_known_indices() {
        let mut video = Video::new();
        video.palette[0] = 10;
        video.palette[1] = 20;
        video.palette[2] = 30;
        video.palette[3] = 40;
        video.palette[4] = 50;
        video.palette[5] = 60;
        video.palette[3 * 255] = 70;
        video.palette[3 * 255 + 1] = 80;
        video.palette[3 * 255 + 2] = 90;
        video.frame[0] = 0;
        video.frame[1] = 1;
        video.frame[2] = 255;
        let mut out = [0u8; SCREEN_SIZE * 4];
        video.to_rgba(&mut out);
        assert_eq!(out[0], 10);
        assert_eq!(out[1], 20);
        assert_eq!(out[2], 30);
        assert_eq!(out[3], 255);
        assert_eq!(out[4], 40);
        assert_eq!(out[5], 50);
        assert_eq!(out[6], 60);
        assert_eq!(out[7], 255);
        assert_eq!(out[8], 70);
        assert_eq!(out[9], 80);
        assert_eq!(out[10], 90);
        assert_eq!(out[11], 255);
    }

    #[test]
    fn clear_fills_frame() {
        let mut video = Video::new();
        video.clear(0xab);
        let mut i: usize = 0;
        while i < SCREEN_SIZE {
            assert_eq!(video.frame[i], 0xab);
            i = i + 1;
        }
        video.clear(0);
        let mut i: usize = 0;
        while i < SCREEN_SIZE {
            assert_eq!(video.frame[i], 0);
            i = i + 1;
        }
    }
}
