// st_stuff.c — the status bar (STBAR).
//
// The bar occupies rows 168..199 (ST_Y=168, ST_HEIGHT=32).
// ST_Drawer is called from D_Display after the player view;
// ST_Ticker runs every level tic (and consumes one M_Random
// per tic, exactly as vanilla does — the face's straight
// look is st_randomnumber % 3).
//
// The guest redraws the whole bar every display (STBAR patch
// then the widgets in ST_drawWidgets order) instead of
// vanilla's backing-screen diff draw; the pixels are the
// same, the bookkeeping is not needed. Palette shifts
// (damage red, bonus gold, radiation green) are applied
// through Video::set_palette (PLAYPAL palettes 1..13).

use crate::doom::Doom;
use crate::g_game::GamePlayer;
use crate::info::{AmmoType, PowerType, WEAPONINFO};
use crate::p_mobj::Mobj;
use crate::tables::{ANG180, ANG45};
use crate::v_video;
use crate::video::Video;
use crate::wad::Wad;

pub const ST_Y: i32 = 168;
pub const ST_HEIGHT: i32 = 32;

// Face geometry (st_stuff.c): 5 pain levels, 8 faces each
// (3 straight, turn right, turn left, ouch, evil grin,
// rampage), then the god face and the dead face.
pub const ST_FACESTRIDE: i32 = 8;
pub const ST_NUMPAINFACES: i32 = 5;
pub const ST_NUMSTRAIGHTFACES: i32 = 3;
pub const ST_TURNOFFSET: i32 = 3;
pub const ST_OUCHOFFSET: i32 = 5;
pub const ST_EVILGRINOFFSET: i32 = 6;
pub const ST_RAMPAGEOFFSET: i32 = 7;
pub const ST_GODFACE: i32 = 40;
pub const ST_DEADFACE: i32 = 41;
pub const ST_NUMFACES: usize = 42;

pub const ST_EVILGRINCOUNT: i32 = 70;
pub const ST_STRAIGHTFACECOUNT: i32 = 17;
pub const ST_TURNCOUNT: i32 = 35;
pub const ST_RAMPAGEDELAY: i32 = 70;
pub const ST_MUCHPAIN: i32 = 20;

// Widget positions (st_stuff.c).
pub const ST_AMMOX: i32 = 44;
pub const ST_AMMOY: i32 = 171;
pub const ST_HEALTHX: i32 = 90;
pub const ST_HEALTHY: i32 = 171;
pub const ST_ARMSBGX: i32 = 104;
pub const ST_ARMSBGY: i32 = 168;
pub const ST_ARMSX: i32 = 111;
pub const ST_ARMSY: i32 = 172;
pub const ST_FRAGSX: i32 = 138;
pub const ST_FRAGSY: i32 = 171;
pub const ST_FACESX: i32 = 143;
pub const ST_FACESY: i32 = 168;
pub const ST_ARMORX: i32 = 221;
pub const ST_ARMORY: i32 = 171;
pub const ST_KEY0X: i32 = 239;
pub const ST_AMMO0X: i32 = 288;
pub const ST_MAXAMMO0X: i32 = 314;
pub const ST_AMMO_YS: [i32; 4] = [173, 179, 191, 185];
pub const ST_KEY_YS: [i32; 3] = [171, 181, 191];

// The sentinel for "no number" (a weapon with no ammo):
// STlib_drawNum draws nothing for it.
pub const LARGEAMMO: i32 = 1994;

// Status-bar state (st_stuff.c statics). Lump indices are
// resolved once in st_start so the drawer does not scan
// the WAD directory every frame.
pub struct StatusBar {
    pub clock: i32,
    pub random_number: i32,
    pub old_health: i32,
    pub face_index: i32,
    pub face_count: i32,
    pub priority: i32,
    pub last_attack_down: i32,
    pub last_calc: i32,
    pub last_calc_health: i32,
    pub old_weapons_owned: [bool; 9],
    pub keyboxes: [i32; 3],
    pub palette: i32,
    pub statusbar_on: bool,
    pub first_time: bool,
    pub sbar: Option<usize>,
    pub tallnum: [Option<usize>; 10],
    pub shortnum: [Option<usize>; 10],
    pub tallpercent: Option<usize>,
    pub sttminus: Option<usize>,
    pub arms_grey: [Option<usize>; 6],
    pub keys: [Option<usize>; 6],
    pub faces: [Option<usize>; ST_NUMFACES],
    pub faceback: Option<usize>,
}

