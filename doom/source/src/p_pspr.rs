// Weapon sprites + the weapon A_* actions (p_pspr.c).
//
// Original Rust reimplementation of the Chocolate DOOM
// behaviour; no C pasted. Sound calls are Phase 5 and are
// wired in (see the s_start_sound call sites).
//
// Guest rules: indices, never borrowed references; while
// loops, no closures / function pointers. Psprite actions
// are dispatched through `p_mobj::run_action` on the
// player's mobj â€” the guest equivalent of the C code's
// direct `state->action.acp2(player, psp)` call, since the
// guest has no function-pointer action field. That is also
// why `a_bfg_spray` takes the exploding BFG mobj as `idx`
// (its C signature is `A_BFGSpray(mobj_t *mo)`, and the
// state carrying that action belongs to the BFG ball, not
// to the player): it aims from `mobjs[idx].target`, the
// originator, exactly like the C code.
//
// `P_CalcSwing` is reproduced below (calc_swing): the
// gun-swing offsets from the player's bob, at the
// FINEANGLES/70 rate. Note this is NOT the weapon bob in
// A_WeaponReady â€” that uses 128*leveltime with
// finecosine / finesine directly, exactly as the C
// A_WeaponReady does (the Phase 4 D2 note conflated the
// two, and the old a_weapon_ready also passed the fine
// angle to the full-angle fine_sine / fine_cosine
// helpers, so it always read table index 0 and the bob
// was constant â€” fixed with the tables indexed directly
// below). Vanilla never calls P_CalcSwing anywhere in
// the reference tree (swingx / swingy appear only in the
// p_maputl.c intercepts-overrun table), so the values
// are computed in player_think for completeness and are
// not read by the sim or the renderer; the weapon sprite
// position comes from the psprite sx/sy that
// A_WeaponReady sets.

use crate::d_iwad::GameMode;
use crate::doom::Doom;
use crate::fixed::{fixed_mul, FRACUNIT};
use crate::g_game::{PlayerState, BT_ATTACK};
use crate::info::{
    AmmoType, MobjAction, MobjType, PowerType, StateNum, WeaponType, NUMAMMO, NUMPSPRITES,
    STATES, WEAPONINFO,
};
use crate::p_enemy::noise_alert;
use crate::p_inter::damage_mobj;
use crate::p_map::{aim_line_attack, line_attack};
use crate::p_mobj::{run_action, set_mobj_state, spawn_mobj, spawn_player_missile, MF_JUSTATTACKED};
use crate::sounds::SfxId;
use crate::tables::{ANG90, ANG180, FINEANGLES, FINECOSINE, FINEMASK, FINESINE};

pub const PS_WEAPON: usize = 0;
pub const PS_FLASH: usize = 1;

pub const FF_FULLBRIGHT: i32 = 0x8000;
pub const FF_FRAMEMASK: i32 = 0x7fff;

// p_pspr.c constants.
const LOWERSPEED: i32 = FRACUNIT * 6;
const RAISESPEED: i32 = FRACUNIT * 6;
const WEAPONBOTTOM: i32 = 128 * FRACUNIT;
const WEAPONTOP: i32 = 32 * FRACUNIT;

// p_local.h ranges.
const MELEERANGE: i32 = 64 * FRACUNIT;
const MISSILERANGE: i32 = 32 * 64 * FRACUNIT;
// deh_misc.h: DEH_DEFAULT_BFG_CELLS_PER_SHOT.
const BFG_CELLS_PER_SHOT: i32 = 40;

pub struct Psprite {
    pub state: StateNum,
    pub tics: i32,
    pub sx: i32,
    pub sy: i32,
}

impl Clone for Psprite {
    fn clone(&self) -> Psprite {
        *self
    }
}

impl Copy for Psprite {}

impl Psprite {
    pub fn new() -> Psprite {
        Psprite {
            state: StateNum::NULL,
            tics: 0,
            sx: 0,
            sy: 0,
        }
    }
}

