// am_map.c — the automap.
//
// Toggle on Tab (or the gamepad X button, which the input
// pump maps to KEY_TAB). Follow mode is on by default;
// arrows pan when follow is off, '='/'-' zoom, '0'
// max-zooms (saving/restoring the scale), 'f' toggles
// follow, 'g' the grid, 'm' drops a numbered mark, 'c'
// clears marks. The iddt cheat (0/1/2: full map / things)
// lives in m_cheat; this module owns the `cheating`
// level it cycles.
//
// Drawing (AM_Drawer): clear to BACKGROUND over the view
// rows 0..167, grid lines every 128 map units, walls by
// the vanilla colour rules, the player arrow (cheat arrow
// when cheating), things as thin triangles when
// cheating==2, a crosshair pixel, and the numbered marks.
// Lines are Cohen-Sutherland clipped (AM_clipMline) and
// Bresenham drawn (AM_drawFline), exactly as vanilla.

use crate::doom::Doom;
use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACUNIT};
use crate::input;
use crate::p_mapdata::MAPBLOCKSIZE;
use crate::tables::{fine_cosine, fine_sine, Angle};
use crate::video::Video;

pub const AM_NUMMARKPOINTS: usize = 10;
pub const AM_F_W: i32 = 320;
pub const AM_F_H: i32 = 168;

// Palette indices (am_map.c colour bases).
pub const AM_BACKGROUND: u8 = 0;
pub const AM_YOURCOLORS: u8 = 209; // WHITE (256-47)
pub const AM_WALLCOLORS: u8 = 176; // REDS (256-5*16)
pub const AM_TSWALLCOLORS: u8 = 96; // GRAYS (6*16)
pub const AM_FDWALLCOLORS: u8 = 64; // BROWNS (4*16)
pub const AM_CDWALLCOLORS: u8 = 231; // YELLOWS (256-32+7)
pub const AM_THINGCOLORS: u8 = 112; // GREENS (7*16)
pub const AM_GRIDCOLORS: u8 = 104; // GRAYS + GRAYSRANGE/2
pub const AM_XHAIRCOLORS: u8 = 96; // GRAYS
pub const AM_ALLMAPCOLOR: u8 = 99; // GRAYS+3

pub const AM_M_ZOOMIN: Fixed = 66846; // (int) (1.02*FRACUNIT)
pub const AM_M_ZOOMOUT: Fixed = 64250; // (int) (FRACUNIT/1.02)
pub const AM_F_PANINC: i32 = 4;

// PLAYERRADIUS (p_local.h): 16*FRACUNIT.
pub const AM_PLAYERRADIUS: Fixed = 16 * FRACUNIT;

// The player arrow (am_map.c player_arrow), R =
// (8*PLAYERRADIUS)/7.
pub const AM_ARROW_R: Fixed = (8 * AM_PLAYERRADIUS) / 7;
pub const PLAYER_ARROW: [((Fixed, Fixed), (Fixed, Fixed)); 7] = [
    ((-AM_ARROW_R + AM_ARROW_R / 8, 0), (AM_ARROW_R, 0)),
    ((AM_ARROW_R, 0), (AM_ARROW_R - AM_ARROW_R / 2, AM_ARROW_R / 4)),
    ((AM_ARROW_R, 0), (AM_ARROW_R - AM_ARROW_R / 2, -AM_ARROW_R / 4)),
    (
        (-AM_ARROW_R + AM_ARROW_R / 8, 0),
        (-AM_ARROW_R - AM_ARROW_R / 8, AM_ARROW_R / 4),
    ),
    (
        (-AM_ARROW_R + AM_ARROW_R / 8, 0),
        (-AM_ARROW_R - AM_ARROW_R / 8, -AM_ARROW_R / 4),
    ),
    (
        (-AM_ARROW_R + 3 * AM_ARROW_R / 8, 0),
        (-AM_ARROW_R + AM_ARROW_R / 8, AM_ARROW_R / 4),
    ),
    (
        (-AM_ARROW_R + 3 * AM_ARROW_R / 8, 0),
        (-AM_ARROW_R + AM_ARROW_R / 8, -AM_ARROW_R / 4),
    ),
];

