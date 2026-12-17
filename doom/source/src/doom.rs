// The DOOM engine state.
//
// All engine state lives here (no `static mut` â€” it needs unsafe).
// Subsystems are separate modules (wad, zone, random, video, input)
// whose state is owned by this struct; the game core (d_main,
// g_game, m_menu, hu_stuff) is here in phase 2, and gameplay
// (p_*) and the renderer (r_*) land in later phases.
//
// Phase 2: startup (d_iwad / d_main), the game state machine
// (g_game), the menu (m_menu), HUD messages (hu_stuff) and demo
// playback. Boot to the title screen, attract demo playing,
// working menu. The renderer (phase 4) and sound (phase 5)
// are still out.

use crate::d_iwad::{identify_game, GameIdentity};
use crate::g_game::Game;
use crate::hu_stuff::Hu;
use crate::m_config::Config;
use crate::m_menu::{key_char, Menu};
use crate::p_mapdata::Level;
use crate::r_defs::RData;
use crate::r_main::Render;
use crate::s_sound::SoundSystem;

// I_Error (i_system.c): vanilla prints the message, runs its
// exit funcs and terminates the game process. The guest has no
// fatal-error service and the host compiles guests with
// panic=abort, so a panic is the guest's abort: the game
// terminates, as vanilla's I_Error terminates it, and the
// panic message is the vanilla message (visible in the dev
// harness stderr; in a package the host reports the abort).
// Use only where vanilla I_Errors â€” never for recoverable
// conditions. (Precedent: p_mobj.rs panics on internal
// invariants that cannot happen; p_inter.rs / p_enemy.rs
// degrade gracefully at I_Error sites that are unreachable
// for real data. The two sites below are reachable vanilla
// I_Errors, so they abort instead of silently diverging.)
pub fn i_error(msg: &str) -> ! {
    let _ = crate::gamepkg::diagnostic_bytes(3, 1, msg.as_bytes());
    let trap = [0u8; 1];
    let idx = msg.len().wrapping_add(2);
    let _ = trap[idx];
    loop {}
}

pub struct Doom {
    pub wad: crate::wad::Wad,
    pub zone: crate::zone::Zone,
    pub random: crate::random::Random,
    pub video: crate::video::Video,
    pub keys: crate::input::DoomKeys,
    pub tic: u32,
    pub time_ms: u32,
    pub identity: GameIdentity,
    pub game: Game,
    pub menu: Menu,
    pub hu: Hu,
    pub level: Level,
    pub prev_keys: [bool; 256],
    // Renderer (phase 4): per-frame render state and the
    // loaded render data (textures, flats, sprites).
    // Boxed: Render is ~211 KB (visplanes, light tables),
    // and a Doom on the stack must stay small â€” the
    // save/load round-trip test holds two Dooms plus a
    // third under construction, which overflows the 8 MB
    // test stack with Render inline (same fix as Blast
    // Corps boxing the framebuffer).
    pub render: Box<Render>,
    pub rdata: RData,
    // Sound (phase 5): SFX channels, the MUS/OPL music
    // player, volumes and mix stats.
    pub sound: SoundSystem,
    // Config (phase 5): default.cfg contents â€” bindings,
    // volumes, screen size, messages, detail, gamma.
    pub config: Config,
    // Cached tick-save blob (phase 5): the host blob read
    // once at startup, written back on every save/config
    // change. None until the first host read.
    pub save_blob: Option<Vec<u8>>,
    // Status bar (phase 5, st_stuff): face state, widget
    // lump indices, current palette.
    pub st: crate::st_stuff::StatusBar,
    // Intermission (phase 5, wi_stuff), finale (f_finale)
    // and melt wipe (f_wipe) state.
    pub wi: crate::wi_stuff::Intermission,
    pub finale: crate::f_finale::Finale,
    pub wipe: crate::f_wipe::Wipe,
    // Automap (phase 5, am_map) and cheat state (m_cheat).
    pub am: crate::am_map::Automap,
    pub cheats: crate::m_cheat::Cheats,
    // ENDOOM (phase 5, endoom): set once the end screen
    // has been drawn into the framebuffer.
    pub endoom_shown: bool,
    // Dev harness only: skip display() in tick() so long
    // drive runs iterate on sim speed alone. Display is
    // draw-only (wipe M_Random + palette aside), so sim
    // state is unaffected; verified by identical sim_hash
    // on the pinned drives. Never set by the guest path.
    pub fast: bool,
    // Interactive live runtime mode: when true, screen melt wipes animate
    // one 35 Hz frame per present instead of collapsing into a single tic.
    // Headless tests and doom-dev keep this false for 1-frame-per-tic hashes.
    pub live_wipe: bool,
    pub mouse_dx: i32,
    pub mouse_dy: i32,
}

