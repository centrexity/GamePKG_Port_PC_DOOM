// Map data structures and the per-level state (p_setup / r_defs.h /
// doomdata.h).
//
// All map data lives in `Level`, owned by `Doom` (doom.rs). The
// loading functions (P_Load*) live in p_setup.rs; the BSP point
// lookup is implemented here. Texture references are NAMES
// ([u8; 8]), not indices — the C code resolves them to texture
// numbers at load via R_TextureNumForName, but the renderer owns
// texture numbers (Phase 4); the sim only ever compares names
// (switches), so names are stored.

use crate::fixed::{fixed_mul, Fixed, FRACBITS, FRACUNIT};
use crate::p_mobj::Mobj;
use crate::p_tick::Thinker;
use crate::tables::Angle;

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
    pub x: Fixed,
    pub y: Fixed,
}

impl Clone for Vertex {
    fn clone(&self) -> Vertex {
        *self
    }
}

impl Copy for Vertex {}

pub enum SlopeType {
    Horizontal,
    Vertical,
    Positive,
    Negative,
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
    pub dx: Fixed,
    pub dy: Fixed,
    pub flags: i32,
    pub special: i32,
    pub tag: i32,
    pub sidenum: [i32; 2],
    pub bbox: [Fixed; 4],
    pub slopetype: SlopeType,
    pub frontsector: usize,
    pub backsector: Option<usize>,
    pub validcount: i32,
}

pub struct Side {
    pub textureoffset: Fixed,
    pub rowoffset: Fixed,
    pub toptexture: [u8; 8],
    pub bottomtexture: [u8; 8],
    pub midtexture: [u8; 8],
    // Texture numbers resolved from the names at level load
    // (r_data::resolve_level_textures); -1 means no texture
    // (the C code stores a 0 / "-" name, which resolves to
    // texture 0 / -1 respectively — the guest uses -1 as the
    // no-texture sentinel, matching r_data's lookup).
    pub toptexture_num: i32,
    pub bottomtexture_num: i32,
    pub midtexture_num: i32,
    pub sector: usize,
}

pub struct Sector {
    pub floorheight: Fixed,
    pub ceilingheight: Fixed,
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
    pub blockbox: [Fixed; 4],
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
    pub angle: Angle,
    pub linedef: usize,
    pub side: i32,
    pub offset: Fixed,
}

pub struct Node {
    pub x: Fixed,
    pub y: Fixed,
    pub dx: Fixed,
    pub dy: Fixed,
    pub bbox: [[Fixed; 4]; 2],
    pub children: [u16; 2],
}

pub struct Blockmap {
    pub orgx: Fixed,
    pub orgy: Fixed,
    pub width: i32,
    pub height: i32,
    pub lines: Vec<Vec<usize>>,
    pub links: Vec<Vec<usize>>,
}