pub const CHEAT_ARROW: [((Fixed, Fixed), (Fixed, Fixed)); 16] = [
    ((-AM_ARROW_R + AM_ARROW_R / 8, 0), (AM_ARROW_R, 0)),
    ((AM_ARROW_R, 0), (AM_ARROW_R - AM_ARROW_R / 2, AM_ARROW_R / 6)),
    ((AM_ARROW_R, 0), (AM_ARROW_R - AM_ARROW_R / 2, -AM_ARROW_R / 6)),
    (
        (-AM_ARROW_R + AM_ARROW_R / 8, 0),
        (-AM_ARROW_R - AM_ARROW_R / 8, AM_ARROW_R / 6),
    ),
    (
        (-AM_ARROW_R + AM_ARROW_R / 8, 0),
        (-AM_ARROW_R - AM_ARROW_R / 8, -AM_ARROW_R / 6),
    ),
    (
        (-AM_ARROW_R + 3 * AM_ARROW_R / 8, 0),
        (-AM_ARROW_R + AM_ARROW_R / 8, AM_ARROW_R / 6),
    ),
    (
        (-AM_ARROW_R + 3 * AM_ARROW_R / 8, 0),
        (-AM_ARROW_R + AM_ARROW_R / 8, -AM_ARROW_R / 6),
    ),
    ((-AM_ARROW_R / 2, 0), (-AM_ARROW_R / 2, -AM_ARROW_R / 6)),
    (
        (-AM_ARROW_R / 2, -AM_ARROW_R / 6),
        (-AM_ARROW_R / 2 + AM_ARROW_R / 6, -AM_ARROW_R / 6),
    ),
    (
        (-AM_ARROW_R / 2 + AM_ARROW_R / 6, -AM_ARROW_R / 6),
        (-AM_ARROW_R / 2 + AM_ARROW_R / 6, AM_ARROW_R / 4),
    ),
    ((-AM_ARROW_R / 6, 0), (-AM_ARROW_R / 6, -AM_ARROW_R / 6)),
    ((-AM_ARROW_R / 6, -AM_ARROW_R / 6), (0, -AM_ARROW_R / 6)),
    ((0, -AM_ARROW_R / 6), (0, AM_ARROW_R / 4)),
    ((AM_ARROW_R / 6, AM_ARROW_R / 4), (AM_ARROW_R / 6, -AM_ARROW_R / 7)),
    (
        (AM_ARROW_R / 6, -AM_ARROW_R / 7),
        (AM_ARROW_R / 6 + AM_ARROW_R / 32, -AM_ARROW_R / 7 - AM_ARROW_R / 32),
    ),
    (
        (
            AM_ARROW_R / 6 + AM_ARROW_R / 32,
            -AM_ARROW_R / 7 - AM_ARROW_R / 32,
        ),
        (AM_ARROW_R / 6 + AM_ARROW_R / 10, -AM_ARROW_R / 7),
    ),
];

// The thing triangle (am_map.c thintriangle_guy), R =
// FRACUNIT, drawn at scale 16<<FRACBITS.
pub const THIN_TRIANGLE: [((Fixed, Fixed), (Fixed, Fixed)); 3] = [
    ((-FRACUNIT / 2, -(7 * FRACUNIT / 10)), (FRACUNIT, 0)),
    ((FRACUNIT, 0), (-FRACUNIT / 2, 7 * FRACUNIT / 10)),
    (
        (-FRACUNIT / 2, 7 * FRACUNIT / 10),
        (-FRACUNIT / 2, -(7 * FRACUNIT / 10)),
    ),
];

// Line flags (doomdata.h).
pub const ML_DONTDRAW: i32 = 128;
pub const ML_MAPPED: i32 = 256;
pub const ML_SECRET: i32 = 32;

// The automap state (am_map.c statics).
pub struct Automap {
    pub f_x: i32,
    pub f_y: i32,
    pub f_w: i32,
    pub f_h: i32,
    pub m_x: Fixed,
    pub m_y: Fixed,
    pub m_x2: Fixed,
    pub m_y2: Fixed,
    pub m_w: Fixed,
    pub m_h: Fixed,
    pub min_x: Fixed,
    pub min_y: Fixed,
    pub max_x: Fixed,
    pub max_y: Fixed,
    pub max_w: Fixed,
    pub max_h: Fixed,
    pub min_w: Fixed,
    pub min_h: Fixed,
    pub min_scale_mtof: Fixed,
    pub max_scale_mtof: Fixed,
    pub scale_mtof: Fixed,
    pub scale_ftom: Fixed,
    pub old_m_x: Fixed,
    pub old_m_y: Fixed,
    pub old_m_w: Fixed,
    pub old_m_h: Fixed,
    pub f_oldloc_x: Fixed,
    pub f_oldloc_y: Fixed,
    pub m_paninc_x: Fixed,
    pub m_paninc_y: Fixed,
    pub mtof_zoommul: Fixed,
    pub ftom_zoommul: Fixed,
    pub followplayer: bool,
    pub grid: bool,
    pub cheating: i32,
    pub bigstate: bool,
    pub markpoints: [(Fixed, Fixed); AM_NUMMARKPOINTS],
    pub markpointnum: usize,
    pub marknums: [Option<usize>; 10],
    pub stopped: bool,
    pub lastlevel: i32,
    pub lastepisode: i32,
    pub plr: usize,
    pub amclock: i32,
}

impl Automap {
    pub fn new() -> Automap {
        Automap {
            f_x: 0,
            f_y: 0,
            f_w: AM_F_W,
            f_h: AM_F_H,
            m_x: 0,
            m_y: 0,
            m_x2: 0,
            m_y2: 0,
            m_w: 0,
            m_h: 0,
            min_x: 0,
            min_y: 0,
            max_x: 0,
            max_y: 0,
            max_w: 0,
            max_h: 0,
            min_w: 0,
            min_h: 0,
            min_scale_mtof: 0,
            max_scale_mtof: 0,
            scale_mtof: 13107, // INITSCALEMTOF (.2*FRACUNIT)
            scale_ftom: 0,
            old_m_x: 0,
            old_m_y: 0,
            old_m_w: 0,
            old_m_h: 0,
            f_oldloc_x: i32::MAX,
            f_oldloc_y: 0,
            m_paninc_x: 0,
            m_paninc_y: 0,
            mtof_zoommul: FRACUNIT,
            ftom_zoommul: FRACUNIT,
            followplayer: true,
            grid: false,
            cheating: 0,
            bigstate: false,
            markpoints: [(-1, 0); AM_NUMMARKPOINTS],
            markpointnum: 0,
            marknums: [None; 10],
            stopped: true,
            lastlevel: -1,
            lastepisode: -1,
            plr: 0,
            amclock: 0,
        }
    }
}

