// Sound and music identifiers and tables (sounds.h / sounds.c).
//
// The ids, lump names and priorities are the vanilla tables,
// transcribed into Rust (no C pasted). SfxId values are the
// indices into SFX_INFO and match the sfxenum_t order, so the
// mobjinfo sound fields (plain i32 in info.rs) convert with
// SfxId::from_raw. MusicId values match musicenum_t order.

pub const NUMSFX: usize = 109;
pub const NUMMUSIC: usize = 68;

// Sound-effect identifiers (sfxenum_t order).
pub enum SfxId {
    None,
    Pistol,
    Shotgn,
    Sgcock,
    Dshtgn,
    Dbopn,
    Dbcls,
    Dbload,
    Plasma,
    Bfg,
    Sawup,
    Sawidl,
    Sawful,
    Sawhit,
    Rlaunc,
    Rxplod,
    Firsht,
    Firxpl,
    Pstart,
    Pstop,
    Doropn,
    Dorcls,
    Stnmov,
    Swtchn,
    Swtchx,
    Plpain,
    Dmpain,
    Popain,
    Vipain,
    Mnpain,
    Pepain,
    Slop,
    Itemup,
    Wpnup,
    Oof,
    Telept,
    Posit1,
    Posit2,
    Posit3,
    Bgsit1,
    Bgsit2,
    Sgtsit,
    Cacsit,
    Brssit,
    Cybsit,
    Spisit,
    Bspsit,
    Kntsit,
    Vilsit,
    Mansit,
    Pesit,
    Sklatk,
    Sgtatk,
    Skepch,
    Vilatk,
    Claw,
    Skeswg,
    Pldeth,
    Pdiehi,
    Podth1,
    Podth2,
    Podth3,
    Bgdth1,
    Bgdth2,
    Sgtdth,
    Cacdth,
    Skldth,
    Brsdth,
    Cybdth,
    Spidth,
    Bspdth,
    Vildth,
    Kntdth,
    Pedth,
    Skedth,
    Posact,
    Bgact,
    Dmact,
    Bspact,
    Bspwlk,
    Vilact,
    Noway,
    Barexp,
    Punch,
    Hoof,
    Metal,
    Chgun,
    Tink,
    Bdopn,
    Bdcls,
    Itmbk,
    Flame,
    Flamst,
    Getpow,
    Bospit,
    Boscub,
    Bossit,
    Bospn,
    Bosdth,
    Manatk,
    Mandth,
    Sssit,
    Ssdth,
    Keenpn,
    Keendt,
    Skeact,
    Skesit,
    Skeatk,
    Radio,
}

impl Clone for SfxId {
    fn clone(&self) -> SfxId {
        *self
    }
}

impl Copy for SfxId {}

impl PartialEq for SfxId {
    fn eq(&self, other: &SfxId) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for SfxId {}

impl SfxId {
    pub fn as_usize(&self) -> usize {
        *self as usize
    }

    // Raw i32 (from mobjinfo) -> id; 0 / out of range -> None.
    pub fn from_raw(v: i32) -> SfxId {
        if v > 0 && (v as usize) < NUMSFX {
            SfxId::from_usize(v as usize)
        } else {
            SfxId::None
        }
    }

