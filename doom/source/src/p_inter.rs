// Pickups, damage and kills (p_inter.c).
//
// P_TouchSpecialThing, P_DamageMobj, P_KillMobj and the P_Give*
// helpers, reimplemented from the Chocolate DOOM behaviour
// (no C pasted). MAXAMMO / CLIPAMMO were verified against
// p_inter.c: {200, 50, 300, 50} and {10, 4, 20, 1}.
//
// Deviations from the C source (contract wins where they
// disagree):
// - Sound (S_StartSound) is Phase 5: wired in (pickup
//   sounds via the local `sound` variable, wpnup in
//   give_weapon). The pickup / damage logic is complete.
// - The unknown-sprite default in P_TouchSpecialThing calls
//   I_Error in C (fatal). The guest has no fatal-error path in
//   Phase 3, so an unknown gettable sprite is ignored (the
//   thing is left in place). Unreachable for table data: every
//   MF_SPECIAL mobj type has a known sprite.
// - The deathmatch item-respawn queue update lives in
//   p_mobj::remove_mobj (the C-faithful location: P_RemoveMobj
//   queues every removed special non-dropped item), NOT here:
//   touch_special_thing calls remove_mobj at the end, so
//   queueing here too would enqueue every pickup twice.
//   (An earlier draft of this file queued here; removed once
//   p_mobj::remove_mobj was seen to own it.)
// - P_DamageMobj applies thrust inline in C. The guest calls
//   p_user::thrust for player targets (identical math) and
//   applies it inline for monster targets, because
//   p_user::thrust takes a player index and cannot address a
//   monster.
// - The "end of game hell hack" sector lookup is
//   bounds-guarded (returns -1 for a hand-built level with no
//   subsectors); in a loaded level the subsector is always
//   valid, so behaviour matches C.
// - P_KillMobj's automap branch (AM_Stop on console-player
//   death) is omitted: there is no automap state in Phase 3.
// - give_weapon refuses WeaponType::NOCHANGE (index 9, past
//   WEAPONINFO); C would read out of bounds, which the guest
//   cannot do.

use crate::d_iwad::{GameMode, GameVersion, Skill};
use crate::doom::Doom;
use crate::fixed::{fixed_mul, FRACUNIT};
use crate::g_game::{PlayerState, TICRATE};
use crate::info::{
    AmmoType, CardType, MobjType, PowerType, SpriteNum, StateNum, WeaponType, MOBJINFO,
    NUMAMMO, NUMWEAPONS, WEAPONINFO,
};
use crate::p_mobj::{
    remove_mobj, set_mobj_state, spawn_mobj, MF_CORPSE, MF_COUNTITEM, MF_COUNTKILL,
    MF_DROPPED, MF_DROPOFF, MF_FLOAT, MF_JUSTHIT, MF_NOCLIP, MF_NOGRAVITY, MF_SHADOW,
    MF_SHOOTABLE, MF_SKULLFLY, MF_SOLID, ONFLOORZ,
};
use crate::p_user::MAXHEALTH;
use crate::sounds::SfxId;
use crate::tables::{fine_cosine, fine_sine, ANG180};

pub const MAXAMMO: [i32; 4] = [200, 50, 300, 50];
pub const CLIPAMMO: [i32; 4] = [10, 4, 20, 1];

// p_inter.c BONUSADD.
const BONUSADD: i32 = 6;
// d_player.h cheat_t in this tree: CF_NOCLIP = 1,
// CF_GODMODE = 2, CF_NOMOMENTUM = 4.
const CF_GODMODE: i32 = 2;
// p_local.h BASETHRESHOLD.
const BASETHRESHOLD: i32 = 100;
// doomdef.h power durations (TICRATE = 35).
const INVULNTICS: i32 = 30 * TICRATE;
const INVISTICS: i32 = 60 * TICRATE;
const INFRATICS: i32 = 120 * TICRATE;
const IRONTICS: i32 = 60 * TICRATE;
// Dehacked defaults (deh_misc.h DEH_DEFAULT_*): the guest has
// no dehacked support, so the vanilla values are constants.
const GREEN_ARMOR_CLASS: i32 = 1;
const BLUE_ARMOR_CLASS: i32 = 2;
const MAX_HEALTH_BONUS: i32 = 200;
const MAX_ARMOR_BONUS: i32 = 200;
const SOULSPHERE_HEALTH: i32 = 100;
const MAX_SOULSPHERE: i32 = 200;
const MEGASPHERE_HEALTH: i32 = 200;