// Map -> frame-buffer and frame-buffer -> map scaling.
fn mtof(am: &Automap, x: Fixed) -> i32 {
    (fixed_mul(x, am.scale_mtof) >> 16) as i32
}

fn ftom(am: &Automap, x: i32) -> Fixed {
    fixed_mul(x << 16, am.scale_ftom)
}

fn cxmtof(am: &Automap, x: Fixed) -> i32 {
    am.f_x + mtof(am, x - am.m_x)
}

fn cymtof(am: &Automap, y: Fixed) -> i32 {
    am.f_y + (am.f_h - mtof(am, y - am.m_y))
}

impl Doom {
    // AM_LevelInit (am_map.c): window geometry, clear the
    // marks, find the zoom range.
    fn am_level_init(&mut self) {
        self.am.f_x = 0;
        self.am.f_y = 0;
        self.am.f_w = AM_F_W;
        self.am.f_h = AM_F_H;
        self.am_clear_marks();
        self.am_find_min_max_boundaries();
        // scale_mtof = min_scale_mtof / 0.7 (as a fixed
        // ratio: (0.7*FRACUNIT) = 45875).
        self.am.scale_mtof = fixed_div(self.am.min_scale_mtof, 45875);
        if self.am.scale_mtof > self.am.max_scale_mtof {
            self.am.scale_mtof = self.am.min_scale_mtof;
        }
        self.am.scale_ftom = fixed_div(FRACUNIT, self.am.scale_mtof);
    }

    // AM_findMinMaxBoundaries (am_map.c): the bounding box
    // of all vertices sets the zoom range.
    fn am_find_min_max_boundaries(&mut self) {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        let mut i: usize = 0;
        while i < self.level.vertexes.len() {
            let v = &self.level.vertexes[i];
            if v.x < min_x {
                min_x = v.x;
            } else if v.x > max_x {
                max_x = v.x;
            }
            if v.y < min_y {
                min_y = v.y;
            } else if v.y > max_y {
                max_y = v.y;
            }
            i = i + 1;
        }
        self.am.min_x = min_x;
        self.am.min_y = min_y;
        self.am.max_x = max_x;
        self.am.max_y = max_y;
        self.am.max_w = max_x - min_x;
        self.am.max_h = max_y - min_y;
        self.am.min_w = 2 * AM_PLAYERRADIUS;
        self.am.min_h = 2 * AM_PLAYERRADIUS;
        let a = fixed_div(self.am.f_w << 16, self.am.max_w);
        let b = fixed_div(self.am.f_h << 16, self.am.max_h);
        self.am.min_scale_mtof = if a < b { a } else { b };
        self.am.max_scale_mtof = fixed_div(self.am.f_h << 16, 2 * AM_PLAYERRADIUS);
    }

    // AM_changeWindowLoc (am_map.c): apply the pan
    // increment, clamping the window centre to the map.
    fn am_change_window_loc(&mut self) {
        if self.am.m_paninc_x != 0 || self.am.m_paninc_y != 0 {
            self.am.followplayer = false;
            self.am.f_oldloc_x = i32::MAX;
        }
        self.am.m_x = self.am.m_x + self.am.m_paninc_x;
        self.am.m_y = self.am.m_y + self.am.m_paninc_y;
        if self.am.m_x + self.am.m_w / 2 > self.am.max_x {
            self.am.m_x = self.am.max_x - self.am.m_w / 2;
        } else if self.am.m_x + self.am.m_w / 2 < self.am.min_x {
            self.am.m_x = self.am.min_x - self.am.m_w / 2;
        }
        if self.am.m_y + self.am.m_h / 2 > self.am.max_y {
            self.am.m_y = self.am.max_y - self.am.m_h / 2;
        } else if self.am.m_y + self.am.m_h / 2 < self.am.min_y {
            self.am.m_y = self.am.min_y - self.am.m_h / 2;
        }
        self.am.m_x2 = self.am.m_x + self.am.m_w;
        self.am.m_y2 = self.am.m_y + self.am.m_h;
    }

    // AM_activateNewScale (am_map.c): re-centre the window
    // on the new scale.
    fn am_activate_new_scale(&mut self) {
        self.am.m_x = self.am.m_x + self.am.m_w / 2;
        self.am.m_y = self.am.m_y + self.am.m_h / 2;
        let fw = self.am.f_w;
        let fh = self.am.f_h;
        self.am.m_w = ftom(&self.am, fw);
        self.am.m_h = ftom(&self.am, fh);
        self.am.m_x = self.am.m_x - self.am.m_w / 2;
        self.am.m_y = self.am.m_y - self.am.m_h / 2;
        self.am.m_x2 = self.am.m_x + self.am.m_w;
        self.am.m_y2 = self.am.m_y + self.am.m_h;
    }

    // AM_saveScaleAndLoc / AM_restoreScaleAndLoc.
    fn am_save_scale_and_loc(&mut self) {
        self.am.old_m_x = self.am.m_x;
        self.am.old_m_y = self.am.m_y;
        self.am.old_m_w = self.am.m_w;
        self.am.old_m_h = self.am.m_h;
    }

