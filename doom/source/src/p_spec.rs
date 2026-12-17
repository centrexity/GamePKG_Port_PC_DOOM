// Specials (p_spec.h / p_doors.c / p_floor.c / p_ceilng.c /
// p_plats.c / p_lights.c / p_switch.c / p_telept.c).
//
// Sector references are `usize` sector indices, line references
// are `usize` line indices. The thinker list owns these structs
// by value (see p_tick.rs); there are no separate special lists
// and no thinker field on any struct. All fields are `pub`.
// Manual Clone/Copy everywhere (no #[derive]).
//
// Deviations from the C code (contract wins where it differs):
// - Texture references are NAMES ([u8; 8]), not texture numbers
//   â€” the renderer owns texture numbers (Phase 4); the sim only
//   compares names (switches, floor pics). See p_mapdata.rs.
// - raiseToTexture (EV_DoFloor): the C code takes the minimum
//   bottom-texture height around the sector, read from the
//   renderer's texture table (r_data::texture_height) since
//   Phase 4; see the RaiseToTexture arm of ev_do_floor.
// - Buttons (P_StartButton / the 35-tic switch revert):
//   Level.buttons holds the 16 button_t slots (see
//   p_mapdata.rs); change_switch_texture starts one on a
//   use_again swap and update_specials counts them down
//   and restores the original texture at zero, as in
//   P_UpdateSpecials. (One C quirk is NOT carried over:
//   P_StartButton I_Errors when all 16 slots are busy â€”
//   the guest silently skips the new button instead of
//   crashing the game.)
// - Flat/texture animation (P_UpdateSpecials): the
//   translation tables live in rdata (Phase 4 renderer
//   state) and the anim list in rdata.anims, built once
//   at startup by init_pic_anims (C: P_InitPicAnims,
//   from P_Init). update_specials cycles them from
//   leveltime each tic. The scrolling-line list is not
//   stored either (no Level field), so update_specials
//   rescans the lines each tic â€” same observable effect.
// - Level timer (-TIMER): no timelimit storage exists in Game
//   or Level, so P_SpawnSpecials skips it.
// - EV_DoDonut overrun: the vanilla magic values are flat
//   NUMBERS, unrepresentable as flat names; a missing s3 sector
//   uses floor height 0 and an empty floor pic.
// - No MAXCEILINGS / MAXPLATS caps: the thinker Vec grows; the
//   C code errors when the fixed arrays fill.
// - Secret exit: Game.secretexit is set true by the secret
//   exit specials (51, 124) and false by the normal exits
//   (11, 52), as in G_ExitLevel / G_SecretExitLevel; the
//   intermission (Phase 5) reads it to pick the next map.
// - EV_VerticalDoor on a specialdata that is neither a door nor
//   a plat: vanilla writes through the aliased field anyway;
//   the guest leaves it alone.
// - P_FindNextHighestFloor: no 22-adjoining-sector crash
//   emulation; heights are collected in a Vec.
// - Sound calls are Phase 5: wired in (door / plat / floor /
//   ceiling / switch / teleport sounds, per the C sources).
//
// Cross-module API (p_enemy.rs call sites): the enemy code
// calls `do_door(doom, tag, DoorType::...)` and
// `do_floor(doom, tag, FloorType::...)` â€” tag-based, because
// vanilla's A_BossDeath / A_KeenDie pass a junk line whose
// only set field is the tag (666/667). The line-based
// EV_DoDoor / EV_DoFloor delegate to the same tag cores.
// The enums are named DoorType / FloorType (etc.) to match
// those call sites. (The Wave 2 follow-up asked for DoorKind
// / FloorKind, but the live p_enemy.rs call sites use DoorType
// / FloorType, so those are the names provided, per the
// follow-up's own instruction to match what p_enemy.rs
// actually calls.) use_special_line returns bool per the C
// code (true unless an early return rejects the use); the
// callers in this tree use it as a statement except
// p_enemy.rs P_Move, which uses the return value for its
// "door opened" test.

use crate::doom::Doom;
use crate::fixed::{FRACUNIT};
use crate::g_game::{GameAction, TICRATE};
use crate::info::{CardType, MobjType};
use crate::p_map::{change_sector, teleport_move};
use crate::p_mapdata::{Button, Level};
use crate::p_mobj::{spawn_mobj, MF_MISSILE};
use crate::p_tick::{add_thinker, Thinker};
use crate::r_data::{flat_num_for_name, texture_height, texture_num_for_name};
use crate::r_defs::Anim;
use crate::sounds::SfxId;
use crate::tables::{fine_cosine, fine_sine};

// Line flags (doomdata.h).
pub const ML_BLOCKING: i32 = 1;
pub const ML_TWOSIDED: i32 = 4;
pub const ML_SECRET: i32 = 32;

// Door / floor / ceiling / plat speeds and waits (p_spec.h).
pub const VDOORSPEED: i32 = FRACUNIT * 2;
pub const VDOORWAIT: i32 = 150;
pub const FLOORSPEED: i32 = FRACUNIT;
pub const CEILSPEED: i32 = FRACUNIT;
pub const PLATWAIT: i32 = 3;
pub const PLATSPEED: i32 = FRACUNIT;
pub const GLOWSPEED: i32 = 8;
pub const STROBEBRIGHT: i32 = 5;
pub const FASTDARK: i32 = 15;
pub const SLOWDARK: i32 = 35;
// Switch revert time (BUTTONTIME) and the button-list
// capacity (MAXBUTTONS). The list itself lives in Level
// (p_mapdata.rs); change_switch_texture starts a button
// on a use_again swap and update_specials counts it down.
pub const BUTTONTIME: i32 = 35;
pub const MAXBUTTONS: usize = 16;

// Door types (vldoor_e in p_spec.h).
pub enum DoorType {
    NORMAL,
    CLOSE30THENOPEN,
    CLOSE,
    OPEN,
    RAISEIN5MINS,
    BLAZERAISE,
    BLAZEOPEN,
    BLAZECLOSE,
}

impl Clone for DoorType {
    fn clone(&self) -> DoorType {
        *self
    }
}

impl Copy for DoorType {}

