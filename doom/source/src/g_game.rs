// Game state machine and demo playback (g_game.c).
//
// This is the per-tic core: G_Ticker, G_BuildTiccmd, the
// new-game / level-load / demo-play actions, and the event
// responder. The play simulation (P_Ticker), status bar,
// automap, intermission, finale and saves are later phases;
// their G_Ticker branches are stubs that do nothing yet,
// and the level load sets the player live with a cleared
// framebuffer (the renderer is phase 4).
//
// Single player only (no netgame): ticdup is 1, the local
// ticcmd is built from the held keys each tic and, while a
// demo plays, replaced by the demo's ticcmd. The C code
// builds the ticcmd in TryRunTics for the *next* tic and
// G_Ticker consumes the previous one; the guest builds and
// consumes in the same tic, so live input is one tic
// fresher. Demo playback is unaffected (the demo overwrites
// the built command).

use crate::d_iwad::{
    vanilla_version_code, GameMode, GameVersion, Skill, DOOM_191_VERSION,
};
use crate::doom::Doom;
use crate::info::WeaponType;
use crate::p_pspr::Psprite;
use crate::r_data::{flat_num_for_name, texture_num_for_name};
use crate::r_defs::SKYFLATNAME;

// One 35 Hz tic is 1/35 of a second; TICRATE is 35.
pub const TICRATE: i32 = 35;
pub const MAXPLAYERS: usize = 4;
pub const BACKUPTICS: usize = 32;

// Demo end marker (g_game.c DEMOMARKER).
pub const DEMOMARKER: u8 = 0x80;

// Ticcmd button bits (d_event.h buttoncode_t).
pub const BT_ATTACK: u8 = 1;
pub const BT_USE: u8 = 2;
pub const BT_SPECIAL: u8 = 128;
pub const BT_SPECIALMASK: u8 = 3;
pub const BT_CHANGE: u8 = 4;
pub const BT_WEAPONSHIFT: u8 = 3;
pub const BTS_PAUSE: u8 = 1;
pub const BTS_SAVEGAME: u8 = 2;
pub const BTS_SAVESHIFT: u8 = 2;

// G_BuildTiccmd constants (g_game.c).
pub const FORWARDMOVE: [i32; 2] = [0x19, 0x32];
pub const SIDEMOVE: [i32; 2] = [0x18, 0x28];
pub const ANGLETURN: [i16; 3] = [640, 1280, 320];
pub const SLOWTURNTICS: i32 = 6;
pub const MAXPLMOVE: i32 = 0x32;
pub const TURBOTHRESHOLD: i32 = 0x32;

// Game state (doomdef.h gamestate_t).
pub enum GameState {
    LEVEL,
    INTERMISSION,
    FINALE,
    DEMOSCREEN,
}

impl Clone for GameState {
    fn clone(&self) -> GameState {
        *self
    }
}

impl Copy for GameState {}