    fn am_restore_scale_and_loc(&mut self) {
        self.am.m_w = self.am.old_m_w;
        self.am.m_h = self.am.old_m_h;
        if !self.am.followplayer {
            self.am.m_x = self.am.old_m_x;
            self.am.m_y = self.am.old_m_y;
        } else {
            let plr = self.am.plr;
            if let Some(mo) = self.game.players[plr].mo {
                if mo < self.level.mobjs.len() {
                    self.am.m_x = self.level.mobjs[mo].x - self.am.m_w / 2;
                    self.am.m_y = self.level.mobjs[mo].y - self.am.m_h / 2;
                }
            }
        }
        self.am.m_x2 = self.am.m_x + self.am.m_w;
        self.am.m_y2 = self.am.m_y + self.am.m_h;
        self.am.scale_mtof = fixed_div(self.am.f_w << 16, self.am.m_w);
        self.am.scale_ftom = fixed_div(FRACUNIT, self.am.scale_mtof);
    }

    // AM_minOutWindowScale / AM_maxOutWindowScale.
    fn am_min_out_window_scale(&mut self) {
        self.am.scale_mtof = self.am.min_scale_mtof;
        self.am.scale_ftom = fixed_div(FRACUNIT, self.am.scale_mtof);
        self.am_activate_new_scale();
    }

    fn am_max_out_window_scale(&mut self) {
        self.am.scale_mtof = self.am.max_scale_mtof;
        self.am.scale_ftom = fixed_div(FRACUNIT, self.am.scale_mtof);
        self.am_activate_new_scale();
    }

    // AM_changeWindowScale (am_map.c).
    fn am_change_window_scale(&mut self) {
        self.am.scale_mtof = fixed_mul(self.am.scale_mtof, self.am.mtof_zoommul);
        self.am.scale_ftom = fixed_div(FRACUNIT, self.am.scale_mtof);
        if self.am.scale_mtof < self.am.min_scale_mtof {
            self.am_min_out_window_scale();
        } else if self.am.scale_mtof > self.am.max_scale_mtof {
            self.am_max_out_window_scale();
        } else {
            self.am_activate_new_scale();
        }
    }

    // AM_doFollowPlayer (am_map.c).
    fn am_do_follow_player(&mut self) {
        let plr = self.am.plr;
        if let Some(mo) = self.game.players[plr].mo {
            if mo < self.level.mobjs.len() {
                let (mx, my) = (self.level.mobjs[mo].x, self.level.mobjs[mo].y);
                if self.am.f_oldloc_x != mx || self.am.f_oldloc_y != my {
                    let am = &self.am;
                    let nx = ftom(am, mtof(am, mx)) - am.m_w / 2;
                    let ny = ftom(am, mtof(am, my)) - am.m_h / 2;
                    self.am.m_x = nx;
                    self.am.m_y = ny;
                    self.am.m_x2 = nx + self.am.m_w;
                    self.am.m_y2 = ny + self.am.m_h;
                    self.am.f_oldloc_x = mx;
                    self.am.f_oldloc_y = my;
                }
            }
        }
    }

    // AM_clearMarks / AM_addMark.
    pub fn am_clear_marks(&mut self) {
        let mut i: usize = 0;
        while i < AM_NUMMARKPOINTS {
            self.am.markpoints[i] = (-1, 0);
            i = i + 1;
        }
        self.am.markpointnum = 0;
    }

    fn am_add_mark(&mut self) {
        let n = self.am.markpointnum;
        self.am.markpoints[n] = (
            self.am.m_x + self.am.m_w / 2,
            self.am.m_y + self.am.m_h / 2,
        );
        self.am.markpointnum = (n + 1) % AM_NUMMARKPOINTS;
    }

    // AM_Start (am_map.c): (re)initialise for this level
    // when the level changed, centre on the player.
    pub fn am_start(&mut self) {
        if !self.am.stopped {
            self.am_stop();
        }
        self.am.stopped = false;
        if self.am.lastlevel != self.game.map || self.am.lastepisode != self.game.episode {
            self.am_level_init();
            self.am.lastlevel = self.game.map;
            self.am.lastepisode = self.game.episode;
        }
        // AM_initVariables.
        self.game.automap_active = true;
        self.am.f_oldloc_x = i32::MAX;
        self.am.amclock = 0;
        self.am.m_paninc_x = 0;
        self.am.m_paninc_y = 0;
        self.am.ftom_zoommul = FRACUNIT;
        self.am.mtof_zoommul = FRACUNIT;
        let fw = self.am.f_w;
        let fh = self.am.f_h;
        self.am.m_w = ftom(&self.am, fw);
        self.am.m_h = ftom(&self.am, fh);
        let cp = self.game.console_player;
        let mut plr = cp;
        if !self.game.player_in_game[cp] {
            let mut p: usize = 0;
            while p < 4 {
                if self.game.player_in_game[p] {
                    plr = p;
                    break;
                }
                p = p + 1;
            }
        }
        self.am.plr = plr;
        if let Some(mo) = self.game.players[plr].mo {
            if mo < self.level.mobjs.len() {
                self.am.m_x = self.level.mobjs[mo].x - self.am.m_w / 2;
                self.am.m_y = self.level.mobjs[mo].y - self.am.m_h / 2;
            }
        }
        self.am_change_window_loc();
        self.am.old_m_x = self.am.m_x;
        self.am.old_m_y = self.am.m_y;
        self.am.old_m_w = self.am.m_w;
        self.am.old_m_h = self.am.m_h;
        // AM_loadPics (AMMNUM0..9).
        let mut i: usize = 0;
        while i < 10 {
            let mut name = [0u8; 8];
            name[0] = b'A';
            name[1] = b'M';
            name[2] = b'M';
            name[3] = b'N';
            name[4] = b'U';
            name[5] = b'M';
            name[6] = b'0' + i as u8;
            self.am.marknums[i] = self.wad.find(&name);
            i = i + 1;
        }
    }

