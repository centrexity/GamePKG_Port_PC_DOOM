// Player logic (p_user.c / d_player.h).
//
// The per-tic player update: movement from the ticcmd,
// viewheight/bob, weapon switching, power-up countdowns,
// damage/bonus flash decay, death, and sector specials.
// Sound calls are Phase 5: omitted.
//
// Indices, never borrowed references: the player is
// addressed by index into `doom.game.players`, its mobj
// by index into `doom.level.mobjs`. Every function
// returns early when the player has no mobj (the C code
// would dereference NULL there; the guest cannot abort
// the package on a bad level, so it no-ops instead).
//
// Deviations from the C code:
// - `onground` is a C file-global set by P_MovePlayer /
//   P_DeathThink and read by P_CalcHeight. The guest has
//   no statics, so P_CalcHeight recomputes it from
//   `mo.z <= mo.floorz` — the same value both call sites
//   store before calling it.
// - P_PlayerInSpecialSector's default arm calls I_Error
//   in C. The guest ignores unknown specials: by the time
//   a level runs, P_SpawnSpecials has cleared every
//   light/door special to 0 (only 4, 5, 7, 9, 11, 16 can
//   still be set), so the arm is unreachable on a real
//   level and must not abort the package.
// - Secret sectors (special 9) set no HUD message:
//   vanilla counts the secret and clears the special
//   only. (A "You found a secret area!" message was
//   added per the Phase 3 task and removed in Phase 6.)
// - P_DeathThink turns the view toward the killer with
//   R_PointToAngle2, the canonical renderer copy
//   (crate::r_bsp::point_to_angle) since Phase 4.
// - `attackdown` is owned by p_pspr (A_WeaponReady sets
//   it, exactly like the C code); P_PlayerThink never
//   touches it. The use-button edge (`usedown`) is here.

use crate::d_iwad::GameMode;
use crate::doom::Doom;
use crate::fixed::{fixed_mul, Fixed, FRACUNIT};
use crate::g_game::{GameAction, PlayerState, BT_CHANGE, BT_SPECIAL, BT_USE, BT_WEAPONSHIFT};
use crate::info::{PowerType, StateNum, WeaponType};
use crate::p_mobj::{MF_JUSTATTACKED, MF_NOCLIP, MF_SHADOW};
use crate::tables::{
    fine_cosine, fine_sine, Angle, ANG180, ANG90, FINEANGLES, FINEMASK,
    FINESINE,
};

// Viewheight (d_player.h): 41*FRACUNIT. G_DoReborn / level
// start use it.
pub const VIEWHEIGHT: Fixed = 41 * FRACUNIT;
pub const MAXHEALTH: i32 = 100;

// Player cheat flags (d_player.h cheat_t).
pub const CF_NOCLIP: i32 = 1;
pub const CF_GODMODE: i32 = 2;
pub const CF_NOMOMENTUM: i32 = 4;

// Index of the special effects (INVUL inverse) map.
const INVERSECOLORMAP: i32 = 32;

// 16 pixels of bob (p_user.c MAXBOB).
const MAXBOB: Fixed = 0x100000;

// Death-think turn step (p_user.c ANG5 = ANG90/18).
const ANG5: Angle = ANG90 / 18;

// Ticcmd weapon bits (d_event.h BT_WEAPONMASK = 8+16+32).
// g_game.rs carries BT_CHANGE / BT_WEAPONSHIFT but not the
// mask, and only the GamePlayer expansion may be edited
// there, so the mask lives here. This is also the only
// place vanilla applies it: upstream uses BT_WEAPONMASK
// exactly once, in P_PlayerThink (p_user.c:281); p_pspr
// works with pendingweapon/readyweapon, which this block
// sets. Verified in Phase 6 — no second use to reconcile.
const BT_WEAPONMASK: u8 = 8 + 16 + 32;


// The player's mobj index, or None when the player has no
// mobj / the index is out of range.
fn player_mobj(doom: &Doom, player_idx: usize) -> Option<usize> {
    let mo = doom.game.players[player_idx].mo?;
    if mo < doom.level.mobjs.len() {
        Some(mo)
    } else {
        None
    }
}