impl Doom {
    pub fn new(wad_bytes: Vec<u8>) -> Result<Doom, crate::wad::WadError> {
        let wad = crate::wad::Wad::open(wad_bytes)?;
        let mut doom = Doom::from_wad(wad)?;
        doom.start_title();
        Ok(doom)
    }

    // Build without starting the title (the -playdemo path:
    // vanilla calls G_DeferedPlayDemo and D_DoomLoop directly
    // without D_StartTitle, so a demo deferred before the
    // first tic is not clobbered by the attract advance).
    pub fn new_no_title(wad_bytes: Vec<u8>) -> Result<Doom, crate::wad::WadError> {
        let wad = crate::wad::Wad::open(wad_bytes)?;
        Doom::from_wad(wad)
    }

    // The testable half of Doom::new: build from an
    // already-opened WAD. Does not start the title; the
    // caller starts it (Doom::new) or defers a demo instead.
    pub fn from_wad(wad: crate::wad::Wad) -> Result<Doom, crate::wad::WadError> {
        let identity = match identify_game(&wad) {
            Some(id) => id,
            None => return Err(crate::wad::WadError::UNKNOWNIWAD),
        };
        let mut video = crate::video::Video::new();
        video.load_palette(&wad);
        video.load_colormap(&wad);
        let mut doom = Doom {
            wad: wad,
            zone: crate::zone::Zone::new(16 * 1024 * 1024),
            random: crate::random::Random::new(),
            video: video,
            keys: crate::input::DoomKeys::new(),
            tic: 0,
            time_ms: 0,
            identity: identity,
            game: Game::new(),
            menu: Menu::new(),
            hu: Hu::new(),
            level: Level::new(),
            prev_keys: [false; 256],
            render: Box::new(Render::new()),
            rdata: RData::new(),
            sound: SoundSystem::new(),
            config: Config::defaults(),
            save_blob: None,
            st: crate::st_stuff::StatusBar::new(),
            wi: crate::wi_stuff::Intermission::new(),
            finale: crate::f_finale::Finale::new(),
            wipe: crate::f_wipe::Wipe::new(),
            am: crate::am_map::Automap::new(),
            cheats: crate::m_cheat::Cheats::new(),
            endoom_shown: false,
            fast: false,
            live_wipe: false,
            mouse_dx: 0,
            mouse_dy: 0,
        };
        doom.menu_init();
        doom.hu_init();
        // Load the persisted config (and save-slot names)
        // from the host tick-save blob, if one exists.
        doom.load_persisted_config();
        // R_Init (r_main.c): once at startup, before the
        // first level loads â€” render data, sprite defs,
        // light tables, sky map, translation tables, and
        // the 320x168 view size. The WAD is open and the
        // palette / colormap are loaded above.
        crate::r_main::init_render(&mut doom);
        // P_Init (p_setup.c): the flat/texture animation
        // list, built from the WAD once at startup (after
        // R_InitTextures â€” init_render above filled the
        // texture/flat tables init_pic_anims looks up).
        crate::p_spec::init_pic_anims(&mut doom);
        Ok(doom)
    }

    pub fn set_render_scale(&mut self, scale: u32) {
        let s = if scale < 1 {
            1usize
        } else if scale > 4 {
            4usize
        } else {
            scale as usize
        };
        if self.video.scale == s
            && self.video.width == crate::video::SCREEN_W * s
            && self.render.scale == s as i32
        {
            return;
        }
        self.video.resize(s);
        self.render.scale = s as i32;
        self.apply_view_size();
    }

