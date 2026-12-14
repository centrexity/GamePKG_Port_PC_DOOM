// Render data preparation (r_data.c).
//
// RData (textures, flats, sprite lumps) is defined in r_defs.rs.
// This module fills it and serves texture columns.
//
// Contract (fixed so the other renderer modules can call it):
// - `init_data(doom)`: fill doom.rdata from doom.wad (texture
//   directory, flat/patch/sprite lump ranges, sprite lump
//   widths/offsets). Called once at startup.
// - `texture_num_for_name(rdata, name)`: texture index, or -1.
// - `texture_height(rdata, texture)`: the texture's height in
//   fixed point (textureheight field); the sim's raiseToTexture
//   reads this. Returns 0 for an invalid texture.
// - `get_column(rdata, wad, texture, col)`: the 128-byte column
//   for column `col` of texture `texture`, as an owned copy.
//   Single-patch columns are read straight from the patch
//   lump (colofs already includes the +3 past the post
//   header); multi-patch columns are composited on first use
//   (R_GenerateComposite) and cached in the Texture. The
//   owned copy avoids a borrow conflict between the texture
//   cache and the mutable render state; the cost is trivial
//   (one 128-byte copy per wall column).
// - `flat_num_for_name(rdata, wad, name)`: flat lump index,
//   or -1. (Flats are looked up by name; the flattranslation
//   table maps animated flats.)
// - `patch_num_for_name(rdata, wad, name)`: patch lump index.
// Flat / patch / sprite lump ranges live in RData
// (firstflat/lastflat, firstpatch/lastpatch,
// firstspritelump/lastspritelump).
//
// Notes on the C source (r_data.c), for the next workers:
// - The C `firstpatch` / `lastpatch` globals are declared but
//   never assigned anywhere in upstream (they stay 0); the
//   guest defines them from the P_START / P_END markers, the
//   same way R_InitFlats / R_InitSpriteLumps derive the flat
//   and sprite ranges, so `patch_num_for_name` has a range
//   to search.
// - The C R_InitTextures reads TEXTURE1 and, when present,
//   TEXTURE2 (the registered DOOM.WAD has both: 125 + 161
//   textures). The first definition of a duplicated name
//   wins (the C hash chain appends, so the linear search
//   finds the earliest entry); `texture_num_for_name` does
//   a linear scan and returns the first match for the same
//   reason.
// - A texture name starting with '-' is the C "NoTexture"
//   marker; R_CheckTextureNumForName returns 0 for it. The
//   guest returns -1 instead: texture 0 is a real texture,
//   and -1 is the guest's no-texture sentinel (the same
//   convention as TexPatch.patch == -1).
// - R_GenerateLookup in C prints a warning and stops
//   filling a texture when a column has no patch; the
//   guest instead marks that column empty (collump -1,
//   colofs 0, so `get_column` returns zeroes) and keeps
//   going, so one bad column cannot abort the whole
//   texture. A patch listed in PNAMES but missing from
//   the WAD keeps patch -1 and is skipped the same way;
//   the registered WAD has no missing patches.
// - R_InitFlats counts the F1_START marker lump as flat
//   0 (firstflat is F_START + 1, and the marker sits
//   there); the guest keeps that numbering exactly, so
//   flat numbers match the C ones.

use crate::doom::Doom;
use crate::fixed::{Fixed, FRACBITS};
use crate::r_defs::{RData, TexPatch, Texture};
use crate::wad::Wad;

fn read_u16(data: &[u8], off: usize) -> Option<u16> {
    if off + 2 > data.len() {
        return None;
    }
    Some((data[off] as u16) | ((data[off + 1] as u16) << 8))
}

fn read_i16(data: &[u8], off: usize) -> Option<i16> {
    match read_u16(data, off) {
        Some(v) => Some(v as i16),
        None => None,
    }
}

fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    if off + 4 > data.len() {
        return None;
    }
    Some(
        (data[off] as u32)
            | ((data[off + 1] as u32) << 8)
            | ((data[off + 2] as u32) << 16)
            | ((data[off + 3] as u32) << 24),
    )
}