//
// P_Thrust
// Moves the given origin along a given angle.
//
pub fn thrust(doom: &mut Doom, player_idx: usize, angle: Angle, move_: Fixed) {
    let mo_idx = match player_mobj(doom, player_idx) {
        Some(m) => m,
        None => return,
    };
    // The C code shifts the angle to a fine index and then
    // indexes finecosine/finesine directly; fine_cosine /
    // fine_sine do that shift internally, so the raw angle
    // is passed here.
    doom.level.mobjs[mo_idx].momx += fixed_mul(move_, fine_cosine(angle));
    doom.level.mobjs[mo_idx].momy += fixed_mul(move_, fine_sine(angle));
}

//
// P_CalcHeight
// Calculate the walking / running height adjustment.
//
pub fn calc_height(doom: &mut Doom, player_idx: usize) {
    let mo_idx = match player_mobj(doom, player_idx) {
        Some(m) => m,
        None => return,
    };
    // Regular movement bobbing (needed for gun swing even
    // if not on ground).
    let momx = doom.level.mobjs[mo_idx].momx;
    let momy = doom.level.mobjs[mo_idx].momy;
    let mut bob = fixed_mul(momx, momx) + fixed_mul(momy, momy);
    bob >>= 2;
    if bob > MAXBOB {
        bob = MAXBOB;
    }
    doom.game.players[player_idx].bob = bob;

    // `onground` (see the file header): recomputed here.
    let mo_z = doom.level.mobjs[mo_idx].z;
    let mo_floorz = doom.level.mobjs[mo_idx].floorz;
    let onground = mo_z <= mo_floorz;

    if doom.game.players[player_idx].cheats & CF_NOMOMENTUM != 0 || !onground {
        // The C code sets viewz to mo.z + VIEWHEIGHT, clamps
        // it, then overwrites it with mo.z + viewheight; the
        // net effect is viewz = mo.z + viewheight, unclamped.
        let viewheight = doom.game.players[player_idx].viewheight;
        doom.game.players[player_idx].viewz = mo_z + viewheight;
        return;
    }

    let angle = (((FINEANGLES as i32 / 20).wrapping_mul(doom.level.leveltime)) & FINEMASK as i32) as usize;
    let swing = fixed_mul(bob / 2, FINESINE[angle]);

    // Move viewheight.
    if doom.game.players[player_idx].state == PlayerState::Live {
        let mut viewheight =
            doom.game.players[player_idx].viewheight + doom.game.players[player_idx].deltaviewheight;
        let mut delta = doom.game.players[player_idx].deltaviewheight;
        if viewheight > VIEWHEIGHT {
            viewheight = VIEWHEIGHT;
            delta = 0;
        }
        if viewheight < VIEWHEIGHT / 2 {
            viewheight = VIEWHEIGHT / 2;
            if delta <= 0 {
                delta = 1;
            }
        }
        if delta != 0 {
            delta += FRACUNIT / 4;
            if delta == 0 {
                delta = 1;
            }
        }
        doom.game.players[player_idx].viewheight = viewheight;
        doom.game.players[player_idx].deltaviewheight = delta;
    }
    let viewheight = doom.game.players[player_idx].viewheight;
    let ceilingz = doom.level.mobjs[mo_idx].ceilingz;
    let mut viewz = mo_z + viewheight + swing;
    if viewz > ceilingz - 4 * FRACUNIT {
        viewz = ceilingz - 4 * FRACUNIT;
    }
    doom.game.players[player_idx].viewz = viewz;
}

//
// P_MovePlayer
//
pub fn move_player(doom: &mut Doom, player_idx: usize) {
    let mo_idx = match player_mobj(doom, player_idx) {
        Some(m) => m,
        None => return,
    };
    let angleturn = doom.game.players[player_idx].cmd.angleturn;
    let forwardmove = doom.game.players[player_idx].cmd.forwardmove;
    let sidemove = doom.game.players[player_idx].cmd.sidemove;

    doom.level.mobjs[mo_idx].angle =
        doom.level.mobjs[mo_idx].angle.wrapping_add(((angleturn as i32) << 16) as u32);

    // Do not let the player control movement if not
    // onground.
    let onground = doom.level.mobjs[mo_idx].z <= doom.level.mobjs[mo_idx].floorz;

    if forwardmove != 0 && onground {
        let angle = doom.level.mobjs[mo_idx].angle;
        thrust(doom, player_idx, angle, (forwardmove as i32) * 2048);
    }
    if sidemove != 0 && onground {
        let angle = doom.level.mobjs[mo_idx].angle.wrapping_sub(ANG90);
        thrust(doom, player_idx, angle, (sidemove as i32) * 2048);
    }

    if (forwardmove != 0 || sidemove != 0) && doom.level.mobjs[mo_idx].state == StateNum::Play {
        // The return value (false when the state is S_NULL
        // and the mobj is removed) is ignored, like the C
        // code ignores it.
        crate::p_mobj::set_mobj_state(doom, mo_idx, StateNum::PlayRun1);
    }
}

