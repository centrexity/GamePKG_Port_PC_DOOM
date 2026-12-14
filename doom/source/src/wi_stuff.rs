// wi_stuff.c — the level-end intermission screens.
//
// Single-player states: StatCount (kills/items/secrets
// counted up by 2 per tic, then time/par by 3, with a
// pause between sections; attack/use edges accelerate) ->
// ShowNextLoc (the world map with splats and the flashing
// "you are here" pointer, SHOWNEXTLOCDELAY*35 tics) ->
// NoState (10 tics) -> G_WorldDone. Commercial games skip
// ShowNextLoc. Deathmatch / netgame stats are not needed
// (the guest never runs a netgame) and are not built.
//
// The animated background (WIA{epsd}{anim}{frame} patches
// on the WIMAP{epsd} map) runs on bcnt with M_Random —
// the same stream vanilla uses, separate from P_Random,
// so it cannot desync demos.

use crate::d_iwad::GameMode;
use crate::doom::Doom;
use crate::g_game::{GameState, BT_ATTACK, BT_USE, TICRATE};
use crate::sounds::{MusicId, SfxId};
use crate::v_video;
use crate::wad::Wad;

pub const WI_TITLEY: i32 = 2;
pub const SP_STATSX: i32 = 50;
pub const SP_STATSY: i32 = 50;
pub const SP_TIMEX: i32 = 16;
pub const SP_TIMEY: i32 = 200 - 32;
pub const SHOWNEXTLOCDELAY: i32 = 4;

// DOOM par times (g_game.c pars[4][10]); episode 4 has no
// par time, so vanilla overflows into cpars[gamemap].
pub const PARS: [[i32; 10]; 4] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 30, 75, 120, 90, 165, 180, 180, 30, 165],
    [0, 90, 90, 90, 120, 90, 360, 240, 30, 170],
    [0, 90, 45, 90, 150, 90, 90, 165, 30, 135],
];
pub const CPARS: [i32; 32] = [
    30, 90, 120, 120, 90, 150, 120, 120, 270, 90, 210, 150, 150, 150, 210, 150, 420, 150, 210,
    150, 240, 150, 180, 150, 150, 300, 330, 420, 300, 180, 120, 30,
];

// Level-node locations on the world map (wi_stuff.c
// lnodes[episode][map]).
pub const LNODES: [[(i32, i32); 9]; 3] = [
    [
        (185, 164),
        (148, 143),
        (69, 122),
        (209, 102),
        (116, 89),
        (166, 55),
        (71, 56),
        (135, 29),
        (71, 24),
    ],
    [
        (254, 25),
        (97, 50),
        (188, 64),
        (128, 78),
        (214, 92),
        (133, 130),
        (208, 136),
        (148, 140),
        (235, 158),
    ],
    [
        (156, 168),
        (48, 154),
        (174, 95),
        (265, 75),
        (130, 48),
        (279, 23),
        (198, 48),
        (140, 25),
        (281, 136),
    ],
];

// Animation table (wi_stuff.c epsd{0,1,2}animinfo): kind,
// period, frames, location, data1 (LEVEL: the level index
// the anim belongs to).
// Manual Clone/Copy/PartialEq (no #[derive] in the guest).
pub enum AnimKind {
    Always,
    Random,
    Level,
}

impl Clone for AnimKind {
    fn clone(&self) -> AnimKind {
        *self
    }
}

impl Copy for AnimKind {}

impl PartialEq for AnimKind {
    fn eq(&self, other: &AnimKind) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for AnimKind {}

pub struct AnimDef {
    pub kind: AnimKind,
    pub period: i32,
    pub nanims: i32,
    pub x: i32,
    pub y: i32,
    pub data1: i32,
}

impl Clone for AnimDef {
    fn clone(&self) -> AnimDef {
        *self
    }
}

impl Copy for AnimDef {}

pub const EPSD0_ANIMS: [AnimDef; 10] = [
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 224, y: 104, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 184, y: 160, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 112, y: 136, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 72, y: 112, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 88, y: 96, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 64, y: 48, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 192, y: 40, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 136, y: 16, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 80, y: 16, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 64, y: 24, data1: 0 },
];

pub const EPSD1_ANIMS: [AnimDef; 9] = [
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 1, x: 128, y: 136, data1: 1 },
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 1, x: 128, y: 136, data1: 2 },
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 1, x: 128, y: 136, data1: 3 },
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 1, x: 128, y: 136, data1: 4 },
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 1, x: 128, y: 136, data1: 5 },
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 1, x: 128, y: 136, data1: 6 },
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 1, x: 128, y: 136, data1: 7 },
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 3, x: 192, y: 144, data1: 8 },
    AnimDef { kind: AnimKind::Level, period: 11, nanims: 1, x: 128, y: 136, data1: 8 },
];

pub const EPSD2_ANIMS: [AnimDef; 6] = [
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 104, y: 168, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 40, y: 136, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 160, y: 96, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 104, y: 80, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 11, nanims: 3, x: 120, y: 32, data1: 0 },
    AnimDef { kind: AnimKind::Always, period: 8, nanims: 3, x: 40, y: 0, data1: 0 },
];

// wbstartstruct_t (d_player.h): what G_DoCompleted hands
// WI_Start.
pub struct WbPlayer {
    pub in_game: bool,
    pub skills: i32,
    pub sitems: i32,
    pub ssecret: i32,
    pub stime: i32,
    pub frags: [i32; 4],
}

impl WbPlayer {
    pub fn new() -> WbPlayer {
        WbPlayer {
            in_game: false,
            skills: 0,
            sitems: 0,
            ssecret: 0,
            stime: 0,
            frags: [0; 4],
        }
    }
}

