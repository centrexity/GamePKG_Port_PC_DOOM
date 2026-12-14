// Level loading (p_setup.c / doomdata.h).
//
// P_SetupLevel and all P_Load* functions, P_SpawnMapThing and
// P_SpawnPlayer, as an original Rust reimplementation of the
// Chocolate DOOM behaviour. Lump data is little-endian and is
// parsed with u16/i16::from_le_bytes; no unsafe transmute.
//
// Deviations from the C code (the Phase 3 contract wins where
// they disagree):
// - Load order follows C P_SetupLevel's dependency order
//   (BLOCKMAP, VERTEXES, SECTORS, SIDEDEFS, LINEDEFS,
//   SSECTORS, NODES, SEGS, group lines, REJECT, THINGS),
//   not the ML_* enum order: linedefs resolve their sectors
//   from the sidedefs, segs resolve their linedef, and
//   group_lines resolves subsector sectors from the segs.
//   The ML_* constants below are the lump offsets after the
//   label lump, exactly as in doomdata.h.
// - Unknown doomednums are SKIPPED, not I_Error (contract).
// - Texture/flat references are stored as the 8-byte lump
//   NAMES verbatim (see p_mapdata.rs); the C code resolves
//   them to texture/flat numbers, which the renderer owns
//   (Phase 4).
// - The REJECT lump is copied verbatim and zero-padded to
//   the (numsectors^2+7)/8 minimum; the C PadRejectArray
//   zone-header emulation is meaningless in the guest.
// - The blockmap line lists are stored verbatim (the C code
//   trusts the lump); lines load after the blockmap, so no
//   filtering against the line count is possible at that
//   point.
// - Out-of-range vertex / sidedef / sector / linedef /
//   firstseg indices in a lump clamp to 0 instead of
//   faulting (vanilla would read out of bounds).
// - Seg has no backsector/sidedef fields in the guest
//   (contract), so the C "glass hack" null-sector handling
//   in P_LoadSegs has nowhere to go and is dropped.
// - `playermask` is unused, as in this C tree (P_SetupLevel
//   takes it but never reads it); player_in_game is owned
//   by g_game, and spawn_player consults it.
// - P_LoadThings' Doom 2-only monster filter keeps the C
//   `break` (a vanilla bug: the first such thing stops
//   thing loading for the level, it does not skip one
//   thing). No such types exist in Doom 1 maps.
// - Deathmatch start spots (type 11) are skipped: there is
//   no netgame/deathmatch in this build.
// - P_Init's switch list / pic anims / sprite setup are
//   renderer work (Phase 4/5); init_level covers only the
//   per-level part the contract assigns here (clear
//   spechit, reset validcount).
// - A missing map label lump leaves an empty level and
//   returns; the caller (g_game.rs do_load_level) never
//   fails a load, matching the existing stub's tolerance.

use crate::d_iwad::{GameMode, Skill};
use crate::doom::Doom;
use crate::fixed::{fixed_div, Fixed, FRACBITS, FRACUNIT};
use crate::g_game::PlayerState;
use crate::info::{MobjType, WeaponType, MOBJINFO};
use crate::p_inter::MAXAMMO;
use crate::p_mapdata::{
    Blockmap, Line, MapThing, Node, Sector, Seg, Side, SlopeType, Subsector, Vertex, Level,
    MAPBLOCKSHIFT,
};
use crate::p_mobj::{
    spawn_mobj, MF_AMBUSH, MF_COUNTITEM, MF_COUNTKILL, MF_NOTDMATCH, MF_SPAWNCEILING,
    MF_TRANSSHIFT, ONCEILINGZ, ONFLOORZ,
};
use crate::p_pspr::setup_psprites;
use crate::p_spec::spawn_specials;
use crate::p_tick::{add_thinker, Thinker};
use crate::p_user::VIEWHEIGHT;
use crate::tables::{Angle, ANG45};

// Lump order in a map WAD (doomdata.h ML_* enum): offsets
// after the label lump (ML_LABEL = 0 is the label itself).
const ML_THINGS: usize = 1;
const ML_LINEDEFS: usize = 2;
const ML_SIDEDEFS: usize = 3;
const ML_VERTEXES: usize = 4;
const ML_SEGS: usize = 5;
const ML_SSECTORS: usize = 6;
const ML_NODES: usize = 7;
const ML_SECTORS: usize = 8;
const ML_REJECT: usize = 9;
const ML_BLOCKMAP: usize = 10;