// The player owning a mobj (`mobj->player` in the C code).
// Returns None for a mobj with no player (or a bad index).
fn player_of(doom: &Doom, idx: usize) -> Option<usize> {
    if idx < doom.level.mobjs.len() {
        doom.level.mobjs[idx].player
    } else {
        None
    }
}


// P_CalcSwing (p_pspr.c): the gun-swing offsets from
// the player's bob.
//   swing = player->bob;
//   angle = (FINEANGLES/70*leveltime)&FINEMASK;
//   swingx = FixedMul(swing, finesine[angle]);
//   angle = (FINEANGLES/70*leveltime+FINEANGLES/2)&FINEMASK;
//   swingy = -FixedMul(swingx, finesine[angle]);
// FINEANGLES/70 is 117 (integer division) and
// FINEANGLES/2 is 4096, so the angles are
// (117*leveltime)&8191 and (117*leveltime+4096)&8191.
// Stored on the player (the C globals swingx / swingy).
// Pure function of bob and leveltime; called from
// player_think after P_CalcHeight.
pub fn calc_swing(doom: &mut Doom, player_idx: usize) {
    let swing = doom.game.players[player_idx].bob;
    let leveltime = doom.level.leveltime;
    let rate = (FINEANGLES / 70) as i32;
    let angle = ((rate.wrapping_mul(leveltime)) & (FINEMASK as i32)) as usize;
    let swingx = fixed_mul(swing, FINESINE[angle]);
    let angle2 = ((rate
        .wrapping_mul(leveltime)
        .wrapping_add((FINEANGLES / 2) as i32))
        & (FINEMASK as i32)) as usize;
    let swingy = fixed_mul(swingx, FINESINE[angle2]).wrapping_neg();
    doom.game.players[player_idx].swingx = swingx;
    doom.game.players[player_idx].swingy = swingy;
}

// P_BringUpWeapon: start bringing the pending weapon up
// from the bottom of the screen.
fn bring_up_weapon(doom: &mut Doom, player_idx: usize) {
    let mut pending = doom.game.players[player_idx].pendingweapon;
    if pending == WeaponType::NOCHANGE {
        pending = doom.game.players[player_idx].readyweapon;
    }
    // Unreachable in the vanilla flow (A_Lower only runs
    // with a pending weapon, and setup sets one), but
    // weaponinfo has no wp_nochange entry: guard instead
    // of indexing WEAPONINFO out of bounds.
    if pending == WeaponType::NOCHANGE {
        return;
    }
    // The chainsaw revs as it comes up (p_pspr.c).
    if pending == WeaponType::CHAINSAW {
        let mo = doom.game.players[player_idx].mo;
        doom.s_start_sound(mo, SfxId::SAWUP);
    }
    let newstate = WEAPONINFO[pending as usize].upstate;
    doom.game.players[player_idx].pendingweapon = WeaponType::NOCHANGE;
    doom.game.players[player_idx].psprites[PS_WEAPON].sy = WEAPONBOTTOM;
    set_psprite(doom, player_idx, PS_WEAPON, newstate);
}

