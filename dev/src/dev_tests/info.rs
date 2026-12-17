    use super::*;
    use crate::fixed::FRACUNIT;

    #[test]
    fn table_lengths_match_info_h() {
        assert_eq!(STATES.len(), NUMSTATES);
        assert_eq!(MOBJINFO.len(), NUMMOBJTYPES);
        assert_eq!(WEAPONINFO.len(), 9);
        assert_eq!(WEAPONINFO.len(), NUMWEAPONS);
        assert_eq!(SPRNAMES.len(), NUMSPRITES);
        assert_eq!(SpriteNum::COUNT, NUMSPRITES);
        assert_eq!(StateNum::COUNT, NUMSTATES);
        assert_eq!(MobjType::COUNT, NUMMOBJTYPES);
        assert_eq!(MobjAction::COUNT, 75);
        assert_eq!(WeaponType::COUNT, 10);
        assert_eq!(AmmoType::COUNT, 5);
        assert_eq!(PowerType::COUNT, 6);
        assert_eq!(CardType::COUNT, 6);
    }

    #[test]
    fn spot_checks_match_info_c() {
        // NOTE: assert! with ==, not assert_eq!: the enums
        // have manual impls and no Debug (no derive).
        // S_PLAY: the player stand state (info.c line 277).
        let play = STATES[StateNum::PLAY as usize];
        assert!(play.sprite == SpriteNum::PLAY);
        assert_eq!(play.frame, 0);
        assert_eq!(play.tics, -1);
        assert!(play.action == MobjAction::NONE);
        assert!(play.next == StateNum::NULL);
        // S_NULL: the first state, all inert.
        let null = STATES[StateNum::NULL as usize];
        assert!(null.sprite == SpriteNum::TROO);
        assert_eq!(null.tics, -1);
        assert!(null.action == MobjAction::NONE);
        // MT_PLAYER: doomednum -1, 100 health (info.c).
        let player = MOBJINFO[MobjType::PLAYER as usize];
        assert_eq!(player.doomednum, -1);
        assert_eq!(player.spawnhealth, 100);
        assert!(player.spawnstate == StateNum::PLAY);
        assert_eq!(player.radius, 16 * FRACUNIT);
        assert_eq!(player.height, 56 * FRACUNIT);
        // Fist takes no ammo; pistol takes clips.
        assert!(WEAPONINFO[WeaponType::FIST as usize].ammo == AmmoType::NOAMMO);
        assert!(WEAPONINFO[WeaponType::PISTOL as usize].ammo == AmmoType::CLIP);
        assert!(WEAPONINFO[WeaponType::BFG as usize].ammo == AmmoType::CELL);
        // The PUNCH states drive the fist animation.
        assert!(STATES[StateNum::PUNCH as usize].action == MobjAction::WEAPONREADY);
        assert!(STATES[StateNum::PUNCHDOWN as usize].action == MobjAction::LOWER);
        assert!(STATES[StateNum::PUNCHUP as usize].action == MobjAction::RAISE);
        assert!(WEAPONINFO[WeaponType::FIST as usize].readystate == StateNum::PUNCH);
        // Sprite names line up with the SPR_* order.
        assert_eq!(SPRNAMES[SpriteNum::TROO as usize], "TROO");
        assert_eq!(SPRNAMES[SpriteNum::PLAY as usize], "PLAY");
        assert_eq!(SPRNAMES[SpriteNum::TLP2 as usize], "TLP2");
    }

    #[test]
    fn from_usize_round_trips() {
        assert!(SpriteNum::from_usize(0) == SpriteNum::TROO);
        assert_eq!(SpriteNum::from_usize(137).as_usize(), 137);
        assert!(SpriteNum::from_usize(9999) == SpriteNum::TROO);
        assert!(StateNum::from_usize(0) == StateNum::NULL);
        assert_eq!(StateNum::from_usize(966).as_usize(), 966);
        assert!(StateNum::from_usize(9999) == StateNum::NULL);
        assert!(MobjType::from_usize(0) == MobjType::PLAYER);
        assert_eq!(MobjType::from_usize(136).as_usize(), 136);
        assert!(MobjType::from_usize(9999) == MobjType::PLAYER);
        assert!(MobjAction::from_usize(0) == MobjAction::NONE);
        assert!(WeaponType::from_usize(9) == WeaponType::NOCHANGE);
        assert!(AmmoType::from_usize(4) == AmmoType::NOAMMO);
        assert!(PowerType::from_usize(5) == PowerType::INFRARED);
        assert!(CardType::from_usize(5) == CardType::REDSKULL);
    }