// The damage-thrust angle is the canonical
// R_PointToAngle2 (crate::r_bsp::point_to_angle2) â€”
// vanilla p_inter.c P_DamageMobj calls R_PointToAngle2
// (r_main.c), whose octant table returns ANG90-1 /
// ANG180-1 / ANG270-1 on the cardinals. A local copy
// used here before (Phase 3 transcription) returned
// ANG90 / ANG180 / ANG270 on the cardinals and
// ANG270-tantoangle in the south-west octant â€” off by
// one from C â€” and was kept only because swapping it in
// Phase 4 moved the scripted-play hash while the sim
// was otherwise pinned. The sim-remediation pass
// re-verified it: the canonical copy is what C does,
// and the swap moves the demo trajectory (see the
// report), so the local copy is deleted and the call
// site below uses the canonical function.

// The sector special of the sector a mobj stands in, or -1
// when the mobj has no valid subsector (hand-built level).
fn sector_special(doom: &Doom, mobj_idx: usize) -> i32 {
    let sub = doom.level.mobjs[mobj_idx].subsector;
    if sub >= doom.level.subsectors.len() {
        return -1;
    }
    let sec = doom.level.subsectors[sub].sector;
    if sec >= doom.level.sectors.len() {
        return -1;
    }
    doom.level.sectors[sec].special
}

//
// P_GiveAmmo
// Num is the number of clip loads,
// not the individual count (0 = 1/2 clip).
// Returns false if the ammo can't be picked up at all.
//
fn give_ammo(doom: &mut Doom, player: usize, ammo: AmmoType, num: i32) -> bool {
    if ammo == AmmoType::NOAMMO {
        return false;
    }
    let ai = ammo.as_usize();
    if doom.game.players[player].ammo[ai] == doom.game.players[player].maxammo[ai] {
        return false;
    }
    let mut num = num;
    if num != 0 {
        num *= CLIPAMMO[ai];
    } else {
        num = CLIPAMMO[ai] / 2;
    }
    if doom.game.skill == Skill::BABY || doom.game.skill == Skill::NIGHTMARE {
        // Give double ammo in trainer mode,
        // you'll need in nightmare.
        num <<= 1;
    }
    let oldammo = doom.game.players[player].ammo[ai];
    let mut newammo = oldammo + num;
    if newammo > doom.game.players[player].maxammo[ai] {
        newammo = doom.game.players[player].maxammo[ai];
    }
    doom.game.players[player].ammo[ai] = newammo;

    // If non zero ammo,
    // don't change up weapons,
    // player was lower on purpose.
    if oldammo != 0 {
        return true;
    }

    // We were down to zero,
    // so select a new weapon.
    // Preferences are not user selectable.
    let ready = doom.game.players[player].readyweapon;
    match ammo {
        AmmoType::CLIP => {
            if ready == WeaponType::FIST {
                if doom.game.players[player].weaponowned[WeaponType::CHAINGUN.as_usize()] {
                    doom.game.players[player].pendingweapon = WeaponType::CHAINGUN;
                } else {
                    doom.game.players[player].pendingweapon = WeaponType::PISTOL;
                }
            }
        }
        AmmoType::SHELL => {
            if ready == WeaponType::FIST || ready == WeaponType::PISTOL {
                if doom.game.players[player].weaponowned[WeaponType::SHOTGUN.as_usize()] {
                    doom.game.players[player].pendingweapon = WeaponType::SHOTGUN;
                }
            }
        }
        AmmoType::CELL => {
            if ready == WeaponType::FIST || ready == WeaponType::PISTOL {
                if doom.game.players[player].weaponowned[WeaponType::PLASMA.as_usize()] {
                    doom.game.players[player].pendingweapon = WeaponType::PLASMA;
                }
            }
        }
        AmmoType::MISSILE => {
            if ready == WeaponType::FIST {
                if doom.game.players[player].weaponowned[WeaponType::MISSILE.as_usize()] {
                    doom.game.players[player].pendingweapon = WeaponType::MISSILE;
                }
            }
        }
        AmmoType::NOAMMO => {}
    }
    true
}