    pub fn from_usize(v: usize) -> SfxId {
        match v {
            1 => SfxId::Pistol,
            2 => SfxId::Shotgn,
            3 => SfxId::Sgcock,
            4 => SfxId::Dshtgn,
            5 => SfxId::Dbopn,
            6 => SfxId::Dbcls,
            7 => SfxId::Dbload,
            8 => SfxId::Plasma,
            9 => SfxId::Bfg,
            10 => SfxId::Sawup,
            11 => SfxId::Sawidl,
            12 => SfxId::Sawful,
            13 => SfxId::Sawhit,
            14 => SfxId::Rlaunc,
            15 => SfxId::Rxplod,
            16 => SfxId::Firsht,
            17 => SfxId::Firxpl,
            18 => SfxId::Pstart,
            19 => SfxId::Pstop,
            20 => SfxId::Doropn,
            21 => SfxId::Dorcls,
            22 => SfxId::Stnmov,
            23 => SfxId::Swtchn,
            24 => SfxId::Swtchx,
            25 => SfxId::Plpain,
            26 => SfxId::Dmpain,
            27 => SfxId::Popain,
            28 => SfxId::Vipain,
            29 => SfxId::Mnpain,
            30 => SfxId::Pepain,
            31 => SfxId::Slop,
            32 => SfxId::Itemup,
            33 => SfxId::Wpnup,
            34 => SfxId::Oof,
            35 => SfxId::Telept,
            36 => SfxId::Posit1,
            37 => SfxId::Posit2,
            38 => SfxId::Posit3,
            39 => SfxId::Bgsit1,
            40 => SfxId::Bgsit2,
            41 => SfxId::Sgtsit,
            42 => SfxId::Cacsit,
            43 => SfxId::Brssit,
            44 => SfxId::Cybsit,
            45 => SfxId::Spisit,
            46 => SfxId::Bspsit,
            47 => SfxId::Kntsit,
            48 => SfxId::Vilsit,
            49 => SfxId::Mansit,
            50 => SfxId::Pesit,
            51 => SfxId::Sklatk,
            52 => SfxId::Sgtatk,
            53 => SfxId::Skepch,
            54 => SfxId::Vilatk,
            55 => SfxId::Claw,
            56 => SfxId::Skeswg,
            57 => SfxId::Pldeth,
            58 => SfxId::Pdiehi,
            59 => SfxId::Podth1,
            60 => SfxId::Podth2,
            61 => SfxId::Podth3,
            62 => SfxId::Bgdth1,
            63 => SfxId::Bgdth2,
            64 => SfxId::Sgtdth,
            65 => SfxId::Cacdth,
            66 => SfxId::Skldth,
            67 => SfxId::Brsdth,
            68 => SfxId::Cybdth,
            69 => SfxId::Spidth,
            70 => SfxId::Bspdth,
            71 => SfxId::Vildth,
            72 => SfxId::Kntdth,
            73 => SfxId::Pedth,
            74 => SfxId::Skedth,
            75 => SfxId::Posact,
            76 => SfxId::Bgact,
            77 => SfxId::Dmact,
            78 => SfxId::Bspact,
            79 => SfxId::Bspwlk,
            80 => SfxId::Vilact,
            81 => SfxId::Noway,
            82 => SfxId::Barexp,
            83 => SfxId::Punch,
            84 => SfxId::Hoof,
            85 => SfxId::Metal,
            86 => SfxId::Chgun,
            87 => SfxId::Tink,
            88 => SfxId::Bdopn,
            89 => SfxId::Bdcls,
            90 => SfxId::Itmbk,
            91 => SfxId::Flame,
            92 => SfxId::Flamst,
            93 => SfxId::Getpow,
            94 => SfxId::Bospit,
            95 => SfxId::Boscub,
            96 => SfxId::Bossit,
            97 => SfxId::Bospn,
            98 => SfxId::Bosdth,
            99 => SfxId::Manatk,
            100 => SfxId::Mandth,
            101 => SfxId::Sssit,
            102 => SfxId::Ssdth,
            103 => SfxId::Keenpn,
            104 => SfxId::Keendt,
            105 => SfxId::Skeact,
            106 => SfxId::Skesit,
            107 => SfxId::Skeatk,
            108 => SfxId::Radio,
            _ => SfxId::None,
        }
    }
}

// One S_sfx entry: the WAD lump name (without the DS
// prefix), the channel-steal priority, and the link for
// linked sounds (chgun reuses the pistol lump at a higher
// pitch). usefulness / lumpnum / driver data live in the
// SoundSystem cache, not here.
pub struct SfxInfo {
    pub name: &'static str,
    pub priority: i32,
    pub link: Option<SfxId>,
    pub link_pitch: i32,
    pub link_volume: i32,
}

const fn info(name: &'static str, priority: i32) -> SfxInfo {
    SfxInfo {
        name: name,
        priority: priority,
        link: None,
        link_pitch: 0,
        link_volume: 0,
    }
}

pub static SFX_INFO: [SfxInfo; NUMSFX] = [
    info("none", 0),
    info("pistol", 64),
    info("shotgn", 64),
    info("sgcock", 64),
    info("dshtgn", 64),
    info("dbopn", 64),
    info("dbcls", 64),
    info("dbload", 64),
    info("plasma", 64),
    info("bfg", 64),
    info("sawup", 64),
    info("sawidl", 118),
    info("sawful", 64),
    info("sawhit", 64),
    info("rlaunc", 64),
    info("rxplod", 70),
    info("firsht", 70),
    info("firxpl", 70),
    info("pstart", 100),
    info("pstop", 100),
    info("doropn", 100),
    info("dorcls", 100),
    info("stnmov", 119),
    info("swtchn", 78),
    info("swtchx", 78),
    info("plpain", 96),
    info("dmpain", 96),
    info("popain", 96),
    info("vipain", 96),
    info("mnpain", 96),
    info("pepain", 96),
    info("slop", 78),
    info("itemup", 78),
    info("wpnup", 78),
    info("oof", 96),
    info("telept", 32),
    info("posit1", 98),
    info("posit2", 98),
    info("posit3", 98),
    info("bgsit1", 98),
    info("bgsit2", 98),
    info("sgtsit", 98),
    info("cacsit", 98),
    info("brssit", 94),
    info("cybsit", 92),
    info("spisit", 90),
    info("bspsit", 90),
    info("kntsit", 90),
    info("vilsit", 90),
    info("mansit", 90),
    info("pesit", 90),
    info("sklatk", 70),
    info("sgtatk", 70),
    info("skepch", 70),
    info("vilatk", 70),
    info("claw", 70),
    info("skeswg", 70),
    info("pldeth", 32),
    info("pdiehi", 32),
    info("podth1", 70),
    info("podth2", 70),
    info("podth3", 70),
    info("bgdth1", 70),
    info("bgdth2", 70),
    info("sgtdth", 70),
    info("cacdth", 70),
    info("skldth", 70),
    info("brsdth", 32),
    info("cybdth", 32),
    info("spidth", 32),
    info("bspdth", 32),
    info("vildth", 32),
    info("kntdth", 32),
    info("pedth", 32),
    info("skedth", 32),
    info("posact", 120),
    info("bgact", 120),
    info("dmact", 120),
    info("bspact", 100),
    info("bspwlk", 100),
    info("vilact", 100),
    info("noway", 78),
    info("barexp", 60),
    info("punch", 64),
    info("hoof", 70),
    info("metal", 70),
    SfxInfo {
        name: "chgun",
        priority: 64,
        link: Some(SfxId::Pistol),
        link_pitch: 150,
        link_volume: 0,
    },
    info("tink", 60),
    info("bdopn", 100),
    info("bdcls", 100),
    info("itmbk", 100),
    info("flame", 32),
    info("flamst", 32),
    info("getpow", 60),
    info("bospit", 70),
    info("boscub", 70),
    info("bossit", 70),
    info("bospn", 70),
    info("bosdth", 70),
    info("manatk", 70),
    info("mandth", 70),
    info("sssit", 70),
    info("ssdth", 70),
    info("keenpn", 70),
    info("keendt", 70),
    info("skeact", 70),
    info("skesit", 70),
    info("skeatk", 70),
    info("radio", 60),
];

// Music identifiers (musicenum_t order).
pub enum MusicId {
    None,
    E1m1,
    E1m2,
    E1m3,
    E1m4,
    E1m5,
    E1m6,
    E1m7,
    E1m8,
    E1m9,
    E2m1,
    E2m2,
    E2m3,
    E2m4,
    E2m5,
    E2m6,
    E2m7,
    E2m8,
    E2m9,
    E3m1,
    E3m2,
    E3m3,
    E3m4,
    E3m5,
    E3m6,
    E3m7,
    E3m8,
    E3m9,
    Inter,
    Intro,
    Bunny,
    Victor,
    Introa,
    Runnin,
    Stalks,
    Countd,
    Betwee,
    Doom,
    TheDa,
    Shawn,
    Ddtblu,
    InCit,
    Dead,
    Stlks2,
    Theda2,
    Doom2,
    Ddtbl2,
    Runni2,
    Dead2,
    Stlks3,
    Romero,
    Shawn2,
    Messag,
    Count2,
    Ddtbl3,
    Ampie,
    Theda3,
    Adrian,
    Messg2,
    Romer2,
    Tense,
    Shawn3,
    Openin,
    Evil,
    Ultima,
    ReadM,
    Dm2ttl,
    Dm2int,
}

impl Clone for MusicId {
    fn clone(&self) -> MusicId {
        *self
    }
}

impl Copy for MusicId {}

impl PartialEq for MusicId {
    fn eq(&self, other: &MusicId) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for MusicId {}

impl MusicId {
    pub fn as_usize(&self) -> usize {
        *self as usize
    }

