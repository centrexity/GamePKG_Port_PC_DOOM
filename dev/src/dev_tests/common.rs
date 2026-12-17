use crate::wad::{Wad, WadLump};

pub fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    (bytes[off] as u32)
        | ((bytes[off + 1] as u32) << 8)
        | ((bytes[off + 2] as u32) << 16)
        | ((bytes[off + 3] as u32) << 24)
}

pub fn read_test_wad() -> Option<Vec<u8>> {
    if let Ok(path) = std::env::var("DOOM_WAD") {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    let candidates = [
        "DOOM.WAD",
        "../DOOM.WAD",
        "/home/hatch/workspace/gamepkg-ports-staging/doom/DOOM.WAD",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    None
}

pub fn test_wad_from_bytes(bytes: Vec<u8>) -> Wad {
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
                name,
                position: read_u32_le(&bytes, e),
                size: read_u32_le(&bytes, e + 4),
            });
            i = i + 1;
        }
    }
    Wad {
        data: bytes,
        lumps,
    }
}
