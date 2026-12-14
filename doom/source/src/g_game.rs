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
use crate::fixed::Fixed;
use crate::info::WeaponType;
use crate::input;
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
    Level,
    Intermission,
    Finale,
    DemoScreen,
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

// Manual Debug (no #[derive] in the guest): assert_eq in
// tests needs it.
impl std::fmt::Debug for GameState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            GameState::Level => "Level",
            GameState::Intermission => "Intermission",
            GameState::Finale => "Finale",
            GameState::DemoScreen => "DemoScreen",
        };
        f.write_str(name)
    }
}

// Pending game action (doomdef.h gameaction_t).
pub enum GameAction {
    Nothing,
    LoadLevel,
    NewGame,
    LoadGame,
    SaveGame,
    PlayDemo,
    Completed,
    Victory,
    WorldDone,
    Screenshot,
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

// Manual Debug (no #[derive] in the guest): assert_eq in
// tests needs it.
impl std::fmt::Debug for GameAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            GameAction::Nothing => "Nothing",
            GameAction::LoadLevel => "LoadLevel",
            GameAction::NewGame => "NewGame",
            GameAction::LoadGame => "LoadGame",
            GameAction::SaveGame => "SaveGame",
            GameAction::PlayDemo => "PlayDemo",
            GameAction::Completed => "Completed",
            GameAction::Victory => "Victory",
            GameAction::WorldDone => "WorldDone",
            GameAction::Screenshot => "Screenshot",
        };
        f.write_str(name)
    }
}

// Player state (d_player.h playerstate_t).
pub enum PlayerState {
    Live,
    Dead,
    Reborn,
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
// per game, not per level — the vanilla "sky never changes"
// behaviour). The texture itself is resolved by the renderer
// in phase 4.
pub enum SkyTexture {
    Sky1,
    Sky2,
    Sky3,
    Sky4,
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
    pub viewz: Fixed,
    pub viewheight: Fixed,
    pub deltaviewheight: Fixed,
    pub bob: Fixed,
    // P_CalcSwing (p_pspr.c) gun-swing offsets, from bob
    // and leveltime. Vanilla computes them but never
    // reads them (the weapon bob in A_WeaponReady is
    // separate); the renderer draws psprite sx/sy.
    pub swingx: Fixed,
    pub swingy: Fixed,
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
        weaponowned[WeaponType::Fist.as_usize()] = true;
        weaponowned[WeaponType::Pistol.as_usize()] = true;
        GamePlayer {
            cmd: TicCmd::new(),
            state: PlayerState::Live,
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
            readyweapon: WeaponType::Pistol,
            pendingweapon: WeaponType::NoChange,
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
            state: GameState::DemoScreen,
            action: GameAction::Nothing,
            old_state: GameState::DemoScreen,
            // C's gameskill global (g_game.c) is zero-
            // initialised, i.e. sk_baby — so is this. It is
            // inert: init_new / do_play_demo / the load
            // path all set it before any level runs, and
            // setup_level stores the skill it is passed
            // before spawning things. Verified in Phase 6.
            skill: Skill::Baby,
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
            d_skill: Skill::Medium,
            d_episode: 1,
            d_map: 1,
            demosequence: -1,
            pagetic: 0,
            pagename: [0u8; 8],
            advance_demo: false,
            wipe_state: Some(GameState::DemoScreen),
            sky: SkyTexture::Sky1,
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
                self.advance_demo();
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
        self.game.action = GameAction::PlayDemo;
    }