//
// P_DeathThink
// Fall on your face when dying.
// Decrease POV height to floor height.
//
pub fn death_think(doom: &mut Doom, player_idx: usize) {
    let mo_idx = match player_mobj(doom, player_idx) {
        Some(m) => m,
        None => return,
    };
    crate::p_pspr::move_psprites(doom, player_idx);

    // Fall to the ground.
    if doom.game.players[player_idx].viewheight > 6 * FRACUNIT {
        doom.game.players[player_idx].viewheight -= FRACUNIT;
    }
    if doom.game.players[player_idx].viewheight < 6 * FRACUNIT {
        doom.game.players[player_idx].viewheight = 6 * FRACUNIT;
    }
    doom.game.players[player_idx].deltaviewheight = 0;
    calc_height(doom, player_idx);

    let attacker = doom.game.players[player_idx].attacker;
    let facing_killer = match attacker {
        Some(a) if a != mo_idx && a < doom.level.mobjs.len() => {
            let angle = crate::r_bsp::point_to_angle(
                doom.level.mobjs[mo_idx].x,
                doom.level.mobjs[mo_idx].y,
                doom.level.mobjs[a].x,
                doom.level.mobjs[a].y,
            );
            let delta = angle.wrapping_sub(doom.level.mobjs[mo_idx].angle);
            if delta < ANG5 || delta > 0u32.wrapping_sub(ANG5) {
                // Looking at killer, so fade damage flash down.
                doom.level.mobjs[mo_idx].angle = angle;
                if doom.game.players[player_idx].damagecount != 0 {
                    doom.game.players[player_idx].damagecount -= 1;
                }
            } else if delta < ANG180 {
                doom.level.mobjs[mo_idx].angle =
                    doom.level.mobjs[mo_idx].angle.wrapping_add(ANG5);
            } else {
                doom.level.mobjs[mo_idx].angle =
                    doom.level.mobjs[mo_idx].angle.wrapping_sub(ANG5);
            }
            true
        }
        _ => false,
    };
    if !facing_killer && doom.game.players[player_idx].damagecount != 0 {
        doom.game.players[player_idx].damagecount -= 1;
    }

    // In single player the parent's G_DoReborn queues a
    // level reload when the state is Reborn; this function
    // only sets up the state, per the C code.
    if doom.game.players[player_idx].cmd.buttons & BT_USE != 0 {
        doom.game.players[player_idx].state = PlayerState::Reborn;
    }
}

//
// P_PlayerInSpecialSector
// Called every tic frame that the player origin is in a
// special sector (p_spec.c).
//
pub fn player_in_special_sector(doom: &mut Doom, player_idx: usize) {
    let mo_idx = match player_mobj(doom, player_idx) {
        Some(m) => m,
        None => return,
    };
    let subsector = doom.level.mobjs[mo_idx].subsector;
    if subsector >= doom.level.subsectors.len() {
        return;
    }
    let sector_idx = doom.level.subsectors[subsector].sector;
    if sector_idx >= doom.level.sectors.len() {
        return;
    }
    // Falling, not all the way down yet?
    if doom.level.mobjs[mo_idx].z != doom.level.sectors[sector_idx].floorheight {
        return;
    }
    let special = doom.level.sectors[sector_idx].special;
    let leveltime = doom.level.leveltime;
    match special {
        5 => {
            // HELLSLIME DAMAGE
            if doom.game.players[player_idx].powers[PowerType::Ironfeet.as_usize()] == 0
                && leveltime & 0x1f == 0
            {
                crate::p_inter::damage_mobj(doom, mo_idx, None, None, 10);
            }
        }
        7 => {
            // NUKAGE DAMAGE
            if doom.game.players[player_idx].powers[PowerType::Ironfeet.as_usize()] == 0
                && leveltime & 0x1f == 0
            {
                crate::p_inter::damage_mobj(doom, mo_idx, None, None, 5);
            }
        }
        16 | 4 => {
            // SUPER HELLSLIME DAMAGE / STROBE HURT
            // P_Random is only rolled when ironfeet is on
            // (the C || short-circuits); keep that order so
            // the demo RNG stream stays identical.
            if doom.game.players[player_idx].powers[PowerType::Ironfeet.as_usize()] == 0
                || doom.random.next_p() < 5
            {
                if leveltime & 0x1f == 0 {
                    crate::p_inter::damage_mobj(doom, mo_idx, None, None, 20);
                }
            }
        }
        9 => {
            // SECRET SECTOR: count it and clear the
            // special so it fires once. Vanilla sets no
            // HUD message here (the "You found a secret
            // area!" text was a source-port addition);
            // the message was removed in Phase 6.
            doom.game.players[player_idx].secretcount += 1;
            doom.level.sectors[sector_idx].special = 0;
        }
        11 => {
            // EXIT SUPER DAMAGE! (for E1M8 finale)
            doom.game.players[player_idx].cheats &= !CF_GODMODE;
            if leveltime & 0x1f == 0 {
                crate::p_inter::damage_mobj(doom, mo_idx, None, None, 20);
            }
            if doom.game.players[player_idx].health <= 10 {
                doom.game.action = GameAction::Completed;
            }
        }
        // Unknown specials: ignored, see the file header.
        _ => (),
    }
}

