// DOOM native-services guest package (GamePKG 0.1.38).
//
// A dependency-free Rust reimplementation of the doomgeneric DOOM
// engine, using only GamePKG native services. The engine state lives
// in `Doom` (doom.rs); this file owns the host boundary: the
// `game_tick` entry, the persistent `DoomLoop` in the host-injected
// `GameState` cell, ROM-grant WAD loading, input pumping, and the
// one `draw_image` presentation per tick.
//
// Guest rules: no Cargo dependencies, no build.rs / proc macros /
// unsafe, no derive macros (manual impls), no direct std::fs /
// std::net / process / env, no std::arch or CPUID, SIMD only
// through GamePKG helpers, no macros / aliases / closures /
// function pointers / dynamic dispatch in the guest path.

pub mod gamepkg;
pub mod doom;
pub mod wad;

pub use doom::Doom;
pub mod zone;
pub mod fixed;
pub mod random;
pub mod tables;
pub mod video;
pub mod v_video;
pub mod input;
pub mod overlay;
pub mod d_iwad;
pub mod d_main;
pub mod g_game;
pub mod hu_stuff;
pub mod m_menu;
pub mod m_config;
pub mod p_saveg;
pub mod st_stuff;
pub mod wi_stuff;
pub mod f_finale;
pub mod f_wipe;
pub mod am_map;
pub mod m_cheat;
pub mod endoom;
pub mod info;
pub mod p_mapdata;
pub mod p_mobj;
pub mod p_tick;
pub mod p_map;
pub mod p_maputl;
pub mod p_sight;
pub mod p_enemy;
pub mod p_inter;
pub mod p_user;
pub mod p_pspr;
pub mod p_spec;
pub mod p_setup;
pub mod r_defs;
pub mod r_main;
pub mod r_data;
pub mod r_draw;
pub mod r_bsp;
pub mod r_segs;
pub mod r_plane;
pub mod r_things;
pub mod r_sky;
pub mod sounds;
pub mod opl_tables;
pub mod opl;
pub mod s_mus;
pub mod s_sound;

use video::{SCREEN_H, SCREEN_SIZE, SCREEN_W};

// A host capability grant of kind 3 is a player-selected ROM file
// (client.rs grants(), op 13).
pub const GRANT_KIND_ROM: u32 = 3;
// The DOOM IWAD is ~11 MiB; refuse anything absurd.
pub const ROM_MAX_BYTES: u64 = 64 * 1024 * 1024;
pub const ROM_READ_CHUNK: u64 = 1024 * 1024;

// One DOOM tic is 1/35 of a second.
pub const TIC_US: u64 = 1_000_000 / 35;
// USB HID usage for Backquote (the stats-overlay toggle, as in TM2).
pub const HID_BACKQUOTE: u32 = 0x35;

// Read the player-selected WAD through the first kind-3 ROM grant,
// in 1 MiB chunks (the Blast pattern). Returns None with no grant
// or on any host failure; the tick then keeps its no-ROM behaviour
// and retries on a later tick.
pub fn read_rom_from_grant() -> Option<Vec<u8>> {
    let grants = gamepkg::grants().ok()?;
    let grant = grants.iter().find(|g| g.kind == GRANT_KIND_ROM)?;
    let len = gamepkg::file_size(grant.id).ok()?;
    if len == 0 || len > ROM_MAX_BYTES {
        return None;
    }
    let view = gamepkg::file_rom_view(grant.id, 0, len).ok()?;
    let mut rom = vec![0u8; len as usize];
    let mut offset = 0u64;
    while offset < len {
        let end = (offset + ROM_READ_CHUNK).min(len) as usize;
        let n = gamepkg::scoped_file_read(view, offset, &mut rom[offset as usize..end]).ok()?;
        if n == 0 {
            let _ = gamepkg::scoped_file_close(view);
            return None;
        }
        offset += n as u64;
    }
    let _ = gamepkg::scoped_file_close(view);
    Some(rom)
}

// Per-tick state held across host ticks in the `gamepkg::GameState`
// cell: the engine, the palette-converted RGBA scratch for
// present(), the frame counter, and the 35 Hz tic accumulator.
pub struct DoomLoop {
    pub doom: Option<Doom>,
    pub rgba: [u8; SCREEN_SIZE * 4],
    pub frame: u64,
    pub stats_visible: bool,
    pub tic_accum_us: u64,
}

impl DoomLoop {
    pub fn new() -> DoomLoop {
        DoomLoop {
            doom: None,
            rgba: [0u8; SCREEN_SIZE * 4],
            frame: 0,
            stats_visible: false,
            tic_accum_us: 0,
        }
    }