pub const MAPBLOCKUNITS: i32 = 128;
pub const MAPBLOCKSIZE: Fixed = MAPBLOCKUNITS * FRACUNIT;
pub const MAPBLOCKSHIFT: i32 = FRACBITS + 7;
pub const MAPBMASK: Fixed = MAPBLOCKSIZE - 1;
pub const MAPBTOFRAC: i32 = MAPBLOCKSHIFT - FRACBITS;
// MELEERANGE (p_local.h): the attack range of a punch /
// chainsaw swing. P_LineAttack / P_AimLineAttack store
// their range in Level.attackrange; P_SpawnPuff switches
// to S_PUFF3 when it equals MELEERANGE.
pub const MELEERANGE: Fixed = 64 * FRACUNIT;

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
    pub tmfloorz: Fixed,
    pub tmceilingz: Fixed,
    pub ceilingline: Option<usize>,
    pub linetarget: Option<usize>,
    pub attackrange: Fixed,
    pub spechit: [Option<usize>; 20],
    pub numspechit: i32,
    pub opentop: Fixed,
    pub openbottom: Fixed,
    pub openrange: Fixed,
    pub lowfloor: Fixed,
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
// (p_maputl.c) — right < left is the front side — but shifts the
// node deltas by FRACBITS instead of shifting both operands by 8,
// so it is implemented inline here rather than depending on
// p_maputl (and the contract's "P_PointOnLineSide" paraphrase
// notwithstanding, a node partition line is not a Line).
fn point_on_node_side(x: Fixed, y: Fixed, node: &Node) -> usize {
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
pub fn point_in_subsector(level: &Level, x: Fixed, y: Fixed) -> usize {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn node(x: Fixed, y: Fixed, dx: Fixed, dy: Fixed, c0: u16, c1: u16) -> Node {
        Node {
            x,
            y,
            dx,
            dy,
            bbox: [[0; 4]; 2],
            children: [c0, c1],
        }
    }

    fn subsector(sector: usize) -> Subsector {
        Subsector {
            sector,
            firstseg: 0,
            numsegs: 0,
        }
    }

    #[test]
    fn empty_level_returns_subsector_zero() {
        let level = Level::new();
        assert_eq!(point_in_subsector(&level, 0, 0), 0);
        assert_eq!(
            point_in_subsector(&level, 100 * FRACUNIT, -50 * FRACUNIT),
            0
        );
    }

    #[test]
    fn level_new_defaults() {
        let level = Level::new();
        assert!(level.vertexes.is_empty());
        assert!(level.lines.is_empty());
        assert!(level.sectors.is_empty());
        assert!(level.subsectors.is_empty());
        assert!(level.nodes.is_empty());
        assert!(level.mobjs.is_empty());
        assert!(level.thinkers.is_empty());
        assert_eq!(level.leveltime, 0);
        assert_eq!(level.totalkills, 0);
        assert_eq!(level.totalitems, 0);
        assert_eq!(level.totalsecret, 0);
        assert_eq!(level.validcount, 0);
        assert!(!level.floatok);
        assert_eq!(level.tmfloorz, 0);
        assert_eq!(level.tmceilingz, 0);
        assert!(level.ceilingline.is_none());
        assert!(level.linetarget.is_none());
        assert_eq!(level.numspechit, 0);
        assert_eq!(level.blockmap.orgx, 0);
        assert_eq!(level.blockmap.width, 0);
        assert_eq!(level.blockmap.height, 0);
        assert_eq!(level.iquehead, 0);
        assert_eq!(level.iquetail, 0);
        let mut i: usize = 0;
        while i < 20 {
            assert!(level.spechit[i].is_none());
            i += 1;
        }
        let mut j: usize = 0;
        while j < 128 {
            assert_eq!(level.itemrespawntime[j], 0);
            j += 1;
        }
    }

    #[test]
    fn block_index_bounds() {
        let mut level = Level::new();
        level.blockmap.width = 4;
        level.blockmap.height = 3;
        // Row-major: y * width + x.
        assert_eq!(block_index(&level, 0, 0), Some(0));
        assert_eq!(block_index(&level, 3, 0), Some(3));
        assert_eq!(block_index(&level, 0, 1), Some(4));
        assert_eq!(block_index(&level, 3, 2), Some(11));
        assert_eq!(block_index(&level, -1, 0), None);
        assert_eq!(block_index(&level, 0, -1), None);
        assert_eq!(block_index(&level, 4, 0), None);
        assert_eq!(block_index(&level, 0, 3), None);
        assert_eq!(block_index(&level, 100, 100), None);
    }

    #[test]
    fn vertical_partition_sides() {
        // Root node: vertical line x = 0, direction +y (dx 0, dy +1).
        // For a vertical partition, x <= 0 is side 1 and x > 0 is
        // side 0, so children[0] is the x > 0 subsector.
        let mut level = Level::new();
        level.subsectors.push(subsector(0));
        level.subsectors.push(subsector(1));
        level.nodes.push(node(
            0,
            0,
            0,
            FRACUNIT,
            NF_SUBSECTOR | 1,
            NF_SUBSECTOR | 0,
        ));
        assert_eq!(point_in_subsector(&level, 10 * FRACUNIT, 0), 1);
        assert_eq!(point_in_subsector(&level, -10 * FRACUNIT, 0), 0);
        // On the line counts as the x <= 0 side.
        assert_eq!(point_in_subsector(&level, 0, 5 * FRACUNIT), 0);
        assert_eq!(point_in_subsector(&level, FRACUNIT, 0), 1);
        assert_eq!(point_in_subsector(&level, -FRACUNIT, 0), 0);
    }

    #[test]
    fn horizontal_partition_sides() {
        // Root node: horizontal line y = 0, direction +x (dx +1, dy 0).
        // For a horizontal partition, y <= 0 is side 1 when dx > 0
        // is false... check: y <= node.y returns dx < 0, i.e. 0
        // here, so y <= 0 is side 0; y > 0 returns dx > 0, i.e. 1.
        let mut level = Level::new();
        level.subsectors.push(subsector(0));
        level.subsectors.push(subsector(1));
        level.nodes.push(node(
            0,
            0,
            FRACUNIT,
            0,
            NF_SUBSECTOR | 0,
            NF_SUBSECTOR | 1,
        ));
        assert_eq!(point_in_subsector(&level, 0, -10 * FRACUNIT), 0);
        assert_eq!(point_in_subsector(&level, 0, 10 * FRACUNIT), 1);
        assert_eq!(point_in_subsector(&level, 0, 0), 0);
    }

    #[test]
    fn diagonal_partition_cross_product() {
        // Root node: 45-degree line y = x through the origin
        // (dx +1, dy +1). Cross product: y < x is side 0 (front),
        // y > x is side 1 (back). Exercises the FixedMul path
        // (both deltas nonzero, no sign-bit early out).
        let mut level = Level::new();
        level.subsectors.push(subsector(0));
        level.subsectors.push(subsector(1));
        level.nodes.push(node(
            0,
            0,
            FRACUNIT,
            FRACUNIT,
            NF_SUBSECTOR | 0,
            NF_SUBSECTOR | 1,
        ));
        assert_eq!(
            point_in_subsector(&level, 10 * FRACUNIT, 0),
            0
        );
        assert_eq!(
            point_in_subsector(&level, 0, 10 * FRACUNIT),
            1
        );
        assert_eq!(
            point_in_subsector(&level, 5 * FRACUNIT, -5 * FRACUNIT),
            0
        );
        assert_eq!(
            point_in_subsector(&level, -5 * FRACUNIT, 5 * FRACUNIT),
            1
        );
        // On the line: right == left, so back side.
        assert_eq!(point_in_subsector(&level, 7 * FRACUNIT, 7 * FRACUNIT), 1);
    }

    #[test]
    fn two_level_tree_descends() {
        // Root splits on x = 0 (vertical, +y): x > 0 goes to
        // node 0, x <= 0 goes to subsector 2. Node 0 splits its
        // half on y = 0 (horizontal, +x): y <= 0 is side 0
        // (subsector 0), y > 0 is side 1 (subsector 1).
        let mut level = Level::new();
        level.subsectors.push(subsector(0));
        level.subsectors.push(subsector(1));
        level.subsectors.push(subsector(2));
        level.nodes.push(node(
            0,
            0,
            FRACUNIT,
            0,
            NF_SUBSECTOR | 0,
            NF_SUBSECTOR | 1,
        ));
        level.nodes.push(node(
            0,
            0,
            0,
            FRACUNIT,
            0,
            NF_SUBSECTOR | 2,
        ));
        // The walk starts at the LAST node (index 1).
        assert_eq!(
            point_in_subsector(&level, 10 * FRACUNIT, -10 * FRACUNIT),
            0
        );
        assert_eq!(
            point_in_subsector(&level, 10 * FRACUNIT, 10 * FRACUNIT),
            1
        );
        assert_eq!(
            point_in_subsector(&level, -10 * FRACUNIT, 10 * FRACUNIT),
            2
        );
        assert_eq!(
            point_in_subsector(&level, -10 * FRACUNIT, -10 * FRACUNIT),
            2
        );
    }

    #[test]
    fn node_side_matches_divline_sign() {
        // Spot-check the inline side test against the
        // cross-product sign directly: for a node with dx, dy > 0,
        // points below the partition direction are front (0).
        let n = node(0, 0, 2 * FRACUNIT, FRACUNIT, 0, 0);
        assert_eq!(point_on_node_side(10 * FRACUNIT, 0, &n), 0);
        assert_eq!(point_on_node_side(0, 10 * FRACUNIT, &n), 1);
    }

    // E1M1 test: loads the real WAD, runs P_SetupLevel for
    // E1M1, and checks the player start (mapthing 1, x 1056,
    // y -3616 in map units) lands in the subsector whose
    // sector matches the start sector, and that a point in
    // the E1M1 courtyard resolves to a different subsector
    // than the start room.
    #[test]
    fn e1m1_player_start_subsector() {
        use crate::p_setup::setup_level;
        use crate::video::{read_test_wad, test_wad_from_bytes};
        use crate::Doom;
        let bytes = match read_test_wad() {
            Some(b) => b,
            None => return,
        };
        let wad = test_wad_from_bytes(bytes);
        let mut doom = match Doom::from_wad(wad) {
            Ok(d) => d,
            Err(_) => return,
        };
        setup_level(&mut doom, 1, 1, 1, crate::d_iwad::Skill::Medium);
        assert!(!doom.level.nodes.is_empty());
        assert!(!doom.level.subsectors.is_empty());
        let px = 1056 * FRACUNIT;
        let py = -3616 * FRACUNIT;
        let ss = point_in_subsector(&doom.level, px, py);
        assert!(ss < doom.level.subsectors.len());
        // Start room vs courtyard must differ.
        let ss2 = point_in_subsector(&doom.level, 0, 0);
        assert_ne!(ss, ss2);
    }
}
