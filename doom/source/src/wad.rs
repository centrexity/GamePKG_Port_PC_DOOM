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
    TOOSMALL,
    BADMAGIC,
    BADDIRECTORY,
    BADLUMP,
    // The WAD opened, but it holds neither MAP01 nor E1M1, so
    // d_iwad cannot identify it as a DOOM IWAD.
    UNKNOWNIWAD,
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
            return Err(WadError::TOOSMALL);
        }
        if data[0] != b'I' && data[0] != b'P' {
            return Err(WadError::BADMAGIC);
        }
        if data[1] != b'W' || data[2] != b'A' || data[3] != b'D' {
            return Err(WadError::BADMAGIC);
        }
        let numlumps = read_u32_le(&data, 4) as usize;
        let infotableofs = read_u32_le(&data, 8) as usize;
        // The directory must lie wholly inside the file.
        let dir_bytes = match numlumps.checked_mul(16) {
            Some(n) => n,
            None => return Err(WadError::BADDIRECTORY),
        };
        let dir_end = match infotableofs.checked_add(dir_bytes) {
            Some(n) => n,
            None => return Err(WadError::BADDIRECTORY),
        };
        if infotableofs > data.len() || dir_end > data.len() {
            return Err(WadError::BADDIRECTORY);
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
                return Err(WadError::BADLUMP);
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

    pub fn get_lump(&self, index: usize) -> Option<&WadLump> {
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

    pub fn lump_data(&self, index: usize) -> &[u8] {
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

    pub fn wad_len(&self) -> usize {
        self.data.len()
    }
}
