// Monster AI and the 50 monster A_* actions (p_enemy.c).
//
// Behaviour reference: Chocolate DOOM p_enemy.c, reimplemented
// in Rust from the behaviour (no C pasted in). The Phase 3
// contract (doom-phase3-contract.md) is the interface spec and
// wins where it disagrees with the C source.
//
// Sound calls are Phase 5: wired in (see the s_start_sound
// call sites). Random sound picks use the sound-local RNG,
// never the sim RNG, so demo playback is unaffected.
//
// Borrow rule: mobjs are addressed by index only. Every helper
// below copies the fields it needs into locals before calling
// anything that takes `&mut Doom`, and re-indexes after each
// such call.
//
// Deviations from the C code (all forced by the guest rules or
// by the contract's fixed struct shapes):
// - P_RecursiveSound takes the sound target as an extra
//   parameter (the C `soundtarget` global has no home: no
//   statics are allowed and `Level` has no such field).
// - P_SubstNullMobj in the contract takes a mobj index, so it
//   cannot represent the C dummy mobj at (0, 0, 0) used when
//   the target is NULL. Where the C code substitutes a NULL
//   target (A_Fire, A_FatAttack1/2/3, A_SpawnFly) this file
//   returns early instead; in practice those states are only
//   entered with a live target, and the C dummy would aim at
//   the map origin.
// - The C file-scope brain state (braintargets[32],
//   numbraintargets, braintargeton, and A_BrainSpit's `easy`
//   toggle) has no home either. The target list is rebuilt by
//   scanning the mobjs for MT_BOSSTARGET on each spit, and the
//   cycle index lives in the brain mobj's otherwise-unused
//   `lastlook` field while the `easy` toggle lives in its
//   `movecount` field (the brain never moves or looks for
//   players). A_BrainAwake resets both.
// - A_BossDeath / A_KeenDie call the p_spec tag actions
//   `do_door` / `do_floor` (see the cross-module list in the
//   delivery report); A_BossDeath's level-end trigger sets
//   `doom.game.action = GameAction::Completed`, exactly like
//   the C code's G_ExitLevel path — the parent wires
//   Completed in g_ticker (Phase 5 intermission path).
// - P_Move with a movedir outside 0..8 returns false; the C
//   code aborts (I_Error), which would kill the package.
// - A_BrainSpit guards the divisions by the spawned cube's
//   momy and state tics (both are non-zero on MAP30; the C
//   code would divide by zero and crash if they were not).
// - A_VileTarget reproduces the upstream bug of passing the
//   target's x for both the fog's x and y coordinates.

use crate::d_iwad::{GameMode, GameVersion, Skill};
use crate::doom::Doom;
use crate::fixed::{fixed_mul, Fixed, FRACUNIT};
use crate::g_game::GameAction;
use crate::info::{MobjInfo, MobjType, StateNum, MOBJINFO};
use crate::p_mapdata::MAPBLOCKSHIFT;
use crate::sounds::SfxId;
use crate::tables::{
    fine_cosine, fine_sine, Angle, ANG90, ANG180, ANG270,
};

// p_local.h constants.
pub const MELEERANGE: Fixed = 64 * FRACUNIT;
pub const MISSILERANGE: Fixed = 32 * 64 * FRACUNIT;
pub const MAXRADIUS: Fixed = 32 * FRACUNIT;
pub const FLOATSPEED: Fixed = 4 * FRACUNIT;

// doomdata.h line flags used by the sound flood.
pub const ML_TWOSIDED: i32 = 4;
pub const ML_SOUNDBLOCK: i32 = 64;

// A_Tracer turn rate (p_enemy.c TRACEANGLE).
pub const TRACEANGLE: Angle = 0xc000000;
// A_FatAttack* spread (p_enemy.c FATSPREAD).
pub const FATSPREAD: Angle = ANG90 / 8;
// A_SkullAttack speed (p_enemy.c SKULLSPEED).
pub const SKULLSPEED: Fixed = 20 * FRACUNIT;

// Chase directions (dirtype_t in p_enemy.c).
pub const DI_EAST: i32 = 0;
pub const DI_NORTHEAST: i32 = 1;
pub const DI_NORTH: i32 = 2;
pub const DI_NORTHWEST: i32 = 3;
pub const DI_WEST: i32 = 4;
pub const DI_SOUTHWEST: i32 = 5;
pub const DI_SOUTH: i32 = 6;
pub const DI_SOUTHEAST: i32 = 7;
pub const DI_NODIR: i32 = 8;

// P_NewChaseDir lookup tables.
const OPPOSITE: [i32; 9] = [
    DI_WEST,
    DI_SOUTHWEST,
    DI_SOUTH,
    DI_SOUTHEAST,
    DI_EAST,
    DI_NORTHEAST,
    DI_NORTH,
    DI_NORTHWEST,
    DI_NODIR,
];
const DIAGS: [i32; 4] = [DI_NORTHWEST, DI_NORTHEAST, DI_SOUTHWEST, DI_SOUTHEAST];

// P_Move step tables (xspeed / yspeed in p_enemy.c).
const XSPEED: [Fixed; 8] = [FRACUNIT, 47000, 0, -47000, -FRACUNIT, -47000, 0, 47000];
const YSPEED: [Fixed; 8] = [0, 47000, FRACUNIT, 47000, 0, -47000, -FRACUNIT, -47000];

// The mobjinfo row for a mobj (copied; MobjInfo is Copy).
fn info_of(doom: &Doom, idx: usize) -> MobjInfo {
    MOBJINFO[doom.level.mobjs[idx].mobj_type.as_usize()]
}

fn info_of_type(mtype: MobjType) -> MobjInfo {
    MOBJINFO[mtype.as_usize()]
}


//
// P_RecursiveSound / P_NoiseAlert
//

pub fn recursive_sound(doom: &mut Doom, sec: usize, soundblocks: i32, target: usize) {
    let (validcount, traversed) = (
        doom.level.sectors[sec].validcount,
        doom.level.sectors[sec].soundtraversed,
    );
    if validcount == doom.level.validcount && traversed <= soundblocks + 1 {
        return; // already flooded
    }
    let vc = doom.level.validcount;
    doom.level.sectors[sec].validcount = vc;
    doom.level.sectors[sec].soundtraversed = soundblocks + 1;
    doom.level.sectors[sec].soundtarget = Some(target);

    // Clone the line list: the recursion below takes &mut Doom.
    let lines: Vec<usize> = doom.level.sectors[sec].lines.to_vec();
    let mut i = 0;
    while i < lines.len() {
        let line_idx = lines[i];
        i = i + 1;
        let (flags, frontsector, backsector) = {
            let line = &doom.level.lines[line_idx];
            (line.flags, line.frontsector, line.backsector)
        };
        if flags & ML_TWOSIDED == 0 {
            continue;
        }
        crate::p_maputl::line_opening(doom, line_idx);
        if doom.level.openrange <= 0 {
            continue; // closed door
        }
        let other = if frontsector == sec {
            match backsector {
                Some(b) => b,
                None => continue,
            }
        } else {
            frontsector
        };
        if flags & ML_SOUNDBLOCK != 0 {
            if soundblocks == 0 {
                recursive_sound(doom, other, 1, target);
            }
        } else {
            recursive_sound(doom, other, soundblocks, target);
        }
    }
}

pub fn noise_alert(doom: &mut Doom, target: usize, emitter: usize) {
    doom.level.validcount = doom.level.validcount.wrapping_add(1);
    let sec = doom.level.subsectors[doom.level.mobjs[emitter].subsector].sector;
    recursive_sound(doom, sec, 0, target);
}

//
// P_CheckMeleeRange
//

pub fn check_melee_range(doom: &mut Doom, actor: usize) -> bool {
    let target = match doom.level.mobjs[actor].target {
        Some(t) => t,
        None => return false,
    };
    let (ax, ay) = (doom.level.mobjs[actor].x, doom.level.mobjs[actor].y);
    let (tx, ty) = (doom.level.mobjs[target].x, doom.level.mobjs[target].y);
    let dist = crate::p_maputl::aprox_distance(tx - ax, ty - ay);
    let radius = info_of(doom, target).radius;
    if dist >= MELEERANGE - 20 * FRACUNIT + radius {
        return false;
    }
    if !crate::p_sight::check_sight(doom, actor, target) {
        return false;
    }
    true
}

//
// P_CheckMissileRange
//