    // G_DoPlayDemo: load the demo lump and start it. The lump
    // is copied (the guest holds no borrowed slices into the
    // WAD). A missing or short demo ends the attract step
    // instead of erroring out, as the C code would.
    pub fn do_play_demo(&mut self) {
        self.game.action = GameAction::Nothing;
        let name = self.game.demo_name;
        let bytes: Vec<u8> = match self.wad.find(&name) {
            Some(idx) => {
                let lump = self.wad.data(idx);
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
            self.advance_demo();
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
            // "Demo is from a different game version!" — the C
            // code prints the warning and plays it anyway.
            self.game.longtics = false;
        }
        let skill = Skill::from_raw(self.game.demo_buffer[1] as i32);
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
        self.game.action = GameAction::NewGame;
    }

    // The sky for a game (G_InitNew): commercial maps use
    // SKY1/2/3 by map number, Doom 1 by episode. Set once
    // per game, not per level — the vanilla "sky never
    // changes" behaviour.
    fn sky_for(&self, episode: i32, map: i32) -> SkyTexture {
        if self.identity.mode == GameMode::Commercial {
            if map < 12 {
                SkyTexture::Sky1
            } else if map < 21 {
                SkyTexture::Sky2
            } else {
                SkyTexture::Sky3
            }
        } else {
            match episode {
                2 => SkyTexture::Sky2,
                3 => SkyTexture::Sky3,
                4 => SkyTexture::Sky4,
                _ => SkyTexture::Sky1,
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
        if skill > Skill::Nightmare {
            skill = Skill::Nightmare;
        }
        if self.identity.version >= GameVersion::ExeUltimate {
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
        if episode > 1 && self.identity.mode == GameMode::Shareware {
            episode = 1;
        }
        if map < 1 {
            map = 1;
        }
        if map > 9 && self.identity.mode != GameMode::Commercial {
            map = 9;
        }
        self.random.clear();
        if skill == Skill::Nightmare || self.game.respawn_parm {
            self.game.respawn_monsters = true;
        } else {
            self.game.respawn_monsters = false;
        }
        let mut i: usize = 0;
        while i < 4 {
            self.game.players[i].state = PlayerState::Reborn;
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
        self.game.action = GameAction::Nothing;
    }

    // G_DoSaveGame (g_game.c): persist the live state
    // into the queued slot (p_saveg) and tell the player.
    // The slot name is the menu's save string for the slot.
    pub fn do_save_game(&mut self) {
        self.game.action = GameAction::Nothing;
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
        self.game.action = GameAction::Nothing;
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
        self.game.action = GameAction::Nothing;
        let mut i: usize = 0;
        while i < MAXPLAYERS {
            if self.game.player_in_game[i] {
                self.player_finish_level(i);
            }
            i = i + 1;
        }
        self.am_stop();
        if self.identity.mode != GameMode::Commercial {
            if self.identity.version == crate::d_iwad::GameVersion::ExeChex {
                if self.game.map == 5 {
                    self.game.action = GameAction::Victory;
                    return;
                }
            } else if self.game.map == 8 {
                self.game.action = GameAction::Victory;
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

    // G_DoVictory (g_game.c): the episode is done — start
    // the finale (f_finale).
    pub fn do_victory(&mut self) {
        self.game.action = GameAction::Nothing;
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
        if self.identity.mode == GameMode::Commercial {
            let map = self.game.map;
            let finale = map == 6 || map == 11 || map == 20 || map == 30
                || ((map == 15 || map == 31) && self.game.secretexit);
            if finale {
                self.start_finale();
                return;
            }
        }
        self.game.action = GameAction::WorldDone;
    }

    // G_DoWorldDone (g_game.c): the intermission is done —
    // load the next level (wminfo.next is 0-based).
    pub fn do_world_done(&mut self) {
        self.game.action = GameAction::Nothing;
        self.end_intermission();
        self.game.map = self.wi_next_level();
        self.game.secretexit = false;
        self.do_load_level();
    }

    // G_DoReborn (g_game.c): single player reloads the
    // level; netgame reborns at a deathmatch start spot
    // (phase 5 — no netgame in phase 3, so a netgame reborn
    // reloads too rather than stranding the player).
    pub fn do_reborn(&mut self, _player: usize) {
        self.game.action = GameAction::LoadLevel;
    }

    // G_DoLoadLevel: P_SetupLevel loads the map, things and
    // player spawn (phase 3); the renderer (phase 4) draws
    // the level each tic through D_Display.
    pub fn do_load_level(&mut self) {
        self.game.level_start_tic = self.tic;
        // Set the sky map (G_DoLoadLevel, first thing, before
        // P_SetupLevel): skyflatnum is the F_SKY1 flat, and
        // skytexture is the game's sky (set once per game in
        // init_new — the vanilla "sky never changes" behaviour)
        // except on commercial Final Doom / Chex, where the
        // C code re-picks it per level by map number.
        self.render.skyflatnum = flat_num_for_name(&self.rdata, &self.wad, &SKYFLATNAME);
        let sky_name: [u8; 8] = if self.identity.mode == GameMode::Commercial
            && (self.identity.version == GameVersion::ExeFinal2
                || self.identity.version == GameVersion::ExeChex)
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
                SkyTexture::Sky1 => b'1',
                SkyTexture::Sky2 => b'2',
                SkyTexture::Sky3 => b'3',
                SkyTexture::Sky4 => b'4',
            };
            n
        };
        self.render.skytexture = texture_num_for_name(&self.rdata, &sky_name);
        // A level load forces a wipe in the C code (f_wipe,
        // phase 5); track the state, no wipe runs.
        if self.game.wipe_state == Some(GameState::Level) {
            self.game.wipe_state = None;
        }
        self.game.state = GameState::Level;
        let mut i: usize = 0;
        while i < 4 {
            self.game.turbo_detected[i] = false;
            if self.game.player_in_game[i] && self.game.players[i].state == PlayerState::Dead {
                self.game.players[i].state = PlayerState::Reborn;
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
        self.game.action = GameAction::Nothing;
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
        if self.game.state == GameState::Level
            && key == input::KEY_F12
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
        if self.game.action == GameAction::Nothing
            && !self.game.single_demo
            && (self.game.demo_playback || self.game.state == GameState::DemoScreen)
        {
            self.start_control_panel();
            return true;
        }
        if self.game.state == GameState::Level {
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
        if self.game.state == GameState::Finale
            && self.finale.stage == crate::f_finale::FinaleStage::Cast
        {
            self.f_cast_responder();
        }
        // Pause: the key sets sendpause; the ticcmd carries it.
        if key == input::KEY_PAUSE {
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
        // spot (phase 5 — no netgame in phase 3).
        let mut i: usize = 0;
        while i < MAXPLAYERS {
            if self.game.player_in_game[i] && self.game.players[i].state == PlayerState::Reborn {
                self.do_reborn(i);
            }
            i = i + 1;
        }
        while self.game.action != GameAction::Nothing {
            match self.game.action {
                GameAction::LoadLevel => self.do_load_level(),
                GameAction::NewGame => self.do_new_game(),
                GameAction::LoadGame => self.do_load_game(),
                GameAction::SaveGame => self.do_save_game(),
                GameAction::PlayDemo => self.do_play_demo(),
                GameAction::Completed => self.do_completed(),
                GameAction::Victory => self.do_victory(),
                GameAction::WorldDone => self.do_world_done(),
                GameAction::Screenshot => self.game.action = GameAction::Nothing,
                GameAction::Nothing => break,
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
                        self.game.action = GameAction::SaveGame;
                    }
                    _ => (),
                }
            }
            i = i + 1;
        }
        // Leaving the intermission ends it (WI_End, phase 5).
        self.game.old_state = self.game.state;
        match self.game.state {
            GameState::Level => {
                // P_Ticker (phase 3), ST_Ticker / AM_Ticker
                // (phase 5).
                crate::p_tick::p_ticker(self);
                self.st_ticker();
                self.am_ticker();
                self.hu_ticker();
            }
            GameState::Intermission => self.wi_ticker(),
            GameState::Finale => self.f_ticker(),
            GameState::DemoScreen => self.page_ticker(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{read_test_wad, test_wad_from_bytes};

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    // A Doom without the title started (the -playdemo path):
    // a demo deferred before the first tic is not clobbered
    // by the attract advance.
    fn real_doom_no_title() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        Doom::from_wad(wad).ok()
    }

    // Build a Doom directly from a Wad (Doom::from_wad is the
    // testable half of Doom::new; see doom.rs).
    fn demo_header(doom: &Doom, name: &str) -> [u8; 13] {
        let idx = doom.wad.find_str(name).expect("demo lump");
        let data = doom.wad.data(idx);
        let mut h: [u8; 13] = [0u8; 13];
        let mut i: usize = 0;
        while i < 13 {
            h[i] = data[i];
            i = i + 1;
        }
        h
    }

    #[test]
    fn demo_headers_match_the_wad() {
        let doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // DEMO1: v1.9, skill hard (3), E1M5, single player.
        let h1 = demo_header(&doom, "DEMO1");
        assert_eq!(h1[0], 109);
        assert_eq!(h1[1], 3);
        assert_eq!(h1[2], 1);
        assert_eq!(h1[3], 5);
        assert_eq!(h1[4], 0);
        assert_eq!(h1[8], 0);
        assert_eq!([h1[9], h1[10], h1[11], h1[12]], [1, 0, 0, 0]);
        // DEMO2: E2M2. DEMO3: E3M5.
        let h2 = demo_header(&doom, "DEMO2");
        assert_eq!((h2[2], h2[3]), (2, 2));
        let h3 = demo_header(&doom, "DEMO3");
        assert_eq!((h3[2], h3[3]), (3, 5));
    }

    #[test]
    fn build_ticcmd_moves_and_turns() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Forward only.
        doom.keys.set(input::KEY_UPARROW, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.forwardmove, 0x19);
        assert_eq!(cmd.sidemove, 0);
        assert_eq!(cmd.angleturn, 0);
        assert_eq!(cmd.buttons, 0);
        // Run (shift) doubles the move.
        doom.keys.set(input::KEY_RSHIFT, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.forwardmove, 0x32);
        doom.keys.set(input::KEY_RSHIFT, false);
        // Turning: left adds angleturn (slow turn first:
        // ANGLETURN[2] = 320 while turnheld < 6).
        doom.keys.set(input::KEY_UPARROW, false);
        doom.keys.set(input::KEY_LEFTARROW, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.angleturn, 320);
        // Strafe + left moves sideways instead of turning.
        doom.keys.set(input::KEY_RALT, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.sidemove, -0x18);
        assert_eq!(cmd.angleturn, 0);
        doom.keys.set(input::KEY_RALT, false);
        // Fire / use buttons.
        doom.keys.set(input::KEY_LEFTARROW, false);
        doom.keys.set(input::KEY_FIRE, true);
        doom.keys.set(input::KEY_USE, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.buttons & BT_ATTACK, BT_ATTACK);
        assert_eq!(cmd.buttons & BT_USE, BT_USE);
        // Weapon key '3' selects weapon 2 (0-based).
        doom.keys.set(input::KEY_FIRE, false);
        doom.keys.set(input::KEY_USE, false);
        doom.keys.set(b'3', true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.buttons & BT_CHANGE, BT_CHANGE);
        assert_eq!((cmd.buttons >> BT_WEAPONSHIFT) & 7, 2);
    }

    #[test]
    fn turn_accelerates_after_slow_turn_tics() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.keys.set(input::KEY_LEFTARROW, true);
        // Tics 1..5: slow turn (320). Tic 6: full turn (640).
        let mut i: i32 = 0;
        while i < 5 {
            let cmd = doom.build_ticcmd();
            assert_eq!(cmd.angleturn, 320);
            i = i + 1;
        }
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.angleturn, 640);
        // The counter only resets when no turn key is held:
        // switching directly from left to right stays fast.
        doom.keys.set(input::KEY_LEFTARROW, false);
        doom.keys.set(input::KEY_RIGHTARROW, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.angleturn, -640);
        // Release both keys for one tic: the counter resets,
        // so the next turn is slow again.
        doom.keys.set(input::KEY_RIGHTARROW, false);
        let _ = doom.build_ticcmd();
        doom.keys.set(input::KEY_RIGHTARROW, true);
        let cmd = doom.build_ticcmd();
        assert_eq!(cmd.angleturn, -320);
    }

    #[test]
    fn demo1_plays_and_ends_at_the_marker() {
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_play_demo("demo1");
        // First tick: the demo starts (E1M5, skill hard).
        doom.tick();
        assert!(doom.game.demo_playback);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 5);
        assert!(doom.game.skill == Skill::Hard);
        assert!(doom.game.state == GameState::Level);
        // DEMO1 is 1710 tics; run past the end. The demo must
        // end exactly at the marker and advance the attract
        // sequence. This run has no title, so demosequence
        // starts at -1 and the next step is TITLEPIC (0).
        let mut n: u32 = 0;
        while n < 1800 {
            doom.tick();
            n = n + 1;
        }
        assert!(!doom.game.demo_playback);
        assert_eq!(doom.game.demosequence, 0);
        assert!(doom.game.state == GameState::DemoScreen);
        assert_eq!(doom.game.pagename, [b'T', b'I', b'T', b'L', b'E', b'P', b'I', b'C']);
        assert_eq!(doom.game.demo_tics, 1710);
    }

    #[test]
    fn demo_playback_is_deterministic() {
        let run = |mut doom: Doom, n: u32| -> (u32, u32, u32) {
            doom.defer_play_demo("demo1");
            let mut i: u32 = 0;
            while i < n {
                doom.tick();
                i = i + 1;
            }
            (doom.game.demo_hash, doom.game.demo_tics, doom.sim_hash())
        };
        let a = match real_doom_no_title() {
            Some(d) => run(d, 1800),
            None => return,
        };
        let b = match real_doom_no_title() {
            Some(d) => run(d, 1800),
            None => return,
        };
        assert_eq!(a, b);
        assert_eq!(a.1, 1710);
        // demo_hash hashes only the demo ticcmd bytes, so it
        // must not move when the sim lands (Phase 2 baseline).
        assert_eq!(a.0, 0x050fe17d);
        // sim_hash is the sim baseline: it pins the live sim
        // state at the end of DEMO1. The sight fix (BSP
        // P_CheckSight, t970) moved it from 0x95979807:
        // the demo now follows vanilla's P_Random stream
        // for the full 1710 tics, so the demo player dies
        // at tic 626, reborns at 629, and dies again
        // before the end (health 0, armor 35, 18 kills).
        assert_eq!(a.2, 0x49585b58);
    }

    // The --play script from doom-dev, driven through Doom
    // directly. Same segments, same idle/settle tic pattern
    // as main.rs. Pins the sim-remediation scripted-play
    // end state.
    #[test]
    fn scripted_play_e1m1() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                _ => None,
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        let script = "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,RIGHT:29,UP:30,USE:2,UP:50,FIRE:60,UP:30,FIRE:60,FIRE:90";
        let mut si: usize = 0;
        while si < script.len() {
            // Split one "KEYS:COUNT" segment.
            let mut comma: usize = si;
            while comma < script.len() && script.as_bytes()[comma] != b',' {
                comma = comma + 1;
            }
            let seg = &script[si..comma];
            let mut colon: usize = 0;
            while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                colon = colon + 1;
            }
            let keys = &seg[..colon];
            let mut count: u32 = 0;
            let mut ci: usize = colon + 1;
            while ci < seg.len() {
                count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                ci = ci + 1;
            }
            // Hold the keys for `count` tics.
            let mut ki: usize = 0;
            while ki < keys.len() {
                let mut plus: usize = ki;
                while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                    plus = plus + 1;
                }
                if let Some(k) = play_keys(&keys[ki..plus]) {
                    doom.keys.set(k, true);
                }
                ki = plus + 1;
            }
            let mut t: u32 = 0;
            while t < count {
                doom.tick();
                t = t + 1;
            }
            // Release and give the key-up one idle tic.
            let mut ki: usize = 0;
            while ki < keys.len() {
                let mut plus: usize = ki;
                while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                    plus = plus + 1;
                }
                if let Some(k) = play_keys(&keys[ki..plus]) {
                    doom.keys.set(k, false);
                }
                ki = plus + 1;
            }
            doom.tick();
            si = comma + 1;
        }
        let mut t: u32 = 0;
        while t < 5 {
            doom.tick();
            t = t + 1;
        }
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        // Measured end state (sight fix, BSP P_CheckSight):
        // the player moved from (1056,-3616) to
        // (1973,-2573), picked up the armor bonus, opened
        // the courtyard door, fired 11 shots, killed one
        // trooper, and took more damage than the old
        // diverged sim (86 hp; the 1 armor point absorbed
        // part of it). Monsters now see the player as
        // vanilla does, so the combat plays out
        // differently from the pre-fix 95 hp end state.
        assert_eq!(doom.level.leveltime, 742);
        assert_eq!(x, 1973);
        assert_eq!(y, -2573);
        assert_eq!(p.health, 86);
        assert_eq!(p.armorpoints, 0);
        assert_eq!(p.ammo[0], 39);
        assert_eq!(p.killcount, 1);
        assert_eq!(doom.level.totalkills, 6);
        assert_eq!(p.itemcount, 1);
        assert_eq!(doom.level.totalitems, 37);
        assert_eq!(doom.sim_hash(), 0xd99ace1c);
    }

    // E1M1 exit -> intermission -> E1M2, driven by the
    // --play script from doom-dev (drive26). Pins the live
    // level completion: a real walk to the exit switch
    // (linedef 330, special 11), USEd from the exit room,
    // the intermission tallying the level totals, then
    // FIRE taps accelerating StatCount -> ShowNextLoc ->
    // NoState -> WorldDone and the player running north
    // in E1M2. No cheats.
    #[test]
    fn e1m1_exit_to_e1m2() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                doom.tick();
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        // Part 1: the walk to the exit switch and USE it.
        // Ends in the exit room facing west; the final
        // USE triggers the exit.
        run_script(
            &mut doom,
            "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,UP:10,RIGHT:28,UP+RUN:30,USE:2,UP+RUN:40,RIGHT:28,UP+RUN:7,LEFT:28,UP+RUN:60,UP+RUN:6,RIGHT:28,UP+RUN:6,LEFT:28,UP+RUN:15,RIGHT:28,STRAFE_R+UP+RUN:25,UP+RUN:40,UP+RUN:30,LEFT:28,UP+RUN:15,RIGHT:28,UP+RUN:35,USE:2,UP+RUN:45,FIRE:80,UP+RUN:25,USE:2,UP+RUN:35,RIGHT:28,UP:4,USE:2,UP:8,USE:2",
        );
        assert!(doom.game.state == GameState::Intermission);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 1);
        assert_eq!(doom.level.leveltime, 1187);
        let p = &doom.game.players[doom.game.console_player];
        assert_eq!(p.health, 40);
        assert_eq!(p.killcount, 1);
        assert_eq!(doom.level.totalkills, 6);
        assert_eq!(p.itemcount, 2);
        assert_eq!(doom.level.totalitems, 37);
        // Part 2: FIRE taps accelerate the intermission
        // (the UP key alone does not: only ATTACK/USE
        // edges set acceleratestage), then the player runs
        // north in E1M2.
        run_script(
            &mut doom,
            "FIRE:2,UP:30,FIRE:2,UP:30,FIRE:2,UP:30,UP+RUN:40",
        );
        let mut t: u32 = 0;
        while t < 5 {
            doom.tick();
            t = t + 1;
        }
        assert!(doom.game.state == GameState::Level);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 2);
        assert_eq!(doom.level.leveltime, 69);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -32);
        assert_eq!(y, 521);
        assert_eq!(p.health, 40);
        assert_eq!(p.armorpoints, 0);
        assert_eq!(p.ammo[0], 44);
        assert_eq!(p.ammo[1], 8);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 41);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 42);
        assert_eq!(doom.sim_hash(), 0x4fb79c79);
    }


    #[test]
    fn e1m2_exit_to_e1m3() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                // Weapon selects are raw ASCII bytes (the guest
                // reads them as BT_CHANGE); the drive records
                // them as "3:1". Without these the replay would
                // fight the whole level with the pistol.
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                doom.tick();
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        // Part 1: the E1M1 exit (same script as
        // e1m1_exit_to_e1m2). Ends in the intermission.
        run_script(
            &mut doom,
            "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,UP:10,RIGHT:28,UP+RUN:30,USE:2,UP+RUN:40,RIGHT:28,UP+RUN:7,LEFT:28,UP+RUN:60,UP+RUN:6,RIGHT:28,UP+RUN:6,LEFT:28,UP+RUN:15,RIGHT:28,STRAFE_R+UP+RUN:25,UP+RUN:40,UP+RUN:30,LEFT:28,UP+RUN:15,RIGHT:28,UP+RUN:35,USE:2,UP+RUN:45,FIRE:80,UP+RUN:25,USE:2,UP+RUN:35,RIGHT:28,UP:4,USE:2,UP:8,USE:2",
        );
        assert!(doom.game.state == GameState::Intermission);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 1);
        assert_eq!(doom.level.leveltime, 1187);
        let p = &doom.game.players[doom.game.console_player];
        assert_eq!(p.health, 40);
        assert_eq!(p.killcount, 1);
        assert_eq!(doom.level.totalkills, 6);
        assert_eq!(p.itemcount, 2);
        assert_eq!(doom.level.totalitems, 37);
        // Part 2: FIRE taps only (no UP keys) accelerate the
        // intermission, so the drive starts in E1M2 at the
        // spawn, not walked north by a trailing UP segment.
        run_script(&mut doom, "FIRE:2,FIRE:2,FIRE:2,FIRE:2,FIRE:2,FIRE:2");
        assert!(doom.game.state == GameState::Level);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 2);
        assert_eq!(doom.level.leveltime, 1);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -32);
        assert_eq!(y, -240);
        assert_eq!(p.health, 40);
        assert_eq!(p.armorpoints, 0);
        assert_eq!(p.ammo[0], 44);
        assert_eq!(p.ammo[1], 8);
        assert_eq!(doom.sim_hash(), 0xb0121a3e);
        // Part 3: the recorded E1M2 drive (v2) — soulsphere
        // detour first (green armor + medikit, the tag-5 switch,
        // then around the south end of the x=1568/1584 walls to
        // the soulsphere at (1920,352): 40 -> 148), then the
        // shotgun, the red key, the red door, the west staircase,
        // the tag-11 lift, the tag-12 switch, the north staircase,
        // the exit lifts, and the exit switch. Ends in the
        // intermission at 99 health / 45 armor (was 33 / 29).
        run_script(&mut doom, "3:1,USE:2,:30,:30,RIGHT:13,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:12,FIRE:12,LEFT:9,FIRE:12,FIRE:12,LEFT:11,UP+RUN:8,UP+RUN:5,UP+RUN:3,USE:2,:30,:30,RIGHT:26,FIRE:12,FIRE:12,RIGHT:30,RIGHT:18,UP+RUN:4,UP+RUN:3,RIGHT:13,RIGHT:19,UP+RUN:3,UP+RUN:3,LEFT:9,LEFT:15,UP+RUN:2,UP+RUN:2,USE:2,:30,RIGHT:11,UP+RUN:2,UP+RUN:2,RIGHT:11,UP+RUN:4,RIGHT:9,RIGHT:14,UP+RUN:7,UP+RUN:4,RIGHT:30,RIGHT:20,UP+RUN:7,UP+RUN:3,RIGHT:30,RIGHT:13,UP+RUN:10,UP+RUN:5,LEFT:12,USE:2,:30,:30,LEFT:30,LEFT:16,UP+RUN:12,UP+RUN:8,USE:2,:30,:30,UP+RUN:2,USE:2,:30,:30,LEFT:14,UP+RUN:5,UP+RUN:3,RIGHT:30,RIGHT:19,UP+RUN:12,UP+RUN:12,UP+RUN:12,RIGHT:7,UP+RUN:12,RIGHT:8,RIGHT:30,RIGHT:15,UP+RUN:12,UP+RUN:9,LEFT:27,LEFT:26,UP+RUN:9,RIGHT:7,RIGHT:12,RIGHT:14,UP+RUN:2,LEFT:14,UP+RUN:9,UP+RUN:4,USE:2,:30,:40,RIGHT:8,UP+RUN:7,LEFT:9,LEFT:8,UP+RUN:5,UP+RUN:3,UP+RUN:5,RIGHT:11,RIGHT:30,RIGHT:13,UP+RUN:4,UP+RUN:2,USE:2,:30,:40,LEFT:30,UP+RUN:4,UP+RUN:3,RIGHT:8,UP+RUN:4,UP+RUN:4,USE:2,:30,UP+RUN:4,RIGHT:7,USE:2,:30,:40,UP+RUN:4,UP+RUN:4,USE:2,:30,LEFT:12,UP+RUN:4,UP+RUN:3,USE:2,:30,:40,LEFT:30,LEFT:26,UP+RUN:5,UP+RUN:3,RIGHT:9,USE:2,:30,:40,RIGHT:30,UP+RUN:2,LEFT:24,LEFT:10,UP+RUN:3,UP+RUN:2,RIGHT:11,USE:2,:30,:40,LEFT:26,UP+RUN:5,UP+RUN:3,LEFT:10,RIGHT:14,UP+RUN:6,RIGHT:9,RIGHT:10,LEFT:23,UP+RUN:9,UP+RUN:6,LEFT:8,LEFT:11,LEFT:9,UP+RUN:2,RIGHT:18,RIGHT:30,RIGHT:11,UP+RUN:12,UP+RUN:6,USE:2,:30,:30,LEFT:30,LEFT:16,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:12,UP+RUN:4,USE:2,:30,:30,RIGHT:11,UP+RUN:2,LEFT:8,UP+RUN:4,UP+RUN:2,RIGHT:9,RIGHT:7,UP+RUN:2,UP+RUN:7,UP+RUN:2,LEFT:9,UP+RUN:6,UP+RUN:3,UP+RUN:5,UP+RUN:5,UP+RUN:4,LEFT:18,LEFT:16,UP+RUN:7,UP+RUN:4,UP+RUN:5,UP+RUN:5,UP+RUN:4,UP+RUN:5,UP+RUN:3,UP+RUN:4,LEFT:27,LEFT:7,UP+RUN:12,LEFT:13,RIGHT:16,FIRE:12,UP+RUN:12,UP+RUN:12,RIGHT:30,RIGHT:24,UP+RUN:12,UP+RUN:12,FIRE:12,LEFT:18,LEFT:13,UP+RUN:2,UP+RUN:6,UP+RUN:3,UP+RUN:5,UP+RUN:5,UP+RUN:5,UP+RUN:4,UP+RUN:4,USE:2,:30,:30,RIGHT:26,UP+RUN:4,UP+RUN:3,USE:2,:30,:30,LEFT:30,LEFT:14,UP+RUN:3,RIGHT:15,RIGHT:8,UP+RUN:3,UP+RUN:2,LEFT:30,LEFT:20,UP+RUN:7,UP+RUN:4,RIGHT:11,LEFT:7,FIRE:12,LEFT:12,LEFT:10,FIRE:12,LEFT:24,UP+RUN:12,UP+RUN:12,UP+RUN:12,RIGHT:30,RIGHT:23,UP+RUN:10,UP+RUN:5,LEFT:25,UP+RUN:12,UP+RUN:12,UP+RUN:12,LEFT:9,UP+RUN:7,LEFT:16,LEFT:30,UP+RUN:5,UP+RUN:3,UP+RUN:12,LEFT:7,UP+RUN:12,UP+RUN:12,UP+RUN:9,LEFT:28,UP+RUN:12,LEFT:8,UP+RUN:12,UP+RUN:11,USE:2,:30,:30,LEFT:30,LEFT:18,UP+RUN:12,UP+RUN:9,USE:2,:30,:30,RIGHT:30,RIGHT:15,UP+RUN:3,RIGHT:8,FIRE:12,LEFT:21,UP+RUN:4,UP+RUN:2,RIGHT:25,UP+RUN:12,RIGHT:12,RIGHT:19,RIGHT:11,UP+RUN:3,UP+RUN:2,LEFT:30,LEFT:15,UP+RUN:5,UP+RUN:3,UP+RUN:6,UP+RUN:2,UP+RUN:5,UP+RUN:5,UP+RUN:4,UP+RUN:4,USE:2,:30,:30,USE:2,:30,:30,RIGHT:18,UP+RUN:2,LEFT:10,UP+RUN:4,UP+RUN:2,LEFT:11,UP+RUN:9,LEFT:9,RIGHT:17,UP+RUN:12,UP+RUN:12,UP+RUN:12,FIRE:12,UP+RUN:8,LEFT:10,RIGHT:10,UP+RUN:12,UP+RUN:12,LEFT:30,LEFT:26,FIRE:12,RIGHT:22,UP+RUN:3,UP+RUN:2,RIGHT:14,UP+RUN:12,UP+RUN:12,USE:2,:30,:30,FIRE:12,RIGHT:30,UP+RUN:12,RIGHT:7,UP+RUN:5,RIGHT:8,USE:2,:30,:30,LEFT:17,UP+RUN:2,UP+RUN:5,LEFT:7,UP+RUN:12,UP+RUN:12,UP+RUN:12,RIGHT:9,FIRE:12,LEFT:8,FIRE:12,FIRE:12,UP+RUN:12,UP+RUN:12,RIGHT:9,RIGHT:16,RIGHT:19,UP+RUN:3,UP+RUN:2,LEFT:30,LEFT:18,UP+RUN:6,UP+RUN:3,RIGHT:9,RIGHT:11,FIRE:12,UP+RUN:5,RIGHT:8,FIRE:12,RIGHT:9,UP+RUN:4,UP+RUN:3,RIGHT:11,FIRE:12,UP+RUN:3,UP+RUN:5,UP+RUN:2,LEFT:8,UP+RUN:3,UP+RUN:5,UP+RUN:5,UP+RUN:3,RIGHT:9,RIGHT:22,RIGHT:8,UP+RUN:6,UP+RUN:4,LEFT:27,UP+RUN:12,UP+RUN:12,LEFT:7,UP+RUN:8,LEFT:12,LEFT:30,LEFT:12,UP+RUN:5,UP+RUN:3,USE:2,:30,:40,RIGHT:30,RIGHT:23,UP+RUN:12,UP+RUN:8,LEFT:9,LEFT:30,LEFT:10,UP+RUN:3,USE:2,:30,:40,RIGHT:30,RIGHT:18,FIRE:12,UP+RUN:5,UP+RUN:3,USE:2,:30,:40,LEFT:11,FIRE:12,RIGHT:13,FIRE:12,FIRE:12,LEFT:12,FIRE:12,UP+RUN:6,UP+RUN:4,RIGHT:9,RIGHT:30,RIGHT:19,UP+RUN:12,UP+RUN:6,LEFT:29,LEFT:12,UP+RUN:10,RIGHT:7,UP+RUN:6,RIGHT:9,LEFT:30,UP+RUN:12,UP+RUN:12,LEFT:22,RIGHT:29,USE:2,:30,:30,USE:2,:30,:30,LEFT:30,UP+RUN:10,UP+RUN:5,USE:2,:30,:30,RIGHT:21,UP+RUN:3,UP+RUN:2,RIGHT:13,UP+RUN:9,RIGHT:7,UP+RUN:5,RIGHT:11,RIGHT:14,UP+RUN:11,UP+RUN:5,UP+RUN:12,LEFT:8,UP+RUN:3,RIGHT:10,UP+RUN:6,UP+RUN:4,RIGHT:8,RIGHT:8,RIGHT:11,RIGHT:11,UP+RUN:2,LEFT:22,LEFT:8,UP+RUN:4,UP+RUN:3,UP+RUN:6,LEFT:8,LEFT:15,LEFT:17,UP+RUN:5,UP+RUN:3,RIGHT:16,RIGHT:13,UP+RUN:4,UP+RUN:3,UP+RUN:6,UP+RUN:2,USE:2,:30,:30,LEFT:9,UP+RUN:10,UP+RUN:4,USE:2,:30,:30,RIGHT:19,LEFT:9,FIRE:12,FIRE:12,LEFT:7,RIGHT:10,RIGHT:7,FIRE:12,UP+RUN:2,LEFT:8,LEFT:21,RIGHT:8,FIRE:12,RIGHT:24,LEFT:8,FIRE:12,LEFT:24,RIGHT:19,RIGHT:8,FIRE:12,LEFT:24,UP+RUN:10,UP+RUN:6,LEFT:12,LEFT:12,UP+RUN:4,UP+RUN:3,USE:2,:30,:40,RIGHT:30,RIGHT:16,UP+RUN:12,UP+RUN:9,RIGHT:17,RIGHT:15,UP+RUN:2,USE:2,:30,:40,LEFT:30,LEFT:18,UP+RUN:2,RIGHT:10,UP+RUN:4,UP+RUN:4,USE:2,:30,UP+RUN:4,UP+RUN:4,STRAFE_L+UP+RUN:15,RIGHT:27,UP+RUN:8,UP+RUN:6,LEFT:12,LEFT:9,UP+RUN:6,UP+RUN:4,LEFT:10,LEFT:8,UP+RUN:4,UP+RUN:3,RIGHT:9,USE:2,:30");
        assert!(doom.game.state == GameState::Intermission);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 2);
        assert_eq!(doom.level.leveltime, 8205);
        let p = &doom.game.players[doom.game.console_player];
        assert_eq!(p.health, 99);
        assert_eq!(p.armorpoints, 45);
        assert_eq!(p.ammo[0], 129);
        assert_eq!(p.ammo[1], 14);
        assert_eq!(p.killcount, 21);
        assert_eq!(doom.level.totalkills, 41);
        assert_eq!(p.itemcount, 3);
        assert_eq!(doom.level.totalitems, 42);
        assert_eq!(p.secretcount, 2);
        assert_eq!(doom.level.totalsecret, 6);
        // Part 4: FIRE taps accelerate the intermission into
        // E1M3, then the final wait from the drive.
        run_script(&mut doom, "FIRE:2,FIRE:2,FIRE:2,FIRE:2,FIRE:2,FIRE:2");
        assert!(doom.game.state == GameState::Level);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 3);
        assert_eq!(doom.level.leveltime, 1);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -1472);
        assert_eq!(y, -3344);
        assert_eq!(p.health, 99);
        assert_eq!(p.armorpoints, 45);
        assert_eq!(p.ammo[0], 129);
        assert_eq!(p.ammo[1], 14);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 74);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 95);
        assert_eq!(doom.sim_hash(), 0x41372013);
        run_script(&mut doom, ":40");
        assert_eq!(doom.level.leveltime, 42);
        assert_eq!(doom.sim_hash(), 0x7b658eb7);
    }

    // E1M1 -> E1M5 full recorded playthrough (drive v115):
    // E1M3 completed by the per-tic combat mode (room-clear
    // at the yellow-key fight, combat-go route, blue key,
    // stairs, exit switch) and E1M4 likewise (chaingun, blue
    // key with tag-1 door re-triggers, yellow key, platform
    // switch, exit). Raw segments "!KEYS:COUNT" are exactly
    // COUNT tics with no trailing idle tic (combat controller
    // output); ordinary segments keep the idle tic. No cheats.
    #[test]
    fn e1m3_e1m4_exit_to_e1m5() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        run_script(&mut doom, include_str!("playthrough_e1m1_e1m5.txt"));
        assert!(doom.game.state == GameState::Level);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 5);
        assert_eq!(doom.level.leveltime, 42);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -224);
        assert_eq!(y, -624);
        assert_eq!(p.health, 24);
        assert_eq!(p.armorpoints, 93);
        assert_eq!(p.ammo[0], 239);
        assert_eq!(p.ammo[1], 43);
        assert_eq!(p.ammo[2], 20);
        assert_eq!(p.ammo[3], 1);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 91);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 29);
        assert_eq!(doom.sim_hash(), 0x81437bab);
    }

    // E1M1 -> E1M6 full recorded playthrough (drive v174):
    // E1M5 completed live, no cheats. The west-pit crossing
    // was beaten by triggering the closet doors (ld 191/192)
    // and clearing the funnel from a chokepoint anchor, then
    // the far-west secret detour (radsuit, chainsaw,
    // soulsphere) before the push-go (Z) nukage crossing to
    // switch ld 189; east stairs, sector-99 medikit detour,
    // sector-100 north strip, blue key, blue door, sector
    // 106 medikits, exit switch ld 409. E1M5 exit leveltime
    // 19664, kills 91/91. Raw segments "!KEYS:COUNT" are
    // exactly COUNT tics with no trailing idle tic.
    #[test]
    fn e1m5_exit_to_e1m6() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        run_script(&mut doom, include_str!("playthrough_e1m1_e1m6.txt"));
        assert!(doom.game.state == GameState::Level);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 6);
        assert_eq!(doom.level.leveltime, 62);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, 32);
        assert_eq!(y, -1376);
        assert_eq!(p.health, 44);
        assert_eq!(p.armorpoints, 52);
        assert_eq!(p.ammo[0], 153);
        assert_eq!(p.ammo[1], 84);
        assert_eq!(p.ammo[2], 20);
        assert_eq!(p.ammo[3], 3);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 118);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 99);
        assert_eq!(doom.sim_hash(), 0xfc553ed1);
    }


    // E1M1 -> E1M7 full recorded playthrough (drive w26):
    // E1M6 completed live, no cheats: red key first (blue
    // key is behind the red door), megaarmor via the nukage
    // and the south return loop, blue door east, switch
    // ld 438 in sector 221 (opens tag-4 door 242), yellow
    // key, rocket launcher sector 190, lift + yellow door,
    // switch ld 822 sector 51, sector-20 trigger/retreat
    // cycles, switch ld 599, spectre pit, exit switch
    // ld 627. E1M6 kills 113/118, exit leveltime 26657.
    // Raw segments "!KEYS:COUNT" are exactly COUNT tics
    // with no trailing idle tic.
    #[test]
    fn e1m6_exit_to_e1m7() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        run_script(&mut doom, include_str!("playthrough_e1m1_e1m7.txt"));
        assert!(doom.game.state == GameState::Level);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 7);
        assert_eq!(doom.level.leveltime, 62);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, 96);
        assert_eq!(y, 528);
        assert_eq!(p.health, 61);
        assert_eq!(p.armorpoints, 16);
        assert_eq!(p.ammo[0], 89);
        assert_eq!(p.ammo[1], 99);
        assert_eq!(p.ammo[2], 60);
        assert_eq!(p.ammo[3], 19);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 84);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 84);
        assert_eq!(doom.sim_hash(), 0x0c4c6960);
    }


    // E1M1 -> E1M8 full recorded playthrough (drive x25):
    // E1M7 completed live, no cheats: yellow key first
    // (lift sector 23, east strip sector 27), yellow door
    // 39 south, sector-116 trigger/retreat vs the plat
    // shotguys, red key via lift sector 70, medikit sector
    // 12, blue key through the red door (grabbed from below
    // the platform), blue door, south route 85/86/144/87
    // to switch ld 762 (opens door 104), exit switch
    // ld 810. E1M7 kills 78/84, exit leveltime 22665.
    // Raw segments "!KEYS:COUNT" are exactly COUNT tics
    // with no trailing idle tic.
    #[test]
    fn e1m7_exit_to_e1m8() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        run_script(&mut doom, include_str!("playthrough_e1m1_e1m8.txt"));
        assert!(doom.game.state == GameState::Level);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 8);
        assert_eq!(doom.level.leveltime, 62);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, -128);
        assert_eq!(y, -224);
        assert_eq!(p.health, 77);
        assert_eq!(p.armorpoints, 64);
        assert_eq!(p.ammo[0], 72);
        assert_eq!(p.ammo[1], 100);
        assert_eq!(p.ammo[2], 60);
        assert_eq!(p.ammo[3], 19);
        assert_eq!(p.killcount, 0);
        assert_eq!(doom.level.totalkills, 27);
        assert_eq!(p.itemcount, 0);
        assert_eq!(doom.level.totalitems, 3);
        assert_eq!(doom.sim_hash(), 0xe27f9bbe);
    }


    // E1M1 -> FINALE full recorded playthrough (drive y13):
    // E1M8 completed live, no cheats: switch ld 141,
    // demon-pit room-clear, soulsphere sector 24, sector
    // 32 medikit/green armor, corridor lift, baron doors
    // triggered then corridor-mouth funnel with boss
    // range-keeping and rockets (both barons dead,
    // untouched at 124HP), arena rocketbox/medikit, pit
    // switch ld 233 spec 7 builds the stairs, teleporter
    // pad to the spec-11 end pit. E1M8 kills 16/27,
    // finale leveltime 5793. Raw segments "!KEYS:COUNT"
    // are exactly COUNT tics with no trailing idle tic.
    #[test]
    fn e1m8_finale_episode_complete() {
        fn play_keys(token: &str) -> Option<u8> {
            match token {
                "UP" => Some(input::KEY_UPARROW),
                "DOWN" => Some(input::KEY_DOWNARROW),
                "LEFT" => Some(input::KEY_LEFTARROW),
                "RIGHT" => Some(input::KEY_RIGHTARROW),
                "FIRE" => Some(input::KEY_FIRE),
                "USE" => Some(input::KEY_USE),
                "RUN" => Some(input::KEY_RSHIFT),
                "STRAFE" => Some(input::KEY_RALT),
                "STRAFE_L" => Some(input::KEY_STRAFE_L),
                "STRAFE_R" => Some(input::KEY_STRAFE_R),
                "2" => Some(b'2'),
                "3" => Some(b'3'),
                "4" => Some(b'4'),
                "5" => Some(b'5'),
                "6" => Some(b'6'),
                "7" => Some(b'7'),
                _ => None,
            }
        }
        fn run_script(doom: &mut Doom, script: &str) {
            let mut si: usize = 0;
            while si < script.len() {
                let mut comma: usize = si;
                while comma < script.len() && script.as_bytes()[comma] != b',' {
                    comma = comma + 1;
                }
                let seg = &script[si..comma];
                if seg.is_empty() {
                    si = comma + 1;
                    continue;
                }
                let raw = seg.as_bytes()[0] == b'!';
                let seg = if raw { &seg[1..] } else { seg };
                let mut colon: usize = 0;
                while colon < seg.len() && seg.as_bytes()[colon] != b':' {
                    colon = colon + 1;
                }
                let keys = &seg[..colon];
                let mut count: u32 = 0;
                let mut ci: usize = colon + 1;
                while ci < seg.len() && seg.as_bytes()[ci] >= b'0' && seg.as_bytes()[ci] <= b'9' {
                    count = count * 10 + (seg.as_bytes()[ci] - b'0') as u32;
                    ci = ci + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, true);
                    }
                    ki = plus + 1;
                }
                let mut t: u32 = 0;
                while t < count {
                    doom.tick();
                    t = t + 1;
                }
                let mut ki: usize = 0;
                while ki < keys.len() {
                    let mut plus: usize = ki;
                    while plus < keys.len() && keys.as_bytes()[plus] != b'+' {
                        plus = plus + 1;
                    }
                    if let Some(k) = play_keys(&keys[ki..plus]) {
                        doom.keys.set(k, false);
                    }
                    ki = plus + 1;
                }
                if !raw {
                    doom.tick();
                }
                si = comma + 1;
            }
        }
        let mut doom = match real_doom_no_title() {
            Some(d) => d,
            None => return,
        };
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        run_script(&mut doom, include_str!("playthrough_e1m1_finale.txt"));
        assert!(doom.game.state == GameState::Finale);
        assert_eq!(doom.game.episode, 1);
        assert_eq!(doom.game.map, 8);
        assert_eq!(doom.level.leveltime, 5793);
        let p = &doom.game.players[doom.game.console_player];
        let (x, y) = match p.mo {
            Some(m) => {
                let mo = &doom.level.mobjs[m];
                (
                    mo.x / crate::fixed::FRACUNIT,
                    mo.y / crate::fixed::FRACUNIT,
                )
            }
            None => (0, 0),
        };
        assert_eq!(x, 606);
        assert_eq!(y, 6491);
        assert_eq!(p.health, 6);
        assert_eq!(p.armorpoints, 45);
        assert_eq!(p.ammo[0], 56);
        assert_eq!(p.ammo[1], 100);
        assert_eq!(p.ammo[2], 60);
        assert_eq!(p.ammo[3], 7);
        assert_eq!(p.killcount, 16);
        assert_eq!(doom.level.totalkills, 27);
        assert_eq!(p.itemcount, 1);
        assert_eq!(doom.level.totalitems, 3);
        assert_eq!(doom.sim_hash(), 0xb80002c7);
    }

    #[test]
    fn attract_sequence_cycles_title_demo_credit() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Tick 1: the title screen (demosequence 0, TITLEPIC).
        doom.tick();
        assert_eq!(doom.game.demosequence, 0);
        assert!(doom.game.state == GameState::DemoScreen);
        assert_eq!(doom.game.pagename, [b'T', b'I', b'T', b'L', b'E', b'P', b'I', b'C']);
        // The title page counts 170 down to -1 (171 tics: the
        // advance flag is consumed on the next tick), then
        // demo1 starts.
        let mut n: u32 = 0;
        while n < 171 {
            doom.tick();
            n = n + 1;
        }
        assert!(doom.game.demo_playback);
        assert_eq!(doom.game.demosequence, 1);
        // Past the demo (1710 tics) + the 200-tic CREDIT page
        // (201 tics by the same count), demo2 starts
        // (demosequence 3).
        let mut n: u32 = 0;
        while n < 1710 + 201 + 1 {
            doom.tick();
            n = n + 1;
        }
        assert!(doom.game.demo_playback);
        assert_eq!(doom.game.demosequence, 3);
        assert_eq!(doom.game.map, 2);
        assert_eq!(doom.game.episode, 2);
    }

    #[test]
    fn pause_toggles_through_the_special_button() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // A real new game (not a demo): at the title any key
        // opens the menu instead of pausing. Tick once so the
        // title is running, then defer the new game.
        doom.tick();
        doom.defer_init_new(Skill::Medium, 1, 1);
        doom.tick();
        assert!(doom.game.state == GameState::Level);
        assert!(!doom.game.paused);
        doom.keys.set(input::KEY_PAUSE, true);
        doom.tick();
        assert!(doom.game.paused);
        // The key is still held, but send_pause only fires on
        // the key-down edge: the next tick stays paused.
        doom.tick();
        assert!(doom.game.paused);
        // Release and press again: unpause.
        doom.keys.set(input::KEY_PAUSE, false);
        doom.tick();
        doom.keys.set(input::KEY_PAUSE, true);
        doom.tick();
        assert!(!doom.game.paused);
    }
}