    // One host tick: load the WAD on the first tick a grant is
    // present, pump input, run whole 35 Hz tics, and render.
    pub fn step(&mut self, pad_word: u32) {
        if self.doom.is_none() {
            if let Some(bytes) = read_rom_from_grant() {
                if let Ok(d) = Doom::new(bytes) {
                    self.doom = Some(d);
                }
            }
        }
        let doom = match self.doom.as_mut() {
            Some(d) => d,
            None => return,
        };
        if pump_input(doom, pad_word) {
            self.stats_visible = !self.stats_visible;
        }
        // Pace the 35 Hz tics on the host tick clock. The dev shim
        // reports 0, in which case one tic runs per tick (the dev
        // harness drives ticks).
        let dt = gamepkg::frame_time_us();
        if dt == 0 {
            doom.tick();
        } else {
            self.tic_accum_us = self.tic_accum_us.wrapping_add(dt);
            while self.tic_accum_us >= TIC_US {
                self.tic_accum_us = self.tic_accum_us - TIC_US;
                doom.tick();
            }
        }
        self.frame = self.frame.wrapping_add(1);
    }

    // Present the current framebuffer to the host (package path
    // only; the dev launcher is headless and never calls this).
    // One draw_image of the 320x200 image, 2x to 640x400 centered
    // on the host's 640x480 tick canvas; the host submits the
    // queued draws after game_tick returns.
    pub fn present(&mut self) {
        let doom = match self.doom.as_mut() {
            Some(d) => d,
            None => return,
        };
        // I_Endoom (phase 5): once the player has asked to
        // quit, the end screen is the final frame.
        if doom.menu.quit_requested && !doom.endoom_shown {
            doom.endoom_drawer();
        }
        doom.video.to_rgba(&mut self.rgba);
        let _ = gamepkg::draw_image(0.0, 40.0, 640.0, 400.0, SCREEN_W as u32, SCREEN_H as u32, &self.rgba);
        if self.stats_visible {
            let us = gamepkg::frame_time_us();
            let ms_tenths: u32 = if us == 0 {
                0
            } else {
                ((us as u64 * 10) / 1000) as u32
            };
            let fps: u32 = if us == 0 { 0 } else { (1_000_000 / us.max(1)) as u32 };
            let (win_w, win_h) = match gamepkg::window_size() {
                Some(s) => (s[0], s[1]),
                None => (640, 480),
            };
            overlay::draw_overlay(&overlay::OverlayStats {
                frame_ms_tenths: ms_tenths,
                fps: fps,
                tic: doom.tic,
                frame: self.frame,
                scale: 2,
                win_w: win_w,
                win_h: win_h,
            });
        }
    }
}

// Pump host input into the engine's key state. Returns true when
// the Backquote key went down this tick (stats-overlay toggle).
// Keyboard comes from input_events() (physical key down/up, USB
// HID codes); the host's pad-0 word and gamepad(0) cover the
// controller. There is no modifier field on the host, so key
// handling never reads one.
fn pump_input(doom: &mut Doom, pad_word: u32) -> bool {
    let mut toggle = false;
    if let Some(events) = gamepkg::input_events() {
        let mut i: usize = 0;
        while i < events.len() {
            let ev = &events[i];
            if ev.kind == 5 || ev.kind == 6 {
                input::apply_key_event(&mut doom.keys, ev.kind, ev.code);
                if ev.kind == 5 && ev.code == HID_BACKQUOTE {
                    toggle = true;
                }
            }
            i = i + 1;
        }
    }
    input::apply_pad_word(&mut doom.keys, pad_word);
    if let Ok(pad) = gamepkg::gamepad(0) {
        input::apply_gamepad(&mut doom.keys, &pad);
    }
    toggle
}

// The GameLoop itself lives in the host-injected game_state.rs
// cell (gamepkg::GameState), created on the first tick. If the
// cell is already borrowed (a re-entrant tick, which the host
// never does), the tick is skipped and the state word is
// returned unchanged.
static TICK_LOOP: gamepkg::GameState<Option<DoomLoop>> = gamepkg::GameState::new(None);

pub fn game_tick(input: u32, state: u64) -> u64 {
    let mut guard = match TICK_LOOP.try_lock() {
        Some(g) => g,
        None => return state,
    };
    if guard.is_none() {
        *guard = Some(DoomLoop::new());
    }
    let lo = match guard.as_mut() {
        Some(l) => l,
        None => return state,
    };
    lo.step(input);
    lo.present();
    lo.frame
}
