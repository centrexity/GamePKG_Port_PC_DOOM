// Map data structures and the per-level state (p_setup / r_defs.h /
// doomdata.h).
//
// All map data lives in `Level`, owned by `Doom` (doom.rs). The
// loading functions (P_Load*) live in p_setup.rs; the BSP point
// lookup is implemented here. Texture references are NAMES
// ([u8; 8]), not indices â€” the C code resolves them to texture
// numbers at load via R_TextureNumForName, but the renderer owns
// texture numbers (Phase 4); the sim only ever compares names
// (switches), so names are stored.

use crate::fixed::{fixed_mul, FRACBITS, FRACUNIT};
use crate::p_mobj::Mobj;
use crate::p_tick::Thinker;

pub struct MapThing {
    pub x: i32,
    pub y: i32,
    pub angle: i32,
    pub doomednum: i32,
    pub options: i32,
}

impl MapThing {
    pub fn new() -> MapThing {
        MapThing {
            x: 0,
            y: 0,
            angle: 0,
            doomednum: 0,
            options: 0,
        }
    }
}

impl Clone for MapThing {
    fn clone(&self) -> MapThing {
        *self
    }
}

impl Copy for MapThing {}

pub struct Vertex {
    pub x: i32,
    pub y: i32,
}

impl Clone for Vertex {
    fn clone(&self) -> Vertex {
        *self
    }
}

impl Copy for Vertex {}

pub enum SlopeType {
    HORIZONTAL,
    VERTICAL,
    POSITIVE,
    NEGATIVE,
}

impl Clone for SlopeType {
    fn clone(&self) -> SlopeType {
        *self
    }
}

impl Copy for SlopeType {}