fn upper_byte(b: u8) -> u8 {
    if b >= b'a' && b <= b'z' {
        b - 32
    } else {
        b
    }
}

fn upper_name(name: &[u8; 8]) -> [u8; 8] {
    let mut out = [0u8; 8];
    let mut i: usize = 0;
    while i < 8 {
        out[i] = upper_byte(name[i]);
        i = i + 1;
    }
    out
}

fn names_equal_ci(a: &[u8; 8], b: &[u8; 8]) -> bool {
    let mut i: usize = 0;
    while i < 8 {
        if upper_byte(a[i]) != upper_byte(b[i]) {
            return false;
        }
        i = i + 1;
    }
    true
}

// The lump index of a directory marker, or None when the
// WAD has no such lump.
fn marker(wad: &Wad, name: &str) -> Option<i32> {
    match wad.find_str(name) {
        Some(i) => Some(i as i32),
        None => None,
    }
}

// ---- texture lookup (R_GenerateLookup / R_GenerateComposite) ----

// Fill collump / colofs / compositesize for one texture
// (R_GenerateLookup). collump[x] >= 0 is the patch lump
// holding column x alone, read at colofs[x]; collump[x]
// == -1 means the column is composited, at
// composite[colofs[x]].
fn generate_lookup(tex: &mut Texture, wad: &Wad) {
    let width = tex.width;
    if width <= 0 {
        tex.composite = None;
        tex.compositesize = 0;
        return;
    }
    tex.composite = None;
    tex.compositesize = 0;
    let mut patchcount: Vec<i32> = Vec::new();
    let mut x: usize = 0;
    while x < width as usize {
        patchcount.push(0);
        x = x + 1;
    }
    // Copy the patch list out first so the borrow of the
    // patch list does not overlap the collump writes below.
    let mut patches: Vec<TexPatch> = Vec::new();
    let mut p: usize = 0;
    while p < tex.patches.len() {
        patches.push(tex.patches[p]);
        p = p + 1;
    }
    let mut i: usize = 0;
    while i < patches.len() {
        let patch = patches[i];
        if patch.patch >= 0 {
            let pdata = wad.data(patch.patch as usize);
            if pdata.len() >= 8 {
                let pwidth = match read_u16(pdata, 0) {
                    Some(v) => v as i32,
                    None => 0,
                };
                let mut x1 = patch.originx;
                let mut x2 = x1 + pwidth;
                let mut x = if x1 < 0 { 0 } else { x1 };
                if x2 > tex.width {
                    x2 = tex.width;
                }
                if x1 < 0 {
                    x1 = 0;
                }
                while x < x2 {
                    let col = x as usize;
                    // The columnofs entry for this patch column.
                    let entry = 8 + 4 * ((x - x1) as usize);
                    match read_u32(pdata, entry) {
                        Some(cofs) => {
                            patchcount[col] = patchcount[col] + 1;
                            tex.collump[col] = patch.patch;
                            tex.colofs[col] = (cofs as usize) + 3;
                        }
                        None => {}
                    }
                    x = x + 1;
                }
            }
        }
        i = i + 1;
    }
    let mut x: usize = 0;
    while x < width as usize {
        if patchcount[x] == 0 {
            // Column without a patch (see the header note).
            tex.collump[x] = -1;
            tex.colofs[x] = 0;
        } else if patchcount[x] > 1 {
            tex.collump[x] = -1;
            tex.colofs[x] = tex.compositesize;
            tex.compositesize = tex.compositesize + (tex.height as usize);
        }
        x = x + 1;
    }
}