pub struct WbStart {
    pub didsecret: bool,
    pub epsd: i32,
    pub last: i32,
    pub next: i32,
    pub maxkills: i32,
    pub maxitems: i32,
    pub maxsecret: i32,
    pub maxfrags: i32,
    pub partime: i32,
    pub pnum: usize,
    pub plyr: [WbPlayer; 4],
}

impl WbStart {
    pub fn new() -> WbStart {
        WbStart {
            didsecret: false,
            epsd: 0,
            last: 0,
            next: 0,
            maxkills: 1,
            maxitems: 1,
            maxsecret: 1,
            maxfrags: 0,
            partime: 0,
            pnum: 0,
            plyr: [
                WbPlayer::new(),
                WbPlayer::new(),
                WbPlayer::new(),
                WbPlayer::new(),
            ],
        }
    }
}

// Manual Clone/Copy/PartialEq/Debug (no #[derive] in
// the guest).
pub enum WiState {
    StatCount,
    ShowNextLoc,
    NoState,
}

impl Clone for WiState {
    fn clone(&self) -> WiState {
        *self
    }
}

impl Copy for WiState {}

impl PartialEq for WiState {
    fn eq(&self, other: &WiState) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for WiState {}

impl std::fmt::Debug for WiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            WiState::StatCount => "StatCount",
            WiState::ShowNextLoc => "ShowNextLoc",
            WiState::NoState => "NoState",
        };
        f.write_str(name)
    }
}

pub struct Anim {
    pub def: AnimDef,
    pub patches: [Option<usize>; 3],
    pub nexttic: i32,
    pub ctr: i32,
}

impl Anim {
    pub fn new(def: AnimDef) -> Anim {
        Anim {
            def: def,
            patches: [None; 3],
            nexttic: 0,
            ctr: -1,
        }
    }
}

// The intermission (wi_stuff.c statics).
pub struct Intermission {
    pub wbs: WbStart,
    pub state: WiState,
    pub acceleratestage: i32,
    pub cnt: i32,
    pub bcnt: i32,
    pub sp_state: i32,
    pub cnt_kills: i32,
    pub cnt_items: i32,
    pub cnt_secret: i32,
    pub cnt_time: i32,
    pub cnt_par: i32,
    pub cnt_pause: i32,
    pub snl_pointeron: bool,
    pub me: usize,
    pub background: Option<usize>,
    pub lnames: [Option<usize>; 9],
    pub yah: [Option<usize>; 2],
    pub splat: Option<usize>,
    pub num: [Option<usize>; 10],
    pub percent: Option<usize>,
    pub wiminus: Option<usize>,
    pub colon: Option<usize>,
    pub sucks: Option<usize>,
    pub kills: Option<usize>,
    pub items: Option<usize>,
    pub sp_secret: Option<usize>,
    pub timepatch: Option<usize>,
    pub par: Option<usize>,
    pub finished: Option<usize>,
    pub entering: Option<usize>,
    pub anims: Vec<Anim>,
}

impl Intermission {
    pub fn new() -> Intermission {
        Intermission {
            wbs: WbStart::new(),
            state: WiState::StatCount,
            acceleratestage: 0,
            cnt: 0,
            bcnt: 0,
            sp_state: 1,
            cnt_kills: -1,
            cnt_items: -1,
            cnt_secret: -1,
            cnt_time: -1,
            cnt_par: -1,
            cnt_pause: TICRATE,
            snl_pointeron: false,
            me: 0,
            background: None,
            lnames: [None; 9],
            yah: [None; 2],
            splat: None,
            num: [None; 10],
            percent: None,
            wiminus: None,
            colon: None,
            sucks: None,
            kills: None,
            items: None,
            sp_secret: None,
            timepatch: None,
            par: None,
            finished: None,
            entering: None,
            anims: Vec::new(),
        }
    }
}

// WI_drawNum (wi_stuff.c): draw a number right-aligned
// ending at x, `digits` columns (digits < 0: variable
// length, 0 -> 1 digit). Returns the left edge x.
fn wi_draw_num(
    video: &mut crate::video::Video,
    wad: &Wad,
    num: &[Option<usize>; 10],
    wiminus: Option<usize>,
    x: i32,
    y: i32,
    n: i32,
    digits: i32,
) -> i32 {
    let mut digits = digits;
    let mut n = n;
    if digits < 0 {
        if n == 0 {
            digits = 1;
        } else {
            digits = 0;
            let mut temp = n;
            while temp != 0 {
                temp = temp / 10;
                digits = digits + 1;
            }
        }
    }
    let neg = n < 0;
    if neg {
        n = -n;
    }
    // if non-number, do not draw it
    if n == 1994 {
        return 0;
    }
    let fontwidth: i32 = match num[0] {
        Some(idx) => match v_video::patch_width(wad.data(idx)) {
            Some(w) => w as i32,
            None => 0,
        },
        None => 0,
    };
    let mut x = x;
    while digits > 0 {
        x = x - fontwidth;
        let d = (n % 10) as usize;
        if let Some(idx) = num[d] {
            v_video::draw_patch(video, x, y, wad.data(idx));
        }
        n = n / 10;
        digits = digits - 1;
    }
    if neg {
        x = x - 8;
        if let Some(idx) = wiminus {
            v_video::draw_patch(video, x, y, wad.data(idx));
        }
    }
    x
}

// WI_drawPercent: the % patch at (x, y), then the number.
fn wi_draw_percent(
    video: &mut crate::video::Video,
    wad: &Wad,
    num: &[Option<usize>; 10],
    percent: Option<usize>,
    wiminus: Option<usize>,
    x: i32,
    y: i32,
    p: i32,
) {
    if p < 0 {
        return;
    }
    if let Some(idx) = percent {
        v_video::draw_patch(video, x, y, wad.data(idx));
    }
    wi_draw_num(video, wad, num, wiminus, x, y, p, -1);
}

