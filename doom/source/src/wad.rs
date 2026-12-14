// WAD directory + lump access over an in-memory WAD image (w_wad.c/h).
//
// Format: 12-byte header ("IWAD" or "PWAD", u32 numlumps LE,
// u32 infotableofs LE); directory entries are 16 bytes (u32 filepos
// LE, u32 size LE, 8-byte name, NUL-padded, uppercase).

pub struct Wad {
    pub data: Vec<u8>,
    pub lumps: Vec<WadLump>,
}

pub struct WadLump {
    pub name: [u8; 8],
    pub position: u32,
    pub size: u32,
}

pub enum WadError {
    TooSmall,
    BadMagic,
    BadDirectory,
    BadLump,
    // The WAD opened, but it holds neither MAP01 nor E1M1, so
    // d_iwad cannot identify it as a DOOM IWAD.
    UnknownIwad,
}

// Manual Debug (no derives in the guest).
impl std::fmt::Debug for WadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            WadError::TooSmall => "TooSmall",
            WadError::BadMagic => "BadMagic",
            WadError::BadDirectory => "BadDirectory",
            WadError::BadLump => "BadLump",
            WadError::UnknownIwad => "UnknownIwad",
        };
        f.write_str(name)
    }
}

fn read_u32_le(data: &[u8], offset: usize) -> u32 {
    (data[offset] as u32)
        | ((data[offset + 1] as u32) << 8)
        | ((data[offset + 2] as u32) << 16)
        | ((data[offset + 3] as u32) << 24)
}

impl Wad {
    pub fn open(data: Vec<u8>) -> Result<Wad, WadError> {
        if data.len() < 12 {
            return Err(WadError::TooSmall);
        }
        if data[0] != b'I' && data[0] != b'P' {
            return Err(WadError::BadMagic);
        }
        if data[1] != b'W' || data[2] != b'A' || data[3] != b'D' {
            return Err(WadError::BadMagic);
        }
        let numlumps = read_u32_le(&data, 4) as usize;
        let infotableofs = read_u32_le(&data, 8) as usize;
        // The directory must lie wholly inside the file.
        let dir_bytes = match numlumps.checked_mul(16) {
            Some(n) => n,
            None => return Err(WadError::BadDirectory),
        };
        let dir_end = match infotableofs.checked_add(dir_bytes) {
            Some(n) => n,
            None => return Err(WadError::BadDirectory),
        };
        if infotableofs > data.len() || dir_end > data.len() {
            return Err(WadError::BadDirectory);
        }
        let mut lumps: Vec<WadLump> = Vec::new();
        let mut i: usize = 0;
        while i < numlumps {
            let entry = infotableofs + i * 16;
            let position = read_u32_le(&data, entry);
            let size = read_u32_le(&data, entry + 4);
            let mut name: [u8; 8] = [0u8; 8];
            let mut j: usize = 0;
            while j < 8 {
                name[j] = data[entry + 8 + j];
                j = j + 1;
            }
            // Every lump's [position, position+size) must be in the file.
            let end = (position as u64) + (size as u64);
            if end > (data.len() as u64) {
                return Err(WadError::BadLump);
            }
            lumps.push(WadLump {
                name: name,
                position: position,
                size: size,
            });
            i = i + 1;
        }
        Ok(Wad {
            data: data,
            lumps: lumps,
        })
    }

    pub fn lump_count(&self) -> usize {
        self.lumps.len()
    }

    pub fn lump(&self, index: usize) -> Option<&WadLump> {
        self.lumps.get(index)
    }

    // W_CheckNumForName: the query is uppercased before the
    // comparison (lump names in the WAD are uppercase, callers
    // pass lowercase names like "demo1").
    pub fn find(&self, name: &[u8; 8]) -> Option<usize> {
        let mut query: [u8; 8] = *name;
        let mut i: usize = 0;
        while i < 8 {
            if query[i] >= b'a' && query[i] <= b'z' {
                query[i] = query[i] - 32;
            }
            i = i + 1;
        }
        let mut i: usize = 0;
        while i < self.lumps.len() {
            if self.lumps[i].name == query {
                return Some(i);
            }
            i = i + 1;
        }
        None
    }

    pub fn find_str(&self, name: &str) -> Option<usize> {
        let mut padded: [u8; 8] = [0u8; 8];
        let bytes = name.as_bytes();
        let mut i: usize = 0;
        while i < 8 && i < bytes.len() {
            padded[i] = bytes[i];
            i = i + 1;
        }
        self.find(&padded)
    }