    // One 35 Hz game tic (d_loop.c TryRunTics + D_Display):
    // events, then the game tic (an attract advance if one
    // was queued, then G_Ticker), then the menu ticker, then
    // the display. The C code builds the ticcmd in
    // TryRunTics for the *next* tic; the guest builds and
    // consumes it in the same tic (see g_game.rs), so live
    // input is one tic fresher. Demo playback is unaffected.
    pub fn tick(&mut self) {
        self.tic = self.tic.wrapping_add(1);
        self.time_ms = self.time_ms.wrapping_add(1000 / 35);
        self.process_events();
        if self.game.advance_demo {
            self.do_advance_demo();
        }
        self.g_ticker();
        self.menu_ticker();
        // Sound: per-tic SFX update + mix + host submit.
        // Runs after the game tic so this tic's sounds are
        // mixed in the same tic they started. Skipped in
        // fast mode: mixing consumes no sim randomness
        // (variant picks happen in the sim), verified by
        // identical sim_hash on the pinned drives.
        if !self.fast {
            self.sound_tick();
            self.display();
        }
    }

    // D_ProcessEvents (d_loop.c): feed each key-down edge
    // (down now, up last tic) to the menu first, then the
    // game. Edges are scanned in ascending key-code order,
    // so simultaneous keys are deterministic.
    fn process_events(&mut self) {
        let mut key: u16 = 0;
        while key < 256 {
            let k = key as u8;
            let down = self.keys.is_down(k);
            let was = self.prev_keys[key as usize];
            if down && !was {
                let ch = key_char(k);
                if !self.menu_responder(k, ch) {
                    self.g_responder(k, ch);
                }
            }
            key = key + 1;
        }
        self.prev_keys = self.keys.pressed;
    }

    // Draw the TITLEPIC patch at (0, 0) into the framebuffer.
    // TITLEPIC is a full 320x200 patch, so this is the whole
    // title background. Used by --title (the title framehash
    // baseline); the attract loop draws the same patch
    // through D_PageDrawer in tick().
    pub fn render_title(&mut self) {
        if let Some(idx) = self.wad.find_str("TITLEPIC") {
            let patch = self.wad.lump_data(idx);
            crate::v_video::draw_patch(&mut self.video, 0, 0, patch);
        }
    }

    // Simulation-state hash (dev / determinism only): FNV-1a
    // over the live sim state â€” leveltime, the totals, the
    // console player's position / health / ammo / counts, and
    // every live mobj's type, position, health and state. Two
    // runs of the same input must print the same hash. The
    // framebuffer hash alone cannot prove the sim ran,
    // because a level draws black until the Phase 4
    // renderer; this hash is the sim evidence.
    pub fn sim_hash(&self) -> u32 {
        let mut h: u32 = 0x811c9dc5;
        h = mix_u32(h, self.level.leveltime as u32);
        h = mix_u32(h, self.level.totalkills as u32);
        h = mix_u32(h, self.level.totalitems as u32);
        h = mix_u32(h, self.level.totalsecret as u32);
        let p = &self.game.players[self.game.console_player];
        if let Some(mo) = p.mo {
            if mo < self.level.mobjs.len() {
                let m = &self.level.mobjs[mo];
                h = mix_u32(h, m.x as u32);
                h = mix_u32(h, m.y as u32);
                h = mix_u32(h, m.z as u32);
                h = mix_u32(h, m.angle);
                h = mix_u32(h, m.health as u32);
            }
        }
        h = mix_u32(h, p.health as u32);
        h = mix_u32(h, p.armorpoints as u32);
        h = mix_u32(h, p.killcount as u32);
        h = mix_u32(h, p.itemcount as u32);
        h = mix_u32(h, p.secretcount as u32);
        h = mix_u32(h, p.readyweapon.as_usize() as u32);
        let mut a: usize = 0;
        while a < 4 {
            h = mix_u32(h, p.ammo[a] as u32);
            a = a + 1;
        }
        let mut i: usize = 0;
        while i < self.level.mobjs.len() {
            let m = &self.level.mobjs[i];
            if !m.removed {
                h = mix_u32(h, m.mobj_type.as_usize() as u32);
                h = mix_u32(h, m.x as u32);
                h = mix_u32(h, m.y as u32);
                h = mix_u32(h, m.z as u32);
                h = mix_u32(h, m.health as u32);
                h = mix_u32(h, m.state.as_usize() as u32);
            }
            i = i + 1;
        }
        h
    }
}

// One FNV-1a step over a u32, little-endian bytes first.
fn mix_u32(mut h: u32, v: u32) -> u32 {
    let b = u32::to_le_bytes(v);
    let mut i: usize = 0;
    while i < 4 {
        h = (h ^ (b[i] as u32)).wrapping_mul(0x01000193);
        i = i + 1;
    }
    h
}