// WI_drawTime: mm:ss with 2-digit groups, or the "sucks"
// patch when the time overflows 61*59 seconds.
fn wi_draw_time(
    video: &mut crate::video::Video,
    wad: &Wad,
    num: &[Option<usize>; 10],
    wiminus: Option<usize>,
    colon: Option<usize>,
    sucks: Option<usize>,
    x: i32,
    y: i32,
    t: i32,
) {
    if t < 0 {
        return;
    }
    if t <= 61 * 59 {
        let mut div = 1;
        let mut x = x;
        loop {
            let n = (t / div) % 60;
            x = wi_draw_num(video, wad, num, wiminus, x, y, n, 2);
            let colon_w: i32 = match colon {
                Some(idx) => match v_video::patch_width(wad.data(idx)) {
                    Some(w) => w as i32,
                    None => 0,
                },
                None => 0,
            };
            x = x - colon_w;
            div = div * 60;
            if div == 60 || t / div != 0 {
                if let Some(idx) = colon {
                    v_video::draw_patch(video, x, y, wad.data(idx));
                }
            }
            if t / div == 0 {
                break;
            }
        }
    } else {
        // "sucks"
        if let Some(idx) = sucks {
            let w: i32 = match v_video::patch_width(wad.data(idx)) {
                Some(w) => w as i32,
                None => 0,
            };
            v_video::draw_patch(video, x - w, y, wad.data(idx));
        }
    }
}

impl Doom {
    // G_DoCompleted's wminfo (g_game.c): next-level rules
    // and the par time. Commercial: secret exits 15->31
    // (next 30), 31->32 (next 31); 31/32 return to 16
    // (next 15); otherwise next = gamemap. Doom 1: secret
    // exit -> next 8 (E?M9); returning from map 9 goes to
    // E1M4/E2M6/E3M7/E4M3 (next 3/5/6/2); else next =
    // gamemap.
    fn wi_build_wbs(&self) -> WbStart {
        let mut wbs = WbStart::new();
        let cp = self.game.console_player;
        wbs.didsecret = self.game.players[cp].didsecret;
        wbs.epsd = self.game.episode - 1;
        wbs.last = self.game.map - 1;
        let commercial = self.identity.mode == crate::d_iwad::GameMode::Commercial;
        if commercial {
            if self.game.secretexit {
                match self.game.map {
                    15 => wbs.next = 30,
                    31 => wbs.next = 31,
                    _ => wbs.next = self.game.map,
                }
            } else {
                match self.game.map {
                    31 | 32 => wbs.next = 15,
                    _ => wbs.next = self.game.map,
                }
            }
        } else if self.game.secretexit {
            wbs.next = 8;
        } else if self.game.map == 9 {
            wbs.next = match self.game.episode {
                1 => 3,
                2 => 5,
                3 => 6,
                4 => 2,
                _ => 3,
            };
        } else {
            wbs.next = self.game.map;
        }
        wbs.maxkills = self.level.totalkills;
        wbs.maxitems = self.level.totalitems;
        wbs.maxsecret = self.level.totalsecret;
        wbs.maxfrags = 0;
        if commercial {
            wbs.partime = TICRATE * CPARS[(self.game.map - 1) as usize];
        } else if self.game.episode < 4 {
            wbs.partime =
                TICRATE * PARS[self.game.episode as usize][self.game.map as usize];
        } else {
            // Episode 4 has no par time: vanilla overflows
            // into cpars[gamemap].
            wbs.partime = TICRATE * CPARS[self.game.map as usize];
        }
        wbs.pnum = cp;
        let mut i: usize = 0;
        while i < 4 {
            wbs.plyr[i].in_game = self.game.player_in_game[i];
            wbs.plyr[i].skills = self.game.players[i].killcount;
            wbs.plyr[i].sitems = self.game.players[i].itemcount;
            wbs.plyr[i].ssecret = self.game.players[i].secretcount;
            wbs.plyr[i].stime = self.level.leveltime;
            wbs.plyr[i].frags = self.game.players[i].frags;
            i = i + 1;
        }
        wbs
    }

