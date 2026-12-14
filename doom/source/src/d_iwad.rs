// IWAD identification and game version (d_iwad.c, d_mode.c,
// D_IdentifyVersion / D_SetGameDescription / InitGameVersion
// in d_main.c).
//
// The guest has no filename to identify by (the WAD arrives
// through a ROM grant), so identification is by lump contents
// only: MAP01 means Doom 2, E1M1 means Doom 1. The game mode
// then follows from which episode maps are present, exactly
// as D_IdentifyVersion does it.
//
// No derives in the guest: the enums below carry manual
// Clone / Copy / PartialEq / Eq impls, and GameVersion also
// PartialOrd / Ord by its declaration order (the C enum order
// in d_mode.h, which the version comparisons rely on).

use crate::wad::Wad;

// The "mission" controls what game we are playing (d_mode.h).
pub enum GameMission {
    Doom,
    Doom2,
    PackTnt,
    PackPlut,
    PackChex,
    PackHacx,
    None,
}

impl Clone for GameMission {
    fn clone(&self) -> GameMission {
        *self
    }
}

impl Copy for GameMission {}

impl PartialEq for GameMission {
    fn eq(&self, other: &GameMission) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for GameMission {}

// The "mode": shareware vs. registered etc. (d_mode.h).
pub enum GameMode {
    Shareware,
    Registered,
    Commercial,
    Retail,
    Indetermined,
}

impl Clone for GameMode {
    fn clone(&self) -> GameMode {
        *self
    }
}

impl Copy for GameMode {}

impl PartialEq for GameMode {
    fn eq(&self, other: &GameMode) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for GameMode {}

// What version of the executable we emulate (d_mode.h).
// Declaration order is the comparison order: exe_doom_1_2 <
// exe_doom_1_666 < ... < exe_ultimate < exe_final.
pub enum GameVersion {
    ExeDoom12,
    ExeDoom1666,
    ExeDoom17,
    ExeDoom18,
    ExeDoom19,
    ExeHacx,
    ExeUltimate,
    ExeFinal,
    ExeFinal2,
    ExeChex,
}

impl Clone for GameVersion {
    fn clone(&self) -> GameVersion {
        *self
    }
}

impl Copy for GameVersion {}

impl PartialEq for GameVersion {
    fn eq(&self, other: &GameVersion) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for GameVersion {}

impl PartialOrd for GameVersion {
    fn partial_cmp(&self, other: &GameVersion) -> Option<std::cmp::Ordering> {
        Some((*self as u8).cmp(&(*other as u8)))
    }
}

impl Ord for GameVersion {
    fn cmp(&self, other: &GameVersion) -> std::cmp::Ordering {
        (*self as u8).cmp(&(*other as u8))
    }
}

// Skill level (d_mode.h). sk_noitems is -1, the "-skill 0" hack.
pub enum Skill {
    NoItems,
    Baby,
    Easy,
    Medium,
    Hard,
    Nightmare,
}

impl Clone for Skill {
    fn clone(&self) -> Skill {
        *self
    }
}

impl Copy for Skill {}

impl PartialEq for Skill {
    fn eq(&self, other: &Skill) -> bool {
        self.rank() == other.rank()
    }
}

impl Eq for Skill {}

// Manual Debug (no #[derive] in the guest): assert_eq in
// tests needs it.
impl std::fmt::Debug for Skill {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Skill::NoItems => "NoItems",
            Skill::Baby => "Baby",
            Skill::Easy => "Easy",
            Skill::Medium => "Medium",
            Skill::Hard => "Hard",
            Skill::Nightmare => "Nightmare",
        };
        f.write_str(name)
    }
}

impl PartialOrd for Skill {
    fn partial_cmp(&self, other: &Skill) -> Option<std::cmp::Ordering> {
        Some(self.rank().cmp(&other.rank()))
    }
}

impl Ord for Skill {
    fn cmp(&self, other: &Skill) -> std::cmp::Ordering {
        self.rank().cmp(&other.rank())
    }
}

impl Skill {
    // Rank for ordering: NoItems is -1, Baby 0 .. Nightmare 4.
    pub fn rank(&self) -> i32 {
        match self {
            Skill::NoItems => -1,
            Skill::Baby => 0,
            Skill::Easy => 1,
            Skill::Medium => 2,
            Skill::Hard => 3,
            Skill::Nightmare => 4,
        }
    }

