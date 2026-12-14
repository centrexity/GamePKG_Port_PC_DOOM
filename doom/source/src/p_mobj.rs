// Map objects (p_mobj.h).
//
// Mobjs live in `Level.mobjs` and are addressed by index
// (never by reference — see the Phase 3 contract). Removal is
// a tombstone (`removed`); the Vec is never compacted during a
// level, so indices (targets, tracers, thinker links) stay
// valid. The thinker functions live below the struct; this
// file is filled in by the p_mobj work.

use crate::fixed::Fixed;
use crate::info::{MobjType, SpriteNum, StateNum};
use crate::sounds::SfxId;
use crate::p_mapdata::MapThing;
use crate::tables::Angle;

pub const MF_SPECIAL: i32 = 1;
pub const MF_SOLID: i32 = 2;
pub const MF_SHOOTABLE: i32 = 4;
pub const MF_NOSECTOR: i32 = 8;
pub const MF_NOBLOCKMAP: i32 = 16;
pub const MF_AMBUSH: i32 = 32;
pub const MF_JUSTHIT: i32 = 64;
pub const MF_JUSTATTACKED: i32 = 128;
pub const MF_SPAWNCEILING: i32 = 256;
pub const MF_NOGRAVITY: i32 = 512;
pub const MF_DROPOFF: i32 = 0x400;
pub const MF_PICKUP: i32 = 0x800;
pub const MF_NOCLIP: i32 = 0x1000;
pub const MF_SLIDE: i32 = 0x2000;
pub const MF_FLOAT: i32 = 0x4000;
pub const MF_TELEPORT: i32 = 0x8000;
pub const MF_MISSILE: i32 = 0x10000;
pub const MF_DROPPED: i32 = 0x20000;
pub const MF_SHADOW: i32 = 0x40000;
pub const MF_NOBLOOD: i32 = 0x80000;
pub const MF_CORPSE: i32 = 0x100000;
pub const MF_INFLOAT: i32 = 0x200000;
pub const MF_COUNTKILL: i32 = 0x400000;
pub const MF_COUNTITEM: i32 = 0x800000;
pub const MF_SKULLFLY: i32 = 0x1000000;
pub const MF_NOTDMATCH: i32 = 0x2000000;
pub const MF_TRANSLATION: i32 = 0xc000000;
pub const MF_TRANSSHIFT: i32 = 26;

pub const ONFLOORZ: Fixed = Fixed::MIN;
pub const ONCEILINGZ: Fixed = Fixed::MAX;

pub struct Mobj {
    pub x: Fixed,
    pub y: Fixed,
    pub z: Fixed,
    pub momx: Fixed,
    pub momy: Fixed,
    pub momz: Fixed,
    pub angle: Angle,
    pub sprite: SpriteNum,
    pub frame: i32,
    pub floorz: Fixed,
    pub ceilingz: Fixed,
    pub radius: Fixed,
    pub height: Fixed,
    pub validcount: i32,
    pub mobj_type: MobjType,
    pub tics: i32,
    pub state: StateNum,
    pub flags: i32,
    pub health: i32,
    pub movedir: i32,
    pub movecount: i32,
    pub target: Option<usize>,
    pub reactiontime: i32,
    pub threshold: i32,
    pub player: Option<usize>,
    pub lastlook: i32,
    pub spawnpoint: MapThing,
    pub tracer: Option<usize>,
    pub subsector: usize,
    pub removed: bool,
    pub thinker: usize,
}

impl Mobj {
    pub fn new() -> Mobj {
        Mobj {
            x: 0,
            y: 0,
            z: 0,
            momx: 0,
            momy: 0,
            momz: 0,
            angle: 0,
            sprite: SpriteNum::Troo,
            frame: 0,
            floorz: 0,
            ceilingz: 0,
            radius: 0,
            height: 0,
            validcount: 0,
            mobj_type: MobjType::Player,
            tics: 0,
            state: StateNum::Null,
            flags: 0,
            health: 0,
            movedir: 0,
            movecount: 0,
            target: None,
            reactiontime: 0,
            threshold: 0,
            player: None,
            lastlook: 0,
            spawnpoint: MapThing::new(),
            tracer: None,
            subsector: 0,
            removed: false,
            thinker: usize::MAX,
        }
    }
}

// Mobj thinker / spawn functions (p_mobj.c).
//
// Notes on the C translation (see the Phase 3 contract — the
// contract wins where it disagrees with the C source):
// - P_TouchSpecialThing is NOT called from mobj_thinker: in
//   the C code it runs from PIT_CheckThing inside P_TryMove
//   (p_map.rs), not from the thinker.
// - Sound calls (S_StartSound, S_StopSound) are Phase 5 and
//   are wired in (teleport fogs, missile seesounds,
//   explode_missile deathsound, hard-landing oof, stop on
//   removal).
// - The lost-soul bounce test is `gameversion >=
//   exe_ultimate` in C; the guest reads
//   `doom.identity.version >= GameVersion::ExeUltimate`.
// - The sky check in xy_movement is
//   `ceilingline->backsector->ceilingpic == skyflatnum` in C;
//   the guest stores flat NAMES, and the sky flat is always
//   "F_SKY1", so the name is compared directly.
// - spawn_puff's S_PUFF3 switch reads the `attackrange`
//   global (MELEERANGE for a punch); the guest keeps it on
//   Level, set by p_map::line_attack / aim_line_attack.
// - remove_mobj returns early when the mobj is already a
//   tombstone; the C code would re-queue the item respawn.
// - set_mobj_state returns false when an action removes the
//   mobj; the C code reads the freed mobj there.

use crate::d_iwad::{GameVersion, Skill};
use crate::doom::Doom;
use crate::fixed::{fixed_mul, FRACBITS, FRACUNIT};
use crate::g_game::{MAXPLAYERS, TICRATE};
use crate::info::{MobjAction, MOBJINFO, NUMMOBJTYPES, STATES};
use crate::p_tick::{add_thinker, Thinker};
use crate::tables::{
    fine_cosine, fine_sine, ANG45,
};