    // WI_Start (wi_stuff.c): build wbs, load the graphics,
    // start the StatCount state.
    pub fn start_intermission(&mut self) {
        let wbs = self.wi_build_wbs();
        self.wi.wbs = wbs;
        // WI_initVariables: clamp the maxima (no division
        // by zero), epsd > 2 folds back for non-retail.
        if self.wi.wbs.maxkills == 0 {
            self.wi.wbs.maxkills = 1;
        }
        if self.wi.wbs.maxitems == 0 {
            self.wi.wbs.maxitems = 1;
        }
        if self.wi.wbs.maxsecret == 0 {
            self.wi.wbs.maxsecret = 1;
        }
        if self.identity.mode != crate::d_iwad::GameMode::Retail && self.wi.wbs.epsd > 2 {
            self.wi.wbs.epsd = self.wi.wbs.epsd - 3;
        }
        self.wi.acceleratestage = 0;
        self.wi.cnt = 0;
        self.wi.bcnt = 0;
        self.wi.me = self.wi.wbs.pnum;
        // WI_loadData: background, level names, patches.
        let epsd = self.wi.wbs.epsd;
        let commercial = self.identity.mode == crate::d_iwad::GameMode::Commercial;
        let retail_e4 = self.identity.mode == crate::d_iwad::GameMode::Retail && epsd == 3;
        let bg_name: [u8; 8] = if commercial || retail_e4 {
            let mut n = [0u8; 8];
            n[0] = b'I';
            n[1] = b'N';
            n[2] = b'T';
            n[3] = b'E';
            n[4] = b'R';
            n[5] = b'P';
            n[6] = b'I';
            n[7] = b'C';
            n
        } else {
            let mut n = [0u8; 8];
            n[0] = b'W';
            n[1] = b'I';
            n[2] = b'M';
            n[3] = b'A';
            n[4] = b'P';
            n[5] = b'0' + epsd as u8;
            n
        };
        self.wi.background = self.wad.find(&bg_name);
        let mut i: usize = 0;
        while i < 9 {
            let mut name = [0u8; 8];
            name[0] = b'W';
            name[1] = b'I';
            name[2] = b'L';
            name[3] = b'V';
            name[4] = b'0' + epsd as u8;
            name[5] = b'0' + i as u8;
            self.wi.lnames[i] = self.wad.find(&name);
            i = i + 1;
        }
        self.wi.yah[0] = self.wad.find_str("WIURH0");
        self.wi.yah[1] = self.wad.find_str("WIURH1");
        self.wi.splat = self.wad.find_str("WISPLAT");
        self.wi.wiminus = self.wad.find_str("WIMINUS");
        let mut d: usize = 0;
        while d < 10 {
            let mut name = [0u8; 8];
            name[0] = b'W';
            name[1] = b'I';
            name[2] = b'N';
            name[3] = b'U';
            name[4] = b'M';
            name[5] = b'0' + d as u8;
            self.wi.num[d] = self.wad.find(&name);
            d = d + 1;
        }
        self.wi.percent = self.wad.find_str("WIPCNT");
        self.wi.finished = self.wad.find_str("WIF");
        self.wi.entering = self.wad.find_str("WIENTER");
        self.wi.kills = self.wad.find_str("WIOSTK");
        self.wi.items = self.wad.find_str("WIOSTI");
        self.wi.sp_secret = self.wad.find_str("WISCRT2");
        self.wi.timepatch = self.wad.find_str("WITIME");
        self.wi.par = self.wad.find_str("WIPAR");
        self.wi.colon = self.wad.find_str("WICOLON");
        self.wi.sucks = self.wad.find_str("WISUCKS");
        // Animated background patches (WIA{epsd}{anim}{frame}).
        self.wi.anims.clear();
        if !commercial && epsd < 3 {
            let defs: &[AnimDef] = match epsd {
                0 => &EPSD0_ANIMS,
                1 => &EPSD1_ANIMS,
                _ => &EPSD2_ANIMS,
            };
            let mut j: usize = 0;
            while j < defs.len() {
                let mut anim = Anim::new(defs[j]);
                let mut f: usize = 0;
                while f < (defs[j].nanims as usize) {
                    if epsd == 1 && j == 8 {
                        // MONDO HACK: episode 2 anim 8
                        // shares episode 2 anim 4's patches.
                        anim.patches[f] = self.wi.anims[4].patches[f];
                    } else {
                        // WIA{epsd}{j:02}{i:02} — 8 chars:
                        // W I A epsd 0 j 0 i.
                        let mut name = [0u8; 8];
                        name[0] = b'W';
                        name[1] = b'I';
                        name[2] = b'A';
                        name[3] = b'0' + epsd as u8;
                        name[4] = b'0';
                        name[5] = b'0' + j as u8;
                        name[6] = b'0';
                        name[7] = b'0' + f as u8;
                        anim.patches[f] = self.wad.find(&name);
                    }
                    f = f + 1;
                }
                self.wi.anims.push(anim);
                j = j + 1;
            }
        }
        // WI_initStats (single player).
        self.wi.state = WiState::StatCount;
        self.wi.acceleratestage = 0;
        self.wi.sp_state = 1;
        self.wi.cnt_kills = -1;
        self.wi.cnt_items = -1;
        self.wi.cnt_secret = -1;
        self.wi.cnt_time = -1;
        self.wi.cnt_par = -1;
        self.wi.cnt_pause = TICRATE;
        self.wi_init_animated_back();
        self.game.state = GameState::Intermission;
        // viewactive = false in vanilla; the guest's
        // display() draws the intermission instead.
        self.game.automap_active = false;
    }

    // WI_End (wi_stuff.c): unload (the guest just clears
    // the state; the lump indices are re-resolved on the
    // next start).
    pub fn end_intermission(&mut self) {
        self.wi.anims.clear();
    }

    // The next level index (0-based) -> gamemap (1-based).
    pub fn wi_next_level(&self) -> i32 {
        self.wi.wbs.next + 1
    }

    // WI_initAnimatedBack (wi_stuff.c): reset the anims;
    // ALWAYS/RANDOM anims get their first tic from
    // M_Random, exactly as vanilla.
    fn wi_init_animated_back(&mut self) {
        let commercial = self.identity.mode == crate::d_iwad::GameMode::Commercial;
        if commercial || self.wi.wbs.epsd > 2 {
            return;
        }
        let bcnt = self.wi.bcnt;
        let mut i: usize = 0;
        while i < self.wi.anims.len() {
            let a = &mut self.wi.anims[i];
            a.ctr = -1;
            match a.def.kind {
                AnimKind::Always => {
                    a.nexttic = bcnt + 1 + (self.random.next() as i32 % a.def.period);
                }
                AnimKind::Random => {
                    a.nexttic =
                        bcnt + 1 + a.def.data1 + (self.random.next() as i32 % a.def.data1);
                }
                AnimKind::Level => {
                    a.nexttic = bcnt + 1;
                }
            }
            i = i + 1;
        }
    }