pub fn check_missile_range(doom: &mut Doom, actor: usize) -> bool {
    let target = match doom.level.mobjs[actor].target {
        Some(t) => t,
        None => return false,
    };
    if !crate::p_sight::check_sight(doom, actor, target) {
        return false;
    }
    if doom.level.mobjs[actor].flags & crate::p_mobj::MF_JUSTHIT != 0 {
        // The target just hit the enemy, so fight back!
        doom.level.mobjs[actor].flags &= !crate::p_mobj::MF_JUSTHIT;
        return true;
    }
    if doom.level.mobjs[actor].reactiontime != 0 {
        return false; // do not attack yet
    }
    let (ax, ay) = (doom.level.mobjs[actor].x, doom.level.mobjs[actor].y);
    let (tx, ty) = (doom.level.mobjs[target].x, doom.level.mobjs[target].y);
    let mut dist = crate::p_maputl::aprox_distance(ax - tx, ay - ty) - 64 * FRACUNIT;
    let info = info_of(doom, actor);
    if info.meleestate == StateNum::Null {
        dist -= 128 * FRACUNIT; // no melee attack, so fire more
    }
    dist >>= 16;
    let mtype = doom.level.mobjs[actor].mobj_type;
    if mtype == MobjType::Vile {
        if dist > 14 * 64 {
            return false; // too far away
        }
    }
    if mtype == MobjType::Undead {
        if dist < 196 {
            return false; // close for fist attack
        }
        dist >>= 1;
    }
    if mtype == MobjType::Cyborg || mtype == MobjType::Spider || mtype == MobjType::Skull {
        dist >>= 1;
    }
    if dist > 200 {
        dist = 200;
    }
    if mtype == MobjType::Cyborg && dist > 160 {
        dist = 160;
    }
    if (doom.random.next_p() as i32) < dist {
        return false;
    }
    true
}

//
// P_Move / P_TryWalk
//

pub fn p_move(doom: &mut Doom, actor: usize) -> bool {
    let movedir = doom.level.mobjs[actor].movedir;
    if movedir == DI_NODIR {
        return false;
    }
    if movedir < 0 || movedir >= 8 {
        // C aborts here (I_Error "Weird actor->movedir!").
        return false;
    }
    let info = info_of(doom, actor);
    let (ax, ay) = (doom.level.mobjs[actor].x, doom.level.mobjs[actor].y);
    // NOTE: plain multiplication, not fixed_mul — the monster
    // speed is a small integer (8, 10, ...), not a fixed_t.
    let tryx = ax.wrapping_add(info.speed.wrapping_mul(XSPEED[movedir as usize]));
    let tryy = ay.wrapping_add(info.speed.wrapping_mul(YSPEED[movedir as usize]));
    let try_ok = crate::p_map::try_move(doom, actor, tryx, tryy);
    if !try_ok {
        // Open any specials.
        if doom.level.mobjs[actor].flags & crate::p_mobj::MF_FLOAT != 0 && doom.level.floatok {
            // Must adjust height.
            if doom.level.mobjs[actor].z < doom.level.tmfloorz {
                doom.level.mobjs[actor].z += FLOATSPEED;
            } else {
                doom.level.mobjs[actor].z -= FLOATSPEED;
            }
            doom.level.mobjs[actor].flags |= crate::p_mobj::MF_INFLOAT;
            return true;
        }
        if doom.level.numspechit == 0 {
            return false;
        }
        doom.level.mobjs[actor].movedir = DI_NODIR;
        let mut good = false;
        while doom.level.numspechit > 0 {
            doom.level.numspechit -= 1;
            let ld = match doom.level.spechit[doom.level.numspechit as usize] {
                Some(l) => l,
                None => continue,
            };
            // If the special is not a door that can be opened,
            // return false. (P_UseSpecialLine returns true
            // unless an early return rejects the use — the
            // same rule the C code's P_Move relies on.)
            if crate::p_spec::use_special_line(doom, actor, ld, 0) {
                good = true;
            }
        }
        return good;
    } else {
        doom.level.mobjs[actor].flags &= !crate::p_mobj::MF_INFLOAT;
    }
    if doom.level.mobjs[actor].flags & crate::p_mobj::MF_FLOAT == 0 {
        let floorz = doom.level.mobjs[actor].floorz;
        doom.level.mobjs[actor].z = floorz;
    }
    true
}

fn try_walk(doom: &mut Doom, actor: usize) -> bool {
    if !p_move(doom, actor) {
        return false;
    }
    doom.level.mobjs[actor].movecount = (doom.random.next_p() as i32) & 15;
    true
}

//
// P_NewChaseDir
//

pub fn new_chase_dir(doom: &mut Doom, actor: usize) {
    let target = match doom.level.mobjs[actor].target {
        Some(t) => t,
        // C aborts here; a chase with no target cannot move.
        None => return,
    };
    let olddir = doom.level.mobjs[actor].movedir;
    let turnaround = OPPOSITE[olddir as usize];
    let (ax, ay) = (doom.level.mobjs[actor].x, doom.level.mobjs[actor].y);
    let (tx, ty) = (doom.level.mobjs[target].x, doom.level.mobjs[target].y);
    let deltax = tx - ax;
    let deltay = ty - ay;
    let mut d1: i32;
    let mut d2: i32;
    if deltax > 10 * FRACUNIT {
        d1 = DI_EAST;
    } else if deltax < -10 * FRACUNIT {
        d1 = DI_WEST;
    } else {
        d1 = DI_NODIR;
    }
    if deltay < -10 * FRACUNIT {
        d2 = DI_SOUTH;
    } else if deltay > 10 * FRACUNIT {
        d2 = DI_NORTH;
    } else {
        d2 = DI_NODIR;
    }
    // Try the direct (diagonal) route.
    if d1 != DI_NODIR && d2 != DI_NODIR {
        let diag = DIAGS[(((deltay < 0) as usize) << 1) + ((deltax > 0) as usize)];
        doom.level.mobjs[actor].movedir = diag;
        if diag != turnaround && try_walk(doom, actor) {
            return;
        }
    }
    // Try the other directions.
    if doom.random.next_p() > 200 || deltay.abs() > deltax.abs() {
        let tdir = d1;
        d1 = d2;
        d2 = tdir;
    }
    if d1 == turnaround {
        d1 = DI_NODIR;
    }
    if d2 == turnaround {
        d2 = DI_NODIR;
    }
    if d1 != DI_NODIR {
        doom.level.mobjs[actor].movedir = d1;
        if try_walk(doom, actor) {
            return; // either moved forward or attacked
        }
    }
    if d2 != DI_NODIR {
        doom.level.mobjs[actor].movedir = d2;
        if try_walk(doom, actor) {
            return;
        }
    }
    // There is no direct path to the player, so pick another
    // direction: keep going the old way first.
    if olddir != DI_NODIR {
        doom.level.mobjs[actor].movedir = olddir;
        if try_walk(doom, actor) {
            return;
        }
    }
    // Randomly determine the direction of search.
    if doom.random.next_p() & 1 != 0 {
        let mut tdir = DI_EAST;
        while tdir <= DI_SOUTHEAST {
            if tdir != turnaround {
                doom.level.mobjs[actor].movedir = tdir;
                if try_walk(doom, actor) {
                    return;
                }
            }
            tdir = tdir + 1;
        }
    } else {
        let mut tdir = DI_SOUTHEAST;
        while tdir != DI_EAST - 1 {
            if tdir != turnaround {
                doom.level.mobjs[actor].movedir = tdir;
                if try_walk(doom, actor) {
                    return;
                }
            }
            tdir = tdir - 1;
        }
    }
    if turnaround != DI_NODIR {
        doom.level.mobjs[actor].movedir = turnaround;
        if try_walk(doom, actor) {
            return;
        }
    }
    doom.level.mobjs[actor].movedir = DI_NODIR; // can not move
}

//
// P_LookForPlayers
//

pub fn look_for_players(doom: &mut Doom, actor: usize, allaround: bool) -> bool {
    let mut c = 0;
    let stop = (doom.level.mobjs[actor].lastlook - 1) & 3;
    loop {
        let lastlook = doom.level.mobjs[actor].lastlook;
        if doom.game.player_in_game[lastlook as usize] {
            if c == 2 || lastlook == stop {
                // Done looking.
                return false;
            }
            c = c + 1;
            let health = doom.game.players[lastlook as usize].health;
            if health <= 0 {
                // Dead.
                doom.level.mobjs[actor].lastlook = (lastlook + 1) & 3;
                continue;
            }
            let mo = match doom.game.players[lastlook as usize].mo {
                Some(m) => m,
                None => {
                    doom.level.mobjs[actor].lastlook = (lastlook + 1) & 3;
                    continue;
                }
            };
            if !crate::p_sight::check_sight(doom, actor, mo) {
                // Out of sight.
                doom.level.mobjs[actor].lastlook = (lastlook + 1) & 3;
                continue;
            }
            if !allaround {
                let (ax, ay) = (doom.level.mobjs[actor].x, doom.level.mobjs[actor].y);
                let (px, py) = (doom.level.mobjs[mo].x, doom.level.mobjs[mo].y);
                let an = crate::r_bsp::point_to_angle2(ax, ay, px, py)
                    .wrapping_sub(doom.level.mobjs[actor].angle);
                if an > ANG90 && an < ANG270 {
                    let dist = crate::p_maputl::aprox_distance(px - ax, py - ay);
                    // If real close, react anyway.
                    if dist > MELEERANGE {
                        // Behind back.
                        doom.level.mobjs[actor].lastlook = (lastlook + 1) & 3;
                        continue;
                    }
                }
            }
            doom.level.mobjs[actor].target = Some(mo);
            return true;
        }
        doom.level.mobjs[actor].lastlook = (lastlook + 1) & 3;
    }
}