    // AM_Stop (am_map.c).
    pub fn am_stop(&mut self) {
        self.game.automap_active = false;
        self.am.stopped = true;
    }

    // AM_Responder, key-down half (am_map.c). The pan and
    // zoom keys are held-state: the ticker reads them from
    // DoomKeys, so this only handles the toggles, the mark
    // keys and the map toggle itself. Returns true when the
    // key is eaten. Pan keys while following return false
    // (vanilla lets them fall through).
    pub fn am_responder(&mut self, key: u8) -> bool {
        if !self.game.automap_active {
            if key == input::KEY_TAB {
                self.am_start();
                return true;
            }
            return false;
        }
        match key {
            input::KEY_TAB => {
                self.am.bigstate = false;
                self.am_stop();
                true
            }
            b'0' => {
                self.am.bigstate = !self.am.bigstate;
                if self.am.bigstate {
                    self.am_save_scale_and_loc();
                    self.am_min_out_window_scale();
                } else {
                    self.am_restore_scale_and_loc();
                }
                true
            }
            b'f' => {
                self.am.followplayer = !self.am.followplayer;
                self.am.f_oldloc_x = i32::MAX;
                let cp = self.game.console_player;
                let msg = if self.am.followplayer {
                    "Follow Mode ON"
                } else {
                    "Follow Mode OFF"
                };
                self.set_player_message(cp, msg);
                true
            }
            b'g' => {
                self.am.grid = !self.am.grid;
                let cp = self.game.console_player;
                let msg = if self.am.grid { "Grid ON" } else { "Grid OFF" };
                self.set_player_message(cp, msg);
                true
            }
            b'm' => {
                let n = self.am.markpointnum;
                let mut buf = [0u8; 32];
                let head = b"Marked Spot ";
                let mut k: usize = 0;
                while k < head.len() {
                    buf[k] = head[k];
                    k = k + 1;
                }
                buf[k] = b'0' + n as u8;
                let cp = self.game.console_player;
                self.set_player_message_buf(cp, &buf, k + 1);
                self.am_add_mark();
                true
            }
            b'c' => {
                self.am_clear_marks();
                let cp = self.game.console_player;
                self.set_player_message(cp, "All Marks Cleared");
                true
            }
            input::KEY_RIGHTARROW | input::KEY_LEFTARROW | input::KEY_UPARROW
            | input::KEY_DOWNARROW | input::KEY_EQUALS | input::KEY_MINUS => {
                // Pan/zoom are held-state (the ticker reads
                // DoomKeys); the edge itself is eaten only
                // when it can act — pan keys do nothing
                // while following.
                match key {
                    input::KEY_RIGHTARROW
                    | input::KEY_LEFTARROW
                    | input::KEY_UPARROW
                    | input::KEY_DOWNARROW => !self.am.followplayer,
                    _ => true,
                }
            }
            _ => false,
        }
    }

    // AM_Ticker (am_map.c): follow, zoom and pan from the
    // held keys. (AM_updateLightLev is commented out in
    // vanilla, so lightlev stays 0.)
    pub fn am_ticker(&mut self) {
        if !self.game.automap_active {
            return;
        }
        self.am.amclock = self.am.amclock + 1;
        if self.am.followplayer {
            self.am_do_follow_player();
        }
        // Zoom: '=' zooms in, '-' zooms out (held).
        let (zoom_mtof, zoom_ftom) = if self.keys.is_down(input::KEY_EQUALS) {
            (AM_M_ZOOMIN, AM_M_ZOOMOUT)
        } else if self.keys.is_down(input::KEY_MINUS) {
            (AM_M_ZOOMOUT, AM_M_ZOOMIN)
        } else {
            (FRACUNIT, FRACUNIT)
        };
        self.am.mtof_zoommul = zoom_mtof;
        self.am.ftom_zoommul = zoom_ftom;
        if zoom_ftom != FRACUNIT {
            self.am_change_window_scale();
        }
        // Pan: arrows, only when not following.
        if !self.am.followplayer {
            let mut px: Fixed = 0;
            let mut py: Fixed = 0;
            if self.keys.is_down(input::KEY_RIGHTARROW) {
                px = ftom(&self.am, AM_F_PANINC);
            } else if self.keys.is_down(input::KEY_LEFTARROW) {
                px = -ftom(&self.am, AM_F_PANINC);
            }
            if self.keys.is_down(input::KEY_UPARROW) {
                py = ftom(&self.am, AM_F_PANINC);
            } else if self.keys.is_down(input::KEY_DOWNARROW) {
                py = -ftom(&self.am, AM_F_PANINC);
            }
            self.am.m_paninc_x = px;
            self.am.m_paninc_y = py;
            if px != 0 || py != 0 {
                self.am_change_window_loc();
            }
        }
    }