// Draw one patch column's posts into the composite buffer
// (R_DrawColumnInCache). `cache_ofs` is the start of this
// texture column inside the composite block; pixels are
// clipped to [0, cacheheight). As in C, when a post is
// clipped at the top the copy still starts at the post's
// first pixel (the source is not advanced past the
// clipped rows).
fn draw_column_in_cache(
    patch: &[u8],
    col_off: usize,
    cache: &mut [u8],
    cache_ofs: usize,
    originy: i32,
    cacheheight: i32,
) {
    let mut pos: usize = col_off;
    loop {
        if pos >= patch.len() {
            break;
        }
        let topdelta = patch[pos];
        if topdelta == 0xff {
            break;
        }
        if pos + 1 >= patch.len() {
            break;
        }
        let length = patch[pos + 1] as i32;
        let mut position = originy + (topdelta as i32);
        let mut count = length;
        if position < 0 {
            count = count + position;
            position = 0;
        }
        if position + count > cacheheight {
            count = cacheheight - position;
        }
        if count > 0 {
            let src = pos + 3;
            let dst = cache_ofs + (position as usize);
            let mut k: usize = 0;
            while k < (count as usize) {
                if src + k < patch.len() && dst + k < cache.len() {
                    cache[dst + k] = patch[src + k];
                }
                k = k + 1;
            }
        }
        pos = pos + 4 + (length as usize);
    }
}

// Build the composite block for a texture
// (R_GenerateComposite): every multi-patch column is drawn
// from its patches, back to front, into the block.
fn generate_composite(tex: &mut Texture, wad: &Wad) {
    let size = tex.compositesize;
    if size == 0 {
        tex.composite = Some(Vec::new());
        return;
    }
    let mut block: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < size {
        block.push(0);
        i = i + 1;
    }
    let mut patches: Vec<TexPatch> = Vec::new();
    let mut p: usize = 0;
    while p < tex.patches.len() {
        patches.push(tex.patches[p]);
        p = p + 1;
    }
    let mut i: usize = 0;
    while i < patches.len() {
        let patch = patches[i];
        if patch.patch >= 0 {
            let pdata = wad.data(patch.patch as usize);
            if pdata.len() >= 8 {
                let pwidth = match read_u16(pdata, 0) {
                    Some(v) => v as i32,
                    None => 0,
                };
                let mut x1 = patch.originx;
                let mut x2 = x1 + pwidth;
                let mut x = if x1 < 0 { 0 } else { x1 };
                if x2 > tex.width {
                    x2 = tex.width;
                }
                if x1 < 0 {
                    x1 = 0;
                }
                while x < x2 {
                    let col = x as usize;
                    if tex.collump[col] < 0 {
                        let entry = 8 + 4 * ((x - x1) as usize);
                        match read_u32(pdata, entry) {
                            Some(cofs) => {
                                draw_column_in_cache(
                                    pdata,
                                    cofs as usize,
                                    &mut block,
                                    tex.colofs[col],
                                    patch.originy,
                                    tex.height,
                                );
                            }
                            None => {}
                        }
                    }
                    x = x + 1;
                }
            }
        }
        i = i + 1;
    }
    tex.composite = Some(block);
}

// ---- texture directory (R_InitTextures) ----