//
// P_GiveWeapon
// The weapon name may have a MF_DROPPED flag ored in.
//
fn give_weapon(doom: &mut Doom, player: usize, weapon: WeaponType, dropped: bool) -> bool {
    if weapon.as_usize() >= NUMWEAPONS {
        return false;
    }
    if doom.game.netgame && doom.game.deathmatch != 2 && !dropped {
        // Leave placed weapons forever on net games.
        if doom.game.players[player].weaponowned[weapon.as_usize()] {
            return false;
        }
        doom.game.players[player].bonuscount += BONUSADD;
        doom.game.players[player].weaponowned[weapon.as_usize()] = true;
        let clips = if doom.game.deathmatch != 0 { 5 } else { 2 };
        give_ammo(doom, player, WEAPONINFO[weapon.as_usize()].ammo, clips);
        doom.game.players[player].pendingweapon = weapon;
        if player == doom.game.console_player {
            doom.s_start_sound(None, SfxId::WPNUP);
        }
        return false;
    }

    let mut gaveammo = false;
    if WEAPONINFO[weapon.as_usize()].ammo != AmmoType::NOAMMO {
        // Give one clip with a dropped weapon,
        // two clips with a found weapon.
        if dropped {
            gaveammo = give_ammo(doom, player, WEAPONINFO[weapon.as_usize()].ammo, 1);
        } else {
            gaveammo = give_ammo(doom, player, WEAPONINFO[weapon.as_usize()].ammo, 2);
        }
    }

    let mut gaveweapon = false;
    if !doom.game.players[player].weaponowned[weapon.as_usize()] {
        gaveweapon = true;
        doom.game.players[player].weaponowned[weapon.as_usize()] = true;
        doom.game.players[player].pendingweapon = weapon;
    }

    gaveweapon || gaveammo
}

//
// P_GiveBody
// Returns false if the body isn't needed at all.
//
fn give_body(doom: &mut Doom, player: usize, num: i32) -> bool {
    if doom.game.players[player].health >= MAXHEALTH {
        return false;
    }
    let mut health = doom.game.players[player].health + num;
    if health > MAXHEALTH {
        health = MAXHEALTH;
    }
    doom.game.players[player].health = health;
    if let Some(mo_idx) = doom.game.players[player].mo {
        doom.level.mobjs[mo_idx].health = health;
    }
    true
}

//
// P_GiveArmor
// Returns false if the armor is worse
// than the current armor.
//
fn give_armor(doom: &mut Doom, player: usize, armortype: i32) -> bool {
    let hits = armortype * 100;
    if doom.game.players[player].armorpoints >= hits {
        return false;
    }
    doom.game.players[player].armortype = armortype;
    doom.game.players[player].armorpoints = hits;
    true
}

//
// P_GiveCard
//
fn give_card(doom: &mut Doom, player: usize, card: CardType) {
    let ci = card.as_usize();
    if doom.game.players[player].cards[ci] {
        return;
    }
    doom.game.players[player].bonuscount = BONUSADD;
    doom.game.players[player].cards[ci] = true;
}

//
// P_GivePower
//
pub fn give_power(doom: &mut Doom, player: usize, power: PowerType) -> bool {
    let pi = power.as_usize();
    if power == PowerType::INVULNERABILITY {
        doom.game.players[player].powers[pi] = INVULNTICS;
        return true;
    }
    if power == PowerType::INVISIBILITY {
        doom.game.players[player].powers[pi] = INVISTICS;
        if let Some(mo_idx) = doom.game.players[player].mo {
            doom.level.mobjs[mo_idx].flags |= MF_SHADOW;
        }
        return true;
    }
    if power == PowerType::INFRARED {
        doom.game.players[player].powers[pi] = INFRATICS;
        return true;
    }
    if power == PowerType::IRONFEET {
        doom.game.players[player].powers[pi] = IRONTICS;
        return true;
    }
    if power == PowerType::STRENGTH {
        give_body(doom, player, 100);
        doom.game.players[player].powers[pi] = 1;
        return true;
    }
    if doom.game.players[player].powers[pi] != 0 {
        return false;
    }
    doom.game.players[player].powers[pi] = 1;
    true
}