// P_CheckAmmo: true when there is enough ammo to shoot;
// otherwise picks the next weapon to use (the C
// preference order) and lowers the current weapon.
fn check_ammo(doom: &mut Doom, player_idx: usize) -> bool {
    let ready = doom.game.players[player_idx].readyweapon;
    let ammo_type = WEAPONINFO[ready as usize].ammo;
    let count: i32 = if ready == WeaponType::BFG {
        BFG_CELLS_PER_SHOT
    } else if ready == WeaponType::SUPERSHOTGUN {
        2
    } else {
        1
    };
    if ammo_type == AmmoType::NOAMMO {
        return true;
    }
    if doom.game.players[player_idx].ammo[ammo_type as usize] >= count {
        return true;
    }
    // Out of ammo, pick a weapon to change to.
    let mut pending = WeaponType::NOCHANGE;
    while pending == WeaponType::NOCHANGE {
        let weaponowned = doom.game.players[player_idx].weaponowned;
        let ammo = doom.game.players[player_idx].ammo;
        let shareware = doom.identity.mode == GameMode::SHAREWARE;
        let commercial = doom.identity.mode == GameMode::COMMERCIAL;
        if weaponowned[WeaponType::PLASMA as usize]
            && ammo[AmmoType::CELL as usize] != 0
            && !shareware
        {
            pending = WeaponType::PLASMA;
        } else if weaponowned[WeaponType::SUPERSHOTGUN as usize]
            && ammo[AmmoType::SHELL as usize] > 2
            && commercial
        {
            pending = WeaponType::SUPERSHOTGUN;
        } else if weaponowned[WeaponType::CHAINGUN as usize]
            && ammo[AmmoType::CLIP as usize] != 0
        {
            pending = WeaponType::CHAINGUN;
        } else if weaponowned[WeaponType::SHOTGUN as usize]
            && ammo[AmmoType::SHELL as usize] != 0
        {
            pending = WeaponType::SHOTGUN;
        } else if ammo[AmmoType::CLIP as usize] != 0 {
            pending = WeaponType::PISTOL;
        } else if weaponowned[WeaponType::CHAINSAW as usize] {
            pending = WeaponType::CHAINSAW;
        } else if weaponowned[WeaponType::MISSILE as usize]
            && ammo[AmmoType::MISSILE as usize] != 0
        {
            pending = WeaponType::MISSILE;
        } else if weaponowned[WeaponType::BFG as usize]
            && ammo[AmmoType::CELL as usize] > 40
            && !shareware
        {
            pending = WeaponType::BFG;
        } else {
            pending = WeaponType::FIST;
        }
    }
    doom.game.players[player_idx].pendingweapon = pending;
    let downstate = WEAPONINFO[ready as usize].downstate;
    set_psprite(doom, player_idx, PS_WEAPON, downstate);
    false
}

// P_FireWeapon.
fn fire_weapon(doom: &mut Doom, player_idx: usize) {
    if !check_ammo(doom, player_idx) {
        return;
    }
    let mo = match doom.game.players[player_idx].mo {
        Some(m) => m,
        None => return,
    };
    let ready = doom.game.players[player_idx].readyweapon;
    set_mobj_state(doom, mo, StateNum::PLAYATK1);
    let newstate = WEAPONINFO[ready as usize].atkstate;
    set_psprite(doom, player_idx, PS_WEAPON, newstate);
    noise_alert(doom, mo, mo);
}

// DecreaseAmmo (p_pspr.c): the vanilla overflow quirk is
// reproduced â€” an ammo type >= NUMAMMO decrements
// maxammo instead (only reachable via a dehacked weapon,
// since every built-in weapon's ammo type is < NUMAMMO
// when this is called).
fn decrease_ammo(doom: &mut Doom, player_idx: usize, amount: i32) {
    let ready = doom.game.players[player_idx].readyweapon;
    let ammonum = WEAPONINFO[ready as usize].ammo as usize;
    if ammonum < NUMAMMO {
        doom.game.players[player_idx].ammo[ammonum] -= amount;
    } else {
        doom.game.players[player_idx].maxammo[ammonum - NUMAMMO] -= amount;
    }
}

// P_BulletSlope: aim at the target, or try either side of
// it, so a near miss is at approximately the target's
// height. Returns the slope (the C code keeps it in the
// `bulletslope` static).
fn bullet_slope(doom: &mut Doom, idx: usize) -> i32 {
    let mut an = doom.level.mobjs[idx].angle;
    let mut slope = aim_line_attack(doom, idx, an, 16 * 64 * FRACUNIT);
    if doom.level.linetarget.is_none() {
        an = an.wrapping_add(1u32 << 26);
        slope = aim_line_attack(doom, idx, an, 16 * 64 * FRACUNIT);
        if doom.level.linetarget.is_none() {
            an = an.wrapping_sub(2u32 << 26);
            slope = aim_line_attack(doom, idx, an, 16 * 64 * FRACUNIT);
        }
    }
    slope
}