impl StatusBar {
    pub fn new() -> StatusBar {
        StatusBar {
            clock: 0,
            random_number: 0,
            old_health: -1,
            face_index: 0,
            face_count: 0,
            priority: 0,
            last_attack_down: -1,
            last_calc: 0,
            last_calc_health: -1,
            old_weapons_owned: [false; 9],
            keyboxes: [-1; 3],
            palette: -1,
            statusbar_on: true,
            first_time: true,
            sbar: None,
            tallnum: [None; 10],
            shortnum: [None; 10],
            tallpercent: None,
            sttminus: None,
            arms_grey: [None; 6],
            keys: [None; 6],
            faces: [None; ST_NUMFACES],
            faceback: None,
        }
    }
}

// ST_calcPainOffset (st_stuff.c): 8 * ((100-health)*5/101),
// cached while health is unchanged. Health above 100
// counts as 100.
fn calc_pain_offset(st: &mut StatusBar, health: i32) -> i32 {
    let health = if health > 100 { 100 } else { health };
    if health != st.last_calc_health {
        st.last_calc = ST_FACESTRIDE * (((100 - health) * ST_NUMPAINFACES) / 101);
        st.last_calc_health = health;
    }
    st.last_calc
}

// ST_updateFaceWidget (st_stuff.c), ported exactly:
// precedence dead > evil grin > turned head / ouch >
// rampage > god > straight ahead. `plyr` is the console
// player; `mobjs` supplies the player mobj and attacker.
fn update_face_widget(st: &mut StatusBar, plyr: &GamePlayer, mobjs: &[Mobj]) {
    if st.priority < 10 {
        // dead
        if plyr.health == 0 {
            st.priority = 9;
            st.face_index = ST_DEADFACE;
            st.face_count = 1;
        }
    }
    if st.priority < 9 {
        if plyr.bonuscount != 0 {
            // picking up bonus
            let mut doevilgrin = false;
            let mut i: usize = 0;
            while i < 9 {
                if st.old_weapons_owned[i] != plyr.weaponowned[i] {
                    doevilgrin = true;
                    st.old_weapons_owned[i] = plyr.weaponowned[i];
                }
                i = i + 1;
            }
            if doevilgrin {
                // evil grin if just picked up weapon
                st.priority = 8;
                st.face_count = ST_EVILGRINCOUNT;
                let off = calc_pain_offset(st, plyr.health);
                st.face_index = off + ST_EVILGRINOFFSET;
            }
        }
    }
    if st.priority < 8 {
        if plyr.damagecount != 0 {
            if let (Some(att), Some(mo)) = (plyr.attacker, plyr.mo) {
                if att < mobjs.len() && mo < mobjs.len() && att != mo {
                    // being attacked
                    st.priority = 7;
                    if plyr.health - st.old_health > ST_MUCHPAIN {
                        st.face_count = ST_TURNCOUNT;
                        let off = calc_pain_offset(st, plyr.health);
                        st.face_index = off + ST_OUCHOFFSET;
                    } else {
                        let badguyangle = crate::r_bsp::point_to_angle2(
                            mobjs[mo].x,
                            mobjs[mo].y,
                            mobjs[att].x,
                            mobjs[att].y,
                        );
                        let mo_angle = mobjs[mo].angle;
                        let (diffang, i): (u32, bool) = if badguyangle > mo_angle {
                            // whether right or left
                            let diffang = badguyangle - mo_angle;
                            (diffang, diffang > ANG180)
                        } else {
                            // whether left or right
                            let diffang = mo_angle - badguyangle;
                            (diffang, diffang <= ANG180)
                        };
                        st.face_count = ST_TURNCOUNT;
                        let mut idx = calc_pain_offset(st, plyr.health);
                        if diffang < ANG45 {
                            // head-on
                            idx = idx + ST_RAMPAGEOFFSET;
                        } else if i {
                            // turn face right
                            idx = idx + ST_TURNOFFSET;
                        } else {
                            // turn face left
                            idx = idx + ST_TURNOFFSET + 1;
                        }
                        st.face_index = idx;
                    }
                }
            }
        }
    }
    if st.priority < 7 {
        // getting hurt because of your own damn stupidity
        if plyr.damagecount != 0 {
            if plyr.health - st.old_health > ST_MUCHPAIN {
                st.priority = 7;
                st.face_count = ST_TURNCOUNT;
                let off = calc_pain_offset(st, plyr.health);
                st.face_index = off + ST_OUCHOFFSET;
            } else {
                st.priority = 6;
                st.face_count = ST_TURNCOUNT;
                let off = calc_pain_offset(st, plyr.health);
                st.face_index = off + ST_RAMPAGEOFFSET;
            }
        }
    }
    if st.priority < 6 {
        // rapid firing
        if plyr.attackdown {
            if st.last_attack_down == -1 {
                st.last_attack_down = ST_RAMPAGEDELAY;
            } else if st.last_attack_down == 1 {
                st.priority = 5;
                let off = calc_pain_offset(st, plyr.health);
                st.face_index = off + ST_RAMPAGEOFFSET;
                st.face_count = 1;
                st.last_attack_down = 1;
            } else {
                st.last_attack_down = st.last_attack_down - 1;
            }
        } else {
            st.last_attack_down = -1;
        }
    }
    if st.priority < 5 {
        // invulnerability
        if (plyr.cheats & crate::p_user::CF_GODMODE) != 0
            || plyr.powers[PowerType::Invulnerability.as_usize()] != 0
        {
            st.priority = 4;
            st.face_index = ST_GODFACE;
            st.face_count = 1;
        }
    }
    // look left or look right if the facecount has timed out
    if st.face_count == 0 {
        let off = calc_pain_offset(st, plyr.health);
        st.face_index = off + (st.random_number % 3);
        st.face_count = ST_STRAIGHTFACECOUNT;
        st.priority = 0;
    }
    st.face_count = st.face_count - 1;
}