    pub fn data(&self, index: usize) -> &[u8] {
        let lump = match self.lumps.get(index) {
            Some(l) => l,
            None => return &[],
        };
        let start = lump.position as usize;
        let end = start + (lump.size as usize);
        if end > self.data.len() {
            return &[];
        }
        &self.data[start..end]
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_WAD: &str = "/home/hatch/workspace/gamepkg-ports-staging/doom/DOOM.WAD";

    fn load_test_wad() -> Wad {
        let bytes = std::fs::read(TEST_WAD).expect("test WAD missing");
        Wad::open(bytes).expect("test WAD should open")
    }

    #[test]
    fn opens_real_wad_with_2194_lumps() {
        let wad = load_test_wad();
        assert_eq!(wad.lump_count(), 2194);
        assert_eq!(wad.len(), 11159840);
    }

    #[test]
    fn known_lumps_found_with_wad_sizes() {
        let wad = load_test_wad();
        let title = wad.find_str("TITLEPIC").expect("TITLEPIC");
        assert_eq!(wad.lump(title).unwrap().size, 68168);
        assert_eq!(wad.data(title).len(), 68168);
        let pal = wad.find_str("PLAYPAL").expect("PLAYPAL");
        assert_eq!(wad.lump(pal).unwrap().size, 10752);
        let cmap = wad.find_str("COLORMAP").expect("COLORMAP");
        assert_eq!(wad.lump(cmap).unwrap().size, 8704);
        // E1M1 is a zero-size marker lump: found, but empty.
        let e1m1 = wad.find_str("E1M1").expect("E1M1");
        assert_eq!(wad.lump(e1m1).unwrap().size, 0);
        assert_eq!(wad.data(e1m1).len(), 0);
    }

    #[test]
    fn find_exact_8_byte_name() {
        let wad = load_test_wad();
        let name: [u8; 8] = [b'P', b'L', b'A', b'Y', b'P', b'A', b'L', 0];
        assert_eq!(wad.find(&name), wad.find_str("PLAYPAL"));
    }

    #[test]
    fn missing_name_returns_none() {
        let wad = load_test_wad();
        assert!(wad.find_str("NOPE1234").is_none());
        assert!(wad.find_str("NOTHERE").is_none());
        assert!(wad.lump(2194).is_none());
        assert_eq!(wad.data(2194).len(), 0);
    }

    #[test]
    fn truncated_and_bad_magic_rejected() {
        // Too small for a header.
        let r = Wad::open(vec![0u8; 11]);
        assert!(matches_error(&r, 0));
        // Bad magic.
        let mut bad = vec![0u8; 12];
        bad[0] = b'X';
        bad[1] = b'W';
        bad[2] = b'A';
        bad[3] = b'D';
        let r = Wad::open(bad);
        assert!(matches_error(&r, 1));
        // Directory past end of file.
        let mut bad_dir = vec![0u8; 12];
        bad_dir[0] = b'I';
        bad_dir[1] = b'W';
        bad_dir[2] = b'A';
        bad_dir[3] = b'D';
        bad_dir[4] = 1;
        bad_dir[8] = 100;
        let r = Wad::open(bad_dir);
        assert!(matches_error(&r, 2));
        // Lump out of range.
        let mut bad_lump = vec![0u8; 12 + 16];
        bad_lump[0] = b'I';
        bad_lump[1] = b'W';
        bad_lump[2] = b'A';
        bad_lump[3] = b'D';
        bad_lump[4] = 1;
        bad_lump[8] = 12;
        bad_lump[12] = 100;
        bad_lump[16] = 100;
        let r = Wad::open(bad_lump);
        assert!(matches_error(&r, 3));
    }

    // WadError has no Debug (no derives in the guest), so tests
    // classify errors by code: 0 TooSmall, 1 BadMagic,
    // 2 BadDirectory, 3 BadLump, 4 UnknownIwad.
    fn matches_error(r: &Result<Wad, WadError>, code: u32) -> bool {
        match r {
            Ok(_) => false,
            Err(e) => match e {
                WadError::TooSmall => code == 0,
                WadError::BadMagic => code == 1,
                WadError::BadDirectory => code == 2,
                WadError::BadLump => code == 3,
                WadError::UnknownIwad => code == 4,
            },
        }
    }
}