//
// P_TouchSpecialThing
//
pub fn touch_special_thing(doom: &mut Doom, special_idx: usize, toucher_idx: usize) {
    let delta = doom.level.mobjs[special_idx].z - doom.level.mobjs[toucher_idx].z;
    if delta > doom.level.mobjs[toucher_idx].height || delta < -8 * FRACUNIT {
        // Out of reach.
        return;
    }

    // The pickup sound: itemup by default, getpow for
    // powerups, wpnup for weapons; played once at the end
    // for the console player (p_inter.c).
    let mut sound = SfxId::ITEMUP;
    let player_opt = doom.level.mobjs[toucher_idx].player;
    let player_idx = match player_opt {
        Some(p) => p,
        None => return,
    };

    // Dead thing touching.
    // Can happen with a sliding player corpse.
    if doom.level.mobjs[toucher_idx].health <= 0 {
        return;
    }

    // Identify by sprite.
    match doom.level.mobjs[special_idx].sprite {
        // Armor.
        SpriteNum::ARM1 => {
            if !give_armor(doom, player_idx, GREEN_ARMOR_CLASS) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up the armor.");
        }
        SpriteNum::ARM2 => {
            if !give_armor(doom, player_idx, BLUE_ARMOR_CLASS) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up the MegaArmor!");
        }

        // Bonus items.
        SpriteNum::BON1 => {
            let mut health = doom.game.players[player_idx].health + 1;
            if health > MAX_HEALTH_BONUS {
                health = MAX_HEALTH_BONUS;
            }
            doom.game.players[player_idx].health = health;
            if let Some(mo_idx) = doom.game.players[player_idx].mo {
                doom.level.mobjs[mo_idx].health = health;
            }
            doom.set_player_message(player_idx, "Picked up a health bonus.");
        }
        SpriteNum::BON2 => {
            let mut armorpoints = doom.game.players[player_idx].armorpoints + 1;
            if armorpoints > MAX_ARMOR_BONUS {
                armorpoints = MAX_ARMOR_BONUS;
            }
            doom.game.players[player_idx].armorpoints = armorpoints;
            // deh_green_armor_class only applies to the green
            // armor shirt; for the armor helmets, armortype 1
            // is always used.
            if doom.game.players[player_idx].armortype == 0 {
                doom.game.players[player_idx].armortype = 1;
            }
            doom.set_player_message(player_idx, "Picked up an armor bonus.");
        }
        SpriteNum::SOUL => {
            let mut health = doom.game.players[player_idx].health + SOULSPHERE_HEALTH;
            if health > MAX_SOULSPHERE {
                health = MAX_SOULSPHERE;
            }
            doom.game.players[player_idx].health = health;
            if let Some(mo_idx) = doom.game.players[player_idx].mo {
                doom.level.mobjs[mo_idx].health = health;
            }
            doom.set_player_message(player_idx, "Supercharge!");
            sound = SfxId::GETPOW;
        }
        SpriteNum::MEGA => {
            if doom.identity.mode != GameMode::COMMERCIAL {
                return;
            }
            doom.game.players[player_idx].health = MEGASPHERE_HEALTH;
            if let Some(mo_idx) = doom.game.players[player_idx].mo {
                doom.level.mobjs[mo_idx].health = MEGASPHERE_HEALTH;
            }
            // We always give armor type 2 for the megasphere.
            give_armor(doom, player_idx, 2);
            doom.set_player_message(player_idx, "MegaSphere!");
            sound = SfxId::GETPOW;
        }

        // Cards: leave cards for everyone in netgames.
        SpriteNum::BKEY => {
            if !doom.game.players[player_idx].cards[CardType::BLUECARD.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a blue keycard.");
            }
            give_card(doom, player_idx, CardType::BLUECARD);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::YKEY => {
            if !doom.game.players[player_idx].cards[CardType::YELLOWCARD.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a yellow keycard.");
            }
            give_card(doom, player_idx, CardType::YELLOWCARD);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::RKEY => {
            if !doom.game.players[player_idx].cards[CardType::REDCARD.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a red keycard.");
            }
            give_card(doom, player_idx, CardType::REDCARD);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::BSKU => {
            if !doom.game.players[player_idx].cards[CardType::BLUESKULL.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a blue skull key.");
            }
            give_card(doom, player_idx, CardType::BLUESKULL);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::YSKU => {
            if !doom.game.players[player_idx].cards[CardType::YELLOWSKULL.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a yellow skull key.");
            }
            give_card(doom, player_idx, CardType::YELLOWSKULL);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::RSKU => {
            if !doom.game.players[player_idx].cards[CardType::REDSKULL.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a red skull key.");
            }
            give_card(doom, player_idx, CardType::REDSKULL);
            if doom.game.netgame {
                return;
            }
        }

        // Medikits, heals.
        SpriteNum::STIM => {
            if !give_body(doom, player_idx, 10) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a stimpack.");
        }
        SpriteNum::MEDI => {
            if !give_body(doom, player_idx, 25) {
                return;
            }
            if doom.game.players[player_idx].health < 25 {
                doom.set_player_message(
                    player_idx,
                    "Picked up a medikit that you REALLY need!",
                );
            } else {
                doom.set_player_message(player_idx, "Picked up a medikit.");
            }
        }

        // Power ups.
        SpriteNum::PINV => {
            if !give_power(doom, player_idx, PowerType::INVULNERABILITY) {
                return;
            }
            doom.set_player_message(player_idx, "Invulnerability!");
            sound = SfxId::GETPOW;
        }
        SpriteNum::PSTR => {
            if !give_power(doom, player_idx, PowerType::STRENGTH) {
                return;
            }
            doom.set_player_message(player_idx, "Berserk!");
            if doom.game.players[player_idx].readyweapon != WeaponType::FIST {
                doom.game.players[player_idx].pendingweapon = WeaponType::FIST;
            }
            sound = SfxId::GETPOW;
        }
        SpriteNum::PINS => {
            if !give_power(doom, player_idx, PowerType::INVISIBILITY) {
                return;
            }
            doom.set_player_message(player_idx, "Partial Invisibility");
            sound = SfxId::GETPOW;
        }
        SpriteNum::SUIT => {
            if !give_power(doom, player_idx, PowerType::IRONFEET) {
                return;
            }
            doom.set_player_message(player_idx, "Radiation Shielding Suit");
            sound = SfxId::GETPOW;
        }
        SpriteNum::PMAP => {
            if !give_power(doom, player_idx, PowerType::ALLMAP) {
                return;
            }
            doom.set_player_message(player_idx, "Computer Area Map");
            sound = SfxId::GETPOW;
        }
        SpriteNum::PVIS => {
            if !give_power(doom, player_idx, PowerType::INFRARED) {
                return;
            }
            doom.set_player_message(player_idx, "Light Amplification Visor");
            sound = SfxId::GETPOW;
        }

        // Ammo.
        SpriteNum::CLIP => {
            let dropped = doom.level.mobjs[special_idx].flags & MF_DROPPED != 0;
            if dropped {
                if !give_ammo(doom, player_idx, AmmoType::CLIP, 0) {
                    return;
                }
            } else if !give_ammo(doom, player_idx, AmmoType::CLIP, 1) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a clip.");
        }
        SpriteNum::AMMO => {
            if !give_ammo(doom, player_idx, AmmoType::CLIP, 5) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a box of bullets.");
        }
        SpriteNum::ROCK => {
            if !give_ammo(doom, player_idx, AmmoType::MISSILE, 1) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a rocket.");
        }
        SpriteNum::BROK => {
            if !give_ammo(doom, player_idx, AmmoType::MISSILE, 5) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a box of rockets.");
        }
        SpriteNum::CELL => {
            if !give_ammo(doom, player_idx, AmmoType::CELL, 1) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up an energy cell.");
        }
        SpriteNum::CELP => {
            if !give_ammo(doom, player_idx, AmmoType::CELL, 5) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up an energy cell pack.");
        }
        SpriteNum::SHEL => {
            if !give_ammo(doom, player_idx, AmmoType::SHELL, 1) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up 4 shotgun shells.");
        }
        SpriteNum::SBOX => {
            if !give_ammo(doom, player_idx, AmmoType::SHELL, 5) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a box of shotgun shells.");
        }
        SpriteNum::BPAK => {
            if !doom.game.players[player_idx].backpack {
                let mut i = 0;
                while i < NUMAMMO {
                    doom.game.players[player_idx].maxammo[i] *= 2;
                    i += 1;
                }
                doom.game.players[player_idx].backpack = true;
            }
            let mut i = 0;
            while i < NUMAMMO {
                give_ammo(doom, player_idx, AmmoType::from_usize(i), 1);
                i += 1;
            }
            doom.set_player_message(player_idx, "Picked up a backpack full of ammo!");
        }

        // Weapons.
        SpriteNum::BFUG => {
            if !give_weapon(doom, player_idx, WeaponType::BFG, false) {
                return;
            }
            doom.set_player_message(player_idx, "You got the BFG9000!  Oh, yes.");
            sound = SfxId::WPNUP;
        }
        SpriteNum::MGUN => {
            let dropped = doom.level.mobjs[special_idx].flags & MF_DROPPED != 0;
            if !give_weapon(doom, player_idx, WeaponType::CHAINGUN, dropped) {
                return;
            }
            doom.set_player_message(player_idx, "You got the chaingun!");
            sound = SfxId::WPNUP;
        }
        SpriteNum::CSAW => {
            if !give_weapon(doom, player_idx, WeaponType::CHAINSAW, false) {
                return;
            }
            doom.set_player_message(player_idx, "A chainsaw!  Find some meat!");
            sound = SfxId::WPNUP;
        }
        SpriteNum::LAUN => {
            if !give_weapon(doom, player_idx, WeaponType::MISSILE, false) {
                return;
            }
            doom.set_player_message(player_idx, "You got the rocket launcher!");
            sound = SfxId::WPNUP;
        }
        SpriteNum::PLAS => {
            if !give_weapon(doom, player_idx, WeaponType::PLASMA, false) {
                return;
            }
            doom.set_player_message(player_idx, "You got the plasma gun!");
            sound = SfxId::WPNUP;
        }
        SpriteNum::SHOT => {
            let dropped = doom.level.mobjs[special_idx].flags & MF_DROPPED != 0;
            if !give_weapon(doom, player_idx, WeaponType::SHOTGUN, dropped) {
                return;
            }
            doom.set_player_message(player_idx, "You got the shotgun!");
            sound = SfxId::WPNUP;
        }
        SpriteNum::SGN2 => {
            let dropped = doom.level.mobjs[special_idx].flags & MF_DROPPED != 0;
            if !give_weapon(doom, player_idx, WeaponType::SUPERSHOTGUN, dropped) {
                return;
            }
            doom.set_player_message(player_idx, "You got the super shotgun!");
            sound = SfxId::WPNUP;
        }

        _ => {
            // C calls I_Error ("P_SpecialThing: Unknown gettable
            // thing"); the guest has no fatal-error path, so the
            // thing is left in place. Unreachable for table data.
            return;
        }
    }

    if doom.level.mobjs[special_idx].flags & MF_COUNTITEM != 0 {
        doom.game.players[player_idx].itemcount += 1;
    }
    // P_RemoveMobj queues the deathmatch item-respawn entry
    // (see the header note); the removal below is what does it.
    remove_mobj(doom, special_idx);
    doom.game.players[player_idx].bonuscount += BONUSADD;
    if player_idx == doom.game.console_player {
        doom.s_start_sound(None, sound);
    }
}

//
// KillMobj
//
pub fn kill_mobj(doom: &mut Doom, source: Option<usize>, target: usize) {
    doom.level.mobjs[target].flags &= !(MF_SHOOTABLE | MF_FLOAT | MF_SKULLFLY);

    let target_type = doom.level.mobjs[target].mobj_type;
    if target_type != MobjType::SKULL {
        doom.level.mobjs[target].flags &= !MF_NOGRAVITY;
    }

    doom.level.mobjs[target].flags |= MF_CORPSE | MF_DROPOFF;
    doom.level.mobjs[target].height >>= 2;

    let target_player = doom.level.mobjs[target].player;
    let mut source_is_player = false;
    if let Some(source_idx) = source {
        if let Some(source_player) = doom.level.mobjs[source_idx].player {
            source_is_player = true;
            // Count for intermission.
            if doom.level.mobjs[target].flags & MF_COUNTKILL != 0 {
                doom.game.players[source_player].killcount += 1;
            }
            if let Some(tp) = target_player {
                doom.game.players[source_player].frags[tp] += 1;
            }
        }
    }
    if !source_is_player
        && !doom.game.netgame
        && doom.level.mobjs[target].flags & MF_COUNTKILL != 0
    {
        // Count all monster deaths,
        // even those caused by other monsters.
        doom.game.players[0].killcount += 1;
    }

    if let Some(tp) = target_player {
        // Count environment kills against you.
        if source.is_none() {
            doom.game.players[tp].frags[tp] += 1;
        }
        doom.level.mobjs[target].flags &= !MF_SOLID;
        doom.game.players[tp].state = PlayerState::DEAD;
        crate::p_pspr::drop_weapon(doom, tp);
        if tp == doom.game.console_player && doom.game.automap_active {
            doom.am_stop();
        }
    }

    let info = MOBJINFO[target_type.as_usize()];
    let target_health = doom.level.mobjs[target].health;
    if target_health < -info.spawnhealth && info.xdeathstate != StateNum::NULL {
        set_mobj_state(doom, target, info.xdeathstate);
    } else {
        set_mobj_state(doom, target, info.deathstate);
    }
    let mut tics = doom.level.mobjs[target].tics - (doom.random.next_p() & 3) as i32;
    if tics < 1 {
        tics = 1;
    }
    doom.level.mobjs[target].tics = tics;

    // No sound here in vanilla: the deathsound is played
    // by the A_Scream / A_XScream / A_PlayerScream state
    // actions (p_enemy.rs).

    // In Chex Quest, monsters don't drop items.
    if doom.identity.version == GameVersion::EXECHEX {
        return;
    }

    // Drop stuff.
    // This determines the kind of object spawned
    // during the death frame of a thing.
    let item = match target_type {
        MobjType::WOLFSS | MobjType::POSSESSED => MobjType::CLIP,
        MobjType::SHOTGUY => MobjType::SHOTGUN,
        MobjType::CHAINGUY => MobjType::CHAINGUN,
        _ => return,
    };
    let x = doom.level.mobjs[target].x;
    let y = doom.level.mobjs[target].y;
    let dropped = spawn_mobj(doom, x, y, ONFLOORZ, item);
    doom.level.mobjs[dropped].flags |= MF_DROPPED;
}

//
// P_DamageMobj
// Damages both enemies and players.
// "inflictor" is the thing that caused the damage
//  creature or missile, can be NULL (slime, etc).
// "source" is the thing to target after taking damage
//  creature or NULL.
// Source and inflictor are the same for melee attacks.
// Source can be NULL for slime, barrel explosions
// and other environmental stuff.
//
pub fn damage_mobj(
    doom: &mut Doom,
    target: usize,
    inflictor: Option<usize>,
    source: Option<usize>,
    damage: i32,
) {
    let mut damage = damage;
    if doom.level.mobjs[target].flags & MF_SHOOTABLE == 0 {
        return;
    }
    if doom.level.mobjs[target].health <= 0 {
        return;
    }

    if doom.level.mobjs[target].flags & MF_SKULLFLY != 0 {
        doom.level.mobjs[target].momx = 0;
        doom.level.mobjs[target].momy = 0;
        doom.level.mobjs[target].momz = 0;
    }

    let player_opt = doom.level.mobjs[target].player;
    if player_opt.is_some() && doom.game.skill == Skill::BABY {
        damage >>= 1;
    }

    // Some close combat weapons should not
    // inflict thrust and push the victim out of reach,
    // thus kick away unless using the chainsaw.
    if let Some(inflictor_idx) = inflictor {
        let mut skip_thrust = doom.level.mobjs[target].flags & MF_NOCLIP != 0;
        if !skip_thrust {
            if let Some(source_idx) = source {
                if let Some(source_player) = doom.level.mobjs[source_idx].player {
                    if doom.game.players[source_player].readyweapon == WeaponType::CHAINSAW {
                        skip_thrust = true;
                    }
                }
            }
        }
        if !skip_thrust {
            let ix = doom.level.mobjs[inflictor_idx].x;
            let iy = doom.level.mobjs[inflictor_idx].y;
            let tx = doom.level.mobjs[target].x;
            let ty = doom.level.mobjs[target].y;
            let mut ang = crate::r_bsp::point_to_angle2(ix, iy, tx, ty);
            let target_type = doom.level.mobjs[target].mobj_type;
            let mass = MOBJINFO[target_type.as_usize()].mass;
            // i64 intermediate: damage * (FRACUNIT>>3) * 100 can
            // overflow i32 for huge damage (teleport stomps);
            // the `as` cast wraps exactly like the C arithmetic
            // does in practice.
            let mut thrust =
                ((damage as i64 * ((FRACUNIT >> 3) as i64) * 100) / mass as i64) as i32;

            // Make fall forwards sometimes.
            let target_health = doom.level.mobjs[target].health;
            let tz = doom.level.mobjs[target].z;
            let iz = doom.level.mobjs[inflictor_idx].z;
            if damage < 40
                && damage > target_health
                && tz - iz > 64 * FRACUNIT
                && (doom.random.next_p() & 1) != 0
            {
                ang = ang.wrapping_add(ANG180);
                thrust = thrust.wrapping_mul(4);
            }

            // P_Thrust is p_user and takes a player index, so it
            // serves player targets only; monster thrust is the
            // same math applied inline, exactly like the C code.
            if let Some(p) = player_opt {
                crate::p_user::p_thrust(doom, p, ang, thrust);
            } else {
                doom.level.mobjs[target].momx += fixed_mul(thrust, fine_cosine(ang));
                doom.level.mobjs[target].momy += fixed_mul(thrust, fine_sine(ang));
            }
        }
    }

    // Player specific.
    if let Some(p) = player_opt {
        // End of game hell hack.
        if sector_special(doom, target) == 11
            && damage >= doom.level.mobjs[target].health
        {
            damage = doom.level.mobjs[target].health - 1;
        }

        // Below certain threshold,
        // ignore damage in GOD mode, or with INVUL power.
        if damage < 1000
            && ((doom.game.players[p].cheats & CF_GODMODE) != 0
                || doom.game.players[p].powers[PowerType::INVULNERABILITY.as_usize()] > 0)
        {
            return;
        }

        if doom.game.players[p].armortype != 0 {
            let mut saved = if doom.game.players[p].armortype == 1 {
                damage / 3
            } else {
                damage / 2
            };
            if doom.game.players[p].armorpoints <= saved {
                // Armor is used up.
                saved = doom.game.players[p].armorpoints;
                doom.game.players[p].armortype = 0;
            }
            doom.game.players[p].armorpoints -= saved;
            damage -= saved;
        }
        let mut health = doom.game.players[p].health - damage;
        if health < 0 {
            health = 0;
        }
        doom.game.players[p].health = health;
        doom.game.players[p].attacker = source;
        // Add damage after armor / invuln.
        let mut damagecount = doom.game.players[p].damagecount + damage;
        if damagecount > 100 {
            damagecount = 100;
        }
        doom.game.players[p].damagecount = damagecount;
    }

    // Do the damage.
    doom.level.mobjs[target].health -= damage;
    if doom.level.mobjs[target].health <= 0 {
        kill_mobj(doom, source, target);
        return;
    }

    let target_type = doom.level.mobjs[target].mobj_type;
    let info = MOBJINFO[target_type.as_usize()];
    if (doom.random.next_p() as i32) < info.painchance
        && doom.level.mobjs[target].flags & MF_SKULLFLY == 0
    {
        doom.level.mobjs[target].flags |= MF_JUSTHIT;
        set_mobj_state(doom, target, info.painstate);
    }

    doom.level.mobjs[target].reactiontime = 0;

    if doom.level.mobjs[target].threshold == 0 || target_type == MobjType::VILE {
        if let Some(source_idx) = source {
            if source_idx != target {
                let source_type = doom.level.mobjs[source_idx].mobj_type;
                if source_type != MobjType::VILE {
                    // If not intent on another player,
                    // chase after this one.
                    doom.level.mobjs[target].target = Some(source_idx);
                    doom.level.mobjs[target].threshold = BASETHRESHOLD;
                    let state = doom.level.mobjs[target].state;
                    if state == info.spawnstate && info.seestate != StateNum::NULL {
                        set_mobj_state(doom, target, info.seestate);
                    }
                }
            }
        }
    }
}