impl PartialEq for GameState {
    fn eq(&self, other: &GameState) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for GameState {}

// Pending game action (doomdef.h gameaction_t).
pub enum GameAction {
    NOTHING,
    LOADLEVEL,
    NEWGAME,
    LOADGAME,
    SAVEGAME,
    PLAYDEMO,
    COMPLETED,
    VICTORY,
    WORLDDONE,
    SCREENSHOT,
}

impl Clone for GameAction {
    fn clone(&self) -> GameAction {
        *self
    }
}

impl Copy for GameAction {}

impl PartialEq for GameAction {
    fn eq(&self, other: &GameAction) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for GameAction {}

// Player state (d_player.h playerstate_t).
pub enum PlayerState {
    LIVE,
    DEAD,
    REBORN,
}

impl Clone for PlayerState {
    fn clone(&self) -> PlayerState {
        *self
    }
}

impl Copy for PlayerState {}

impl PartialEq for PlayerState {
    fn eq(&self, other: &PlayerState) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for PlayerState {}

// Sky texture for the current game (G_InitNew sets it once
// per game, not per level â€” the vanilla "sky never changes"
// behaviour). The texture itself is resolved by the renderer
// in phase 4.
pub enum SkyTexture {
    SKY1,
    SKY2,
    SKY3,
    SKY4,
}

impl Clone for SkyTexture {
    fn clone(&self) -> SkyTexture {
        *self
    }
}

impl Copy for SkyTexture {}

impl PartialEq for SkyTexture {
    fn eq(&self, other: &SkyTexture) -> bool {
        *self as u8 == *other as u8
    }
}

impl Eq for SkyTexture {}

// The data sampled per tick (d_ticcmd.h). Only the fields the
// demo format and the build carry are kept; the Strife /
// Heretic / Hexen tail fields are not used by DOOM.
pub struct TicCmd {
    pub forwardmove: i8,
    pub sidemove: i8,
    pub angleturn: i16,
    pub chatchar: u8,
    pub buttons: u8,
    pub consistancy: u8,
}

impl TicCmd {
    pub fn new() -> TicCmd {
        TicCmd {
            forwardmove: 0,
            sidemove: 0,
            angleturn: 0,
            chatchar: 0,
            buttons: 0,
            consistancy: 0,
        }
    }
}

// Player state, phase-3 full (d_player.h player_t).
// The mobj, health, ammo, weapons and powers live here;
// the message is the HUD message slot (a fixed buffer +
// length; the C code holds a char*).
pub struct GamePlayer {
    pub cmd: TicCmd,
    pub state: PlayerState,
    pub message: [u8; 128],
    pub message_len: usize,
    pub mo: Option<usize>,
    pub viewz: i32,
    pub viewheight: i32,
    pub deltaviewheight: i32,
    pub bob: i32,
    // P_CalcSwing (p_pspr.c) gun-swing offsets, from bob
    // and leveltime. Vanilla computes them but never
    // reads them (the weapon bob in A_WeaponReady is
    // separate); the renderer draws psprite sx/sy.
    pub swingx: i32,
    pub swingy: i32,
    pub health: i32,
    pub armorpoints: i32,
    pub armortype: i32,
    pub powers: [i32; 6],
    pub cards: [bool; 6],
    pub backpack: bool,
    pub frags: [i32; 4],
    pub readyweapon: WeaponType,
    pub pendingweapon: WeaponType,
    pub weaponowned: [bool; 9],
    pub ammo: [i32; 4],
    pub maxammo: [i32; 4],
    pub attackdown: bool,
    pub usedown: bool,
    pub cheats: i32,
    pub refire: i32,
    pub killcount: i32,
    pub itemcount: i32,
    pub secretcount: i32,
    pub damagecount: i32,
    pub bonuscount: i32,
    pub attacker: Option<usize>,
    pub extralight: i32,
    pub fixedcolormap: i32,
    pub colormap: i32,
    pub psprites: [Psprite; 2],
    pub didsecret: bool,
}

impl GamePlayer {
    pub fn new() -> GamePlayer {
        let mut weaponowned = [false; 9];
        weaponowned[WeaponType::FIST.as_usize()] = true;
        weaponowned[WeaponType::PISTOL.as_usize()] = true;
        GamePlayer {
            cmd: TicCmd::new(),
            state: PlayerState::LIVE,
            message: [0u8; 128],
            message_len: 0,
            mo: None,
            viewz: 0,
            viewheight: crate::p_user::VIEWHEIGHT,
            deltaviewheight: 0,
            bob: 0,
            swingx: 0,
            swingy: 0,
            health: 100,
            armorpoints: 0,
            armortype: 0,
            powers: [0; 6],
            cards: [false; 6],
            backpack: false,
            frags: [0; 4],
            readyweapon: WeaponType::PISTOL,
            pendingweapon: WeaponType::NOCHANGE,
            weaponowned: weaponowned,
            ammo: [50, 0, 0, 0],
            maxammo: crate::p_inter::MAXAMMO,
            attackdown: false,
            usedown: false,
            cheats: 0,
            refire: 0,
            killcount: 0,
            itemcount: 0,
            secretcount: 0,
            damagecount: 0,
            bonuscount: 0,
            attacker: None,
            extralight: 0,
            fixedcolormap: 0,
            colormap: 0,
            psprites: [crate::p_pspr::Psprite::new(), crate::p_pspr::Psprite::new()],
            didsecret: false,
        }
    }
}

// All g_game / d_main loop state (doomstat.h + g_game.c
// globals), owned by Doom.
pub struct Game {
    pub state: GameState,
    pub action: GameAction,
    pub old_state: GameState,
    pub skill: Skill,
    pub episode: i32,
    pub map: i32,
    pub secretexit: bool,
    pub players: [GamePlayer; 4],
    pub player_in_game: [bool; 4],
    pub console_player: usize,
    pub display_player: usize,
    pub level_start_tic: u32,
    pub paused: bool,
    pub send_pause: bool,
    pub send_save: bool,
    pub save_slot: i32,
    pub usergame: bool,
    pub netgame: bool,
    pub deathmatch: i32,
    pub netdemo: bool,
    pub demo_playback: bool,
    pub demo_recording: bool,
    pub single_demo: bool,
    pub single_demo_done: bool,
    pub timing_demo: bool,
    pub longtics: bool,
    pub lowres_turn: bool,
    pub demo_buffer: Vec<u8>,
    pub demo_pos: usize,
    pub demo_name: [u8; 8],
    pub demo_hash: u32,
    pub demo_tics: u32,
    pub demo_version: u8,
    pub respawn_monsters: bool,
    pub respawn_parm: bool,
    pub fast_parm: bool,
    pub nomonsters: bool,
    pub turn_held: i32,
    pub turbo_detected: [bool; 4],
    pub next_weapon: i32,
    pub d_skill: Skill,
    pub d_episode: i32,
    pub d_map: i32,
    pub demosequence: i32,
    pub pagetic: i32,
    pub pagename: [u8; 8],
    pub advance_demo: bool,
    pub wipe_state: Option<GameState>,
    pub sky: SkyTexture,
    pub automap_active: bool,
    pub view_active: bool,
    pub precache: bool,
}

impl Game {
    pub fn new() -> Game {
        Game {
            state: GameState::DEMOSCREEN,
            action: GameAction::NOTHING,
            old_state: GameState::DEMOSCREEN,
            // C's gameskill global (g_game.c) is zero-
            // initialised, i.e. sk_baby â€” so is this. It is
            // inert: init_new / do_play_demo / the load
            // path all set it before any level runs, and
            // setup_level stores the skill it is passed
            // before spawning things. Verified in Phase 6.
            skill: Skill::BABY,
            episode: 1,
            map: 1,
            secretexit: false,
            players: [
                GamePlayer::new(),
                GamePlayer::new(),
                GamePlayer::new(),
                GamePlayer::new(),
            ],
            player_in_game: [true, false, false, false],
            console_player: 0,
            display_player: 0,
            level_start_tic: 0,
            paused: false,
            send_pause: false,
            send_save: false,
            save_slot: 0,
            usergame: false,
            netgame: false,
            deathmatch: 0,
            netdemo: false,
            demo_playback: false,
            demo_recording: false,
            single_demo: false,
            single_demo_done: false,
            timing_demo: false,
            longtics: false,
            lowres_turn: false,
            demo_buffer: Vec::new(),
            demo_pos: 0,
            demo_name: [0u8; 8],
            demo_hash: 0x811c9dc5,
            demo_tics: 0,
            demo_version: 109,
            respawn_monsters: false,
            respawn_parm: false,
            fast_parm: false,
            nomonsters: false,
            turn_held: 0,
            turbo_detected: [false; 4],
            next_weapon: 0,
            d_skill: Skill::MEDIUM,
            d_episode: 1,
            d_map: 1,
            demosequence: -1,
            pagetic: 0,
            pagename: [0u8; 8],
            advance_demo: false,
            wipe_state: Some(GameState::DEMOSCREEN),
            sky: SkyTexture::SKY1,
            automap_active: false,
            view_active: false,
            precache: true,
        }
    }
}

// Player names for the turbo message (hu_stuff.c
// player_names, HUSTR_PLR* in d_englsh.h).
pub const PLAYER_NAMES: [&str; 4] = ["Green: ", "Indigo: ", "Brown: ", "Red: "];

impl Doom {
    // Set the console player's HUD message (players[i].message
    // in the C code). Truncated to the buffer.
    pub fn set_player_message(&mut self, player: usize, text: &str) {
        let bytes = text.as_bytes();
        let mut i: usize = 0;
        while i < bytes.len() && i < 128 {
            self.game.players[player].message[i] = bytes[i];
            i = i + 1;
        }
        self.game.players[player].message_len = i;
    }