// Face the target (A_FaceTarget's body, shared by the
// attacks). Clears MF_AMBUSH and adds the fuzzy-player
// spread for MF_SHADOW targets.
fn face_target(doom: &mut Doom, actor: usize) {
    let target = match doom.level.mobjs[actor].target {
        Some(t) => t,
        None => return,
    };
    doom.level.mobjs[actor].flags &= !crate::p_mobj::MF_AMBUSH;
    let (ax, ay) = (doom.level.mobjs[actor].x, doom.level.mobjs[actor].y);
    let (tx, ty) = (doom.level.mobjs[target].x, doom.level.mobjs[target].y);
    doom.level.mobjs[actor].angle = crate::r_bsp::point_to_angle2(ax, ay, tx, ty);
    if doom.level.mobjs[target].flags & crate::p_mobj::MF_SHADOW != 0 {
        let spread = ((doom.random.next_p() as i32) - (doom.random.next_p() as i32)) << 21;
        let angle = doom.level.mobjs[actor].angle;
        doom.level.mobjs[actor].angle = angle.wrapping_add(spread as u32);
    }
}

// Damage the actor's target for `damage` (the melee attacks
// all do P_DamageMobj(target, actor, actor, damage)).
fn damage_target(doom: &mut Doom, actor: usize, damage: i32) {
    let target = match doom.level.mobjs[actor].target {
        Some(t) => t,
        None => return,
    };
    crate::p_inter::damage_mobj(doom, target, Some(actor), Some(actor), damage);
}

//
// The monster A_* actions.
//

pub fn a_look(doom: &mut Doom, idx: usize) {
    // Any shot will wake up.
    doom.level.mobjs[idx].threshold = 0;
    let sec = doom.level.subsectors[doom.level.mobjs[idx].subsector].sector;
    let targ = doom.level.sectors[sec].soundtarget;
    let mut seen = false;
    if let Some(t) = targ {
        if t < doom.level.mobjs.len()
            && !doom.level.mobjs[t].removed
            && doom.level.mobjs[t].flags & crate::p_mobj::MF_SHOOTABLE != 0
        {
            doom.level.mobjs[idx].target = Some(t);
            if doom.level.mobjs[idx].flags & crate::p_mobj::MF_AMBUSH != 0 {
                if crate::p_sight::check_sight(doom, idx, t) {
                    seen = true;
                }
            } else {
                seen = true;
            }
        }
    }
    if !seen && !look_for_players(doom, idx, false) {
        return;
    }
    // Go into chase state. The seesound: vanilla picks the
    // variant with the sim RNG (sfx_posit1+P_Random()%3 /
    // sfx_bgsit1+P_Random()%2), so the pick consumes one
    // P_Random call and the variant follows from that same
    // value — never a sound-local RNG, or the sim stream
    // desyncs from vanilla (t211: tick 175->176). The
    // spider / cyborg play at full volume (p_enemy.c A_Look).
    let info = info_of(doom, idx);
    if info.seesound != 0 {
        let mut sound = SfxId::from_raw(info.seesound);
        if info.seesound == SfxId::Posit1.as_usize() as i32
            || info.seesound == SfxId::Posit2.as_usize() as i32
            || info.seesound == SfxId::Posit3.as_usize() as i32
        {
            let r = doom.random.next_p();
            sound = SfxId::from_usize(
                SfxId::Posit1.as_usize() + (r % 3) as usize,
            );
        } else if info.seesound == SfxId::Bgsit1.as_usize() as i32
            || info.seesound == SfxId::Bgsit2.as_usize() as i32
        {
            let r = doom.random.next_p();
            sound = SfxId::from_usize(
                SfxId::Bgsit1.as_usize() + (r % 2) as usize,
            );
        }
        let mtype = doom.level.mobjs[idx].mobj_type;
        if mtype == MobjType::Spider || mtype == MobjType::Cyborg {
            doom.s_start_sound(None, sound);
        } else {
            doom.s_start_sound(Some(idx), sound);
        }
    }
    let seestate = info.seestate;
    crate::p_mobj::set_mobj_state(doom, idx, seestate);
}

pub fn a_chase(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].reactiontime != 0 {
        doom.level.mobjs[idx].reactiontime -= 1;
    }
    // Modify target threshold.
    if doom.level.mobjs[idx].threshold != 0 {
        let target = doom.level.mobjs[idx].target;
        match target {
            Some(t) if doom.level.mobjs[t].health > 0 => {
                doom.level.mobjs[idx].threshold -= 1;
            }
            _ => {
                doom.level.mobjs[idx].threshold = 0;
            }
        }
    }
    // Turn towards the movement direction if not there yet.
    if doom.level.mobjs[idx].movedir < 8 {
        let angle = doom.level.mobjs[idx].angle & (7 << 29);
        doom.level.mobjs[idx].angle = angle;
        let delta = (angle.wrapping_sub(
            (doom.level.mobjs[idx].movedir as u32) << 29,
        )) as i32;
        if delta > 0 {
            let a = doom.level.mobjs[idx].angle;
            doom.level.mobjs[idx].angle = a.wrapping_sub(ANG90 / 2);
        } else if delta < 0 {
            let a = doom.level.mobjs[idx].angle;
            doom.level.mobjs[idx].angle = a.wrapping_add(ANG90 / 2);
        }
    }
    let target = doom.level.mobjs[idx].target;
    let target_ok = match target {
        Some(t) => {
            t < doom.level.mobjs.len()
                && doom.level.mobjs[t].flags & crate::p_mobj::MF_SHOOTABLE != 0
        }
        None => false,
    };
    if !target_ok {
        // Look for a new target.
        if look_for_players(doom, idx, true) {
            return; // got a new target
        }
        let spawnstate = info_of(doom, idx).spawnstate;
        crate::p_mobj::set_mobj_state(doom, idx, spawnstate);
        return;
    }
    // Do not attack twice in a row.
    if doom.level.mobjs[idx].flags & crate::p_mobj::MF_JUSTATTACKED != 0 {
        doom.level.mobjs[idx].flags &= !crate::p_mobj::MF_JUSTATTACKED;
        if doom.game.skill != Skill::Nightmare && !doom.game.fast_parm {
            new_chase_dir(doom, idx);
        }
        return;
    }
    // Check for a melee attack.
    let info = info_of(doom, idx);
    if info.meleestate != StateNum::Null && check_melee_range(doom, idx) {
        if info.attacksound != 0 {
            doom.s_start_sound(Some(idx), SfxId::from_raw(info.attacksound));
        }
        let meleestate = info.meleestate;
        crate::p_mobj::set_mobj_state(doom, idx, meleestate);
        return;
    }
    // Check for a missile attack.
    if info.missilestate != StateNum::Null {
        let mut nomissile = false;
        if doom.game.skill < Skill::Nightmare
            && !doom.game.fast_parm
            && doom.level.mobjs[idx].movecount != 0
        {
            nomissile = true;
        }
        if !nomissile && !check_missile_range(doom, idx) {
            nomissile = true;
        }
        if !nomissile {
            let missilestate = info.missilestate;
            crate::p_mobj::set_mobj_state(doom, idx, missilestate);
            doom.level.mobjs[idx].flags |= crate::p_mobj::MF_JUSTATTACKED;
            return;
        }
    }
    // Possibly choose another target.
    if doom.game.netgame
        && doom.level.mobjs[idx].threshold == 0
        && !crate::p_sight::check_sight(doom, idx, target.unwrap())
    {
        if look_for_players(doom, idx, true) {
            return; // got a new target
        }
    }
    // Chase towards the player.
    doom.level.mobjs[idx].movecount -= 1;
    if doom.level.mobjs[idx].movecount < 0 || !p_move(doom, idx) {
        new_chase_dir(doom, idx);
    }
    // Make an active sound.
    if info.activesound != 0 && doom.random.next_p() < 3 {
        doom.s_start_sound(Some(idx), SfxId::from_raw(info.activesound));
    }
}

pub fn a_face_target(doom: &mut Doom, idx: usize) {
    face_target(doom, idx);
}