impl PartialEq for DoorType {
    fn eq(&self, other: &DoorType) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for DoorType {}

// Floor types (floor_e in p_spec.h).
pub enum FloorType {
    LOWERFLOOR,
    LOWERFLOORTOLOWEST,
    TURBOLOWER,
    RAISEFLOOR,
    RAISEFLOORTONEAREST,
    RAISETOTEXTURE,
    LOWERANDCHANGE,
    RAISEFLOOR24,
    RAISEFLOOR24ANDCHANGE,
    RAISEFLOORCRUSH,
    RAISEFLOORTURBO,
    DONUTRAISE,
    RAISEFLOOR512,
}

impl Clone for FloorType {
    fn clone(&self) -> FloorType {
        *self
    }
}

impl Copy for FloorType {}

impl PartialEq for FloorType {
    fn eq(&self, other: &FloorType) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for FloorType {}

// Stair types (stair_e in p_spec.h).
pub enum StairType {
    BUILD8,
    TURBO16,
}

impl Clone for StairType {
    fn clone(&self) -> StairType {
        *self
    }
}

impl Copy for StairType {}

impl PartialEq for StairType {
    fn eq(&self, other: &StairType) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for StairType {}

// Ceiling types (ceiling_e in p_spec.h).
pub enum CeilingType {
    LOWERTOFLOOR,
    RAISETOHIGHEST,
    LOWERANDCRUSH,
    CRUSHANDRAISE,
    FASTCRUSHANDRAISE,
    SILENTCRUSHANDRAISE,
}

impl Clone for CeilingType {
    fn clone(&self) -> CeilingType {
        *self
    }
}

impl Copy for CeilingType {}

impl PartialEq for CeilingType {
    fn eq(&self, other: &CeilingType) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for CeilingType {}

// Plat status (plat_e in p_spec.h).
pub enum PlatStatus {
    UP,
    DOWN,
    WAITING,
    INSTASIS,
}

impl Clone for PlatStatus {
    fn clone(&self) -> PlatStatus {
        *self
    }
}

impl Copy for PlatStatus {}

impl PartialEq for PlatStatus {
    fn eq(&self, other: &PlatStatus) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for PlatStatus {}

// Plat types (plattype_e in p_spec.h).
pub enum PlatType {
    PERPETUALRAISE,
    DOWNWAITUPSTAY,
    RAISEANDCHANGE,
    RAISETONEARESTANDCHANGE,
    BLAZEDWUS,
}

impl Clone for PlatType {
    fn clone(&self) -> PlatType {
        *self
    }
}

impl Copy for PlatType {}

impl PartialEq for PlatType {
    fn eq(&self, other: &PlatType) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for PlatType {}

// T_MovePlane result (result_e in p_spec.h).
pub enum MoveResult {
    OK,
    CRUSHED,
    PASTDEST,
}

impl Clone for MoveResult {
    fn clone(&self) -> MoveResult {
        *self
    }
}

impl Copy for MoveResult {}

impl PartialEq for MoveResult {
    fn eq(&self, other: &MoveResult) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for MoveResult {}

// Vertical door (vldoor_t in p_spec.h, minus the thinker).
pub struct Door {
    pub kind: DoorType,
    pub sector: usize,
    pub topheight: i32,
    pub speed: i32,
    // 1 = up, 0 = waiting at top, -1 = down, 2 = initial wait.
    pub direction: i32,
    // Tics to wait at the top.
    pub topwait: i32,
    // When it reaches 0, start going down (or up, for the
    // raise-in-5-minutes / close-30-then-open waits).
    pub topcountdown: i32,
}

impl Door {
    pub fn new() -> Door {
        Door {
            kind: DoorType::NORMAL,
            sector: 0,
            topheight: 0,
            speed: VDOORSPEED,
            direction: 0,
            topwait: VDOORWAIT,
            topcountdown: 0,
        }
    }
}

impl Clone for Door {
    fn clone(&self) -> Door {
        *self
    }
}

impl Copy for Door {}

// Moving floor (floormove_t in p_spec.h, minus the thinker).
// `texture` is a floor-pic NAME ([u8; 8]), not a texture number.
pub struct Floor {
    pub kind: FloorType,
    pub crush: bool,
    pub sector: usize,
    pub direction: i32,
    pub newspecial: i32,
    pub texture: [u8; 8],
    pub floordestheight: i32,
    pub speed: i32,
}

impl Floor {
    pub fn new() -> Floor {
        Floor {
            kind: FloorType::LOWERFLOOR,
            crush: false,
            sector: 0,
            direction: 0,
            newspecial: 0,
            texture: [0u8; 8],
            floordestheight: 0,
            speed: FLOORSPEED,
        }
    }
}

impl Clone for Floor {
    fn clone(&self) -> Floor {
        *self
    }
}

impl Copy for Floor {}

// Moving ceiling (ceiling_t in p_spec.h, minus the thinker).
pub struct Ceiling {
    pub kind: CeilingType,
    pub sector: usize,
    pub bottomheight: i32,
    pub topheight: i32,
    pub speed: i32,
    pub crush: bool,
    // 1 = up, 0 = waiting (in stasis), -1 = down.
    pub direction: i32,
    // ID (the sector tag, used to find in-stasis ceilings).
    pub tag: i32,
    pub olddirection: i32,
}

impl Ceiling {
    pub fn new() -> Ceiling {
        Ceiling {
            kind: CeilingType::LOWERTOFLOOR,
            sector: 0,
            bottomheight: 0,
            topheight: 0,
            speed: CEILSPEED,
            crush: false,
            direction: 0,
            tag: 0,
            olddirection: 0,
        }
    }
}

impl Clone for Ceiling {
    fn clone(&self) -> Ceiling {
        *self
    }
}

impl Copy for Ceiling {}

// Elevator platform (plat_t in p_spec.h, minus the thinker).
pub struct Plat {
    pub sector: usize,
    pub speed: i32,
    pub low: i32,
    pub high: i32,
    pub wait: i32,
    pub count: i32,
    pub status: PlatStatus,
    pub oldstatus: PlatStatus,
    pub crush: bool,
    pub tag: i32,
    pub kind: PlatType,
}

impl Plat {
    pub fn new() -> Plat {
        Plat {
            sector: 0,
            speed: PLATSPEED,
            low: 0,
            high: 0,
            wait: 0,
            count: 0,
            status: PlatStatus::UP,
            oldstatus: PlatStatus::UP,
            crush: false,
            tag: 0,
            kind: PlatType::PERPETUALRAISE,
        }
    }
}

impl Clone for Plat {
    fn clone(&self) -> Plat {
        *self
    }
}

impl Copy for Plat {}

// Broken light flashing (lightflash_t in p_spec.h).
pub struct LightFlash {
    pub sector: usize,
    pub count: i32,
    pub maxlight: i32,
    pub minlight: i32,
    pub maxtime: i32,
    pub mintime: i32,
}

impl LightFlash {
    pub fn new() -> LightFlash {
        LightFlash {
            sector: 0,
            count: 0,
            maxlight: 0,
            minlight: 0,
            maxtime: 0,
            mintime: 0,
        }
    }
}

impl Clone for LightFlash {
    fn clone(&self) -> LightFlash {
        *self
    }
}

impl Copy for LightFlash {}

// Strobe light flashing (strobe_t in p_spec.h).
pub struct Strobe {
    pub sector: usize,
    pub count: i32,
    pub minlight: i32,
    pub maxlight: i32,
    pub darktime: i32,
    pub brighttime: i32,
}

impl Strobe {
    pub fn new() -> Strobe {
        Strobe {
            sector: 0,
            count: 0,
            minlight: 0,
            maxlight: 0,
            darktime: 0,
            brighttime: 0,
        }
    }
}

impl Clone for Strobe {
    fn clone(&self) -> Strobe {
        *self
    }
}

impl Copy for Strobe {}

// Glowing light (glow_t in p_spec.h).
pub struct Glow {
    pub sector: usize,
    pub minlight: i32,
    pub maxlight: i32,
    pub direction: i32,
}

impl Glow {
    pub fn new() -> Glow {
        Glow {
            sector: 0,
            minlight: 0,
            maxlight: 0,
            direction: -1,
        }
    }
}

impl Clone for Glow {
    fn clone(&self) -> Glow {
        *self
    }
}

impl Copy for Glow {}

// Firelight flicker (fireflicker_t in p_spec.h).
pub struct FireFlicker {
    pub sector: usize,
    pub count: i32,
    pub maxlight: i32,
    pub minlight: i32,
}

impl FireFlicker {
    pub fn new() -> FireFlicker {
        FireFlicker {
            sector: 0,
            count: 0,
            maxlight: 0,
            minlight: 0,
        }
    }
}

impl Clone for FireFlicker {
    fn clone(&self) -> FireFlicker {
        *self
    }
}

impl Copy for FireFlicker {}

// ----------------------------------------------------------------
// Helpers: sector neighbours, tag lookup, plane movement.
// ----------------------------------------------------------------

// Clear a sector's active-special link. Think functions call
// this themselves before returning None (the ticker drops the
// thinker, so the link must already be gone).
fn clear_specialdata(doom: &mut Doom, sector_idx: usize) {
    doom.level.sectors[sector_idx].specialdata = None;
}

// getNextSector (p_spec.c): the sector on the other side of a
// two-sided line, or None for a one-sided line.
fn get_next_sector(level: &Level, line_idx: usize, sector_idx: usize) -> Option<usize> {
    if level.lines[line_idx].flags & ML_TWOSIDED == 0 {
        return None;
    }
    if level.lines[line_idx].frontsector == sector_idx {
        return level.lines[line_idx].backsector;
    }
    Some(level.lines[line_idx].frontsector)
}

// twoSided (p_spec.c): whether the line at position `line_pos`
// in the sector's line list is two-sided.
fn two_sided(level: &Level, sector_idx: usize, line_pos: usize) -> bool {
    let line_idx = level.sectors[sector_idx].lines[line_pos];
    level.lines[line_idx].flags & ML_TWOSIDED != 0
}

// getSide's sector (p_spec.c): the sector of side `side` of the
// line at position `line_pos` in the sector's line list.
fn side_sector(level: &Level, sector_idx: usize, line_pos: usize, side: i32) -> Option<usize> {
    let line_idx = level.sectors[sector_idx].lines[line_pos];
    let sidenum = level.lines[line_idx].sidenum[side as usize];
    if sidenum < 0 {
        return None;
    }
    Some(level.sides[sidenum as usize].sector)
}

// P_FindLowestFloorSurrounding (p_spec.c).
fn find_lowest_floor_surrounding(level: &Level, sector_idx: usize) -> i32 {
    let mut floor = level.sectors[sector_idx].floorheight;
    let lines = level.sectors[sector_idx].lines.clone();
    let mut i: usize = 0;
    while i < lines.len() {
        let other = get_next_sector(level, lines[i], sector_idx);
        if let Some(o) = other {
            if level.sectors[o].floorheight < floor {
                floor = level.sectors[o].floorheight;
            }
        }
        i = i + 1;
    }
    floor
}

// P_FindHighestFloorSurrounding (p_spec.c).
fn find_highest_floor_surrounding(level: &Level, sector_idx: usize) -> i32 {
    let mut floor = -500 * FRACUNIT;
    let lines = level.sectors[sector_idx].lines.clone();
    let mut i: usize = 0;
    while i < lines.len() {
        let other = get_next_sector(level, lines[i], sector_idx);
        if let Some(o) = other {
            if level.sectors[o].floorheight > floor {
                floor = level.sectors[o].floorheight;
            }
        }
        i = i + 1;
    }
    floor
}

// P_FindNextHighestFloor (p_spec.c): the lowest surrounding
// floor height above `currentheight`, or `currentheight` when
// there is none. (No 22-sector crash emulation; see header.)
fn find_next_highest_floor(level: &Level, sector_idx: usize, currentheight: i32) -> i32 {
    let mut heights: Vec<i32> = Vec::new();
    let lines = level.sectors[sector_idx].lines.clone();
    let mut i: usize = 0;
    while i < lines.len() {
        let other = get_next_sector(level, lines[i], sector_idx);
        if let Some(o) = other {
            if level.sectors[o].floorheight > currentheight {
                heights.push(level.sectors[o].floorheight);
            }
        }
        i = i + 1;
    }
    if heights.is_empty() {
        return currentheight;
    }
    let mut min = heights[0];
    let mut i: usize = 1;
    while i < heights.len() {
        if heights[i] < min {
            min = heights[i];
        }
        i = i + 1;
    }
    min
}

// P_FindLowestCeilingSurrounding (p_spec.c).
fn find_lowest_ceiling_surrounding(level: &Level, sector_idx: usize) -> i32 {
    let mut height = i32::MAX;
    let lines = level.sectors[sector_idx].lines.clone();
    let mut i: usize = 0;
    while i < lines.len() {
        let other = get_next_sector(level, lines[i], sector_idx);
        if let Some(o) = other {
            if level.sectors[o].ceilingheight < height {
                height = level.sectors[o].ceilingheight;
            }
        }
        i = i + 1;
    }
    height
}

// P_FindHighestCeilingSurrounding (p_spec.c).
fn find_highest_ceiling_surrounding(level: &Level, sector_idx: usize) -> i32 {
    let mut height: i32 = 0;
    let lines = level.sectors[sector_idx].lines.clone();
    let mut i: usize = 0;
    while i < lines.len() {
        let other = get_next_sector(level, lines[i], sector_idx);
        if let Some(o) = other {
            if level.sectors[o].ceilingheight > height {
                height = level.sectors[o].ceilingheight;
            }
        }
        i = i + 1;
    }
    height
}

// P_FindSectorFromLineTag (p_spec.c): the next sector index
// after `start` whose tag matches the line's tag, or -1.
fn find_sector_from_line_tag(doom: &Doom, line_idx: usize, start: i32) -> i32 {
    let tag = doom.level.lines[line_idx].tag;
    find_sector_from_tag(doom, tag, start)
}

// The same lookup by tag directly. Vanilla's A_BossDeath /
// A_KeenDie pass a junk line whose only set field is the tag
// (666/667), so the public do_door / do_floor take a tag.
fn find_sector_from_tag(doom: &Doom, tag: i32, start: i32) -> i32 {
    let mut i = start + 1;
    while (i as usize) < doom.level.sectors.len() {
        if doom.level.sectors[i as usize].tag == tag {
            return i;
        }
        i = i + 1;
    }
    -1
}

// P_FindMinSurroundingLight (p_spec.c).
fn find_min_surrounding_light(level: &Level, sector_idx: usize, max: i32) -> i32 {
    let mut min = max;
    let lines = level.sectors[sector_idx].lines.clone();
    let mut i: usize = 0;
    while i < lines.len() {
        let other = get_next_sector(level, lines[i], sector_idx);
        if let Some(o) = other {
            if level.sectors[o].lightlevel < min {
                min = level.sectors[o].lightlevel;
            }
        }
        i = i + 1;
    }
    min
}

// T_MovePlane (p_floor.c): move a sector's floor (0) or ceiling
// (1) toward `dest` at `speed` in `direction` (1 up, -1 down),
// crushing via p_map::change_sector when `crush` is set.
// Exactly the C control flow, including restoring the old height
// and re-running change_sector after a crushing overshoot.
fn move_plane(
    doom: &mut Doom,
    sector_idx: usize,
    speed: i32,
    dest: i32,
    crush: bool,
    floor_or_ceiling: i32,
    direction: i32,
) -> MoveResult {
    if floor_or_ceiling == 0 {
        // FLOOR
        if direction == -1 {
            // DOWN
            if doom.level.sectors[sector_idx].floorheight.wrapping_sub(speed) < dest {
                let lastpos = doom.level.sectors[sector_idx].floorheight;
                doom.level.sectors[sector_idx].floorheight = dest;
                let flag = change_sector(doom, sector_idx, crush);
                if flag {
                    doom.level.sectors[sector_idx].floorheight = lastpos;
                    change_sector(doom, sector_idx, crush);
                }
                return MoveResult::PASTDEST;
            } else {
                let lastpos = doom.level.sectors[sector_idx].floorheight;
                doom.level.sectors[sector_idx].floorheight =
                    doom.level.sectors[sector_idx].floorheight.wrapping_sub(speed);
                let flag = change_sector(doom, sector_idx, crush);
                if flag {
                    doom.level.sectors[sector_idx].floorheight = lastpos;
                    change_sector(doom, sector_idx, crush);
                    return MoveResult::CRUSHED;
                }
            }
        } else if direction == 1 {
            // UP
            if doom.level.sectors[sector_idx].floorheight.wrapping_add(speed) > dest {
                let lastpos = doom.level.sectors[sector_idx].floorheight;
                doom.level.sectors[sector_idx].floorheight = dest;
                let flag = change_sector(doom, sector_idx, crush);
                if flag {
                    doom.level.sectors[sector_idx].floorheight = lastpos;
                    change_sector(doom, sector_idx, crush);
                }
                return MoveResult::PASTDEST;
            } else {
                let lastpos = doom.level.sectors[sector_idx].floorheight;
                doom.level.sectors[sector_idx].floorheight =
                    doom.level.sectors[sector_idx].floorheight.wrapping_add(speed);
                let flag = change_sector(doom, sector_idx, crush);
                if flag {
                    if crush {
                        return MoveResult::CRUSHED;
                    }
                    doom.level.sectors[sector_idx].floorheight = lastpos;
                    change_sector(doom, sector_idx, crush);
                    return MoveResult::CRUSHED;
                }
            }
        }
    } else {
        // CEILING
        if direction == -1 {
            // DOWN
            if doom.level.sectors[sector_idx].ceilingheight.wrapping_sub(speed) < dest {
                let lastpos = doom.level.sectors[sector_idx].ceilingheight;
                doom.level.sectors[sector_idx].ceilingheight = dest;
                let flag = change_sector(doom, sector_idx, crush);
                if flag {
                    doom.level.sectors[sector_idx].ceilingheight = lastpos;
                    change_sector(doom, sector_idx, crush);
                }
                return MoveResult::PASTDEST;
            } else {
                let lastpos = doom.level.sectors[sector_idx].ceilingheight;
                doom.level.sectors[sector_idx].ceilingheight =
                    doom.level.sectors[sector_idx].ceilingheight.wrapping_sub(speed);
                let flag = change_sector(doom, sector_idx, crush);
                if flag {
                    if crush {
                        return MoveResult::CRUSHED;
                    }
                    doom.level.sectors[sector_idx].ceilingheight = lastpos;
                    change_sector(doom, sector_idx, crush);
                    return MoveResult::CRUSHED;
                }
            }
        } else if direction == 1 {
            // UP
            if doom.level.sectors[sector_idx].ceilingheight.wrapping_add(speed) > dest {
                let lastpos = doom.level.sectors[sector_idx].ceilingheight;
                doom.level.sectors[sector_idx].ceilingheight = dest;
                let flag = change_sector(doom, sector_idx, crush);
                if flag {
                    doom.level.sectors[sector_idx].ceilingheight = lastpos;
                    change_sector(doom, sector_idx, crush);
                }
                return MoveResult::PASTDEST;
            } else {
                doom.level.sectors[sector_idx].ceilingheight =
                    doom.level.sectors[sector_idx].ceilingheight.wrapping_add(speed);
                change_sector(doom, sector_idx, crush);
            }
        }
    }
    MoveResult::OK
}

// Whether a player holds either of a key card / skull pair.
fn player_has_card(doom: &Doom, player_idx: usize, card: CardType, skull: CardType) -> bool {
    doom.game.players[player_idx].cards[card.as_usize()]
        || doom.game.players[player_idx].cards[skull.as_usize()]
}

// ----------------------------------------------------------------
// Spawn helpers (internal; same names as the C P_Spawn* / EV
// creation code, with sector/line indices instead of pointers).
// Each adds the thinker and links the sector's specialdata.
// ----------------------------------------------------------------

fn spawn_door(
    doom: &mut Doom,
    sector_idx: usize,
    kind: DoorType,
    topheight: i32,
    speed: i32,
    direction: i32,
) -> usize {
    let mut door = Door::new();
    door.kind = kind;
    door.sector = sector_idx;
    door.topheight = topheight;
    door.speed = speed;
    door.direction = direction;
    let idx = add_thinker(doom, Thinker::Door(door));
    doom.level.sectors[sector_idx].specialdata = Some(idx);
    idx
}

// P_SpawnDoorCloseIn30 (p_doors.c).
fn spawn_door_close_in30(doom: &mut Doom, sector_idx: usize) -> usize {
    let mut door = Door::new();
    door.sector = sector_idx;
    door.direction = 0;
    door.kind = DoorType::NORMAL;
    door.speed = VDOORSPEED;
    door.topcountdown = 30 * TICRATE;
    doom.level.sectors[sector_idx].special = 0;
    let idx = add_thinker(doom, Thinker::Door(door));
    doom.level.sectors[sector_idx].specialdata = Some(idx);
    idx
}

// P_SpawnDoorRaiseIn5Mins (p_doors.c).
fn spawn_door_raise_in5_mins(doom: &mut Doom, sector_idx: usize) -> usize {
    let topheight =
        find_lowest_ceiling_surrounding(&doom.level, sector_idx) - 4 * FRACUNIT;
    let mut door = Door::new();
    door.sector = sector_idx;
    door.direction = 2;
    door.kind = DoorType::RAISEIN5MINS;
    door.speed = VDOORSPEED;
    door.topheight = topheight;
    door.topwait = VDOORWAIT;
    door.topcountdown = 5 * 60 * TICRATE;
    doom.level.sectors[sector_idx].special = 0;
    let idx = add_thinker(doom, Thinker::Door(door));
    doom.level.sectors[sector_idx].specialdata = Some(idx);
    idx
}

fn spawn_floor(
    doom: &mut Doom,
    sector_idx: usize,
    kind: FloorType,
    crush: bool,
    direction: i32,
    floordestheight: i32,
    speed: i32,
    texture: [u8; 8],
    newspecial: i32,
) -> usize {
    let mut floor = Floor::new();
    floor.kind = kind;
    floor.crush = crush;
    floor.sector = sector_idx;
    floor.direction = direction;
    floor.newspecial = newspecial;
    floor.texture = texture;
    floor.floordestheight = floordestheight;
    floor.speed = speed;
    let idx = add_thinker(doom, Thinker::Floor(floor));
    doom.level.sectors[sector_idx].specialdata = Some(idx);
    idx
}

fn spawn_ceiling(
    doom: &mut Doom,
    sector_idx: usize,
    kind: CeilingType,
    bottomheight: i32,
    topheight: i32,
    speed: i32,
    crush: bool,
    direction: i32,
    tag: i32,
) -> usize {
    let mut ceiling = Ceiling::new();
    ceiling.kind = kind;
    ceiling.sector = sector_idx;
    ceiling.bottomheight = bottomheight;
    ceiling.topheight = topheight;
    ceiling.speed = speed;
    ceiling.crush = crush;
    ceiling.direction = direction;
    ceiling.tag = tag;
    let idx = add_thinker(doom, Thinker::Ceiling(ceiling));
    doom.level.sectors[sector_idx].specialdata = Some(idx);
    idx
}

fn spawn_plat(
    doom: &mut Doom,
    sector_idx: usize,
    kind: PlatType,
    speed: i32,
    low: i32,
    high: i32,
    wait: i32,
    status: PlatStatus,
    crush: bool,
    tag: i32,
) -> usize {
    let mut plat = Plat::new();
    plat.sector = sector_idx;
    plat.speed = speed;
    plat.low = low;
    plat.high = high;
    plat.wait = wait;
    plat.status = status;
    plat.crush = crush;
    plat.tag = tag;
    plat.kind = kind;
    let idx = add_thinker(doom, Thinker::Plat(plat));
    doom.level.sectors[sector_idx].specialdata = Some(idx);
    idx
}

// P_SpawnLightFlash (p_lights.c).
fn spawn_light_flash(doom: &mut Doom, sector_idx: usize) -> usize {
    let lightlevel = doom.level.sectors[sector_idx].lightlevel;
    let minlight = find_min_surrounding_light(&doom.level, sector_idx, lightlevel);
    let count = (doom.random.next_p() as i32 & 64) + 1;
    doom.level.sectors[sector_idx].special = 0;
    let mut flash = LightFlash::new();
    flash.sector = sector_idx;
    flash.maxlight = lightlevel;
    flash.minlight = minlight;
    flash.maxtime = 64;
    flash.mintime = 7;
    flash.count = count;
    add_thinker(doom, Thinker::LightFlash(flash))
}

// P_SpawnStrobeFlash (p_lights.c).
fn spawn_strobe_flash(doom: &mut Doom, sector_idx: usize, fast_or_slow: i32, in_sync: bool) -> usize {
    let lightlevel = doom.level.sectors[sector_idx].lightlevel;
    let mut minlight = find_min_surrounding_light(&doom.level, sector_idx, lightlevel);
    if minlight == lightlevel {
        minlight = 0;
    }
    let count = if in_sync {
        1
    } else {
        (doom.random.next_p() as i32 & 7) + 1
    };
    doom.level.sectors[sector_idx].special = 0;
    let mut strobe = Strobe::new();
    strobe.sector = sector_idx;
    strobe.darktime = fast_or_slow;
    strobe.brighttime = STROBEBRIGHT;
    strobe.maxlight = lightlevel;
    strobe.minlight = minlight;
    strobe.count = count;
    add_thinker(doom, Thinker::Strobe(strobe))
}

// P_SpawnGlowingLight (p_lights.c).
fn spawn_glowing_light(doom: &mut Doom, sector_idx: usize) -> usize {
    let lightlevel = doom.level.sectors[sector_idx].lightlevel;
    let minlight = find_min_surrounding_light(&doom.level, sector_idx, lightlevel);
    doom.level.sectors[sector_idx].special = 0;
    let mut glow = Glow::new();
    glow.sector = sector_idx;
    glow.minlight = minlight;
    glow.maxlight = lightlevel;
    glow.direction = -1;
    add_thinker(doom, Thinker::Glow(glow))
}

// P_SpawnFireFlicker (p_lights.c).
fn spawn_fire_flicker(doom: &mut Doom, sector_idx: usize) -> usize {
    let lightlevel = doom.level.sectors[sector_idx].lightlevel;
    let minlight = find_min_surrounding_light(&doom.level, sector_idx, lightlevel) + 16;
    doom.level.sectors[sector_idx].special = 0;
    let mut flicker = FireFlicker::new();
    flicker.sector = sector_idx;
    flicker.maxlight = lightlevel;
    flicker.minlight = minlight;
    flicker.count = 4;
    add_thinker(doom, Thinker::FireFlicker(flicker))
}

// ----------------------------------------------------------------
// EV_* event functions (internal; same names as the C code).
// ----------------------------------------------------------------

// EV_DoDoor (p_doors.c). Returns true when at least one door
// thinker was spawned.
fn ev_do_door(doom: &mut Doom, line_idx: usize, kind: DoorType) -> bool {
    let tag = doom.level.lines[line_idx].tag;
    do_door(doom, tag, kind)
}

// EV_DoDoor by tag: the form A_BossDeath / A_KeenDie need
// (p_enemy.rs calls this with the junk-line tags 666/667).
// Public because p_enemy.rs calls it; the line-based EV_DoDoor
// above delegates to it.
pub fn do_door(doom: &mut Doom, tag: i32, kind: DoorType) -> bool {
    let mut rtn = false;
    let mut secnum = find_sector_from_tag(doom, tag, -1);
    while secnum >= 0 {
        let sec = secnum as usize;
        if doom.level.sectors[sec].specialdata.is_none() {
            rtn = true;
            let topheight = find_lowest_ceiling_surrounding(&doom.level, sec) - 4 * FRACUNIT;
            let direction: i32;
            let mut speed = VDOORSPEED;
            let mut top = topheight;
            match kind {
                DoorType::BLAZECLOSE => {
                    direction = -1;
                    speed = VDOORSPEED * 4;
                }
                DoorType::CLOSE => {
                    direction = -1;
                }
                DoorType::CLOSE30THENOPEN => {
                    top = doom.level.sectors[sec].ceilingheight;
                    direction = -1;
                }
                DoorType::BLAZERAISE | DoorType::BLAZEOPEN => {
                    direction = 1;
                    speed = VDOORSPEED * 4;
                }
                DoorType::NORMAL | DoorType::OPEN | DoorType::RAISEIN5MINS => {
                    direction = 1;
                }
            }
            // Spawn sounds (p_doors.c EV_DoDoor): blaze doors
            // close with bdcls / open with bdopn, normal doors
            // with dorcls / doropn; opening sounds only play
            // when the top is not already the ceiling.
            let spawn_sound = match kind {
                DoorType::BLAZECLOSE => Some(SfxId::BDCLS),
                DoorType::CLOSE | DoorType::CLOSE30THENOPEN => Some(SfxId::DORCLS),
                DoorType::BLAZERAISE | DoorType::BLAZEOPEN => {
                    if top != doom.level.sectors[sec].ceilingheight {
                        Some(SfxId::BDOPN)
                    } else {
                        None
                    }
                }
                DoorType::NORMAL | DoorType::OPEN => {
                    if top != doom.level.sectors[sec].ceilingheight {
                        Some(SfxId::DOROPN)
                    } else {
                        None
                    }
                }
                DoorType::RAISEIN5MINS => None,
            };
            if let Some(sfx) = spawn_sound {
                doom.s_start_sound_sector(sec, sfx);
            }
            spawn_door(doom, sec, kind, top, speed, direction);
        }
        secnum = find_sector_from_tag(doom, tag, secnum);
    }
    rtn
}

// EV_DoLockedDoor (p_doors.c).
fn ev_do_locked_door(doom: &mut Doom, line_idx: usize, kind: DoorType, thing_idx: usize) -> bool {
    let player_idx = match doom.level.mobjs[thing_idx].player {
        Some(p) => p,
        None => return false,
    };
    let special = doom.level.lines[line_idx].special;
    match special {
        99 | 133 => {
            if !player_has_card(doom, player_idx, CardType::BLUECARD, CardType::BLUESKULL) {
                doom.set_player_message(player_idx, "You need a blue key to activate this object");
                doom.s_start_sound(None, SfxId::OOF);
                return false;
            }
        }
        134 | 135 => {
            if !player_has_card(doom, player_idx, CardType::REDCARD, CardType::REDSKULL) {
                doom.set_player_message(player_idx, "You need a red key to activate this object");
                doom.s_start_sound(None, SfxId::OOF);
                return false;
            }
        }
        136 | 137 => {
            if !player_has_card(doom, player_idx, CardType::YELLOWCARD, CardType::YELLOWSKULL) {
                doom.set_player_message(player_idx, "You need a yellow key to activate this object");
                doom.s_start_sound(None, SfxId::OOF);
                return false;
            }
        }
        _ => {}
    }
    ev_do_door(doom, line_idx, kind)
}

// EV_VerticalDoor (p_doors.c): open a door manually, no tag
// value. The door sector is the sector of the line's BACK side.
fn ev_vertical_door(doom: &mut Doom, line_idx: usize, thing_idx: usize) {
    let special = doom.level.lines[line_idx].special;
    let side1 = doom.level.lines[line_idx].sidenum[1];
    if side1 < 0 {
        return;
    }
    let sec = doom.level.sides[side1 as usize].sector;
    let player_idx = doom.level.mobjs[thing_idx].player;

    // Check for locks.
    match special {
        26 | 32 => {
            match player_idx {
                None => return,
                Some(p) => {
                    if !player_has_card(doom, p, CardType::BLUECARD, CardType::BLUESKULL) {
                        doom.set_player_message(p, "You need a blue key to open this door");
                        doom.s_start_sound(None, SfxId::OOF);
                        return;
                    }
                }
            }
        }
        27 | 34 => {
            match player_idx {
                None => return,
                Some(p) => {
                    if !player_has_card(doom, p, CardType::YELLOWCARD, CardType::YELLOWSKULL) {
                        doom.set_player_message(p, "You need a yellow key to open this door");
                        doom.s_start_sound(None, SfxId::OOF);
                        return;
                    }
                }
            }
        }
        28 | 33 => {
            match player_idx {
                None => return,
                Some(p) => {
                    if !player_has_card(doom, p, CardType::REDCARD, CardType::REDSKULL) {
                        doom.set_player_message(p, "You need a red key to open this door");
                        doom.s_start_sound(None, SfxId::OOF);
                        return;
                    }
                }
            }
        }
        _ => {}
    }

    // If the sector has an active thinker, use it.
    if let Some(th_idx) = doom.level.sectors[sec].specialdata {
        match special {
            1 | 26 | 27 | 28 | 117 => {
                if th_idx >= doom.level.thinkers.len() {
                    return;
                }
                // The C code reads the door's `direction` word; a
                // plat's `wait` field sits at that same word, so
                // a plat is toggled through `wait` instead.
                let mut is_door = false;
                let mut is_plat = false;
                let dir_word: i32;
                match doom.level.thinkers[th_idx] {
                    Thinker::Door(ref d) => {
                        is_door = true;
                        dir_word = d.direction;
                    }
                    Thinker::Plat(ref p) => {
                        is_plat = true;
                        dir_word = p.wait;
                    }
                    _ => {
                        // Not a door or a plat; vanilla writes
                        // through the alias anyway, the guest
                        // leaves it alone (see header).
                        return;
                    }
                }
                if dir_word == -1 {
                    match doom.level.thinkers[th_idx] {
                        Thinker::Door(ref mut d) => d.direction = 1,
                        Thinker::Plat(ref mut p) => p.wait = 1,
                        _ => {}
                    }
                } else {
                    if player_idx.is_none() {
                        return;
                    }
                    if is_door {
                        match doom.level.thinkers[th_idx] {
                            Thinker::Door(ref mut d) => d.direction = -1,
                            _ => {}
                        }
                    } else if is_plat {
                        match doom.level.thinkers[th_idx] {
                            Thinker::Plat(ref mut p) => p.wait = -1,
                            _ => {}
                        }
                    }
                }
                return;
            }
            _ => {}
        }
    }

    // For proper sound (p_doors.c EV_VerticalDoor): blazing
    // doors play bdopn, everything else doropn.
    let vdoor_sound = match special {
        117 | 118 => SfxId::BDOPN,
        _ => SfxId::DOROPN,
    };
    doom.s_start_sound_sector(sec, vdoor_sound);

    // New door thinker.
    let mut kind = DoorType::NORMAL;
    let mut speed = VDOORSPEED;
    let mut clear_special = false;
    match special {
        1 | 26 | 27 | 28 => {
            kind = DoorType::NORMAL;
        }
        31 | 32 | 33 | 34 => {
            kind = DoorType::OPEN;
            clear_special = true;
        }
        117 => {
            kind = DoorType::BLAZERAISE;
            speed = VDOORSPEED * 4;
        }
        118 => {
            kind = DoorType::BLAZEOPEN;
            clear_special = true;
            speed = VDOORSPEED * 4;
        }
        _ => {}
    }
    if clear_special {
        doom.level.lines[line_idx].special = 0;
    }
    let topheight = find_lowest_ceiling_surrounding(&doom.level, sec) - 4 * FRACUNIT;
    spawn_door(doom, sec, kind, topheight, speed, 1);
}

// EV_DoFloor (p_floor.c).
fn ev_do_floor(doom: &mut Doom, line_idx: usize, floortype: FloorType) -> bool {
    let tag = doom.level.lines[line_idx].tag;
    let frontsector = doom.level.lines[line_idx].frontsector;
    ev_do_floor_tag(doom, tag, floortype, Some(frontsector))
}

// EV_DoFloor by tag: the form A_BossDeath needs (p_enemy.rs
// calls this with the junk-line tags 666/667). Public because
// p_enemy.rs calls it; the line-based EV_DoFloor above
// delegates to it. `frontsector` is the line's front sector,
// used only by RaiseFloor24AndChange to copy the floor pic /
// special; tag-based callers pass None, so that copy is
// skipped for them (vanilla's junk line has no front sector).
pub fn do_floor(doom: &mut Doom, tag: i32, floortype: FloorType) -> bool {
    ev_do_floor_tag(doom, tag, floortype, None)
}

fn ev_do_floor_tag(
    doom: &mut Doom,
    tag: i32,
    floortype: FloorType,
    frontsector: Option<usize>,
) -> bool {
    let mut rtn = false;
    let mut secnum = find_sector_from_tag(doom, tag, -1);
    while secnum >= 0 {
        let sec = secnum as usize;
        if doom.level.sectors[sec].specialdata.is_none() {
            rtn = true;
            let floorheight = doom.level.sectors[sec].floorheight;
            let ceilingheight = doom.level.sectors[sec].ceilingheight;
            let mut crush = false;
            let direction: i32;
            let mut speed = FLOORSPEED;
            let mut dest: i32;
            let mut texture: [u8; 8] = [0u8; 8];
            let mut newspecial: i32 = 0;
            match floortype {
                FloorType::LOWERFLOOR => {
                    direction = -1;
                    dest = find_highest_floor_surrounding(&doom.level, sec);
                }
                FloorType::LOWERFLOORTOLOWEST => {
                    direction = -1;
                    dest = find_lowest_floor_surrounding(&doom.level, sec);
                }
                FloorType::TURBOLOWER => {
                    direction = -1;
                    speed = FLOORSPEED * 4;
                    dest = find_highest_floor_surrounding(&doom.level, sec);
                    if dest != floorheight {
                        dest += 8 * FRACUNIT;
                    }
                }
                FloorType::RAISEFLOORCRUSH => {
                    crush = true;
                    direction = 1;
                    dest = find_lowest_ceiling_surrounding(&doom.level, sec);
                    if dest > ceilingheight {
                        dest = ceilingheight;
                    }
                    dest -= 8 * FRACUNIT;
                }
                FloorType::RAISEFLOOR => {
                    direction = 1;
                    dest = find_lowest_ceiling_surrounding(&doom.level, sec);
                    if dest > ceilingheight {
                        dest = ceilingheight;
                    }
                }
                FloorType::RAISEFLOORTURBO => {
                    direction = 1;
                    speed = FLOORSPEED * 4;
                    dest = find_next_highest_floor(&doom.level, sec, floorheight);
                }
                FloorType::RAISEFLOORTONEAREST => {
                    direction = 1;
                    dest = find_next_highest_floor(&doom.level, sec, floorheight);
                }
                FloorType::RAISEFLOOR24 => {
                    direction = 1;
                    dest = floorheight + 24 * FRACUNIT;
                }
                FloorType::RAISEFLOOR512 => {
                    direction = 1;
                    dest = floorheight + 512 * FRACUNIT;
                }
                FloorType::RAISEFLOOR24ANDCHANGE => {
                    direction = 1;
                    dest = floorheight + 24 * FRACUNIT;
                    if let Some(frontsector) = frontsector {
                        doom.level.sectors[sec].floorpic =
                            doom.level.sectors[frontsector].floorpic;
                        doom.level.sectors[sec].special =
                            doom.level.sectors[frontsector].special;
                    }
                }
                FloorType::RAISETOTEXTURE => {
                    // p_floor.c EV_DoFloor: the destination is
                    // the floor height plus the smallest bottom
                    // texture height on any two-sided line of
                    // the sector (both sidenums). Texture
                    // heights come from r_data (the renderer
                    // owns the texture table); bottomtexture_num
                    // -1 means no texture, 0 is a real texture.
                    // With no such texture minsize stays
                    // i32::MAX and the sum wraps, as the C
                    // INT_MAX sum does in practice.
                    direction = 1;
                    let mut minsize: i32 = i32::MAX;
                    let lines = doom.level.sectors[sec].lines.clone();
                    let mut i: usize = 0;
                    while i < lines.len() {
                        if two_sided(&doom.level, sec, i) {
                            let line_idx = lines[i];
                            let mut s: usize = 0;
                            while s < 2 {
                                let sidenum =
                                    doom.level.lines[line_idx].sidenum[s];
                                if sidenum >= 0 {
                                    let tex = doom.level.sides[sidenum as usize]
                                        .bottomtexture_num;
                                    if tex >= 0 {
                                        let h = texture_height(&doom.rdata, tex);
                                        if h < minsize {
                                            minsize = h;
                                        }
                                    }
                                }
                                s = s + 1;
                            }
                        }
                        i = i + 1;
                    }
                    dest = floorheight.wrapping_add(minsize);
                }
                FloorType::LOWERANDCHANGE => {
                    direction = -1;
                    dest = find_lowest_floor_surrounding(&doom.level, sec);
                    texture = doom.level.sectors[sec].floorpic;
                    let lines = doom.level.sectors[sec].lines.clone();
                    let mut i: usize = 0;
                    while i < lines.len() {
                        if two_sided(&doom.level, sec, i) {
                            let side0 = side_sector(&doom.level, sec, i, 0);
                            let other = if side0 == Some(sec) {
                                side_sector(&doom.level, sec, i, 1)
                            } else {
                                side_sector(&doom.level, sec, i, 0)
                            };
                            if let Some(o) = other {
                                if doom.level.sectors[o].floorheight == dest {
                                    texture = doom.level.sectors[o].floorpic;
                                    newspecial = doom.level.sectors[o].special;
                                    break;
                                }
                            }
                        }
                        i = i + 1;
                    }
                }
                FloorType::DONUTRAISE => {
                    direction = 1;
                    dest = floorheight;
                }
            }
            spawn_floor(doom, sec, floortype, crush, direction, dest, speed, texture, newspecial);
        }
        secnum = find_sector_from_tag(doom, tag, secnum);
    }
    rtn
}

// EV_BuildStairs (p_floor.c).
fn ev_build_stairs(doom: &mut Doom, line_idx: usize, stairtype: StairType) -> bool {
    let mut rtn = false;
    let mut secnum = find_sector_from_line_tag(doom, line_idx, -1);
    while secnum >= 0 {
        let mut sec = secnum as usize;
        if doom.level.sectors[sec].specialdata.is_none() {
            rtn = true;
            let speed: i32;
            let stairsize: i32;
            match stairtype {
                StairType::BUILD8 => {
                    speed = FLOORSPEED / 4;
                    stairsize = 8 * FRACUNIT;
                }
                StairType::TURBO16 => {
                    speed = FLOORSPEED * 4;
                    stairsize = 16 * FRACUNIT;
                }
            }
            let mut height = doom.level.sectors[sec].floorheight + stairsize;
            spawn_floor(
                doom,
                sec,
                FloorType::LOWERFLOOR,
                false,
                1,
                height,
                speed,
                [0u8; 8],
                0,
            );
            let texture = doom.level.sectors[sec].floorpic;
            let mut ok = true;
            while ok {
                ok = false;
                let lines = doom.level.sectors[sec].lines.clone();
                let mut i: usize = 0;
                while i < lines.len() {
                    let line = lines[i];
                    if doom.level.lines[line].flags & ML_TWOSIDED == 0 {
                        i = i + 1;
                        continue;
                    }
                    if doom.level.lines[line].frontsector != sec {
                        i = i + 1;
                        continue;
                    }
                    let tsec = match doom.level.lines[line].backsector {
                        Some(s) => s,
                        None => {
                            i = i + 1;
                            continue;
                        }
                    };
                    if doom.level.sectors[tsec].floorpic != texture {
                        i = i + 1;
                        continue;
                    }
                    height += stairsize;
                    if doom.level.sectors[tsec].specialdata.is_some() {
                        i = i + 1;
                        continue;
                    }
                    sec = tsec;
                    spawn_floor(
                        doom,
                        sec,
                        FloorType::LOWERFLOOR,
                        false,
                        1,
                        height,
                        speed,
                        [0u8; 8],
                        0,
                    );
                    ok = true;
                    break;
                }
            }
        }
        secnum = find_sector_from_line_tag(doom, line_idx, secnum);
    }
    rtn
}

// EV_DoDonut (p_spec.c).
fn ev_do_donut(doom: &mut Doom, line_idx: usize) -> bool {
    let mut rtn = false;
    let mut secnum = find_sector_from_line_tag(doom, line_idx, -1);
    while secnum >= 0 {
        let s1 = secnum as usize;
        if doom.level.sectors[s1].specialdata.is_none() {
            rtn = true;
            let first_lines = doom.level.sectors[s1].lines.clone();
            if !first_lines.is_empty() {
                let s2 = get_next_sector(&doom.level, first_lines[0], s1);
                if let Some(s2) = s2 {
                    let s2_lines = doom.level.sectors[s2].lines.clone();
                    let mut i: usize = 0;
                    while i < s2_lines.len() {
                        let back = doom.level.lines[s2_lines[i]].backsector;
                        if back == Some(s1) {
                            i = i + 1;
                            continue;
                        }
                        let mut s3_floorheight: i32 = 0;
                        let mut s3_floorpic: [u8; 8] = [0u8; 8];
                        if let Some(s3) = back {
                            s3_floorheight = doom.level.sectors[s3].floorheight;
                            s3_floorpic = doom.level.sectors[s3].floorpic;
                        }
                        // Spawn rising slime.
                        spawn_floor(
                            doom,
                            s2,
                            FloorType::DONUTRAISE,
                            false,
                            1,
                            s3_floorheight,
                            FLOORSPEED / 2,
                            s3_floorpic,
                            0,
                        );
                        // Spawn lowering donut-hole.
                        spawn_floor(
                            doom,
                            s1,
                            FloorType::LOWERFLOOR,
                            false,
                            -1,
                            s3_floorheight,
                            FLOORSPEED / 2,
                            [0u8; 8],
                            0,
                        );
                        break;
                    }
                }
            }
        }
        secnum = find_sector_from_line_tag(doom, line_idx, secnum);
    }
    rtn
}

// P_ActivateInStasisCeiling (p_ceilng.c).
fn activate_in_stasis_ceiling(doom: &mut Doom, line_idx: usize) {
    let tag = doom.level.lines[line_idx].tag;
    let mut i: usize = 0;
    while i < doom.level.thinkers.len() {
        match doom.level.thinkers[i] {
            Thinker::Ceiling(ref mut c) => {
                if c.tag == tag && c.direction == 0 {
                    c.direction = c.olddirection;
                }
            }
            _ => {}
        }
        i = i + 1;
    }
}

// EV_CeilingCrushStop (p_ceilng.c).
fn ev_ceiling_crush_stop(doom: &mut Doom, line_idx: usize) -> bool {
    let tag = doom.level.lines[line_idx].tag;
    let mut rtn = false;
    let mut i: usize = 0;
    while i < doom.level.thinkers.len() {
        match doom.level.thinkers[i] {
            Thinker::Ceiling(ref mut c) => {
                if c.tag == tag && c.direction != 0 {
                    c.olddirection = c.direction;
                    c.direction = 0;
                    rtn = true;
                }
            }
            _ => {}
        }
        i = i + 1;
    }
    rtn
}

// EV_DoCeiling (p_ceilng.c).
fn ev_do_ceiling(doom: &mut Doom, line_idx: usize, kind: CeilingType) -> bool {
    let mut rtn = false;
    match kind {
        CeilingType::FASTCRUSHANDRAISE
        | CeilingType::SILENTCRUSHANDRAISE
        | CeilingType::CRUSHANDRAISE => {
            activate_in_stasis_ceiling(doom, line_idx);
        }
        _ => {}
    }
    let mut secnum = find_sector_from_line_tag(doom, line_idx, -1);
    while secnum >= 0 {
        let sec = secnum as usize;
        if doom.level.sectors[sec].specialdata.is_none() {
            rtn = true;
            let floorheight = doom.level.sectors[sec].floorheight;
            let ceilingheight = doom.level.sectors[sec].ceilingheight;
            let mut crush = false;
            let mut bottomheight: i32 = 0;
            let mut topheight: i32 = 0;
            let direction: i32;
            let speed: i32;
            match kind {
                CeilingType::FASTCRUSHANDRAISE => {
                    crush = true;
                    topheight = ceilingheight;
                    bottomheight = floorheight + 8 * FRACUNIT;
                    direction = -1;
                    speed = CEILSPEED * 2;
                }
                CeilingType::SILENTCRUSHANDRAISE | CeilingType::CRUSHANDRAISE => {
                    crush = true;
                    topheight = ceilingheight;
                    bottomheight = floorheight + 8 * FRACUNIT;
                    direction = -1;
                    speed = CEILSPEED;
                }
                CeilingType::LOWERANDCRUSH => {
                    bottomheight = floorheight + 8 * FRACUNIT;
                    direction = -1;
                    speed = CEILSPEED;
                }
                CeilingType::LOWERTOFLOOR => {
                    bottomheight = floorheight;
                    direction = -1;
                    speed = CEILSPEED;
                }
                CeilingType::RAISETOHIGHEST => {
                    topheight = find_highest_ceiling_surrounding(&doom.level, sec);
                    direction = 1;
                    speed = CEILSPEED;
                }
            }
            let tag = doom.level.sectors[sec].tag;
            spawn_ceiling(doom, sec, kind, bottomheight, topheight, speed, crush, direction, tag);
        }
        secnum = find_sector_from_line_tag(doom, line_idx, secnum);
    }
    rtn
}

// P_ActivateInStasis (p_plats.c).
fn activate_in_stasis(doom: &mut Doom, tag: i32) {
    let mut i: usize = 0;
    while i < doom.level.thinkers.len() {
        match doom.level.thinkers[i] {
            Thinker::Plat(ref mut p) => {
                if p.tag == tag && p.status == PlatStatus::INSTASIS {
                    p.status = p.oldstatus;
                }
            }
            _ => {}
        }
        i = i + 1;
    }
}

// EV_StopPlat (p_plats.c).
fn ev_stop_plat(doom: &mut Doom, line_idx: usize) {
    let tag = doom.level.lines[line_idx].tag;
    let mut i: usize = 0;
    while i < doom.level.thinkers.len() {
        match doom.level.thinkers[i] {
            Thinker::Plat(ref mut p) => {
                if p.tag == tag && p.status != PlatStatus::INSTASIS {
                    p.oldstatus = p.status;
                    p.status = PlatStatus::INSTASIS;
                }
            }
            _ => {}
        }
        i = i + 1;
    }
}

// EV_DoPlat (p_plats.c). `amount` is only used for
// raiseAndChange (floor rise in FRACUNITs).
fn ev_do_plat(doom: &mut Doom, line_idx: usize, kind: PlatType, amount: i32) -> bool {
    let mut rtn = false;
    match kind {
        PlatType::PERPETUALRAISE => {
            let tag = doom.level.lines[line_idx].tag;
            activate_in_stasis(doom, tag);
        }
        _ => {}
    }
    let mut secnum = find_sector_from_line_tag(doom, line_idx, -1);
    while secnum >= 0 {
        let sec = secnum as usize;
        if doom.level.sectors[sec].specialdata.is_none() {
            rtn = true;
            let floorheight = doom.level.sectors[sec].floorheight;
            let speed: i32;
            let mut low: i32 = 0;
            let mut high: i32;
            let wait: i32;
            let status: PlatStatus;
            match kind {
                PlatType::RAISETONEARESTANDCHANGE => {
                    speed = PLATSPEED / 2;
                    let sidenum0 = doom.level.lines[line_idx].sidenum[0];
                    if sidenum0 >= 0 {
                        let fsec = doom.level.sides[sidenum0 as usize].sector;
                        doom.level.sectors[sec].floorpic =
                            doom.level.sectors[fsec].floorpic;
                    }
                    high = find_next_highest_floor(&doom.level, sec, floorheight);
                    wait = 0;
                    status = PlatStatus::UP;
                    doom.level.sectors[sec].special = 0;
                    doom.s_start_sound_sector(sec, SfxId::STNMOV);
                }
                PlatType::RAISEANDCHANGE => {
                    speed = PLATSPEED / 2;
                    let sidenum0 = doom.level.lines[line_idx].sidenum[0];
                    if sidenum0 >= 0 {
                        let fsec = doom.level.sides[sidenum0 as usize].sector;
                        doom.level.sectors[sec].floorpic =
                            doom.level.sectors[fsec].floorpic;
                    }
                    high = floorheight + amount * FRACUNIT;
                    wait = 0;
                    status = PlatStatus::UP;
                    doom.s_start_sound_sector(sec, SfxId::STNMOV);
                }
                PlatType::DOWNWAITUPSTAY => {
                    speed = PLATSPEED * 4;
                    low = find_lowest_floor_surrounding(&doom.level, sec);
                    if low > floorheight {
                        low = floorheight;
                    }
                    high = floorheight;
                    wait = TICRATE * PLATWAIT;
                    status = PlatStatus::DOWN;
                    doom.s_start_sound_sector(sec, SfxId::PSTART);
                }
                PlatType::BLAZEDWUS => {
                    speed = PLATSPEED * 8;
                    low = find_lowest_floor_surrounding(&doom.level, sec);
                    if low > floorheight {
                        low = floorheight;
                    }
                    high = floorheight;
                    wait = TICRATE * PLATWAIT;
                    status = PlatStatus::DOWN;
                    doom.s_start_sound_sector(sec, SfxId::PSTART);
                }
                PlatType::PERPETUALRAISE => {
                    speed = PLATSPEED;
                    low = find_lowest_floor_surrounding(&doom.level, sec);
                    if low > floorheight {
                        low = floorheight;
                    }
                    high = find_highest_floor_surrounding(&doom.level, sec);
                    if high < floorheight {
                        high = floorheight;
                    }
                    wait = TICRATE * PLATWAIT;
                    if doom.random.next_p() & 1 == 0 {
                        status = PlatStatus::UP;
                    } else {
                        status = PlatStatus::DOWN;
                    }
                    doom.s_start_sound_sector(sec, SfxId::PSTART);
                }
            }
            let tag = doom.level.lines[line_idx].tag;
            spawn_plat(doom, sec, kind, speed, low, high, wait, status, false, tag);
        }
        secnum = find_sector_from_line_tag(doom, line_idx, secnum);
    }
    rtn
}

// EV_StartLightStrobing (p_lights.c).
fn ev_start_light_strobing(doom: &mut Doom, line_idx: usize) {
    let mut secnum = find_sector_from_line_tag(doom, line_idx, -1);
    while secnum >= 0 {
        let sec = secnum as usize;
        if doom.level.sectors[sec].specialdata.is_none() {
            spawn_strobe_flash(doom, sec, SLOWDARK, false);
        }
        secnum = find_sector_from_line_tag(doom, line_idx, secnum);
    }
}

// EV_TurnTagLightsOff (p_lights.c).
fn ev_turn_tag_lights_off(doom: &mut Doom, line_idx: usize) {
    let tag = doom.level.lines[line_idx].tag;
    let mut j: usize = 0;
    while j < doom.level.sectors.len() {
        if doom.level.sectors[j].tag == tag {
            let mut min = doom.level.sectors[j].lightlevel;
            let lines = doom.level.sectors[j].lines.clone();
            let mut i: usize = 0;
            while i < lines.len() {
                let other = get_next_sector(&doom.level, lines[i], j);
                if let Some(o) = other {
                    if doom.level.sectors[o].lightlevel < min {
                        min = doom.level.sectors[o].lightlevel;
                    }
                }
                i = i + 1;
            }
            doom.level.sectors[j].lightlevel = min;
        }
        j = j + 1;
    }
}

// EV_LightTurnOn (p_lights.c). `bright` 0 means "brightest
// surrounding light level".
fn ev_light_turn_on(doom: &mut Doom, line_idx: usize, bright: i32) {
    let tag = doom.level.lines[line_idx].tag;
    let mut bright = bright;
    let mut i: usize = 0;
    while i < doom.level.sectors.len() {
        if doom.level.sectors[i].tag == tag {
            if bright == 0 {
                let lines = doom.level.sectors[i].lines.clone();
                let mut j: usize = 0;
                while j < lines.len() {
                    let other = get_next_sector(&doom.level, lines[j], i);
                    if let Some(o) = other {
                        if doom.level.sectors[o].lightlevel > bright {
                            bright = doom.level.sectors[o].lightlevel;
                        }
                    }
                    j = j + 1;
                }
            }
            doom.level.sectors[i].lightlevel = bright;
        }
        i = i + 1;
    }
}

// EV_Teleport (p_telept.c).
fn ev_teleport(doom: &mut Doom, line_idx: usize, side: i32, thing_idx: usize) -> bool {
    // Don't teleport missiles.
    if doom.level.mobjs[thing_idx].flags & MF_MISSILE != 0 {
        return false;
    }
    // Don't teleport if hit back of line, so you can get out of
    // the teleporter.
    if side == 1 {
        return false;
    }
    let tag = doom.level.lines[line_idx].tag;
    let mut i: usize = 0;
    while i < doom.level.sectors.len() {
        if doom.level.sectors[i].tag == tag {
            // Find a teleport destination thing in this sector.
            let mut dest: Option<usize> = None;
            let mut t: usize = 0;
            while t < doom.level.thinkers.len() {
                if let Thinker::Mobj(midx) = &doom.level.thinkers[t] {
                    let midx = *midx;
                    if doom.level.mobjs[midx].mobj_type == MobjType::TELEPORTMAN {
                        let sub = doom.level.mobjs[midx].subsector;
                        if sub < doom.level.subsectors.len()
                            && doom.level.subsectors[sub].sector == i
                        {
                            dest = Some(midx);
                            break;
                        }
                    }
                }
                t = t + 1;
            }
            if let Some(midx) = dest {
                let oldx = doom.level.mobjs[thing_idx].x;
                let oldy = doom.level.mobjs[thing_idx].y;
                let oldz = doom.level.mobjs[thing_idx].z;
                let mx = doom.level.mobjs[midx].x;
                let my = doom.level.mobjs[midx].y;
                let mangle = doom.level.mobjs[midx].angle;
                if !teleport_move(doom, thing_idx, mx, my) {
                    return false;
                }
                doom.level.mobjs[thing_idx].z = doom.level.mobjs[thing_idx].floorz;
                let player_idx = doom.level.mobjs[thing_idx].player;
                if let Some(p) = player_idx {
                    doom.game.players[p].viewz = doom.level.mobjs[thing_idx].z
                        + doom.game.players[p].viewheight;
                }
                // Spawn teleport fog at source and destination.
                let fog = spawn_mobj(doom, oldx, oldy, oldz, MobjType::TFOG);
                doom.s_start_sound(Some(fog), SfxId::TELEPT);
                let destz = doom.level.mobjs[thing_idx].z;
                let fog2 = spawn_mobj(
                    doom,
                    mx + 20 * fine_cosine(mangle),
                    my + 20 * fine_sine(mangle),
                    destz,
                    MobjType::TFOG,
                );
                doom.s_start_sound(Some(fog2), SfxId::TELEPT);
                // Don't move for a bit.
                if player_idx.is_some() {
                    doom.level.mobjs[thing_idx].reactiontime = 18;
                }
                doom.level.mobjs[thing_idx].angle = mangle;
                doom.level.mobjs[thing_idx].momx = 0;
                doom.level.mobjs[thing_idx].momy = 0;
                doom.level.mobjs[thing_idx].momz = 0;
                return true;
            }
        }
        i = i + 1;
    }
    false
}

// ----------------------------------------------------------------
// Public API (the contract's p_spec.rs section).
// ----------------------------------------------------------------

// P_SpawnSpecials (p_spec.c): after the map has been loaded,
// scan for specials that spawn thinkers. Called from
// P_SetupLevel. The -TIMER level timer is skipped (no timelimit
// storage; see header). The scrolling-line list (special 48) is
// not stored; update_specials rescans the lines each tic.
pub fn spawn_specials(doom: &mut Doom) {
    // Init special SECTORs.
    let mut i: usize = 0;
    while i < doom.level.sectors.len() {
        let special = doom.level.sectors[i].special;
        if special != 0 {
            match special {
                1 => {
                    // FLICKERING LIGHTS
                    spawn_light_flash(doom, i);
                }
                2 => {
                    // STROBE FAST
                    spawn_strobe_flash(doom, i, FASTDARK, false);
                }
                3 => {
                    // STROBE SLOW
                    spawn_strobe_flash(doom, i, SLOWDARK, false);
                }
                4 => {
                    // STROBE FAST/DEATH SLIME
                    spawn_strobe_flash(doom, i, FASTDARK, false);
                    doom.level.sectors[i].special = 4;
                }
                8 => {
                    // GLOWING LIGHT
                    spawn_glowing_light(doom, i);
                }
                9 => {
                    // SECRET SECTOR
                    doom.level.totalsecret += 1;
                }
                10 => {
                    // DOOR CLOSE IN 30 SECONDS
                    spawn_door_close_in30(doom, i);
                }
                12 => {
                    // SYNC STROBE SLOW
                    spawn_strobe_flash(doom, i, SLOWDARK, true);
                }
                13 => {
                    // SYNC STROBE FAST
                    spawn_strobe_flash(doom, i, FASTDARK, true);
                }
                14 => {
                    // DOOR RAISE IN 5 MINUTES
                    spawn_door_raise_in5_mins(doom, i);
                }
                17 => {
                    spawn_fire_flicker(doom, i);
                }
                _ => {}
            }
        }
        i = i + 1;
    }
    // Active-ceiling / active-plat lists: the thinker list is
    // the active list in the guest, so there is nothing to
    // initialise. Button list: no Level storage (see header).
}

// P_UpdateSpecials (p_spec.c): animate flats and
// textures globally, then the scrolling line specials,
// then the button timers (no storage â€” see the header
// note). The animation step is leveltime-based:
// pic = basepic + ((leveltime/speed + i) % numpics)
// for i in basepic .. basepic+numpics. update_specials
// runs before leveltime is incremented (p_ticker), so it
// reads the current tic's leveltime, as in C.
pub fn update_specials(doom: &mut Doom) {
    // Animate flats and textures globally.
    let leveltime = doom.level.leveltime;
    let mut a: usize = 0;
    while a < doom.rdata.anims.len() {
        let anim = doom.rdata.anims[a];
        let mut i = anim.basepic;
        while i < anim.basepic + anim.numpics {
            let pic = anim.basepic + ((leveltime / anim.speed + i) % anim.numpics);
            if anim.istexture {
                if i >= 0 && (i as usize) < doom.rdata.texturetranslation.len() {
                    doom.rdata.texturetranslation[i as usize] = pic;
                }
            } else if i >= 0 && (i as usize) < doom.rdata.flattranslation.len() {
                doom.rdata.flattranslation[i as usize] = pic;
            }
            i = i + 1;
        }
        a = a + 1;
    }
    // Animate line specials (scrolling walls).
    let mut i: usize = 0;
    while i < doom.level.lines.len() {
        if doom.level.lines[i].special == 48 {
            let sidenum = doom.level.lines[i].sidenum[0];
            if sidenum >= 0 {
                let side = sidenum as usize;
                doom.level.sides[side].textureoffset =
                    doom.level.sides[side].textureoffset.wrapping_add(FRACUNIT);
            }
        }
        i = i + 1;
    }
    // Buttons (P_UpdateSpecials, p_spec.c): count each
    // live button down one tic; at zero restore its
    // original texture, play the switch sound at the
    // button's sector, and clear the slot.
    let mut i: usize = 0;
    while i < MAXBUTTONS {
        if doom.level.buttons[i].btimer != 0 {
            doom.level.buttons[i].btimer -= 1;
            if doom.level.buttons[i].btimer == 0 {
                let b: Button = doom.level.buttons[i];
                if let Some(line_idx) = b.line {
                    let sidenum = doom.level.lines[line_idx].sidenum[0];
                    if sidenum >= 0 {
                        let side = sidenum as usize;
                        match b.where_ {
                            0 => doom.level.sides[side].toptexture = b.btexture,
                            1 => doom.level.sides[side].midtexture = b.btexture,
                            _ => doom.level.sides[side].bottomtexture = b.btexture,
                        }
                    }
                }
                doom.s_start_sound_sector(b.sector, SfxId::SWTCHN);
                doom.level.buttons[i] = Button::new();
            }
        }
        i = i + 1;
    }
}

// Flat/texture animation sequences (p_spec.c animdefs):
// (istexture, endname, startname, speed in tics) â€”
// note the C animdef_t field order is endname THEN
// startname, so the literals list the higher-numbered
// frame first ("NUKAGE3", "NUKAGE1"): basepic is the
// START name's number, picnum the END name's, and the
// full sequence is all the flats/textures between them,
// in WAD order. Names are 8-byte NUL-padded, as the WAD
// directory stores them.
const ANIMDEFS: [(bool, [u8; 8], [u8; 8], i32); 22] = [
    (false, *b"NUKAGE3\0", *b"NUKAGE1\0", 8),
    (false, *b"FWATER4\0", *b"FWATER1\0", 8),
    (false, *b"SWATER4\0", *b"SWATER1\0", 8),
    (false, *b"LAVA4\0\0\0", *b"LAVA1\0\0\0", 8),
    (false, *b"BLOOD3\0\0", *b"BLOOD1\0\0", 8),
    (false, *b"RROCK08\0", *b"RROCK05\0", 8),
    (false, *b"SLIME04\0", *b"SLIME01\0", 8),
    (false, *b"SLIME08\0", *b"SLIME05\0", 8),
    (false, *b"SLIME12\0", *b"SLIME09\0", 8),
    (true, *b"BLODGR4\0", *b"BLODGR1\0", 8),
    (true, *b"SLADRIP3", *b"SLADRIP1", 8),
    (true, *b"BLODRIP4", *b"BLODRIP1", 8),
    (true, *b"FIREWALL", *b"FIREWALA", 8),
    (true, *b"GSTFONT3", *b"GSTFONT1", 8),
    (true, *b"FIRELAVA", *b"FIRELAV3", 8),
    (true, *b"FIREMAG3", *b"FIREMAG1", 8),
    (true, *b"FIREBLU2", *b"FIREBLU1", 8),
    (true, *b"ROCKRED3", *b"ROCKRED1", 8),
    (true, *b"BFALL4\0\0", *b"BFALL1\0\0", 8),
    (true, *b"SFALL4\0\0", *b"SFALL1\0\0", 8),
    (true, *b"WFALL4\0\0", *b"WFALL1\0\0", 8),
    (true, *b"DBRAIN4\0", *b"DBRAIN1\0", 8),
];

// P_InitPicAnims (p_spec.c): build rdata.anims from
// ANIMDEFS, once at startup (C calls it from P_Init,
// after R_InitTextures â€” the guest calls it from
// Doom::from_wad, after init_render). An entry whose
// start name is not in the WAD is skipped (a different
// episode / DOOM II-only anims in DOOM 1); numpics is
// picnum - basepic + 1, where picnum is the END name's
// number. A cycle of fewer than 2 frames is skipped:
// vanilla I_Errors there, and the registered WAD has
// none, so a short cycle can only mean a bad WAD.
pub fn init_pic_anims(doom: &mut Doom) {
    doom.rdata.anims.clear();
    let mut d: usize = 0;
    while d < ANIMDEFS.len() {
        // C animdef_t order: (istexture, endname,
        // startname, speed).
        let (istexture, endname, startname, speed) = ANIMDEFS[d];
        let basepic: i32;
        let picnum: i32;
        if istexture {
            if texture_num_for_name(&doom.rdata, &startname) == -1 {
                d = d + 1;
                continue;
            }
            picnum = texture_num_for_name(&doom.rdata, &endname);
            basepic = texture_num_for_name(&doom.rdata, &startname);
        } else {
            if flat_num_for_name(&doom.rdata, &doom.wad, &startname) == -1 {
                d = d + 1;
                continue;
            }
            picnum = flat_num_for_name(&doom.rdata, &doom.wad, &endname);
            basepic = flat_num_for_name(&doom.rdata, &doom.wad, &startname);
        }
        let numpics = picnum - basepic + 1;
        if numpics < 2 {
            d = d + 1;
            continue;
        }
        doom.rdata.anims.push(Anim::new(basepic, numpics, speed, istexture));
        d = d + 1;
    }
}

// P_UseSpecialLine (p_switch.c): called when a thing uses a
// special line. Only the front sides of lines are usable.
// Returns () per the contract (the C function returns a
// boolean, but the contract's signature has no return type
// and the callers in this tree â€” p_map.rs use_lines and
// p_enemy.rs monster door-opening â€” use it as a statement;
// p_enemy.rs recomputes the C "door opened" test itself).
// P_UseSpecialLine (p_switch.c): called when a thing uses a
// special line. Returns true when the line was usable (the
// C code returns true for every special that passes the
// front-side / non-player gates, even when the triggered
// effect itself fails, e.g. a locked door without the key);
// false on the early returns. P_Move (p_enemy.rs) uses the
// return value for its "door opened" test.
pub fn use_special_line(doom: &mut Doom, thing_idx: usize, line_idx: usize, side: i32) -> bool {
    let special = doom.level.lines[line_idx].special;
    // Use the back sides of VERY SPECIAL lines... (only the
    // unused sliding-door special 124 falls through; every
    // other back-side use does nothing).
    if side != 0 && special != 124 {
        return false;
    }

    // Switches that other things can activate.
    let player_idx = doom.level.mobjs[thing_idx].player;
    if player_idx.is_none() {
        // Never open secret doors.
        if doom.level.lines[line_idx].flags & ML_SECRET != 0 {
            return false;
        }
        match special {
            1 | 32 | 33 | 34 => {}
            _ => return false,
        }
    }

    match special {
        // MANUALS
        1 | 26 | 27 | 28 | 31 | 32 | 33 | 34 | 117 | 118 => {
            ev_vertical_door(doom, line_idx, thing_idx);
        }
        // SWITCHES
        7 => {
            // Build Stairs
            if ev_build_stairs(doom, line_idx, StairType::BUILD8) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        9 => {
            // Change Donut
            if ev_do_donut(doom, line_idx) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        11 => {
            // Exit level
            change_switch_texture(doom, line_idx, false);
            doom.game.secretexit = false;
            doom.game.action = GameAction::COMPLETED;
        }
        14 => {
            // Raise Floor 32 and change texture
            if ev_do_plat(doom, line_idx, PlatType::RAISEANDCHANGE, 32) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        15 => {
            // Raise Floor 24 and change texture
            if ev_do_plat(doom, line_idx, PlatType::RAISEANDCHANGE, 24) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        18 => {
            // Raise Floor to next highest floor
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOORTONEAREST) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        20 => {
            // Raise Plat next highest floor and change texture
            if ev_do_plat(doom, line_idx, PlatType::RAISETONEARESTANDCHANGE, 0) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        21 => {
            // PlatDownWaitUpStay
            if ev_do_plat(doom, line_idx, PlatType::DOWNWAITUPSTAY, 0) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        23 => {
            // Lower Floor to Lowest
            if ev_do_floor(doom, line_idx, FloorType::LOWERFLOORTOLOWEST) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        29 => {
            // Raise Door
            if ev_do_door(doom, line_idx, DoorType::NORMAL) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        41 => {
            // Lower Ceiling to Floor
            if ev_do_ceiling(doom, line_idx, CeilingType::LOWERTOFLOOR) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        71 => {
            // Turbo Lower Floor
            if ev_do_floor(doom, line_idx, FloorType::TURBOLOWER) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        49 => {
            // Ceiling Crush And Raise
            if ev_do_ceiling(doom, line_idx, CeilingType::CRUSHANDRAISE) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        50 => {
            // Close Door
            if ev_do_door(doom, line_idx, DoorType::CLOSE) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        51 => {
            // Secret EXIT (G_SecretExitLevel: secretexit =
            // true unless this is a commercial game without
            // MAP31; the registered game has no MAP31 check
            // to fail, so it is always the secret exit).
            change_switch_texture(doom, line_idx, false);
            doom.game.secretexit = true;
            doom.game.action = GameAction::COMPLETED;
        }
        55 => {
            // Raise Floor Crush
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOORCRUSH) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        101 => {
            // Raise Floor
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        102 => {
            // Lower Floor to Surrounding floor height
            if ev_do_floor(doom, line_idx, FloorType::LOWERFLOOR) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        103 => {
            // Open Door
            if ev_do_door(doom, line_idx, DoorType::OPEN) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        111 => {
            // Blazing Door Raise
            if ev_do_door(doom, line_idx, DoorType::BLAZERAISE) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        112 => {
            // Blazing Door Open
            if ev_do_door(doom, line_idx, DoorType::BLAZEOPEN) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        113 => {
            // Blazing Door Close
            if ev_do_door(doom, line_idx, DoorType::BLAZECLOSE) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        122 => {
            // Blazing PlatDownWaitUpStay
            if ev_do_plat(doom, line_idx, PlatType::BLAZEDWUS, 0) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        127 => {
            // Build Stairs Turbo 16
            if ev_build_stairs(doom, line_idx, StairType::TURBO16) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        131 => {
            // Raise Floor Turbo
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOORTURBO) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        133 | 135 | 137 => {
            // BlzOpenDoor BLUE / RED / YELLOW
            if ev_do_locked_door(doom, line_idx, DoorType::BLAZEOPEN, thing_idx) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        140 => {
            // Raise Floor 512
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR512) {
                change_switch_texture(doom, line_idx, false);
            }
        }
        // BUTTONS
        42 => {
            // Close Door
            if ev_do_door(doom, line_idx, DoorType::CLOSE) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        43 => {
            // Lower Ceiling to Floor
            if ev_do_ceiling(doom, line_idx, CeilingType::LOWERTOFLOOR) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        45 => {
            // Lower Floor to Surrounding floor height
            if ev_do_floor(doom, line_idx, FloorType::LOWERFLOOR) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        60 => {
            // Lower Floor to Lowest
            if ev_do_floor(doom, line_idx, FloorType::LOWERFLOORTOLOWEST) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        61 => {
            // Open Door
            if ev_do_door(doom, line_idx, DoorType::OPEN) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        62 => {
            // PlatDownWaitUpStay
            if ev_do_plat(doom, line_idx, PlatType::DOWNWAITUPSTAY, 0) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        63 => {
            // Raise Door
            if ev_do_door(doom, line_idx, DoorType::NORMAL) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        64 => {
            // Raise Floor to ceiling
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        66 => {
            // Raise Floor 24 and change texture
            if ev_do_plat(doom, line_idx, PlatType::RAISEANDCHANGE, 24) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        67 => {
            // Raise Floor 32 and change texture
            if ev_do_plat(doom, line_idx, PlatType::RAISEANDCHANGE, 32) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        65 => {
            // Raise Floor Crush
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOORCRUSH) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        68 => {
            // Raise Plat to next highest floor and change texture
            if ev_do_plat(doom, line_idx, PlatType::RAISETONEARESTANDCHANGE, 0) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        69 => {
            // Raise Floor to next highest floor
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOORTONEAREST) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        70 => {
            // Turbo Lower Floor
            if ev_do_floor(doom, line_idx, FloorType::TURBOLOWER) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        114 => {
            // Blazing Door Raise
            if ev_do_door(doom, line_idx, DoorType::BLAZERAISE) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        115 => {
            // Blazing Door Open
            if ev_do_door(doom, line_idx, DoorType::BLAZEOPEN) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        116 => {
            // Blazing Door Close
            if ev_do_door(doom, line_idx, DoorType::BLAZECLOSE) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        123 => {
            // Blazing PlatDownWaitUpStay
            if ev_do_plat(doom, line_idx, PlatType::BLAZEDWUS, 0) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        132 => {
            // Raise Floor Turbo
            if ev_do_floor(doom, line_idx, FloorType::RAISEFLOORTURBO) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        99 | 134 | 136 => {
            // BlzOpenDoor BLUE / RED / YELLOW
            if ev_do_locked_door(doom, line_idx, DoorType::BLAZEOPEN, thing_idx) {
                change_switch_texture(doom, line_idx, true);
            }
        }
        138 => {
            // Light Turn On
            ev_light_turn_on(doom, line_idx, 255);
            change_switch_texture(doom, line_idx, true);
        }
        139 => {
            // Light Turn Off
            ev_light_turn_on(doom, line_idx, 35);
            change_switch_texture(doom, line_idx, true);
        }
        _ => {}
    }
    true
}

// P_CrossSpecialLine (p_spec.c): called every time a thing
// origin is about to cross a line with a non-0 special.
pub fn cross_special_line(doom: &mut Doom, line_idx: usize, side: i32, thing_idx: usize) {
    let special = doom.level.lines[line_idx].special;
    let player_idx = doom.level.mobjs[thing_idx].player;

    // Triggers that other things can activate.
    if player_idx.is_none() {
        // Things that should NOT trigger specials...
        match doom.level.mobjs[thing_idx].mobj_type {
            MobjType::ROCKET
            | MobjType::PLASMA
            | MobjType::BFG
            | MobjType::TROOPSHOT
            | MobjType::HEADSHOT
            | MobjType::BRUISERSHOT => return,
            _ => {}
        }
        let mut ok = false;
        match special {
            39 | 97 | 125 | 126 | 4 | 10 | 88 => {
                ok = true;
            }
            _ => {}
        }
        if !ok {
            return;
        }
    }

    match special {
        // TRIGGERS. All from here to RETRIGGERS.
        2 => {
            // Open Door
            ev_do_door(doom, line_idx, DoorType::OPEN);
            doom.level.lines[line_idx].special = 0;
        }
        3 => {
            // Close Door
            ev_do_door(doom, line_idx, DoorType::CLOSE);
            doom.level.lines[line_idx].special = 0;
        }
        4 => {
            // Raise Door
            ev_do_door(doom, line_idx, DoorType::NORMAL);
            doom.level.lines[line_idx].special = 0;
        }
        5 => {
            // Raise Floor
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR);
            doom.level.lines[line_idx].special = 0;
        }
        6 => {
            // Fast Ceiling Crush & Raise
            ev_do_ceiling(doom, line_idx, CeilingType::FASTCRUSHANDRAISE);
            doom.level.lines[line_idx].special = 0;
        }
        8 => {
            // Build Stairs
            ev_build_stairs(doom, line_idx, StairType::BUILD8);
            doom.level.lines[line_idx].special = 0;
        }
        10 => {
            // PlatDownWaitUp
            ev_do_plat(doom, line_idx, PlatType::DOWNWAITUPSTAY, 0);
            doom.level.lines[line_idx].special = 0;
        }
        12 => {
            // Light Turn On - brightest near
            ev_light_turn_on(doom, line_idx, 0);
            doom.level.lines[line_idx].special = 0;
        }
        13 => {
            // Light Turn On 255
            ev_light_turn_on(doom, line_idx, 255);
            doom.level.lines[line_idx].special = 0;
        }
        16 => {
            // Close Door 30
            ev_do_door(doom, line_idx, DoorType::CLOSE30THENOPEN);
            doom.level.lines[line_idx].special = 0;
        }
        17 => {
            // Start Light Strobing
            ev_start_light_strobing(doom, line_idx);
            doom.level.lines[line_idx].special = 0;
        }
        19 => {
            // Lower Floor
            ev_do_floor(doom, line_idx, FloorType::LOWERFLOOR);
            doom.level.lines[line_idx].special = 0;
        }
        22 => {
            // Raise floor to nearest height and change texture
            ev_do_plat(doom, line_idx, PlatType::RAISETONEARESTANDCHANGE, 0);
            doom.level.lines[line_idx].special = 0;
        }
        25 => {
            // Ceiling Crush and Raise
            ev_do_ceiling(doom, line_idx, CeilingType::CRUSHANDRAISE);
            doom.level.lines[line_idx].special = 0;
        }
        30 => {
            // Raise floor to shortest texture height
            ev_do_floor(doom, line_idx, FloorType::RAISETOTEXTURE);
            doom.level.lines[line_idx].special = 0;
        }
        35 => {
            // Lights Very Dark
            ev_light_turn_on(doom, line_idx, 35);
            doom.level.lines[line_idx].special = 0;
        }
        36 => {
            // Lower Floor (TURBO)
            ev_do_floor(doom, line_idx, FloorType::TURBOLOWER);
            doom.level.lines[line_idx].special = 0;
        }
        37 => {
            // LowerAndChange
            ev_do_floor(doom, line_idx, FloorType::LOWERANDCHANGE);
            doom.level.lines[line_idx].special = 0;
        }
        38 => {
            // Lower Floor To Lowest
            ev_do_floor(doom, line_idx, FloorType::LOWERFLOORTOLOWEST);
            doom.level.lines[line_idx].special = 0;
        }
        39 => {
            // TELEPORT!
            ev_teleport(doom, line_idx, side, thing_idx);
            doom.level.lines[line_idx].special = 0;
        }
        40 => {
            // RaiseCeilingLowerFloor
            ev_do_ceiling(doom, line_idx, CeilingType::RAISETOHIGHEST);
            ev_do_floor(doom, line_idx, FloorType::LOWERFLOORTOLOWEST);
            doom.level.lines[line_idx].special = 0;
        }
        44 => {
            // Ceiling Crush
            ev_do_ceiling(doom, line_idx, CeilingType::LOWERANDCRUSH);
            doom.level.lines[line_idx].special = 0;
        }
        52 => {
            // EXIT!
            doom.game.secretexit = false;
            doom.game.action = GameAction::COMPLETED;
        }
        53 => {
            // Perpetual Platform Raise
            ev_do_plat(doom, line_idx, PlatType::PERPETUALRAISE, 0);
            doom.level.lines[line_idx].special = 0;
        }
        54 => {
            // Platform Stop
            ev_stop_plat(doom, line_idx);
            doom.level.lines[line_idx].special = 0;
        }
        56 => {
            // Raise Floor Crush
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOORCRUSH);
            doom.level.lines[line_idx].special = 0;
        }
        57 => {
            // Ceiling Crush Stop
            ev_ceiling_crush_stop(doom, line_idx);
            doom.level.lines[line_idx].special = 0;
        }
        58 => {
            // Raise Floor 24
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR24);
            doom.level.lines[line_idx].special = 0;
        }
        59 => {
            // Raise Floor 24 And Change
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR24ANDCHANGE);
            doom.level.lines[line_idx].special = 0;
        }
        104 => {
            // Turn lights off in sector(tag)
            ev_turn_tag_lights_off(doom, line_idx);
            doom.level.lines[line_idx].special = 0;
        }
        108 => {
            // Blazing Door Raise
            ev_do_door(doom, line_idx, DoorType::BLAZERAISE);
            doom.level.lines[line_idx].special = 0;
        }
        109 => {
            // Blazing Door Open
            ev_do_door(doom, line_idx, DoorType::BLAZEOPEN);
            doom.level.lines[line_idx].special = 0;
        }
        100 => {
            // Build Stairs Turbo 16
            ev_build_stairs(doom, line_idx, StairType::TURBO16);
            doom.level.lines[line_idx].special = 0;
        }
        110 => {
            // Blazing Door Close
            ev_do_door(doom, line_idx, DoorType::BLAZECLOSE);
            doom.level.lines[line_idx].special = 0;
        }
        119 => {
            // Raise floor to nearest surr. floor
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOORTONEAREST);
            doom.level.lines[line_idx].special = 0;
        }
        121 => {
            // Blazing PlatDownWaitUpStay
            ev_do_plat(doom, line_idx, PlatType::BLAZEDWUS, 0);
            doom.level.lines[line_idx].special = 0;
        }
        124 => {
            // Secret EXIT (see special 51).
            doom.game.secretexit = true;
            doom.game.action = GameAction::COMPLETED;
        }
        125 => {
            // TELEPORT MonsterONLY
            if player_idx.is_none() {
                ev_teleport(doom, line_idx, side, thing_idx);
                doom.level.lines[line_idx].special = 0;
            }
        }
        130 => {
            // Raise Floor Turbo
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOORTURBO);
            doom.level.lines[line_idx].special = 0;
        }
        141 => {
            // Silent Ceiling Crush & Raise
            ev_do_ceiling(doom, line_idx, CeilingType::SILENTCRUSHANDRAISE);
            doom.level.lines[line_idx].special = 0;
        }
        // RETRIGGERS. All from here till end.
        72 => {
            // Ceiling Crush
            ev_do_ceiling(doom, line_idx, CeilingType::LOWERANDCRUSH);
        }
        73 => {
            // Ceiling Crush and Raise
            ev_do_ceiling(doom, line_idx, CeilingType::CRUSHANDRAISE);
        }
        74 => {
            // Ceiling Crush Stop
            ev_ceiling_crush_stop(doom, line_idx);
        }
        75 => {
            // Close Door
            ev_do_door(doom, line_idx, DoorType::CLOSE);
        }
        76 => {
            // Close Door 30
            ev_do_door(doom, line_idx, DoorType::CLOSE30THENOPEN);
        }
        77 => {
            // Fast Ceiling Crush & Raise
            ev_do_ceiling(doom, line_idx, CeilingType::FASTCRUSHANDRAISE);
        }
        79 => {
            // Lights Very Dark
            ev_light_turn_on(doom, line_idx, 35);
        }
        80 => {
            // Light Turn On - brightest near
            ev_light_turn_on(doom, line_idx, 0);
        }
        81 => {
            // Light Turn On 255
            ev_light_turn_on(doom, line_idx, 255);
        }
        82 => {
            // Lower Floor To Lowest
            ev_do_floor(doom, line_idx, FloorType::LOWERFLOORTOLOWEST);
        }
        83 => {
            // Lower Floor
            ev_do_floor(doom, line_idx, FloorType::LOWERFLOOR);
        }
        84 => {
            // LowerAndChange
            ev_do_floor(doom, line_idx, FloorType::LOWERANDCHANGE);
        }
        86 => {
            // Open Door
            ev_do_door(doom, line_idx, DoorType::OPEN);
        }
        87 => {
            // Perpetual Platform Raise
            ev_do_plat(doom, line_idx, PlatType::PERPETUALRAISE, 0);
        }
        88 => {
            // PlatDownWaitUp
            ev_do_plat(doom, line_idx, PlatType::DOWNWAITUPSTAY, 0);
        }
        89 => {
            // Platform Stop
            ev_stop_plat(doom, line_idx);
        }
        90 => {
            // Raise Door
            ev_do_door(doom, line_idx, DoorType::NORMAL);
        }
        91 => {
            // Raise Floor
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR);
        }
        92 => {
            // Raise Floor 24
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR24);
        }
        93 => {
            // Raise Floor 24 And Change
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR24ANDCHANGE);
        }
        94 => {
            // Raise Floor Crush
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOORCRUSH);
        }
        95 => {
            // Raise floor to nearest height and change texture.
            ev_do_plat(doom, line_idx, PlatType::RAISETONEARESTANDCHANGE, 0);
        }
        96 => {
            // Raise floor to shortest texture height
            ev_do_floor(doom, line_idx, FloorType::RAISETOTEXTURE);
        }
        97 => {
            // TELEPORT!
            ev_teleport(doom, line_idx, side, thing_idx);
        }
        98 => {
            // Lower Floor (TURBO)
            ev_do_floor(doom, line_idx, FloorType::TURBOLOWER);
        }
        105 => {
            // Blazing Door Raise
            ev_do_door(doom, line_idx, DoorType::BLAZERAISE);
        }
        106 => {
            // Blazing Door Open
            ev_do_door(doom, line_idx, DoorType::BLAZEOPEN);
        }
        107 => {
            // Blazing Door Close
            ev_do_door(doom, line_idx, DoorType::BLAZECLOSE);
        }
        120 => {
            // Blazing PlatDownWaitUpStay.
            ev_do_plat(doom, line_idx, PlatType::BLAZEDWUS, 0);
        }
        126 => {
            // TELEPORT MonsterONLY.
            if player_idx.is_none() {
                ev_teleport(doom, line_idx, side, thing_idx);
            }
        }
        128 => {
            // Raise To Nearest Floor
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOORTONEAREST);
        }
        129 => {
            // Raise Floor Turbo
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOORTURBO);
        }
        _ => {}
    }
}

// P_ShootSpecialLine (p_spec.c): called when a thing shoots a
// special line.
pub fn shoot_special_line(doom: &mut Doom, thing_idx: usize, line_idx: usize) {
    let special = doom.level.lines[line_idx].special;
    // Impacts that other things can activate.
    if doom.level.mobjs[thing_idx].player.is_none() {
        let mut ok = false;
        match special {
            46 => {
                // OPEN DOOR IMPACT
                ok = true;
            }
            _ => {}
        }
        if !ok {
            return;
        }
    }
    match special {
        24 => {
            // RAISE FLOOR
            ev_do_floor(doom, line_idx, FloorType::RAISEFLOOR);
            change_switch_texture(doom, line_idx, false);
        }
        46 => {
            // OPEN DOOR
            ev_do_door(doom, line_idx, DoorType::OPEN);
            change_switch_texture(doom, line_idx, true);
        }
        47 => {
            // RAISE FLOOR NEAR AND CHANGE
            ev_do_plat(doom, line_idx, PlatType::RAISETONEARESTANDCHANGE, 0);
            change_switch_texture(doom, line_idx, false);
        }
        _ => {}
    }
}

// Switch texture pairs (alphSwitchList in p_switch.c): every
// episode's pairs. The C code filters by gamemode episode at
// init, but a switch texture from another episode cannot appear
// on a side in that episode's IWAD, so the full list behaves
// the same on real WADs. Names are [u8; 8] texture names.
const SWITCH_NAMES: [[u8; 8]; 80] = [
    *b"SW1BRCOM", *b"SW2BRCOM",
    *b"SW1BRN1\0", *b"SW2BRN1\0",
    *b"SW1BRN2\0", *b"SW2BRN2\0",
    *b"SW1BRNGN", *b"SW2BRNGN",
    *b"SW1BROWN", *b"SW2BROWN",
    *b"SW1COMM\0", *b"SW2COMM\0",
    *b"SW1COMP\0", *b"SW2COMP\0",
    *b"SW1DIRT\0", *b"SW2DIRT\0",
    *b"SW1EXIT\0", *b"SW2EXIT\0",
    *b"SW1GRAY\0", *b"SW2GRAY\0",
    *b"SW1GRAY1", *b"SW2GRAY1",
    *b"SW1METAL", *b"SW2METAL",
    *b"SW1PIPE\0", *b"SW2PIPE\0",
    *b"SW1SLAD\0", *b"SW2SLAD\0",
    *b"SW1STARG", *b"SW2STARG",
    *b"SW1STON1", *b"SW2STON1",
    *b"SW1STON2", *b"SW2STON2",
    *b"SW1STONE", *b"SW2STONE",
    *b"SW1STRTN", *b"SW2STRTN",
    *b"SW1BLUE\0", *b"SW2BLUE\0",
    *b"SW1CMT\0\0", *b"SW2CMT\0\0",
    *b"SW1GARG\0", *b"SW2GARG\0",
    *b"SW1GSTON", *b"SW2GSTON",
    *b"SW1HOT\0\0", *b"SW2HOT\0\0",
    *b"SW1LION\0", *b"SW2LION\0",
    *b"SW1SATYR", *b"SW2SATYR",
    *b"SW1SKIN\0", *b"SW2SKIN\0",
    *b"SW1VINE\0", *b"SW2VINE\0",
    *b"SW1WOOD\0", *b"SW2WOOD\0",
    *b"SW1PANEL", *b"SW2PANEL",
    *b"SW1ROCK\0", *b"SW2ROCK\0",
    *b"SW1MET2\0", *b"SW2MET2\0",
    *b"SW1WDMET", *b"SW2WDMET",
    *b"SW1BRIK\0", *b"SW2BRIK\0",
    *b"SW1MOD1\0", *b"SW2MOD1\0",
    *b"SW1ZIM\0\0", *b"SW2ZIM\0\0",
    *b"SW1STON6", *b"SW2STON6",
    *b"SW1TEK\0\0", *b"SW2TEK\0\0",
    *b"SW1MARB\0", *b"SW2MARB\0",
    *b"SW1SKULL", *b"SW2SKULL",
];

// P_ChangeSwitchTexture (p_switch.c): change a wall switch
// texture to its opposite. With use_again=true the texture is
// a button: vanilla starts a 35-tic timer that restores it.
// That timer has no Level storage yet (see header), so the
// swap itself is done here and the timed revert is pending
// that storage. (Sound: phase 5.)
// P_StartButton (p_switch.c): start a button counting
// down till it turns off. If this line already has a
// live button, the press is ignored (the texture stays
// swapped and the original timer keeps running). If no
// slot is free, vanilla I_Errors ("P_StartButton: no
// button slots left!") â€” the guest aborts the same way
// (crate::doom::i_error); silently skipping would let
// the game continue in a state vanilla never reaches.
pub fn start_button(doom: &mut Doom, line_idx: usize, where_: u8, texture: [u8; 8]) {
    let mut i: usize = 0;
    while i < MAXBUTTONS {
        if doom.level.buttons[i].btimer != 0
            && doom.level.buttons[i].line == Some(line_idx)
        {
            return;
        }
        i = i + 1;
    }
    let i = match free_button_slot(doom) {
        Some(i) => i,
        None => crate::doom::i_error("P_StartButton: no button slots left!"),
    };
    let sidenum = doom.level.lines[line_idx].sidenum[0];
    let sector = if sidenum >= 0 {
        doom.level.sides[sidenum as usize].sector
    } else {
        0
    };
    doom.level.buttons[i].line = Some(line_idx);
    doom.level.buttons[i].where_ = where_;
    doom.level.buttons[i].btexture = texture;
    doom.level.buttons[i].btimer = BUTTONTIME;
    doom.level.buttons[i].sector = sector;
}

// The first free button slot, if any (p_switch.c scans for
// !buttonlist[i].btimer). Factored out so tests can pin the
// full-list decision without triggering the I_Error abort
// (cargo test --release builds with panic=abort, so a test
// that filled the list and pressed another button would
// abort the whole test binary).
fn free_button_slot(doom: &Doom) -> Option<usize> {
    let mut i: usize = 0;
    while i < MAXBUTTONS {
        if doom.level.buttons[i].btimer == 0 {
            return Some(i);
        }
        i = i + 1;
    }
    None
}

pub fn change_switch_texture(doom: &mut Doom, line_idx: usize, use_again: bool) {
    if !use_again {
        doom.level.lines[line_idx].special = 0;
    }
    let sidenum = doom.level.lines[line_idx].sidenum[0];
    if sidenum < 0 {
        return;
    }
    let side = sidenum as usize;
    let tex_top = doom.level.sides[side].toptexture;
    let tex_mid = doom.level.sides[side].midtexture;
    let tex_bot = doom.level.sides[side].bottomtexture;
    // The C loop checks, per switch-list entry in order, the top
    // texture, then the middle, then the bottom, and swaps the
    // first match to its pair (entry i^1).
    // EXIT SWITCH? (p_switch.c P_ChangeSwitchTexture)
    let switch_sound = if doom.level.lines[line_idx].special == 11 {
        SfxId::SWTCHX
    } else {
        SfxId::SWTCHN
    };
    let switch_sector = doom.level.sides[side].sector;
    let mut i: usize = 0;
    while i < SWITCH_NAMES.len() {
        if SWITCH_NAMES[i] == tex_top {
            doom.s_start_sound_sector(switch_sector, switch_sound);
            doom.level.sides[side].toptexture = SWITCH_NAMES[i ^ 1];
            // P_StartButton(line, top, ...) when use_again â€”
            // the button stores the ORIGINAL texture and
            // update_specials restores it after BUTTONTIME.
            if use_again {
                start_button(doom, line_idx, 0, SWITCH_NAMES[i]);
            }
            return;
        } else if SWITCH_NAMES[i] == tex_mid {
            doom.s_start_sound_sector(switch_sector, switch_sound);
            doom.level.sides[side].midtexture = SWITCH_NAMES[i ^ 1];
            if use_again {
                start_button(doom, line_idx, 1, SWITCH_NAMES[i]);
            }
            return;
        } else if SWITCH_NAMES[i] == tex_bot {
            doom.s_start_sound_sector(switch_sector, switch_sound);
            doom.level.sides[side].bottomtexture = SWITCH_NAMES[i ^ 1];
            if use_again {
                start_button(doom, line_idx, 2, SWITCH_NAMES[i]);
            }
            return;
        }
        i = i + 1;
    }
}

// ----------------------------------------------------------------
// Think functions (called by the parent's P_Ticker; struct by
// value in, Option<SameStruct> out â€” Some keeps thinking, None
// finishes and the function clears sectors[sector].specialdata
// itself before returning None).
// ----------------------------------------------------------------

// T_VerticalDoor (p_doors.c).
pub fn think_door(doom: &mut Doom, mut door: Door) -> Option<Door> {
    match door.direction {
        0 => {
            // WAITING
            door.topcountdown -= 1;
            if door.topcountdown == 0 {
                match door.kind {
                    DoorType::BLAZERAISE => {
                        door.direction = -1;
                        doom.s_start_sound_sector(door.sector, SfxId::BDCLS);
                    }
                    DoorType::NORMAL => {
                        door.direction = -1;
                        doom.s_start_sound_sector(door.sector, SfxId::DORCLS);
                    }
                    DoorType::CLOSE30THENOPEN => {
                        door.direction = 1;
                        doom.s_start_sound_sector(door.sector, SfxId::DOROPN);
                    }
                    _ => {}
                }
            }
        }
        2 => {
            // INITIAL WAIT
            door.topcountdown -= 1;
            if door.topcountdown == 0 {
                match door.kind {
                    DoorType::RAISEIN5MINS => {
                        door.direction = 1;
                        door.kind = DoorType::NORMAL;
                        doom.s_start_sound_sector(door.sector, SfxId::DOROPN);
                    }
                    _ => {}
                }
            }
        }
        -1 => {
            // DOWN
            let dest = doom.level.sectors[door.sector].floorheight;
            let res = move_plane(doom, door.sector, door.speed, dest, false, 1, door.direction);
            if res == MoveResult::PASTDEST {
                match door.kind {
                    DoorType::BLAZERAISE | DoorType::BLAZECLOSE => {
                        clear_specialdata(doom, door.sector);
                        doom.s_start_sound_sector(door.sector, SfxId::BDCLS);
                        return None;
                    }
                    DoorType::NORMAL | DoorType::CLOSE => {
                        clear_specialdata(doom, door.sector);
                        return None;
                    }
                    DoorType::CLOSE30THENOPEN => {
                        door.direction = 0;
                        door.topcountdown = TICRATE * 30;
                    }
                    _ => {}
                }
            } else if res == MoveResult::CRUSHED {
                match door.kind {
                    DoorType::BLAZECLOSE | DoorType::CLOSE => {
                        // DO NOT GO BACK UP!
                    }
                    _ => {
                        door.direction = 1;
                        doom.s_start_sound_sector(door.sector, SfxId::DOROPN);
                    }
                }
            }
        }
        1 => {
            // UP
            let res = move_plane(doom, door.sector, door.speed, door.topheight, false, 1, door.direction);
            if res == MoveResult::PASTDEST {
                match door.kind {
                    DoorType::BLAZERAISE | DoorType::NORMAL => {
                        door.direction = 0;
                        door.topcountdown = door.topwait;
                    }
                    DoorType::CLOSE30THENOPEN | DoorType::BLAZEOPEN | DoorType::OPEN => {
                        clear_specialdata(doom, door.sector);
                        return None;
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    Some(door)
}

// T_MoveFloor (p_floor.c).
pub fn think_floor(doom: &mut Doom, floor: Floor) -> Option<Floor> {
    let res = move_plane(
        doom,
        floor.sector,
        floor.speed,
        floor.floordestheight,
        floor.crush,
        0,
        floor.direction,
    );
    if doom.level.leveltime & 7 == 0 {
        doom.s_start_sound_sector(floor.sector, SfxId::STNMOV);
    }
    if res == MoveResult::PASTDEST {
        let sector = floor.sector;
        clear_specialdata(doom, sector);
        if floor.direction == 1 {
            if floor.kind == FloorType::DONUTRAISE {
                doom.level.sectors[sector].special = floor.newspecial;
                doom.level.sectors[sector].floorpic = floor.texture;
            }
        } else if floor.direction == -1 {
            if floor.kind == FloorType::LOWERANDCHANGE {
                doom.level.sectors[sector].special = floor.newspecial;
                doom.level.sectors[sector].floorpic = floor.texture;
            }
        }
        doom.s_start_sound_sector(sector, SfxId::PSTOP);
        return None;
    }
    Some(floor)
}

// T_MoveCeiling (p_ceilng.c).
pub fn think_ceiling(doom: &mut Doom, mut ceiling: Ceiling) -> Option<Ceiling> {
    match ceiling.direction {
        0 => {
            // IN STASIS
        }
        1 => {
            // UP
            let res = move_plane(doom, ceiling.sector, ceiling.speed, ceiling.topheight, false, 1, 1);
            if doom.level.leveltime & 7 == 0
                && ceiling.kind != CeilingType::SILENTCRUSHANDRAISE
            {
                doom.s_start_sound_sector(ceiling.sector, SfxId::STNMOV);
            }
            if res == MoveResult::PASTDEST {
                match ceiling.kind {
                    CeilingType::RAISETOHIGHEST => {
                        clear_specialdata(doom, ceiling.sector);
                        return None;
                    }
                    CeilingType::SILENTCRUSHANDRAISE
                    | CeilingType::FASTCRUSHANDRAISE
                    | CeilingType::CRUSHANDRAISE => {
                        if ceiling.kind == CeilingType::SILENTCRUSHANDRAISE {
                            doom.s_start_sound_sector(ceiling.sector, SfxId::PSTOP);
                        }
                        ceiling.direction = -1;
                    }
                    _ => {}
                }
            }
        }
        -1 => {
            // DOWN
            let res = move_plane(
                doom,
                ceiling.sector,
                ceiling.speed,
                ceiling.bottomheight,
                ceiling.crush,
                1,
                -1,
            );
            if doom.level.leveltime & 7 == 0
                && ceiling.kind != CeilingType::SILENTCRUSHANDRAISE
            {
                doom.s_start_sound_sector(ceiling.sector, SfxId::STNMOV);
            }
            if res == MoveResult::PASTDEST {
                match ceiling.kind {
                    CeilingType::SILENTCRUSHANDRAISE | CeilingType::CRUSHANDRAISE => {
                        if ceiling.kind == CeilingType::SILENTCRUSHANDRAISE {
                            doom.s_start_sound_sector(ceiling.sector, SfxId::PSTOP);
                        }
                        ceiling.speed = CEILSPEED;
                        ceiling.direction = 1;
                    }
                    CeilingType::FASTCRUSHANDRAISE => {
                        ceiling.direction = 1;
                    }
                    CeilingType::LOWERANDCRUSH | CeilingType::LOWERTOFLOOR => {
                        clear_specialdata(doom, ceiling.sector);
                        return None;
                    }
                    _ => {}
                }
            } else if res == MoveResult::CRUSHED {
                match ceiling.kind {
                    CeilingType::SILENTCRUSHANDRAISE
                    | CeilingType::CRUSHANDRAISE
                    | CeilingType::LOWERANDCRUSH => {
                        ceiling.speed = CEILSPEED / 8;
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    Some(ceiling)
}

// T_PlatRaise (p_plats.c).
pub fn think_plat(doom: &mut Doom, mut plat: Plat) -> Option<Plat> {
    match plat.status {
        PlatStatus::UP => {
            let res = move_plane(doom, plat.sector, plat.speed, plat.high, plat.crush, 0, 1);
            if doom.level.leveltime & 7 == 0
                && (plat.kind == PlatType::RAISEANDCHANGE
                    || plat.kind == PlatType::RAISETONEARESTANDCHANGE)
            {
                doom.s_start_sound_sector(plat.sector, SfxId::STNMOV);
            }
            if res == MoveResult::CRUSHED && !plat.crush {
                plat.count = plat.wait;
                plat.status = PlatStatus::DOWN;
                doom.s_start_sound_sector(plat.sector, SfxId::PSTART);
            } else if res == MoveResult::PASTDEST {
                plat.count = plat.wait;
                plat.status = PlatStatus::WAITING;
                doom.s_start_sound_sector(plat.sector, SfxId::PSTOP);
                match plat.kind {
                    PlatType::BLAZEDWUS
                    | PlatType::DOWNWAITUPSTAY
                    | PlatType::RAISEANDCHANGE
                    | PlatType::RAISETONEARESTANDCHANGE => {
                        clear_specialdata(doom, plat.sector);
                        return None;
                    }
                    _ => {}
                }
            }
        }
        PlatStatus::DOWN => {
            let res = move_plane(doom, plat.sector, plat.speed, plat.low, false, 0, -1);
            if res == MoveResult::PASTDEST {
                plat.count = plat.wait;
                plat.status = PlatStatus::WAITING;
                doom.s_start_sound_sector(plat.sector, SfxId::PSTOP);
            }
        }
        PlatStatus::WAITING => {
            plat.count -= 1;
            if plat.count == 0 {
                if doom.level.sectors[plat.sector].floorheight == plat.low {
                    plat.status = PlatStatus::UP;
                } else {
                    plat.status = PlatStatus::DOWN;
                }
                doom.s_start_sound_sector(plat.sector, SfxId::PSTART);
            }
        }
        PlatStatus::INSTASIS => {}
    }
    Some(plat)
}

// T_LightFlash (p_lights.c).
pub fn think_light_flash(doom: &mut Doom, mut flash: LightFlash) -> Option<LightFlash> {
    flash.count -= 1;
    if flash.count != 0 {
        return Some(flash);
    }
    let sector = flash.sector;
    if doom.level.sectors[sector].lightlevel == flash.maxlight {
        doom.level.sectors[sector].lightlevel = flash.minlight;
        flash.count = (doom.random.next_p() as i32 & flash.mintime) + 1;
    } else {
        doom.level.sectors[sector].lightlevel = flash.maxlight;
        flash.count = (doom.random.next_p() as i32 & flash.maxtime) + 1;
    }
    Some(flash)
}

// T_StrobeFlash (p_lights.c).
pub fn think_strobe(doom: &mut Doom, mut strobe: Strobe) -> Option<Strobe> {
    strobe.count -= 1;
    if strobe.count != 0 {
        return Some(strobe);
    }
    let sector = strobe.sector;
    if doom.level.sectors[sector].lightlevel == strobe.minlight {
        doom.level.sectors[sector].lightlevel = strobe.maxlight;
        strobe.count = strobe.brighttime;
    } else {
        doom.level.sectors[sector].lightlevel = strobe.minlight;
        strobe.count = strobe.darktime;
    }
    Some(strobe)
}

// T_Glow (p_lights.c).
pub fn think_glow(doom: &mut Doom, mut glow: Glow) -> Option<Glow> {
    let sector = glow.sector;
    match glow.direction {
        -1 => {
            // DOWN
            doom.level.sectors[sector].lightlevel -= GLOWSPEED;
            if doom.level.sectors[sector].lightlevel <= glow.minlight {
                doom.level.sectors[sector].lightlevel += GLOWSPEED;
                glow.direction = 1;
            }
        }
        1 => {
            // UP
            doom.level.sectors[sector].lightlevel += GLOWSPEED;
            if doom.level.sectors[sector].lightlevel >= glow.maxlight {
                doom.level.sectors[sector].lightlevel -= GLOWSPEED;
                glow.direction = -1;
            }
        }
        _ => {}
    }
    Some(glow)
}

// T_FireFlicker (p_lights.c).
pub fn think_fire_flicker(doom: &mut Doom, mut flicker: FireFlicker) -> Option<FireFlicker> {
    flicker.count -= 1;
    if flicker.count != 0 {
        return Some(flicker);
    }
    let amount = (doom.random.next_p() as i32 & 3) * 16;
    let sector = flicker.sector;
    if doom.level.sectors[sector].lightlevel - amount < flicker.minlight {
        doom.level.sectors[sector].lightlevel = flicker.minlight;
    } else {
        doom.level.sectors[sector].lightlevel = flicker.maxlight - amount;
    }
    flicker.count = 4;
    Some(flicker)
}