//
// P_PlayerThink
//
pub fn player_think(doom: &mut Doom, player_idx: usize) {
    let mo_idx = match player_mobj(doom, player_idx) {
        Some(m) => m,
        None => return,
    };
    // fixme: do this in the cheat code
    if doom.game.players[player_idx].cheats & CF_NOCLIP != 0 {
        doom.level.mobjs[mo_idx].flags |= MF_NOCLIP;
    } else {
        doom.level.mobjs[mo_idx].flags &= !MF_NOCLIP;
    }

    // Chain saw run forward.
    if doom.level.mobjs[mo_idx].flags & MF_JUSTATTACKED != 0 {
        doom.game.players[player_idx].cmd.angleturn = 0;
        doom.game.players[player_idx].cmd.forwardmove = 100; // 0xc800 / 512
        doom.game.players[player_idx].cmd.sidemove = 0;
        doom.level.mobjs[mo_idx].flags &= !MF_JUSTATTACKED;
    }

    if doom.game.players[player_idx].state == PlayerState::Dead {
        death_think(doom, player_idx);
        return;
    }

    // Move around. Reactiontime is used to prevent movement
    // for a bit after a teleport.
    if doom.level.mobjs[mo_idx].reactiontime != 0 {
        doom.level.mobjs[mo_idx].reactiontime -= 1;
    } else {
        move_player(doom, player_idx);
    }

    calc_height(doom, player_idx);

    // Gun swing from the fresh bob (P_CalcSwing).
    crate::p_pspr::calc_swing(doom, player_idx);

    let subsector = doom.level.mobjs[mo_idx].subsector;
    if subsector < doom.level.subsectors.len() {
        let sector_idx = doom.level.subsectors[subsector].sector;
        if sector_idx < doom.level.sectors.len()
            && doom.level.sectors[sector_idx].special != 0
        {
            player_in_special_sector(doom, player_idx);
        }
    }

    // Check for weapon change.

    // A special event has no other buttons.
    if doom.game.players[player_idx].cmd.buttons & BT_SPECIAL != 0 {
        doom.game.players[player_idx].cmd.buttons = 0;
    }

    if doom.game.players[player_idx].cmd.buttons & BT_CHANGE != 0 {
        // The actual changing of the weapon is done when the
        // weapon psprite can do it (read: not in the middle
        // of an attack).
        let mut newweapon = WeaponType::from_usize(
            ((doom.game.players[player_idx].cmd.buttons & BT_WEAPONMASK) >> BT_WEAPONSHIFT)
                as usize,
        );
        if newweapon == WeaponType::Fist
            && doom.game.players[player_idx].weaponowned[WeaponType::Chainsaw.as_usize()]
            && !(doom.game.players[player_idx].readyweapon == WeaponType::Chainsaw
                && doom.game.players[player_idx].powers[PowerType::Strength.as_usize()] != 0)
        {
            newweapon = WeaponType::Chainsaw;
        }
        if doom.identity.mode == GameMode::Commercial
            && newweapon == WeaponType::Shotgun
            && doom.game.players[player_idx].weaponowned[WeaponType::SuperShotgun.as_usize()]
            && doom.game.players[player_idx].readyweapon != WeaponType::SuperShotgun
        {
            newweapon = WeaponType::SuperShotgun;
        }
        if doom.game.players[player_idx].weaponowned[newweapon.as_usize()]
            && newweapon != doom.game.players[player_idx].readyweapon
        {
            // Do not go to plasma or BFG in shareware, even
            // if cheated.
            if (newweapon != WeaponType::Plasma && newweapon != WeaponType::Bfg)
                || doom.identity.mode != GameMode::Shareware
            {
                doom.game.players[player_idx].pendingweapon = newweapon;
            }
        }
    }

    // Check for use.
    if doom.game.players[player_idx].cmd.buttons & BT_USE != 0 {
        if !doom.game.players[player_idx].usedown {
            crate::p_map::use_lines(doom, player_idx);
            doom.game.players[player_idx].usedown = true;
        }
    } else {
        doom.game.players[player_idx].usedown = false;
    }

    // Cycle psprites.
    crate::p_pspr::move_psprites(doom, player_idx);

    // Counters, time dependend power ups.

    // Strength counts up to diminish fade.
    if doom.game.players[player_idx].powers[PowerType::Strength.as_usize()] != 0 {
        doom.game.players[player_idx].powers[PowerType::Strength.as_usize()] += 1;
    }
    if doom.game.players[player_idx].powers[PowerType::Invulnerability.as_usize()] != 0 {
        doom.game.players[player_idx].powers[PowerType::Invulnerability.as_usize()] -= 1;
    }
    if doom.game.players[player_idx].powers[PowerType::Invisibility.as_usize()] != 0 {
        doom.game.players[player_idx].powers[PowerType::Invisibility.as_usize()] -= 1;
        if doom.game.players[player_idx].powers[PowerType::Invisibility.as_usize()] == 0 {
            doom.level.mobjs[mo_idx].flags &= !MF_SHADOW;
        }
    }
    if doom.game.players[player_idx].powers[PowerType::Infrared.as_usize()] != 0 {
        doom.game.players[player_idx].powers[PowerType::Infrared.as_usize()] -= 1;
    }
    if doom.game.players[player_idx].powers[PowerType::Ironfeet.as_usize()] != 0 {
        doom.game.players[player_idx].powers[PowerType::Ironfeet.as_usize()] -= 1;
    }
    if doom.game.players[player_idx].damagecount != 0 {
        doom.game.players[player_idx].damagecount -= 1;
    }
    if doom.game.players[player_idx].bonuscount != 0 {
        doom.game.players[player_idx].bonuscount -= 1;
    }

    // Handling colormaps.
    if doom.game.players[player_idx].powers[PowerType::Invulnerability.as_usize()] != 0 {
        if doom.game.players[player_idx].powers[PowerType::Invulnerability.as_usize()] > 4 * 32
            || (doom.game.players[player_idx].powers[PowerType::Invulnerability.as_usize()] & 8)
                != 0
        {
            doom.game.players[player_idx].fixedcolormap = INVERSECOLORMAP;
        } else {
            doom.game.players[player_idx].fixedcolormap = 0;
        }
    } else if doom.game.players[player_idx].powers[PowerType::Infrared.as_usize()] != 0 {
        if doom.game.players[player_idx].powers[PowerType::Infrared.as_usize()] > 4 * 32
            || (doom.game.players[player_idx].powers[PowerType::Infrared.as_usize()] & 8) != 0
        {
            // Almost full bright.
            doom.game.players[player_idx].fixedcolormap = 1;
        } else {
            doom.game.players[player_idx].fixedcolormap = 0;
        }
    } else {
        doom.game.players[player_idx].fixedcolormap = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::g_game::GamePlayer;
    use crate::p_mapdata::{Level, Sector, Subsector};
    use crate::p_mobj::Mobj;
    use crate::tables::ANG270;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // A Doom with a hand-built minimal level: one flat
    // sector, one subsector, one player mobj standing on
    // the floor. p_setup is a parallel module; until it
    // lands this is the level the movement tests use.
    fn minimal_doom() -> Option<Doom> {
        let mut doom = real_doom()?;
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
        let mut mo = Mobj::new();
        mo.x = 0;
        mo.y = 0;
        mo.z = 0;
        mo.floorz = 0;
        mo.ceilingz = 128 * FRACUNIT;
        mo.angle = 0;
        mo.state = StateNum::Play;
        mo.health = 100;
        doom.level = level;
        doom.level.mobjs.push(mo);
        doom.game.players[0].mo = Some(0);
        Some(doom)
    }

    #[test]
    fn gameplayer_new_defaults() {
        let p = GamePlayer::new();
        assert_eq!(p.mo, None);
        assert_eq!(p.viewz, 0);
        assert_eq!(p.viewheight, VIEWHEIGHT);
        assert_eq!(p.deltaviewheight, 0);
        assert_eq!(p.bob, 0);
        assert_eq!(p.health, 100);
        assert_eq!(p.armorpoints, 0);
        assert_eq!(p.armortype, 0);
        assert_eq!(p.powers, [0; 6]);
        assert_eq!(p.cards, [false; 6]);
        assert!(!p.backpack);
        assert_eq!(p.frags, [0; 4]);
        assert!(p.readyweapon == WeaponType::Pistol);
        assert!(p.pendingweapon == WeaponType::NoChange);
        assert!(p.weaponowned[WeaponType::Fist.as_usize()]);
        assert!(p.weaponowned[WeaponType::Pistol.as_usize()]);
        assert!(!p.weaponowned[WeaponType::Shotgun.as_usize()]);
        assert_eq!(p.ammo, [50, 0, 0, 0]);
        assert_eq!(p.maxammo, crate::p_inter::MAXAMMO);
        assert!(!p.attackdown);
        assert!(!p.usedown);
        assert_eq!(p.cheats, 0);
        assert_eq!(p.refire, 0);
        assert_eq!(p.killcount, 0);
        assert_eq!(p.itemcount, 0);
        assert_eq!(p.secretcount, 0);
        assert_eq!(p.damagecount, 0);
        assert_eq!(p.bonuscount, 0);
        assert_eq!(p.attacker, None);
        assert_eq!(p.extralight, 0);
        assert_eq!(p.fixedcolormap, 0);
        assert_eq!(p.colormap, 0);
        assert!(p.psprites[0].state == StateNum::Null);
        assert!(!p.didsecret);
    }

    #[test]
    fn calc_height_viewz_math() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let mut mo = Mobj::new();
        mo.z = 0;
        mo.floorz = 0;
        mo.ceilingz = 128 * FRACUNIT;
        mo.momx = 0;
        mo.momy = 0;
        doom.level.mobjs.push(mo);
        doom.game.players[0].mo = Some(0);
        doom.game.players[0].viewheight = VIEWHEIGHT;
        doom.game.players[0].state = PlayerState::Live;
        doom.level.leveltime = 0;
        // Standing still: bob 0, finesine[0] 0, so viewz is
        // exactly z + viewheight.
        calc_height(&mut doom, 0);
        assert_eq!(doom.game.players[0].bob, 0);
        assert_eq!(doom.game.players[0].viewz, VIEWHEIGHT);
        // Running east at 1.0 frac/s: bob is (1^2 + 0)/4.
        // The swing is fixed_mul(bob/2, FINESINE[0]); the
        // table's FINESINE[0] is 25, not 0, so viewz picks
        // up a 3-frac bob (fixed_mul(8192, 25) = 3).
        doom.level.mobjs[0].momx = FRACUNIT;
        calc_height(&mut doom, 0);
        assert_eq!(doom.game.players[0].bob, FRACUNIT / 4);
        assert_eq!(
            doom.game.players[0].viewz,
            VIEWHEIGHT + fixed_mul(FRACUNIT / 8, FINESINE[0])
        );
        // Bob clamps at MAXBOB.
        doom.level.mobjs[0].momx = 64 * FRACUNIT;
        calc_height(&mut doom, 0);
        assert_eq!(doom.game.players[0].bob, MAXBOB);
    }

    #[test]
    fn move_player_moves_forward() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        doom.game.players[0].cmd.forwardmove = 0x19;
        doom.game.players[0].cmd.angleturn = 0;
        move_player(&mut doom, 0);
        // Facing east (angle 0): thrust along +x.
        // forwardmove 0x19 * 2048 = 51200; the tables give
        // cos(0) = 65535/65536 and sin(0) = 25/65536, so
        // the thrust is 51199 along x and 19 along y.
        assert_eq!(
            doom.level.mobjs[0].momx,
            fixed_mul(0x19 * 2048, fine_cosine(0))
        );
        assert_eq!(
            doom.level.mobjs[0].momy,
            fixed_mul(0x19 * 2048, fine_sine(0))
        );
        // Moving from S_PLAY switches to the run state.
        assert!(doom.level.mobjs[0].state == StateNum::PlayRun1);
    }

    #[test]
    fn move_player_turns_and_strafes() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        doom.game.players[0].cmd.angleturn = 640;
        move_player(&mut doom, 0);
        assert_eq!(doom.level.mobjs[0].angle, (640i32 << 16) as u32);
        // Strafe right (sidemove +) thrusts along angle-90,
        // i.e. south when facing east: momy goes negative
        // (and momx is the table's near-zero cos(270)).
        doom.level.mobjs[0].angle = 0;
        doom.game.players[0].cmd.angleturn = 0;
        doom.game.players[0].cmd.sidemove = 0x18;
        move_player(&mut doom, 0);
        assert_eq!(
            doom.level.mobjs[0].momx,
            fixed_mul(0x18 * 2048, fine_cosine(ANG270))
        );
        assert_eq!(
            doom.level.mobjs[0].momy,
            fixed_mul(0x18 * 2048, fine_sine(ANG270))
        );
        assert!(doom.level.mobjs[0].momy < 0);
    }

    #[test]
    fn move_player_blocked_when_airborne() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        // z above floorz: onground is false, no thrust.
        doom.level.mobjs[0].z = 16 * FRACUNIT;
        doom.game.players[0].cmd.forwardmove = 0x19;
        move_player(&mut doom, 0);
        assert_eq!(doom.level.mobjs[0].momx, 0);
        assert_eq!(doom.level.mobjs[0].momy, 0);
    }

    #[test]
    fn death_think_falls_and_reborns_on_use() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        doom.game.players[0].state = PlayerState::Dead;
        doom.game.players[0].viewheight = VIEWHEIGHT;
        doom.game.players[0].damagecount = 5;
        doom.game.players[0].cmd.buttons = BT_USE;
        death_think(&mut doom, 0);
        // Viewheight falls one FRACUNIT per tic toward 6.
        assert_eq!(doom.game.players[0].viewheight, VIEWHEIGHT - FRACUNIT);
        // No attacker: damagecount fades by one.
        assert_eq!(doom.game.players[0].damagecount, 4);
        // Use button while dead queues the reborn.
        assert!(doom.game.players[0].state == PlayerState::Reborn);
    }

    #[test]
    fn player_think_weapon_change_and_use_edge() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        // Weapon 2 (shotgun) not owned: no pending change.
        doom.game.players[0].cmd.buttons = BT_CHANGE | (2u8 << BT_WEAPONSHIFT);
        player_think(&mut doom, 0);
        assert!(doom.game.players[0].pendingweapon == WeaponType::NoChange);
        // Own it: the change is queued.
        doom.game.players[0].weaponowned[WeaponType::Shotgun.as_usize()] = true;
        player_think(&mut doom, 0);
        assert!(doom.game.players[0].pendingweapon == WeaponType::Shotgun);
        // Use edge: first tic triggers usedown, second tic
        // with the button still held does not re-trigger.
        doom.game.players[0].cmd.buttons = BT_USE;
        player_think(&mut doom, 0);
        assert!(doom.game.players[0].usedown);
        player_think(&mut doom, 0);
        assert!(doom.game.players[0].usedown);
        // Release: usedown clears.
        doom.game.players[0].cmd.buttons = 0;
        player_think(&mut doom, 0);
        assert!(!doom.game.players[0].usedown);
    }

    #[test]
    fn player_in_special_sector_secret() {
        let mut doom = match minimal_doom() {
            Some(d) => d,
            None => return,
        };
        doom.level.sectors[0].special = 9;
        player_in_special_sector(&mut doom, 0);
        assert_eq!(doom.game.players[0].secretcount, 1);
        assert_eq!(doom.level.sectors[0].special, 0);
        // Vanilla sets no HUD message for a secret sector
        // (Phase 6 removed the added one): the message
        // slot stays empty.
        assert_eq!(doom.game.players[0].message_len, 0);
    }
}