// Mapthing option bits (doomdef.h MTF_*): bit 0 = skill
// 1-2, bit 1 = skill 3, bit 2 = skill 4-5, bit 3 = ambush,
// bit 4 = multiplayer-only (not spawned in single player).
const MTF_AMBUSH: i32 = 8;
const MTF_NOTSINGLE: i32 = 16;

// Doom 2-only monster doomednums, skipped (not spawned) in
// non-commercial games by P_LoadThings.
fn is_doom2_only_type(doomednum: i32) -> bool {
    doomednum == 68
        || doomednum == 64
        || doomednum == 88
        || doomednum == 89
        || doomednum == 69
        || doomednum == 67
        || doomednum == 71
        || doomednum == 65
        || doomednum == 66
        || doomednum == 84
}

// Little-endian lump readers. Out-of-range reads return 0;
// the WAD data is trusted to be well-formed, and every
// caller also bounds its record count by the lump length.
fn lump_i16(data: &[u8], off: usize) -> i32 {
    if off + 2 > data.len() {
        return 0;
    }
    i16::from_le_bytes([data[off], data[off + 1]]) as i32
}

fn lump_u16(data: &[u8], off: usize) -> u32 {
    if off + 2 > data.len() {
        return 0;
    }
    u16::from_le_bytes([data[off], data[off + 1]]) as u32
}

fn lump_name(data: &[u8], off: usize) -> [u8; 8] {
    let mut name: [u8; 8] = [0u8; 8];
    let mut i: usize = 0;
    while i < 8 {
        if off + i < data.len() {
            name[i] = data[off + i];
        }
        i = i + 1;
    }
    name
}

// P_SetupLevel: load the map (episode, map) and spawn its
// things. Starts from an empty level; a missing map label
// lump leaves the level empty and returns.
pub fn setup_level(doom: &mut Doom, episode: i32, map: i32, playermask: i32, skill: Skill) {
    let _ = playermask;
    doom.level = Level::new();
    doom.game.skill = skill;
    doom.level.iquehead = 0;
    doom.level.iquetail = 0;
    let mut i: usize = 0;
    while i < 4 {
        doom.game.players[i].killcount = 0;
        doom.game.players[i].itemcount = 0;
        doom.game.players[i].secretcount = 0;
        i = i + 1;
    }

    // Find the map label lump: "E1M1" style for Doom 1
    // episodes, "MAP01" style for commercial.
    let mut name: [u8; 8] = [0u8; 8];
    if doom.identity.mode == GameMode::Commercial {
        name[0] = b'M';
        name[1] = b'A';
        name[2] = b'P';
        if map < 10 {
            name[3] = b'0';
            name[4] = b'0' + map as u8;
        } else {
            name[3] = b'0' + (map / 10) as u8;
            name[4] = b'0' + (map % 10) as u8;
        }
    } else {
        name[0] = b'E';
        name[1] = b'0' + episode as u8;
        name[2] = b'M';
        name[3] = b'0' + map as u8;
    }
    let label = match doom.wad.find(&name) {
        Some(l) => l,
        None => return,
    };

    init_level(doom);

    // Note: most of this ordering is important (C comment).
    load_blockmap(doom, label + ML_BLOCKMAP);
    load_vertexes(doom, label + ML_VERTEXES);
    load_sectors(doom, label + ML_SECTORS);
    load_sidedefs(doom, label + ML_SIDEDEFS);
    load_linedefs(doom, label + ML_LINEDEFS);
    load_subsectors(doom, label + ML_SSECTORS);
    load_nodes(doom, label + ML_NODES);
    load_segs(doom, label + ML_SEGS);
    group_lines(doom);
    load_reject(doom, label + ML_REJECT);
    load_things(doom, label + ML_THINGS);

    spawn_specials(doom);

    // Resolve the sidedef / sector texture and flat names
    // to numbers for the renderer (r_data). Needs rdata
    // initialised (init_data at startup); if it is not, the
    // lookups return -1 and the level draws untextured.
    crate::r_data::resolve_level_textures(doom);

    doom.level.leveltime = 0;
    doom.game.level_start_tic = doom.tic;
}

// P_Init, per-level part: clear spechit, reset validcount.
fn init_level(doom: &mut Doom) {
    doom.level.validcount = 0;
    doom.level.numspechit = 0;
    let mut i: usize = 0;
    while i < 20 {
        doom.level.spechit[i] = None;
        i = i + 1;
    }
}

