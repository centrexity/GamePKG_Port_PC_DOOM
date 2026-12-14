// Startup, the attract sequence and the display
// (d_main.c, d_loop.c).
//
// D_DoomMain's startup is Doom::new (identify the WAD,
// init the menu and HUD, start the title). The per-tic
// loop is Doom::tick (process events, run the game tic,
// tick the menu, display). The attract sequence is
// D_StartTitle / D_AdvanceDemo / D_DoAdvanceDemo /
// D_PageTicker / D_PageDrawer; D_Display draws the current
// state and the menu on top.

use crate::doom::Doom;
use crate::g_game::{GameAction, GameState};
use crate::sounds::MusicId;
use crate::r_draw::fill_back_screen;
use crate::r_main::render_player_view;
use crate::v_video;

impl Doom {
    // D_StartTitle: begin the attract sequence.
    pub fn start_title(&mut self) {
        self.game.action = GameAction::Nothing;
        self.game.demosequence = -1;
        self.advance_demo();
    }

    // D_AdvanceDemo: queue the next attract step.
    pub fn advance_demo(&mut self) {
        self.game.advance_demo = true;
    }

    fn set_pagename(&mut self, name: &str) {
        let mut n: [u8; 8] = [0u8; 8];
        let b = name.as_bytes();
        let mut i: usize = 0;
        while i < 8 && i < b.len() {
            n[i] = b[i];
            i = i + 1;
        }
        self.game.pagename = n;
    }

    // D_DoAdvanceDemo: run the next attract step. The
    // sequence cycles %6 for Doom 1 1.9 (Ultimate / Final
    // have a 7th step, DEMO4): TITLEPIC, demo1, CREDIT,
    // demo2, HELP2, demo3, then back to the title.
    pub fn do_advance_demo(&mut self) {
        let cp = self.game.console_player;
        self.game.players[cp].state = crate::g_game::PlayerState::Live;
        self.game.advance_demo = false;
        self.game.usergame = false;
        self.game.paused = false;
        self.game.action = GameAction::Nothing;
        let n: i32 = if self.identity.version == crate::d_iwad::GameVersion::ExeUltimate
            || self.identity.version == crate::d_iwad::GameVersion::ExeFinal
        {
            7
        } else {
            6
        };
        self.game.demosequence = (self.game.demosequence + 1) % n;
        match self.game.demosequence {
            0 => {
                if self.identity.mode == crate::d_iwad::GameMode::Commercial {
                    self.game.pagetic = 35 * 11;
                } else {
                    self.game.pagetic = 170;
                }
                self.game.state = GameState::DemoScreen;
                self.set_pagename("TITLEPIC");
                // Title music (d_main.c D_AdvanceDemo).
                self.s_start_music(MusicId::Intro);
            }
            1 => self.defer_play_demo("demo1"),
            2 => {
                self.game.pagetic = 200;
                self.game.state = GameState::DemoScreen;
                self.set_pagename("CREDIT");
            }
            3 => self.defer_play_demo("demo2"),
            4 => {
                self.game.state = GameState::DemoScreen;
                if self.identity.mode == crate::d_iwad::GameMode::Commercial {
                    self.game.pagetic = 35 * 11;
                    self.set_pagename("TITLEPIC");
                } else {
                    self.game.pagetic = 200;
                    if self.identity.mode == crate::d_iwad::GameMode::Retail {
                        self.set_pagename("CREDIT");
                    } else {
                        self.set_pagename("HELP2");
                    }
                }
            }
            5 => self.defer_play_demo("demo3"),
            _ => self.defer_play_demo("demo4"),
        }
    }

    // D_PageTicker: count the attract page down; at -1 the
    // next step starts.
    pub fn page_ticker(&mut self) {
        self.game.pagetic = self.game.pagetic - 1;
        if self.game.pagetic < 0 {
            self.advance_demo();
        }
    }

    // D_PageDrawer: draw the current attract page full-screen.
    pub fn page_drawer(&mut self) {
        let name = self.game.pagename;
        if let Some(idx) = self.wad.find(&name) {
            let patch = self.wad.data(idx);
            v_video::draw_patch(&mut self.video, 0, 0, patch);
        }
    }

    // D_Display: draw the current state, the pause picture,
    // and the menu on top. The wipe (f_wipe) runs here:
    // when the state changed since the last display, the
    // old screen is captured, the new state is drawn and
    // captured, and the melt runs to completion inside this
    // call (as vanilla's D_Display loops wipe_ScreenWipe
    // until done before returning).
    pub fn display(&mut self) {
        // A state change (or a forced wipe: wipe_state
        // None) starts a melt: capture the old screen
        // before anything new is drawn.
        let wiping = self.game.wipe_state != Some(self.game.state);
        if wiping {
            self.wipe_begin();
        }
        // Entering a level (the previous display was not a
        // level — wipe_state still holds the previous
        // display's state here): draw the backscreen once,
        // as C does (R_FillBackScreen when oldgamestate !=
        // GS_LEVEL). It runs BEFORE the view is rendered:
        // C draws the backscreen into a separate buffer, but
        // the guest has one framebuffer, so the flat must go
        // down first and the level render (rows 0..167) draws
        // over it, leaving the backscreen in the status-bar
        // rows 168..199.
        if self.game.state == GameState::Level
            && self.game.wipe_state != Some(GameState::Level)
        {
            fill_back_screen(
                &mut self.render,
                &mut self.video,
                &self.wad,
                &self.rdata,
            );
        }
        match self.game.state {
            GameState::Level => {
                if self.tic != 0 {
                    self.hu_erase();
                    // C order (D_Display): AM_Drawer instead
                    // of R_RenderPlayerView while the automap
                    // is up, then ST_Drawer (phase 5) /
                    // HU_Drawer on top of the view.
                    if self.game.automap_active {
                        self.am_drawer();
                    } else {
                        render_player_view(self);
                    }
                    // ST_Drawer: fullscreen is screenblocks
                    // 11 (320x200, no status bar).
                    let fullscreen = self.menu.screenblocks >= 11;
                    self.st_drawer(fullscreen);
                    self.hu_drawer();
                }
            }
            GameState::Intermission => {
                self.wi_drawer();
            }
            GameState::Finale => {
                self.f_drawer();
            }
            GameState::DemoScreen => self.page_drawer(),
        }
        // Leaving a level resets the palette (C sets
        // PLAYPAL palette 0 on a state change away from
        // GS_LEVEL).
        if self.game.state != GameState::Level && self.st.palette != 0 {
            self.video.set_palette(0);
            self.st.palette = 0;
        }
        if self.game.paused {
            // M_PAUSE at (viewwindowx +
            // (scaledviewwidth-68)/2, viewwindowy+4); the
            // phase-2 view is the full screen.
            self.draw_patch_named("M_PAUSE", 126, 4);
        }
        self.menu_drawer();
        // The new state is drawn: capture it as the wipe's
        // end screen, restore the start screen, and run
        // the melt to completion.
        if wiping {
            self.wipe_end_and_step();
        }
        // Track the wipe state (the C code sets oldgamestate
        // = wipegamestate = gamestate here).
        self.game.wipe_state = Some(self.game.state);
    }
}
