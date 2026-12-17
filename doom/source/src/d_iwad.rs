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
    DOOM,
    DOOM2,
    PACKTNT,
    PACKPLUT,
    PACKCHEX,
    PACKHACX,
    NONE,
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
    SHAREWARE,
    REGISTERED,
    COMMERCIAL,
    RETAIL,
    INDETERMINED,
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
    EXEDOOM12,
    EXEDOOM1666,
    EXEDOOM17,
    EXEDOOM18,
    EXEDOOM19,
    EXEHACX,
    EXEULTIMATE,
    EXEFINAL,
    EXEFINAL2,
    EXECHEX,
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
    NOITEMS,
    BABY,
    EASY,
    MEDIUM,
    HARD,
    NIGHTMARE,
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
            Skill::NOITEMS => -1,
            Skill::BABY => 0,
            Skill::EASY => 1,
            Skill::MEDIUM => 2,
            Skill::HARD => 3,
            Skill::NIGHTMARE => 4,
        }
    }

    // From a raw value (a demo header byte, or a menu choice
    // index). Values above Nightmare clamp to Nightmare, as
    // G_InitNew does; values below Baby clamp to Baby except
    // -1, which is NoItems.
    pub fn from_i32(value: i32) -> Skill {
        if value <= -1 {
            Skill::NOITEMS
        } else if value <= 0 {
            Skill::BABY
        } else if value == 1 {
            Skill::EASY
        } else if value == 2 {
            Skill::MEDIUM
        } else if value == 3 {
            Skill::HARD
        } else {
            Skill::NIGHTMARE
        }
    }

    // The skill as the demo header / savegame stores it.
    pub fn to_raw(&self) -> u8 {
        match self {
            Skill::NOITEMS => 0,
            Skill::BABY => 0,
            Skill::EASY => 1,
            Skill::MEDIUM => 2,
            Skill::HARD => 3,
            Skill::NIGHTMARE => 4,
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
        GameMission::PACKCHEX => GameMission::DOOM,
        GameMission::PACKHACX => GameMission::DOOM2,
        m => m,
    }
}

// D_IdentifyVersion: mission from lump contents, mode from the
// episode maps present. None when the WAD holds neither MAP01
// nor E1M1 ("Unknown or invalid IWAD file.").
pub fn identify(wad: &Wad) -> Option<(GameMission, GameMode)> {
    let mission: GameMission;
    if wad.find_str("MAP01").is_some() {
        mission = GameMission::DOOM2;
    } else if wad.find_str("E1M1").is_some() {
        mission = GameMission::DOOM;
    } else {
        return None;
    }
    let mode: GameMode;
    if logical_mission(mission) == GameMission::DOOM {
        if wad.find_str("E4M1").is_some() {
            mode = GameMode::RETAIL;
        } else if wad.find_str("E3M1").is_some() {
            mode = GameMode::REGISTERED;
        } else {
            mode = GameMode::SHAREWARE;
        }
    } else {
        mode = GameMode::COMMERCIAL;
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
    if mission == GameMission::PACKCHEX {
        version = GameVersion::EXECHEX;
    } else if mission == GameMission::PACKHACX {
        version = GameVersion::EXEHACX;
    } else if mode == GameMode::SHAREWARE || mode == GameMode::REGISTERED {
        version = GameVersion::EXEDOOM19;
    } else if mode == GameMode::RETAIL {
        version = GameVersion::EXEULTIMATE;
    } else if mode == GameMode::COMMERCIAL {
        if mission == GameMission::DOOM2 {
            version = GameVersion::EXEDOOM19;
        } else {
            version = GameVersion::EXEFINAL;
        }
    } else {
        version = GameVersion::EXEDOOM19;
    }
    if version < GameVersion::EXEULTIMATE && mode == GameMode::RETAIL {
        mode = GameMode::REGISTERED;
    }
    if version < GameVersion::EXEFINAL
        && mode == GameMode::COMMERCIAL
        && (mission == GameMission::PACKTNT || mission == GameMission::PACKPLUT)
    {
        mission = GameMission::DOOM2;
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
    if logical_mission(mission) == GameMission::DOOM {
        if is_freedoom {
            "Freedoom: Phase 1"
        } else if mode == GameMode::RETAIL {
            "The Ultimate DOOM"
        } else if mode == GameMode::REGISTERED {
            "DOOM Registered"
        } else if mode == GameMode::SHAREWARE {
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
        } else if mission == GameMission::DOOM2 {
            "DOOM 2: Hell on Earth"
        } else if mission == GameMission::PACKPLUT {
            "DOOM 2: Plutonia Experiment"
        } else if mission == GameMission::PACKTNT {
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
        GameVersion::EXEDOOM1666 => 106,
        GameVersion::EXEDOOM17 => 107,
        GameVersion::EXEDOOM18 => 108,
        _ => 109,
    }
}

// DOOM_191_VERSION (doomdef.h): the cph "v1.91" longtics demo
// version byte.
pub const DOOM_191_VERSION: u8 = 111;