// P_LoadVertexes: mapvertex_t is 4 bytes (x, y as i16).
fn load_vertexes(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let count = data.len() / 4;
    let mut vertexes: Vec<Vertex> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        let base = i * 4;
        vertexes.push(Vertex {
            x: lump_i16(data, base) << FRACBITS,
            y: lump_i16(data, base + 2) << FRACBITS,
        });
        i = i + 1;
    }
    doom.level.vertexes = vertexes;
}

// P_LoadSectors: mapsector_t is 26 bytes (floorheight,
// ceilingheight, floorpic[8], ceilingpic[8], lightlevel,
// special, tag, all shorts except the names).
fn load_sectors(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let count = data.len() / 26;
    let mut sectors: Vec<Sector> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        let base = i * 26;
        sectors.push(Sector {
            floorheight: lump_i16(data, base) << FRACBITS,
            ceilingheight: lump_i16(data, base + 2) << FRACBITS,
            floorpic: lump_name(data, base + 4),
            ceilingpic: lump_name(data, base + 12),
            floorpic_num: -1,
            ceilingpic_num: -1,
            lightlevel: lump_i16(data, base + 20),
            special: lump_i16(data, base + 22),
            tag: lump_i16(data, base + 24),
            soundtraversed: 0,
            soundtarget: None,
            blockbox: [0; 4],
            validcount: 0,
            thinglist: Vec::new(),
            specialdata: None,
            lines: Vec::new(),
        });
        i = i + 1;
    }
    doom.level.sectors = sectors;
}

// P_LoadSideDefs: mapsidedef_t is 30 bytes
// (textureoffset, rowoffset, toptexture[8],
// bottomtexture[8], midtexture[8], sector).
fn load_sidedefs(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let count = data.len() / 30;
    let mut sides: Vec<Side> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        let base = i * 30;
        let sector = lump_i16(data, base + 28);
        let sector_idx: usize;
        if sector >= 0 && (sector as usize) < doom.level.sectors.len() {
            sector_idx = sector as usize;
        } else {
            sector_idx = 0;
        }
        sides.push(Side {
            textureoffset: lump_i16(data, base) << FRACBITS,
            rowoffset: lump_i16(data, base + 2) << FRACBITS,
            toptexture: lump_name(data, base + 4),
            bottomtexture: lump_name(data, base + 12),
            midtexture: lump_name(data, base + 20),
            toptexture_num: -1,
            bottomtexture_num: -1,
            midtexture_num: -1,
            sector: sector_idx,
        });
        i = i + 1;
    }
    doom.level.sides = sides;
}

// P_LoadLineDefs: maplinedef_t is 14 bytes (v1, v2, flags,
// special, tag, sidenum[2]). Computes dx/dy, the bbox in
// BOX order (top, bottom, left, right), the slopetype, and
// resolves frontsector/backsector from the sidedefs.
fn load_linedefs(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let count = data.len() / 14;
    let mut lines: Vec<Line> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        let base = i * 14;
        let v1raw = lump_i16(data, base);
        let v2raw = lump_i16(data, base + 2);
        let v1: usize;
        if v1raw >= 0 && (v1raw as usize) < doom.level.vertexes.len() {
            v1 = v1raw as usize;
        } else {
            v1 = 0;
        }
        let v2: usize;
        if v2raw >= 0 && (v2raw as usize) < doom.level.vertexes.len() {
            v2 = v2raw as usize;
        } else {
            v2 = 0;
        }
        let x1 = doom.level.vertexes[v1].x;
        let y1 = doom.level.vertexes[v1].y;
        let x2 = doom.level.vertexes[v2].x;
        let y2 = doom.level.vertexes[v2].y;
        let dx = x2 - x1;
        let dy = y2 - y1;
        let slopetype: SlopeType;
        if dx == 0 {
            slopetype = SlopeType::Vertical;
        } else if dy == 0 {
            slopetype = SlopeType::Horizontal;
        } else if fixed_div(dy, dx) > 0 {
            slopetype = SlopeType::Positive;
        } else {
            slopetype = SlopeType::Negative;
        }
        // bbox: [BOXTOP, BOXBOTTOM, BOXLEFT, BOXRIGHT].
        let mut bbox: [Fixed; 4] = [0; 4];
        if y1 > y2 {
            bbox[0] = y1;
            bbox[1] = y2;
        } else {
            bbox[0] = y2;
            bbox[1] = y1;
        }
        if x1 < x2 {
            bbox[2] = x1;
            bbox[3] = x2;
        } else {
            bbox[2] = x2;
            bbox[3] = x1;
        }
        let sidenum0 = lump_i16(data, base + 10);
        let sidenum1 = lump_i16(data, base + 12);
        let frontsector: usize;
        if sidenum0 != -1
            && sidenum0 >= 0
            && (sidenum0 as usize) < doom.level.sides.len()
        {
            frontsector = doom.level.sides[sidenum0 as usize].sector;
        } else {
            frontsector = 0;
        }
        let backsector: Option<usize>;
        if sidenum1 != -1
            && sidenum1 >= 0
            && (sidenum1 as usize) < doom.level.sides.len()
        {
            backsector = Some(doom.level.sides[sidenum1 as usize].sector);
        } else {
            backsector = None;
        }
        lines.push(Line {
            v1: v1,
            v2: v2,
            dx: dx,
            dy: dy,
            flags: lump_i16(data, base + 4),
            special: lump_i16(data, base + 6),
            tag: lump_i16(data, base + 8),
            sidenum: [sidenum0, sidenum1],
            bbox: bbox,
            slopetype: slopetype,
            frontsector: frontsector,
            backsector: backsector,
            validcount: 0,
        });
        i = i + 1;
    }
    doom.level.lines = lines;
}