pub fn a_pos_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    let angle = doom.level.mobjs[idx].angle;
    let slope = crate::p_map::aim_line_attack(doom, idx, angle, MISSILERANGE);
    doom.s_start_sound(Some(idx), SfxId::Pistol);
    let spread = ((doom.random.next_p() as i32) - (doom.random.next_p() as i32)) << 20;
    let angle = angle.wrapping_add(spread as u32);
    let damage = ((doom.random.next_p() as i32 % 5) + 1) * 3;
    crate::p_map::line_attack(doom, idx, angle, MISSILERANGE, slope, damage);
}

pub fn a_spos_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    doom.s_start_sound(Some(idx), SfxId::Shotgn);
    face_target(doom, idx);
    let bangle = doom.level.mobjs[idx].angle;
    let slope = crate::p_map::aim_line_attack(doom, idx, bangle, MISSILERANGE);
    let mut i = 0;
    while i < 3 {
        let spread = ((doom.random.next_p() as i32) - (doom.random.next_p() as i32)) << 20;
        let angle = bangle.wrapping_add(spread as u32);
        let damage = ((doom.random.next_p() as i32 % 5) + 1) * 3;
        crate::p_map::line_attack(doom, idx, angle, MISSILERANGE, slope, damage);
        i = i + 1;
    }
}

pub fn a_cpos_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    doom.s_start_sound(Some(idx), SfxId::Shotgn);
    face_target(doom, idx);
    let bangle = doom.level.mobjs[idx].angle;
    let slope = crate::p_map::aim_line_attack(doom, idx, bangle, MISSILERANGE);
    let spread = ((doom.random.next_p() as i32) - (doom.random.next_p() as i32)) << 20;
    let angle = bangle.wrapping_add(spread as u32);
    let damage = ((doom.random.next_p() as i32 % 5) + 1) * 3;
    crate::p_map::line_attack(doom, idx, angle, MISSILERANGE, slope, damage);
}

pub fn a_cpos_refire(doom: &mut Doom, idx: usize) {
    // Keep firing unless the target got out of sight.
    face_target(doom, idx);
    if doom.random.next_p() < 40 {
        return;
    }
    let target = doom.level.mobjs[idx].target;
    let lost = match target {
        Some(t) => {
            doom.level.mobjs[t].health <= 0 || !crate::p_sight::check_sight(doom, idx, t)
        }
        None => true,
    };
    if lost {
        let seestate = info_of(doom, idx).seestate;
        crate::p_mobj::set_mobj_state(doom, idx, seestate);
    }
}

pub fn a_spid_refire(doom: &mut Doom, idx: usize) {
    // Keep firing unless the target got out of sight.
    face_target(doom, idx);
    if doom.random.next_p() < 10 {
        return;
    }
    let target = doom.level.mobjs[idx].target;
    let lost = match target {
        Some(t) => {
            doom.level.mobjs[t].health <= 0 || !crate::p_sight::check_sight(doom, idx, t)
        }
        None => true,
    };
    if lost {
        let seestate = info_of(doom, idx).seestate;
        crate::p_mobj::set_mobj_state(doom, idx, seestate);
    }
}

pub fn a_troop_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    if check_melee_range(doom, idx) {
        doom.s_start_sound(Some(idx), SfxId::Claw);
        let damage = ((doom.random.next_p() as i32 % 8) + 1) * 3;
        damage_target(doom, idx, damage);
        return;
    }
    // Launch a missile.
    let target = doom.level.mobjs[idx].target.unwrap();
    crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Troopshot);
}

pub fn a_sarg_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    if check_melee_range(doom, idx) {
        let damage = ((doom.random.next_p() as i32 % 10) + 1) * 4;
        damage_target(doom, idx, damage);
    }
}

pub fn a_head_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    if check_melee_range(doom, idx) {
        let damage = ((doom.random.next_p() as i32 % 6) + 1) * 10;
        damage_target(doom, idx, damage);
        return;
    }
    // Launch a missile.
    let target = doom.level.mobjs[idx].target.unwrap();
    crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Headshot);
}

pub fn a_bruis_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    if check_melee_range(doom, idx) {
        doom.s_start_sound(Some(idx), SfxId::Claw);
        let damage = ((doom.random.next_p() as i32 % 8) + 1) * 10;
        damage_target(doom, idx, damage);
        return;
    }
    // Launch a missile.
    let target = doom.level.mobjs[idx].target.unwrap();
    crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Bruisershot);
}

pub fn a_cyber_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    let target = doom.level.mobjs[idx].target.unwrap();
    crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Rocket);
}

pub fn a_bspi_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    // Launch a missile.
    let target = doom.level.mobjs[idx].target.unwrap();
    crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Arachplaz);
}

pub fn a_skel_missile(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    doom.level.mobjs[idx].z += 16 * FRACUNIT; // so missile spawns higher
    let target = doom.level.mobjs[idx].target.unwrap();
    let mo = crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Tracer);
    doom.level.mobjs[idx].z -= 16 * FRACUNIT; // back to normal
    if let Some(m) = mo {
        let (momx, momy) = (doom.level.mobjs[m].momx, doom.level.mobjs[m].momy);
        doom.level.mobjs[m].x += momx;
        doom.level.mobjs[m].y += momy;
        doom.level.mobjs[m].tracer = Some(target);
    }
}

pub fn a_skel_whoosh(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    doom.s_start_sound(Some(idx), SfxId::Skeswg);
}

pub fn a_skel_fist(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    if check_melee_range(doom, idx) {
        let damage = ((doom.random.next_p() as i32 % 10) + 1) * 6;
        doom.s_start_sound(Some(idx), SfxId::Skepch);
        damage_target(doom, idx, damage);
    }
}

pub fn a_pain(doom: &mut Doom, idx: usize) {
    if info_of(doom, idx).painsound != 0 {
        doom.s_start_sound(Some(idx), SfxId::from_raw(info_of(doom, idx).painsound));
    }
}

pub fn a_scream(doom: &mut Doom, idx: usize) {
    // The death sound is picked from the mobjinfo deathsound.
    // Vanilla picks the variant with the sim RNG
    // (sfx_podth1+P_Random()%3 / sfx_bgdth1+P_Random()%2), so
    // the pick consumes one P_Random call and the variant
    // follows from that same value — never a sound-local RNG,
    // or the sim stream desyncs from vanilla at the first
    // monster death (t211 follow-up: the t400 divergence).
    // Full volume for spider / cyborg (p_enemy.c A_Scream).
    let info = info_of(doom, idx);
    let deathsound = info.deathsound;
    if deathsound == 0 {
        return;
    }
    let mut sound = SfxId::from_raw(deathsound);
    if deathsound == SfxId::Podth1.as_usize() as i32
        || deathsound == SfxId::Podth2.as_usize() as i32
        || deathsound == SfxId::Podth3.as_usize() as i32
    {
        let r = doom.random.next_p();
        sound = SfxId::from_usize(
            SfxId::Podth1.as_usize() + (r % 3) as usize,
        );
    } else if deathsound == SfxId::Bgdth1.as_usize() as i32
        || deathsound == SfxId::Bgdth2.as_usize() as i32
    {
        let r = doom.random.next_p();
        sound = SfxId::from_usize(
            SfxId::Bgdth1.as_usize() + (r % 2) as usize,
        );
    }
    let mtype = doom.level.mobjs[idx].mobj_type;
    if mtype == MobjType::Spider || mtype == MobjType::Cyborg {
        doom.s_start_sound(None, sound);
    } else {
        doom.s_start_sound(Some(idx), sound);
    }
}

pub fn a_xscream(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::Slop);
}

pub fn a_player_scream(doom: &mut Doom, idx: usize) {
    // Default death sound is sfx_pldeth; commercial games use
    // sfx_pdiehi when the player dies below -50 health
    // (p_enemy.c A_PlayerScream).
    let health = doom.level.mobjs[idx].health;
    let sound = if doom.identity.mode == GameMode::Commercial && health < -50 {
        SfxId::Pdiehi
    } else {
        SfxId::Pldeth
    };
    doom.s_start_sound(Some(idx), sound);
}

pub fn a_fall(doom: &mut Doom, idx: usize) {
    // The actor is on the ground, it can be walked over.
    doom.level.mobjs[idx].flags &= !crate::p_mobj::MF_SOLID;
}

pub fn a_explode(doom: &mut Doom, idx: usize) {
    let target = doom.level.mobjs[idx].target;
    crate::p_map::radius_attack(doom, idx, target, 128);
}