// p_local.h constants.
const STOPSPEED: Fixed = 0x1000;
const FRICTION: Fixed = 0xe800;
const MAXMOVE: Fixed = 30 * FRACUNIT;
const FLOATSPEED: Fixed = FRACUNIT * 4;
const GRAVITY: Fixed = FRACUNIT;
// doomdef.h: mapthing option bit.
const MTF_AMBUSH: i32 = 8;
// p_local.h: item respawn queue size (also Level's array size).
const ITEMQUESIZE: usize = 128;
// d_player.h cheats: CF_NOCLIP=1, CF_GODMODE=2, CF_NOMOMENTUM=4.
const CF_NOMOMENTUM: i32 = 4;

pub fn mobj_alive(doom: &Doom, idx: usize) -> bool {
    idx < doom.level.mobjs.len() && !doom.level.mobjs[idx].removed
}

pub fn spawn_mobj(doom: &mut Doom, x: Fixed, y: Fixed, z: Fixed, mtype: MobjType) -> usize {
    let info = MOBJINFO[mtype as usize];
    let mut mobj = Mobj::new();
    mobj.mobj_type = mtype;
    mobj.x = x;
    mobj.y = y;
    mobj.radius = info.radius;
    mobj.height = info.height;
    mobj.flags = info.flags;
    mobj.health = info.spawnhealth;

    if doom.game.skill != Skill::Nightmare {
        mobj.reactiontime = info.reactiontime;
    }

    mobj.lastlook = (doom.random.next_p() as usize % MAXPLAYERS) as i32;
    // Do not set the state with set_mobj_state, because
    // action routines can not be called yet.
    let st = STATES[info.spawnstate as usize];
    mobj.state = info.spawnstate;
    mobj.tics = st.tics;
    mobj.sprite = st.sprite;
    mobj.frame = st.frame;

    doom.level.mobjs.push(mobj);
    let idx = doom.level.mobjs.len() - 1;

    // Set subsector and/or block links.
    crate::p_maputl::set_thing_position(doom, idx);

    // floorz/ceilingz come from the subsector's sector. A
    // loaded level always has sectors; the guard only covers
    // a hand-built test level with none.
    let sub = doom.level.mobjs[idx].subsector;
    if sub < doom.level.subsectors.len() {
        let sec = doom.level.subsectors[sub].sector;
        if sec < doom.level.sectors.len() {
            doom.level.mobjs[idx].floorz = doom.level.sectors[sec].floorheight;
            doom.level.mobjs[idx].ceilingz = doom.level.sectors[sec].ceilingheight;
        }
    }

    if z == ONFLOORZ {
        let floorz = doom.level.mobjs[idx].floorz;
        doom.level.mobjs[idx].z = floorz;
    } else if z == ONCEILINGZ {
        let ceilingz = doom.level.mobjs[idx].ceilingz;
        doom.level.mobjs[idx].z = ceilingz - info.height;
    } else {
        doom.level.mobjs[idx].z = z;
    }

    let thinker = add_thinker(doom, Thinker::Mobj(idx));
    doom.level.mobjs[idx].thinker = thinker;
    idx
}

pub fn remove_mobj(doom: &mut Doom, idx: usize) {
    if idx >= doom.level.mobjs.len() || doom.level.mobjs[idx].removed {
        return;
    }
    let flags = doom.level.mobjs[idx].flags;
    let mtype = doom.level.mobjs[idx].mobj_type;
    if (flags & MF_SPECIAL) != 0
        && (flags & MF_DROPPED) == 0
        && mtype != MobjType::Inv
        && mtype != MobjType::Ins
    {
        let head = doom.level.iquehead;
        doom.level.itemrespawnque[head] = doom.level.mobjs[idx].spawnpoint;
        doom.level.itemrespawntime[head] = doom.level.leveltime;
        doom.level.iquehead = (head + 1) & (ITEMQUESIZE - 1);

        // Lose one off the end?
        if doom.level.iquehead == doom.level.iquetail {
            doom.level.iquetail = (doom.level.iquetail + 1) & (ITEMQUESIZE - 1);
        }
    }

    // Unlink from sector and block lists.
    crate::p_maputl::unset_thing_position(doom, idx);

    doom.s_stop_sound(Some(idx));

    doom.level.mobjs[idx].removed = true;
    let thinker = doom.level.mobjs[idx].thinker;
    if thinker < doom.level.thinkers.len() {
        doom.level.thinkers[thinker] = Thinker::Dead;
    }
}

// The C code substitutes a static dummy mobj for a NULL
// pointer so callers can read x/y/z/flags without crashing.
// The guest has no null pointers; the "null" case is an
// out-of-range index (e.g. usize::MAX for None), which gets a
// fresh zeroed dummy mobj in the level (never thought: no
// thinker entry, so it just sits in the Vec).
pub fn subst_null_mobj(doom: &mut Doom, idx: usize) -> usize {
    if idx < doom.level.mobjs.len() {
        return idx;
    }
    let dummy = Mobj::new();
    doom.level.mobjs.push(dummy);
    doom.level.mobjs.len() - 1
}

pub fn set_mobj_state(doom: &mut Doom, idx: usize, state: StateNum) -> bool {
    let mut state = state;
    loop {
        if state == StateNum::Null {
            doom.level.mobjs[idx].state = StateNum::Null;
            remove_mobj(doom, idx);
            return false;
        }

        let st = STATES[state as usize];
        doom.level.mobjs[idx].state = state;
        doom.level.mobjs[idx].tics = st.tics;
        doom.level.mobjs[idx].sprite = st.sprite;
        doom.level.mobjs[idx].frame = st.frame;

        // Modified handling: call action functions when the
        // state is set.
        run_action(doom, idx, st.action);

        // The action may have removed the mobj; stop instead
        // of reading it further (see the file header note).
        if doom.level.mobjs[idx].removed {
            return false;
        }
        if doom.level.mobjs[idx].tics != 0 {
            break;
        }
        state = st.next;
    }
    true
}