// P_GunShot.
fn gun_shot(doom: &mut Doom, idx: usize, accurate: bool, slope: i32) {
    let damage = 5 * ((doom.random.next_p() % 3 + 1) as i32);
    let mut angle = doom.level.mobjs[idx].angle;
    if !accurate {
        let r1 = doom.random.next_p() as i32;
        let r2 = doom.random.next_p() as i32;
        angle = angle.wrapping_add(((r1 - r2) << 18) as u32);
    }
    line_attack(doom, idx, angle, MISSILERANGE, slope, damage);
}

// P_SetupPsprites: called at start of level for each player.
pub fn setup_psprites(doom: &mut Doom, player_idx: usize) {
    let mut i: usize = 0;
    while i < NUMPSPRITES {
        doom.game.players[player_idx].psprites[i].state = StateNum::NULL;
        i = i + 1;
    }
    let ready = doom.game.players[player_idx].readyweapon;
    doom.game.players[player_idx].pendingweapon = ready;
    bring_up_weapon(doom, player_idx);
}

// P_MovePsprites: called every tic by the player thinking
// routine.
pub fn move_psprites(doom: &mut Doom, player_idx: usize) {
    let mut i: usize = 0;
    while i < NUMPSPRITES {
        let state = doom.game.players[player_idx].psprites[i].state;
        if !(state == StateNum::NULL) {
            // A -1 tic count never changes.
            if doom.game.players[player_idx].psprites[i].tics != -1 {
                let tics = doom.game.players[player_idx].psprites[i].tics - 1;
                doom.game.players[player_idx].psprites[i].tics = tics;
                if tics == 0 {
                    let next = STATES[state as usize].next;
                    set_psprite(doom, player_idx, i, next);
                }
            }
        }
        i = i + 1;
    }
    let sx = doom.game.players[player_idx].psprites[PS_WEAPON].sx;
    let sy = doom.game.players[player_idx].psprites[PS_WEAPON].sy;
    doom.game.players[player_idx].psprites[PS_FLASH].sx = sx;
    doom.game.players[player_idx].psprites[PS_FLASH].sy = sy;
}

// P_DropWeapon: the player died, so put the weapon away.
// (The C code only lowers the current weapon; it does not
// pick a pending weapon â€” the lower state handles the
// dead-player case in A_Lower.)
pub fn drop_weapon(doom: &mut Doom, player_idx: usize) {
    let ready = doom.game.players[player_idx].readyweapon;
    let downstate = WEAPONINFO[ready as usize].downstate;
    set_psprite(doom, player_idx, PS_WEAPON, downstate);
}

// P_SetPsprite.
pub fn set_psprite(doom: &mut Doom, player_idx: usize, position: usize, state: StateNum) {
    if position >= NUMPSPRITES {
        return;
    }
    let mut stnum = state;
    loop {
        if stnum == StateNum::NULL {
            // Object removed itself.
            doom.game.players[player_idx].psprites[position].state = StateNum::NULL;
            break;
        }
        let st = STATES[stnum as usize];
        doom.game.players[player_idx].psprites[position].state = stnum;
        doom.game.players[player_idx].psprites[position].tics = st.tics;
        if st.misc1 != 0 {
            // Coordinate set.
            doom.game.players[player_idx].psprites[position].sx = st.misc1 * FRACUNIT;
            doom.game.players[player_idx].psprites[position].sy = st.misc2 * FRACUNIT;
        }
        // Call the action routine, via the mobj action
        // dispatch on the player's mobj (see the file
        // header). If the action cleared the psprite,
        // stop.
        if !(st.action == MobjAction::NONE) {
            let mo = doom.game.players[player_idx].mo;
            if let Some(mo_idx) = mo {
                run_action(doom, mo_idx, st.action);
            }
            if doom.game.players[player_idx].psprites[position].state == StateNum::NULL {
                break;
            }
        }
        let cur = doom.game.players[player_idx].psprites[position].state;
        if cur == StateNum::NULL {
            break;
        }
        stnum = STATES[cur as usize].next;
        if doom.game.players[player_idx].psprites[position].tics != 0 {
            break;
        }
    }
}