// Parse PNAMES / TEXTURE1 / TEXTURE2 into textures.
// Returns an empty list when PNAMES is missing or
// unreadable; a single malformed texture definition is
// skipped rather than aborting the whole directory.
fn init_textures(wad: &Wad) -> Vec<Texture> {
    let mut textures: Vec<Texture> = Vec::new();
    let pnames_idx = match wad.find_str("PNAMES") {
        Some(i) => i,
        None => return textures,
    };
    let pnames = wad.data(pnames_idx);
    let nummappatches = match read_u32(pnames, 0) {
        Some(v) => v as usize,
        None => return textures,
    };
    let mut patchlookup: Vec<i32> = Vec::new();
    let mut i: usize = 0;
    while i < nummappatches {
        let mut name = [0u8; 8];
        let mut k: usize = 0;
        while k < 8 {
            let off = 4 + 8 * i + k;
            if off < pnames.len() {
                name[k] = pnames[off];
            }
            k = k + 1;
        }
        match wad.find(&name) {
            Some(lump) => patchlookup.push(lump as i32),
            None => patchlookup.push(-1),
        }
        i = i + 1;
    }
    // TEXTURE1, then TEXTURE2 when present.
    let lump_names: [&str; 2] = ["TEXTURE1", "TEXTURE2"];
    let mut li: usize = 0;
    while li < 2 {
        let lump_name = lump_names[li];
        li = li + 1;
        let tex_idx = match wad.find_str(lump_name) {
            Some(idx) => idx,
            None => continue,
        };
        let data = wad.data(tex_idx);
        let count = match read_u32(data, 0) {
            Some(v) => v as usize,
            None => continue,
        };
        let mut i: usize = 0;
        while i < count {
            let dir_off = 4 + 4 * i;
            let offset = match read_u32(data, dir_off) {
                Some(v) => v as usize,
                None => {
                    i = i + 1;
                    continue;
                }
            };
            // Header through patchcount is 22 bytes.
            if offset + 22 > data.len() {
                i = i + 1;
                continue;
            }
            let mut name = [0u8; 8];
            let mut k: usize = 0;
            while k < 8 {
                name[k] = data[offset + k];
                k = k + 1;
            }
            let width = match read_i16(data, offset + 12) {
                Some(v) => v as i32,
                None => {
                    i = i + 1;
                    continue;
                }
            };
            let height = match read_i16(data, offset + 14) {
                Some(v) => v as i32,
                None => {
                    i = i + 1;
                    continue;
                }
            };
            let patchcount = match read_i16(data, offset + 20) {
                Some(v) => v as i32,
                None => {
                    i = i + 1;
                    continue;
                }
            };
            if width <= 0 || height <= 0 || patchcount < 0 {
                i = i + 1;
                continue;
            }
            let mut tex = Texture::new();
            tex.name = name;
            tex.width = width;
            tex.height = height;
            tex.textureheight = height << FRACBITS;
            let mut j: i32 = 0;
            while j < patchcount {
                let po = offset + 22 + 10 * (j as usize);
                if po + 10 > data.len() {
                    break;
                }
                let originx = match read_i16(data, po) {
                    Some(v) => v as i32,
                    None => 0,
                };
                let originy = match read_i16(data, po + 2) {
                    Some(v) => v as i32,
                    None => 0,
                };
                let pidx = match read_i16(data, po + 4) {
                    Some(v) => v as i32,
                    None => -1,
                };
                let patch = if pidx >= 0 && (pidx as usize) < patchlookup.len() {
                    patchlookup[pidx as usize]
                } else {
                    -1
                };
                let mut tp = TexPatch::new();
                tp.originx = originx;
                tp.originy = originy;
                tp.patch = patch;
                tex.patches.push(tp);
                j = j + 1;
            }
            // widthmask: largest power of two <= width, minus 1.
            let mut j: i32 = 1;
            while j * 2 <= width {
                j = j << 1;
            }
            tex.widthmask = j - 1;
            let mut c: usize = 0;
            while c < (width as usize) {
                tex.collump.push(-1);
                tex.colofs.push(0);
                c = c + 1;
            }
            generate_lookup(&mut tex, wad);
            textures.push(tex);
            i = i + 1;
        }
    }
    textures
}

// ---- R_InitData ----