pub fn mobj_thinker(doom: &mut Doom, idx: usize) {
    // Momentum movement.
    let momx = doom.level.mobjs[idx].momx;
    let momy = doom.level.mobjs[idx].momy;
    let skullfly = (doom.level.mobjs[idx].flags & MF_SKULLFLY) != 0;
    if momx != 0 || momy != 0 || skullfly {
        xy_movement(doom, idx);
        // mobj was removed
        if doom.level.mobjs[idx].removed {
            return;
        }
    }
    let z = doom.level.mobjs[idx].z;
    let floorz = doom.level.mobjs[idx].floorz;
    let momz = doom.level.mobjs[idx].momz;
    if z != floorz || momz != 0 {
        z_movement(doom, idx);
        // mobj was removed
        if doom.level.mobjs[idx].removed {
            return;
        }
    }

    // Cycle through states, calling action functions at
    // transitions.
    if doom.level.mobjs[idx].tics != -1 {
        doom.level.mobjs[idx].tics -= 1;

        // You can cycle through multiple states in a tic.
        if doom.level.mobjs[idx].tics == 0 {
            let state = doom.level.mobjs[idx].state;
            let next = STATES[state as usize].next;
            if !set_mobj_state(doom, idx, next) {
                return; // freed itself
            }
        }
    } else {
        // Check for nightmare respawn.
        if (doom.level.mobjs[idx].flags & MF_COUNTKILL) == 0 {
            return;
        }
        if !doom.game.respawn_monsters {
            return;
        }
        doom.level.mobjs[idx].movecount += 1;
        if doom.level.mobjs[idx].movecount < 12 * TICRATE {
            return;
        }
        if (doom.level.leveltime & 31) != 0 {
            return;
        }
        if doom.random.next_p() > 4 {
            return;
        }
        nightmare_respawn(doom, idx);
    }
}

// True when the line that blocked a missile's XY move is a
// sky ceiling (the C hack that keeps missiles from exploding
// against the sky; it does not handle sky floors).
fn ceiling_is_sky(doom: &Doom) -> bool {
    let line = match doom.level.ceilingline {
        Some(l) => l,
        None => return false,
    };
    if line >= doom.level.lines.len() {
        return false;
    }
    let back = match doom.level.lines[line].backsector {
        Some(b) => b,
        None => return false,
    };
    if back >= doom.level.sectors.len() {
        return false;
    }
    doom.level.sectors[back].ceilingpic == *b"F_SKY1\0\0"
}

pub fn xy_movement(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].momx == 0 && doom.level.mobjs[idx].momy == 0 {
        if (doom.level.mobjs[idx].flags & MF_SKULLFLY) != 0 {
            // The skull slammed into something.
            doom.level.mobjs[idx].flags &= !MF_SKULLFLY;
            doom.level.mobjs[idx].momx = 0;
            doom.level.mobjs[idx].momy = 0;
            doom.level.mobjs[idx].momz = 0;
            let spawnstate = MOBJINFO[doom.level.mobjs[idx].mobj_type as usize].spawnstate;
            set_mobj_state(doom, idx, spawnstate);
        }
        return;
    }

    if doom.level.mobjs[idx].momx > MAXMOVE {
        doom.level.mobjs[idx].momx = MAXMOVE;
    } else if doom.level.mobjs[idx].momx < -MAXMOVE {
        doom.level.mobjs[idx].momx = -MAXMOVE;
    }
    if doom.level.mobjs[idx].momy > MAXMOVE {
        doom.level.mobjs[idx].momy = MAXMOVE;
    } else if doom.level.mobjs[idx].momy < -MAXMOVE {
        doom.level.mobjs[idx].momy = -MAXMOVE;
    }

    let mut xmove = doom.level.mobjs[idx].momx;
    let mut ymove = doom.level.mobjs[idx].momy;

    while xmove != 0 || ymove != 0 {
        let ptryx;
        let ptryy;
        if xmove > MAXMOVE / 2 || ymove > MAXMOVE / 2 {
            ptryx = doom.level.mobjs[idx].x + xmove / 2;
            ptryy = doom.level.mobjs[idx].y + ymove / 2;
            xmove >>= 1;
            ymove >>= 1;
        } else {
            ptryx = doom.level.mobjs[idx].x + xmove;
            ptryy = doom.level.mobjs[idx].y + ymove;
            xmove = 0;
            ymove = 0;
        }

        if !crate::p_map::try_move(doom, idx, ptryx, ptryy) {
            // Blocked move.
            let player = doom.level.mobjs[idx].player;
            let flags = doom.level.mobjs[idx].flags;
            if player.is_some() {
                // Try to slide along it.
                crate::p_map::slide_move(doom, idx);
            } else if (flags & MF_MISSILE) != 0 {
                // Explode a missile.
                if ceiling_is_sky(doom) {
                    // Hack to prevent missiles exploding
                    // against the sky.
                    remove_mobj(doom, idx);
                    return;
                }
                explode_missile(doom, idx);
            } else {
                doom.level.mobjs[idx].momx = 0;
                doom.level.mobjs[idx].momy = 0;
            }
        }
    }

    // Slow down.
    let player = doom.level.mobjs[idx].player;
    if let Some(p) = player {
        if (doom.game.players[p].cheats & CF_NOMOMENTUM) != 0 {
            // Debug option for no sliding at all.
            doom.level.mobjs[idx].momx = 0;
            doom.level.mobjs[idx].momy = 0;
            return;
        }
    }

    // No friction for missiles ever.
    if (doom.level.mobjs[idx].flags & (MF_MISSILE | MF_SKULLFLY)) != 0 {
        return;
    }

    // No friction when airborne.
    if doom.level.mobjs[idx].z > doom.level.mobjs[idx].floorz {
        return;
    }

    if (doom.level.mobjs[idx].flags & MF_CORPSE) != 0 {
        // Do not stop sliding if halfway off a step with some
        // momentum.
        let momx = doom.level.mobjs[idx].momx;
        let momy = doom.level.mobjs[idx].momy;
        if momx > FRACUNIT / 4
            || momx < -FRACUNIT / 4
            || momy > FRACUNIT / 4
            || momy < -FRACUNIT / 4
        {
            let sub = doom.level.mobjs[idx].subsector;
            if sub < doom.level.subsectors.len() {
                let sec = doom.level.subsectors[sub].sector;
                if sec < doom.level.sectors.len()
                    && doom.level.mobjs[idx].floorz != doom.level.sectors[sec].floorheight
                {
                    return;
                }
            }
        }
    }

    let momx = doom.level.mobjs[idx].momx;
    let momy = doom.level.mobjs[idx].momy;
    let no_input = match player {
        None => true,
        Some(p) => {
            doom.game.players[p].cmd.forwardmove == 0 && doom.game.players[p].cmd.sidemove == 0
        }
    };
    if momx > -STOPSPEED
        && momx < STOPSPEED
        && momy > -STOPSPEED
        && momy < STOPSPEED
        && no_input
    {
        // If in a walking frame, stop moving.
        if player.is_some() {
            let state = doom.level.mobjs[idx].state as usize;
            let run = state.wrapping_sub(StateNum::PlayRun1 as usize);
            if run < 4 {
                set_mobj_state(doom, idx, StateNum::Play);
            }
        }
        doom.level.mobjs[idx].momx = 0;
        doom.level.mobjs[idx].momy = 0;
    } else {
        doom.level.mobjs[idx].momx = fixed_mul(momx, FRICTION);
        doom.level.mobjs[idx].momy = fixed_mul(momy, FRICTION);
    }
}