    // WI_updateAnimatedBack (wi_stuff.c).
    fn wi_update_animated_back(&mut self) {
        let commercial = self.identity.mode == crate::d_iwad::GameMode::Commercial;
        if commercial || self.wi.wbs.epsd > 2 {
            return;
        }
        let bcnt = self.wi.bcnt;
        let state = self.wi.state;
        let next = self.wi.wbs.next;
        let mut i: usize = 0;
        while i < self.wi.anims.len() {
            if bcnt == self.wi.anims[i].nexttic {
                let kind = self.wi.anims[i].def.kind;
                let period = self.wi.anims[i].def.period;
                let nanims = self.wi.anims[i].def.nanims;
                let data1 = self.wi.anims[i].def.data1;
                match kind {
                    AnimKind::Always => {
                        self.wi.anims[i].ctr = self.wi.anims[i].ctr + 1;
                        if self.wi.anims[i].ctr >= nanims {
                            self.wi.anims[i].ctr = 0;
                        }
                        self.wi.anims[i].nexttic = bcnt + period;
                    }
                    AnimKind::Random => {
                        self.wi.anims[i].ctr = self.wi.anims[i].ctr + 1;
                        if self.wi.anims[i].ctr == nanims {
                            self.wi.anims[i].ctr = -1;
                            // data2 is 0 for every anim in
                            // the table (the ANIM macro's
                            // trailing fields are all zero).
                            self.wi.anims[i].nexttic =
                                bcnt + (self.random.next() as i32 % data1);
                        } else {
                            self.wi.anims[i].nexttic = bcnt + period;
                        }
                    }
                    AnimKind::Level => {
                        // gawd-awful hack for level anims
                        if !(state == WiState::StatCount && i == 7) && next == data1 {
                            self.wi.anims[i].ctr = self.wi.anims[i].ctr + 1;
                            if self.wi.anims[i].ctr == nanims {
                                self.wi.anims[i].ctr = self.wi.anims[i].ctr - 1;
                            }
                            self.wi.anims[i].nexttic = bcnt + period;
                        }
                    }
                }
            }
            i = i + 1;
        }
    }

    // WI_checkForAccelerate (wi_stuff.c): attack/use edges
    // set acceleratestage.
    fn wi_check_for_accelerate(&mut self) {
        let mut i: usize = 0;
        while i < 4 {
            if self.game.player_in_game[i] {
                if self.game.players[i].cmd.buttons & BT_ATTACK != 0 {
                    if !self.game.players[i].attackdown {
                        self.wi.acceleratestage = 1;
                    }
                    self.game.players[i].attackdown = true;
                } else {
                    self.game.players[i].attackdown = false;
                }
                if self.game.players[i].cmd.buttons & BT_USE != 0 {
                    if !self.game.players[i].usedown {
                        self.wi.acceleratestage = 1;
                    }
                    self.game.players[i].usedown = true;
                } else {
                    self.game.players[i].usedown = false;
                }
            }
            i = i + 1;
        }
    }

    // WI_updateStats (wi_stuff.c, single player). The
    // count ticks (sfx_pistol every 4th bcnt), the
    // section-end barexp and the final sgcock are wired
    // here at the exact C points; they are UI sounds at
    // full volume (NULL origin) and never touch P_Random,
    // so they cannot desync demos.
    fn wi_update_stats(&mut self) {
        self.wi_update_animated_back();
        let me = self.wi.me;
        let kills_pct = (self.wi.wbs.plyr[me].skills * 100) / self.wi.wbs.maxkills;
        let items_pct = (self.wi.wbs.plyr[me].sitems * 100) / self.wi.wbs.maxitems;
        let secret_pct = (self.wi.wbs.plyr[me].ssecret * 100) / self.wi.wbs.maxsecret;
        let time_s = self.wi.wbs.plyr[me].stime / TICRATE;
        let par_s = self.wi.wbs.partime / TICRATE;
        if self.wi.acceleratestage != 0 && self.wi.sp_state != 10 {
            self.wi.acceleratestage = 0;
            self.wi.cnt_kills = kills_pct;
            self.wi.cnt_items = items_pct;
            self.wi.cnt_secret = secret_pct;
            self.wi.cnt_time = time_s;
            self.wi.cnt_par = par_s;
            self.s_start_sound(None, SfxId::Barexp);
            self.wi.sp_state = 10;
        }
        if self.wi.sp_state == 2 {
            self.wi.cnt_kills = self.wi.cnt_kills + 2;
            if self.wi.bcnt & 3 == 0 {
                self.s_start_sound(None, SfxId::Pistol);
            }
            if self.wi.cnt_kills >= kills_pct {
                self.wi.cnt_kills = kills_pct;
                self.s_start_sound(None, SfxId::Barexp);
                self.wi.sp_state = self.wi.sp_state + 1;
            }
        } else if self.wi.sp_state == 4 {
            self.wi.cnt_items = self.wi.cnt_items + 2;
            if self.wi.bcnt & 3 == 0 {
                self.s_start_sound(None, SfxId::Pistol);
            }
            if self.wi.cnt_items >= items_pct {
                self.wi.cnt_items = items_pct;
                self.s_start_sound(None, SfxId::Barexp);
                self.wi.sp_state = self.wi.sp_state + 1;
            }
        } else if self.wi.sp_state == 6 {
            self.wi.cnt_secret = self.wi.cnt_secret + 2;
            if self.wi.bcnt & 3 == 0 {
                self.s_start_sound(None, SfxId::Pistol);
            }
            if self.wi.cnt_secret >= secret_pct {
                self.wi.cnt_secret = secret_pct;
                self.s_start_sound(None, SfxId::Barexp);
                self.wi.sp_state = self.wi.sp_state + 1;
            }
        } else if self.wi.sp_state == 8 {
            if self.wi.bcnt & 3 == 0 {
                self.s_start_sound(None, SfxId::Pistol);
            }
            self.wi.cnt_time = self.wi.cnt_time + 3;
            if self.wi.cnt_time >= time_s {
                self.wi.cnt_time = time_s;
            }
            self.wi.cnt_par = self.wi.cnt_par + 3;
            if self.wi.cnt_par >= par_s {
                self.wi.cnt_par = par_s;
                if self.wi.cnt_time >= time_s {
                    self.s_start_sound(None, SfxId::Barexp);
                    self.wi.sp_state = self.wi.sp_state + 1;
                }
            }
        } else if self.wi.sp_state == 10 {
            if self.wi.acceleratestage != 0 {
                self.s_start_sound(None, SfxId::Sgcock);
                if self.identity.mode == crate::d_iwad::GameMode::Commercial {
                    self.wi_init_no_state();
                } else {
                    self.wi_init_show_next_loc();
                }
            }
        } else if self.wi.sp_state & 1 != 0 {
            self.wi.cnt_pause = self.wi.cnt_pause - 1;
            if self.wi.cnt_pause == 0 {
                self.wi.sp_state = self.wi.sp_state + 1;
                self.wi.cnt_pause = TICRATE;
            }
        }
    }