// A_WeaponReady: the player can fire the weapon or change
// to another weapon at this time.
pub fn a_weapon_ready(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    // Get out of attack state.
    let mo_state = doom.level.mobjs[idx].state;
    if mo_state == StateNum::PLAYATK1 || mo_state == StateNum::PLAYATK2 {
        set_mobj_state(doom, idx, StateNum::PLAY);
    }
    // The chainsaw idles with a revving sound (p_pspr.c:
    // A_WeaponReady, readyweapon chainsaw in state S_SAW).
    if doom.game.players[player_idx].readyweapon == WeaponType::CHAINSAW
        && doom.game.players[player_idx].psprites[PS_WEAPON].state == StateNum::SAW
    {
        doom.s_start_sound(Some(idx), SfxId::SAWIDL);
    }
    // Check for change: if the player is dead, put the
    // weapon away.
    let pending = doom.game.players[player_idx].pendingweapon;
    let health = doom.game.players[player_idx].health;
    if pending != WeaponType::NOCHANGE || health == 0 {
        let ready = doom.game.players[player_idx].readyweapon;
        let downstate = WEAPONINFO[ready as usize].downstate;
        set_psprite(doom, player_idx, PS_WEAPON, downstate);
        return;
    }
    // Check for fire: the missile launcher and BFG do not
    // auto fire.
    let buttons = doom.game.players[player_idx].cmd.buttons;
    if buttons & BT_ATTACK != 0 {
        let attackdown = doom.game.players[player_idx].attackdown;
        let ready = doom.game.players[player_idx].readyweapon;
        if !attackdown || (ready != WeaponType::MISSILE && ready != WeaponType::BFG) {
            doom.game.players[player_idx].attackdown = true;
            fire_weapon(doom, player_idx);
            return;
        }
    } else {
        doom.game.players[player_idx].attackdown = false;
    }
    // Bob the weapon based on movement speed.
    // (C: angle = (128*leveltime)&FINEMASK;
    // psp->sx = FRACUNIT + FixedMul(bob, finecosine[angle]);
    // angle &= FINEANGLES/2-1;
    // psp->sy = WEAPONTOP + FixedMul(bob, finesine[angle]).)
    // The tables are indexed directly with the fine angle,
    // as calc_height and p_map do: the fine_sine /
    // fine_cosine helpers take a FULL angle and shift it
    // right by 19, so the old code â€” which passed the fine
    // angle to the helpers â€” always read index 0 and the
    // bob was constant (sx = FRACUNIT + bob, sy ~ WEAPONTOP)
    // instead of swinging. That was the D2 weapon-box
    // mismatch, not the P_CalcSwing rate.
    let bob = doom.game.players[player_idx].bob;
    let leveltime = doom.level.leveltime;
    let angle = ((128i32.wrapping_mul(leveltime)) & (FINEMASK as i32)) as usize;
    let sx = FRACUNIT + fixed_mul(bob, FINECOSINE[angle]);
    let angle2 = angle & ((FINEANGLES / 2 - 1) as usize);
    let sy = WEAPONTOP + fixed_mul(bob, FINESINE[angle2]);
    doom.game.players[player_idx].psprites[PS_WEAPON].sx = sx;
    doom.game.players[player_idx].psprites[PS_WEAPON].sy = sy;
}

// A_ReFire: the player can re-fire the weapon without
// lowering it entirely.
pub fn a_re_fire(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    let buttons = doom.game.players[player_idx].cmd.buttons;
    let pending = doom.game.players[player_idx].pendingweapon;
    let health = doom.game.players[player_idx].health;
    if buttons & BT_ATTACK != 0 && pending == WeaponType::NOCHANGE && health != 0 {
        doom.game.players[player_idx].refire += 1;
        fire_weapon(doom, player_idx);
    } else {
        doom.game.players[player_idx].refire = 0;
        let _ = check_ammo(doom, player_idx);
    }
}

// A_CheckReload.
pub fn a_check_reload(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    let _ = check_ammo(doom, player_idx);
}