pub fn z_movement(doom: &mut Doom, idx: usize) {
    // Check for smooth step up.
    let player = doom.level.mobjs[idx].player;
    if let Some(p) = player {
        let z = doom.level.mobjs[idx].z;
        let floorz = doom.level.mobjs[idx].floorz;
        if z < floorz {
            doom.game.players[p].viewheight -= floorz - z;
            doom.game.players[p].deltaviewheight =
                (crate::p_user::VIEWHEIGHT - doom.game.players[p].viewheight) >> 3;
        }
    }

    // Adjust height.
    doom.level.mobjs[idx].z += doom.level.mobjs[idx].momz;

    if (doom.level.mobjs[idx].flags & MF_FLOAT) != 0 {
        if let Some(t) = doom.level.mobjs[idx].target {
            if t < doom.level.mobjs.len() {
                // Float down towards target if too close.
                let flags = doom.level.mobjs[idx].flags;
                if (flags & MF_SKULLFLY) == 0 && (flags & MF_INFLOAT) == 0 {
                    let dist = crate::p_maputl::aprox_distance(
                        doom.level.mobjs[idx].x - doom.level.mobjs[t].x,
                        doom.level.mobjs[idx].y - doom.level.mobjs[t].y,
                    );
                    let delta = (doom.level.mobjs[t].z + (doom.level.mobjs[t].height >> 1))
                        - doom.level.mobjs[idx].z;
                    if delta < 0 && dist < -(delta * 3) {
                        doom.level.mobjs[idx].z -= FLOATSPEED;
                    } else if delta > 0 && dist < delta * 3 {
                        doom.level.mobjs[idx].z += FLOATSPEED;
                    }
                }
            }
        }
    }

    // Clip movement.
    if doom.level.mobjs[idx].z <= doom.level.mobjs[idx].floorz {
        // Hit the floor.
        let bounce = doom.identity.version >= GameVersion::ExeUltimate;
        if bounce && (doom.level.mobjs[idx].flags & MF_SKULLFLY) != 0 {
            // The skull slammed into something.
            doom.level.mobjs[idx].momz = -doom.level.mobjs[idx].momz;
        }

        if doom.level.mobjs[idx].momz < 0 {
            if let Some(p) = player {
                if doom.level.mobjs[idx].momz < -GRAVITY * 8 {
                    // Squat down: decrease viewheight for a
                    // moment after hitting the ground (hard).
                    doom.game.players[p].deltaviewheight = doom.level.mobjs[idx].momz >> 3;
                    doom.s_start_sound(Some(idx), SfxId::Oof);
                }
            }
            doom.level.mobjs[idx].momz = 0;
        }
        let floorz = doom.level.mobjs[idx].floorz;
        doom.level.mobjs[idx].z = floorz;

        if !bounce && (doom.level.mobjs[idx].flags & MF_SKULLFLY) != 0 {
            doom.level.mobjs[idx].momz = -doom.level.mobjs[idx].momz;
        }

        if (doom.level.mobjs[idx].flags & MF_MISSILE) != 0
            && (doom.level.mobjs[idx].flags & MF_NOCLIP) == 0
        {
            explode_missile(doom, idx);
            return;
        }
    } else if (doom.level.mobjs[idx].flags & MF_NOGRAVITY) == 0 {
        if doom.level.mobjs[idx].momz == 0 {
            doom.level.mobjs[idx].momz = -GRAVITY * 2;
        } else {
            doom.level.mobjs[idx].momz -= GRAVITY;
        }
    }

    if doom.level.mobjs[idx].z + doom.level.mobjs[idx].height > doom.level.mobjs[idx].ceilingz {
        // Hit the ceiling.
        if doom.level.mobjs[idx].momz > 0 {
            doom.level.mobjs[idx].momz = 0;
        }
        let ceilingz = doom.level.mobjs[idx].ceilingz;
        let height = doom.level.mobjs[idx].height;
        doom.level.mobjs[idx].z = ceilingz - height;

        if (doom.level.mobjs[idx].flags & MF_SKULLFLY) != 0 {
            // The skull slammed into something.
            doom.level.mobjs[idx].momz = -doom.level.mobjs[idx].momz;
        }

        if (doom.level.mobjs[idx].flags & MF_MISSILE) != 0
            && (doom.level.mobjs[idx].flags & MF_NOCLIP) == 0
        {
            explode_missile(doom, idx);
            return;
        }
    }
}

fn nightmare_respawn(doom: &mut Doom, idx: usize) {
    let spawnpoint = doom.level.mobjs[idx].spawnpoint;
    let x = spawnpoint.x << FRACBITS;
    let y = spawnpoint.y << FRACBITS;

    // Something is occupying its position?
    if !crate::p_map::check_position(doom, idx, x, y) {
        return; // no respawn
    }

    // Spawn a teleport fog at old spot (because of removal
    // of the body?).
    let old_x = doom.level.mobjs[idx].x;
    let old_y = doom.level.mobjs[idx].y;
    let old_fog_z = sector_floorheight(doom, doom.level.mobjs[idx].subsector);
    let _fog = spawn_mobj(doom, old_x, old_y, old_fog_z, MobjType::Tfog);
    doom.s_start_sound(Some(_fog), SfxId::Telept);

    // Spawn a teleport fog at the new spot.
    let ss = crate::p_mapdata::point_in_subsector(&doom.level, x, y);
    let new_fog_z = sector_floorheight(doom, ss);
    let _fog2 = spawn_mobj(doom, x, y, new_fog_z, MobjType::Tfog);
    doom.s_start_sound(Some(_fog2), SfxId::Telept);

    // Spawn the new monster.
    let mtype = doom.level.mobjs[idx].mobj_type;
    let z = if (MOBJINFO[mtype as usize].flags & MF_SPAWNCEILING) != 0 {
        ONCEILINGZ
    } else {
        ONFLOORZ
    };
    let mo = spawn_mobj(doom, x, y, z, mtype);
    // Inherit attributes from deceased one.
    doom.level.mobjs[mo].spawnpoint = spawnpoint;
    doom.level.mobjs[mo].angle = ANG45.wrapping_mul((spawnpoint.angle / 45) as u32);
    if (spawnpoint.options & MTF_AMBUSH) != 0 {
        doom.level.mobjs[mo].flags |= MF_AMBUSH;
    }
    doom.level.mobjs[mo].reactiontime = 18;

    // Remove the old monster.
    remove_mobj(doom, idx);
}