    // WI_initShowNextLoc / WI_initNoState.
    fn wi_init_show_next_loc(&mut self) {
        self.wi.state = WiState::ShowNextLoc;
        self.wi.acceleratestage = 0;
        self.wi.cnt = SHOWNEXTLOCDELAY * TICRATE;
        self.wi_init_animated_back();
    }

    fn wi_init_no_state(&mut self) {
        self.wi.state = WiState::NoState;
        self.wi.acceleratestage = 0;
        self.wi.cnt = 10;
    }

    // WI_updateShowNextLoc / WI_updateNoState.
    fn wi_update_show_next_loc(&mut self) {
        self.wi_update_animated_back();
        self.wi.cnt = self.wi.cnt - 1;
        if self.wi.cnt == 0 || self.wi.acceleratestage != 0 {
            self.wi_init_no_state();
        } else {
            self.wi.snl_pointeron = (self.wi.cnt & 31) < 20;
        }
    }

    fn wi_update_no_state(&mut self) {
        self.wi_update_animated_back();
        self.wi.cnt = self.wi.cnt - 1;
        if self.wi.cnt == 0 {
            self.world_done();
        }
    }

    // WI_Ticker (wi_stuff.c): bcnt, accelerate, dispatch.
    // At bcnt == 1 the intermission music starts
    // (mus_inter, or mus_dm2int for commercial games),
    // looping — the same S_ChangeMusic call as vanilla.
    pub fn wi_ticker(&mut self) {
        self.wi.bcnt = self.wi.bcnt + 1;
        if self.wi.bcnt == 1 {
            if self.identity.mode == GameMode::Commercial {
                self.s_change_music(MusicId::Dm2int, true);
            } else {
                self.s_change_music(MusicId::Inter, true);
            }
        }
        self.wi_check_for_accelerate();
        match self.wi.state {
            WiState::StatCount => self.wi_update_stats(),
            WiState::ShowNextLoc => self.wi_update_show_next_loc(),
            WiState::NoState => self.wi_update_no_state(),
        }
    }

    // WI_drawLF: "<Levelname> Finished!".
    fn wi_draw_lf(&mut self) {
        let commercial = self.identity.mode == crate::d_iwad::GameMode::Commercial;
        let last = self.wi.wbs.last;
        if commercial && last >= 32 {
            return;
        }
        if last < 0 || last >= 9 {
            return;
        }
        let y = WI_TITLEY;
        if let Some(idx) = self.wi.lnames[last as usize] {
            let patch = self.wad.data(idx);
            let w = v_video::patch_width(patch).unwrap_or(0) as i32;
            let h = v_video::patch_height(patch).unwrap_or(0) as i32;
            v_video::draw_patch(&mut self.video, (320 - w) / 2, y, patch);
            let y2 = y + (5 * h) / 4;
            if let Some(fidx) = self.wi.finished {
                let fpatch = self.wad.data(fidx);
                let fw = v_video::patch_width(fpatch).unwrap_or(0) as i32;
                v_video::draw_patch(&mut self.video, (320 - fw) / 2, y2, fpatch);
            }
        }
    }

    // WI_drawEL: "Entering <LevelName>".
    fn wi_draw_el(&mut self) {
        let next = self.wi.wbs.next;
        if next < 0 || next >= 9 {
            return;
        }
        let y = WI_TITLEY;
        if let Some(idx) = self.wi.entering {
            let patch = self.wad.data(idx);
            let w = v_video::patch_width(patch).unwrap_or(0) as i32;
            v_video::draw_patch(&mut self.video, (320 - w) / 2, y, patch);
        }
        if let Some(idx) = self.wi.lnames[next as usize] {
            let patch = self.wad.data(idx);
            let w = v_video::patch_width(patch).unwrap_or(0) as i32;
            let h = v_video::patch_height(patch).unwrap_or(0) as i32;
            let y2 = y + (5 * h) / 4;
            v_video::draw_patch(&mut self.video, (320 - w) / 2, y2, patch);
        }
    }