    // From a raw value (a demo header byte, or a menu choice
    // index). Values above Nightmare clamp to Nightmare, as
    // G_InitNew does; values below Baby clamp to Baby except
    // -1, which is NoItems.
    pub fn from_raw(value: i32) -> Skill {
        if value <= -1 {
            Skill::NoItems
        } else if value <= 0 {
            Skill::Baby
        } else if value == 1 {
            Skill::Easy
        } else if value == 2 {
            Skill::Medium
        } else if value == 3 {
            Skill::Hard
        } else {
            Skill::Nightmare
        }
    }

    // The skill as the demo header / savegame stores it.
    pub fn to_raw(&self) -> u8 {
        match self {
            Skill::NoItems => 0,
            Skill::Baby => 0,
            Skill::Easy => 1,
            Skill::Medium => 2,
            Skill::Hard => 3,
            Skill::Nightmare => 4,
        }
    }
}

// Everything D_IdentifyVersion + D_SetGameDescription +
// InitGameVersion determine about the loaded IWAD.
pub struct GameIdentity {
    pub mission: GameMission,
    pub mode: GameMode,
    pub version: GameVersion,
    pub description: &'static str,
}

// 'gamemission' can be pack_chex or pack_hacx, but these are
// just modified versions of doom and doom2 (doomstat.h
// logical_gamemission).
pub fn logical_mission(mission: GameMission) -> GameMission {
    match mission {
        GameMission::PackChex => GameMission::Doom,
        GameMission::PackHacx => GameMission::Doom2,
        m => m,
    }
}

// D_IdentifyVersion: mission from lump contents, mode from the
// episode maps present. None when the WAD holds neither MAP01
// nor E1M1 ("Unknown or invalid IWAD file.").
pub fn identify(wad: &Wad) -> Option<(GameMission, GameMode)> {
    let mission: GameMission;
    if wad.find_str("MAP01").is_some() {
        mission = GameMission::Doom2;
    } else if wad.find_str("E1M1").is_some() {
        mission = GameMission::Doom;
    } else {
        return None;
    }
    let mode: GameMode;
    if logical_mission(mission) == GameMission::Doom {
        if wad.find_str("E4M1").is_some() {
            mode = GameMode::Retail;
        } else if wad.find_str("E3M1").is_some() {
            mode = GameMode::Registered;
        } else {
            mode = GameMode::Shareware;
        }
    } else {
        mode = GameMode::Commercial;
    }
    Some((mission, mode))
}

// InitGameVersion, auto-detect only (the guest has no
// -gameversion argument): chex/hacx by mission, shareware /
// registered -> 1.9, retail -> ultimate, commercial doom2 ->
// 1.9, commercial tnt/plut -> final. Returns the version and
// the possibly adjusted (mission, mode): a version below
// ultimate cannot be retail, and a version below final cannot
// be a Final Doom mission pack (both adjustments are no-ops
// for the auto-detected values, but they are the behaviour).
pub fn init_game_version(
    mission: GameMission,
    mode: GameMode,
) -> (GameMission, GameMode, GameVersion) {
    let mut mission = mission;
    let mut mode = mode;
    let version: GameVersion;
    if mission == GameMission::PackChex {
        version = GameVersion::ExeChex;
    } else if mission == GameMission::PackHacx {
        version = GameVersion::ExeHacx;
    } else if mode == GameMode::Shareware || mode == GameMode::Registered {
        version = GameVersion::ExeDoom19;
    } else if mode == GameMode::Retail {
        version = GameVersion::ExeUltimate;
    } else if mode == GameMode::Commercial {
        if mission == GameMission::Doom2 {
            version = GameVersion::ExeDoom19;
        } else {
            version = GameVersion::ExeFinal;
        }
    } else {
        version = GameVersion::ExeDoom19;
    }
    if version < GameVersion::ExeUltimate && mode == GameMode::Retail {
        mode = GameMode::Registered;
    }
    if version < GameVersion::ExeFinal
        && mode == GameMode::Commercial
        && (mission == GameMission::PackTnt || mission == GameMission::PackPlut)
    {
        mission = GameMission::Doom2;
    }
    (mission, mode, version)
}

// D_SetGameDescription: the startup banner name. DeHackEd
// banner replacement is out of scope (no DeHackEd), so the
// plain names are returned. FREEDOOM / FREEDM lumps mean a
// Freedoom IWAD.
pub fn game_description(mission: GameMission, mode: GameMode, wad: &Wad) -> &'static str {
    let is_freedoom = wad.find_str("FREEDOOM").is_some();
    let is_freedm = wad.find_str("FREEDM").is_some();
    if logical_mission(mission) == GameMission::Doom {
        if is_freedoom {
            "Freedoom: Phase 1"
        } else if mode == GameMode::Retail {
            "The Ultimate DOOM"
        } else if mode == GameMode::Registered {
            "DOOM Registered"
        } else if mode == GameMode::Shareware {
            "DOOM Shareware"
        } else {
            "Unknown"
        }
    } else {
        if is_freedoom {
            if is_freedm {
                "FreeDM"
            } else {
                "Freedoom: Phase 2"
            }
        } else if mission == GameMission::Doom2 {
            "DOOM 2: Hell on Earth"
        } else if mission == GameMission::PackPlut {
            "DOOM 2: Plutonia Experiment"
        } else if mission == GameMission::PackTnt {
            "DOOM 2: TNT - Evilution"
        } else {
            "Unknown"
        }
    }
}