// Whether the death of this monster type may trigger the
// end-of-episode special action (CheckBossEnd in p_enemy.c).
fn check_boss_end(doom: &Doom, mtype: MobjType) -> bool {
    if doom.identity.version < GameVersion::ExeUltimate {
        if doom.game.map != 8 {
            return false;
        }
        // Baron death on later episodes is nothing special.
        if mtype == MobjType::Bruiser && doom.game.episode != 1 {
            return false;
        }
        return true;
    }
    // New logic that appeared in Ultimate Doom: bosses only
    // trigger on their specific episode.
    match doom.game.episode {
        1 => doom.game.map == 8 && mtype == MobjType::Bruiser,
        2 => doom.game.map == 8 && mtype == MobjType::Cyborg,
        3 => doom.game.map == 8 && mtype == MobjType::Spider,
        4 => {
            (doom.game.map == 6 && mtype == MobjType::Cyborg)
                || (doom.game.map == 8 && mtype == MobjType::Spider)
        }
        _ => doom.game.map == 8,
    }
}

// True when another live mobj of the same type exists (the
// "all bosses are dead" / "all Keens are dead" scan over the
// thinker list; the guest scans Level.mobjs instead, which
// holds exactly the live mobjs).
fn other_live_same_type(doom: &Doom, idx: usize) -> bool {
    let mtype = doom.level.mobjs[idx].mobj_type;
    let mut i = 0;
    while i < doom.level.mobjs.len() {
        if i != idx
            && !doom.level.mobjs[i].removed
            && doom.level.mobjs[i].mobj_type == mtype
            && doom.level.mobjs[i].health > 0
        {
            return true;
        }
        i = i + 1;
    }
    false
}

pub fn a_boss_death(doom: &mut Doom, idx: usize) {
    let mtype = doom.level.mobjs[idx].mobj_type;
    if doom.identity.mode == GameMode::Commercial {
        if doom.game.map != 7 {
            return;
        }
        if mtype != MobjType::Fatso && mtype != MobjType::Baby {
            return;
        }
    } else if !check_boss_end(doom, mtype) {
        return;
    }
    // Make sure there is a player alive for victory.
    let mut i = 0;
    let mut alive = false;
    while i < crate::g_game::MAXPLAYERS {
        if doom.game.player_in_game[i] && doom.game.players[i].health > 0 {
            alive = true;
            break;
        }
        i = i + 1;
    }
    if !alive {
        return; // no one left alive, so do not end game
    }
    // Scan the remaining thinkers to see if all bosses are dead.
    if other_live_same_type(doom, idx) {
        return; // other boss not dead
    }
    // Victory!
    if doom.identity.mode == GameMode::Commercial {
        if doom.game.map == 7 {
            if mtype == MobjType::Fatso {
                crate::p_spec::do_floor(doom, 666, crate::p_spec::FloorType::LowerFloorToLowest);
                return;
            }
            if mtype == MobjType::Baby {
                crate::p_spec::do_floor(doom, 667, crate::p_spec::FloorType::RaiseToTexture);
                return;
            }
        }
    } else {
        match doom.game.episode {
            1 => {
                crate::p_spec::do_floor(doom, 666, crate::p_spec::FloorType::LowerFloorToLowest);
                return;
            }
            4 => match doom.game.map {
                6 => {
                    crate::p_spec::do_door(doom, 666, crate::p_spec::DoorType::BlazeOpen);
                    return;
                }
                8 => {
                    crate::p_spec::do_floor(doom, 666, crate::p_spec::FloorType::LowerFloorToLowest);
                    return;
                }
                _ => (),
            },
            _ => (),
        }
    }
    // G_ExitLevel: the parent wires GameAction::Completed in
    // g_ticker (the Phase 5 intermission path).
    doom.game.action = GameAction::Completed;
}

pub fn a_hoof(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::Hoof);
    a_chase(doom, idx);
}

pub fn a_metal(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::Metal);
    a_chase(doom, idx);
}

pub fn a_baby_metal(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::Bspwlk);
    a_chase(doom, idx);
}

pub fn a_brain_awake(doom: &mut Doom, idx: usize) {
    // Find all the target spots. The C statics
    // (braintargets / numbraintargets / braintargeton) have
    // no home in the guest, so the list is rebuilt by
    // scanning for MT_BOSSTARGET on each spit; reset the
    // cycle index (kept in the brain's lastlook) and the
    // easy toggle (kept in its movecount) here.
    doom.level.mobjs[idx].lastlook = 0;
    doom.level.mobjs[idx].movecount = 0;
    doom.s_start_sound(None, SfxId::Bossit);
}

pub fn a_brain_pain(doom: &mut Doom, _idx: usize) {
    doom.s_start_sound(None, SfxId::Bospn);
}

pub fn a_brain_scream(doom: &mut Doom, idx: usize) {
    let (mx, my) = (doom.level.mobjs[idx].x, doom.level.mobjs[idx].y);
    let mut x = mx - 196 * FRACUNIT;
    while x < mx + 320 * FRACUNIT {
        let y = my - 320 * FRACUNIT;
        let z = 128 + (doom.random.next_p() as i32) * 2 * FRACUNIT;
        let th = crate::p_mobj::spawn_mobj(doom, x, y, z, MobjType::Rocket);
        doom.level.mobjs[th].momz = (doom.random.next_p() as i32) * 512;
        crate::p_mobj::set_mobj_state(doom, th, StateNum::Brainexplode1);
        let mut tics = doom.level.mobjs[th].tics - ((doom.random.next_p() as i32) & 7);
        if tics < 1 {
            tics = 1;
        }
        doom.level.mobjs[th].tics = tics;
        x += FRACUNIT * 8;
    }
    doom.s_start_sound(None, SfxId::Bosdth);
}

pub fn a_brain_explode(doom: &mut Doom, idx: usize) {
    let (mx, my) = (doom.level.mobjs[idx].x, doom.level.mobjs[idx].y);
    let x = mx + ((doom.random.next_p() as i32) - (doom.random.next_p() as i32)) * 2048;
    let y = my;
    let z = 128 + (doom.random.next_p() as i32) * 2 * FRACUNIT;
    let th = crate::p_mobj::spawn_mobj(doom, x, y, z, MobjType::Rocket);
    doom.level.mobjs[th].momz = (doom.random.next_p() as i32) * 512;
    crate::p_mobj::set_mobj_state(doom, th, StateNum::Brainexplode1);
    let mut tics = doom.level.mobjs[th].tics - ((doom.random.next_p() as i32) & 7);
    if tics < 1 {
        tics = 1;
    }
    doom.level.mobjs[th].tics = tics;
}

pub fn a_brain_die(doom: &mut Doom, _idx: usize) {
    // G_ExitLevel: the parent wires GameAction::Completed in
    // g_ticker (the Phase 5 intermission path).
    doom.game.action = GameAction::Completed;
}

pub fn a_brain_spit(doom: &mut Doom, idx: usize) {
    // The C `easy` static toggles on every call and skips
    // every other spit on easy skill or below; it lives in
    // the brain's movecount here (see the header comment).
    doom.level.mobjs[idx].movecount ^= 1;
    let easy = doom.level.mobjs[idx].movecount & 1;
    if doom.game.skill <= Skill::Easy && easy == 0 {
        return;
    }
    // Shoot a cube at the current target: rebuild the
    // MT_BOSSTARGET list and cycle through it (the cycle
    // index lives in the brain's lastlook; see the header
    // comment).
    let targets: Vec<usize> = {
        let mut v: Vec<usize> = Vec::new();
        let mut i = 0;
        while i < doom.level.mobjs.len() {
            if !doom.level.mobjs[i].removed
                && doom.level.mobjs[i].mobj_type == MobjType::Bosstarget
            {
                v.push(i);
            }
            i = i + 1;
        }
        v
    };
    if targets.is_empty() {
        return;
    }
    let on = doom.level.mobjs[idx].lastlook as usize % targets.len();
    doom.level.mobjs[idx].lastlook = ((on + 1) % targets.len()) as i32;
    let targ = targets[on];
    // Spawn the brain missile.
    let newmobj = match crate::p_mobj::spawn_missile(doom, idx, targ, MobjType::Spawnshot) {
        Some(m) => m,
        None => return,
    };
    doom.level.mobjs[newmobj].target = Some(targ);
    let momy = doom.level.mobjs[newmobj].momy;
    let state_tics = crate::info::STATES[doom.level.mobjs[newmobj].state.as_usize()].tics;
    if momy != 0 && state_tics != 0 {
        let (ty, my) = (
            doom.level.mobjs[targ].y,
            doom.level.mobjs[idx].y,
        );
        doom.level.mobjs[newmobj].reactiontime = ((ty - my) / momy) / state_tics;
    } else {
        doom.level.mobjs[newmobj].reactiontime = 0;
    }
    doom.s_start_sound(None, SfxId::Bospit);
}

pub fn a_spawn_sound(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::Boscub);
    a_spawn_fly(doom, idx);
}