    // The byte-slice form, for messages built at runtime
    // (e.g. "Marked Spot 3").
    pub fn set_player_message_buf(&mut self, player: usize, bytes: &[u8], len: usize) {
        let mut i: usize = 0;
        while i < len && i < bytes.len() && i < 128 {
            self.game.players[player].message[i] = bytes[i];
            i = i + 1;
        }
        self.game.players[player].message_len = i;
    }

    // G_BuildTiccmd: build a ticcmd from the held keys.
    // The keys come from the config (m_config / default
    // .cfg bindings), not hardcoded codes, so rebinding in
    // the controls menu takes effect here. No mouse in the
    // guest (mousex/mousey are 0); the gamepad is already
    // folded into DoomKeys by the input pump.
    // next_weapon is always 0 (the prev/next weapon keys are
    // unbound in the default bindings).
    pub fn build_ticcmd(&mut self) -> TicCmd {
        let keys = &self.keys;
        let cfg = self.config;
        let key_up = cfg.key_up;
        let key_down = cfg.key_down;
        let key_left = cfg.key_left;
        let key_right = cfg.key_right;
        let key_strafe = cfg.key_strafe;
        let key_speed = cfg.key_speed;
        let key_strafe_l = cfg.key_strafe_left;
        let key_strafe_r = cfg.key_strafe_right;
        let key_fire = cfg.key_fire;
        let key_use = cfg.key_use;
        let mut cmd = TicCmd::new();
        let strafe = keys.is_down(key_strafe);
        let speed: usize = if keys.is_down(key_speed) { 1 } else { 0 };
        // Two-stage accelerative turning on the keyboard.
        if keys.is_down(key_right) || keys.is_down(key_left) {
            self.game.turn_held = self.game.turn_held + 1;
        } else {
            self.game.turn_held = 0;
        }
        let tspeed: usize = if self.game.turn_held < SLOWTURNTICS {
            2
        } else {
            speed
        };
        let mut forward: i32 = 0;
        let mut side: i32 = 0;
        if strafe {
            if keys.is_down(key_right) {
                side = side + SIDEMOVE[speed];
            }
            if keys.is_down(key_left) {
                side = side - SIDEMOVE[speed];
            }
        } else {
            if keys.is_down(key_right) {
                cmd.angleturn = cmd.angleturn.wrapping_sub(ANGLETURN[tspeed]);
            }
            if keys.is_down(key_left) {
                cmd.angleturn = cmd.angleturn.wrapping_add(ANGLETURN[tspeed]);
            }
        }
        if keys.is_down(key_up) {
            forward = forward + FORWARDMOVE[speed];
        }
        if keys.is_down(key_down) {
            forward = forward - FORWARDMOVE[speed];
        }
        if keys.is_down(key_strafe_l) {
            side = side - SIDEMOVE[speed];
        }
        if keys.is_down(key_strafe_r) {
            side = side + SIDEMOVE[speed];
        }
        // Chat character: HU_dequeueChatChar, no chat in phase 2.
        let mdx = self.mouse_dx;
        self.mouse_dx = 0;
        self.mouse_dy = 0;
        if mdx != 0 {
            let sens = self.config.mouse_sensitivity + 5;
            let mousex = (mdx.wrapping_mul(sens)) / 10;
            if strafe {
                side = side + mousex.wrapping_mul(2);
            } else {
                cmd.angleturn = cmd.angleturn.wrapping_sub((mousex.wrapping_mul(8)) as i16);
            }
        }
        cmd.chatchar = 0;
        if keys.is_down(key_fire) {
            cmd.buttons |= BT_ATTACK;
        }
        if keys.is_down(key_use) {
            cmd.buttons |= BT_USE;
        }
        // Weapon keys '1'..'8' (the first matching key wins).
        let mut i: u8 = 0;
        while i < 8 {
            if keys.is_down(b'1' + i) {
                cmd.buttons |= BT_CHANGE;
                cmd.buttons |= i << BT_WEAPONSHIFT;
                break;
            }
            i = i + 1;
        }
        // Clamp movement to MAXPLMOVE.
        if forward > MAXPLMOVE {
            forward = MAXPLMOVE;
        } else if forward < -MAXPLMOVE {
            forward = -MAXPLMOVE;
        }
        if side > MAXPLMOVE {
            side = MAXPLMOVE;
        } else if side < -MAXPLMOVE {
            side = -MAXPLMOVE;
        }
        cmd.forwardmove = forward as i8;
        cmd.sidemove = side as i8;
        // Special buttons (pause / save) override the buttons.
        if self.game.send_pause {
            self.game.send_pause = false;
            cmd.buttons = BT_SPECIAL | BTS_PAUSE;
        }
        if self.game.send_save {
            self.game.send_save = false;
            cmd.buttons = BT_SPECIAL | BTS_SAVEGAME | ((self.game.save_slot as u8) << BTS_SAVESHIFT);
        }
        // lowres_turn is false in phase 2 (only set when
        // recording a longtics demo).
        cmd
    }