    // WI_drawOnLnode: draw the splat / pointer patch on a
    // level node, picking the first of the two frames that
    // fits on screen.
    fn wi_draw_on_lnode(&mut self, n: i32, patches: [Option<usize>; 2]) {
        let epsd = self.wi.wbs.epsd;
        if epsd < 0 || epsd >= 3 || n < 0 || n >= 9 {
            return;
        }
        let (nx, ny) = LNODES[epsd as usize][n as usize];
        let mut i: usize = 0;
        while i < 2 {
            if let Some(idx) = patches[i] {
                let patch = self.wad.data(idx);
                let (lo, to) = v_video::patch_offsets(patch);
                let w = v_video::patch_width(patch).unwrap_or(0) as i32;
                let h = v_video::patch_height(patch).unwrap_or(0) as i32;
                let left = nx - lo;
                let top = ny - to;
                let right = left + w;
                let bottom = top + h;
                if left >= 0 && right < 320 && top >= 0 && bottom < 200 {
                    v_video::draw_patch(&mut self.video, nx, ny, patch);
                    return;
                }
            }
            i = i + 1;
        }
    }

    // WI_drawStats.
    fn wi_draw_stats(&mut self) {
        let lh: i32 = match self.wi.num[0] {
            Some(idx) => {
                let h = v_video::patch_height(self.wad.data(idx)).unwrap_or(0) as i32;
                (3 * h) / 2
            }
            None => 0,
        };
        if let Some(idx) = self.wi.background {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, 0, 0, patch);
        }
        self.wi_draw_animated_back();
        self.wi_draw_lf();
        if let Some(idx) = self.wi.kills {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, SP_STATSX, SP_STATSY, patch);
        }
        let num = self.wi.num;
        let percent = self.wi.percent;
        let wiminus = self.wi.wiminus;
        wi_draw_percent(
            &mut self.video,
            &self.wad,
            &num,
            percent,
            wiminus,
            320 - SP_STATSX,
            SP_STATSY,
            self.wi.cnt_kills,
        );
        if let Some(idx) = self.wi.items {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, SP_STATSX, SP_STATSY + lh, patch);
        }
        wi_draw_percent(
            &mut self.video,
            &self.wad,
            &num,
            percent,
            wiminus,
            320 - SP_STATSX,
            SP_STATSY + lh,
            self.wi.cnt_items,
        );
        if let Some(idx) = self.wi.sp_secret {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, SP_STATSX, SP_STATSY + 2 * lh, patch);
        }
        wi_draw_percent(
            &mut self.video,
            &self.wad,
            &num,
            percent,
            wiminus,
            320 - SP_STATSX,
            SP_STATSY + 2 * lh,
            self.wi.cnt_secret,
        );
        if let Some(idx) = self.wi.timepatch {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, SP_TIMEX, SP_TIMEY, patch);
        }
        let colon = self.wi.colon;
        let sucks = self.wi.sucks;
        wi_draw_time(
            &mut self.video,
            &self.wad,
            &num,
            wiminus,
            colon,
            sucks,
            320 / 2 - SP_TIMEX,
            SP_TIMEY,
            self.wi.cnt_time,
        );
        if self.wi.wbs.epsd < 3 {
            if let Some(idx) = self.wi.par {
                let patch = self.wad.data(idx);
                v_video::draw_patch(&mut self.video, 320 / 2 + SP_TIMEX, SP_TIMEY, patch);
            }
            wi_draw_time(
                &mut self.video,
                &self.wad,
                &num,
                wiminus,
                colon,
                sucks,
                320 - SP_TIMEX,
                SP_TIMEY,
                self.wi.cnt_par,
            );
        }
    }

    // WI_drawAnimatedBack: draw the anim frames whose ctr
    // is active.
    fn wi_draw_animated_back(&mut self) {
        let commercial = self.identity.mode == crate::d_iwad::GameMode::Commercial;
        if commercial || self.wi.wbs.epsd > 2 {
            return;
        }
        let mut i: usize = 0;
        while i < self.wi.anims.len() {
            let ctr = self.wi.anims[i].ctr;
            if ctr >= 0 {
                let (x, y) = (self.wi.anims[i].def.x, self.wi.anims[i].def.y);
                if let Some(idx) = self.wi.anims[i].patches[ctr as usize] {
                    let patch = self.wad.data(idx);
                    v_video::draw_patch(&mut self.video, x, y, patch);
                }
            }
            i = i + 1;
        }
    }

    // WI_drawShowNextLoc.
    fn wi_draw_show_next_loc(&mut self) {
        if let Some(idx) = self.wi.background {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, 0, 0, patch);
        }
        self.wi_draw_animated_back();
        let commercial = self.identity.mode == crate::d_iwad::GameMode::Commercial;
        if !commercial {
            if self.wi.wbs.epsd > 2 {
                self.wi_draw_el();
                return;
            }
            let last = if self.wi.wbs.last == 8 {
                self.wi.wbs.next - 1
            } else {
                self.wi.wbs.last
            };
            let mut i: i32 = 0;
            while i <= last {
                let splat = [self.wi.splat, None];
                self.wi_draw_on_lnode(i, splat);
                i = i + 1;
            }
            if self.wi.wbs.didsecret {
                let splat = [self.wi.splat, None];
                self.wi_draw_on_lnode(8, splat);
            }
            if self.wi.snl_pointeron {
                let yah = self.wi.yah;
                self.wi_draw_on_lnode(self.wi.wbs.next, yah);
            }
        }
        if !commercial || self.wi.wbs.next != 30 {
            self.wi_draw_el();
        }
    }

    // WI_drawNoState: the pointer is always on.
    fn wi_draw_no_state(&mut self) {
        self.wi.snl_pointeron = true;
        self.wi_draw_show_next_loc();
    }

    // WI_Drawer (wi_stuff.c).
    pub fn wi_drawer(&mut self) {
        match self.wi.state {
            WiState::StatCount => self.wi_draw_stats(),
            WiState::ShowNextLoc => self.wi_draw_show_next_loc(),
            WiState::NoState => self.wi_draw_no_state(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::g_game::GameAction;
    use crate::video::read_test_wad;
    use crate::video::test_wad_from_bytes;

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    #[test]
    fn intermission_counts_reach_final_values() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        // Fake a finished level: 10 kills of 20, 5 items of
        // 10, 1 secret of 2, 70 seconds played.
        doom.level.totalkills = 20;
        doom.level.totalitems = 10;
        doom.level.totalsecret = 2;
        doom.level.leveltime = 70 * TICRATE;
        doom.game.players[0].killcount = 10;
        doom.game.players[0].itemcount = 5;
        doom.game.players[0].secretcount = 1;
        doom.do_completed();
        assert_eq!(doom.game.state, GameState::Intermission);
        assert_eq!(doom.wi.state, WiState::StatCount);
        // E1M1 par is 30s.
        assert_eq!(doom.wi.wbs.partime, 30 * TICRATE);
        assert_eq!(doom.wi.wbs.next, 1);
        // Tick until the counts finish (no accelerate).
        let mut t = 0;
        while doom.wi.sp_state != 10 && t < 2000 {
            doom.wi_ticker();
            t = t + 1;
        }
        assert_eq!(doom.wi.sp_state, 10);
        assert_eq!(doom.wi.cnt_kills, 50);
        assert_eq!(doom.wi.cnt_items, 50);
        assert_eq!(doom.wi.cnt_secret, 50);
        assert_eq!(doom.wi.cnt_time, 70);
        assert_eq!(doom.wi.cnt_par, 30);
    }

    #[test]
    fn intermission_sounds_and_music() {
        // Gap 8: the intermission music (mus_inter at
        // bcnt == 1), the count ticks (sfx_pistol), the
        // section-end barexps and the final sgcock.
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.level.totalkills = 20;
        doom.level.totalitems = 10;
        doom.level.totalsecret = 2;
        doom.level.leveltime = 70 * TICRATE;
        doom.game.players[0].killcount = 10;
        doom.game.players[0].itemcount = 5;
        doom.game.players[0].secretcount = 1;
        doom.do_completed();
        assert_eq!(doom.game.state, GameState::Intermission);
        // The first intermission tic starts mus_inter.
        doom.wi_ticker();
        assert!(doom.sound.music_id == MusicId::Inter);
        assert!(doom.sound.music_has_song);
        // Tick until the counts finish (no accelerate).
        let mut t = 0;
        while doom.wi.sp_state != 10 && t < 2000 {
            doom.wi_ticker();
            t = t + 1;
        }
        assert_eq!(doom.wi.sp_state, 10);
        // Count ticks and section-end barexps played.
        assert!(doom.sound.started[SfxId::Pistol.as_usize()] > 0);
        assert!(doom.sound.started[SfxId::Barexp.as_usize()] > 0);
        // Accelerate out of state 10: sgcock, then the
        // next-loc screen.
        doom.wi.acceleratestage = 1;
        doom.wi_ticker();
        assert!(doom.sound.started[SfxId::Sgcock.as_usize()] > 0);
        assert_eq!(doom.wi.state, WiState::ShowNextLoc);
    }

    #[test]
    fn intermission_accelerate_jumps_to_final() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.level.totalkills = 20;
        doom.level.totalitems = 10;
        doom.level.totalsecret = 2;
        doom.level.leveltime = 70 * TICRATE;
        doom.game.players[0].killcount = 10;
        doom.game.players[0].itemcount = 5;
        doom.game.players[0].secretcount = 1;
        doom.do_completed();
        // Hold attack: the first tic accelerates.
        doom.game.players[0].cmd.buttons = BT_ATTACK;
        doom.game.players[0].attackdown = false;
        doom.wi_ticker();
        assert_eq!(doom.wi.sp_state, 10);
        assert_eq!(doom.wi.cnt_kills, 50);
        assert_eq!(doom.wi.cnt_time, 70);
    }

    #[test]
    fn intermission_advances_to_next_level() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.do_completed();
        // Accelerate through StatCount, then through
        // ShowNextLoc (accelerate again at sp_state 10)
        // and NoState (10 tics).
        doom.game.players[0].cmd.buttons = BT_ATTACK;
        doom.game.players[0].attackdown = false;
        doom.wi_ticker();
        assert_eq!(doom.wi.state, WiState::StatCount);
        assert_eq!(doom.wi.sp_state, 10);
        // Second accelerate moves to ShowNextLoc.
        doom.game.players[0].attackdown = false;
        doom.wi_ticker();
        assert_eq!(doom.wi.state, WiState::ShowNextLoc);
        // Accelerate through ShowNextLoc to NoState.
        doom.game.players[0].attackdown = false;
        doom.wi_ticker();
        assert_eq!(doom.wi.state, WiState::NoState);
        // 10 tics of NoState -> WorldDone -> E1M2 loads.
        let mut t = 0;
        while doom.game.state == GameState::Intermission && t < 50 {
            doom.game.players[0].cmd.buttons = 0;
            doom.wi_ticker();
            // G_Ticker's action loop runs WorldDone.
            if doom.game.action == GameAction::WorldDone {
                doom.do_world_done();
            }
            t = t + 1;
        }
        assert_eq!(doom.game.state, GameState::Level);
        assert_eq!(doom.game.map, 2);
    }

    #[test]
    fn intermission_patches_resolve() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.do_completed();
        assert!(doom.wi.background.is_some());
        assert!(doom.wi.lnames.iter().all(|p| p.is_some()));
        assert!(doom.wi.num.iter().all(|p| p.is_some()));
        assert!(doom.wi.kills.is_some());
        assert!(doom.wi.items.is_some());
        assert!(doom.wi.finished.is_some());
        assert!(doom.wi.entering.is_some());
        assert!(doom.wi.timepatch.is_some());
        assert!(doom.wi.par.is_some());
        assert!(!doom.wi.anims.is_empty());
    }
}