// P_LoadSubsectors: mapsubsector_t is 4 bytes (numsegs,
// firstseg). The sector is resolved later by group_lines.
fn load_subsectors(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let count = data.len() / 4;
    let mut subsectors: Vec<Subsector> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        let base = i * 4;
        subsectors.push(Subsector {
            sector: 0,
            firstseg: lump_i16(data, base + 2) as usize,
            numsegs: lump_i16(data, base) as usize,
        });
        i = i + 1;
    }
    doom.level.subsectors = subsectors;
}

// P_LoadNodes: mapnode_t is 28 bytes (x, y, dx, dy,
// bbox[2][4], children[2] as u16).
fn load_nodes(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let count = data.len() / 28;
    let mut nodes: Vec<Node> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        let base = i * 28;
        let mut bbox: [[Fixed; 4]; 2] = [[0; 4]; 2];
        let mut j: usize = 0;
        while j < 2 {
            let mut k: usize = 0;
            while k < 4 {
                bbox[j][k] = lump_i16(data, base + 8 + j * 8 + k * 2) << FRACBITS;
                k = k + 1;
            }
            j = j + 1;
        }
        nodes.push(Node {
            x: lump_i16(data, base) << FRACBITS,
            y: lump_i16(data, base + 2) << FRACBITS,
            dx: lump_i16(data, base + 4) << FRACBITS,
            dy: lump_i16(data, base + 6) << FRACBITS,
            bbox: bbox,
            children: [
                lump_u16(data, base + 24) as u16,
                lump_u16(data, base + 26) as u16,
            ],
        });
        i = i + 1;
    }
    doom.level.nodes = nodes;
}

// P_LoadSegs: mapseg_t is 12 bytes (v1, v2, angle,
// linedef, side, offset). Angle is (angle as u32) << 16,
// per the contract; offset is (offset as i16) << 16.
fn load_segs(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let count = data.len() / 12;
    let mut segs: Vec<Seg> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        let base = i * 12;
        let v1raw = lump_i16(data, base);
        let v2raw = lump_i16(data, base + 2);
        let v1: usize;
        if v1raw >= 0 && (v1raw as usize) < doom.level.vertexes.len() {
            v1 = v1raw as usize;
        } else {
            v1 = 0;
        }
        let v2: usize;
        if v2raw >= 0 && (v2raw as usize) < doom.level.vertexes.len() {
            v2 = v2raw as usize;
        } else {
            v2 = 0;
        }
        let linedefraw = lump_i16(data, base + 6);
        let linedef: usize;
        if linedefraw >= 0 && (linedefraw as usize) < doom.level.lines.len() {
            linedef = linedefraw as usize;
        } else {
            linedef = 0;
        }
        segs.push(Seg {
            v1: v1,
            v2: v2,
            angle: (lump_u16(data, base + 4) as u32) << 16,
            linedef: linedef,
            side: lump_i16(data, base + 8),
            offset: lump_i16(data, base + 10) << FRACBITS,
        });
        i = i + 1;
    }
    doom.level.segs = segs;
}