    // FNV-1a step for the demo determinism hash: one demo
    // ticcmd (4 bytes). The gametic is deliberately not
    // hashed, so the same demo hashes identically no matter
    // when it starts (attract loop vs --demo).
    fn hash_demo_tic(&mut self, fwd: i8, side: i8, angle: i16, buttons: u8) {
        let mut h = self.game.demo_hash;
        let bytes: [u8; 5] = [
            fwd as u8,
            side as u8,
            (angle & 0xff) as u8,
            ((angle >> 8) & 0xff) as u8,
            buttons,
        ];
        let mut i: usize = 0;
        while i < bytes.len() {
            h = (h ^ (bytes[i] as u32)).wrapping_mul(0x01000193);
            i = i + 1;
        }
        self.game.demo_hash = h;
        self.game.demo_tics = self.game.demo_tics.wrapping_add(1);
    }

    // G_ReadDemoTiccmd: replace the built command with the
    // next demo ticcmd. A 0x80 marker byte (or a truncated
    // buffer) ends the demo via G_CheckDemoStatus; the built
    // command is then kept for this tic, as in the C code.
    pub fn read_demo_ticcmd(&mut self, cmd: &mut TicCmd) {
        let need: usize = if self.game.longtics { 5 } else { 4 };
        if self.game.demo_pos >= self.game.demo_buffer.len()
            || self.game.demo_buffer[self.game.demo_pos] == DEMOMARKER
            || self.game.demo_pos + need > self.game.demo_buffer.len()
        {
            self.check_demo_status();
            return;
        }
        let fwd = self.game.demo_buffer[self.game.demo_pos] as i8;
        self.game.demo_pos = self.game.demo_pos + 1;
        let side = self.game.demo_buffer[self.game.demo_pos] as i8;
        self.game.demo_pos = self.game.demo_pos + 1;
        let angle: i16;
        if self.game.longtics {
            let lo = self.game.demo_buffer[self.game.demo_pos] as i16;
            self.game.demo_pos = self.game.demo_pos + 1;
            let hi = self.game.demo_buffer[self.game.demo_pos] as i16;
            self.game.demo_pos = self.game.demo_pos + 1;
            angle = lo | (hi << 8);
        } else {
            let b = self.game.demo_buffer[self.game.demo_pos] as i16;
            self.game.demo_pos = self.game.demo_pos + 1;
            angle = b << 8;
        }
        let buttons = self.game.demo_buffer[self.game.demo_pos];
        self.game.demo_pos = self.game.demo_pos + 1;
        cmd.forwardmove = fwd;
        cmd.sidemove = side;
        cmd.angleturn = angle;
        cmd.buttons = buttons;
        self.hash_demo_tic(fwd, side, angle, buttons);
    }