// Identify the loaded WAD end to end: mission, mode, version,
// description. None when the WAD is not a DOOM IWAD.
pub fn identify_game(wad: &Wad) -> Option<GameIdentity> {
    let (mission, mode) = match identify(wad) {
        Some(m) => m,
        None => return None,
    };
    let (mission, mode, version) = init_game_version(mission, mode);
    let description = game_description(mission, mode, wad);
    Some(GameIdentity {
        mission: mission,
        mode: mode,
        version: version,
        description: description,
    })
}

// G_VanillaVersionCode: the demo version byte for the
// emulated executable. 1.666 -> 106, 1.7 -> 107, 1.8 -> 108,
// 1.9 and all later variants -> 109.
pub fn vanilla_version_code(version: GameVersion) -> u8 {
    match version {
        GameVersion::ExeDoom1666 => 106,
        GameVersion::ExeDoom17 => 107,
        GameVersion::ExeDoom18 => 108,
        _ => 109,
    }
}

// DOOM_191_VERSION (doomdef.h): the cph "v1.91" longtics demo
// version byte.
pub const DOOM_191_VERSION: u8 = 111;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{read_test_wad, test_wad_from_bytes};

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
        assert!(id.mission == GameMission::Doom);
        assert!(id.mode == GameMode::Registered);
        assert!(id.version == GameVersion::ExeDoom19);
        assert_eq!(id.description, "DOOM Registered");
        // The WAD has E1M1/E2M1/E3M1 but no E4M1 and no MAP01.
        assert!(wad.find_str("E1M1").is_some());
        assert!(wad.find_str("E3M1").is_some());
        assert!(wad.find_str("E4M1").is_none());
        assert!(wad.find_str("MAP01").is_none());
    }

    #[test]
    fn vanilla_version_code_matches_executable() {
        assert_eq!(vanilla_version_code(GameVersion::ExeDoom1666), 106);
        assert_eq!(vanilla_version_code(GameVersion::ExeDoom17), 107);
        assert_eq!(vanilla_version_code(GameVersion::ExeDoom18), 108);
        assert_eq!(vanilla_version_code(GameVersion::ExeDoom19), 109);
        assert_eq!(vanilla_version_code(GameVersion::ExeUltimate), 109);
        assert_eq!(vanilla_version_code(GameVersion::ExeFinal), 109);
    }

    #[test]
    fn logical_mission_folds_chex_and_hacx() {
        assert!(logical_mission(GameMission::PackChex) == GameMission::Doom);
        assert!(logical_mission(GameMission::PackHacx) == GameMission::Doom2);
        assert!(logical_mission(GameMission::Doom) == GameMission::Doom);
        assert!(logical_mission(GameMission::Doom2) == GameMission::Doom2);
        assert!(logical_mission(GameMission::PackTnt) == GameMission::PackTnt);
    }

    #[test]
    fn skill_rank_and_raw_round_trip() {
        assert!(Skill::Nightmare > Skill::Hard);
        assert!(Skill::Hard > Skill::Medium);
        assert!(Skill::Baby > Skill::NoItems);
        assert_eq!(Skill::from_raw(0).rank(), 0);
        assert!(Skill::from_raw(3) == Skill::Hard);
        assert!(Skill::from_raw(9) == Skill::Nightmare);
        assert!(Skill::from_raw(-1) == Skill::NoItems);
        assert_eq!(Skill::Hard.to_raw(), 3);
        assert_eq!(Skill::Nightmare.to_raw(), 4);
    }

    #[test]
    fn game_version_order_matches_d_mode_h() {
        assert!(GameVersion::ExeDoom12 < GameVersion::ExeDoom1666);
        assert!(GameVersion::ExeDoom19 < GameVersion::ExeUltimate);
        assert!(GameVersion::ExeUltimate < GameVersion::ExeFinal);
        assert!(GameVersion::ExeFinal < GameVersion::ExeFinal2);
    }
}