// P_LoadBlockMap: header orgx, orgy, width, height (i16),
// then one u16 offset per block (relative to the lump
// start, in shorts), each pointing at a -1 terminated
// list of line indices. Blockmap.links starts empty.
fn load_blockmap(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    if data.len() < 8 {
        return;
    }
    let orgx = lump_i16(data, 0) << FRACBITS;
    let orgy = lump_i16(data, 2) << FRACBITS;
    let width = lump_i16(data, 4);
    let height = lump_i16(data, 6);
    let nblocks: usize;
    if width <= 0 || height <= 0 {
        nblocks = 0;
    } else {
        nblocks = (width as usize) * (height as usize);
    }
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut links: Vec<Vec<usize>> = Vec::new();
    let mut b: usize = 0;
    while b < nblocks {
        let off = lump_u16(data, (4 + b) * 2) as usize;
        let mut list: Vec<usize> = Vec::new();
        let mut pos = off * 2;
        while pos + 2 <= data.len() {
            let v = lump_i16(data, pos);
            if v == -1 {
                break;
            }
            if v >= 0 {
                list.push(v as usize);
            }
            pos = pos + 2;
        }
        lines.push(list);
        links.push(Vec::new());
        b = b + 1;
    }
    doom.level.blockmap = Blockmap {
        orgx: orgx,
        orgy: orgy,
        width: width,
        height: height,
        lines: lines,
        links: links,
    };
}

// P_LoadReject: copy the lump, zero-padded to the
// (numsectors^2+7)/8 minimum length.
fn load_reject(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let mut reject: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < data.len() {
        reject.push(data[i]);
        i = i + 1;
    }
    let nsec = doom.level.sectors.len();
    let minlen = (nsec * nsec + 7) / 8;
    while reject.len() < minlen {
        reject.push(0);
    }
    doom.level.reject = reject;
}

// P_GroupLines: resolve each subsector's sector from its
// first seg's linedef side, build each sector's line list,
// and compute each sector's blockbox (bbox in BOX order:
// [BOXTOP, BOXBOTTOM, BOXLEFT, BOXRIGHT]).
fn group_lines(doom: &mut Doom) {
    // Subsector sectors.
    let mut i: usize = 0;
    while i < doom.level.subsectors.len() {
        let firstseg = doom.level.subsectors[i].firstseg;
        let mut sector: usize = 0;
        if firstseg < doom.level.segs.len() {
            let seg_linedef = doom.level.segs[firstseg].linedef;
            let seg_side = doom.level.segs[firstseg].side;
            if seg_linedef < doom.level.lines.len()
                && seg_side >= 0
                && seg_side < 2
            {
                let sidenum =
                    doom.level.lines[seg_linedef].sidenum[seg_side as usize];
                if sidenum >= 0 && (sidenum as usize) < doom.level.sides.len() {
                    sector = doom.level.sides[sidenum as usize].sector;
                }
            }
        }
        doom.level.subsectors[i].sector = sector;
        i = i + 1;
    }

    // Sector line lists: a line belongs to its frontsector
    // and, when two-sided and different, its backsector.
    let mut li: usize = 0;
    while li < doom.level.lines.len() {
        let front = doom.level.lines[li].frontsector;
        let back = doom.level.lines[li].backsector;
        if front < doom.level.sectors.len() {
            doom.level.sectors[front].lines.push(li);
        }
        match back {
            Some(b) => {
                if b != front && b < doom.level.sectors.len() {
                    doom.level.sectors[b].lines.push(li);
                }
            }
            None => (),
        }
        li = li + 1;
    }

    // Sector blockboxes (MAXRADIUS = 32*FRACUNIT, clamped
    // to the blockmap).
    let maxradius: Fixed = 32 * FRACUNIT;
    let orgx = doom.level.blockmap.orgx;
    let orgy = doom.level.blockmap.orgy;
    let bmapwidth = doom.level.blockmap.width;
    let bmapheight = doom.level.blockmap.height;
    let mut si: usize = 0;
    while si < doom.level.sectors.len() {
        let mut bbox: [Fixed; 4] = [Fixed::MIN, Fixed::MAX, Fixed::MAX, Fixed::MIN];
        let lines_copy: Vec<usize> = doom.level.sectors[si].lines.to_vec();
        let mut j: usize = 0;
        while j < lines_copy.len() {
            let line_idx = lines_copy[j];
            if line_idx < doom.level.lines.len() {
                let v1 = doom.level.lines[line_idx].v1;
                let v2 = doom.level.lines[line_idx].v2;
                if v1 < doom.level.vertexes.len() {
                    let vx = doom.level.vertexes[v1].x;
                    let vy = doom.level.vertexes[v1].y;
                    if vy > bbox[0] {
                        bbox[0] = vy;
                    }
                    if vy < bbox[1] {
                        bbox[1] = vy;
                    }
                    if vx < bbox[2] {
                        bbox[2] = vx;
                    }
                    if vx > bbox[3] {
                        bbox[3] = vx;
                    }
                }
                if v2 < doom.level.vertexes.len() {
                    let vx = doom.level.vertexes[v2].x;
                    let vy = doom.level.vertexes[v2].y;
                    if vy > bbox[0] {
                        bbox[0] = vy;
                    }
                    if vy < bbox[1] {
                        bbox[1] = vy;
                    }
                    if vx < bbox[2] {
                        bbox[2] = vx;
                    }
                    if vx > bbox[3] {
                        bbox[3] = vx;
                    }
                }
            }
            j = j + 1;
        }
        let mut blockbox: [Fixed; 4] = [0; 4];
        if bmapwidth > 0 && bmapheight > 0 {
            let mut block = (bbox[0] - orgy + maxradius) >> MAPBLOCKSHIFT;
            if block >= bmapheight {
                block = bmapheight - 1;
            }
            blockbox[0] = block;
            let mut block = (bbox[1] - orgy - maxradius) >> MAPBLOCKSHIFT;
            if block < 0 {
                block = 0;
            }
            blockbox[1] = block;
            let mut block = (bbox[3] - orgx + maxradius) >> MAPBLOCKSHIFT;
            if block >= bmapwidth {
                block = bmapwidth - 1;
            }
            blockbox[3] = block;
            let mut block = (bbox[2] - orgx - maxradius) >> MAPBLOCKSHIFT;
            if block < 0 {
                block = 0;
            }
            blockbox[2] = block;
        }
        doom.level.sectors[si].blockbox = blockbox;
        si = si + 1;
    }
}