// The floorheight of a subsector's sector (0 when the
// subsector/sector index is out of range — only possible in
// a hand-built test level; a loaded level always resolves).
fn sector_floorheight(doom: &Doom, sub: usize) -> Fixed {
    if sub >= doom.level.subsectors.len() {
        return 0;
    }
    let sec = doom.level.subsectors[sub].sector;
    if sec >= doom.level.sectors.len() {
        return 0;
    }
    doom.level.sectors[sec].floorheight
}

pub fn spawn_puff(doom: &mut Doom, x: Fixed, y: Fixed, z: Fixed) {
    let z = z + ((doom.random.next_p() as i32 - doom.random.next_p() as i32) << 10);
    let th = spawn_mobj(doom, x, y, z, MobjType::Puff);
    doom.level.mobjs[th].momz = FRACUNIT;
    let mut tics = doom.level.mobjs[th].tics - (doom.random.next_p() as i32 & 3);
    if tics < 1 {
        tics = 1;
    }
    doom.level.mobjs[th].tics = tics;
    // A melee-range shot leaves a different puff (the C
    // code: attackrange == MELEERANGE -> S_PUFF3, so a
    // punch does not spark on the wall). attackrange is
    // stored on Level by P_LineAttack / P_AimLineAttack.
    if doom.level.attackrange == crate::p_mapdata::MELEERANGE {
        set_mobj_state(doom, th, StateNum::Puff3);
    }
}

pub fn spawn_blood(doom: &mut Doom, x: Fixed, y: Fixed, z: Fixed, damage: i32) {
    let z = z + ((doom.random.next_p() as i32 - doom.random.next_p() as i32) << 10);
    let th = spawn_mobj(doom, x, y, z, MobjType::Blood);
    doom.level.mobjs[th].momz = FRACUNIT * 2;
    let mut tics = doom.level.mobjs[th].tics - (doom.random.next_p() as i32 & 3);
    if tics < 1 {
        tics = 1;
    }
    doom.level.mobjs[th].tics = tics;

    if damage <= 12 && damage >= 9 {
        set_mobj_state(doom, th, StateNum::Blood2);
    } else if damage < 9 {
        set_mobj_state(doom, th, StateNum::Blood3);
    }
}


pub fn spawn_missile(doom: &mut Doom, source: usize, dest: usize, mtype: MobjType) -> Option<usize> {
    if source >= doom.level.mobjs.len() || dest >= doom.level.mobjs.len() {
        return None;
    }
    let sx = doom.level.mobjs[source].x;
    let sy = doom.level.mobjs[source].y;
    let sz = doom.level.mobjs[source].z;
    let th = spawn_mobj(doom, sx, sy, sz + 4 * 8 * FRACUNIT, mtype);

    let seesound = MOBJINFO[mtype as usize].seesound;
    if seesound != 0 {
        doom.s_start_sound(Some(th), SfxId::from_raw(seesound));
    }

    doom.level.mobjs[th].target = Some(source);
    let dx = doom.level.mobjs[dest].x;
    let dy = doom.level.mobjs[dest].y;
    let mut an = crate::r_bsp::point_to_angle2(sx, sy, dx, dy);

    // Fuzzy player.
    if (doom.level.mobjs[dest].flags & MF_SHADOW) != 0 {
        let fuzz = (doom.random.next_p() as i32 - doom.random.next_p() as i32) << 20;
        an = an.wrapping_add(fuzz as u32);
    }

    doom.level.mobjs[th].angle = an;
    let speed = MOBJINFO[mtype as usize].speed;
    doom.level.mobjs[th].momx = fixed_mul(speed, fine_cosine(an));
    doom.level.mobjs[th].momy = fixed_mul(speed, fine_sine(an));

    let mut dist = crate::p_maputl::aprox_distance(dx - sx, dy - sy);
    dist = dist / speed;
    if dist < 1 {
        dist = 1;
    }
    doom.level.mobjs[th].momz = (doom.level.mobjs[dest].z - sz) / dist;
    check_missile_spawn(doom, th);

    Some(th)
}

pub fn spawn_player_missile(doom: &mut Doom, source: usize, mtype: MobjType) {
    // See which target is to be aimed at.
    let mut an = doom.level.mobjs[source].angle;
    let mut slope = crate::p_map::aim_line_attack(doom, source, an, 16 * 64 * FRACUNIT);

    if doom.level.linetarget.is_none() {
        an = an.wrapping_add(1 << 26);
        slope = crate::p_map::aim_line_attack(doom, source, an, 16 * 64 * FRACUNIT);

        if doom.level.linetarget.is_none() {
            an = an.wrapping_sub(2 << 26);
            slope = crate::p_map::aim_line_attack(doom, source, an, 16 * 64 * FRACUNIT);
        }

        if doom.level.linetarget.is_none() {
            an = doom.level.mobjs[source].angle;
            slope = 0;
        }
    }

    let x = doom.level.mobjs[source].x;
    let y = doom.level.mobjs[source].y;
    let z = doom.level.mobjs[source].z + 4 * 8 * FRACUNIT;

    let th = spawn_mobj(doom, x, y, z, mtype);

    let seesound = MOBJINFO[mtype as usize].seesound;
    if seesound != 0 {
        doom.s_start_sound(Some(th), SfxId::from_raw(seesound));
    }

    doom.level.mobjs[th].target = Some(source);
    doom.level.mobjs[th].angle = an;
    let speed = MOBJINFO[mtype as usize].speed;
    doom.level.mobjs[th].momx = fixed_mul(speed, fine_cosine(an));
    doom.level.mobjs[th].momy = fixed_mul(speed, fine_sine(an));
    doom.level.mobjs[th].momz = fixed_mul(speed, slope);

    check_missile_spawn(doom, th);
}