    pub fn from_usize(v: usize) -> MusicId {
        match v {
            1 => MusicId::E1m1,
            2 => MusicId::E1m2,
            3 => MusicId::E1m3,
            4 => MusicId::E1m4,
            5 => MusicId::E1m5,
            6 => MusicId::E1m6,
            7 => MusicId::E1m7,
            8 => MusicId::E1m8,
            9 => MusicId::E1m9,
            10 => MusicId::E2m1,
            11 => MusicId::E2m2,
            12 => MusicId::E2m3,
            13 => MusicId::E2m4,
            14 => MusicId::E2m5,
            15 => MusicId::E2m6,
            16 => MusicId::E2m7,
            17 => MusicId::E2m8,
            18 => MusicId::E2m9,
            19 => MusicId::E3m1,
            20 => MusicId::E3m2,
            21 => MusicId::E3m3,
            22 => MusicId::E3m4,
            23 => MusicId::E3m5,
            24 => MusicId::E3m6,
            25 => MusicId::E3m7,
            26 => MusicId::E3m8,
            27 => MusicId::E3m9,
            28 => MusicId::Inter,
            29 => MusicId::Intro,
            30 => MusicId::Bunny,
            31 => MusicId::Victor,
            32 => MusicId::Introa,
            33 => MusicId::Runnin,
            34 => MusicId::Stalks,
            35 => MusicId::Countd,
            36 => MusicId::Betwee,
            37 => MusicId::Doom,
            38 => MusicId::TheDa,
            39 => MusicId::Shawn,
            40 => MusicId::Ddtblu,
            41 => MusicId::InCit,
            42 => MusicId::Dead,
            43 => MusicId::Stlks2,
            44 => MusicId::Theda2,
            45 => MusicId::Doom2,
            46 => MusicId::Ddtbl2,
            47 => MusicId::Runni2,
            48 => MusicId::Dead2,
            49 => MusicId::Stlks3,
            50 => MusicId::Romero,
            51 => MusicId::Shawn2,
            52 => MusicId::Messag,
            53 => MusicId::Count2,
            54 => MusicId::Ddtbl3,
            55 => MusicId::Ampie,
            56 => MusicId::Theda3,
            57 => MusicId::Adrian,
            58 => MusicId::Messg2,
            59 => MusicId::Romer2,
            60 => MusicId::Tense,
            61 => MusicId::Shawn3,
            62 => MusicId::Openin,
            63 => MusicId::Evil,
            64 => MusicId::Ultima,
            65 => MusicId::ReadM,
            66 => MusicId::Dm2ttl,
            67 => MusicId::Dm2int,
            _ => MusicId::None,
        }
    }
}

// S_music names, in MusicId order (index 0 is unused).
pub static MUSIC_NAMES: [&str; NUMMUSIC] = [
    "",
    "e1m1", "e1m2", "e1m3", "e1m4", "e1m5", "e1m6", "e1m7", "e1m8", "e1m9",
    "e2m1", "e2m2", "e2m3", "e2m4", "e2m5", "e2m6", "e2m7", "e2m8", "e2m9",
    "e3m1", "e3m2", "e3m3", "e3m4", "e3m5", "e3m6", "e3m7", "e3m8", "e3m9",
    "inter", "intro", "bunny", "victor", "introa",
    "runnin", "stalks", "countd", "betwee", "doom", "the_da", "shawn",
    "ddtblu", "in_cit", "dead", "stlks2", "theda2", "doom2", "ddtbl2",
    "runni2", "dead2", "stlks3", "romero", "shawn2", "messag", "count2",
    "ddtbl3", "ampie", "theda3", "adrian", "messg2", "romer2", "tense",
    "shawn3", "openin", "evil", "ultima", "read_m", "dm2ttl", "dm2int",
];

// The quit-confirm sounds (m_menu.c quitsounds /
// quitsounds2), picked by (gametic >> 2) & 7.
pub static QUIT_SOUNDS: [SfxId; 8] = [
    SfxId::Pldeth,
    SfxId::Dmpain,
    SfxId::Popain,
    SfxId::Slop,
    SfxId::Telept,
    SfxId::Posit1,
    SfxId::Posit3,
    SfxId::Sgtatk,
];

pub static QUIT_SOUNDS_COMMERCIAL: [SfxId; 8] = [
    SfxId::Vilact,
    SfxId::Getpow,
    SfxId::Boscub,
    SfxId::Slop,
    SfxId::Skeswg,
    SfxId::Kntdth,
    SfxId::Bspact,
    SfxId::Sgtatk,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sfx_table_shape() {
        assert_eq!(SFX_INFO.len(), NUMSFX);
        assert_eq!(SFX_INFO[SfxId::Pistol.as_usize()].name, "pistol");
        assert_eq!(SFX_INFO[SfxId::Pistol.as_usize()].priority, 64);
        assert_eq!(SFX_INFO[SfxId::Sawidl.as_usize()].priority, 118);
        assert_eq!(SFX_INFO[SfxId::Stnmov.as_usize()].priority, 119);
        assert_eq!(SFX_INFO[SfxId::Posact.as_usize()].priority, 120);
        assert_eq!(SFX_INFO[SfxId::Telept.as_usize()].priority, 32);
        let chgun = &SFX_INFO[SfxId::Chgun.as_usize()];
        assert_eq!(chgun.link.map(|l| l.as_usize()), Some(SfxId::Pistol.as_usize()));
        assert_eq!(chgun.link_pitch, 150);
        assert_eq!(SFX_INFO[SfxId::None.as_usize()].priority, 0);
        assert_eq!(SfxId::from_raw(0).as_usize(), SfxId::None.as_usize());
        assert_eq!(SfxId::from_raw(1).as_usize(), SfxId::Pistol.as_usize());
        assert_eq!(SfxId::from_raw(108).as_usize(), SfxId::Radio.as_usize());
        assert_eq!(SfxId::from_raw(109).as_usize(), SfxId::None.as_usize());
        assert_eq!(SfxId::from_raw(-5).as_usize(), SfxId::None.as_usize());
    }

    #[test]
    fn music_table_shape() {
        assert_eq!(MUSIC_NAMES.len(), NUMMUSIC);
        assert_eq!(MUSIC_NAMES[MusicId::E1m1.as_usize()], "e1m1");
        assert_eq!(MUSIC_NAMES[MusicId::Intro.as_usize()], "intro");
        assert_eq!(MUSIC_NAMES[MusicId::Introa.as_usize()], "introa");
        assert_eq!(MUSIC_NAMES[MusicId::Dm2int.as_usize()], "dm2int");
        assert_eq!(MusicId::from_usize(29).as_usize(), MusicId::Intro.as_usize());
        assert_eq!(MusicId::from_usize(68).as_usize(), MusicId::None.as_usize());
        assert_eq!(QUIT_SOUNDS[0].as_usize(), SfxId::Pldeth.as_usize());
        assert_eq!(QUIT_SOUNDS_COMMERCIAL[1].as_usize(), SfxId::Getpow.as_usize());
    }
}