// P_LoadThings: mapthing_t is 10 bytes (x, y, angle, type,
// options). Things are pre-parsed into a Vec first so the
// borrowed lump data does not outlive the spawn calls.
fn load_things(doom: &mut Doom, lump: usize) {
    let data = doom.wad.data(lump);
    let count = data.len() / 10;
    let mut things: Vec<MapThing> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        let base = i * 10;
        things.push(MapThing {
            x: lump_i16(data, base),
            y: lump_i16(data, base + 2),
            angle: lump_i16(data, base + 4),
            doomednum: lump_i16(data, base + 6),
            options: lump_i16(data, base + 8),
        });
        i = i + 1;
    }
    let commercial = doom.identity.mode == GameMode::Commercial;
    let mut i: usize = 0;
    while i < things.len() {
        if !commercial && is_doom2_only_type(things[i].doomednum) {
            // Vanilla bug (see the module header): break,
            // do not skip.
            break;
        }
        let mthing = things[i];
        spawn_map_thing(doom, &mthing);
        i = i + 1;
    }
}

// P_SpawnMapThing: skill filtering via mthing.options,
// player starts (types 1-4) -> spawn_player, monsters /
// items via the doomednum -> MobjType lookup through
// MOBJINFO. Unknown doomednums are skipped, as in the C
// code path the contract prescribes (no I_Error abort).
// Deathmatch-only types are skipped when deathmatch is on;
// there is no netgame in this build.
pub fn spawn_map_thing(doom: &mut Doom, mthing: &MapThing) {
    // Deathmatch start spot: no deathmatch in this build.
    if mthing.doomednum == 11 {
        return;
    }
    // Thing type 0 is "player -1 start": vanilla accepts
    // and ignores it.
    if mthing.doomednum <= 0 {
        return;
    }
    // Players specially.
    if mthing.doomednum <= 4 {
        spawn_player(doom, mthing);
        return;
    }
    // Multiplayer-only things are not spawned in single
    // player.
    if (mthing.options & MTF_NOTSINGLE) != 0 {
        return;
    }
    // Skill filter: bit 0 = skill 1-2, bit 1 = skill 3,
    // bit 2 = skill 4-5.
    let bit: i32 = match doom.game.skill {
        Skill::Baby => 1,
        Skill::NoItems => 1,
        Skill::Nightmare => 4,
        s => 1 << (s.rank() - 1),
    };
    if (mthing.options & bit) == 0 {
        return;
    }
    // Find which type to spawn.
    let mut idx: usize = 0;
    let mut found = false;
    while idx < MOBJINFO.len() {
        if MOBJINFO[idx].doomednum == mthing.doomednum {
            found = true;
            break;
        }
        idx = idx + 1;
    }
    if !found {
        return;
    }
    let flags = MOBJINFO[idx].flags;
    // Don't spawn keycards and players in deathmatch.
    if doom.game.deathmatch != 0 && (flags & MF_NOTDMATCH) != 0 {
        return;
    }
    // Don't spawn any monsters if -nomonsters.
    if doom.game.nomonsters
        && (MobjType::from_usize(idx) == MobjType::Skull || (flags & MF_COUNTKILL) != 0)
    {
        return;
    }
    let mtype = MobjType::from_usize(idx);
    let x = mthing.x << FRACBITS;
    let y = mthing.y << FRACBITS;
    let z: Fixed;
    if (flags & MF_SPAWNCEILING) != 0 {
        z = ONCEILINGZ;
    } else {
        z = ONFLOORZ;
    }
    let mo = spawn_mobj(doom, x, y, z, mtype);
    doom.level.mobjs[mo].spawnpoint = *mthing;
    doom.level.mobjs[mo].angle = angle_from_mapthing(mthing.angle);
    if (mthing.options & MTF_AMBUSH) != 0 {
        doom.level.mobjs[mo].flags |= MF_AMBUSH;
    }
    // Randomize the initial tics, exactly like the C code.
    let tics = doom.level.mobjs[mo].tics;
    if tics > 0 {
        doom.level.mobjs[mo].tics = 1 + (doom.random.next_p() as i32 % tics);
    }
    if (flags & MF_COUNTKILL) != 0 {
        doom.level.totalkills = doom.level.totalkills + 1;
    }
    if (flags & MF_COUNTITEM) != 0 {
        doom.level.totalitems = doom.level.totalitems + 1;
    }
}