// STlib_drawNum (st_lib.c): draw a number right-aligned so
// its last digit ends at x, in `width` digit columns.
// 1994 draws nothing; 0 draws a single 0; a negative
// number is clamped (-9 for width 2, -99 for width 3) and
// gets a minus sign 8 pixels left of the leftmost digit.
fn draw_num(
    video: &mut Video,
    wad: &Wad,
    patches: &[Option<usize>; 10],
    minus: Option<usize>,
    x: i32,
    y: i32,
    width: i32,
    num: i32,
) {
    let mut numdigits = width;
    let mut n = num;
    let neg = n < 0;
    if neg {
        if numdigits == 2 && n < -9 {
            n = -9;
        } else if numdigits == 3 && n < -99 {
            n = -99;
        }
        n = -n;
    }
    if n == LARGEAMMO {
        return;
    }
    let w: i32 = match patches[0] {
        Some(idx) => match v_video::patch_width(wad.data(idx)) {
            Some(w) => w as i32,
            None => 0,
        },
        None => 0,
    };
    if w == 0 {
        return;
    }
    let mut dx = x;
    if n == 0 {
        if let Some(idx) = patches[0] {
            v_video::draw_patch(video, dx - w, y, wad.data(idx));
        }
    }
    while n != 0 && numdigits > 0 {
        dx = dx - w;
        let d = (n % 10) as usize;
        if let Some(idx) = patches[d] {
            v_video::draw_patch(video, dx, y, wad.data(idx));
        }
        n = n / 10;
        numdigits = numdigits - 1;
    }
    if neg {
        if let Some(idx) = minus {
            v_video::draw_patch(video, dx - 8, y, wad.data(idx));
        }
    }
}

// STlib_drawPercent: the % patch at (x, y), then the number.
fn draw_percent(
    video: &mut Video,
    wad: &Wad,
    patches: &[Option<usize>; 10],
    percent: Option<usize>,
    minus: Option<usize>,
    x: i32,
    y: i32,
    num: i32,
) {
    if let Some(idx) = percent {
        v_video::draw_patch(video, x, y, wad.data(idx));
    }
    draw_num(video, wad, patches, minus, x, y, 3, num);
}