// A_Lower: lowers the current weapon, and changes weapon
// at the bottom.
pub fn a_lower(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    let sy = doom.game.players[player_idx].psprites[PS_WEAPON].sy + LOWERSPEED;
    doom.game.players[player_idx].psprites[PS_WEAPON].sy = sy;
    // Is already down.
    if sy < WEAPONBOTTOM {
        return;
    }
    // Player is dead.
    if doom.game.players[player_idx].state == PlayerState::DEAD {
        doom.game.players[player_idx].psprites[PS_WEAPON].sy = WEAPONBOTTOM;
        // Don't bring the weapon back up.
        return;
    }
    // The old weapon has been lowered off the screen, so
    // change the weapon and start raising it.
    if doom.game.players[player_idx].health == 0 {
        // Player is dead, so keep the weapon off screen.
        set_psprite(doom, player_idx, PS_WEAPON, StateNum::NULL);
        return;
    }
    let pending = doom.game.players[player_idx].pendingweapon;
    doom.game.players[player_idx].readyweapon = pending;
    bring_up_weapon(doom, player_idx);
}

// A_Raise.
pub fn a_raise(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    let sy = doom.game.players[player_idx].psprites[PS_WEAPON].sy - RAISESPEED;
    doom.game.players[player_idx].psprites[PS_WEAPON].sy = sy;
    if sy > WEAPONTOP {
        return;
    }
    doom.game.players[player_idx].psprites[PS_WEAPON].sy = WEAPONTOP;
    // The weapon has been raised all the way, so change to
    // the ready state.
    let ready = doom.game.players[player_idx].readyweapon;
    let newstate = WEAPONINFO[ready as usize].readystate;
    set_psprite(doom, player_idx, PS_WEAPON, newstate);
}

// A_GunFlash.
pub fn a_gun_flash(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    set_mobj_state(doom, idx, StateNum::PLAYATK2);
    let ready = doom.game.players[player_idx].readyweapon;
    let flashstate = WEAPONINFO[ready as usize].flashstate;
    set_psprite(doom, player_idx, PS_FLASH, flashstate);
}

// A_Punch.
pub fn a_punch(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    let mut damage = ((doom.random.next_p() % 10 + 1) as i32) << 1;
    if doom.game.players[player_idx].powers[PowerType::STRENGTH as usize] != 0 {
        damage *= 10;
    }
    let mo_angle = doom.level.mobjs[idx].angle;
    let mo_x = doom.level.mobjs[idx].x;
    let mo_y = doom.level.mobjs[idx].y;
    let r1 = doom.random.next_p() as i32;
    let r2 = doom.random.next_p() as i32;
    let angle = mo_angle.wrapping_add(((r1 - r2) << 18) as u32);
    let slope = aim_line_attack(doom, idx, angle, MELEERANGE);
    line_attack(doom, idx, angle, MELEERANGE, slope, damage);
    // Turn to face the target.
    if let Some(target) = doom.level.linetarget {
        doom.s_start_sound(Some(idx), SfxId::PUNCH);
        let tx = doom.level.mobjs[target].x;
        let ty = doom.level.mobjs[target].y;
        doom.level.mobjs[idx].angle = crate::r_bsp::point_to_angle2(mo_x, mo_y, tx, ty);
    }
}

// A_Saw.
pub fn a_saw(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    let _ = player_idx;
    let damage = 2 * ((doom.random.next_p() % 10 + 1) as i32);
    let mo_angle = doom.level.mobjs[idx].angle;
    let mo_x = doom.level.mobjs[idx].x;
    let mo_y = doom.level.mobjs[idx].y;
    let r1 = doom.random.next_p() as i32;
    let r2 = doom.random.next_p() as i32;
    let angle = mo_angle.wrapping_add(((r1 - r2) << 18) as u32);
    // Use meleerange + 1 so the puff doesn't skip the flash.
    let slope = aim_line_attack(doom, idx, angle, MELEERANGE + 1);
    line_attack(doom, idx, angle, MELEERANGE + 1, slope, damage);
    let target = match doom.level.linetarget {
        Some(t) => t,
        None => {
            doom.s_start_sound(Some(idx), SfxId::SAWFUL);
            return;
        }
    };
    doom.s_start_sound(Some(idx), SfxId::SAWHIT);
    let tx = doom.level.mobjs[target].x;
    let ty = doom.level.mobjs[target].y;
    let target_angle = crate::r_bsp::point_to_angle2(mo_x, mo_y, tx, ty);
    let cur_angle = doom.level.mobjs[idx].angle;
    let diff = target_angle.wrapping_sub(cur_angle);
    if diff > ANG180 {
        if (diff as i32) < -((ANG90 / 20) as i32) {
            doom.level.mobjs[idx].angle = target_angle.wrapping_add(ANG90 / 21);
        } else {
            doom.level.mobjs[idx].angle = cur_angle.wrapping_sub(ANG90 / 20);
        }
    } else {
        if diff > ANG90 / 20 {
            doom.level.mobjs[idx].angle = target_angle.wrapping_sub(ANG90 / 21);
        } else {
            doom.level.mobjs[idx].angle = cur_angle.wrapping_add(ANG90 / 20);
        }
    }
    doom.level.mobjs[idx].flags |= MF_JUSTATTACKED;
}