    // AM_clipMline (am_map.c): Cohen-Sutherland clipping
    // of a map line to the window, in frame-buffer coords.
    // Returns the clipped endpoints, or None.
    fn am_clip_mline(
        am: &Automap,
        ax: Fixed,
        ay: Fixed,
        bx: Fixed,
        by: Fixed,
    ) -> Option<(i32, i32, i32, i32)> {
        const LEFT: i32 = 1;
        const RIGHT: i32 = 2;
        const BOTTOM: i32 = 4;
        const TOP: i32 = 8;
        fn outcode(am: &Automap, mx: Fixed, my: Fixed) -> i32 {
            let mut oc = 0;
            if my > am.m_y2 {
                oc |= TOP;
            } else if my < am.m_y {
                oc |= BOTTOM;
            }
            if mx < am.m_x {
                oc |= LEFT;
            } else if mx > am.m_x2 {
                oc |= RIGHT;
            }
            oc
        }
        let mut oc1 = outcode(am, ax, ay);
        let mut oc2 = outcode(am, bx, by);
        if oc1 & oc2 != 0 {
            return None;
        }
        let mut fax = cxmtof(am, ax);
        let mut fay = cymtof(am, ay);
        let mut fbx = cxmtof(am, bx);
        let mut fby = cymtof(am, by);
        fn fb_outcode(am: &Automap, mx: i32, my: i32) -> i32 {
            let mut oc = 0;
            if my < 0 {
                oc |= TOP;
            } else if my >= am.f_h {
                oc |= BOTTOM;
            }
            if mx < 0 {
                oc |= LEFT;
            } else if mx >= am.f_w {
                oc |= RIGHT;
            }
            oc
        }
        oc1 = fb_outcode(am, fax, fay);
        oc2 = fb_outcode(am, fbx, fby);
        if oc1 & oc2 != 0 {
            return None;
        }
        while oc1 | oc2 != 0 {
            let outside = if oc1 != 0 { oc1 } else { oc2 };
            let (tx, ty): (i32, i32);
            if outside & TOP != 0 {
                let dy = fay - fby;
                let dx = fbx - fax;
                tx = fax + dx * fay / dy;
                ty = 0;
            } else if outside & BOTTOM != 0 {
                let dy = fay - fby;
                let dx = fbx - fax;
                tx = fax + dx * (fay - am.f_h) / dy;
                ty = am.f_h - 1;
            } else if outside & RIGHT != 0 {
                let dy = fby - fay;
                let dx = fbx - fax;
                ty = fay + dy * (am.f_w - 1 - fax) / dx;
                tx = am.f_w - 1;
            } else if outside & LEFT != 0 {
                let dy = fby - fay;
                let dx = fbx - fax;
                ty = fay + dy * (-fax) / dx;
                tx = 0;
            } else {
                tx = 0;
                ty = 0;
            }
            if outside == oc1 {
                fax = tx;
                fay = ty;
                oc1 = fb_outcode(am, fax, fay);
            } else {
                fbx = tx;
                fby = ty;
                oc2 = fb_outcode(am, fbx, fby);
            }
            if oc1 & oc2 != 0 {
                return None;
            }
        }
        Some((fax, fay, fbx, fby))
    }

    // AM_drawFline (am_map.c): Bresenham. Out-of-bounds
    // endpoints draw nothing (vanilla prints a debug
    // counter and returns).
    fn am_draw_fline(video: &mut Video, am: &Automap, ax: i32, ay: i32, bx: i32, by: i32, color: u8) {
        if ax < 0 || ax >= am.f_w || ay < 0 || ay >= am.f_h
            || bx < 0 || bx >= am.f_w || by < 0 || by >= am.f_h
        {
            return;
        }
        let dx = bx - ax;
        let ax2 = 2 * dx.abs();
        let sx = if dx < 0 { -1 } else { 1 };
        let dy = by - ay;
        let ay2 = 2 * dy.abs();
        let sy = if dy < 0 { -1 } else { 1 };
        let mut x = ax;
        let mut y = ay;
        if ax2 > ay2 {
            let mut d = ay2 - ax2 / 2;
            loop {
                video.frame[(y as usize) * 320 + (x as usize)] = color;
                if x == bx {
                    return;
                }
                if d >= 0 {
                    y = y + sy;
                    d = d - ax2;
                }
                x = x + sx;
                d = d + ay2;
            }
        } else {
            let mut d = ax2 - ay2 / 2;
            loop {
                video.frame[(y as usize) * 320 + (x as usize)] = color;
                if y == by {
                    return;
                }
                if d >= 0 {
                    x = x + sx;
                    d = d - ay2;
                }
                y = y + sy;
                d = d + ax2;
            }
        }
    }

    // AM_drawMline: clip, then draw.
    fn am_draw_mline(
        video: &mut Video,
        am: &Automap,
        ax: Fixed,
        ay: Fixed,
        bx: Fixed,
        by: Fixed,
        color: u8,
    ) {
        if let Some((fax, fay, fbx, fby)) = Self::am_clip_mline(am, ax, ay, bx, by) {
            Self::am_draw_fline(video, am, fax, fay, fbx, fby, color);
        }
    }

    // AM_rotate (am_map.c): rotate (x, y) by angle a.
    fn am_rotate(x: &mut Fixed, y: &mut Fixed, a: Angle) {
        let cos = fine_cosine(a);
        let sin = fine_sine(a);
        let tmpx = fixed_mul(*x, cos) - fixed_mul(*y, sin);
        *y = fixed_mul(*x, sin) + fixed_mul(*y, cos);
        *x = tmpx;
    }