// Fill doom.rdata from doom.wad (R_InitData): textures,
// flat / patch / sprite lump ranges, sprite lump
// widths/offsets, and the identity flat/texture
// translation tables. The colormap lump is owned by
// Video, not RData, so R_InitColormaps has nothing to
// store here.
pub fn init_data(doom: &mut Doom) {
    let wad = &doom.wad;
    let firstflat = match marker(wad, "F_START") {
        Some(i) => i + 1,
        None => 0,
    };
    let lastflat = match marker(wad, "F_END") {
        Some(i) => i - 1,
        None => -1,
    };
    let numflats = if lastflat >= firstflat {
        lastflat - firstflat + 1
    } else {
        0
    };
    let firstpatch = match marker(wad, "P_START") {
        Some(i) => i + 1,
        None => 0,
    };
    let lastpatch = match marker(wad, "P_END") {
        Some(i) => i - 1,
        None => -1,
    };
    let numpatches = if lastpatch >= firstpatch {
        lastpatch - firstpatch + 1
    } else {
        0
    };
    let firstspritelump = match marker(wad, "S_START") {
        Some(i) => i + 1,
        None => 0,
    };
    let lastspritelump = match marker(wad, "S_END") {
        Some(i) => i - 1,
        None => -1,
    };
    let numspritelumps = if lastspritelump >= firstspritelump {
        lastspritelump - firstspritelump + 1
    } else {
        0
    };
    let textures = init_textures(wad);
    let numtextures = textures.len() as i32;
    let mut spritewidth: Vec<Fixed> = Vec::new();
    let mut spriteoffset: Vec<Fixed> = Vec::new();
    let mut spritetopoffset: Vec<Fixed> = Vec::new();
    let mut i: i32 = 0;
    while i < numspritelumps {
        let lump = (firstspritelump + i) as usize;
        let data = wad.data(lump);
        let mut w: Fixed = 0;
        let mut lo: Fixed = 0;
        let mut to: Fixed = 0;
        if data.len() >= 8 {
            w = match read_i16(data, 0) {
                Some(v) => (v as i32) << FRACBITS,
                None => 0,
            };
            lo = match read_i16(data, 4) {
                Some(v) => (v as i32) << FRACBITS,
                None => 0,
            };
            to = match read_i16(data, 6) {
                Some(v) => (v as i32) << FRACBITS,
                None => 0,
            };
        }
        spritewidth.push(w);
        spriteoffset.push(lo);
        spritetopoffset.push(to);
        i = i + 1;
    }
    let mut flattranslation: Vec<i32> = Vec::new();
    let mut i: i32 = 0;
    while i < numflats {
        flattranslation.push(i);
        i = i + 1;
    }
    let mut texturetranslation: Vec<i32> = Vec::new();
    let mut i: i32 = 0;
    while i < numtextures {
        texturetranslation.push(i);
        i = i + 1;
    }
    doom.rdata.textures = textures;
    doom.rdata.firstflat = firstflat;
    doom.rdata.lastflat = lastflat;
    doom.rdata.numflats = numflats;
    doom.rdata.firstpatch = firstpatch;
    doom.rdata.lastpatch = lastpatch;
    doom.rdata.numpatches = numpatches;
    doom.rdata.firstspritelump = firstspritelump;
    doom.rdata.lastspritelump = lastspritelump;
    doom.rdata.numspritelumps = numspritelumps;
    doom.rdata.spritewidth = spritewidth;
    doom.rdata.spriteoffset = spriteoffset;
    doom.rdata.spritetopoffset = spritetopoffset;
    doom.rdata.flattranslation = flattranslation;
    doom.rdata.texturetranslation = texturetranslation;
}

// ---- lookups ----

// R_CheckTextureNumForName, without its '-' -> 0 special
// case (see the header note): the first texture whose
// name matches, case-insensitively, or -1.
pub fn texture_num_for_name(rdata: &RData, name: &[u8; 8]) -> i32 {
    if name[0] == b'-' {
        return -1;
    }
    let mut i: usize = 0;
    while i < rdata.textures.len() {
        if names_equal_ci(&rdata.textures[i].name, name) {
            return i as i32;
        }
        i = i + 1;
    }
    -1
}

// The texture's height in fixed point
// (textureheight field), or 0 for an invalid texture.
pub fn texture_height(rdata: &RData, texture: i32) -> Fixed {
    if texture < 0 {
        return 0;
    }
    match rdata.textures.get(texture as usize) {
        Some(t) => t.textureheight,
        None => 0,
    }
}