// A_FireMissile.
pub fn a_fire_missile(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    decrease_ammo(doom, player_idx, 1);
    spawn_player_missile(doom, idx, MobjType::ROCKET);
}

// A_FireBFG.
pub fn a_fire_bfg(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    decrease_ammo(doom, player_idx, BFG_CELLS_PER_SHOT);
    spawn_player_missile(doom, idx, MobjType::BFG);
}

// A_FirePlasma.
pub fn a_fire_plasma(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    decrease_ammo(doom, player_idx, 1);
    let ready = doom.game.players[player_idx].readyweapon;
    let flash = WEAPONINFO[ready as usize].flashstate;
    let flashstate = StateNum::from_usize(flash as usize + (doom.random.next_p() & 1) as usize);
    set_psprite(doom, player_idx, PS_FLASH, flashstate);
    spawn_player_missile(doom, idx, MobjType::PLASMA);
}

// A_FirePistol.
pub fn a_fire_pistol(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    doom.s_start_sound(Some(idx), SfxId::PISTOL);
    set_mobj_state(doom, idx, StateNum::PLAYATK2);
    decrease_ammo(doom, player_idx, 1);
    let ready = doom.game.players[player_idx].readyweapon;
    let flashstate = WEAPONINFO[ready as usize].flashstate;
    set_psprite(doom, player_idx, PS_FLASH, flashstate);
    let slope = bullet_slope(doom, idx);
    let refire = doom.game.players[player_idx].refire;
    gun_shot(doom, idx, refire == 0, slope);
}

// A_FireShotgun.
pub fn a_fire_shotgun(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    doom.s_start_sound(Some(idx), SfxId::SHOTGN);
    set_mobj_state(doom, idx, StateNum::PLAYATK2);
    decrease_ammo(doom, player_idx, 1);
    let ready = doom.game.players[player_idx].readyweapon;
    let flashstate = WEAPONINFO[ready as usize].flashstate;
    set_psprite(doom, player_idx, PS_FLASH, flashstate);
    let slope = bullet_slope(doom, idx);
    let mut i: i32 = 0;
    while i < 7 {
        gun_shot(doom, idx, false, slope);
        i = i + 1;
    }
}

// A_FireShotgun2.
pub fn a_fire_shotgun2(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    doom.s_start_sound(Some(idx), SfxId::DSHTGN);
    set_mobj_state(doom, idx, StateNum::PLAYATK2);
    decrease_ammo(doom, player_idx, 2);
    let ready = doom.game.players[player_idx].readyweapon;
    let flashstate = WEAPONINFO[ready as usize].flashstate;
    set_psprite(doom, player_idx, PS_FLASH, flashstate);
    let slope = bullet_slope(doom, idx);
    let mut i: i32 = 0;
    while i < 20 {
        let damage = 5 * ((doom.random.next_p() % 3 + 1) as i32);
        let mo_angle = doom.level.mobjs[idx].angle;
        let r1 = doom.random.next_p() as i32;
        let r2 = doom.random.next_p() as i32;
        let angle = mo_angle.wrapping_add(((r1 - r2) << 19) as u32);
        let s1 = doom.random.next_p() as i32;
        let s2 = doom.random.next_p() as i32;
        let shot_slope = slope + ((s1 - s2) << 5);
        line_attack(doom, idx, angle, MISSILERANGE, shot_slope, damage);
        i = i + 1;
    }
}