// ANG45 * (angle/45), as the C code computes a thing's
// facing from its map angle.
fn angle_from_mapthing(angle: i32) -> Angle {
    let steps = angle / 45;
    (steps as u32).wrapping_mul(ANG45)
}

// P_SpawnPlayer: player number is mthing.doomednum - 1.
// Spawns MT_PLAYER, sets players[p].mo, health,
// viewheight, the G_PlayerReborn weapon/ammo defaults when
// the player is being (re)born, sets up the weapon
// psprites, and adds Thinker::Player(p).
pub fn spawn_player(doom: &mut Doom, mthing: &MapThing) {
    if mthing.doomednum == 0 {
        return;
    }
    let p = (mthing.doomednum - 1) as usize;
    if p >= 4 {
        return;
    }
    // Not playing?
    if !doom.game.player_in_game[p] {
        return;
    }
    if doom.game.players[p].state == PlayerState::Reborn {
        // G_PlayerReborn defaults (frags / kill / item /
        // secret counts are preserved by the C code and are
        // not touched here).
        doom.game.players[p].health = 100;
        doom.game.players[p].readyweapon = WeaponType::Pistol;
        doom.game.players[p].pendingweapon = WeaponType::Pistol;
        let mut w: usize = 0;
        while w < 9 {
            doom.game.players[p].weaponowned[w] = false;
            w = w + 1;
        }
        doom.game.players[p].weaponowned[WeaponType::Fist.as_usize()] = true;
        doom.game.players[p].weaponowned[WeaponType::Pistol.as_usize()] = true;
        let mut a: usize = 0;
        while a < 4 {
            doom.game.players[p].ammo[a] = 0;
            doom.game.players[p].maxammo[a] = MAXAMMO[a];
            a = a + 1;
        }
        doom.game.players[p].ammo[0] = 50;
        doom.game.players[p].usedown = true;
        doom.game.players[p].attackdown = true;
        doom.game.players[p].state = PlayerState::Live;
    }
    let x = mthing.x << FRACBITS;
    let y = mthing.y << FRACBITS;
    let mo = spawn_mobj(doom, x, y, ONFLOORZ, MobjType::Player);
    // Set color translations for player sprites (p > 0).
    if p > 0 {
        doom.level.mobjs[mo].flags |= (p as i32) << MF_TRANSSHIFT;
    }
    doom.level.mobjs[mo].angle = angle_from_mapthing(mthing.angle);
    doom.level.mobjs[mo].player = Some(p);
    doom.level.mobjs[mo].health = doom.game.players[p].health;
    doom.game.players[p].mo = Some(mo);
    doom.game.players[p].state = PlayerState::Live;
    doom.game.players[p].refire = 0;
    doom.game.players[p].message_len = 0;
    doom.game.players[p].damagecount = 0;
    doom.game.players[p].bonuscount = 0;
    doom.game.players[p].extralight = 0;
    doom.game.players[p].fixedcolormap = 0;
    doom.game.players[p].viewheight = VIEWHEIGHT;
    // Setup gun psprite.
    setup_psprites(doom, p);
    let _ = add_thinker(doom, Thinker::Player(p));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doom::Doom;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    #[test]
    fn e1m1_load_counts() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        setup_level(&mut doom, 1, 1, 1, Skill::Medium);
        // Exact counts from the registered DOOM.WAD E1M1
        // lumps (verified against the lump directory, in
        // order: THINGS 1380, LINEDEFS 6650, SIDEDEFS
        // 19440, VERTEXES 1868, SEGS 8784, SSECTORS 948,
        // NODES 6608, SECTORS 2210, REJECT 904).
        assert_eq!(doom.level.vertexes.len(), 467);
        assert_eq!(doom.level.lines.len(), 475);
        assert_eq!(doom.level.sides.len(), 648);
        assert_eq!(doom.level.sectors.len(), 85);
        assert_eq!(doom.level.subsectors.len(), 237);
        assert_eq!(doom.level.segs.len(), 732);
        assert_eq!(doom.level.nodes.len(), 236);
        // REJECT is 904 bytes; the (85*85+7)/8 = 904
        // minimum is exactly met, so no padding is added.
        assert_eq!(doom.level.reject.len(), 904);
        // Blockmap: header says the map spans blocks;
        // every block has a line list.
        assert!(doom.level.blockmap.width > 0);
        assert!(doom.level.blockmap.height > 0);
        assert_eq!(
            doom.level.blockmap.lines.len(),
            (doom.level.blockmap.width * doom.level.blockmap.height) as usize
        );
        assert_eq!(
            doom.level.blockmap.links.len(),
            doom.level.blockmap.lines.len()
        );
        // Every subsector resolved a sector; every sector
        // got lines from group_lines.
        let mut i: usize = 0;
        while i < doom.level.subsectors.len() {
            assert!(doom.level.subsectors[i].sector < doom.level.sectors.len());
            i = i + 1;
        }
        let mut s: usize = 0;
        while s < doom.level.sectors.len() {
            assert!(!doom.level.sectors[s].lines.is_empty());
            s = s + 1;
        }
        assert_eq!(doom.level.leveltime, 0);
        assert!(doom.level.totalkills > 0);
        assert!(doom.level.totalitems > 0);
        // Exact totals at Medium skill (skill filter +
        // MOBJINFO COUNTKILL / COUNTITEM flags).
        assert_eq!(doom.level.totalkills, 6);
        assert_eq!(doom.level.totalitems, 37);
    }

    #[test]
    fn e1m1_player_start() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        setup_level(&mut doom, 1, 1, 1, Skill::Medium);
        // E1M1 player 1 start thing: (1056, -3616), angle 90.
        let mo = match doom.game.players[0].mo {
            Some(m) => m,
            None => panic!("player 1 mobj not spawned"),
        };
        assert_eq!(doom.level.mobjs[mo].x, 1056 << FRACBITS);
        assert_eq!(doom.level.mobjs[mo].y, -3616 << FRACBITS);
        assert_eq!(doom.level.mobjs[mo].angle, ANG45 * 2);
        assert!(doom.level.mobjs[mo].mobj_type == MobjType::Player);
        assert_eq!(doom.game.players[0].health, 100);
        assert_eq!(doom.game.players[0].viewheight, VIEWHEIGHT);
        assert!(doom.game.players[0].state == PlayerState::Live);
    }

    #[test]
    fn missing_map_leaves_empty_level() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        setup_level(&mut doom, 5, 1, 1, Skill::Medium);
        // The test WAD is registered Doom (episodes 1-3
        // only); E5M1 does not exist, so the level stays
        // empty instead of failing.
        assert_eq!(doom.level.vertexes.len(), 0);
        assert_eq!(doom.level.lines.len(), 0);
        assert_eq!(doom.level.mobjs.len(), 0);
    }

    #[test]
    fn lump_readers_are_little_endian() {
        let data: [u8; 4] = [0x34, 0x12, 0x80, 0xff];
        assert_eq!(lump_i16(&data, 0), 0x1234);
        assert_eq!(lump_i16(&data, 2), -128);
        assert_eq!(lump_u16(&data, 2), 0xff80);
        assert_eq!(lump_i16(&data, 3), 0);
        assert_eq!(lump_u16(&data, 99), 0);
    }
}