// R_GetColumn: the 128-byte column for column `col` of
// texture `texture`, as an owned copy. `col` is masked
// by the texture widthmask, as in C. A column past the
// end of its source buffer is zero-padded (the C code
// would read whatever follows in the lump; the draw
// functions only ever index inside the texture height).
pub fn get_column(rdata: &mut RData, wad: &Wad, texture: i32, col: i32) -> [u8; 128] {
    let mut out = [0u8; 128];
    if texture < 0 {
        return out;
    }
    let tex = match rdata.textures.get_mut(texture as usize) {
        Some(t) => t,
        None => return out,
    };
    if tex.width <= 0 {
        return out;
    }
    let masked = (col & tex.widthmask) as usize;
    if masked >= tex.collump.len() {
        return out;
    }
    let lump = tex.collump[masked];
    let ofs = tex.colofs[masked];
    if lump >= 0 {
        let data = wad.data(lump as usize);
        let mut k: usize = 0;
        while k < 128 {
            if ofs + k < data.len() {
                out[k] = data[ofs + k];
            }
            k = k + 1;
        }
        return out;
    }
    if tex.composite.is_none() {
        generate_composite(tex, wad);
    }
    let comp = match tex.composite.as_ref() {
        Some(c) => c,
        None => return out,
    };
    let mut k: usize = 0;
    while k < 128 {
        if ofs + k < comp.len() {
            out[k] = comp[ofs + k];
        }
        k = k + 1;
    }
    out
}

// R_FlatNumForName: the flat number (lump index minus
// firstflat) for a flat name, or -1 when no flat in the
// F_START..F_END range has that name. The search is
// restricted to the flat range; the C version searches
// the whole WAD, which gives the same answer for a
// well-formed WAD (flat names only occur there).
pub fn flat_num_for_name(rdata: &RData, wad: &Wad, name: &[u8; 8]) -> i32 {
    if rdata.lastflat < rdata.firstflat {
        return -1;
    }
    let want = upper_name(name);
    let mut i = rdata.firstflat;
    while i <= rdata.lastflat {
        if i >= 0 {
            match wad.lumps.get(i as usize) {
                Some(lump) => {
                    if lump.name == want {
                        return i - rdata.firstflat;
                    }
                }
                None => return -1,
            }
        }
        i = i + 1;
    }
    -1
}

// The patch lump index for a patch name, or -1 when no
// patch in the P_START..P_END range has that name.
// (Upstream has no R_PatchNumForName; this is the
// guest's lookup for the range R_InitData defines.)
pub fn patch_num_for_name(rdata: &RData, wad: &Wad, name: &[u8; 8]) -> i32 {
    if rdata.lastpatch < rdata.firstpatch {
        return -1;
    }
    let want = upper_name(name);
    let mut i = rdata.firstpatch;
    while i <= rdata.lastpatch {
        if i >= 0 {
            match wad.lumps.get(i as usize) {
                Some(lump) => {
                    if lump.name == want {
                        return i;
                    }
                }
                None => return -1,
            }
        }
        i = i + 1;
    }
    -1
}