// STlib_drawMultIcon: draw the indexed patch, unless -1.
fn draw_multicon(
    video: &mut Video,
    wad: &Wad,
    patches: &[Option<usize>; 42],
    x: i32,
    y: i32,
    inum: i32,
) {
    if inum < 0 || (inum as usize) >= patches.len() {
        return;
    }
    if let Some(idx) = patches[inum as usize] {
        v_video::draw_patch(video, x, y, wad.data(idx));
    }
}

impl Doom {
    // ST_Start (st_stuff.c): (re)initialise the status bar
    // for a level: reset the face state, resolve the patch
    // lump indices, remember the weapons owned at entry.
    pub fn st_start(&mut self) {
        let st = &mut self.st;
        st.clock = 0;
        st.face_index = 0;
        st.face_count = 0;
        st.priority = 0;
        st.last_attack_down = -1;
        st.last_calc = 0;
        st.last_calc_health = -1;
        st.old_health = -1;
        st.palette = -1;
        st.first_time = true;
        st.statusbar_on = true;
        let cp = self.game.console_player;
        let mut i: usize = 0;
        while i < 9 {
            st.old_weapons_owned[i] = self.game.players[cp].weaponowned[i];
            i = i + 1;
        }
        let mut k: usize = 0;
        while k < 3 {
            st.keyboxes[k] = -1;
            k = k + 1;
        }
        // Resolve the patches (ST_loadData / ST_loadGraphics).
        st.sbar = self.wad.find_str("STBAR");
        st.tallpercent = self.wad.find_str("STTPRCNT");
        st.sttminus = self.wad.find_str("STTMINUS");
        let mut d: usize = 0;
        while d < 10 {
            let mut tall = [0u8; 8];
            tall[0] = b'S';
            tall[1] = b'T';
            tall[2] = b'T';
            tall[3] = b'N';
            tall[4] = b'U';
            tall[5] = b'M';
            tall[6] = b'0' + d as u8;
            st.tallnum[d] = self.wad.find(&tall);
            let mut short = [0u8; 8];
            short[0] = b'S';
            short[1] = b'T';
            short[2] = b'Y';
            short[3] = b'S';
            short[4] = b'N';
            short[5] = b'U';
            short[6] = b'M';
            short[7] = b'0' + d as u8;
            st.shortnum[d] = self.wad.find(&short);
            d = d + 1;
        }
        let mut g: usize = 0;
        while g < 6 {
            let mut grey = [0u8; 8];
            grey[0] = b'S';
            grey[1] = b'T';
            grey[2] = b'G';
            grey[3] = b'N';
            grey[4] = b'U';
            grey[5] = b'M';
            grey[6] = b'0' + (g as u8 + 2);
            st.arms_grey[g] = self.wad.find(&grey);
            let mut key = [0u8; 8];
            key[0] = b'S';
            key[1] = b'T';
            key[2] = b'K';
            key[3] = b'E';
            key[4] = b'Y';
            key[5] = b'S';
            key[6] = b'0' + g as u8;
            st.keys[g] = self.wad.find(&key);
            g = g + 1;
        }
        // Faces (ST_loadGraphics): 8 per pain level in
        // stride order, then STFGOD0 and STFDEAD0.
        let mut p: usize = 0;
        while p < 5 {
            let base = p * 8;
            let mut j: usize = 0;
            while j < 3 {
                let mut name = [0u8; 8];
                name[0] = b'S';
                name[1] = b'T';
                name[2] = b'F';
                name[3] = b'S';
                name[4] = b'T';
                name[5] = b'0' + p as u8;
                name[6] = b'0' + j as u8;
                st.faces[base + j] = self.wad.find(&name);
                j = j + 1;
            }
            let mut tr = [0u8; 8];
            tr[0] = b'S';
            tr[1] = b'T';
            tr[2] = b'F';
            tr[3] = b'T';
            tr[4] = b'R';
            tr[5] = b'0' + p as u8;
            tr[6] = b'0';
            st.faces[base + 3] = self.wad.find(&tr);
            let mut tl = [0u8; 8];
            tl[0] = b'S';
            tl[1] = b'T';
            tl[2] = b'F';
            tl[3] = b'T';
            tl[4] = b'L';
            tl[5] = b'0' + p as u8;
            tl[6] = b'0';
            st.faces[base + 4] = self.wad.find(&tl);
            let mut ou = [0u8; 8];
            ou[0] = b'S';
            ou[1] = b'T';
            ou[2] = b'F';
            ou[3] = b'O';
            ou[4] = b'U';
            ou[5] = b'C';
            ou[6] = b'H';
            ou[7] = b'0' + p as u8;
            st.faces[base + 5] = self.wad.find(&ou);
            let mut ev = [0u8; 8];
            ev[0] = b'S';
            ev[1] = b'T';
            ev[2] = b'F';
            ev[3] = b'E';
            ev[4] = b'V';
            ev[5] = b'L';
            ev[6] = b'0' + p as u8;
            st.faces[base + 6] = self.wad.find(&ev);
            let mut ki = [0u8; 8];
            ki[0] = b'S';
            ki[1] = b'T';
            ki[2] = b'F';
            ki[3] = b'K';
            ki[4] = b'I';
            ki[5] = b'L';
            ki[6] = b'L';
            ki[7] = b'0' + p as u8;
            st.faces[base + 7] = self.wad.find(&ki);
            p = p + 1;
        }
        st.faces[ST_GODFACE as usize] = self.wad.find_str("STFGOD0");
        st.faces[ST_DEADFACE as usize] = self.wad.find_str("STFDEAD0");
        let mut fb = [0u8; 8];
        fb[0] = b'S';
        fb[1] = b'T';
        fb[2] = b'F';
        fb[3] = b'B';
        fb[4] = b'0' + cp as u8;
        st.faceback = self.wad.find(&fb);
    }