// A_FireCGun.
pub fn a_fire_c_gun(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    doom.s_start_sound(Some(idx), SfxId::PISTOL);
    let ready = doom.game.players[player_idx].readyweapon;
    let ammo_type = WEAPONINFO[ready as usize].ammo;
    if (ammo_type as usize) < NUMAMMO
        && doom.game.players[player_idx].ammo[ammo_type as usize] == 0
    {
        return;
    }
    set_mobj_state(doom, idx, StateNum::PLAYATK2);
    decrease_ammo(doom, player_idx, 1);
    let psp_state = doom.game.players[player_idx].psprites[PS_WEAPON].state;
    let offset = (psp_state as usize).saturating_sub(StateNum::CHAIN1 as usize);
    let flashstate =
        StateNum::from_usize(WEAPONINFO[ready as usize].flashstate as usize + offset);
    set_psprite(doom, player_idx, PS_FLASH, flashstate);
    let slope = bullet_slope(doom, idx);
    let refire = doom.game.players[player_idx].refire;
    gun_shot(doom, idx, refire == 0, slope);
}

// A_Light0.
pub fn a_light0(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    doom.game.players[player_idx].extralight = 0;
}

// A_Light1.
pub fn a_light1(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    doom.game.players[player_idx].extralight = 1;
}

// A_Light2.
pub fn a_light2(doom: &mut Doom, idx: usize) {
    let player_idx = match player_of(doom, idx) {
        Some(p) => p,
        None => return,
    };
    doom.game.players[player_idx].extralight = 2;
}

// A_BFGSpray: spawn a BFG explosion on every monster in
// view. `idx` here is the exploding BFG mobj (see the file
// header), not the player's mobj: the fan angle comes from
// it, and the aim / damage originator is its `target`.
pub fn a_bfg_spray(doom: &mut Doom, idx: usize) {
    if idx >= doom.level.mobjs.len() {
        return;
    }
    let originator = match doom.level.mobjs[idx].target {
        Some(o) => o,
        None => return,
    };
    let base_angle = doom.level.mobjs[idx].angle;
    let mut i: i32 = 0;
    while i < 40 {
        let an = base_angle
            .wrapping_sub(ANG90 / 2)
            .wrapping_add((ANG90 / 40).wrapping_mul(i as u32));
        // mo->target is the originator (player) of the
        // missile.
        aim_line_attack(doom, originator, an, 16 * 64 * FRACUNIT);
        let target = match doom.level.linetarget {
            Some(t) => t,
            None => {
                i = i + 1;
                continue;
            }
        };
        let tx = doom.level.mobjs[target].x;
        let ty = doom.level.mobjs[target].y;
        let tz = doom.level.mobjs[target].z;
        let th = doom.level.mobjs[target].height;
        let _ = spawn_mobj(doom, tx, ty, tz + (th >> 2), MobjType::EXTRABFG);
        let mut damage: i32 = 0;
        let mut j: i32 = 0;
        while j < 15 {
            damage += ((doom.random.next_p() & 7) as i32) + 1;
            j = j + 1;
        }
        damage_mobj(doom, target, Some(originator), Some(originator), damage);
        i = i + 1;
    }
}

// A_BFGsound: sound only in the C code.
pub fn a_bfg_sound(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::BFG);
}

// A_OpenShotgun2: sound only in the C code.
pub fn a_open_shotgun2(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::DBOPN);
}

// A_LoadShotgun2: sound only in the C code.
pub fn a_load_shotgun2(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::DBLOAD);
}

// A_CloseShotgun2: sound, then re-fire.
pub fn a_close_shotgun2(doom: &mut Doom, idx: usize) {
    doom.s_start_sound(Some(idx), SfxId::DBCLS);
    a_re_fire(doom, idx);
}
