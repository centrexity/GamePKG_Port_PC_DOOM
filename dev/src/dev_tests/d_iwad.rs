    use super::*;
    use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};

    fn real_wad() -> Option<Wad> {
        let bytes = read_test_wad()?;
        Some(test_wad_from_bytes(bytes))
    }

    #[test]
    fn registered_wad_identifies_as_doom_registered_19() {
        let wad = match real_wad() {
            Some(w) => w,
            None => return,
        };
        let id = identify_game(&wad).expect("registered WAD identifies");
        assert!(id.mission == GameMission::DOOM);
        assert!(id.mode == GameMode::REGISTERED);
        assert!(id.version == GameVersion::EXEDOOM19);
        assert_eq!(id.description, "DOOM Registered");
        // The WAD has E1M1/E2M1/E3M1 but no E4M1 and no MAP01.
        assert!(wad.find_str("E1M1").is_some());
        assert!(wad.find_str("E3M1").is_some());
        assert!(wad.find_str("E4M1").is_none());
        assert!(wad.find_str("MAP01").is_none());
    }

    #[test]
    fn vanilla_version_code_matches_executable() {
        assert_eq!(vanilla_version_code(GameVersion::EXEDOOM1666), 106);
        assert_eq!(vanilla_version_code(GameVersion::EXEDOOM17), 107);
        assert_eq!(vanilla_version_code(GameVersion::EXEDOOM18), 108);
        assert_eq!(vanilla_version_code(GameVersion::EXEDOOM19), 109);
        assert_eq!(vanilla_version_code(GameVersion::EXEULTIMATE), 109);
        assert_eq!(vanilla_version_code(GameVersion::EXEFINAL), 109);
    }

    #[test]
    fn logical_mission_folds_chex_and_hacx() {
        assert!(logical_mission(GameMission::PACKCHEX) == GameMission::DOOM);
        assert!(logical_mission(GameMission::PACKHACX) == GameMission::DOOM2);
        assert!(logical_mission(GameMission::DOOM) == GameMission::DOOM);
        assert!(logical_mission(GameMission::DOOM2) == GameMission::DOOM2);
        assert!(logical_mission(GameMission::PACKTNT) == GameMission::PACKTNT);
    }

    #[test]
    fn skill_rank_and_raw_round_trip() {
        assert!(Skill::NIGHTMARE > Skill::HARD);
        assert!(Skill::HARD > Skill::MEDIUM);
        assert!(Skill::BABY > Skill::NOITEMS);
        assert_eq!(Skill::from_i32(0).rank(), 0);
        assert!(Skill::from_i32(3) == Skill::HARD);
        assert!(Skill::from_i32(9) == Skill::NIGHTMARE);
        assert!(Skill::from_i32(-1) == Skill::NOITEMS);
        assert_eq!(Skill::HARD.to_raw(), 3);
        assert_eq!(Skill::NIGHTMARE.to_raw(), 4);
    }

    #[test]
    fn game_version_order_matches_d_mode_h() {
        assert!(GameVersion::EXEDOOM12 < GameVersion::EXEDOOM1666);
        assert!(GameVersion::EXEDOOM19 < GameVersion::EXEULTIMATE);
        assert!(GameVersion::EXEULTIMATE < GameVersion::EXEFINAL);
        assert!(GameVersion::EXEFINAL < GameVersion::EXEFINAL2);
    }