    // ST_Ticker (st_stuff.c): clock, one M_Random, update
    // the widgets (face + keyboxes), remember health.
    pub fn st_ticker(&mut self) {
        let cp = self.game.console_player;
        self.st.clock = self.st.clock + 1;
        self.st.random_number = self.random.next() as i32;
        // ST_updateWidgets: keyboxes and the face.
        let mut i: usize = 0;
        while i < 3 {
            self.st.keyboxes[i] = if self.game.players[cp].cards[i] {
                i as i32
            } else {
                -1
            };
            if self.game.players[cp].cards[i + 3] {
                self.st.keyboxes[i] = (i + 3) as i32;
            }
            i = i + 1;
        }
        // Borrow the player and mobjs for the face update
        // (disjoint fields of self, so the mutable status
        // bar borrow and the immutable player borrow
        // coexist).
        let cp2 = self.game.console_player;
        update_face_widget(
            &mut self.st,
            &self.game.players[cp2],
            &self.level.mobjs,
        );
        self.st.old_health = self.game.players[cp].health;
    }

    // ST_doPaletteStuff (st_stuff.c): damage red (palettes
    // 1..8), bonus gold (9..12), radiation green (13);
    // berserk fades out slowly (12 - strength>>6). Chex
    // Quest never shows red — it shows the radiation
    // palette instead.
    fn st_do_palette_stuff(&mut self) {
        let cp = self.game.console_player;
        let p = &self.game.players[cp];
        let mut cnt = p.damagecount;
        let strength = p.powers[PowerType::Strength.as_usize()];
        if strength != 0 {
            let bzc = 12 - (strength >> 6);
            if bzc > cnt {
                cnt = bzc;
            }
        }
        let palette: i32 = if cnt != 0 {
            let mut pal = (cnt + 7) >> 3;
            if pal >= 8 {
                pal = 7;
            }
            pal + 1
        } else if p.bonuscount != 0 {
            let mut pal = (p.bonuscount + 7) >> 3;
            if pal >= 4 {
                pal = 3;
            }
            pal + 9
        } else if p.powers[PowerType::Ironfeet.as_usize()] > 4 * 32
            || (p.powers[PowerType::Ironfeet.as_usize()] & 8) != 0
        {
            13
        } else {
            0
        };
        let palette = if self.identity.version == crate::d_iwad::GameVersion::ExeChex
            && palette >= 1
            && palette < 9
        {
            13
        } else {
            palette
        };
        if palette != self.st.palette {
            self.st.palette = palette;
            self.video.set_palette(palette);
        }
    }