pub fn a_spawn_fly(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].reactiontime != 0 {
        doom.level.mobjs[idx].reactiontime -= 1;
        return; // still flying
    }
    // The cube's target is a boss target spot; the C code
    // substitutes a (0, 0, 0) dummy when it is NULL (see the
    // header comment) — without one there is nowhere to
    // spawn, so the cube keeps flying.
    let targ = match doom.level.mobjs[idx].target {
        Some(t) => t,
        None => return,
    };
    let (tx, ty, tz) = (
        doom.level.mobjs[targ].x,
        doom.level.mobjs[targ].y,
        doom.level.mobjs[targ].z,
    );
    // First spawn teleport fog.
    let fog = crate::p_mobj::spawn_mobj(doom, tx, ty, tz, MobjType::Spawnfire);
    doom.s_start_sound(Some(fog), SfxId::Telept);
    let _ = fog;
    // Randomly select a monster to spawn, with decreasing
    // likelihood.
    let r = doom.random.next_p() as i32;
    let mtype = if r < 50 {
        MobjType::Troop
    } else if r < 90 {
        MobjType::Sergeant
    } else if r < 120 {
        MobjType::Shadows
    } else if r < 130 {
        MobjType::Pain
    } else if r < 160 {
        MobjType::Head
    } else if r < 162 {
        MobjType::Vile
    } else if r < 172 {
        MobjType::Undead
    } else if r < 192 {
        MobjType::Baby
    } else if r < 222 {
        MobjType::Fatso
    } else if r < 246 {
        MobjType::Knight
    } else {
        MobjType::Bruiser
    };
    let newmobj = crate::p_mobj::spawn_mobj(doom, tx, ty, tz, mtype);
    if look_for_players(doom, newmobj, true) {
        let seestate = info_of(doom, newmobj).seestate;
        crate::p_mobj::set_mobj_state(doom, newmobj, seestate);
    }
    // Telefrag anything in this spot.
    crate::p_map::teleport_move(doom, newmobj, tx, ty);
    // Remove self (i.e. the cube).
    crate::p_mobj::remove_mobj(doom, idx);
}

pub fn a_fire(doom: &mut Doom, idx: usize) {
    let dest = match doom.level.mobjs[idx].tracer {
        Some(t) => t,
        None => return,
    };
    // The C code substitutes a (0, 0, 0) dummy for a NULL
    // target (see the header comment); without a target the
    // fire has nothing to track, so it stays put.
    let target = match doom.level.mobjs[idx].target {
        Some(t) => t,
        None => return,
    };
    // Don't move it if the vile lost sight.
    if !crate::p_sight::check_sight(doom, target, dest) {
        return;
    }
    let an = doom.level.mobjs[dest].angle;
    let (dx, dy, dz) = (
        doom.level.mobjs[dest].x,
        doom.level.mobjs[dest].y,
        doom.level.mobjs[dest].z,
    );
    crate::p_maputl::unset_thing_position(doom, idx);
    doom.level.mobjs[idx].x = dx + fixed_mul(24 * FRACUNIT, fine_cosine(an));
    doom.level.mobjs[idx].y = dy + fixed_mul(24 * FRACUNIT, fine_sine(an));
    doom.level.mobjs[idx].z = dz;
    crate::p_maputl::set_thing_position(doom, idx);
}

pub fn a_fire_crackle(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::Flame);
    a_fire(doom, idx);
}

pub fn a_start_fire(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::Flamst);
    a_fire(doom, idx);
}

pub fn a_tracer(doom: &mut Doom, idx: usize) {
    if doom.tic & 3 != 0 {
        return;
    }
    let (ax, ay, az) = (
        doom.level.mobjs[idx].x,
        doom.level.mobjs[idx].y,
        doom.level.mobjs[idx].z,
    );
    // Spawn a puff of smoke behind the rocket.
    crate::p_mobj::spawn_puff(doom, ax, ay, az);
    let (momx, momy) = (doom.level.mobjs[idx].momx, doom.level.mobjs[idx].momy);
    let th = crate::p_mobj::spawn_mobj(doom, ax - momx, ay - momy, az, MobjType::Smoke);
    doom.level.mobjs[th].momz = FRACUNIT;
    let mut tics = doom.level.mobjs[th].tics - ((doom.random.next_p() as i32) & 3);
    if tics < 1 {
        tics = 1;
    }
    doom.level.mobjs[th].tics = tics;
    // Adjust direction.
    let dest = match doom.level.mobjs[idx].tracer {
        Some(t) => t,
        None => return,
    };
    if doom.level.mobjs[dest].health <= 0 {
        return;
    }
    let (dx, dy) = (doom.level.mobjs[dest].x, doom.level.mobjs[dest].y);
    let exact = crate::r_bsp::point_to_angle2(ax, ay, dx, dy);
    let angle = doom.level.mobjs[idx].angle;
    if exact != angle {
        if exact.wrapping_sub(angle) > 0x80000000 {
            let mut a = angle.wrapping_sub(TRACEANGLE);
            if exact.wrapping_sub(a) < 0x80000000 {
                a = exact;
            }
            doom.level.mobjs[idx].angle = a;
        } else {
            let mut a = angle.wrapping_add(TRACEANGLE);
            if exact.wrapping_sub(a) > 0x80000000 {
                a = exact;
            }
            doom.level.mobjs[idx].angle = a;
        }
    }
    let angle = doom.level.mobjs[idx].angle;
    let speed = info_of(doom, idx).speed;
    doom.level.mobjs[idx].momx = fixed_mul(speed, fine_cosine(angle));
    doom.level.mobjs[idx].momy = fixed_mul(speed, fine_sine(angle));
    // Change slope.
    let (ax, ay, az) = (
        doom.level.mobjs[idx].x,
        doom.level.mobjs[idx].y,
        doom.level.mobjs[idx].z,
    );
    let (dx, dy, dz) = (
        doom.level.mobjs[dest].x,
        doom.level.mobjs[dest].y,
        doom.level.mobjs[dest].z,
    );
    let mut dist = crate::p_maputl::aprox_distance(dx - ax, dy - ay);
    dist = dist / speed;
    if dist < 1 {
        dist = 1;
    }
    let slope = (dz + 40 * FRACUNIT - az) / dist;
    if slope < doom.level.mobjs[idx].momz {
        doom.level.mobjs[idx].momz -= FRACUNIT / 8;
    } else {
        doom.level.mobjs[idx].momz += FRACUNIT / 8;
    }
}

// PIT_VileCheck: true when `thing` is a corpse that can be
// raised at (tryx, tryy) — i.e. the C callback returning
// false (stop checking). The found corpse's momentum is
// zeroed and its height is quadrupled for the fit check,
// exactly like the C code.
fn pit_vile_check(doom: &mut Doom, thing: usize, tryx: Fixed, tryy: Fixed) -> bool {
    if doom.level.mobjs[thing].flags & crate::p_mobj::MF_CORPSE == 0 {
        return false; // not a monster
    }
    if doom.level.mobjs[thing].tics != -1 {
        return false; // not lying still yet
    }
    let info = info_of(doom, thing);
    if info.raisestate == StateNum::Null {
        return false; // monster doesn't have a raise state
    }
    let maxdist = info.radius + info_of_type(MobjType::Vile).radius;
    if (doom.level.mobjs[thing].x - tryx).abs() > maxdist
        || (doom.level.mobjs[thing].y - tryy).abs() > maxdist
    {
        return false; // not actually touching
    }
    doom.level.mobjs[thing].momx = 0;
    doom.level.mobjs[thing].momy = 0;
    doom.level.mobjs[thing].height <<= 2;
    let (tx, ty) = (doom.level.mobjs[thing].x, doom.level.mobjs[thing].y);
    let check = crate::p_map::check_position(doom, thing, tx, ty);
    doom.level.mobjs[thing].height >>= 2;
    if !check {
        return false; // doesn't fit here
    }
    true // got one, so stop checking
}