    // AM_drawLineCharacter (am_map.c): draw a line
    // character (the player arrow / thing triangle) at
    // (x, y), scaled and rotated.
    fn am_draw_line_character(
        video: &mut Video,
        am: &Automap,
        guy: &[((Fixed, Fixed), (Fixed, Fixed))],
        scale: Fixed,
        angle: Angle,
        color: u8,
        x: Fixed,
        y: Fixed,
    ) {
        let mut i: usize = 0;
        while i < guy.len() {
            let mut ax = guy[i].0 .0;
            let mut ay = guy[i].0 .1;
            if scale != 0 {
                ax = fixed_mul(scale, ax);
                ay = fixed_mul(scale, ay);
            }
            if angle != 0 {
                Self::am_rotate(&mut ax, &mut ay, angle);
            }
            ax = ax + x;
            ay = ay + y;
            let mut bx = guy[i].1 .0;
            let mut by = guy[i].1 .1;
            if scale != 0 {
                bx = fixed_mul(scale, bx);
                by = fixed_mul(scale, by);
            }
            if angle != 0 {
                Self::am_rotate(&mut bx, &mut by, angle);
            }
            bx = bx + x;
            by = by + y;
            Self::am_draw_mline(video, am, ax, ay, bx, by, color);
            i = i + 1;
        }
    }

    // AM_drawWalls (am_map.c).
    fn am_draw_walls(&mut self) {
        let cheating = self.am.cheating;
        let lightlev: u8 = 0;
        let allmap = self.game.players[self.game.console_player].powers
            [crate::info::PowerType::Allmap.as_usize()]
            != 0;
        let mut i: usize = 0;
        while i < self.level.lines.len() {
            let line = &self.level.lines[i];
            let (ax, ay) = (
                self.level.vertexes[line.v1].x,
                self.level.vertexes[line.v1].y,
            );
            let (bx, by) = (
                self.level.vertexes[line.v2].x,
                self.level.vertexes[line.v2].y,
            );
            let flags = line.flags;
            let special = line.special;
            let back = line.backsector;
            let front = line.frontsector;
            if cheating != 0 || (flags & ML_MAPPED) != 0 {
                if (flags & ML_DONTDRAW) != 0 && cheating == 0 {
                    i = i + 1;
                    continue;
                }
                let color: u8 = match back {
                    None => AM_WALLCOLORS + lightlev,
                    Some(b) => {
                        if special == 39 {
                            AM_WALLCOLORS + 8
                        } else if (flags & ML_SECRET) != 0 {
                            // Secret door: SECRETWALLCOLORS
                            // when cheating, WALLCOLORS
                            // otherwise — both are REDS.
                            AM_WALLCOLORS + lightlev
                        } else if self.level.sectors[b].floorheight
                            != self.level.sectors[front].floorheight
                        {
                            AM_FDWALLCOLORS + lightlev
                        } else if self.level.sectors[b].ceilingheight
                            != self.level.sectors[front].ceilingheight
                        {
                            AM_CDWALLCOLORS + lightlev
                        } else if cheating != 0 {
                            AM_TSWALLCOLORS + lightlev
                        } else {
                            // No colour in vanilla (the line
                            // is not drawn at all).
                            i = i + 1;
                            continue;
                        }
                    }
                };
                // Borrow the video and automap separately.
                let am = &self.am;
                Self::am_draw_mline(&mut self.video, am, ax, ay, bx, by, color);
            } else if allmap {
                if (flags & ML_DONTDRAW) == 0 {
                    let am = &self.am;
                    Self::am_draw_mline(&mut self.video, am, ax, ay, bx, by, AM_ALLMAPCOLOR);
                }
            }
            i = i + 1;
        }
    }

    // AM_drawPlayers (am_map.c, single player).
    fn am_draw_players(&mut self) {
        let plr = self.am.plr;
        let cheating = self.am.cheating;
        if let Some(mo) = self.game.players[plr].mo {
            if mo < self.level.mobjs.len() {
                let (x, y, angle) = (
                    self.level.mobjs[mo].x,
                    self.level.mobjs[mo].y,
                    self.level.mobjs[mo].angle,
                );
                let am = &self.am;
                if cheating != 0 {
                    Self::am_draw_line_character(
                        &mut self.video,
                        am,
                        &CHEAT_ARROW,
                        0,
                        angle,
                        AM_YOURCOLORS,
                        x,
                        y,
                    );
                } else {
                    Self::am_draw_line_character(
                        &mut self.video,
                        am,
                        &PLAYER_ARROW,
                        0,
                        angle,
                        AM_YOURCOLORS,
                        x,
                        y,
                    );
                }
            }
        }
    }

    // AM_drawThings (am_map.c, cheating==2): every live
    // mobj as a thin triangle.
    fn am_draw_things(&mut self) {
        let mut i: usize = 0;
        while i < self.level.mobjs.len() {
            if !self.level.mobjs[i].removed {
                let (x, y, angle) = (
                    self.level.mobjs[i].x,
                    self.level.mobjs[i].y,
                    self.level.mobjs[i].angle,
                );
                let am = &self.am;
                Self::am_draw_line_character(
                    &mut self.video,
                    am,
                    &THIN_TRIANGLE,
                    16 << 16,
                    angle,
                    AM_THINGCOLORS,
                    x,
                    y,
                );
            }
            i = i + 1;
        }
    }