    // G_CheckDemoStatus: end a demo that finished (marker or
    // truncated buffer). Timing-demo and recording are never
    // set in phase 2. A single demo quits (the guest has no
    // host quit call, so the dev harness watches
    // single_demo_done); the attract loop advances instead.
    pub fn check_demo_status(&mut self) -> bool {
        if self.game.demo_playback {
            self.game.demo_playback = false;
            self.game.netdemo = false;
            self.game.netgame = false;
            self.game.deathmatch = 0;
            self.game.player_in_game[1] = false;
            self.game.player_in_game[2] = false;
            self.game.player_in_game[3] = false;
            self.game.respawn_parm = false;
            self.game.fast_parm = false;
            self.game.nomonsters = false;
            self.game.console_player = 0;
            if self.game.single_demo {
                self.game.single_demo_done = true;
            } else {
                self.queue_advance_demo();
            }
            return true;
        }
        false
    }

    // G_DeferedPlayDemo: queue a demo to play on the next tic.
    pub fn defer_play_demo(&mut self, name: &str) {
        let mut n: [u8; 8] = [0u8; 8];
        let b = name.as_bytes();
        let mut i: usize = 0;
        while i < 8 && i < b.len() {
            n[i] = b[i];
            i = i + 1;
        }
        self.game.demo_name = n;
        self.game.action = GameAction::PLAYDEMO;
    }

    // G_DoPlayDemo: load the demo lump and start it. The lump
    // is copied (the guest holds no borrowed slices into the
    // WAD). A missing or short demo ends the attract step
    // instead of erroring out, as the C code would.
    pub fn do_play_demo(&mut self) {
        self.game.action = GameAction::NOTHING;
        let name = self.game.demo_name;
        let bytes: Vec<u8> = match self.wad.find(&name) {
            Some(idx) => {
                let lump = self.wad.lump_data(idx);
                let mut buf: Vec<u8> = Vec::new();
                let mut i: usize = 0;
                while i < lump.len() {
                    buf.push(lump[i]);
                    i = i + 1;
                }
                buf
            }
            None => Vec::new(),
        };
        if bytes.len() < 13 {
            self.queue_advance_demo();
            return;
        }
        self.game.demo_buffer = bytes;
        self.game.demo_pos = 0;
        let version = self.game.demo_buffer[0];
        self.game.demo_version = version;
        self.game.demo_pos = 1;
        if version == vanilla_version_code(self.identity.version) {
            self.game.longtics = false;
        } else if version == DOOM_191_VERSION {
            self.game.longtics = true;
        } else {
            // "Demo is from a different game version!" â€” the C
            // code prints the warning and plays it anyway.
            self.game.longtics = false;
        }
        let skill = Skill::from_i32(self.game.demo_buffer[1] as i32);
        let episode = self.game.demo_buffer[2] as i32;
        let map = self.game.demo_buffer[3] as i32;
        self.game.deathmatch = self.game.demo_buffer[4] as i32;
        self.game.respawn_parm = self.game.demo_buffer[5] != 0;
        self.game.fast_parm = self.game.demo_buffer[6] != 0;
        self.game.nomonsters = self.game.demo_buffer[7] != 0;
        self.game.console_player = self.game.demo_buffer[8] as usize;
        let mut i: usize = 0;
        while i < 4 {
            self.game.player_in_game[i] = self.game.demo_buffer[9 + i] != 0;
            i = i + 1;
        }
        if self.game.player_in_game[1] {
            self.game.netgame = true;
            self.game.netdemo = true;
        }
        self.game.demo_pos = 13;
        self.game.precache = false;
        self.init_new(skill, episode, map);
        self.game.precache = true;
        self.game.usergame = false;
        self.game.demo_playback = true;
        self.game.demo_hash = 0x811c9dc5;
        self.game.demo_tics = 0;
    }

    // G_DeferedInitNew: queue a new game on the next tic.
    pub fn defer_init_new(&mut self, skill: Skill, episode: i32, map: i32) {
        self.game.d_skill = skill;
        self.game.d_episode = episode;
        self.game.d_map = map;
        self.game.action = GameAction::NEWGAME;
    }

    // The sky for a game (G_InitNew): commercial maps use
    // SKY1/2/3 by map number, Doom 1 by episode. Set once
    // per game, not per level â€” the vanilla "sky never
    // changes" behaviour.
    fn sky_for(&self, episode: i32, map: i32) -> SkyTexture {
        if self.identity.mode == GameMode::COMMERCIAL {
            if map < 12 {
                SkyTexture::SKY1
            } else if map < 21 {
                SkyTexture::SKY2
            } else {
                SkyTexture::SKY3
            }
        } else {
            match episode {
                2 => SkyTexture::SKY2,
                3 => SkyTexture::SKY3,
                4 => SkyTexture::SKY4,
                _ => SkyTexture::SKY1,
            }
        }
    }