    // ST_Drawer (st_stuff.c): palette shifts, then the bar
    // and widgets when the status bar is on (fullscreen
    // hides it, unless the automap is up). The guest
    // redraws the whole bar each frame.
    pub fn st_drawer(&mut self, fullscreen: bool) {
        let automap = self.game.automap_active;
        self.st.statusbar_on = !fullscreen || automap;
        self.st_do_palette_stuff();
        if !self.st.statusbar_on {
            return;
        }
        let cp = self.game.console_player;
        let deathmatch = self.game.deathmatch != 0;
        // Background.
        if let Some(idx) = self.st.sbar {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, 0, ST_Y, patch);
        }
        if self.game.netgame {
            if let Some(idx) = self.st.faceback {
                let patch = self.wad.data(idx);
                v_video::draw_patch(&mut self.video, 0, ST_Y, patch);
            }
        }
        let p = &self.game.players[cp];
        // Ready-weapon ammo (1994 when the weapon has none).
        let ready_ammo: i32 = match WEAPONINFO[p.readyweapon.as_usize()].ammo {
            AmmoType::NoAmmo => LARGEAMMO,
            a => p.ammo[a.as_usize()],
        };
        let tallnum = self.st.tallnum;
        let shortnum = self.st.shortnum;
        let minus = self.st.sttminus;
        draw_num(
            &mut self.video,
            &self.wad,
            &tallnum,
            minus,
            ST_AMMOX,
            ST_AMMOY,
            3,
            ready_ammo,
        );
        // Ammo counts and maxima (all four kinds).
        let mut i: usize = 0;
        while i < 4 {
            draw_num(
                &mut self.video,
                &self.wad,
                &shortnum,
                minus,
                ST_AMMO0X,
                ST_AMMO_YS[i],
                3,
                p.ammo[i],
            );
            draw_num(
                &mut self.video,
                &self.wad,
                &shortnum,
                minus,
                ST_MAXAMMO0X,
                ST_AMMO_YS[i],
                3,
                p.maxammo[i],
            );
            i = i + 1;
        }
        // Health and armor percents.
        let percent = self.st.tallpercent;
        draw_percent(
            &mut self.video,
            &self.wad,
            &tallnum,
            percent,
            minus,
            ST_HEALTHX,
            ST_HEALTHY,
            p.health,
        );
        draw_percent(
            &mut self.video,
            &self.wad,
            &tallnum,
            percent,
            minus,
            ST_ARMORX,
            ST_ARMORY,
            p.armorpoints,
        );
        // Arms background and weapon icons.
        if !deathmatch {
            if let Some(idx) = self.wad.find_str("STARMS") {
                let patch = self.wad.data(idx);
                v_video::draw_patch(&mut self.video, ST_ARMSBGX, ST_ARMSBGY, patch);
            }
            let mut w: usize = 0;
            while w < 6 {
                let x = ST_ARMSX + ((w % 3) as i32) * 12;
                let y = ST_ARMSY + ((w / 3) as i32) * 10;
                if p.weaponowned[w + 1] {
                    // Yellow: the shortnum digit for the
                    // weapon number (arms[i][1]).
                    if let Some(idx) = shortnum[w + 2] {
                        let patch = self.wad.data(idx);
                        v_video::draw_patch(&mut self.video, x, y, patch);
                    }
                } else if let Some(idx) = self.st.arms_grey[w] {
                    let patch = self.wad.data(idx);
                    v_video::draw_patch(&mut self.video, x, y, patch);
                }
                w = w + 1;
            }
        }
        // The face.
        let faces = self.st.faces;
        draw_multicon(
            &mut self.video,
            &self.wad,
            &faces,
            ST_FACESX,
            ST_FACESY,
            self.st.face_index,
        );
        // Keycards / skull keys.
        let mut k: usize = 0;
        while k < 3 {
            let kb = self.st.keyboxes[k];
            if kb >= 0 && (kb as usize) < 6 {
                if let Some(idx) = self.st.keys[kb as usize] {
                    let patch = self.wad.data(idx);
                    v_video::draw_patch(&mut self.video, ST_KEY0X, ST_KEY_YS[k], patch);
                }
            }
            k = k + 1;
        }
        // Frags (deathmatch only; the guest never runs one,
        // but the widget is here for completeness).
        if deathmatch {
            let mut frags = 0i32;
            let mut j: usize = 0;
            while j < 4 {
                if j != cp {
                    frags = frags + p.frags[j];
                } else {
                    frags = frags - p.frags[j];
                }
                j = j + 1;
            }
            draw_num(
                &mut self.video,
                &self.wad,
                &tallnum,
                minus,
                ST_FRAGSX,
                ST_FRAGSY,
                2,
                frags,
            );
        }
        self.st.first_time = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn status_bar_patches_resolve() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.st_start();
        assert!(doom.st.sbar.is_some());
        assert!(doom.st.tallnum.iter().all(|p| p.is_some()));
        assert!(doom.st.shortnum.iter().all(|p| p.is_some()));
        assert!(doom.st.tallpercent.is_some());
        assert!(doom.st.sttminus.is_some());
        assert!(doom.st.arms_grey.iter().all(|p| p.is_some()));
        assert!(doom.st.keys.iter().all(|p| p.is_some()));
        assert!(doom.st.faces.iter().all(|p| p.is_some()));
    }

    #[test]
    fn status_bar_draws_health_ammo_and_face() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.st_start();
        doom.st_drawer(false);
        // The bar background (STBAR) covers rows 168..199:
        // the backscreen flat must be gone there.
        let mut flat_pixels = 0usize;
        let mut y: usize = 168;
        while y < 200 {
            let mut x: usize = 0;
            while x < 320 {
                if doom.video.frame[y * 320 + x] == 0 {
                    flat_pixels = flat_pixels + 1;
                }
                x = x + 1;
            }
            y = y + 1;
        }
        // STBAR is mostly non-zero; the flat is uniform.
        // (The exact count is WAD-dependent; require the
        // rows to be mostly drawn, not blank.)
        assert!(flat_pixels < 320 * 32 / 2);
        // The face patch (STFST00, 24x29 at 143,168) drew
        // non-zero pixels in its box.
        let mut face_pixels = 0usize;
        let mut yy: usize = 168;
        while yy < 197 {
            let mut xx: usize = 143;
            while xx < 167 {
                if doom.video.frame[yy * 320 + xx] != 0 {
                    face_pixels = face_pixels + 1;
                }
                xx = xx + 1;
            }
            yy = yy + 1;
        }
        assert!(face_pixels > 50);
    }

    #[test]
    fn face_pain_offset_follows_health() {
        // Vanilla ST_calcPainOffset: 8 * ((100-health)*5
        // / 101) — the pain level only moves every ~20
        // health, so 80 is still pain level 0.
        let mut st = StatusBar::new();
        assert_eq!(calc_pain_offset(&mut st, 100), 0);
        assert_eq!(calc_pain_offset(&mut st, 80), 0);
        assert_eq!(calc_pain_offset(&mut st, 60), 8);
        assert_eq!(calc_pain_offset(&mut st, 40), 16);
        assert_eq!(calc_pain_offset(&mut st, 20), 24);
        assert_eq!(calc_pain_offset(&mut st, 1), 32);
        assert_eq!(calc_pain_offset(&mut st, 0), 32);
        // Cached while health is unchanged.
        assert_eq!(calc_pain_offset(&mut st, 0), 32);
    }

    #[test]
    fn face_goes_dead_at_zero_health() {
        let mut st = StatusBar::new();
        let mut plyr = GamePlayer::new();
        plyr.health = 0;
        let mobjs: Vec<Mobj> = Vec::new();
        update_face_widget(&mut st, &plyr, &mobjs);
        assert_eq!(st.face_index, ST_DEADFACE);
        assert_eq!(st.priority, 9);
    }

    #[test]
    fn face_goes_god_with_godmode() {
        let mut st = StatusBar::new();
        let mut plyr = GamePlayer::new();
        plyr.cheats = crate::p_user::CF_GODMODE;
        let mobjs: Vec<Mobj> = Vec::new();
        update_face_widget(&mut st, &plyr, &mobjs);
        assert_eq!(st.face_index, ST_GODFACE);
    }
}