    // AM_drawGrid (am_map.c): lines every 128 map units,
    // aligned to the blockmap origin.
    fn am_draw_grid(&mut self) {
        let orgx = self.level.blockmap.orgx;
        let orgy = self.level.blockmap.orgy;
        let m_x = self.am.m_x;
        let m_y = self.am.m_y;
        let m_w = self.am.m_w;
        let m_h = self.am.m_h;
        // Vertical gridlines.
        let mut start = m_x;
        if (start - orgx) % MAPBLOCKSIZE != 0 {
            start = start + MAPBLOCKSIZE - ((start - orgx) % MAPBLOCKSIZE);
        }
        let end = m_x + m_w;
        let mut x = start;
        while x < end {
            let am = &self.am;
            Self::am_draw_mline(&mut self.video, am, x, m_y, x, m_y + m_h, AM_GRIDCOLORS);
            x = x + MAPBLOCKSIZE;
        }
        // Horizontal gridlines.
        let mut start = m_y;
        if (start - orgy) % MAPBLOCKSIZE != 0 {
            start = start + MAPBLOCKSIZE - ((start - orgy) % MAPBLOCKSIZE);
        }
        let end = m_y + m_h;
        let mut y = start;
        while y < end {
            let am = &self.am;
            Self::am_draw_mline(&mut self.video, am, m_x, y, m_x + m_w, y, AM_GRIDCOLORS);
            y = y + MAPBLOCKSIZE;
        }
    }

    // AM_drawMarks (am_map.c): the numbered mark patches.
    fn am_draw_marks(&mut self) {
        let mut i: usize = 0;
        while i < AM_NUMMARKPOINTS {
            if self.am.markpoints[i].0 != -1 {
                let fx = cxmtof(&self.am, self.am.markpoints[i].0);
                let fy = cymtof(&self.am, self.am.markpoints[i].1);
                if fx >= self.am.f_x
                    && fx <= self.am.f_w - 5
                    && fy >= self.am.f_y
                    && fy <= self.am.f_h - 6
                {
                    if let Some(idx) = self.am.marknums[i] {
                        let patch = self.wad.data(idx);
                        crate::v_video::draw_patch(&mut self.video, fx, fy, patch);
                    }
                }
            }
            i = i + 1;
        }
    }

    // AM_Drawer (am_map.c): clear, grid, walls, players,
    // things, crosshair, marks.
    pub fn am_drawer(&mut self) {
        if !self.game.automap_active {
            return;
        }
        // Clear the view rows (0..167) to BACKGROUND.
        let mut y: usize = 0;
        while y < (self.am.f_h as usize) {
            let mut x: usize = 0;
            while x < (self.am.f_w as usize) {
                self.video.frame[y * 320 + x] = AM_BACKGROUND;
                x = x + 1;
            }
            y = y + 1;
        }
        if self.am.grid {
            self.am_draw_grid();
        }
        self.am_draw_walls();
        self.am_draw_players();
        if self.am.cheating == 2 {
            self.am_draw_things();
        }
        // Crosshair: a single pixel at the centre.
        let cx = (self.am.f_w * (self.am.f_h + 1)) / 2;
        if (cx as usize) < 320 * 168 {
            self.video.frame[cx as usize] = AM_XHAIRCOLORS;
        }
        self.am_draw_marks();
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
    fn automap_starts_and_draws_walls() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        // Render one frame first: the renderer marks the
        // lines it draws ML_MAPPED, which is what the
        // automap draws (vanilla marks them the same way).
        crate::r_main::render_player_view(&mut doom);
        assert!(!doom.game.automap_active);
        assert!(doom.am_responder(input::KEY_TAB));
        assert!(doom.game.automap_active);
        doom.am_drawer();
        // Walls drew non-zero pixels in the view rows.
        let mut nz = 0usize;
        let mut i: usize = 0;
        while i < 320 * 168 {
            if doom.video.frame[i] != 0 {
                nz = nz + 1;
            }
            i = i + 1;
        }
        assert!(nz > 100);
        // The status-bar rows are untouched by the map.
        let mut bar_nz = 0usize;
        let mut j: usize = 320 * 168;
        while j < 320 * 200 {
            if doom.video.frame[j] != 0 {
                bar_nz = bar_nz + 1;
            }
            j = j + 1;
        }
        assert_eq!(bar_nz, 0);
    }

    #[test]
    fn automap_follow_and_zoom_keys() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.am_responder(input::KEY_TAB);
        assert!(doom.am.followplayer);
        // 'f' toggles follow off.
        assert!(doom.am_responder(b'f'));
        assert!(!doom.am.followplayer);
        // '0' max-zooms, '0' again restores.
        let scale = doom.am.scale_mtof;
        assert!(doom.am_responder(b'0'));
        assert_eq!(doom.am.scale_mtof, doom.am.min_scale_mtof);
        assert!(doom.am_responder(b'0'));
        assert_eq!(doom.am.scale_mtof, scale);
        // 'g' toggles the grid, 'm' drops a mark, 'c'
        // clears it.
        assert!(doom.am_responder(b'g'));
        assert!(doom.am.grid);
        assert!(doom.am_responder(b'm'));
        assert_ne!(doom.am.markpoints[0].0, -1);
        assert!(doom.am_responder(b'c'));
        assert_eq!(doom.am.markpoints[0].0, -1);
        // Tab again stops the map.
        assert!(doom.am_responder(input::KEY_TAB));
        assert!(!doom.game.automap_active);
    }

    #[test]
    fn automap_clip_rejects_outside_lines() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.init_new(crate::d_iwad::Skill::Medium, 1, 1);
        doom.do_load_level();
        doom.am_responder(input::KEY_TAB);
        // A line far outside the window clips to None.
        let far = 100 * FRACUNIT;
        let clipped = Doom::am_clip_mline(&doom.am, far, far, far + 100, far + 100);
        assert!(clipped.is_none());
    }
}