    // G_InitNew: set up a new game (skill / episode / map).
    // The fastparm / nightmare state-table speedup touches
    // the phase-3 state table, so only the flag is recorded
    // here.
    pub fn init_new(&mut self, skill: Skill, episode: i32, map: i32) {
        let mut skill = skill;
        let mut episode = episode;
        let mut map = map;
        if self.game.paused {
            self.game.paused = false;
        }
        if skill > Skill::NIGHTMARE {
            skill = Skill::NIGHTMARE;
        }
        if self.identity.version >= GameVersion::EXEULTIMATE {
            if episode == 0 {
                episode = 4;
            }
        } else {
            if episode < 1 {
                episode = 1;
            }
            if episode > 3 {
                episode = 3;
            }
        }
        if episode > 1 && self.identity.mode == GameMode::SHAREWARE {
            episode = 1;
        }
        if map < 1 {
            map = 1;
        }
        if map > 9 && self.identity.mode != GameMode::COMMERCIAL {
            map = 9;
        }
        self.random.clear();
        if skill == Skill::NIGHTMARE || self.game.respawn_parm {
            self.game.respawn_monsters = true;
        } else {
            self.game.respawn_monsters = false;
        }
        let mut i: usize = 0;
        while i < 4 {
            self.game.players[i].state = PlayerState::REBORN;
            i = i + 1;
        }
        self.game.usergame = true;
        self.game.paused = false;
        self.game.demo_playback = false;
        self.game.automap_active = false;
        self.game.view_active = true;
        self.game.episode = episode;
        self.game.map = map;
        self.game.skill = skill;
        self.game.sky = self.sky_for(episode, map);
        self.do_load_level();
    }

    // G_DoNewGame: reset the multiplayer / demo flags, then
    // start the queued new game.
    pub fn do_new_game(&mut self) {
        self.game.demo_playback = false;
        self.game.netdemo = false;
        self.game.netgame = false;
        self.game.deathmatch = 0;
        self.game.player_in_game[1] = false;
        self.game.player_in_game[2] = false;
        self.game.player_in_game[3] = false;
        self.game.respawn_parm = false;
        self.game.fast_parm = false;
        self.game.nomonsters = false;
        self.game.console_player = 0;
        let skill = self.game.d_skill;
        let episode = self.game.d_episode;
        let map = self.game.d_map;
        self.init_new(skill, episode, map);
        self.game.action = GameAction::NOTHING;
    }

    // G_DoSaveGame (g_game.c): persist the live state
    // into the queued slot (p_saveg) and tell the player.
    // The slot name is the menu's save string for the slot.
    pub fn do_save_game(&mut self) {
        self.game.action = GameAction::NOTHING;
        let slot = self.game.save_slot as usize;
        if self.save_game(slot) {
            let cp = self.game.console_player;
            self.set_player_message(cp, "game saved.");
        }
    }

    // G_DoLoadGame (g_game.c): install the queued slot.
    // A bad or empty slot leaves the game running (vanilla
    // returns silently when the file cannot be opened).
    pub fn do_load_game(&mut self) {
        self.game.action = GameAction::NOTHING;
        let slot = self.game.save_slot as usize;
        let _ = self.load_game(slot);
    }

    // G_PlayerFinishLevel (g_game.c): take away cards and
    // powers at the end of a level, cancel invisibility /
    // light / palette effects.
    pub fn player_finish_level(&mut self, player: usize) {
        let p = &mut self.game.players[player];
        p.powers = [0; 6];
        p.cards = [false; 6];
        if let Some(mo) = p.mo {
            if mo < self.level.mobjs.len() {
                self.level.mobjs[mo].flags &= !crate::p_mobj::MF_SHADOW;
            }
        }
        p.extralight = 0;
        p.fixedcolormap = 0;
        p.damagecount = 0;
        p.bonuscount = 0;
    }

    // G_DoCompleted (g_game.c): the level is done. Finish
    // the players, then either the victory (map 8 in Doom
    // 1, map 5 in Chex) or the intermission (wi_stuff).
    pub fn do_completed(&mut self) {
        self.game.action = GameAction::NOTHING;
        let mut i: usize = 0;
        while i < MAXPLAYERS {
            if self.game.player_in_game[i] {
                self.player_finish_level(i);
            }
            i = i + 1;
        }
        self.am_stop();
        if self.identity.mode != GameMode::COMMERCIAL {
            if self.identity.version == crate::d_iwad::GameVersion::EXECHEX {
                if self.game.map == 5 {
                    self.game.action = GameAction::VICTORY;
                    return;
                }
            } else if self.game.map == 8 {
                self.game.action = GameAction::VICTORY;
                return;
            }
            if self.game.map == 9 {
                let mut i: usize = 0;
                while i < MAXPLAYERS {
                    self.game.players[i].didsecret = true;
                    i = i + 1;
                }
            }
        }
        self.start_intermission();
    }

    // G_DoVictory (g_game.c): the episode is done â€” start
    // the finale (f_finale).
    pub fn do_victory(&mut self) {
        self.game.action = GameAction::NOTHING;
        self.start_finale();
    }

    // G_WorldDone (g_game.c): the intermission called
    // this when it finished. In commercial games some maps
    // go to the finale instead of the next level.
    pub fn world_done(&mut self) {
        if self.game.secretexit {
            let cp = self.game.console_player;
            self.game.players[cp].didsecret = true;
        }
        if self.identity.mode == GameMode::COMMERCIAL {
            let map = self.game.map;
            let finale = map == 6 || map == 11 || map == 20 || map == 30
                || ((map == 15 || map == 31) && self.game.secretexit);
            if finale {
                self.start_finale();
                return;
            }
        }
        self.game.action = GameAction::WORLDDONE;
    }