impl PartialEq for SlopeType {
    fn eq(&self, other: &SlopeType) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for SlopeType {}

pub struct Line {
    pub v1: usize,
    pub v2: usize,
    pub dx: i32,
    pub dy: i32,
    pub flags: i32,
    pub special: i32,
    pub tag: i32,
    pub sidenum: [i32; 2],
    pub bbox: [i32; 4],
    pub slopetype: SlopeType,
    pub frontsector: usize,
    pub backsector: Option<usize>,
    pub validcount: i32,
}

pub struct Side {
    pub textureoffset: i32,
    pub rowoffset: i32,
    pub toptexture: [u8; 8],
    pub bottomtexture: [u8; 8],
    pub midtexture: [u8; 8],
    // Texture numbers resolved from the names at level load
    // (r_data::resolve_level_textures); -1 means no texture
    // (the C code stores a 0 / "-" name, which resolves to
    // texture 0 / -1 respectively â€” the guest uses -1 as the
    // no-texture sentinel, matching r_data's lookup).
    pub toptexture_num: i32,
    pub bottomtexture_num: i32,
    pub midtexture_num: i32,
    pub sector: usize,
}

pub struct Sector {
    pub floorheight: i32,
    pub ceilingheight: i32,
    pub floorpic: [u8; 8],
    pub ceilingpic: [u8; 8],
    // Flat numbers resolved from the names at level load
    // (r_data::resolve_level_textures); -1 means unresolved.
    pub floorpic_num: i32,
    pub ceilingpic_num: i32,
    pub lightlevel: i32,
    pub special: i32,
    pub tag: i32,
    pub soundtraversed: i32,
    pub soundtarget: Option<usize>,
    pub blockbox: [i32; 4],
    pub validcount: i32,
    pub thinglist: Vec<usize>,
    pub specialdata: Option<usize>,
    pub lines: Vec<usize>,
}

pub struct Subsector {
    pub sector: usize,
    pub firstseg: usize,
    pub numsegs: usize,
}

pub struct Seg {
    pub v1: usize,
    pub v2: usize,
    pub angle: u32,
    pub linedef: usize,
    pub side: i32,
    pub offset: i32,
}

pub struct Node {
    pub x: i32,
    pub y: i32,
    pub dx: i32,
    pub dy: i32,
    pub bbox: [[i32; 4]; 2],
    pub children: [u16; 2],
}

pub struct Blockmap {
    pub orgx: i32,
    pub orgy: i32,
    pub width: i32,
    pub height: i32,
    pub lines: Vec<Vec<usize>>,
    pub links: Vec<Vec<usize>>,
}

pub const MAPBLOCKUNITS: i32 = 128;
pub const MAPBLOCKSIZE: i32 = MAPBLOCKUNITS * FRACUNIT;
pub const MAPBLOCKSHIFT: i32 = FRACBITS + 7;
pub const MAPBMASK: i32 = MAPBLOCKSIZE - 1;
pub const MAPBTOFRAC: i32 = MAPBLOCKSHIFT - FRACBITS;
// MELEERANGE (p_local.h): the attack range of a punch /
// chainsaw swing. P_LineAttack / P_AimLineAttack store
// their range in Level.attackrange; P_SpawnPuff switches
// to S_PUFF3 when it equals MELEERANGE.
pub const MELEERANGE: i32 = 64 * FRACUNIT;

// NF_SUBSECTOR: a node child with this bit set is a subsector
// index (low 15 bits), not another node.
pub const NF_SUBSECTOR: u16 = 0x8000;

pub fn block_index(level: &Level, bx: i32, by: i32) -> Option<usize> {
    if bx < 0 || by < 0 || bx >= level.blockmap.width || by >= level.blockmap.height {
        return None;
    }
    Some((by * level.blockmap.width + bx) as usize)
}

// Button (button_t, p_spec.h / p_switch.c): a pressed
// switch that reverts to its original texture after
// BUTTONTIME (35) tics. C keeps a global buttonlist[16]
// zeroed at level load; the guest stores the same 16
// slots in Level so a fresh Level starts empty. `where_`
// is 0 top, 1 middle, 2 bottom; `btexture` is the
// ORIGINAL texture to restore; `sector` is the line's
// front sector, whose sound origin the revert sound
// plays at (C stores &line->frontsector->soundorg).
pub struct Button {
    pub line: Option<usize>,
    pub where_: u8,
    pub btexture: [u8; 8],
    pub btimer: i32,
    pub sector: usize,
}

impl Button {
    pub fn new() -> Button {
        Button {
            line: None,
            where_: 0,
            btexture: [0; 8],
            btimer: 0,
            sector: 0,
        }
    }
}

impl Clone for Button {
    fn clone(&self) -> Button {
        *self
    }
}

impl Copy for Button {}

pub struct Level {
    pub vertexes: Vec<Vertex>,
    pub lines: Vec<Line>,
    pub sides: Vec<Side>,
    pub sectors: Vec<Sector>,
    pub subsectors: Vec<Subsector>,
    pub segs: Vec<Seg>,
    pub nodes: Vec<Node>,
    pub blockmap: Blockmap,
    pub reject: Vec<u8>,
    pub mobjs: Vec<Mobj>,
    pub thinkers: Vec<Thinker>,
    pub leveltime: i32,
    pub totalkills: i32,
    pub totalitems: i32,
    pub totalsecret: i32,
    pub validcount: i32,
    pub floatok: bool,
    pub tmfloorz: i32,
    pub tmceilingz: i32,
    pub ceilingline: Option<usize>,
    pub linetarget: Option<usize>,
    pub attackrange: i32,
    pub spechit: [Option<usize>; 20],
    pub numspechit: i32,
    pub opentop: i32,
    pub openbottom: i32,
    pub openrange: i32,
    pub lowfloor: i32,
    pub itemrespawnque: [MapThing; 128],
    pub itemrespawntime: [i32; 128],
    pub iquehead: usize,
    pub iquetail: usize,
    // Pressed switches awaiting their 35-tic revert
    // (button_t buttonlist[16], p_spec.h).
    pub buttons: [Button; 16],
}

impl Level {
    pub fn new() -> Level {
        Level {
            vertexes: Vec::new(),
            lines: Vec::new(),
            sides: Vec::new(),
            sectors: Vec::new(),
            subsectors: Vec::new(),
            segs: Vec::new(),
            nodes: Vec::new(),
            blockmap: Blockmap {
                orgx: 0,
                orgy: 0,
                width: 0,
                height: 0,
                lines: Vec::new(),
                links: Vec::new(),
            },
            reject: Vec::new(),
            mobjs: Vec::new(),
            thinkers: Vec::new(),
            leveltime: 0,
            totalkills: 0,
            totalitems: 0,
            totalsecret: 0,
            validcount: 0,
            floatok: false,
            tmfloorz: 0,
            tmceilingz: 0,
            ceilingline: None,
            linetarget: None,
            attackrange: 0,
            spechit: [None; 20],
            numspechit: 0,
            opentop: 0,
            openbottom: 0,
            openrange: 0,
            lowfloor: 0,
            itemrespawnque: [MapThing::new(); 128],
            itemrespawntime: [0; 128],
            iquehead: 0,
            iquetail: 0,
            buttons: [Button::new(); 16],
        }
    }
}

// R_PointOnSide (r_main.c): which side of a node's partition line
// the point (x, y) lies on. Returns 0 (front) or 1 (back). This is
// the side test R_PointInSubsector actually calls; it shares the
// cross-product sign convention of P_PointOnDivlineSide
// (p_maputl.c) â€” right < left is the front side â€” but shifts the
// node deltas by FRACBITS instead of shifting both operands by 8,
// so it is implemented inline here rather than depending on
// p_maputl (and the contract's "P_PointOnLineSide" paraphrase
// notwithstanding, a node partition line is not a Line).
fn point_on_node_side(x: i32, y: i32, node: &Node) -> usize {
    if node.dx == 0 {
        if x <= node.x {
            if node.dy > 0 {
                return 1;
            }
            return 0;
        }
        if node.dy < 0 {
            return 1;
        }
        return 0;
    }
    if node.dy == 0 {
        if y <= node.y {
            if node.dx < 0 {
                return 1;
            }
            return 0;
        }
        if node.dx > 0 {
            return 1;
        }
        return 0;
    }
    let dx = x - node.x;
    let dy = y - node.y;
    // Try to quickly decide by looking at sign bits.
    if ((node.dy ^ node.dx ^ dx ^ dy) as u32 & 0x8000_0000) != 0 {
        if ((node.dy ^ dx) as u32 & 0x8000_0000) != 0 {
            // (left is negative)
            return 1;
        }
        return 0;
    }
    let left = fixed_mul(node.dy >> FRACBITS, dx);
    let right = fixed_mul(dy, node.dx >> FRACBITS);
    if right < left {
        // front side
        0
    } else {
        // back side
        1
    }
}

// R_PointInSubsector (r_main.c): BSP walk from the last node,
// descending to the child on the point's side of each node's
// partition line until a child has NF_SUBSECTOR set, then
// returning the subsector index (child & !NF_SUBSECTOR). With
// no nodes (degenerate map) return 0, the single subsector.
pub fn point_in_subsector(level: &Level, x: i32, y: i32) -> usize {
    if level.nodes.is_empty() {
        return 0;
    }
    let mut nodenum: usize = level.nodes.len() - 1;
    while (nodenum as u16 & NF_SUBSECTOR) == 0 {
        let node = &level.nodes[nodenum];
        let side = point_on_node_side(x, y, node);
        nodenum = node.children[side] as usize;
    }
    (nodenum as u16 & !NF_SUBSECTOR) as usize
}