pub fn a_vile_chase(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].movedir != DI_NODIR
        && doom.level.mobjs[idx].movedir >= 0
        && doom.level.mobjs[idx].movedir < 8
    {
        // Check for corpses to raise.
        let movedir = doom.level.mobjs[idx].movedir;
        let speed = info_of(doom, idx).speed;
        let (ax, ay) = (doom.level.mobjs[idx].x, doom.level.mobjs[idx].y);
        let viletryx = ax + speed * XSPEED[movedir as usize];
        let viletryy = ay + speed * YSPEED[movedir as usize];
        let orgx = doom.level.blockmap.orgx;
        let orgy = doom.level.blockmap.orgy;
        let xl = (viletryx - orgx - MAXRADIUS * 2) >> MAPBLOCKSHIFT;
        let xh = (viletryx - orgx + MAXRADIUS * 2) >> MAPBLOCKSHIFT;
        let yl = (viletryy - orgy - MAXRADIUS * 2) >> MAPBLOCKSHIFT;
        let yh = (viletryy - orgy + MAXRADIUS * 2) >> MAPBLOCKSHIFT;
        let mut bx = xl;
        while bx <= xh {
            let mut by = yl;
            while by <= yh {
                if let Some(bi) = crate::p_mapdata::block_index(&doom.level, bx, by) {
                    // Clone the block's thing list: the check
                    // below takes &mut Doom.
                    let things: Vec<usize> = doom.level.blockmap.links[bi].to_vec();
                    let mut i = 0;
                    while i < things.len() {
                        let thing = things[i];
                        i = i + 1;
                        if pit_vile_check(doom, thing, viletryx, viletryy) {
                            // Got one!
                            let temp = doom.level.mobjs[idx].target;
                            doom.level.mobjs[idx].target = Some(thing);
                            face_target(doom, idx);
                            doom.level.mobjs[idx].target = temp;
                            crate::p_mobj::set_mobj_state(doom, idx, StateNum::VileHeal1);
                            doom.s_start_sound(Some(thing), SfxId::Slop);
                            let info = info_of(doom, thing);
                            crate::p_mobj::set_mobj_state(doom, thing, info.raisestate);
                            doom.level.mobjs[thing].height <<= 2;
                            doom.level.mobjs[thing].flags = info.flags;
                            doom.level.mobjs[thing].health = info.spawnhealth;
                            doom.level.mobjs[thing].target = None;
                            return;
                        }
                    }
                }
                by = by + 1;
            }
            bx = bx + 1;
        }
    }
    // Return to normal attack.
    a_chase(doom, idx);
}

pub fn a_vile_start(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::Vilatk);
}

pub fn a_vile_target(doom: &mut Doom, idx: usize) {
    let target = match doom.level.mobjs[idx].target {
        Some(t) => t,
        None => return,
    };
    face_target(doom, idx);
    // NOTE: upstream passes target->x for both x and y here;
    // reproduced verbatim (see the header comment).
    let (tx, tz) = (doom.level.mobjs[target].x, doom.level.mobjs[target].z);
    let fog = crate::p_mobj::spawn_mobj(doom, tx, tx, tz, MobjType::Fire);
    doom.level.mobjs[idx].tracer = Some(fog);
    doom.level.mobjs[fog].target = Some(idx);
    doom.level.mobjs[fog].tracer = Some(target);
    a_fire(doom, fog);
}

pub fn a_vile_attack(doom: &mut Doom, idx: usize) {
    let target = match doom.level.mobjs[idx].target {
        Some(t) => t,
        None => return,
    };
    face_target(doom, idx);
    if !crate::p_sight::check_sight(doom, idx, target) {
        return;
    }
    doom.s_start_sound(Some(idx), SfxId::Barexp);
    crate::p_inter::damage_mobj(doom, target, Some(idx), Some(idx), 20);
    let mass = info_of(doom, target).mass;
    doom.level.mobjs[target].momz = 1000 * FRACUNIT / mass;
    let an = doom.level.mobjs[idx].angle;
    let fire = match doom.level.mobjs[idx].tracer {
        Some(f) => f,
        None => return,
    };
    // Move the fire between the vile and the player.
    let (tx, ty) = (doom.level.mobjs[target].x, doom.level.mobjs[target].y);
    doom.level.mobjs[fire].x = tx - fixed_mul(24 * FRACUNIT, fine_cosine(an));
    doom.level.mobjs[fire].y = ty - fixed_mul(24 * FRACUNIT, fine_sine(an));
    crate::p_map::radius_attack(doom, fire, Some(idx), 70);
}

pub fn a_fat_raise(doom: &mut Doom, idx: usize) {
    face_target(doom, idx);
    doom.s_start_sound(Some(idx), SfxId::Manatk);
}

pub fn a_fat_attack1(doom: &mut Doom, idx: usize) {
    face_target(doom, idx);
    // Change direction to ...
    let angle = doom.level.mobjs[idx].angle;
    doom.level.mobjs[idx].angle = angle.wrapping_add(FATSPREAD);
    // The C code substitutes a (0, 0, 0) dummy for a NULL
    // target (see the header comment).
    let target = match doom.level.mobjs[idx].target {
        Some(t) => t,
        None => return,
    };
    crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Fatshot);
    let mo = match crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Fatshot) {
        Some(m) => m,
        None => return,
    };
    let angle = doom.level.mobjs[mo].angle;
    doom.level.mobjs[mo].angle = angle.wrapping_add(FATSPREAD);
    let angle = doom.level.mobjs[mo].angle;
    let speed = info_of(doom, mo).speed;
    doom.level.mobjs[mo].momx = fixed_mul(speed, fine_cosine(angle));
    doom.level.mobjs[mo].momy = fixed_mul(speed, fine_sine(angle));
}

pub fn a_fat_attack2(doom: &mut Doom, idx: usize) {
    face_target(doom, idx);
    // Now here choose the opposite deviation.
    let angle = doom.level.mobjs[idx].angle;
    doom.level.mobjs[idx].angle = angle.wrapping_sub(FATSPREAD);
    let target = match doom.level.mobjs[idx].target {
        Some(t) => t,
        None => return,
    };
    crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Fatshot);
    let mo = match crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Fatshot) {
        Some(m) => m,
        None => return,
    };
    let angle = doom.level.mobjs[mo].angle;
    doom.level.mobjs[mo].angle = angle.wrapping_sub(FATSPREAD * 2);
    let angle = doom.level.mobjs[mo].angle;
    let speed = info_of(doom, mo).speed;
    doom.level.mobjs[mo].momx = fixed_mul(speed, fine_cosine(angle));
    doom.level.mobjs[mo].momy = fixed_mul(speed, fine_sine(angle));
}

pub fn a_fat_attack3(doom: &mut Doom, idx: usize) {
    face_target(doom, idx);
    let target = match doom.level.mobjs[idx].target {
        Some(t) => t,
        None => return,
    };
    let mo = match crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Fatshot) {
        Some(m) => m,
        None => return,
    };
    let angle = doom.level.mobjs[mo].angle;
    doom.level.mobjs[mo].angle = angle.wrapping_sub(FATSPREAD / 2);
    let angle = doom.level.mobjs[mo].angle;
    let speed = info_of(doom, mo).speed;
    doom.level.mobjs[mo].momx = fixed_mul(speed, fine_cosine(angle));
    doom.level.mobjs[mo].momy = fixed_mul(speed, fine_sine(angle));
    let mo = match crate::p_mobj::spawn_missile(doom, idx, target, MobjType::Fatshot) {
        Some(m) => m,
        None => return,
    };
    let angle = doom.level.mobjs[mo].angle;
    doom.level.mobjs[mo].angle = angle.wrapping_add(FATSPREAD / 2);
    let angle = doom.level.mobjs[mo].angle;
    let speed = info_of(doom, mo).speed;
    doom.level.mobjs[mo].momx = fixed_mul(speed, fine_cosine(angle));
    doom.level.mobjs[mo].momy = fixed_mul(speed, fine_sine(angle));
}

pub fn a_skull_attack(doom: &mut Doom, idx: usize) {
    let target = match doom.level.mobjs[idx].target {
        Some(t) => t,
        None => return,
    };
    doom.level.mobjs[idx].flags |= crate::p_mobj::MF_SKULLFLY;
    if info_of(doom, idx).attacksound != 0 {
        doom.s_start_sound(Some(idx), SfxId::from_raw(info_of(doom, idx).attacksound));
    }
    face_target(doom, idx);
    let an = doom.level.mobjs[idx].angle;
    doom.level.mobjs[idx].momx = fixed_mul(SKULLSPEED, fine_cosine(an));
    doom.level.mobjs[idx].momy = fixed_mul(SKULLSPEED, fine_sine(an));
    let (ax, ay, az) = (
        doom.level.mobjs[idx].x,
        doom.level.mobjs[idx].y,
        doom.level.mobjs[idx].z,
    );
    let (dx, dy, dz, dh) = (
        doom.level.mobjs[target].x,
        doom.level.mobjs[target].y,
        doom.level.mobjs[target].z,
        doom.level.mobjs[target].height,
    );
    let mut dist = crate::p_maputl::aprox_distance(dx - ax, dy - ay);
    dist = dist / SKULLSPEED;
    if dist < 1 {
        dist = 1;
    }
    doom.level.mobjs[idx].momz = (dz + (dh >> 1) - az) / dist;
}