    // G_DoWorldDone (g_game.c): the intermission is done â€”
    // load the next level (wminfo.next is 0-based).
    pub fn do_world_done(&mut self) {
        self.game.action = GameAction::NOTHING;
        self.end_intermission();
        self.game.map = self.wi_next_level();
        self.game.secretexit = false;
        self.do_load_level();
    }

    // G_DoReborn (g_game.c): single player reloads the
    // level; netgame reborns at a deathmatch start spot
    // (phase 5 â€” no netgame in phase 3, so a netgame reborn
    // reloads too rather than stranding the player).
    pub fn do_reborn(&mut self, _player: usize) {
        self.game.action = GameAction::LOADLEVEL;
    }

    // G_DoLoadLevel: P_SetupLevel loads the map, things and
    // player spawn (phase 3); the renderer (phase 4) draws
    // the level each tic through D_Display.
    pub fn do_load_level(&mut self) {
        self.game.level_start_tic = self.tic;
        // Set the sky map (G_DoLoadLevel, first thing, before
        // P_SetupLevel): skyflatnum is the F_SKY1 flat, and
        // skytexture is the game's sky (set once per game in
        // init_new â€” the vanilla "sky never changes" behaviour)
        // except on commercial Final Doom / Chex, where the
        // C code re-picks it per level by map number.
        self.render.skyflatnum = flat_num_for_name(&self.rdata, &self.wad, &SKYFLATNAME);
        let sky_name: [u8; 8] = if self.identity.mode == GameMode::COMMERCIAL
            && (self.identity.version == GameVersion::EXEFINAL2
                || self.identity.version == GameVersion::EXECHEX)
        {
            let mut n = [0u8; 8];
            n[0] = b'S';
            n[1] = b'K';
            n[2] = b'Y';
            n[3] = if self.game.map < 12 {
                b'1'
            } else if self.game.map < 21 {
                b'2'
            } else {
                b'3'
            };
            n
        } else {
            let mut n = [0u8; 8];
            n[0] = b'S';
            n[1] = b'K';
            n[2] = b'Y';
            n[3] = match self.game.sky {
                SkyTexture::SKY1 => b'1',
                SkyTexture::SKY2 => b'2',
                SkyTexture::SKY3 => b'3',
                SkyTexture::SKY4 => b'4',
            };
            n
        };
        self.render.skytexture = texture_num_for_name(&self.rdata, &sky_name);
        // A level load forces a wipe in the C code (f_wipe,
        // phase 5); track the state, no wipe runs.
        if self.game.wipe_state == Some(GameState::LEVEL) {
            self.game.wipe_state = None;
        }
        self.game.state = GameState::LEVEL;
        let mut i: usize = 0;
        while i < 4 {
            self.game.turbo_detected[i] = false;
            if self.game.player_in_game[i] && self.game.players[i].state == PlayerState::DEAD {
                self.game.players[i].state = PlayerState::REBORN;
            }
            i = i + 1;
        }
        let episode = self.game.episode;
        let map = self.game.map;
        let skill = self.game.skill;
        crate::p_setup::setup_level(self, episode, map, 0, skill);
        // Level music (g_game.c G_DoLoadLevel / s_sound.c
        // S_Start): D_E1M1 for episode 1 map 1, etc.
        self.s_start_level_music();
        let cp = self.game.console_player;
        self.game.display_player = cp;
        self.video.clear(0);
        self.hu_start();
        // ST_Start (st_stuff.c): (re)initialise the status
        // bar for the new level.
        self.st_start();
        self.game.action = GameAction::NOTHING;
        // The C code clears the held keys, mouse and joystick
        // state here, but the guest's DoomKeys are the host's
        // live state and the pump re-applies them every tick,
        // so they are left alone.
        self.game.send_pause = false;
        self.game.send_save = false;
        self.game.paused = false;
    }

    // G_Responder: feed one key-down edge into the game.
    // The menu gets first refusal in the event pipeline
    // (Doom::process_events); this runs for keys the menu
    // did not eat. Returns true: key-down events are eaten
    // (the held state is already in DoomKeys via the pump).
    pub fn g_responder(&mut self, key: u8, ch: u8) -> bool {
        // Spy mode (F12) during a level, even during a demo.
        if self.game.state == GameState::LEVEL
            && key == crate::input::KEY_F12
            && (self.game.single_demo || !self.game.netgame)
        {
            let mut dp = self.game.display_player;
            loop {
                dp = (dp + 1) % MAXPLAYERS;
                if self.game.player_in_game[dp] || dp == self.game.console_player {
                    break;
                }
            }
            self.game.display_player = dp;
            return true;
        }
        // Any other key pops up the menu if in demos.
        if self.game.action == GameAction::NOTHING
            && !self.game.single_demo
            && (self.game.demo_playback || self.game.state == GameState::DEMOSCREEN)
        {
            self.start_control_panel();
            return true;
        }
        if self.game.state == GameState::LEVEL {
            if self.hu_responder(key) {
                return true;
            }
            // AM_Responder (phase 5): Tab toggles the
            // automap; the toggles/mark keys work while it
            // is up. Then the ST_Responder cheat half
            // (phase 5): the character of the key-down event
            // feeds the cheat sequences. It never consumes
            // the key, so the result is ignored.
            if self.am_responder(key) {
                return true;
            }
            self.cheat_responder(ch);
        }
        // Finale responder (phase 5): during the cast, any
        // key shows the death frame once.
        if self.game.state == GameState::FINALE
            && self.finale.stage == crate::f_finale::FinaleStage::CAST
        {
            self.f_cast_responder();
        }
        // Pause: the key sets sendpause; the ticcmd carries it.
        if key == crate::input::KEY_PAUSE {
            self.game.send_pause = true;
        }
        // next/prev weapon keys are unbound (0) in the
        // default bindings.
        true
    }