pub fn explode_missile(doom: &mut Doom, idx: usize) {
    doom.level.mobjs[idx].momx = 0;
    doom.level.mobjs[idx].momy = 0;
    doom.level.mobjs[idx].momz = 0;

    let deathstate = MOBJINFO[doom.level.mobjs[idx].mobj_type as usize].deathstate;
    if !set_mobj_state(doom, idx, deathstate) {
        return;
    }

    let mut tics = doom.level.mobjs[idx].tics - (doom.random.next_p() as i32 & 3);
    if tics < 1 {
        tics = 1;
    }
    doom.level.mobjs[idx].tics = tics;

    doom.level.mobjs[idx].flags &= !MF_MISSILE;

    let deathsound = MOBJINFO[doom.level.mobjs[idx].mobj_type as usize].deathsound;
    if deathsound != 0 {
        doom.s_start_sound(Some(idx), SfxId::from_raw(deathsound));
    }
}

pub fn check_missile_spawn(doom: &mut Doom, idx: usize) {
    let mut tics = doom.level.mobjs[idx].tics - (doom.random.next_p() as i32 & 3);
    if tics < 1 {
        tics = 1;
    }
    doom.level.mobjs[idx].tics = tics;

    // Move a little forward so an angle can be computed if it
    // immediately explodes.
    doom.level.mobjs[idx].x += doom.level.mobjs[idx].momx >> 1;
    doom.level.mobjs[idx].y += doom.level.mobjs[idx].momy >> 1;
    doom.level.mobjs[idx].z += doom.level.mobjs[idx].momz >> 1;

    let x = doom.level.mobjs[idx].x;
    let y = doom.level.mobjs[idx].y;
    if !crate::p_map::try_move(doom, idx, x, y) {
        explode_missile(doom, idx);
    }
}

pub fn respawn_specials(doom: &mut Doom) {
    // Only respawn items in deathmatch.
    if doom.game.deathmatch != 2 {
        return;
    }

    // Nothing left to respawn?
    if doom.level.iquehead == doom.level.iquetail {
        return;
    }

    // Wait at least 30 seconds.
    if doom.level.leveltime - doom.level.itemrespawntime[doom.level.iquetail] < 30 * TICRATE {
        return;
    }

    let mthing = doom.level.itemrespawnque[doom.level.iquetail];
    let x = mthing.x << FRACBITS;
    let y = mthing.y << FRACBITS;

    // Spawn a teleport fog at the new spot.
    let ss = crate::p_mapdata::point_in_subsector(&doom.level, x, y);
    let fog_z = sector_floorheight(doom, ss);
    let _fog = spawn_mobj(doom, x, y, fog_z, MobjType::Ifog);
    doom.s_start_sound(Some(_fog), SfxId::Itmbk);

    // Find which type to spawn.
    let mut i = 0;
    while i < NUMMOBJTYPES {
        if mthing.doomednum == MOBJINFO[i].doomednum {
            break;
        }
        i += 1;
    }
    if i >= NUMMOBJTYPES {
        // No mobjinfo entry for this doomednum; drop the
        // entry rather than reading out of bounds as the C
        // code would (queue entries written by remove_mobj
        // always match).
        doom.level.iquetail = (doom.level.iquetail + 1) & (ITEMQUESIZE - 1);
        return;
    }

    // Spawn it.
    let mtype = MobjType::from_usize(i);
    let z = if (MOBJINFO[i].flags & MF_SPAWNCEILING) != 0 {
        ONCEILINGZ
    } else {
        ONFLOORZ
    };
    let mo = spawn_mobj(doom, x, y, z, mtype);
    doom.level.mobjs[mo].spawnpoint = mthing;
    doom.level.mobjs[mo].angle = ANG45.wrapping_mul((mthing.angle / 45) as u32);

    // Pull it from the queue.
    doom.level.iquetail = (doom.level.iquetail + 1) & (ITEMQUESIZE - 1);
}