// Resolve the level's sidedef / sector texture and flat
// names to numbers, for the renderer. Called from
// p_setup::setup_level after the level is loaded (the C
// code resolves the same names in P_LoadSideDefs /
// P_LoadSectors via R_TextureNumForName / R_FlatNumForName).
// Requires rdata initialised (init_data at startup); when
// it is not, every lookup returns -1 and the level draws
// untextured. A "-" name resolves to -1 (no texture), the
// guest's sentinel. The sky flat ("F_SKY1") resolves like
// any other flat; the renderer compares the resolved number
// against render.skyflatnum.
pub fn resolve_level_textures(doom: &mut Doom) {
    let mut i: usize = 0;
    while i < doom.level.sides.len() {
        let top = doom.level.sides[i].toptexture;
        let bottom = doom.level.sides[i].bottomtexture;
        let mid = doom.level.sides[i].midtexture;
        doom.level.sides[i].toptexture_num = texture_num_for_name(&doom.rdata, &top);
        doom.level.sides[i].bottomtexture_num =
            texture_num_for_name(&doom.rdata, &bottom);
        doom.level.sides[i].midtexture_num = texture_num_for_name(&doom.rdata, &mid);
        i = i + 1;
    }
    let mut s: usize = 0;
    while s < doom.level.sectors.len() {
        let floor = doom.level.sectors[s].floorpic;
        let ceil = doom.level.sectors[s].ceilingpic;
        doom.level.sectors[s].floorpic_num =
            flat_num_for_name(&doom.rdata, &doom.wad, &floor);
        doom.level.sectors[s].ceilingpic_num =
            flat_num_for_name(&doom.rdata, &doom.wad, &ceil);
        s = s + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn load_doom() -> Doom {
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => panic!("test WAD missing"),
        };
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).expect("test WAD should open as DOOM")
    }

    fn name8(s: &str) -> [u8; 8] {
        let mut n = [0u8; 8];
        let b = s.as_bytes();
        let mut i: usize = 0;
        while i < 8 && i < b.len() {
            n[i] = b[i];
            i = i + 1;
        }
        n
    }

    #[test]
    fn init_data_ranges_and_counts() {
        let mut doom = load_doom();
        init_data(&mut doom);
        let r = &doom.rdata;
        // Directory markers in the registered DOOM.WAD.
        assert_eq!(r.firstflat, 2082);
        assert_eq!(r.lastflat, 2192);
        assert_eq!(r.numflats, 111);
        assert_eq!(r.firstpatch, 1724);
        assert_eq!(r.lastpatch, 2079);
        assert_eq!(r.numpatches, 356);
        assert_eq!(r.firstspritelump, 958);
        assert_eq!(r.lastspritelump, 1721);
        assert_eq!(r.numspritelumps, 764);
        // TEXTURE1 (125) + TEXTURE2 (161).
        assert_eq!(r.textures.len(), 286);
        assert_eq!(r.flattranslation.len(), 111);
        assert_eq!(r.texturetranslation.len(), 286);
        assert_eq!(r.spritewidth.len(), 764);
        // Identity translations.
        assert_eq!(r.flattranslation[0], 0);
        assert_eq!(r.flattranslation[110], 110);
        assert_eq!(r.texturetranslation[285], 285);
    }

    #[test]
    fn texture_lookup_and_heights() {
        let mut doom = load_doom();
        init_data(&mut doom);
        let r = &doom.rdata;
        // BIGDOOR1 is texture 1, 128x96 in the WAD.
        let big = texture_num_for_name(r, &name8("BIGDOOR1"));
        assert_eq!(big, 1);
        assert_eq!(r.textures[1].width, 128);
        assert_eq!(r.textures[1].height, 96);
        assert_eq!(texture_height(r, 1), 96 << FRACBITS);
        // AASTINKY is texture 0, 24x72, two patches.
        assert_eq!(texture_num_for_name(r, &name8("AASTINKY")), 0);
        assert_eq!(r.textures[0].width, 24);
        assert_eq!(r.textures[0].height, 72);
        assert_eq!(texture_height(r, 0), 72 << FRACBITS);
        // Case-insensitive, like strncasecmp in C.
        assert_eq!(texture_num_for_name(r, &name8("bigdoor1")), 1);
        // Missing texture, NoTexture marker, bad index.
        assert_eq!(texture_num_for_name(r, &name8("NOPE1234")), -1);
        assert_eq!(texture_num_for_name(r, &name8("-")), -1);
        assert_eq!(texture_height(r, -1), 0);
        assert_eq!(texture_height(r, 286), 0);
        assert_eq!(texture_height(r, 9999), 0);
    }

    #[test]
    fn flat_and_patch_lookup() {
        let mut doom = load_doom();
        init_data(&mut doom);
        // FLOOR7_2 is the first flat after the F1_START marker.
        let f = flat_num_for_name(&doom.rdata, &doom.wad, &name8("FLOOR7_2"));
        assert!(f >= 0);
        assert_eq!(doom.wad.lumps[(doom.rdata.firstflat + f) as usize].name, name8("FLOOR7_2"));
        assert_eq!(flat_num_for_name(&doom.rdata, &doom.wad, &name8("NOPE1234")), -1);
        // A patch inside the P range: WALL00_3 is the first
        // PNAMES entry. (BRDR_T is a real lump, but it lives
        // outside P_START..P_END, so it is not a patch by
        // this lookup — the range restriction is deliberate.)
        let p = patch_num_for_name(&doom.rdata, &doom.wad, &name8("WALL00_3"));
        assert!(p >= 0);
        assert_eq!(doom.wad.lumps[p as usize].name, name8("WALL00_3"));
        assert_eq!(patch_num_for_name(&doom.rdata, &doom.wad, &name8("BRDR_T")), -1);
        assert_eq!(patch_num_for_name(&doom.rdata, &doom.wad, &name8("NOPE1234")), -1);
        // A flat name is not a patch and vice versa.
        assert_eq!(patch_num_for_name(&doom.rdata, &doom.wad, &name8("FLOOR7_2")), -1);
        assert_eq!(flat_num_for_name(&doom.rdata, &doom.wad, &name8("BRDR_T")), -1);
    }

    #[test]
    fn sprite_lump_headers() {
        let mut doom = load_doom();
        init_data(&mut doom);
        let r = &doom.rdata;
        // First sprite lump is CHGGA0: 114 wide, leftoffset
        // -104, topoffset -117 (from the patch header).
        assert_eq!(r.spritewidth[0], 114 << FRACBITS);
        assert_eq!(r.spriteoffset[0], -104 << FRACBITS);
        assert_eq!(r.spritetopoffset[0], -117 << FRACBITS);
    }

    #[test]
    fn get_column_single_and_composite() {
        let mut doom = load_doom();
        init_data(&mut doom);
        // BIGDOOR1 (texture 1) is multi-patch: every column
        // is composited. Column 0 must be non-trivial and the
        // result must be stable across calls (cached).
        let c0 = get_column(&mut doom.rdata, &doom.wad, 1, 0);
        let c0b = get_column(&mut doom.rdata, &doom.wad, 1, 0);
        assert_eq!(c0, c0b);
        let mut nonzero = false;
        let mut i: usize = 0;
        while i < 128 {
            if c0[i] != 0 {
                nonzero = true;
            }
            i = i + 1;
        }
        assert!(nonzero);
        // Column index wraps by the widthmask (128 -> 0).
        let cwrap = get_column(&mut doom.rdata, &doom.wad, 1, 128);
        assert_eq!(cwrap, c0);
        // The composite cache is populated after a
        // multi-patch lookup.
        assert!(doom.rdata.textures[1].composite.is_some());
        // AASTINKY (texture 0, 24 wide, 72 high) is also
        // multi-patch; its columns are 72 bytes of data.
        let a0 = get_column(&mut doom.rdata, &doom.wad, 0, 0);
        let mut anonz = false;
        let mut i: usize = 0;
        while i < 72 {
            if a0[i] != 0 {
                anonz = true;
            }
            i = i + 1;
        }
        assert!(anonz);
        // Invalid texture / negative column mask still
        // returns a zero column instead of panicking.
        assert_eq!(get_column(&mut doom.rdata, &doom.wad, -1, 0), [0u8; 128]);
        assert_eq!(get_column(&mut doom.rdata, &doom.wad, 286, 0), [0u8; 128]);
    }

    #[test]
    fn get_column_single_patch_matches_patch_lump() {
        let mut doom = load_doom();
        init_data(&mut doom);
        // Find a single-patch texture and check its column
        // against the raw patch lump bytes at colofs.
        let mut t: usize = 0;
        let mut found = false;
        while t < doom.rdata.textures.len() {
            if doom.rdata.textures[t].patches.len() == 1
                && doom.rdata.textures[t].collump[0] >= 0
            {
                found = true;
                break;
            }
            t = t + 1;
        }
        assert!(found);
        let tex = &doom.rdata.textures[t];
        let lump = tex.collump[0];
        let ofs = tex.colofs[0];
        assert!(lump >= 0);
        let data = doom.wad.data(lump as usize);
        let col = get_column(&mut doom.rdata, &doom.wad, t as i32, 0);
        let mut k: usize = 0;
        while k < 128 {
            let want = if ofs + k < data.len() { data[ofs + k] } else { 0 };
            assert_eq!(col[k], want);
            k = k + 1;
        }
        // Single-patch textures do not build a composite.
        assert!(doom.rdata.textures[t].composite.is_none());
    }
}
