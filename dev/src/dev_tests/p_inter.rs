    use super::*;
    use crate::doom::Doom;
    use crate::p_mobj::{Mobj, MF_SPECIAL};
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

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
        doom.game.skill = Skill::MEDIUM;
        let info = MOBJINFO[MobjType::PLAYER.as_usize()];
        let mut mo = Mobj::new();
        mo.mobj_type = MobjType::PLAYER;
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
        p.readyweapon = WeaponType::PISTOL;
        p.pendingweapon = WeaponType::NOCHANGE;
        p.weaponowned = [false; 9];
        p.weaponowned[WeaponType::FIST.as_usize()] = true;
        p.weaponowned[WeaponType::PISTOL.as_usize()] = true;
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
        p.state = PlayerState::LIVE;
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
        assert!(give_ammo(&mut doom, 0, AmmoType::CLIP, 5));
        assert_eq!(doom.game.players[0].ammo[AmmoType::CLIP.as_usize()], 100);
        assert!(give_ammo(&mut doom, 0, AmmoType::CLIP, 5));
        assert_eq!(doom.game.players[0].ammo[AmmoType::CLIP.as_usize()], 150);
        assert!(give_ammo(&mut doom, 0, AmmoType::CLIP, 5));
        assert_eq!(doom.game.players[0].ammo[AmmoType::CLIP.as_usize()], 200);
        assert!(!give_ammo(&mut doom, 0, AmmoType::CLIP, 1));
        assert!(!give_ammo(&mut doom, 0, AmmoType::NOAMMO, 1));
    }

    #[test]
    fn give_ammo_half_clip_and_baby_doubling() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        add_player(&mut doom);
        doom.game.skill = Skill::BABY;
        doom.game.players[0].readyweapon = WeaponType::FIST;
        doom.game.players[0].ammo[AmmoType::CLIP.as_usize()] = 0;
        // One clip load, doubled in trainer mode: 20.
        assert!(give_ammo(&mut doom, 0, AmmoType::CLIP, 1));
        assert_eq!(doom.game.players[0].ammo[AmmoType::CLIP.as_usize()], 20);
        // Down to zero before, so a weapon is selected: Fist
        // with no chaingun owned falls back to the pistol.
        assert!(doom.game.players[0].pendingweapon == WeaponType::PISTOL);
        // Half a clip load, doubled: 10.
        assert!(give_ammo(&mut doom, 0, AmmoType::CLIP, 0));
        assert_eq!(doom.game.players[0].ammo[AmmoType::CLIP.as_usize()], 30);
    }

    #[test]
    fn give_weapon_found_and_dropped() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        add_player(&mut doom);
        // Fist is NoAmmo and already owned: nothing given.
        assert!(!give_weapon(&mut doom, 0, WeaponType::FIST, false));
        // Found shotgun: two clip loads of shells.
        assert!(give_weapon(&mut doom, 0, WeaponType::SHOTGUN, false));
        assert!(doom.game.players[0].weaponowned[WeaponType::SHOTGUN.as_usize()]);
        assert!(doom.game.players[0].pendingweapon == WeaponType::SHOTGUN);
        assert_eq!(doom.game.players[0].ammo[AmmoType::SHELL.as_usize()], 8);
        // Dropped chaingun: one clip load of bullets.
        assert!(give_weapon(&mut doom, 0, WeaponType::CHAINGUN, true));
        assert_eq!(doom.game.players[0].ammo[AmmoType::CLIP.as_usize()], 60);
    }

    #[test]
    fn damage_mobj_reduces_health_and_pain() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        let monster = add_monster(&mut doom, MobjType::POSSESSED);
        // First P_Random is RNDTABLE[1] = 8 < painchance 200,
        // so pain triggers deterministically.
        damage_mobj(&mut doom, monster, None, None, 5);
        assert_eq!(doom.level.mobjs[monster].health, 15);
        assert!(doom.level.mobjs[monster].state == StateNum::POSSPAIN);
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
        let monster = add_monster(&mut doom, MobjType::POSSESSED);
        damage_mobj(&mut doom, monster, None, Some(player_mo), 25);
        assert!(doom.level.mobjs[monster].health <= 0);
        assert!(doom.level.mobjs[monster].state == StateNum::POSSDIE1);
        assert_ne!(doom.level.mobjs[monster].flags & MF_CORPSE, 0);
        assert_eq!(doom.game.players[0].killcount, 1);
        // The dropped clip is the last mobj spawned.
        let last = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[last].mobj_type == MobjType::CLIP);
        assert_ne!(doom.level.mobjs[last].flags & MF_DROPPED, 0);
    }

    #[test]
    fn kill_mobj_direct_counts_and_drops() {
        let mut doom = match test_doom() {
            Some(d) => d,
            None => return,
        };
        add_player(&mut doom);
        let monster = add_monster(&mut doom, MobjType::POSSESSED);
        let height = doom.level.mobjs[monster].height;
        kill_mobj(&mut doom, None, monster);
        // No source and no netgame: players[0] counts it.
        assert_eq!(doom.game.players[0].killcount, 1);
        assert_eq!(doom.level.mobjs[monster].height, height >> 2);
        assert_ne!(doom.level.mobjs[monster].flags & MF_CORPSE, 0);
        assert_eq!(doom.level.mobjs[monster].flags & MF_SHOOTABLE, 0);
        let last = doom.level.mobjs.len() - 1;
        assert!(doom.level.mobjs[last].mobj_type == MobjType::CLIP);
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
        assert!(doom.level.mobjs[player_mo].state == StateNum::PLAYPAIN);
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
        let stim = add_special(&mut doom, SpriteNum::STIM, false);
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
        let armor = add_special(&mut doom, SpriteNum::ARM1, false);
        touch_special_thing(&mut doom, armor, player_mo);
        assert_eq!(doom.game.players[0].armortype, 1);
        assert_eq!(doom.game.players[0].armorpoints, 100);
        assert_eq!(player_message(&doom, 0), "Picked up the armor.");
        let bpak = add_special(&mut doom, SpriteNum::BPAK, false);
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
        let key = add_special(&mut doom, SpriteNum::BKEY, false);
        touch_special_thing(&mut doom, key, player_mo);
        assert!(doom.game.players[0].cards[CardType::BLUECARD.as_usize()]);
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
        let shotgun = add_special(&mut doom, SpriteNum::SHOT, false);
        touch_special_thing(&mut doom, shotgun, player_mo);
        assert!(doom.game.players[0].weaponowned[WeaponType::SHOTGUN.as_usize()]);
        assert!(doom.game.players[0].pendingweapon == WeaponType::SHOTGUN);
        assert_eq!(doom.game.players[0].ammo[AmmoType::SHELL.as_usize()], 8);
        assert!(doom.level.mobjs[shotgun].removed);
        assert_eq!(player_message(&doom, 0), "You got the shotgun!");
    }