// A_PainShootSkull: spawn a lost soul and launch it at the
// target. No more than 20 skulls on the level.
fn pain_shoot_skull(doom: &mut Doom, actor: usize, angle: Angle) {
    let mut count = 0;
    let mut i = 0;
    while i < doom.level.mobjs.len() {
        if !doom.level.mobjs[i].removed && doom.level.mobjs[i].mobj_type == MobjType::Skull {
            count = count + 1;
        }
        i = i + 1;
    }
    // If there are already 20 skulls on the level, don't spit
    // another one.
    if count > 20 {
        return;
    }
    let an = angle;
    let (ax, ay, az) = (
        doom.level.mobjs[actor].x,
        doom.level.mobjs[actor].y,
        doom.level.mobjs[actor].z,
    );
    let prestep = 4 * FRACUNIT
        + 3 * (info_of(doom, actor).radius + info_of_type(MobjType::Skull).radius) / 2;
    let x = ax + fixed_mul(prestep, fine_cosine(an));
    let y = ay + fixed_mul(prestep, fine_sine(an));
    let z = az + 8 * FRACUNIT;
    let newmobj = crate::p_mobj::spawn_mobj(doom, x, y, z, MobjType::Skull);
    // Check for movements.
    if !crate::p_map::try_move(doom, newmobj, x, y) {
        // Kill it immediately.
        crate::p_inter::damage_mobj(doom, newmobj, Some(actor), Some(actor), 10000);
        return;
    }
    doom.level.mobjs[newmobj].target = doom.level.mobjs[actor].target;
    a_skull_attack(doom, newmobj);
}

pub fn a_pain_attack(doom: &mut Doom, idx: usize) {
    if doom.level.mobjs[idx].target.is_none() {
        return;
    }
    face_target(doom, idx);
    let angle = doom.level.mobjs[idx].angle;
    pain_shoot_skull(doom, idx, angle);
}

pub fn a_pain_die(doom: &mut Doom, idx: usize) {
    a_fall(doom, idx);
    let angle = doom.level.mobjs[idx].angle;
    pain_shoot_skull(doom, idx, angle.wrapping_add(ANG90));
    pain_shoot_skull(doom, idx, angle.wrapping_add(ANG180));
    pain_shoot_skull(doom, idx, angle.wrapping_add(ANG270));
}

pub fn a_keen_die(doom: &mut Doom, idx: usize) {
    a_fall(doom, idx);
    // Scan the remaining thinkers to see if all Keens are dead.
    if other_live_same_type(doom, idx) {
        return; // other Keen not dead
    }
    crate::p_spec::do_door(doom, 666, crate::p_spec::DoorType::Open);
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::ANG45;
    use crate::p_mapdata::{Level, Sector, Subsector};
    use crate::p_mobj::{Mobj, MF_SHOOTABLE, MF_SOLID};
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // A minimal open level: one sector, one subsector, a 1x1
    // empty blockmap. Enough for the direction / sight logic,
    // which only needs open space.
    fn open_level() -> Level {
        let mut level = Level::new();
        level.sectors.push(Sector {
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
        level.subsectors.push(Subsector {
            sector: 0,
            firstseg: 0,
            numsegs: 0,
        });
        level.blockmap.orgx = 0;
        level.blockmap.orgy = 0;
        level.blockmap.width = 1;
        level.blockmap.height = 1;
        level.blockmap.lines = vec![Vec::new()];
        level.blockmap.links = vec![Vec::new()];
        level
    }

    fn add_mobj(level: &mut Level, mtype: MobjType, x: Fixed, y: Fixed) -> usize {
        let mut m = Mobj::new();
        m.mobj_type = mtype;
        m.x = x;
        m.y = y;
        m.z = 0;
        m.health = info_of_type(mtype).spawnhealth;
        m.radius = info_of_type(mtype).radius;
        m.height = info_of_type(mtype).height;
        m.flags = info_of_type(mtype).flags;
        m.subsector = 0;
        level.mobjs.push(m);
        level.mobjs.len() - 1
    }

    #[test]
    fn point_to_angle2_octants() {
        // East / north / west / south, plus the diagonal.
        // The -1s are verbatim from R_PointToAngle in r_main.c:
        // octant 1 returns ANG90-1-tantoangle[...], octant 3
        // ANG180-1-tantoangle[...], so due north is ANG90-1
        // (not ANG90) and due west is ANG180-1 (not ANG180),
        // since tantoangle[0] is 0. The NE diagonal is octant 1
        // with tantoangle[2048] = ANG45, so ANG90-1-ANG45
        // = ANG45-1. East and south have no -1 (octants 0, 7).
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, FRACUNIT, 0), 0);
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, 0, FRACUNIT), ANG90 - 1);
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, -FRACUNIT, 0), ANG180 - 1);
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, 0, -FRACUNIT), ANG270);
        assert_eq!(crate::r_bsp::point_to_angle2(0, 0, FRACUNIT, FRACUNIT), ANG45 - 1);
        // Same point: angle 0.
        assert_eq!(crate::r_bsp::point_to_angle2(5, 5, 5, 5), 0);
    }

    #[test]
    fn fall_clears_solid() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let idx = add_mobj(&mut doom.level, MobjType::Troop, 0, 0);
        doom.level.mobjs[idx].flags |= MF_SOLID;
        a_fall(&mut doom, idx);
        assert_eq!(
            doom.level.mobjs[idx].flags & MF_SOLID,
            0,
            "a_fall must clear MF_SOLID"
        );
    }

    #[test]
    fn move_with_no_direction_fails() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let idx = add_mobj(&mut doom.level, MobjType::Troop, 0, 0);
        doom.level.mobjs[idx].movedir = DI_NODIR;
        assert!(!p_move(&mut doom, idx));
    }

    #[test]
    fn melee_range_without_target_is_false() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let idx = add_mobj(&mut doom.level, MobjType::Troop, 0, 0);
        assert!(!check_melee_range(&mut doom, idx));
        assert!(!check_missile_range(&mut doom, idx));
    }

    #[test]
    fn face_target_with_no_target_is_a_noop() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let idx = add_mobj(&mut doom.level, MobjType::Troop, 0, 0);
        doom.level.mobjs[idx].angle = 12345;
        a_face_target(&mut doom, idx);
        assert_eq!(doom.level.mobjs[idx].angle, 12345);
    }

    #[test]
    fn new_chase_dir_picks_valid_direction() {
        // Monster west of its target: the direct route is east.
        // Needs p_map::try_move (parallel module).
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let target = add_mobj(&mut doom.level, MobjType::Player, 64 * FRACUNIT, 0);
        doom.level.mobjs[target].flags |= MF_SHOOTABLE;
        let idx = add_mobj(&mut doom.level, MobjType::Troop, 0, 0);
        doom.level.mobjs[idx].target = Some(target);
        doom.level.mobjs[idx].movedir = DI_NODIR;
        new_chase_dir(&mut doom, idx);
        assert_eq!(
            doom.level.mobjs[idx].movedir, DI_EAST,
            "chase dir must be east towards the target"
        );
    }

    #[test]
    fn look_wakes_monster_when_player_visible() {
        // Needs p_sight::check_sight, p_mobj::set_mobj_state
        // and the GamePlayer mo/health fields (parallel
        // modules).
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        // NOTE: the player must be out of melee range and the
        // monster's movecount non-zero, or the see state's
        // own action (A_Chase, run immediately by
        // set_mobj_state) leaves the see state again at once:
        // in melee range it switches to the melee state, and
        // with movecount 0 the missile check is a random
        // P_Random roll. At 200 FRACUNIT with movecount 5 the
        // monster stays in its see state, which is what this
        // test asserts. (A_Look itself sets the seestate, per
        // upstream; the chase action is what moves it on.)
        let player = add_mobj(&mut doom.level, MobjType::Player, 200 * FRACUNIT, 0);
        doom.level.mobjs[player].flags |= MF_SHOOTABLE;
        doom.game.player_in_game[0] = true;
        doom.game.players[0].mo = Some(player);
        doom.game.players[0].health = 100;
        let idx = add_mobj(&mut doom.level, MobjType::Troop, 0, 0);
        doom.level.mobjs[idx].angle = 0; // facing the player
        doom.level.mobjs[idx].movecount = 5;
        a_look(&mut doom, idx);
        assert_eq!(
            doom.level.mobjs[idx].target,
            Some(player),
            "a_look must target the visible player"
        );
        // StateNum has no Debug (guest rule: no derives), so
        // compare with == instead of assert_eq!.
        assert!(
            doom.level.mobjs[idx].state == info_of_type(MobjType::Troop).seestate,
            "a_look must switch the monster to its see state"
        );
    }

    #[test]
    fn noise_alert_floods_home_sector() {
        // Needs p_maputl::line_opening (parallel module) only
        // via the recursive flood; with no lines the flood
        // just marks the emitter's sector.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level = open_level();
        let player = add_mobj(&mut doom.level, MobjType::Player, 0, 0);
        let emitter = add_mobj(&mut doom.level, MobjType::Troop, 0, 0);
        noise_alert(&mut doom, player, emitter);
        assert_eq!(doom.level.sectors[0].soundtarget, Some(player));
        assert_eq!(doom.level.sectors[0].soundtraversed, 1);
    }
}