    // G_Ticker: one game tic. Runs player reborns first,
    // then the pending game action, builds the local ticcmd
    // (overridden by the demo while one plays), checks the
    // special buttons, then runs the per-state ticker.
    // P_Ticker / ST_Ticker / AM_Ticker / WI_Ticker /
    // F_Ticker are later phases.
    pub fn g_ticker(&mut self) {
        // Player reborns (G_DoReborn): single player queues
        // a level reload; netgame reborns at a deathmatch
        // spot (phase 5 â€” no netgame in phase 3).
        let mut i: usize = 0;
        while i < MAXPLAYERS {
            if self.game.player_in_game[i] && self.game.players[i].state == PlayerState::REBORN {
                self.do_reborn(i);
            }
            i = i + 1;
        }
        while self.game.action != GameAction::NOTHING {
            match self.game.action {
                GameAction::LOADLEVEL => self.do_load_level(),
                GameAction::NEWGAME => self.do_new_game(),
                GameAction::LOADGAME => self.do_load_game(),
                GameAction::SAVEGAME => self.do_save_game(),
                GameAction::PLAYDEMO => self.do_play_demo(),
                GameAction::COMPLETED => self.do_completed(),
                GameAction::VICTORY => self.do_victory(),
                GameAction::WORLDDONE => self.do_world_done(),
                GameAction::SCREENSHOT => self.game.action = GameAction::NOTHING,
                GameAction::NOTHING => break,
            }
        }
        // Build the local command, then let the demo replace it.
        let mut cmd = self.build_ticcmd();
        if self.game.demo_playback {
            self.read_demo_ticcmd(&mut cmd);
        }
        let cp = self.game.console_player;
        self.game.players[cp].cmd = cmd;
        // Turbo cheat check, per player in the game.
        let mut i: usize = 0;
        while i < MAXPLAYERS {
            if self.game.player_in_game[i] {
                if self.game.players[i].cmd.forwardmove as i32 > TURBOTHRESHOLD {
                    self.game.turbo_detected[i] = true;
                }
                if (self.tic & 31) == 0
                    && ((self.tic >> 5) % (MAXPLAYERS as u32)) as usize == i
                    && self.game.turbo_detected[i]
                {
                    let name = PLAYER_NAMES[i];
                    let mut msg: [u8; 32] = [0u8; 32];
                    let nb = name.as_bytes();
                    let mut k: usize = 0;
                    while k < nb.len() && k < 32 {
                        msg[k] = nb[k];
                        k = k + 1;
                    }
                    let tail = b" is turbo!";
                    let mut j: usize = 0;
                    while j < tail.len() && k < 32 {
                        msg[k] = tail[j];
                        k = k + 1;
                        j = j + 1;
                    }
                    let mut m: usize = 0;
                    while m < k {
                        self.game.players[cp].message[m] = msg[m];
                        m = m + 1;
                    }
                    self.game.players[cp].message_len = k;
                    self.game.turbo_detected[i] = false;
                }
            }
            i = i + 1;
        }
        // Special buttons.
        let mut i: usize = 0;
        while i < MAXPLAYERS {
            if self.game.player_in_game[i]
                && self.game.players[i].cmd.buttons & BT_SPECIAL != 0
            {
                match self.game.players[i].cmd.buttons & BT_SPECIALMASK {
                    BTS_PAUSE => {
                        self.game.paused = !self.game.paused;
                    }
                    BTS_SAVEGAME => {
                        self.game.save_slot =
                            ((self.game.players[i].cmd.buttons & 0x1c) >> BTS_SAVESHIFT)
                                as i32;
                        self.game.action = GameAction::SAVEGAME;
                    }
                    _ => (),
                }
            }
            i = i + 1;
        }
        // Leaving the intermission ends it (WI_End, phase 5).
        self.game.old_state = self.game.state;
        match self.game.state {
            GameState::LEVEL => {
                // P_Ticker (phase 3), ST_Ticker / AM_Ticker
                // (phase 5).
                crate::p_tick::p_ticker(self);
                self.st_ticker();
                self.am_ticker();
                self.hu_ticker();
            }
            GameState::INTERMISSION => self.wi_ticker(),
            GameState::FINALE => self.f_ticker(),
            GameState::DEMOSCREEN => self.page_ticker(),
        }
    }
}