pub fn run_action(doom: &mut Doom, idx: usize, action: MobjAction) {
    match action {
        MobjAction::None => {}
        // Monster actions (p_enemy.rs).
        MobjAction::Look => crate::p_enemy::a_look(doom, idx),
        MobjAction::Chase => crate::p_enemy::a_chase(doom, idx),
        MobjAction::FaceTarget => crate::p_enemy::a_face_target(doom, idx),
        MobjAction::PosAttack => crate::p_enemy::a_pos_attack(doom, idx),
        MobjAction::SPosAttack => crate::p_enemy::a_spos_attack(doom, idx),
        MobjAction::CPosAttack => crate::p_enemy::a_cpos_attack(doom, idx),
        MobjAction::CPosRefire => crate::p_enemy::a_cpos_refire(doom, idx),
        MobjAction::SpidRefire => crate::p_enemy::a_spid_refire(doom, idx),
        MobjAction::TroopAttack => crate::p_enemy::a_troop_attack(doom, idx),
        MobjAction::SargAttack => crate::p_enemy::a_sarg_attack(doom, idx),
        MobjAction::HeadAttack => crate::p_enemy::a_head_attack(doom, idx),
        MobjAction::BruisAttack => crate::p_enemy::a_bruis_attack(doom, idx),
        MobjAction::CyberAttack => crate::p_enemy::a_cyber_attack(doom, idx),
        MobjAction::BspiAttack => crate::p_enemy::a_bspi_attack(doom, idx),
        MobjAction::SkelMissile => crate::p_enemy::a_skel_missile(doom, idx),
        MobjAction::SkelWhoosh => crate::p_enemy::a_skel_whoosh(doom, idx),
        MobjAction::SkelFist => crate::p_enemy::a_skel_fist(doom, idx),
        MobjAction::Pain => crate::p_enemy::a_pain(doom, idx),
        MobjAction::Scream => crate::p_enemy::a_scream(doom, idx),
        MobjAction::XScream => crate::p_enemy::a_xscream(doom, idx),
        MobjAction::PlayerScream => crate::p_enemy::a_player_scream(doom, idx),
        MobjAction::Fall => crate::p_enemy::a_fall(doom, idx),
        MobjAction::Explode => crate::p_enemy::a_explode(doom, idx),
        MobjAction::BossDeath => crate::p_enemy::a_boss_death(doom, idx),
        MobjAction::Hoof => crate::p_enemy::a_hoof(doom, idx),
        MobjAction::Metal => crate::p_enemy::a_metal(doom, idx),
        MobjAction::BabyMetal => crate::p_enemy::a_baby_metal(doom, idx),
        MobjAction::BrainAwake => crate::p_enemy::a_brain_awake(doom, idx),
        MobjAction::BrainPain => crate::p_enemy::a_brain_pain(doom, idx),
        MobjAction::BrainScream => crate::p_enemy::a_brain_scream(doom, idx),
        MobjAction::BrainExplode => crate::p_enemy::a_brain_explode(doom, idx),
        MobjAction::BrainDie => crate::p_enemy::a_brain_die(doom, idx),
        MobjAction::BrainSpit => crate::p_enemy::a_brain_spit(doom, idx),
        MobjAction::SpawnSound => crate::p_enemy::a_spawn_sound(doom, idx),
        MobjAction::SpawnFly => crate::p_enemy::a_spawn_fly(doom, idx),
        MobjAction::Fire => crate::p_enemy::a_fire(doom, idx),
        MobjAction::FireCrackle => crate::p_enemy::a_fire_crackle(doom, idx),
        MobjAction::StartFire => crate::p_enemy::a_start_fire(doom, idx),
        MobjAction::Tracer => crate::p_enemy::a_tracer(doom, idx),
        MobjAction::VileChase => crate::p_enemy::a_vile_chase(doom, idx),
        MobjAction::VileStart => crate::p_enemy::a_vile_start(doom, idx),
        MobjAction::VileTarget => crate::p_enemy::a_vile_target(doom, idx),
        MobjAction::VileAttack => crate::p_enemy::a_vile_attack(doom, idx),
        MobjAction::FatAttack1 => crate::p_enemy::a_fat_attack1(doom, idx),
        MobjAction::FatAttack2 => crate::p_enemy::a_fat_attack2(doom, idx),
        MobjAction::FatAttack3 => crate::p_enemy::a_fat_attack3(doom, idx),
        MobjAction::FatRaise => crate::p_enemy::a_fat_raise(doom, idx),
        MobjAction::PainAttack => crate::p_enemy::a_pain_attack(doom, idx),
        MobjAction::PainDie => crate::p_enemy::a_pain_die(doom, idx),
        MobjAction::SkullAttack => crate::p_enemy::a_skull_attack(doom, idx),
        MobjAction::KeenDie => crate::p_enemy::a_keen_die(doom, idx),
        // Weapon actions (p_pspr.rs).
        MobjAction::WeaponReady => crate::p_pspr::a_weapon_ready(doom, idx),
        MobjAction::Lower => crate::p_pspr::a_lower(doom, idx),
        MobjAction::Raise => crate::p_pspr::a_raise(doom, idx),
        MobjAction::Punch => crate::p_pspr::a_punch(doom, idx),
        MobjAction::ReFire => crate::p_pspr::a_re_fire(doom, idx),
        MobjAction::FirePistol => crate::p_pspr::a_fire_pistol(doom, idx),
        MobjAction::FireShotgun => crate::p_pspr::a_fire_shotgun(doom, idx),
        MobjAction::FireShotgun2 => crate::p_pspr::a_fire_shotgun2(doom, idx),
        MobjAction::FireCGun => crate::p_pspr::a_fire_c_gun(doom, idx),
        MobjAction::FireMissile => crate::p_pspr::a_fire_missile(doom, idx),
        MobjAction::FirePlasma => crate::p_pspr::a_fire_plasma(doom, idx),
        MobjAction::FireBFG => crate::p_pspr::a_fire_bfg(doom, idx),
        MobjAction::Saw => crate::p_pspr::a_saw(doom, idx),
        MobjAction::Light0 => crate::p_pspr::a_light0(doom, idx),
        MobjAction::Light1 => crate::p_pspr::a_light1(doom, idx),
        MobjAction::Light2 => crate::p_pspr::a_light2(doom, idx),
        MobjAction::BFGSpray => crate::p_pspr::a_bfg_spray(doom, idx),
        MobjAction::BFGsound => crate::p_pspr::a_bfg_sound(doom, idx),
        MobjAction::GunFlash => crate::p_pspr::a_gun_flash(doom, idx),
        MobjAction::CheckReload => crate::p_pspr::a_check_reload(doom, idx),
        MobjAction::OpenShotgun2 => crate::p_pspr::a_open_shotgun2(doom, idx),
        MobjAction::LoadShotgun2 => crate::p_pspr::a_load_shotgun2(doom, idx),
        MobjAction::CloseShotgun2 => crate::p_pspr::a_close_shotgun2(doom, idx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::p_mapdata::{Sector, Subsector};
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn test_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // A hand-built minimal level: one sector, one subsector,
    // empty blockmap. No p_setup needed. set_thing_position
    // resolves the subsector to 0, the only subsector here.
    fn minimal_level(doom: &mut Doom) {
        doom.level.sectors.push(Sector {
            floorheight: 0,
            ceilingheight: 128 * FRACUNIT,
            floorpic: [0u8; 8],
            ceilingpic: [0u8; 8],
            floorpic_num: -1,
            ceilingpic_num: -1,
            lightlevel: 160,
            special: 0,
            tag: 0,
            soundtraversed: 0,
            soundtarget: None,
            blockbox: [0; 4],
            validcount: 0,
            thinglist: Vec::new(),
            specialdata: None,
            lines: Vec::new(),
        });
        doom.level.subsectors.push(Subsector {
            sector: 0,
            firstseg: 0,
            numsegs: 0,
        });
    }

    #[test]
    fn spawn_defaults_come_from_mobjinfo() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 64 * FRACUNIT, 64 * FRACUNIT, ONFLOORZ, MobjType::Troop);
        let info = MOBJINFO[MobjType::Troop as usize];
        let mo = &doom.level.mobjs[idx];
        assert!(mobj_alive(&doom, idx));
        assert_eq!(mo.health, info.spawnhealth);
        assert_eq!(mo.radius, info.radius);
        assert_eq!(mo.height, info.height);
        assert_eq!(mo.flags, info.flags);
        assert!(mo.state == info.spawnstate);
        assert_eq!(mo.tics, STATES[info.spawnstate as usize].tics);
        assert!(mo.sprite == STATES[info.spawnstate as usize].sprite);
        assert_eq!(mo.z, 0);
        assert_eq!(mo.floorz, 0);
        assert_eq!(mo.ceilingz, 128 * FRACUNIT);
        assert_eq!(mo.reactiontime, info.reactiontime);
        assert!(mo.thinker < doom.level.thinkers.len());
        match doom.level.thinkers[mo.thinker] {
            Thinker::Mobj(i) => assert_eq!(i, idx),
            _ => panic!("spawned mobj thinker is not Thinker::Mobj"),
        }
    }

    #[test]
    fn ceiling_spawn_sits_on_the_ceiling() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        // MT_TFOG's spawnstate is S_TFOG; the type itself does
        // not matter here, only the ONCEILINGZ handling.
        let idx = spawn_mobj(&mut doom, 0, 0, ONCEILINGZ, MobjType::Tfog);
        let mo = &doom.level.mobjs[idx];
        assert_eq!(mo.z, 128 * FRACUNIT - mo.height);
    }

    #[test]
    fn state_advances_through_the_thinker() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Puff);
        // S_PUFF1 (tics 4) -> S_PUFF2.
        assert!(set_mobj_state(&mut doom, idx, StateNum::Puff1));
        assert!(doom.level.mobjs[idx].state == StateNum::Puff1);
        doom.level.mobjs[idx].tics = 1;
        mobj_thinker(&mut doom, idx);
        assert!(doom.level.mobjs[idx].state == StateNum::Puff2);
        assert_eq!(
            doom.level.mobjs[idx].tics,
            STATES[StateNum::Puff2 as usize].tics
        );
    }

    #[test]
    fn null_state_removes_the_mobj() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Puff);
        assert!(!set_mobj_state(&mut doom, idx, StateNum::Null));
        assert!(!mobj_alive(&doom, idx));
        assert!(doom.level.mobjs[idx].removed);
    }

    #[test]
    fn remove_mobj_tombstones_mobj_and_thinker() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Troop);
        let thinker = doom.level.mobjs[idx].thinker;
        remove_mobj(&mut doom, idx);
        assert!(!mobj_alive(&doom, idx));
        assert!(doom.level.mobjs[idx].removed);
        match doom.level.thinkers[thinker] {
            Thinker::Dead => {}
            _ => panic!("removed mobj thinker is not Dead"),
        }
        // Double removal is a no-op (no second queue entry,
        // no panic).
        remove_mobj(&mut doom, idx);
        assert_eq!(doom.level.iquehead, doom.level.iquetail);
    }

    #[test]
    fn subst_null_mobj_returns_a_zeroed_dummy() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Troop);
        assert_eq!(subst_null_mobj(&mut doom, idx), idx);
        let dummy = subst_null_mobj(&mut doom, usize::MAX);
        assert_ne!(dummy, idx);
        assert_eq!(doom.level.mobjs[dummy].x, 0);
        assert_eq!(doom.level.mobjs[dummy].flags, 0);
    }

    #[test]
    fn puff_and_blood_spawn() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        spawn_puff(&mut doom, 0, 0, 32 * FRACUNIT);
        let puff = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[puff].mobj_type == MobjType::Puff);
        assert_eq!(doom.level.mobjs[puff].momz, FRACUNIT);
        assert!(doom.level.mobjs[puff].tics >= 1);
        spawn_blood(&mut doom, 0, 0, 32 * FRACUNIT, 10);
        let blood = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[blood].mobj_type == MobjType::Blood);
        assert_eq!(doom.level.mobjs[blood].momz, FRACUNIT * 2);
        // Damage 10 (9..=12) selects S_BLOOD2.
        assert!(doom.level.mobjs[blood].state == StateNum::Blood2);
        spawn_blood(&mut doom, 0, 0, 32 * FRACUNIT, 5);
        let blood2 = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[blood2].state == StateNum::Blood3);
    }

    #[test]
    fn spawn_missile_aims_at_dest() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let source = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Possessed);
        let dest = spawn_mobj(
            &mut doom,
            64 * FRACUNIT,
            0,
            ONFLOORZ,
            MobjType::Troop,
        );
        let th = match spawn_missile(&mut doom, source, dest, MobjType::Rocket) {
            Some(t) => t,
            None => panic!("spawn_missile returned None for live indices"),
        };
        assert_eq!(doom.level.mobjs[th].target, Some(source));
        assert_eq!(doom.level.mobjs[th].angle, 0);
        // Due east: momx is the full speed, momy is ~0 (the
        // fine sine table's first entry is 25, not 0).
        assert!(doom.level.mobjs[th].momx > 0);
        assert!(doom.level.mobjs[th].momx > doom.level.mobjs[th].momy);
        assert!(mobj_alive(&doom, th));
        // Invalid indices give None.
        assert_eq!(spawn_missile(&mut doom, usize::MAX, dest, MobjType::Rocket), None);
        assert_eq!(spawn_missile(&mut doom, source, usize::MAX, MobjType::Rocket), None);
    }

    #[test]
    fn explode_missile_enters_deathstate() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        let source = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Possessed);
        let dest = spawn_mobj(&mut doom, 64 * FRACUNIT, 0, ONFLOORZ, MobjType::Troop);
        let th = spawn_missile(&mut doom, source, dest, MobjType::Rocket).unwrap();
        assert!((doom.level.mobjs[th].flags & MF_MISSILE) != 0);
        explode_missile(&mut doom, th);
        assert!(
            doom.level.mobjs[th].state == MOBJINFO[MobjType::Rocket as usize].deathstate
        );
        assert!((doom.level.mobjs[th].flags & MF_MISSILE) == 0);
        assert!(doom.level.mobjs[th].tics >= 1);
    }

    #[test]
    fn respawn_specials_needs_deathmatch_two() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        minimal_level(&mut doom);
        doom.game.deathmatch = 0;
        // Queue an item by spawning and removing a special.
        let idx = spawn_mobj(&mut doom, 0, 0, ONFLOORZ, MobjType::Clip);
        assert!((doom.level.mobjs[idx].flags & MF_SPECIAL) != 0);
        remove_mobj(&mut doom, idx);
        assert_ne!(doom.level.iquehead, doom.level.iquetail);
        respawn_specials(&mut doom);
        // Not deathmatch 2: the queue is untouched.
        assert_ne!(doom.level.iquehead, doom.level.iquetail);
    }
}

