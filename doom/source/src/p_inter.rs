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
// - give_weapon refuses WeaponType::NoChange (index 9, past
//   WEAPONINFO); C would read out of bounds, which the guest
//   cannot do.

use crate::d_iwad::{GameMode, GameVersion, Skill};
use crate::doom::Doom;
use crate::fixed::{fixed_mul, Fixed, FRACUNIT};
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
// R_PointToAngle2 (crate::r_bsp::point_to_angle2) —
// vanilla p_inter.c P_DamageMobj calls R_PointToAngle2
// (r_main.c), whose octant table returns ANG90-1 /
// ANG180-1 / ANG270-1 on the cardinals. A local copy
// used here before (Phase 3 transcription) returned
// ANG90 / ANG180 / ANG270 on the cardinals and
// ANG270-tantoangle in the south-west octant — off by
// one from C — and was kept only because swapping it in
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
    if ammo == AmmoType::NoAmmo {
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
    if doom.game.skill == Skill::Baby || doom.game.skill == Skill::Nightmare {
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
        AmmoType::Clip => {
            if ready == WeaponType::Fist {
                if doom.game.players[player].weaponowned[WeaponType::Chaingun.as_usize()] {
                    doom.game.players[player].pendingweapon = WeaponType::Chaingun;
                } else {
                    doom.game.players[player].pendingweapon = WeaponType::Pistol;
                }
            }
        }
        AmmoType::Shell => {
            if ready == WeaponType::Fist || ready == WeaponType::Pistol {
                if doom.game.players[player].weaponowned[WeaponType::Shotgun.as_usize()] {
                    doom.game.players[player].pendingweapon = WeaponType::Shotgun;
                }
            }
        }
        AmmoType::Cell => {
            if ready == WeaponType::Fist || ready == WeaponType::Pistol {
                if doom.game.players[player].weaponowned[WeaponType::Plasma.as_usize()] {
                    doom.game.players[player].pendingweapon = WeaponType::Plasma;
                }
            }
        }
        AmmoType::Missile => {
            if ready == WeaponType::Fist {
                if doom.game.players[player].weaponowned[WeaponType::Missile.as_usize()] {
                    doom.game.players[player].pendingweapon = WeaponType::Missile;
                }
            }
        }
        AmmoType::NoAmmo => {}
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
            doom.s_start_sound(None, SfxId::Wpnup);
        }
        return false;
    }

    let mut gaveammo = false;
    if WEAPONINFO[weapon.as_usize()].ammo != AmmoType::NoAmmo {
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
    if power == PowerType::Invulnerability {
        doom.game.players[player].powers[pi] = INVULNTICS;
        return true;
    }
    if power == PowerType::Invisibility {
        doom.game.players[player].powers[pi] = INVISTICS;
        if let Some(mo_idx) = doom.game.players[player].mo {
            doom.level.mobjs[mo_idx].flags |= MF_SHADOW;
        }
        return true;
    }
    if power == PowerType::Infrared {
        doom.game.players[player].powers[pi] = INFRATICS;
        return true;
    }
    if power == PowerType::Ironfeet {
        doom.game.players[player].powers[pi] = IRONTICS;
        return true;
    }
    if power == PowerType::Strength {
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
    let mut sound = SfxId::Itemup;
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
        SpriteNum::Arm1 => {
            if !give_armor(doom, player_idx, GREEN_ARMOR_CLASS) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up the armor.");
        }
        SpriteNum::Arm2 => {
            if !give_armor(doom, player_idx, BLUE_ARMOR_CLASS) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up the MegaArmor!");
        }

        // Bonus items.
        SpriteNum::Bon1 => {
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
        SpriteNum::Bon2 => {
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
        SpriteNum::Soul => {
            let mut health = doom.game.players[player_idx].health + SOULSPHERE_HEALTH;
            if health > MAX_SOULSPHERE {
                health = MAX_SOULSPHERE;
            }
            doom.game.players[player_idx].health = health;
            if let Some(mo_idx) = doom.game.players[player_idx].mo {
                doom.level.mobjs[mo_idx].health = health;
            }
            doom.set_player_message(player_idx, "Supercharge!");
            sound = SfxId::Getpow;
        }
        SpriteNum::Mega => {
            if doom.identity.mode != GameMode::Commercial {
                return;
            }
            doom.game.players[player_idx].health = MEGASPHERE_HEALTH;
            if let Some(mo_idx) = doom.game.players[player_idx].mo {
                doom.level.mobjs[mo_idx].health = MEGASPHERE_HEALTH;
            }
            // We always give armor type 2 for the megasphere.
            give_armor(doom, player_idx, 2);
            doom.set_player_message(player_idx, "MegaSphere!");
            sound = SfxId::Getpow;
        }

        // Cards: leave cards for everyone in netgames.
        SpriteNum::Bkey => {
            if !doom.game.players[player_idx].cards[CardType::BlueCard.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a blue keycard.");
            }
            give_card(doom, player_idx, CardType::BlueCard);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::Ykey => {
            if !doom.game.players[player_idx].cards[CardType::YellowCard.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a yellow keycard.");
            }
            give_card(doom, player_idx, CardType::YellowCard);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::Rkey => {
            if !doom.game.players[player_idx].cards[CardType::RedCard.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a red keycard.");
            }
            give_card(doom, player_idx, CardType::RedCard);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::Bsku => {
            if !doom.game.players[player_idx].cards[CardType::BlueSkull.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a blue skull key.");
            }
            give_card(doom, player_idx, CardType::BlueSkull);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::Ysku => {
            if !doom.game.players[player_idx].cards[CardType::YellowSkull.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a yellow skull key.");
            }
            give_card(doom, player_idx, CardType::YellowSkull);
            if doom.game.netgame {
                return;
            }
        }
        SpriteNum::Rsku => {
            if !doom.game.players[player_idx].cards[CardType::RedSkull.as_usize()] {
                doom.set_player_message(player_idx, "Picked up a red skull key.");
            }
            give_card(doom, player_idx, CardType::RedSkull);
            if doom.game.netgame {
                return;
            }
        }

        // Medikits, heals.
        SpriteNum::Stim => {
            if !give_body(doom, player_idx, 10) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a stimpack.");
        }
        SpriteNum::Medi => {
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
        SpriteNum::Pinv => {
            if !give_power(doom, player_idx, PowerType::Invulnerability) {
                return;
            }
            doom.set_player_message(player_idx, "Invulnerability!");
            sound = SfxId::Getpow;
        }
        SpriteNum::Pstr => {
            if !give_power(doom, player_idx, PowerType::Strength) {
                return;
            }
            doom.set_player_message(player_idx, "Berserk!");
            if doom.game.players[player_idx].readyweapon != WeaponType::Fist {
                doom.game.players[player_idx].pendingweapon = WeaponType::Fist;
            }
            sound = SfxId::Getpow;
        }
        SpriteNum::Pins => {
            if !give_power(doom, player_idx, PowerType::Invisibility) {
                return;
            }
            doom.set_player_message(player_idx, "Partial Invisibility");
            sound = SfxId::Getpow;
        }
        SpriteNum::Suit => {
            if !give_power(doom, player_idx, PowerType::Ironfeet) {
                return;
            }
            doom.set_player_message(player_idx, "Radiation Shielding Suit");
            sound = SfxId::Getpow;
        }
        SpriteNum::Pmap => {
            if !give_power(doom, player_idx, PowerType::Allmap) {
                return;
            }
            doom.set_player_message(player_idx, "Computer Area Map");
            sound = SfxId::Getpow;
        }
        SpriteNum::Pvis => {
            if !give_power(doom, player_idx, PowerType::Infrared) {
                return;
            }
            doom.set_player_message(player_idx, "Light Amplification Visor");
            sound = SfxId::Getpow;
        }

        // Ammo.
        SpriteNum::Clip => {
            let dropped = doom.level.mobjs[special_idx].flags & MF_DROPPED != 0;
            if dropped {
                if !give_ammo(doom, player_idx, AmmoType::Clip, 0) {
                    return;
                }
            } else if !give_ammo(doom, player_idx, AmmoType::Clip, 1) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a clip.");
        }
        SpriteNum::Ammo => {
            if !give_ammo(doom, player_idx, AmmoType::Clip, 5) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a box of bullets.");
        }
        SpriteNum::Rock => {
            if !give_ammo(doom, player_idx, AmmoType::Missile, 1) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a rocket.");
        }
        SpriteNum::Brok => {
            if !give_ammo(doom, player_idx, AmmoType::Missile, 5) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a box of rockets.");
        }
        SpriteNum::Cell => {
            if !give_ammo(doom, player_idx, AmmoType::Cell, 1) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up an energy cell.");
        }
        SpriteNum::Celp => {
            if !give_ammo(doom, player_idx, AmmoType::Cell, 5) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up an energy cell pack.");
        }
        SpriteNum::Shel => {
            if !give_ammo(doom, player_idx, AmmoType::Shell, 1) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up 4 shotgun shells.");
        }
        SpriteNum::Sbox => {
            if !give_ammo(doom, player_idx, AmmoType::Shell, 5) {
                return;
            }
            doom.set_player_message(player_idx, "Picked up a box of shotgun shells.");
        }
        SpriteNum::Bpak => {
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
        SpriteNum::Bfug => {
            if !give_weapon(doom, player_idx, WeaponType::Bfg, false) {
                return;
            }
            doom.set_player_message(player_idx, "You got the BFG9000!  Oh, yes.");
            sound = SfxId::Wpnup;
        }
        SpriteNum::Mgun => {
            let dropped = doom.level.mobjs[special_idx].flags & MF_DROPPED != 0;
            if !give_weapon(doom, player_idx, WeaponType::Chaingun, dropped) {
                return;
            }
            doom.set_player_message(player_idx, "You got the chaingun!");
            sound = SfxId::Wpnup;
        }
        SpriteNum::Csaw => {
            if !give_weapon(doom, player_idx, WeaponType::Chainsaw, false) {
                return;
            }
            doom.set_player_message(player_idx, "A chainsaw!  Find some meat!");
            sound = SfxId::Wpnup;
        }
        SpriteNum::Laun => {
            if !give_weapon(doom, player_idx, WeaponType::Missile, false) {
                return;
            }
            doom.set_player_message(player_idx, "You got the rocket launcher!");
            sound = SfxId::Wpnup;
        }
        SpriteNum::Plas => {
            if !give_weapon(doom, player_idx, WeaponType::Plasma, false) {
                return;
            }
            doom.set_player_message(player_idx, "You got the plasma gun!");
            sound = SfxId::Wpnup;
        }
        SpriteNum::Shot => {
            let dropped = doom.level.mobjs[special_idx].flags & MF_DROPPED != 0;
            if !give_weapon(doom, player_idx, WeaponType::Shotgun, dropped) {
                return;
            }
            doom.set_player_message(player_idx, "You got the shotgun!");
            sound = SfxId::Wpnup;
        }
        SpriteNum::Sgn2 => {
            let dropped = doom.level.mobjs[special_idx].flags & MF_DROPPED != 0;
            if !give_weapon(doom, player_idx, WeaponType::SuperShotgun, dropped) {
                return;
            }
            doom.set_player_message(player_idx, "You got the super shotgun!");
            sound = SfxId::Wpnup;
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
    if target_type != MobjType::Skull {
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
        doom.game.players[tp].state = PlayerState::Dead;
        crate::p_pspr::drop_weapon(doom, tp);
        // The C code stops the automap here when the console
        // player dies; there is no automap state in Phase 3.
    }

    let info = MOBJINFO[target_type.as_usize()];
    let target_health = doom.level.mobjs[target].health;
    if target_health < -info.spawnhealth && info.xdeathstate != StateNum::Null {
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
    if doom.identity.version == GameVersion::ExeChex {
        return;
    }

    // Drop stuff.
    // This determines the kind of object spawned
    // during the death frame of a thing.
    let item = match target_type {
        MobjType::Wolfss | MobjType::Possessed => MobjType::Clip,
        MobjType::Shotguy => MobjType::Shotgun,
        MobjType::Chainguy => MobjType::Chaingun,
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
    if player_opt.is_some() && doom.game.skill == Skill::Baby {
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
                    if doom.game.players[source_player].readyweapon == WeaponType::Chainsaw {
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
                ((damage as i64 * ((FRACUNIT >> 3) as i64) * 100) / mass as i64) as Fixed;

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
                crate::p_user::thrust(doom, p, ang, thrust);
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
                || doom.game.players[p].powers[PowerType::Invulnerability.as_usize()] > 0)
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

    if doom.level.mobjs[target].threshold == 0 || target_type == MobjType::Vile {
        if let Some(source_idx) = source {
            if source_idx != target {
                let source_type = doom.level.mobjs[source_idx].mobj_type;
                if source_type != MobjType::Vile {
                    // If not intent on another player,
                    // chase after this one.
                    doom.level.mobjs[target].target = Some(source_idx);
                    doom.level.mobjs[target].threshold = BASETHRESHOLD;
                    let state = doom.level.mobjs[target].state;
                    if state == info.spawnstate && info.seestate != StateNum::Null {
                        set_mobj_state(doom, target, info.seestate);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doom::Doom;
    use crate::p_mobj::{Mobj, MF_SPECIAL};
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn test_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let doom = Doom::from_wad(test_wad_from_bytes(bytes)).ok()?;
        Some(doom)
    }

    // A live player 0 with a wired mobj, using the contract's
    // GamePlayer defaults (health 100, Fist + Pistol owned,
    // 50 clips, maxammo MAXAMMO). Skill is set to Medium:
    // Game::new() defaults to Baby, which halves damage and
    // doubles ammo in give_ammo (faithful to C), and these
    // tests check the unmodified amounts; the Baby doubling
    // itself is covered by give_ammo_half_clip_and_baby_doubling.
    fn add_player(doom: &mut Doom) -> usize {
        doom.game.skill = Skill::Medium;
        let info = MOBJINFO[MobjType::Player.as_usize()];
        let mut mo = Mobj::new();
        mo.mobj_type = MobjType::Player;
        mo.health = 100;
        mo.flags = MF_SOLID | MF_SHOOTABLE;
        mo.height = info.height;
        mo.state = info.spawnstate;
        doom.level.mobjs.push(mo);
        let idx = doom.level.mobjs.len() - 1;
        doom.level.mobjs[idx].player = Some(0);
        let p = &mut doom.game.players[0];
        p.mo = Some(idx);
        p.health = 100;
        p.armorpoints = 0;
        p.armortype = 0;
        p.powers = [0; 6];
        p.cards = [false; 6];
        p.backpack = false;
        p.frags = [0; 4];
        p.readyweapon = WeaponType::Pistol;
        p.pendingweapon = WeaponType::NoChange;
        p.weaponowned = [false; 9];
        p.weaponowned[WeaponType::Fist.as_usize()] = true;
        p.weaponowned[WeaponType::Pistol.as_usize()] = true;
        p.ammo = [50, 0, 0, 0];
        p.maxammo = MAXAMMO;
        p.attackdown = false;
        p.usedown = false;
        p.cheats = 0;
        p.refire = 0;
        p.killcount = 0;
        p.itemcount = 0;
        p.secretcount = 0;
        p.damagecount = 0;
        p.bonuscount = 0;
        p.attacker = None;
        p.state = PlayerState::Live;
        idx
    }

    fn add_monster(doom: &mut Doom, mtype: MobjType) -> usize {
        let info = MOBJINFO[mtype.as_usize()];
        let mut mo = Mobj::new();
        mo.mobj_type = mtype;
        mo.health = info.spawnhealth;
        mo.flags = info.flags;
        mo.height = info.height;
        mo.state = info.spawnstate;
        mo.tics = 1;
        doom.level.mobjs.push(mo);
        doom.level.mobjs.len() - 1
    }

    fn add_special(doom: &mut Doom, sprite: SpriteNum, dropped: bool) -> usize {
        let mut mo = Mobj::new();
        mo.sprite = sprite;
        mo.flags = MF_SPECIAL | MF_COUNTITEM;
        if dropped {
            mo.flags |= MF_DROPPED;
        }
        mo.height = 16 * FRACUNIT;
        doom.level.mobjs.push(mo);
        doom.level.mobjs.len() - 1
    }

    fn player_message(doom: &Doom, player: usize) -> String {
        let p = &doom.game.players[player];
        String::from_utf8_lossy(&p.message[..p.message_len]).into_owned()
    }

    #[test]
    fn give_ammo_respects_maxammo_and_clamps() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        add_player(&mut doom);
        assert!(give_ammo(&mut doom, 0, AmmoType::Clip, 5));
        assert_eq!(doom.game.players[0].ammo[AmmoType::Clip.as_usize()], 100);
        assert!(give_ammo(&mut doom, 0, AmmoType::Clip, 5));
        assert_eq!(doom.game.players[0].ammo[AmmoType::Clip.as_usize()], 150);
        assert!(give_ammo(&mut doom, 0, AmmoType::Clip, 5));
        assert_eq!(doom.game.players[0].ammo[AmmoType::Clip.as_usize()], 200);
        assert!(!give_ammo(&mut doom, 0, AmmoType::Clip, 1));
        assert!(!give_ammo(&mut doom, 0, AmmoType::NoAmmo, 1));
    }

    #[test]
    fn give_ammo_half_clip_and_baby_doubling() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        add_player(&mut doom);
        doom.game.skill = Skill::Baby;
        doom.game.players[0].readyweapon = WeaponType::Fist;
        doom.game.players[0].ammo[AmmoType::Clip.as_usize()] = 0;
        // One clip load, doubled in trainer mode: 20.
        assert!(give_ammo(&mut doom, 0, AmmoType::Clip, 1));
        assert_eq!(doom.game.players[0].ammo[AmmoType::Clip.as_usize()], 20);
        // Down to zero before, so a weapon is selected: Fist
        // with no chaingun owned falls back to the pistol.
        assert!(doom.game.players[0].pendingweapon == WeaponType::Pistol);
        // Half a clip load, doubled: 10.
        assert!(give_ammo(&mut doom, 0, AmmoType::Clip, 0));
        assert_eq!(doom.game.players[0].ammo[AmmoType::Clip.as_usize()], 30);
    }

    #[test]
    fn give_weapon_found_and_dropped() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        add_player(&mut doom);
        // Fist is NoAmmo and already owned: nothing given.
        assert!(!give_weapon(&mut doom, 0, WeaponType::Fist, false));
        // Found shotgun: two clip loads of shells.
        assert!(give_weapon(&mut doom, 0, WeaponType::Shotgun, false));
        assert!(doom.game.players[0].weaponowned[WeaponType::Shotgun.as_usize()]);
        assert!(doom.game.players[0].pendingweapon == WeaponType::Shotgun);
        assert_eq!(doom.game.players[0].ammo[AmmoType::Shell.as_usize()], 8);
        // Dropped chaingun: one clip load of bullets.
        assert!(give_weapon(&mut doom, 0, WeaponType::Chaingun, true));
        assert_eq!(doom.game.players[0].ammo[AmmoType::Clip.as_usize()], 60);
    }

    #[test]
    fn damage_mobj_reduces_health_and_pain() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let monster = add_monster(&mut doom, MobjType::Possessed);
        // First P_Random is RNDTABLE[1] = 8 < painchance 200,
        // so pain triggers deterministically.
        damage_mobj(&mut doom, monster, None, None, 5);
        assert_eq!(doom.level.mobjs[monster].health, 15);
        assert!(doom.level.mobjs[monster].state == StateNum::PossPain);
        assert_ne!(doom.level.mobjs[monster].flags & MF_JUSTHIT, 0);
        assert_eq!(doom.level.mobjs[monster].reactiontime, 0);
    }

    #[test]
    fn damage_mobj_kill_drops_clip_and_counts() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let player_mo = add_player(&mut doom);
        let monster = add_monster(&mut doom, MobjType::Possessed);
        damage_mobj(&mut doom, monster, None, Some(player_mo), 25);
        assert!(doom.level.mobjs[monster].health <= 0);
        assert!(doom.level.mobjs[monster].state == StateNum::PossDie1);
        assert_ne!(doom.level.mobjs[monster].flags & MF_CORPSE, 0);
        assert_eq!(doom.game.players[0].killcount, 1);
        // The dropped clip is the last mobj spawned.
        let last = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[last].mobj_type == MobjType::Clip);
        assert_ne!(doom.level.mobjs[last].flags & MF_DROPPED, 0);
    }

    #[test]
    fn kill_mobj_direct_counts_and_drops() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        add_player(&mut doom);
        let monster = add_monster(&mut doom, MobjType::Possessed);
        let height = doom.level.mobjs[monster].height;
        kill_mobj(&mut doom, None, monster);
        // No source and no netgame: players[0] counts it.
        assert_eq!(doom.game.players[0].killcount, 1);
        assert_eq!(doom.level.mobjs[monster].height, height >> 2);
        assert_ne!(doom.level.mobjs[monster].flags & MF_CORPSE, 0);
        assert_eq!(doom.level.mobjs[monster].flags & MF_SHOOTABLE, 0);
        let last = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[last].mobj_type == MobjType::Clip);
    }

    #[test]
    fn damage_mobj_armor_absorption() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let player_mo = add_player(&mut doom);
        doom.game.players[0].armortype = 1;
        doom.game.players[0].armorpoints = 100;
        damage_mobj(&mut doom, player_mo, None, None, 30);
        // Green armor absorbs a third: 10 saved, 20 through.
        assert_eq!(doom.game.players[0].armorpoints, 90);
        assert_eq!(doom.game.players[0].health, 80);
        assert_eq!(doom.level.mobjs[player_mo].health, 80);
        assert_eq!(doom.game.players[0].damagecount, 20);
        // First P_Random (8) < player painchance 255.
        assert!(doom.level.mobjs[player_mo].state == StateNum::PlayPain);
    }

    #[test]
    fn damage_mobj_god_mode_ignores_damage() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let player_mo = add_player(&mut doom);
        doom.game.players[0].cheats = CF_GODMODE;
        damage_mobj(&mut doom, player_mo, None, None, 30);
        assert_eq!(doom.game.players[0].health, 100);
        assert_eq!(doom.level.mobjs[player_mo].health, 100);
        assert_eq!(doom.game.players[0].damagecount, 0);
    }

    #[test]
    fn touch_stim_heals_and_full_health_refuses() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let player_mo = add_player(&mut doom);
        let stim = add_special(&mut doom, SpriteNum::Stim, false);
        // Full health: not picked up, stays in the world.
        touch_special_thing(&mut doom, stim, player_mo);
        assert!(!doom.level.mobjs[stim].removed);
        assert_eq!(doom.game.players[0].itemcount, 0);
        doom.game.players[0].health = 90;
        doom.level.mobjs[player_mo].health = 90;
        touch_special_thing(&mut doom, stim, player_mo);
        assert_eq!(doom.game.players[0].health, 100);
        assert_eq!(doom.game.players[0].itemcount, 1);
        assert_eq!(doom.game.players[0].bonuscount, 6);
        assert!(doom.level.mobjs[stim].removed);
        assert_eq!(player_message(&doom, 0), "Picked up a stimpack.");
    }

    #[test]
    fn touch_armor_and_backpack() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let player_mo = add_player(&mut doom);
        let armor = add_special(&mut doom, SpriteNum::Arm1, false);
        touch_special_thing(&mut doom, armor, player_mo);
        assert_eq!(doom.game.players[0].armortype, 1);
        assert_eq!(doom.game.players[0].armorpoints, 100);
        assert_eq!(player_message(&doom, 0), "Picked up the armor.");
        let bpak = add_special(&mut doom, SpriteNum::Bpak, false);
        touch_special_thing(&mut doom, bpak, player_mo);
        assert!(doom.game.players[0].backpack);
        assert_eq!(doom.game.players[0].maxammo, [400, 100, 600, 100]);
        assert_eq!(doom.game.players[0].ammo, [60, 4, 20, 1]);
        assert_eq!(
            player_message(&doom, 0),
            "Picked up a backpack full of ammo!"
        );
    }

    #[test]
    fn touch_card_sets_bonus_twice() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let player_mo = add_player(&mut doom);
        let key = add_special(&mut doom, SpriteNum::Bkey, false);
        touch_special_thing(&mut doom, key, player_mo);
        assert!(doom.game.players[0].cards[CardType::BlueCard.as_usize()]);
        // P_GiveCard sets bonuscount = 6; the touch tail adds 6.
        assert_eq!(doom.game.players[0].bonuscount, 12);
        assert!(doom.level.mobjs[key].removed);
        assert_eq!(player_message(&doom, 0), "Picked up a blue keycard.");
    }

    #[test]
    fn touch_shotgun_gives_weapon() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let player_mo = add_player(&mut doom);
        let shotgun = add_special(&mut doom, SpriteNum::Shot, false);
        touch_special_thing(&mut doom, shotgun, player_mo);
        assert!(doom.game.players[0].weaponowned[WeaponType::Shotgun.as_usize()]);
        assert!(doom.game.players[0].pendingweapon == WeaponType::Shotgun);
        assert_eq!(doom.game.players[0].ammo[AmmoType::Shell.as_usize()], 8);
        assert!(doom.level.mobjs[shotgun].removed);
        assert_eq!(player_message(&doom, 0), "You got the shotgun!");
    }
}
